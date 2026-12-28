use crate::drop_target::{DockDropTarget, DropCallbacks};
use crate::model::{DockItemKind, DockModel};
use crate::preview::DwmPreviewPopup;
use crate::renderer::DockRenderer;
use glass_core::logging::log_msg;
use glass_core::LogLevel;
use glass_core::{
    resolve_dock_monitor_index, AppConfig, DockConfig, DockMonitorMode, PinnedApp, ThemeConfig,
    UiLang,
};
use glass_gfx::{
    apply_backdrop_ex, apply_rounded_window_region, compute_backdrop_inset_for_os,
    defer_until_modal_closed, defer_window_pos_pair, dismiss_active_modal, dpi_from_wm_dpichanged,
    is_windows_11_or_newer, paint_transparent_backdrop, persistent_modal_open,
    show_glass_popover_themed_rtl, show_macos_confirm_dialog, top_modal_stays_open, BackdropStyle,
    ConfirmDialogIcon, ConfirmDialogOptions, GfxSurface, PopoverAnchor, PopoverEntry,
    RoundedBlurBackdrop,
};
use glass_win_shell::{
    activate_or_toggle_window, audio_viz_is_quiet, audio_viz_set_client, capture_window_snapshot,
    check_desktop_and_dock_overlap_on_monitor, close_all_windows, close_window,
    enforce_taskbar_hidden, enumerate_app_windows, enumerate_monitors, find_windows_terminal_exe,
    handle_end_session_window_msg, hide_window_to_tray, is_energy_saver_effective,
    is_monitor_fullscreen, is_own_window, is_protected_system_process, is_window_minimized,
    is_window_topmost, launch_app, launch_app_as_admin, open_clipboard_history, open_file_location,
    open_paths_with_app, open_recent_document, open_recycle_bin, open_settings_window,
    parse_energy_saver_broadcast, prepare_recent_documents, prewarm_installed_apps_async,
    recent_documents, resolve_dropped_path, restore_and_focus_window, restore_taskbar,
    set_window_list_listener, take_window_list_change, terminate_app_process,
    toggle_window_topmost, trigger_haptic, BottomAppBarGuard, HapticCue, MonitorDescriptor,
    PowerSettingNotifyGuard, RecentDoc, TaskbarGuard, WinXAction, WindowInfo,
    DRAG_HOVER_ACTIVATE_MS, VIZ_CLIENT_DOCK,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, InvalidateRect, SetWindowRgn, HRGN};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{RegisterDragDrop, RevokeDragDrop};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, Shell_NotifyIconW, HDROP, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD,
    NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos,
    GetForegroundWindow, GetWindow, GetWindowThreadProcessId, IsWindow, IsWindowVisible, KillTimer,
    LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetCursor, SetLayeredWindowAttributes, SetTimer, SetWindowPos,
    ShowWindow, CW_USEDEFAULT, GW_HWNDNEXT, HMENU, HTCLIENT, HWND_TOPMOST, IDC_ARROW,
    IDI_APPLICATION, LWA_ALPHA, MSGFLT_ALLOW, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOCOPYBITS,
    SWP_NOMOVE, SWP_NOREDRAW, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE,
    WINDOWPOS, WM_APP, WM_CANCELMODE, WM_CAPTURECHANGED, WM_COPYDATA, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_DROPFILES, WM_ENDSESSION, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_TIMER, WM_USER, WM_WINDOWPOSCHANGED,
    WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

pub const WM_APP_WINDOWS_CHANGED: u32 = WM_APP + 1;
const WM_APP_DEFERRED_DOCK_RCLICK: u32 = WM_APP + 2;
const WM_APP_DOCK_ICON_READY: u32 = WM_APP + 205;
const WM_APP_DOCK_RECENT_READY: u32 = WM_APP + 206;
const WM_TRAY_ICON: u32 = WM_USER + 100;
const WM_COPYGLOBALDATA: u32 = 0x0049;
const TIMER_AUTOHIDE_ID: usize = 88;
const TIMER_REVEAL_ID: usize = 89;
const TIMER_PREVIEW_SHOW_ID: usize = 90;
const TIMER_WATCHDOG_ID: usize = 91;
const TIMER_BACKDROP_SETTLE_ID: usize = 93;
/// Second half of the backdrop nudge: long enough for DWM to compose one frame in between.
const BACKDROP_NUDGE_MS: u32 = 34;
const TIMER_DRAG_ACTIVATE_ID: usize = 94;

static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

/// Adaptive watchdog policy: arms the 750ms timer ONLY while the pointer is hovering the Dock
/// or the Dock is edge-revealed (to guard dropped `WM_MOUSELEAVE`), and disarms it completely at idle.
pub(crate) const fn compute_dock_watchdog_interval_ms(
    enabled: bool,
    fullscreen_hidden: bool,
    tracking_mouse: bool,
    edge_revealed: bool,
) -> Option<u32> {
    if enabled && !fullscreen_hidden && (tracking_mouse || edge_revealed) {
        Some(750)
    } else {
        None
    }
}

/// Whether the Dock is on the screen. `held`: the pointer, a drag, a menu or a preview keeps it.
fn dock_should_show(cfg: &DockConfig, desktop_free: bool, covered: bool, held: bool) -> bool {
    let hides = cfg.auto_hide || (cfg.auto_hide_maximized && covered);
    !hides || held || (cfg.always_show_on_desktop && desktop_free && !covered)
}

fn compute_backdrop_pill_px(
    pill_rect_dip: (f32, f32, f32, f32),
    corner_radius_dip: f32,
    dpi: f32,
) -> (f32, f32, f32, f32, f32) {
    let scale = (dpi / 96.0).max(1.0);
    let radius_dip = corner_radius_dip.min(pill_rect_dip.3 * 0.48);
    (
        pill_rect_dip.0 * scale + 0.5,
        pill_rect_dip.1 * scale + 0.5,
        (pill_rect_dip.2 * scale - 1.0).max(1.0),
        (pill_rect_dip.3 * scale - 1.0).max(1.0),
        (radius_dip * scale - 0.5).max(0.0),
    )
}

// Start Menu Win+X Power User IDs (matching user Screenshot 2)
const WINX_PROGRAMS: usize = 2001;
const WINX_MOBILITY: usize = 2002;
const WINX_POWER: usize = 2003;
const WINX_EVENT: usize = 2004;
const WINX_SYSTEM: usize = 2005;
const WINX_DEVMAN: usize = 2006;
const WINX_NET: usize = 2007;
const WINX_DISK: usize = 2008;
const WINX_COMPMGMT: usize = 2009;
const WINX_PWSH: usize = 2010;
const WINX_PWSH_ADMIN: usize = 2011;
const WINX_TASKMGR: usize = 2012;
const WINX_CONTROL: usize = 2013;
const WINX_EXPLORER: usize = 2014;
const WINX_SEARCH: usize = 2015;
const WINX_RUN: usize = 2016;
const WINX_DESKTOP: usize = 2017;
const WINX_REMOVE_START: usize = 2018;
const WINX_REMOVE_LAUNCHPAD: usize = 2019;
const WINX_OPEN_LAUNCHPAD: usize = 2020;
const WINX_REFRESH_LAUNCHPAD: usize = 2021;

// General Dock Context Menu IDs
const CMD_ACTIVATE: usize = 1001;
const CMD_LAUNCH_NEW: usize = 1002;
const CMD_PIN_TOGGLE: usize = 1003;
const CMD_CLOSE_WIN: usize = 1004;
const CMD_OPEN_SETTINGS: usize = 1005;
const CMD_OPEN_SPOTLIGHT: usize = 1006;
const CMD_OPEN_LAUNCHPAD: usize = 1007;
const CMD_TOGGLE_TASKBAR: usize = 1008;
const CMD_TOGGLE_AUTOHIDE: usize = 1009;
const CMD_EMPTY_RECYCLE_BIN: usize = 1010;
const CMD_REMOVE_SEARCH: usize = 1011;
const CMD_HIDE_TO_TRAY: usize = 1012;
const CMD_ADD_SEPARATOR: usize = 1013;
const CMD_REMOVE_SEPARATOR: usize = 1014;
const CMD_OPEN_LOCATION: usize = 1015;
const CMD_RUN_AS_ADMIN: usize = 1016;
const CMD_CLOSE_ALL_WINS: usize = 1017;
const CMD_FORCE_QUIT: usize = 1018;
const CMD_OPEN_DOCK_SETTINGS: usize = 1019;
const CMD_TOGGLE_MAGNIFICATION: usize = 1020;
const CMD_OPEN_WIDGETS: usize = 1021;
const CMD_SHOW_DESKTOP: usize = 1022;
const CMD_DISABLE_DOCK: usize = 1023;
const CMD_CLIPBOARD_HISTORY: usize = 1024;
const CMD_TOGGLE_ALWAYS_ON_TOP: usize = 1025;
const CMD_VIS_ALWAYS: usize = 1026;
const CMD_VIS_MAXIMIZED: usize = 1027;
const CMD_VIS_AUTOHIDE: usize = 1028;
const CMD_ADD_START: usize = 1029;
const CMD_ADD_LAUNCHPAD: usize = 1030;
const CMD_ADD_SPOTLIGHT: usize = 1031;
const CMD_ACTIVATE_WIN_BASE: usize = 3000;
const MAX_WINDOW_MENU_ITEMS: usize = 12;
const CMD_RECENT_BASE: usize = 3100;
/// The row of the recent documents that only says something. Choosing it does nothing.
const CMD_RECENT_NOTE: usize = 3199;

/// Computes the Dock context menu anchor Y coordinate in DIP, guaranteeing strictly
/// `>= 10.0 DIP` clearance above BOTH the Dock body top and the hovered magnified icon top.
pub fn compute_dock_menu_anchor_y_dip(dock_top_dip: f32, hovered_icon_top_dip: Option<f32>) -> f32 {
    let highest_top = match hovered_icon_top_dip {
        Some(icon_top) => dock_top_dip.min(icon_top),
        None => dock_top_dip,
    };
    (highest_top - 10.0).max(8.0)
}

/// Screen Y of a menu opened away from any Dock item (empty Dock space or the tray icon):
/// `gap_px` above the pointer, and above the Dock body when there is one.
fn compute_dock_free_menu_anchor_y_px(
    cursor_y_px: i32,
    dock_top_px: Option<i32>,
    gap_px: i32,
) -> i32 {
    dock_top_px.map_or(cursor_y_px, |top| top.min(cursor_y_px)) - gap_px
}

/// Appends the single shared Win+X menu entries (with `System Tools ▸` submenu) used by both
/// `Start` and `Launchpad` right-click menus so items, labels, shortcuts, and order stay in sync.
fn append_shared_winx_entries(out: &mut Vec<PopoverEntry>, lang: UiLang, has_wt: bool) {
    let term_label = if has_wt {
        "Windows Terminal"
    } else {
        "Windows PowerShell"
    };
    let term_admin_label = if has_wt {
        // Same "(Admin)" wording as the PowerShell entry, which is translated.
        lang.t("dock.powershell_admin")
            .replace("Windows PowerShell", "PowerShell")
            .replace("PowerShell", "Windows Terminal")
    } else {
        lang.t("dock.powershell_admin").to_string()
    };
    let system_tools = vec![
        PopoverEntry::action(WINX_EVENT, lang.t("dock.event_viewer"), None, false, false),
        PopoverEntry::action(
            WINX_DEVMAN,
            lang.t("dock.device_manager"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(
            WINX_DISK,
            lang.t("dock.disk_management"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(
            WINX_COMPMGMT,
            lang.t("dock.computer_management"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(
            WINX_NET,
            lang.t("dock.network_connections"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(
            WINX_CONTROL,
            lang.t("dock.control_panel"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(
            WINX_MOBILITY,
            lang.t("dock.mobility_center"),
            None,
            false,
            false,
        ),
    ];
    out.extend([
        PopoverEntry::action(
            WINX_PROGRAMS,
            lang.t("dock.programs_features"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(WINX_SYSTEM, lang.t("theme.system"), None, false, false),
        PopoverEntry::action(WINX_POWER, lang.t("dock.power_options"), None, false, false),
        PopoverEntry::action(WINX_PWSH, term_label, None, false, false),
        PopoverEntry::action(WINX_PWSH_ADMIN, term_admin_label, None, false, false),
        PopoverEntry::submenu(lang.t("dock.system_tools"), system_tools),
        PopoverEntry::Separator,
        PopoverEntry::action(
            WINX_TASKMGR,
            lang.t("dock.task_manager"),
            Some("Ctrl+Shift+Esc"),
            false,
            false,
        ),
        PopoverEntry::action(
            WINX_EXPLORER,
            lang.t("dock.file_explorer"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(
            WINX_SEARCH,
            lang.t("dock.search"),
            Some("Alt+Space"),
            false,
            false,
        ),
        PopoverEntry::action(WINX_RUN, lang.t("dock.run"), Some("Win+R"), false, false),
        PopoverEntry::Separator,
        PopoverEntry::action(WINX_DESKTOP, lang.t("dock.desktop"), None, false, false),
    ]);
}

/// Builds Menu 1 — `Start` (`Win+X`): preserves all native admin entries and groups the
/// 7 secondary entries under hover submenu `System Tools ▸` so it never clips on 1080p @ 150%.
pub fn build_start_winx_menu(lang: UiLang, has_wt: bool) -> Vec<PopoverEntry> {
    let mut entries = Vec::with_capacity(16);
    append_shared_winx_entries(&mut entries, lang, has_wt);
    entries.push(PopoverEntry::Separator);
    entries.push(PopoverEntry::action(
        WINX_REMOVE_START,
        lang.t("dock.remove_from_dock"),
        None,
        false,
        true,
    ));
    entries
}

/// Builds Menu 2 — `Launchpad`: top Launchpad actions plus the exact shared `Start` (`Win+X`)
/// menu entries and dispatcher so both menus stay 100% in sync.
pub fn build_launchpad_menu(lang: UiLang, has_wt: bool) -> Vec<PopoverEntry> {
    let mut entries = Vec::with_capacity(19);
    entries.push(PopoverEntry::action(
        WINX_OPEN_LAUNCHPAD,
        lang.t("dock.open_launchpad"),
        None,
        false,
        false,
    ));
    entries.push(PopoverEntry::action(
        WINX_REFRESH_LAUNCHPAD,
        lang.t("dock.refresh_apps"),
        None,
        false,
        false,
    ));
    entries.push(PopoverEntry::Separator);
    append_shared_winx_entries(&mut entries, lang, has_wt);
    entries.push(PopoverEntry::Separator);
    entries.push(PopoverEntry::action(
        WINX_REMOVE_LAUNCHPAD,
        lang.t("dock.remove_from_dock"),
        None,
        false,
        true,
    ));
    entries
}

/// Builds Menu 3 — `Spotlight`.
pub fn build_spotlight_menu(lang: UiLang) -> Vec<PopoverEntry> {
    vec![
        PopoverEntry::action(
            CMD_OPEN_SPOTLIGHT,
            lang.t("dock.spotlight_menu"),
            Some("Alt+Space"),
            false,
            false,
        ),
        PopoverEntry::action(
            CMD_CLIPBOARD_HISTORY,
            lang.t("dock.clipboard_history"),
            Some("cb"),
            false,
            false,
        ),
        PopoverEntry::Separator,
        PopoverEntry::action(
            CMD_REMOVE_SEARCH,
            lang.t("dock.remove_from_dock"),
            None,
            false,
            true,
        ),
    ]
}

/// A window title or a file name, cut to the width a menu can hold.
fn menu_label(text: &str) -> String {
    if text.chars().count() <= 42 {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(41).collect();
    cut.push('…');
    cut
}

/// Puts the recent documents of an app on top of its menu. No documents, no section.
fn add_recent_submenu(entries: &mut Vec<PopoverEntry>, docs: Option<&[RecentDoc]>, lang: UiLang) {
    if docs.is_some_and(|d| d.is_empty()) {
        return;
    }
    let rows = recent_rows(docs, lang);
    entries.insert(0, PopoverEntry::submenu(lang.t("color_ed.recent"), rows));
    entries.insert(1, PopoverEntry::Separator);
}

/// `None` while the list is still being read. The submenu keeps its place in the open menu, so the
/// other rows never move under the pointer.
fn recent_rows(docs: Option<&[RecentDoc]>, lang: UiLang) -> Vec<PopoverEntry> {
    let note = |key| {
        let text = lang.t(key);
        vec![PopoverEntry::action(
            CMD_RECENT_NOTE,
            text,
            None,
            false,
            false,
        )]
    };
    match docs {
        None => note("common.loading"),
        Some([]) => note("logo.no_recent"),
        Some(docs) => docs
            .iter()
            .enumerate()
            .map(|(i, d)| {
                PopoverEntry::action(CMD_RECENT_BASE + i, menu_label(&d.name), None, false, false)
            })
            .collect(),
    }
}

/// The recent documents of the app whose menu is open.
struct RecentMenu {
    aumid: String,
    lang: UiLang,
    /// Where the list arrives. It belongs to this menu alone, so a late one cannot reach the next.
    from: Receiver<Vec<RecentDoc>>,
    docs: Option<Vec<RecentDoc>>,
}

thread_local! {
    static RECENT_MENU: RefCell<Option<RecentMenu>> = const { RefCell::new(None) };
}

/// Tells the Dock that a list of documents has arrived.
fn recent_ready_notifier() -> impl FnOnce() + Send + 'static {
    let dock = HOST.with(|cell| {
        let guard = cell.try_borrow().ok()?;
        Some(guard.as_ref()?.dock_hwnd.0 as isize)
    });
    move || {
        let Some(raw) = dock else { return };
        // SAFETY: posting to a window that is gone only returns an error.
        let posted = unsafe {
            PostMessageW(
                HWND(raw as *mut _),
                WM_APP_DOCK_RECENT_READY,
                WPARAM(0),
                LPARAM(0),
            )
        };
        if let Err(e) = posted {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Debug,
                "recent",
                &format!("the menu was not told: {e}"),
            );
        }
    }
}

fn fill_open_recent_menu() {
    let rows = RECENT_MENU.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        let menu = guard.as_mut().filter(|m| m.docs.is_none())?;
        menu.docs = Some(menu.from.try_recv().ok()?);
        Some(recent_rows(menu.docs.as_deref(), menu.lang))
    });
    if let Some(rows) = rows {
        glass_gfx::replace_open_submenu(CMD_RECENT_NOTE, rows);
    }
}

/// The program of an app item when a document can be handed to it as its argument. A pin with
/// arguments of its own (a launcher) is not.
fn dock_item_document_exe(item: &crate::model::DockItem) -> Option<String> {
    if let Some(w) = item.windows.iter().find(|w| !w.exe_path.is_empty()) {
        return Some(w.exe_path.clone());
    }
    match &item.kind {
        DockItemKind::Pinned { path, args, .. } if args.trim().is_empty() => {
            let low = path.to_ascii_lowercase();
            (low.ends_with(".exe") || low.ends_with(".lnk")).then(|| path.clone())
        }
        _ => None,
    }
}

fn dock_item_executable_path(item: &crate::model::DockItem) -> Option<String> {
    let candidate = match &item.kind {
        DockItemKind::Pinned { path, .. } if !path.is_empty() => Some(path.clone()),
        DockItemKind::RunningApp { exe_path } if !exe_path.is_empty() => Some(exe_path.clone()),
        DockItemKind::MinimizedWindow { exe_path, .. } if !exe_path.is_empty() => {
            Some(exe_path.clone())
        }
        _ => None,
    };
    candidate.or_else(|| {
        item.windows
            .iter()
            .find(|w| !w.exe_path.is_empty())
            .map(|w| w.exe_path.clone())
    })
}

fn dock_item_has_real_file_path(item: &crate::model::DockItem) -> bool {
    dock_item_executable_path(item).is_some_and(|p| !p.is_empty() && !p.starts_with("shell:"))
}

/// `true` for the icon of our own Settings window.
fn dock_item_is_own(item: &crate::model::DockItem) -> bool {
    item.windows.iter().any(|w| is_own_window(w.hwnd))
}

/// Takes out what must not run now. On our own window most of the menu would act on the whole
/// shell. While Settings is open it holds the config, and a pin changed here would be lost.
fn trim_item_menu(entries: Vec<PopoverEntry>, own: bool, settings_open: bool) -> Vec<PopoverEntry> {
    let hidden = |id: usize| {
        (id == CMD_PIN_TOGGLE && (own || settings_open))
            || own
                && matches!(
                    id,
                    CMD_TOGGLE_ALWAYS_ON_TOP
                        | CMD_LAUNCH_NEW
                        | CMD_HIDE_TO_TRAY
                        | CMD_RUN_AS_ADMIN
                        | CMD_FORCE_QUIT
                )
    };
    let mut kept: Vec<PopoverEntry> = Vec::with_capacity(entries.len());
    for entry in entries {
        let skip = match &entry {
            PopoverEntry::Item { id, .. } | PopoverEntry::Action { id, .. } => hidden(*id),
            PopoverEntry::Separator => {
                matches!(kept.last(), None | Some(PopoverEntry::Separator))
            }
            PopoverEntry::Submenu { .. } => false,
        };
        if !skip {
            kept.push(entry);
        }
    }
    if matches!(kept.last(), Some(PopoverEntry::Separator)) {
        kept.pop();
    }
    kept
}

/// Brings a window forward, or minimizes the active one. Settings may have a sheet above it, so
/// the shell brings both.
fn activate_window(hwnd: isize) {
    // SAFETY: Read-only query.
    let active = unsafe { GetForegroundWindow() }.0 as isize == hwnd;
    if is_own_window(hwnd) && !active {
        invoke_dock_action_unlocked(DockAction::OpenSettings);
    } else {
        activate_or_toggle_window(hwnd);
    }
}

fn dock_item_can_force_quit(item: &crate::model::DockItem) -> bool {
    if item.primary_hwnd().is_none() {
        return false;
    }
    match dock_item_executable_path(item) {
        Some(p) if !p.starts_with("shell:") => !is_protected_system_process(&p),
        _ => true,
    }
}

#[derive(Debug, Clone)]
pub enum DockAction {
    /// The Dock's Start button; right-click keeps the Win+X menu.
    ToggleStart,
    OpenLaunchpad,
    OpenSpotlight,
    OpenSettings,
    OpenDockSettings,
    OpenWidgetGallery,
    ExportBackup,
    ImportBackup,
    RestartApp,
    ConfigChanged(AppConfig),
    TopBarRefresh,
    WindowsChanged,
    Quit,
}

/// Tracks OLE drag hover across both `dock_hwnd` and `edge_trigger_hwnd` so
/// `drag_active` can never get stuck `true` when leaving the edge trigger without entering the Dock.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DockDragState {
    over_dock: bool,
    over_edge: bool,
}

impl DockDragState {
    pub(crate) fn on_dock_enter_or_over(&mut self) {
        self.over_dock = true;
    }

    pub(crate) fn on_edge_enter_or_over(&mut self) {
        self.over_edge = true;
    }

    /// Returns `true` when neither the Dock nor the edge trigger is hovered by a drag anymore.
    pub(crate) fn on_dock_leave(&mut self) -> bool {
        self.over_dock = false;
        !self.is_active()
    }

    /// Returns `true` when neither the Dock nor the edge trigger is hovered by a drag anymore.
    pub(crate) fn on_edge_leave(&mut self) -> bool {
        self.over_edge = false;
        !self.is_active()
    }

    pub(crate) fn on_drop(&mut self) {
        self.over_dock = false;
        self.over_edge = false;
    }

    pub(crate) fn is_active(&self) -> bool {
        self.over_dock || self.over_edge
    }
}

fn resolve_dock_monitor(cfg: &DockConfig) -> MonitorDescriptor {
    let monitors = enumerate_monitors();
    if monitors.is_empty() {
        let b = glass_gfx::monitor_from_cursor();
        return MonitorDescriptor {
            hmonitor: b.hmonitor,
            rect: b.rect,
            work_rect: b.work_rect,
            is_primary: b.is_primary,
            dpi: b.dpi.round() as u32,
        };
    }
    if cfg.monitor_mode == DockMonitorMode::Follow {
        let followed = FOLLOWED_MONITOR.get();
        if let Some(mon) = monitors.iter().find(|m| m.hmonitor == followed) {
            return *mon;
        }
    }
    let idx = resolve_dock_monitor_index(cfg.monitor_mode, cfg.monitor_index, monitors.len());
    monitors[idx]
}

thread_local! {
    /// The context menu of the Dock is on screen. A `Cell` of its own: the window procedure asks
    /// while `HOST` is borrowed.
    static MENU_SHOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// The screen the Dock last followed the pointer to.
    static FOLLOWED_MONITOR: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

/// The screen the Dock is on now.
pub fn dock_monitor_rect(cfg: &DockConfig) -> RECT {
    resolve_dock_monitor(cfg).rect
}

/// Bottom work-area reservation is only active when the Dock is genuinely pinned (always visible).
/// In auto-hide or smart-hide-on-overlap modes it stays disabled so maximized windows use the full
/// screen and never flicker/relayout on hover.
pub fn should_dock_reserve_work_area(cfg: &DockConfig) -> bool {
    cfg.enabled && cfg.reserve_work_area && !cfg.auto_hide && !cfg.auto_hide_maximized
}

struct DockHostState {
    dock_hwnd: HWND,
    backdrop_hwnd: HWND,
    composition_blur: Option<RoundedBlurBackdrop>,
    edge_trigger_hwnd: HWND,
    /// Bottom-edge strips on the other screens, only while the Dock follows the pointer.
    follow_sensors: Vec<HWND>,
    renderer: DockRenderer,
    surface: GfxSurface,
    model: DockModel,
    preview: Option<DwmPreviewPopup>,
    taskbar_guard: TaskbarGuard,
    bottom_appbar: Option<BottomAppBarGuard>,
    _power_notify: Option<PowerSettingNotifyGuard>,
    action_callback: Box<dyn FnMut(DockAction)>,
    dpi: f32,
    monitor_rect: RECT,
    screen_w_px: i32,
    screen_h_px: i32,
    overlay_x_px: i32,
    overlay_y_px: i32,
    overlay_w_px: i32,
    overlay_h_px: i32,
    tracking_mouse: bool,
    apps_notify_alive: std::sync::Arc<std::sync::atomic::AtomicBool>,
    on_desktop: bool,
    has_maximized_or_overlapping: bool,
    edge_revealed: bool,
    drag_active: bool,
    drag_state: DockDragState,
    drag_hover_item_idx: Option<usize>,
    drag_hover_activated_idx: Option<usize>,
    press_origin_item_idx: Option<usize>,
    press_captured: bool,
    reorder_candidate_pinned_idx: Option<usize>,
    reorder_press_x_dip: f32,
    reorder_press_y_dip: f32,
    reorder_dragging: bool,
    reorder_moved: bool,
    menu_open: bool,
    dock_slid_hidden: bool,
    dock_window_visible: bool,
    raised_above_start_menu: bool,
    backdrop_shown: bool,
    backdrop_recreate_pending: bool,
    backdrop_recreate_force: bool,
    /// The backdrop window stands 1 px aside until the next settle tick.
    backdrop_nudged: bool,
    battery_saver_active: bool,
    reveal_timer_armed: bool,
    watchdog_armed: bool,
    is_expanded: bool,
    needs_render: bool,
    surface_drawn_once: bool,
    last_visual_slide_px: f32,
    animating: bool,
    /// Only the music pulse of the rim keeps the Dock awake: it changes 60 times a second at most.
    only_beat: bool,
    /// The last drawn frame had the music rim: one more frame has to clear it.
    rim_lit: bool,
    last_frame: Instant,
    last_cache_prune: Instant,
    last_pill_rect_px: (i32, i32, i32, i32),
    last_pill_rect_dip: (f32, f32, f32, f32),
    last_pill_radius_px: i32,
    last_hit_rgn_px: Option<(i32, i32, i32, i32)>,
    pending_preview_id: Option<String>,
    pending_preview_windows: Vec<WindowInfo>,
    pending_preview_anchor: (i32, i32),
    pending_preview_icon_rect: Option<(i32, i32, i32, i32)>,
    last_fg_hwnd: isize,
}

thread_local! {
    static HOST: RefCell<Option<DockHostState>> = const { RefCell::new(None) };
}

fn dip_to_px(dip: f32, dpi: f32) -> i32 {
    (dip * dpi / 96.0).round() as i32
}

fn px_to_dip(px: i32, dpi: f32) -> f32 {
    px as f32 * 96.0 / dpi
}

/// Hover column for the Dock preview watchdog: the icon's horizontal span plus its top, extended
/// down to the monitor bottom so moving the pointer below the glyph in the same column keeps the
/// preview alive instead of bouncing hide/show.
fn preview_icon_column_rect_px(
    overlay_x: i32,
    overlay_y: i32,
    layout_cx: f32,
    layout_bottom: f32,
    layout_size: f32,
    monitor_bottom: i32,
    dpi: f32,
) -> (i32, i32, i32, i32) {
    (
        overlay_x + dip_to_px(layout_cx - layout_size * 0.5, dpi),
        overlay_y + dip_to_px(layout_bottom - layout_size, dpi),
        overlay_x + dip_to_px(layout_cx + layout_size * 0.5, dpi),
        monitor_bottom,
    )
}

#[derive(Debug, Clone)]
enum DockClickAction {
    None,
    StartMenu,
    Launchpad,
    Search,
    Calendar,
    RecycleBin,
    ActivateWindow(isize),
    FocusWindow(isize),
    LaunchApp { path: String, args: String },
}

impl DockClickAction {
    fn is_some(&self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Computes extra bottom clearance (in DIP) needed above `mon.work_rect.bottom` for transient
/// popups and overlays (`BottomCenter` banners, `StandaloneBottom` Island, `LayoutIndicator`,
/// `SpacesEditor`, fallback pills).
///
/// When `should_dock_reserve_work_area(cfg)` is `true`, `mon.work_rect.bottom` already stops above
/// the pinned Dock bar, so returning `0.0` prevents double-subtracting the Dock height.
pub fn compute_dock_bottom_clearance_dip(
    cfg: &DockConfig,
    is_fullscreen_hidden: bool,
    dock_slid_hidden: bool,
) -> f32 {
    if !cfg.enabled
        || is_fullscreen_hidden
        || dock_slid_hidden
        || should_dock_reserve_work_area(cfg)
    {
        return 0.0;
    }
    (cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 8.0).max(0.0)
}

/// Exact height (in DIP) that a pinned Dock bar occupies at the bottom of its monitor:
/// pill body (`icon_size + padding_y * 2.0 + 4.0`) + `bottom_margin` + `2.0 DIP` optical gap.
pub fn compute_dock_resting_reserved_height_dip(cfg: &DockConfig) -> f32 {
    (cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 6.0).max(24.0)
}

impl DockHostState {
    fn bottom_clearance_dip(&self) -> f32 {
        compute_dock_bottom_clearance_dip(
            &self.model.config.dock,
            self.model.is_fullscreen_hidden,
            self.dock_slid_hidden,
        )
    }

    fn resting_reserved_height_px(&self) -> i32 {
        let h_dip = compute_dock_resting_reserved_height_dip(&self.model.config.dock);
        dip_to_px(h_dip, self.dpi).max(24)
    }

    fn sync_bottom_appbar(&mut self) {
        if should_dock_reserve_work_area(&self.model.config.dock) {
            let h_px = self.resting_reserved_height_px();
            if let Some(ref mut guard) = self.bottom_appbar {
                guard.update_rect(self.monitor_rect, h_px);
            } else {
                self.bottom_appbar = Some(BottomAppBarGuard::register_on_rect(
                    self.dock_hwnd,
                    self.monitor_rect,
                    h_px,
                ));
            }
        } else {
            self.bottom_appbar = None;
        }
    }

    fn prune_caches_now(&mut self) {
        let active_keys: Vec<String> = self
            .model
            .items
            .iter()
            .filter(|it| !it.is_separator() && !it.icon_key.is_empty())
            .map(|it| it.icon_key.clone())
            .collect();
        let refs: Vec<&str> = active_keys.iter().map(|s| s.as_str()).collect();
        self.renderer.prune_caches(&refs);
        self.last_cache_prune = Instant::now();
    }

    fn mark_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
        self.only_beat = false;
        self.needs_render = true;
    }

    fn mark_slide_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
        self.only_beat = false;
    }

    fn sync_visual_slide_offset(&mut self) {
        let raw_dip = self.model.visible_slide.value;
        let slide_px = if raw_dip.is_finite() {
            (raw_dip * self.dpi / 96.0).round()
        } else {
            0.0
        };
        if !self.last_visual_slide_px.is_nan() && (slide_px - self.last_visual_slide_px).abs() < 0.5
        {
            return;
        }
        let _ = self
            .surface
            .set_visual_transform_and_opacity(1.0, 1.0, 0.0, 0.0, 0.0, slide_px, 1.0);
        self.last_visual_slide_px = slide_px;
    }

    fn cancel_reorder_drag(&mut self, commit: bool) {
        let was_moved = self.reorder_moved;
        self.reorder_candidate_pinned_idx = None;
        self.reorder_dragging = false;
        self.reorder_moved = false;
        self.drag_active = false;
        self.drag_state.on_drop();
        self.model.dragging_pinned_idx = None;
        self.model.drag_cursor_x = None;
        unsafe {
            let _ = ReleaseCapture();
        }
        if commit && was_moved {
            let _ = self.model.config.save();
            let cfg = self.model.config.clone();
            (self.action_callback)(DockAction::ConfigChanged(cfg));
        }
        self.mark_animating();
    }

    fn dock_resting_top_px(&self) -> i32 {
        let cfg = self.model.fit();
        let pill_h_dip = cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 6.0;
        self.monitor_rect.bottom - dip_to_px(pill_h_dip, self.dpi)
    }

    /// Dynamically adapts Dock, Backdrop, Edge Trigger, and Preview whenever monitor layout,
    /// configured target monitor, resolution, or DPI scaling changes. Returns `true` when changed.
    fn recompute_display_metrics(&mut self, force: bool) -> bool {
        let mon = resolve_dock_monitor(&self.model.config.dock);
        let screen_w = mon.width().max(320);
        let screen_h = mon.height().max(240);
        let dpi = (mon.dpi as f32).max(96.0);
        let changed = force
            || mon.rect != self.monitor_rect
            || screen_w != self.screen_w_px
            || screen_h != self.screen_h_px
            || (dpi - self.dpi).abs() > 0.5;
        if !changed {
            // Another screen may have been plugged in or removed.
            let cfg = &self.model.config.dock;
            if cfg.enabled
                && cfg.monitor_mode == DockMonitorMode::Follow
                && enumerate_monitors().len() != self.follow_sensors.len() + 1
            {
                self.sync_follow_sensors();
            }
            return false;
        }

        self.monitor_rect = mon.rect;
        self.screen_w_px = screen_w;
        self.screen_h_px = screen_h;
        self.dpi = dpi;
        self.overlay_x_px = 0;
        self.overlay_y_px = 0;
        self.overlay_w_px = 0;
        self.overlay_h_px = 0;
        self.last_pill_rect_px = (0, 0, 0, 0);
        self.last_pill_radius_px = 0;
        self.last_hit_rgn_px = None;

        self.cancel_pending_preview();
        if let Some(ref p) = self.preview {
            p.hide();
        }
        self.model.preview_visible = false;

        if self.dock_slid_hidden
            && !self.model.is_fullscreen_hidden
            && self.model.config.dock.enabled
        {
            self.arm_edge_trigger(true);
        }
        self.sync_overlay_bounds(self.is_expanded);
        self.sync_bottom_appbar();
        self.refresh_windows_inner(true);
        self.sync_follow_sensors();
        true
    }

    fn drop_follow_sensors(&mut self) {
        for hwnd in self.follow_sensors.drain(..) {
            // SAFETY: windows this host created on this thread.
            if let Err(e) = unsafe { DestroyWindow(hwnd) } {
                log_msg(
                    LogLevel::Warn,
                    "dock",
                    &format!("Sensor not destroyed: {e}"),
                );
            }
        }
    }

    /// One invisible strip per screen the Dock is not on. Idle costs nothing.
    fn sync_follow_sensors(&mut self) {
        self.drop_follow_sensors();
        let cfg = &self.model.config.dock;
        if !cfg.enabled || cfg.monitor_mode != DockMonitorMode::Follow {
            return;
        }
        for mon in enumerate_monitors() {
            if mon.rect == self.monitor_rect {
                continue;
            }
            let (left, width) = cfg.reveal_strip_px(mon.rect.left, mon.width());
            // SAFETY: the class is registered before the host exists; the window is owned here.
            unsafe {
                let Ok(module) = GetModuleHandleW(None) else {
                    return;
                };
                match CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                    w!("GlassShellEdgeTrigger"),
                    w!(""),
                    WS_POPUP,
                    left,
                    mon.rect.bottom - 3,
                    width,
                    3,
                    HWND::default(),
                    HMENU::default(),
                    HINSTANCE::from(module),
                    None,
                ) {
                    Ok(hwnd) => {
                        if let Err(e) = SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA)
                        {
                            log_msg(LogLevel::Warn, "dock", &format!("Sensor not set up: {e}"));
                        }
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        self.follow_sensors.push(hwnd);
                    }
                    Err(e) => log_msg(LogLevel::Warn, "dock", &format!("No edge sensor: {e}")),
                }
            }
        }
    }

    /// Moves the Dock to the screen whose sensor the pointer is resting on.
    fn follow_to(&mut self, sensor: HWND) {
        let mut pt = POINT::default();
        // SAFETY: a valid out pointer.
        if unsafe { GetCursorPos(&mut pt) }.is_err() || !self.follow_sensors.contains(&sensor) {
            return;
        }
        let Some(mon) = enumerate_monitors().into_iter().find(|m| {
            pt.x >= m.rect.left
                && pt.x < m.rect.right
                && pt.y >= m.rect.bottom - 4
                && pt.y < m.rect.bottom
        }) else {
            return;
        };
        if glass_win_shell::is_monitor_in_fullscreen_game(mon.rect) {
            return;
        }
        FOLLOWED_MONITOR.set(mon.hmonitor);
        self.recompute_display_metrics(true);
        self.edge_revealed = true;
        self.evaluate_auto_hide();
        self.sync_watchdog_timer();
        self.mark_animating();
    }

    /// Keeps `dock_hwnd` at a FIXED full expanded height so hovering/unhovering NEVER resizes
    /// the DXGI swapchain or moves `dock_hwnd` vertically (completely eliminating the 1ms ghost
    /// copy above the dock and rapid hover blinking!).
    /// Input click-through above the resting dock is handled cleanly by `sync_dock_hit_region`.
    fn sync_overlay_bounds(&mut self, expanded: bool) {
        self.model.available_width = px_to_dip(self.screen_w_px, self.dpi) - 16.0;
        let cfg = self.model.fit();
        let max_w_dip = self
            .model
            .max_possible_pill_width()
            .min(px_to_dip(self.screen_w_px, self.dpi) - 16.0);
        // Always allocate the full expanded height so hover NEVER calls SetWindowPos / ResizeBuffers!
        let full_h_dip = (cfg.max_icon_size + cfg.bottom_margin + 64.0)
            .max(cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 44.0);

        let new_w_px = dip_to_px(max_w_dip, self.dpi).max(200);
        let new_h_px = dip_to_px(full_h_dip, self.dpi).max(80);
        let new_x_px = self.monitor_rect.left + (self.screen_w_px - new_w_px) / 2;
        let new_y_px = self.monitor_rect.bottom - new_h_px;

        self.is_expanded = expanded;

        if new_w_px != self.overlay_w_px
            || new_h_px != self.overlay_h_px
            || new_x_px != self.overlay_x_px
            || new_y_px != self.overlay_y_px
        {
            self.overlay_x_px = new_x_px;
            self.overlay_y_px = new_y_px;
            self.overlay_w_px = new_w_px;
            self.overlay_h_px = new_h_px;
            if self.last_hit_rgn_px.is_some() {
                self.last_hit_rgn_px = None;
                apply_window_hit_region(self.dock_hwnd, None);
                if self.composition_blur.is_some() {
                    apply_window_hit_region(self.backdrop_hwnd, None);
                }
            }

            let _ = self
                .surface
                .resize(new_w_px as u32, new_h_px as u32, self.dpi);
            self.surface_drawn_once = false;
            self.last_visual_slide_px = f32::NAN;
            // Render fresh content BEFORE resizing/moving the HWND so DWM never stretches stale pixels!
            let canvas_w = px_to_dip(new_w_px, self.dpi);
            let canvas_h = px_to_dip(new_h_px, self.dpi);
            let (_, metrics) = self.model.update_and_layout(0.001, canvas_w, canvas_h);
            let effective_blur = self.effective_blur_enabled();
            match self.renderer.draw(
                &self.surface,
                &self.model,
                &metrics,
                self.dock_hwnd,
                WM_APP_DOCK_ICON_READY,
                effective_blur,
            ) {
                Ok(()) => {
                    self.surface_drawn_once = true;
                    self.needs_render = false;
                }
                Err(e) => {
                    if self
                        .surface
                        .recover_after_error(self.dock_hwnd, e.code().0)
                        .unwrap_or(false)
                    {
                        self.renderer.clear_gpu_bitmaps();
                        self.surface_drawn_once = false;
                        self.last_visual_slide_px = f32::NAN;
                        self.needs_render = true;
                    }
                }
            }
            self.sync_visual_slide_offset();

            unsafe {
                if self.composition_blur.is_some() {
                    defer_window_pos_pair(
                        (
                            self.dock_hwnd,
                            HWND_TOPMOST,
                            new_x_px,
                            new_y_px,
                            new_w_px,
                            new_h_px,
                            SWP_NOACTIVATE | SWP_NOREDRAW,
                        ),
                        (
                            self.backdrop_hwnd,
                            self.dock_hwnd,
                            new_x_px,
                            new_y_px,
                            new_w_px,
                            new_h_px,
                            SWP_NOACTIVATE | SWP_NOREDRAW,
                        ),
                    );
                } else {
                    let _ = SetWindowPos(
                        self.dock_hwnd,
                        HWND_TOPMOST,
                        new_x_px,
                        new_y_px,
                        new_w_px,
                        new_h_px,
                        SWP_NOACTIVATE | SWP_NOREDRAW,
                    );
                }
            }
        }

        self.sync_dock_hit_region(expanded);
    }

    /// Updates ONLY the Win32 hit-test/clip region of `dock_hwnd` and the full-overlay backdrop:
    /// - Expanded (hover/drag/animating): `None` -> full overlay active for magnified icons & tooltips
    /// - Resting idle: tight rectangle around the resting pill so clicks above the Dock pass through to apps!
    fn sync_dock_hit_region(&mut self, expanded: bool) {
        if self.overlay_w_px <= 0 || self.overlay_h_px <= 0 {
            return;
        }
        let any_magnified = self.model.items.iter().any(|it| {
            !it.is_separator() && it.size_spring.value > self.model.fit().icon_size + 0.5
        });
        let preview_open = self
            .preview
            .as_ref()
            .map(|p| p.is_visible())
            .unwrap_or(false);
        let keep_visible = glass_gfx::start_menu_keep_dock_visible();
        let keep_unclipped = dock_hit_region_may_unclip(
            keep_visible,
            expanded,
            any_magnified,
            preview_open,
            self.model.mouse_x.is_some(),
            self.model.drop_hover_x.is_some(),
        );

        // Only the Win11 DComp backdrop spans the whole overlay; the Win10 fallback backdrop is
        // pill-sized and owns its own rounded region.
        let full_overlay_backdrop = self.composition_blur.is_some();
        if keep_unclipped {
            if self.last_hit_rgn_px.is_some() {
                self.last_hit_rgn_px = None;
                apply_window_hit_region(self.dock_hwnd, None);
                if full_overlay_backdrop {
                    apply_window_hit_region(self.backdrop_hwnd, None);
                }
            }
            return;
        }
        let canvas_h_dip = px_to_dip(self.overlay_h_px, self.dpi);
        let (left, mut top, right, bottom) = self.model.resting_region(
            px_to_dip(self.overlay_w_px, self.dpi),
            canvas_h_dip,
            self.last_pill_rect_dip.2,
        );
        // While the Start Menu is open and the cursor is outside the Dock, ignore still-magnified
        // or bouncing icons so the region collapses to the pill immediately instead of covering
        // the pager above it.
        if keep_visible && self.model.mouse_x.is_none() {
            let fit = self.model.fit();
            let pill_h = fit.icon_size + fit.padding_y * 2.0 + 4.0;
            top = canvas_h_dip - fit.bottom_margin - pill_h - 8.0;
        }
        let l = dip_to_px(left, self.dpi).max(0);
        let r = dip_to_px(right, self.dpi).min(self.overlay_w_px);
        let t = dip_to_px(top, self.dpi).max(0);
        let b = dip_to_px(bottom, self.dpi).min(self.overlay_h_px).max(t);

        let next = Some((l, t, r, b));
        if next != self.last_hit_rgn_px {
            self.last_hit_rgn_px = next;
            apply_window_hit_region(self.dock_hwnd, next);
            if full_overlay_backdrop {
                apply_window_hit_region(self.backdrop_hwnd, next);
            }
        }
    }

    fn refresh_battery_saver_state(&mut self) -> bool {
        let next = if self.model.config.battery.reduce_effects_on_battery_saver {
            is_energy_saver_effective()
        } else {
            false
        };
        self.set_battery_saver_active(next)
    }

    fn set_battery_saver_active(&mut self, next: bool) -> bool {
        let old_blur = self.effective_blur_enabled();
        let changed = next != self.battery_saver_active;
        self.battery_saver_active = next;
        if changed {
            let new_blur = self.effective_blur_enabled();
            if new_blur != old_blur {
                self.apply_blur_backdrop_transition(new_blur, self.model.config.theme.dark_mode);
                if let Some(ref p) = self.preview {
                    p.update_settings_themed_ex(
                        &self.model.config.dock,
                        &self.model.config.theme,
                        new_blur,
                    );
                }
            }
        }
        changed
    }

    fn apply_blur_backdrop_transition(&mut self, blur: bool, dark: bool) {
        if self.composition_blur.is_none() {
            apply_backdrop_ex(
                self.backdrop_hwnd,
                if blur {
                    BackdropStyle::BlurBehind
                } else {
                    BackdropStyle::None
                },
                dark,
                true,
            );
            unsafe {
                if blur
                    && self.model.config.dock.enabled
                    && !self.model.is_fullscreen_hidden
                    && !self.dock_slid_hidden
                {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_SHOWNOACTIVATE);
                } else {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                    self.backdrop_shown = false;
                }
            }
        } else if !blur {
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            if self.backdrop_shown {
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.backdrop_shown = false;
            self.cancel_backdrop_recreate();
        }
        self.last_pill_rect_px = (0, 0, 0, 0);
        self.last_pill_radius_px = 0;
        self.needs_render = true;
    }

    fn effective_blur_enabled(&self) -> bool {
        self.model.config.effective_blur(self.battery_saver_active)
    }

    fn is_backdrop_active(&self) -> bool {
        self.model.config.dock.enabled
            && self.dock_window_visible
            && !self.dock_slid_hidden
            && !self.model.is_fullscreen_hidden
            && self.backdrop_shown
            && self.effective_blur_enabled()
    }

    /// Guarantees `backdrop_hwnd` is strictly below `dock_hwnd` in the TOPMOST Z-order band so
    /// the blur layer can NEVER float in front of `dock_hwnd` and blur the Dock icons.
    fn ensure_backdrop_below_dock(&self) {
        if !self.is_backdrop_active()
            || self.dock_hwnd.0.is_null()
            || self.backdrop_hwnd.0.is_null()
        {
            return;
        }
        unsafe {
            if !IsWindowVisible(self.dock_hwnd).as_bool() {
                return;
            }
            let next_below = GetWindow(self.dock_hwnd, GW_HWNDNEXT).unwrap_or_default();
            if next_below == self.backdrop_hwnd {
                return;
            }
            let _ = SetWindowPos(
                self.dock_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
            );
            let _ = SetWindowPos(
                self.backdrop_hwnd,
                self.dock_hwnd,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
            );
        }
    }

    fn cancel_backdrop_recreate(&mut self) {
        if self.backdrop_recreate_pending {
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_BACKDROP_SETTLE_ID);
            }
            self.backdrop_recreate_pending = false;
            self.backdrop_recreate_force = false;
        }
    }

    fn schedule_backdrop_zorder_settle(&mut self, delay_ms: u32) {
        if self.model.config.dock.enabled
            && !self.model.is_fullscreen_hidden
            && self.effective_blur_enabled()
        {
            self.backdrop_recreate_pending = true;
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_BACKDROP_SETTLE_ID, delay_ms, None);
            }
        }
    }

    fn schedule_backdrop_recreate(&mut self, delay_ms: u32) {
        if self.model.config.dock.enabled
            && !self.model.is_fullscreen_hidden
            && self.effective_blur_enabled()
        {
            self.backdrop_recreate_pending = true;
            self.backdrop_recreate_force = true;
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_BACKDROP_SETTLE_ID, delay_ms, None);
            }
        }
    }

    fn settle_backdrop_window(&mut self, force_recreate: bool) {
        if !self.is_backdrop_active()
            || self.overlay_w_px <= 0
            || self.overlay_h_px <= 0
            || self.last_pill_rect_dip.2 <= 1.0
            || self.last_pill_rect_dip.3 <= 1.0
        {
            return;
        }
        let backdrop_valid =
            !self.backdrop_hwnd.0.is_null() && unsafe { IsWindow(self.backdrop_hwnd).as_bool() };
        if self.composition_blur.is_some() && !force_recreate && backdrop_valid {
            // Avoid destroying and recreating WinRT Composition targets/brushes on ordinary
            // window transitions or Dock clicks (which leaks/churns GPU shader & visual memory).
            self.ensure_backdrop_below_dock();
            self.nudge_backdrop();
            return;
        }
        self.recreate_backdrop_window();
    }

    /// DWM keeps the last frame of a minimize animation in the host backdrop: the glass goes on
    /// showing a window that is gone. Only a move makes it read the desktop again, so the backdrop
    /// steps 1 px aside and comes back on the next settle tick.
    fn nudge_backdrop(&mut self) {
        self.backdrop_nudged = !self.backdrop_nudged;
        let aside = i32::from(self.backdrop_nudged);
        // SAFETY: the caller checked that `backdrop_hwnd` is a live window of this thread.
        let moved = unsafe {
            SetWindowPos(
                self.backdrop_hwnd,
                HWND::default(),
                self.overlay_x_px + aside,
                self.overlay_y_px,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
            )
        };
        if let Err(e) = moved {
            log_msg(
                LogLevel::Warn,
                "dock",
                &format!("Cannot refresh the backdrop: {e}"),
            );
        }
        if self.backdrop_nudged {
            self.schedule_backdrop_zorder_settle(BACKDROP_NUDGE_MS);
        }
    }

    fn recreate_backdrop_window(&mut self) {
        if !self.is_backdrop_active()
            || self.overlay_w_px <= 0
            || self.overlay_h_px <= 0
            || self.last_pill_rect_dip.2 <= 1.0
            || self.last_pill_rect_dip.3 <= 1.0
        {
            return;
        }
        if self.composition_blur.is_some() {
            unsafe {
                let Ok(hinstance) = GetModuleHandleW(None) else {
                    return;
                };
                let Ok(new_hwnd) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOPMOST,
                    w!("GlassShellBackdrop"),
                    w!(""),
                    WS_POPUP,
                    self.overlay_x_px,
                    self.overlay_y_px,
                    self.overlay_w_px,
                    self.overlay_h_px,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                ) else {
                    return;
                };
                let Ok(mut new_cb) = RoundedBlurBackdrop::new(
                    new_hwnd,
                    glass_core::SurfaceRole::DesktopChrome.blur_dip(),
                ) else {
                    let _ = DestroyWindow(new_hwnd);
                    return;
                };
                let (x_px, y_px, w_px, h_px, r_px) = compute_backdrop_pill_px(
                    self.last_pill_rect_dip,
                    self.effective_dock_radius_dip(self.last_pill_rect_dip.3),
                    self.dpi,
                );
                new_cb.set_dark(self.model.config.theme.dark_mode);
                new_cb.update_pill(x_px, y_px, w_px, h_px, r_px);
                let _ = SetWindowPos(
                    self.dock_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
                );
                let _ = SetWindowPos(
                    new_hwnd,
                    self.dock_hwnd,
                    self.overlay_x_px,
                    self.overlay_y_px,
                    self.overlay_w_px,
                    self.overlay_h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let old_cb = self.composition_blur.replace(new_cb);
                let old_hwnd = std::mem::replace(&mut self.backdrop_hwnd, new_hwnd);
                // Keep the recreated full-overlay backdrop clipped to the active hit region.
                if let Some(rect) = self.last_hit_rgn_px {
                    apply_window_hit_region(new_hwnd, Some(rect));
                }
                drop(old_cb);
                if !old_hwnd.0.is_null() {
                    let _ = DestroyWindow(old_hwnd);
                }
                self.ensure_backdrop_below_dock();
            }
        } else {
            self.ensure_backdrop_below_dock();
            unsafe {
                let _ = InvalidateRect(self.backdrop_hwnd, None, false);
            }
        }
    }

    fn effective_dock_radius_dip(&self, pill_h_dip: f32) -> f32 {
        let tokens = glass_gfx::DesignTokens::from_theme(&self.model.config.theme);
        tokens.radii.for_dock(
            self.model.config.theme.dock_sync_radius,
            self.model.config.dock.corner_radius,
            pill_h_dip,
        )
    }

    fn sync_backdrop_window(
        &mut self,
        pill_left_dip: f32,
        pill_top_dip: f32,
        pill_w_dip: f32,
        pill_h_dip: f32,
    ) {
        self.last_pill_rect_dip = (pill_left_dip, pill_top_dip, pill_w_dip, pill_h_dip);

        // Glass never stands alone: without a drawn Dock on top of it, it stays hidden.
        if !self.effective_blur_enabled()
            || !self.surface_drawn_once
            || !self.dock_window_visible
            || self.model.is_fullscreen_hidden
            || self.dock_slid_hidden
        {
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            if self.backdrop_shown {
                self.backdrop_shown = false;
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.cancel_backdrop_recreate();
            return;
        }

        let x = self.overlay_x_px + dip_to_px(pill_left_dip, self.dpi);
        let y = self.overlay_y_px + dip_to_px(pill_top_dip, self.dpi);
        let w = dip_to_px(pill_w_dip, self.dpi).max(4);
        let full_h = dip_to_px(pill_h_dip, self.dpi).max(4);
        let visible_h = (self.monitor_rect.bottom - y).min(full_h);
        if visible_h <= 2 {
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            } else if self.backdrop_shown {
                self.backdrop_shown = false;
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.cancel_backdrop_recreate();
            return;
        }

        let h = visible_h;
        let radius_dip = self.effective_dock_radius_dip(pill_h_dip);
        if let Some(ref mut cb) = self.composition_blur {
            let was_shown = self.backdrop_shown;
            if !was_shown {
                self.backdrop_shown = true;
                unsafe {
                    defer_window_pos_pair(
                        (
                            self.dock_hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
                        ),
                        (
                            self.backdrop_hwnd,
                            self.dock_hwnd,
                            self.overlay_x_px,
                            self.overlay_y_px,
                            self.overlay_w_px,
                            self.overlay_h_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ),
                    );
                }
            }
            let (x_px, y_px, w_px, h_px, r_px) =
                compute_backdrop_pill_px(self.last_pill_rect_dip, radius_dip, self.dpi);
            cb.set_dark(self.model.config.theme.dark_mode);
            cb.update_pill(x_px, y_px, w_px, h_px, r_px);
            if !was_shown {
                self.ensure_backdrop_below_dock();
            }
            return;
        }

        let radius_px = dip_to_px(radius_dip, self.dpi).max(0);
        let (inset_x, inset_y, needs_win10_rgn) =
            compute_backdrop_inset_for_os(radius_px, self.dpi, is_windows_11_or_newer());
        let bx = x + inset_x;
        let by = y + inset_y;
        let bw = w - inset_x * 2;
        let bh = h - inset_y * 2;
        if bw <= 2 || bh <= 2 {
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if self.backdrop_shown {
                self.backdrop_shown = false;
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.cancel_backdrop_recreate();
            return;
        }

        if !self.backdrop_shown
            || (bx, by, bw, bh) != self.last_pill_rect_px
            || radius_px != self.last_pill_radius_px
        {
            let size_or_rad_changed = (bw, bh)
                != (self.last_pill_rect_px.2, self.last_pill_rect_px.3)
                || radius_px != self.last_pill_radius_px;
            if needs_win10_rgn && (!self.backdrop_shown || size_or_rad_changed) {
                if radius_px > 0 {
                    apply_rounded_window_region(self.backdrop_hwnd, bw, bh, radius_px);
                } else {
                    unsafe {
                        let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(
                            self.backdrop_hwnd,
                            windows::Win32::Graphics::Gdi::HRGN::default(),
                            true,
                        );
                    }
                }
            }
            // The fallback blur window has no client pixels worth preserving. Let
            // WM_PAINT clear it as magnification moves and resizes the pill.
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS;
            self.last_pill_rect_px = (bx, by, bw, bh);
            self.last_pill_radius_px = radius_px;
            self.backdrop_shown = true;
            unsafe {
                let _ = SetWindowPos(self.backdrop_hwnd, self.dock_hwnd, bx, by, bw, bh, flags);
            }
        }
    }

    fn cancel_pending_preview(&mut self) {
        if self.pending_preview_id.take().is_some() {
            self.pending_preview_windows.clear();
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_PREVIEW_SHOW_ID);
            }
        }
    }

    fn update_dwm_preview(&mut self) {
        if self.preview.is_none() {
            self.model.preview_visible = false;
            return;
        }
        if !self
            .model
            .config
            .performance
            .profile
            .allow_live_previews(self.model.config.dock.show_window_previews)
            || self.model.is_fullscreen_hidden
            || self.dock_slid_hidden
            || self.drag_active
            || self.reorder_dragging
            || self.menu_open
        {
            self.cancel_pending_preview();
            if let Some(ref preview) = self.preview {
                preview.hide();
            }
            self.model.preview_visible = false;
            return;
        }
        if let Some(idx) = self.model.hovered_index {
            let preview_info = self.model.items.get(idx).and_then(|item| {
                if item.windows.is_empty()
                    || matches!(item.kind, DockItemKind::MinimizedWindow { .. })
                {
                    return None;
                }
                let anchor_x_px = self.overlay_x_px + dip_to_px(item.layout_cx, self.dpi);
                let anchor_top_px = self.overlay_y_px
                    + dip_to_px(item.layout_bottom - item.layout_size - 10.0, self.dpi);
                let icon_rect_px = Some(preview_icon_column_rect_px(
                    self.overlay_x_px,
                    self.overlay_y_px,
                    item.layout_cx,
                    item.layout_bottom,
                    item.layout_size,
                    self.monitor_rect.bottom,
                    self.dpi,
                ));
                Some((idx, anchor_x_px, anchor_top_px, icon_rect_px))
            });
            if let Some((item_idx, anchor_x_px, anchor_top_px, icon_rect_px)) = preview_info {
                let item_id = self.model.items[item_idx].id.as_str();
                let cur_group = self.preview.as_ref().and_then(|p| p.current_group_key());
                let is_vis = self
                    .preview
                    .as_ref()
                    .map(|p| p.is_visible())
                    .unwrap_or(false);

                // Already showing this exact app's preview -> avoid cloning `Vec<WindowInfo>`
                // on unchanged 240 Hz frames.
                if cur_group.as_deref() == Some(item_id) {
                    if self.pending_preview_id.is_some() {
                        self.cancel_pending_preview();
                    }
                    // Keep the watchdog's icon column fresh (extended to the monitor bottom)
                    // even when the early return skips re-showing the same preview.
                    if let Some(ref preview) = self.preview {
                        preview.set_hovered_icon_rect(icon_rect_px);
                    }
                    let same_anchor = self.pending_preview_icon_rect == icon_rect_px
                        && (self.pending_preview_anchor.0 - anchor_x_px).abs() <= 4
                        && (self.pending_preview_anchor.1 - anchor_top_px).abs() <= 4;
                    if !same_anchor {
                        self.pending_preview_anchor = (anchor_x_px, anchor_top_px);
                        self.pending_preview_icon_rect = icon_rect_px;
                        if let Some(ref preview) = self.preview {
                            preview.show_for_windows_with_icon_rect(
                                &self.model.items[item_idx].id,
                                &self.model.items[item_idx].windows,
                                anchor_x_px,
                                anchor_top_px,
                                icon_rect_px,
                            );
                            self.model.preview_visible = preview.is_visible();
                        }
                    }
                    return;
                }

                // Already armed timer for this exact app -> just keep anchor/icon rect fresh
                if self.pending_preview_id.as_deref() == Some(item_id) {
                    self.pending_preview_anchor = (anchor_x_px, anchor_top_px);
                    self.pending_preview_icon_rect = icon_rect_px;
                    self.model.preview_visible = is_vis;
                    return;
                }

                // Arm balanced configurable hover delay (snappier when scrubbing between open previews)
                let base_delay = self.model.config.dock.preview_show_delay_ms;
                let delay = if is_vis {
                    base_delay.min(120)
                } else {
                    base_delay
                };

                let item_id_owned = self.model.items[item_idx].id.clone();
                let item_wins = self.model.items[item_idx].windows.clone();
                if delay <= 10 {
                    self.cancel_pending_preview();
                    if let Some(ref preview) = self.preview {
                        preview.show_for_windows_with_icon_rect(
                            &item_id_owned,
                            &item_wins,
                            anchor_x_px,
                            anchor_top_px,
                            icon_rect_px,
                        );
                        self.model.preview_visible = preview.is_visible();
                    }
                } else {
                    self.pending_preview_id = Some(item_id_owned);
                    self.pending_preview_windows = item_wins;
                    self.pending_preview_anchor = (anchor_x_px, anchor_top_px);
                    self.pending_preview_icon_rect = icon_rect_px;
                    unsafe {
                        let _ = SetTimer(
                            self.dock_hwnd,
                            TIMER_PREVIEW_SHOW_ID,
                            delay.clamp(10, 2000),
                            None,
                        );
                    }
                    self.model.preview_visible = is_vis;
                }
                return;
            }
        }
        self.cancel_pending_preview();
        if let Some(ref preview) = self.preview {
            preview.set_hovered_icon_rect(None);
            if !preview.is_cursor_over_preview() {
                preview.schedule_hide_if_left();
            }
            self.model.preview_visible = preview.is_visible();
        }
    }

    fn fire_pending_preview(&mut self) {
        let Some(target_id) = self.pending_preview_id.take() else {
            return;
        };
        let wins = std::mem::take(&mut self.pending_preview_windows);
        let (ax, ay) = self.pending_preview_anchor;
        let icon_rect_px = self.pending_preview_icon_rect.take();
        if self.model.is_fullscreen_hidden
            || self.dock_slid_hidden
            || self.drag_active
            || self.menu_open
            || !self.model.config.dock.show_window_previews
        {
            return;
        }
        // Only show if cursor is still hovering that exact icon!
        let still_hovered = self
            .model
            .hovered_index
            .and_then(|i| self.model.items.get(i))
            .map(|it| it.id == target_id && !it.windows.is_empty())
            .unwrap_or(false);
        if !still_hovered {
            return;
        }
        if let Some(ref preview) = self.preview {
            preview.show_for_windows_with_icon_rect(&target_id, &wins, ax, ay, icon_rect_px);
            self.model.preview_visible = preview.is_visible();
            self.needs_render = true;
        }
    }

    fn hide_slide_distance_dip(&self) -> f32 {
        let cfg = self.model.fit();
        cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 18.0
    }

    fn is_point_in_active_dock_dip(&self, x_dip: f32, y_dip: f32) -> bool {
        let cfg = self.model.fit();
        let canvas_w = px_to_dip(self.overlay_w_px, self.dpi);
        let canvas_h = px_to_dip(self.overlay_h_px, self.dpi);
        let pill_w = self
            .last_pill_rect_dip
            .2
            .max(self.model.resting_pill_width());
        let pill_l = (canvas_w - pill_w) * 0.5;
        let pill_h = cfg.icon_size + cfg.padding_y * 2.0 + 4.0;
        let active_h = dock_active_height_dip(
            pill_h,
            cfg.max_icon_size,
            cfg.bottom_margin,
            self.tracking_mouse || self.is_expanded,
            glass_gfx::start_menu_keep_dock_visible(),
        );
        let dist_from_bottom = canvas_h - y_dip;
        if x_dip >= pill_l - 14.0
            && x_dip <= pill_l + pill_w + 14.0
            && dist_from_bottom >= 0.0
            && dist_from_bottom <= active_h
        {
            return true;
        }
        self.model.hit_test_icon(x_dip, y_dip).is_some()
    }

    fn is_cursor_in_dock_or_bottom_edge(&self) -> bool {
        let mut pt = POINT::default();
        unsafe {
            if GetCursorPos(&mut pt).is_err() {
                return false;
            }
        }
        let edge_pad_px = dip_to_px(6.0, self.dpi).max(4);
        let (edge_left, edge_width) = self
            .model
            .config
            .dock
            .reveal_strip_px(self.monitor_rect.left, self.screen_w_px);
        let in_bottom_edge = pt.x >= edge_left
            && pt.x <= edge_left + edge_width
            && pt.y >= self.monitor_rect.bottom - edge_pad_px
            && pt.y <= self.monitor_rect.bottom;
        let in_dock = if !self.dock_slid_hidden {
            let cfg = self.model.fit();
            let pill_w_dip = self
                .last_pill_rect_dip
                .2
                .max(self.model.resting_pill_width());
            let pill_w_px = dip_to_px(pill_w_dip, self.dpi);
            let pill_left_px = self.monitor_rect.left + (self.screen_w_px - pill_w_px) / 2;
            let pill_h_dip = cfg.icon_size + cfg.padding_y * 2.0 + 4.0;
            let active_h_dip = dock_active_height_dip(
                pill_h_dip,
                cfg.max_icon_size,
                cfg.bottom_margin,
                self.tracking_mouse || self.is_expanded,
                glass_gfx::start_menu_keep_dock_visible(),
            );
            let active_h_px = dip_to_px(active_h_dip, self.dpi);
            let slop_x = dip_to_px(14.0, self.dpi);
            pt.x >= pill_left_px - slop_x
                && pt.x <= pill_left_px + pill_w_px + slop_x
                && pt.y >= self.monitor_rect.bottom - active_h_px
                && pt.y <= self.monitor_rect.bottom
        } else {
            false
        };
        let in_preview = self
            .preview
            .as_ref()
            .map(|p| p.is_cursor_over_preview())
            .unwrap_or(false);
        in_bottom_edge || in_dock || in_preview
    }

    fn arm_edge_trigger(&mut self, show: bool) {
        unsafe {
            if show {
                let (trig_x, trig_w) = self
                    .model
                    .config
                    .dock
                    .reveal_strip_px(self.monitor_rect.left, self.screen_w_px);
                let trig_h = 4;
                let _ = SetWindowPos(
                    self.edge_trigger_hwnd,
                    HWND_TOPMOST,
                    trig_x,
                    self.monitor_rect.bottom - trig_h,
                    trig_w,
                    trig_h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                self.reveal_timer_armed = false;
                let _ = KillTimer(self.edge_trigger_hwnd, TIMER_REVEAL_ID);
                let _ = ShowWindow(self.edge_trigger_hwnd, SW_HIDE);
            }
        }
    }

    /// Evaluates smart macOS / MyDockFinder Auto-Hide:
    /// - Fullscreen game / F11 / video -> everything hidden (including bottom edge trigger)
    /// - Free desktop (Win+D / no open window on this monitor) -> ALWAYS visible (when enabled)
    /// - Maximized or overlapping window (or auto_hide=true) -> smoothly slides off-screen, reappears on bottom edge hover or Desktop drag-drop
    fn raise_above_start_menu_if_needed(&mut self) {
        let keep_visible = glass_gfx::start_menu_keep_dock_visible();
        if !keep_visible {
            if self.raised_above_start_menu {
                self.raised_above_start_menu = false;
                // Restore the normal hit region (unclipped if still expanded/hovered) on close.
                self.sync_dock_hit_region(self.is_expanded);
            }
            return;
        }
        let visible =
            self.dock_window_visible && !self.dock_slid_hidden && !self.model.is_fullscreen_hidden;
        let active = self.is_expanded
            || self.drag_active
            || self.reorder_dragging
            || self.edge_revealed
            || self.menu_open;
        let should = should_raise_dock_above_start_menu(keep_visible, visible, active);
        if should && !self.raised_above_start_menu {
            // SAFETY: topmost z-order change on the Dock window, no activation or geometry change.
            unsafe {
                let _ = SetWindowPos(
                    self.dock_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
                );
            }
            self.ensure_backdrop_below_dock();
            self.raised_above_start_menu = true;
        } else if !should {
            self.raised_above_start_menu = false;
        }
        // Apply the tight hit region now: refresh_windows_inner skips it while expanded/animating.
        self.sync_dock_hit_region(self.is_expanded);
    }

    fn evaluate_auto_hide(&mut self) {
        if self.model.is_fullscreen_hidden || !self.model.config.dock.enabled {
            self.arm_edge_trigger(false);
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                p.hide();
            }
            self.model.preview_visible = false;
            self.dock_window_visible = false;
            self.backdrop_shown = false;
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            self.cancel_backdrop_recreate();
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID);
                let _ = ShowWindow(self.dock_hwnd, SW_HIDE);
                let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
            }
            return;
        }

        let cfg = &self.model.config.dock;
        let preview_hover = self
            .preview
            .as_ref()
            .map(|p| p.is_cursor_over_preview())
            .unwrap_or(false);

        let held = self.tracking_mouse
            || self.edge_revealed
            || self.drag_active
            || self.menu_open
            || preview_hover
            || glass_gfx::start_menu_keep_dock_visible();
        let should_be_visible = dock_should_show(
            cfg,
            self.on_desktop,
            self.has_maximized_or_overlapping,
            held,
        );

        if should_be_visible {
            self.arm_edge_trigger(false);
            if self.dock_slid_hidden || !self.dock_window_visible {
                if self.taskbar_guard.is_hidden() {
                    enforce_taskbar_hidden();
                }
                let was_slid_hidden = self.dock_slid_hidden;
                self.dock_slid_hidden = false;
                self.dock_window_visible = true;
                self.backdrop_shown = false;
                self.last_pill_rect_px = (0, 0, 0, 0);
                self.last_pill_radius_px = 0;
                if was_slid_hidden {
                    let hide_dist = self.hide_slide_distance_dip();
                    self.model.visible_slide.snap(hide_dist);
                    let canvas_w = px_to_dip(self.overlay_w_px, self.dpi);
                    let canvas_h = px_to_dip(self.overlay_h_px, self.dpi);
                    let (_, metrics) = self.model.update_and_layout(0.001, canvas_w, canvas_h);
                    if !self.surface_drawn_once || self.needs_render {
                        let effective_blur = self.effective_blur_enabled();
                        match self.renderer.draw(
                            &self.surface,
                            &self.model,
                            &metrics,
                            self.dock_hwnd,
                            WM_APP_DOCK_ICON_READY,
                            effective_blur,
                        ) {
                            Ok(()) => {
                                self.surface_drawn_once = true;
                                self.needs_render = false;
                            }
                            Err(e) => {
                                if self
                                    .surface
                                    .recover_after_error(self.dock_hwnd, e.code().0)
                                    .unwrap_or(false)
                                {
                                    self.renderer.clear_gpu_bitmaps();
                                    self.surface_drawn_once = false;
                                    self.last_visual_slide_px = f32::NAN;
                                    self.needs_render = true;
                                }
                            }
                        }
                    }
                    self.sync_visual_slide_offset();
                    if self.composition_blur.is_some() && self.effective_blur_enabled() {
                        if let Some(ref mut cb) = self.composition_blur {
                            cb.set_visible(false);
                        }
                        self.backdrop_shown = true;
                        unsafe {
                            defer_window_pos_pair(
                                (
                                    self.dock_hwnd,
                                    HWND_TOPMOST,
                                    0,
                                    0,
                                    0,
                                    0,
                                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                                ),
                                (
                                    self.backdrop_hwnd,
                                    self.dock_hwnd,
                                    self.overlay_x_px,
                                    self.overlay_y_px,
                                    self.overlay_w_px,
                                    self.overlay_h_px,
                                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                                ),
                            );
                        }
                    } else {
                        unsafe {
                            let _ = SetWindowPos(
                                self.dock_hwnd,
                                HWND_TOPMOST,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                        }
                        self.sync_backdrop_window(
                            metrics.pill_left,
                            metrics.pill_top,
                            metrics.pill_width,
                            metrics.pill_height,
                        );
                    }
                } else {
                    unsafe {
                        let _ = SetWindowPos(
                            self.dock_hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                }
                self.ensure_backdrop_below_dock();
                self.mark_slide_animating();
            }
            let slide_speed = self.model.config.dock.slide_speed
                * self.model.config.animations.effective_intensity();
            if (self.model.visible_slide.target - 0.0).abs() > 0.1 {
                self.model.visible_slide.config =
                    glass_core::SpringConfig::scaled_dock_hide(slide_speed, false);
                self.model.visible_slide.set_target(0.0);
                self.mark_slide_animating();
            }
        } else {
            // Immediately close DWM preview the moment Dock decides to hide so preview
            // NEVER lingers on screen after the Dock slides away!
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                if p.is_visible() {
                    p.hide();
                }
            }
            self.model.preview_visible = false;

            let hide_dist = self.hide_slide_distance_dip();
            if !self.dock_window_visible && !self.dock_slid_hidden {
                self.dock_slid_hidden = true;
                self.arm_edge_trigger(true);
            } else if self.dock_slid_hidden {
                // Re-arm bottom edge trigger (e.g. after returning from fullscreen game/video)
                self.arm_edge_trigger(true);
            } else if (self.model.visible_slide.target - hide_dist).abs() > 0.1 {
                let slide_speed = self.model.config.dock.slide_speed
                    * self.model.config.animations.effective_intensity();
                self.model.visible_slide.config =
                    glass_core::SpringConfig::scaled_dock_hide(slide_speed, true);
                self.model.visible_slide.set_target(hide_dist);
                self.mark_slide_animating();
            }
        }
    }

    fn sync_dock_viz_lease(&self) {
        let reduced_motion = !self.model.config.animations.enabled
            || self.model.config.animations.reduced_motion
            || self.battery_saver_active;
        let active = self.model.config.dock.enabled
            && self.model.config.dock.visualizer_beat_border
            && self.model.media_playing
            && !self.model.is_fullscreen_hidden
            && !self.dock_slid_hidden
            && !reduced_motion;
        audio_viz_set_client(VIZ_CLIENT_DOCK, active);
    }

    fn listens_for_beat(&self) -> bool {
        self.dock_beat_active() && !audio_viz_is_quiet()
    }

    fn dock_beat_active(&self) -> bool {
        let reduced_motion = !self.model.config.animations.enabled
            || self.model.config.animations.reduced_motion
            || self.battery_saver_active;
        self.model.config.dock.enabled
            && self.model.config.dock.visualizer_beat_border
            && self.model.media_playing
            && !self.model.is_fullscreen_hidden
            && !self.dock_slid_hidden
            && !reduced_motion
    }

    fn render_step(&mut self) {
        if self.model.is_fullscreen_hidden
            || !self.model.config.dock.enabled
            || self.dock_slid_hidden
        {
            self.sync_dock_viz_lease();
            // No more frames from here, so a preview on its way out has to go now.
            if let Some(preview) = self.preview.as_ref().filter(|p| p.is_animating()) {
                preview.hide_now();
            }
            self.animating = false;
            self.needs_render = false;
            return;
        }
        self.sync_dock_viz_lease();

        let now = Instant::now();
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;

        let canvas_w = px_to_dip(self.overlay_w_px, self.dpi);
        let canvas_h = px_to_dip(self.overlay_h_px, self.dpi);

        let (still_animating, content_animating, metrics) = self
            .model
            .update_and_layout_detailed(dt, canvas_w, canvas_h);
        let beat_pulsing =
            self.dock_beat_active() && glass_win_shell::audio_viz_beat_pulse() > 0.01;
        let content_needs_draw = !self.surface_drawn_once
            || self.needs_render
            || content_animating
            || beat_pulsing
            || self.rim_lit
            || self.renderer.has_ready_icons();

        if content_needs_draw {
            let effective_blur = self.effective_blur_enabled();
            match self.renderer.draw(
                &self.surface,
                &self.model,
                &metrics,
                self.dock_hwnd,
                WM_APP_DOCK_ICON_READY,
                effective_blur,
            ) {
                Ok(()) => {
                    self.surface_drawn_once = true;
                    self.rim_lit = beat_pulsing;
                }
                Err(e) => {
                    if self
                        .surface
                        .recover_after_error(self.dock_hwnd, e.code().0)
                        .unwrap_or(false)
                    {
                        self.renderer.clear_gpu_bitmaps();
                        self.surface_drawn_once = false;
                        self.last_visual_slide_px = f32::NAN;
                        self.needs_render = true;
                    }
                }
            }
        }
        self.sync_visual_slide_offset();
        self.sync_backdrop_window(
            metrics.pill_left,
            metrics.pill_top,
            metrics.pill_width,
            metrics.pill_height,
        );
        self.update_dwm_preview();
        if let Some(ref p) = self.preview {
            p.poll_watchdog_if_visible();
        }
        let preview_moving = self
            .preview
            .as_ref()
            .map(|p| p.step_frame())
            .unwrap_or(false);
        if let Some(ref p) = self.preview {
            self.model.preview_visible = p.is_visible();
        }

        // Between two beats the pulse is zero: keep listening until the music itself is quiet.
        self.animating = still_animating || self.listens_for_beat() || preview_moving;
        self.only_beat = !still_animating && !preview_moving;
        self.needs_render = false;

        // If auto-hide slide-out finished (or pill cleared bottom edge) -> hide dock & arm 4px edge trigger!
        let hide_dist = self.hide_slide_distance_dip();
        if self.model.visible_slide.target >= hide_dist - 1.0
            && (!still_animating || metrics.pill_top >= canvas_h + 2.0)
        {
            self.model.visible_slide.snap(hide_dist);
            self.animating = false;
            self.dock_slid_hidden = true;
            self.dock_window_visible = false;
            self.backdrop_shown = false;
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            self.cancel_backdrop_recreate();
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                p.hide();
            }
            self.model.preview_visible = false;
            if self.last_cache_prune.elapsed() >= Duration::from_secs(60) {
                self.prune_caches_now();
            }
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID);
                defer_window_pos_pair(
                    (
                        self.dock_hwnd,
                        HWND::default(),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW,
                    ),
                    (
                        self.backdrop_hwnd,
                        HWND::default(),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW,
                    ),
                );
            }
            self.arm_edge_trigger(true);
            return;
        }

        if !still_animating && !self.is_expanded {
            self.sync_dock_hit_region(false);
        }

        if !still_animating
            && self.model.mouse_x.is_none()
            && self.model.drop_hover_x.is_none()
            && self.is_expanded
        {
            // Shrink ONLY the hit-test region (no SetWindowPos, no swapchain resize, zero flicker!)
            self.is_expanded = false;
            self.sync_dock_hit_region(false);
        }
    }

    fn refresh_windows(&mut self) {
        self.refresh_windows_inner(false);
    }

    fn refresh_windows_inner(&mut self, force_redraw: bool) {
        if self.last_cache_prune.elapsed() >= Duration::from_secs(60) {
            self.prune_caches_now();
        }
        let fg_now = unsafe { GetForegroundWindow() };
        let fg_raw = fg_now.0 as isize;
        if fg_raw != self.last_fg_hwnd {
            self.last_fg_hwnd = fg_raw;
            if fg_raw != 0 {
                let mut fg_pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(fg_now, Some(&mut fg_pid));
                }
                if fg_pid != std::process::id() {
                    self.cancel_pending_preview();
                    if let Some(ref p) = self.preview {
                        p.hide();
                    }
                    self.model.preview_visible = false;
                }
            }
        }
        let fullscreen =
            self.model.config.dock.auto_hide_fullscreen && is_monitor_fullscreen(self.monitor_rect);
        let fs_changed = fullscreen != self.model.is_fullscreen_hidden;
        if fs_changed {
            self.model.is_fullscreen_hidden = fullscreen;
            if fullscreen {
                self.tracking_mouse = false;
                self.edge_revealed = false;
                self.model.set_mouse_position(None);
                self.cancel_pending_preview();
                if let Some(ref p) = self.preview {
                    p.hide();
                }
                self.model.preview_visible = false;
                self.prune_caches_now();
                glass_gfx::trim_gpu_memory();
            }
        }

        let mut live = enumerate_app_windows();
        let prev_on_desktop = self.on_desktop;
        let prev_max = self.has_maximized_or_overlapping;
        (self.on_desktop, self.has_maximized_or_overlapping) =
            check_desktop_and_dock_overlap_on_monitor(
                self.dock_resting_top_px(),
                self.monitor_rect,
            );
        // Settings gets an icon, but does not hide the Dock.
        live.extend(open_settings_window());

        let active_min_hwnds: Vec<isize> = live
            .iter()
            .filter(|w| w.is_minimized)
            .map(|w| w.hwnd)
            .collect();
        self.renderer.prune_minimized_thumbs(&active_min_hwnds);

        let items_changed = self.model.sync_windows(&live);
        let mut hover_reset = false;
        if !self.menu_open
            && !self.drag_active
            && (self.tracking_mouse || self.edge_revealed)
            && !self.is_cursor_in_dock_or_bottom_edge()
        {
            self.tracking_mouse = false;
            self.edge_revealed = false;
            self.model.set_mouse_position(None);
            hover_reset = true;
        }
        let prev_slide_target = self.model.visible_slide.target;
        let prev_hidden = self.dock_slid_hidden;
        self.evaluate_auto_hide();
        let hide_changed = prev_hidden != self.dock_slid_hidden
            || (prev_slide_target - self.model.visible_slide.target).abs() > 0.1
            || prev_on_desktop != self.on_desktop
            || prev_max != self.has_maximized_or_overlapping;

        // Only resize/repaint when visible items or hide state ACTUALLY changed -> zero idle twitching!
        if (force_redraw || items_changed || fs_changed || hide_changed || hover_reset)
            && !self.model.is_fullscreen_hidden
            && self.model.config.dock.enabled
            && !self.dock_slid_hidden
        {
            self.sync_overlay_bounds(self.is_expanded);
            self.mark_animating();
        }
        let desktop_transition = prev_on_desktop != self.on_desktop
            || prev_max != self.has_maximized_or_overlapping
            || fs_changed
            || hide_changed;
        if desktop_transition {
            self.schedule_backdrop_zorder_settle(380);
        }
    }

    /// Lightweight check for window move/resize/fullscreen changes without forcing a dock redraw.
    fn check_window_bounds_lightweight(&mut self) {
        if !self.model.config.dock.enabled {
            return;
        }
        if self.last_cache_prune.elapsed() >= Duration::from_secs(60) {
            self.prune_caches_now();
        }
        let fg_now = unsafe { GetForegroundWindow() };
        let fg_raw = fg_now.0 as isize;
        if fg_raw != self.last_fg_hwnd {
            self.last_fg_hwnd = fg_raw;
            if fg_raw != 0 {
                let mut fg_pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(fg_now, Some(&mut fg_pid));
                }
                if fg_pid != std::process::id() {
                    self.cancel_pending_preview();
                    if let Some(ref p) = self.preview {
                        p.hide();
                    }
                    self.model.preview_visible = false;
                }
            }
        }
        let fullscreen =
            self.model.config.dock.auto_hide_fullscreen && is_monitor_fullscreen(self.monitor_rect);
        if fullscreen != self.model.is_fullscreen_hidden {
            self.refresh_windows_inner(false);
            return;
        }
        if self.model.is_fullscreen_hidden || self.menu_open || self.drag_active {
            return;
        }
        let prev_on_desk = self.on_desktop;
        let prev_max_cov = self.has_maximized_or_overlapping;
        let (on_desk, max_cov) = check_desktop_and_dock_overlap_on_monitor(
            self.dock_resting_top_px(),
            self.monitor_rect,
        );
        let desktop_transition = on_desk != prev_on_desk || max_cov != prev_max_cov;
        if desktop_transition {
            self.on_desktop = on_desk;
            self.has_maximized_or_overlapping = max_cov;
            self.evaluate_auto_hide();
            self.schedule_backdrop_zorder_settle(380);
        }
    }

    fn sync_watchdog_timer(&mut self) {
        let desired = compute_dock_watchdog_interval_ms(
            self.model.config.dock.enabled,
            self.model.is_fullscreen_hidden,
            self.tracking_mouse,
            self.edge_revealed,
        );
        match (desired, self.watchdog_armed) {
            (Some(ms), false) => {
                unsafe {
                    let _ = SetTimer(self.dock_hwnd, TIMER_WATCHDOG_ID, ms, None);
                }
                self.watchdog_armed = true;
            }
            (None, true) => {
                unsafe {
                    let _ = KillTimer(self.dock_hwnd, TIMER_WATCHDOG_ID);
                }
                self.watchdog_armed = false;
            }
            _ => {}
        }
    }

    /// Adaptive hover/edge watchdog (only armed while hovering or edge-revealed; disarmed at idle).
    fn watchdog_tick(&mut self) {
        if self.taskbar_guard.is_hidden() {
            enforce_taskbar_hidden();
        }
        if !self.model.config.dock.enabled {
            self.sync_watchdog_timer();
            return;
        }
        self.recompute_display_metrics(false);
        if self.refresh_battery_saver_state() {
            self.mark_animating();
        }

        if self.last_cache_prune.elapsed() >= Duration::from_secs(60) {
            self.prune_caches_now();
        }
        let fg_now = unsafe { GetForegroundWindow() };
        let fg_raw = fg_now.0 as isize;
        if fg_raw != self.last_fg_hwnd {
            self.last_fg_hwnd = fg_raw;
            if fg_raw != 0 {
                let mut fg_pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(fg_now, Some(&mut fg_pid));
                }
                if fg_pid != std::process::id() {
                    self.cancel_pending_preview();
                    if let Some(ref p) = self.preview {
                        p.hide();
                    }
                    self.model.preview_visible = false;
                }
            }
        }
        let fullscreen =
            self.model.config.dock.auto_hide_fullscreen && is_monitor_fullscreen(self.monitor_rect);
        if fullscreen != self.model.is_fullscreen_hidden {
            self.refresh_windows_inner(false);
            self.sync_watchdog_timer();
            return;
        }
        if self.model.is_fullscreen_hidden {
            self.sync_watchdog_timer();
            return;
        }

        // Catch dropped WM_MOUSELEAVE or stuck edge_revealed
        if !self.menu_open
            && !self.drag_active
            && (self.tracking_mouse || self.edge_revealed)
            && !self.is_cursor_in_dock_or_bottom_edge()
        {
            self.tracking_mouse = false;
            self.edge_revealed = false;
            self.model.set_mouse_position(None);
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                p.schedule_hide_if_left();
            }
            self.evaluate_auto_hide();
            self.sync_watchdog_timer();
            self.mark_animating();
            return;
        }

        // Always heal any external Win32/DWM Z-order drift so backdrop never covers dock icons
        self.ensure_backdrop_below_dock();

        // Catch maximize/unmaximize/window-drag over dock
        if !self.dock_slid_hidden && !self.menu_open && !self.drag_active {
            let (on_desk, max_cov) = check_desktop_and_dock_overlap_on_monitor(
                self.dock_resting_top_px(),
                self.monitor_rect,
            );
            if on_desk != self.on_desktop || max_cov != self.has_maximized_or_overlapping {
                self.on_desktop = on_desk;
                self.has_maximized_or_overlapping = max_cov;
                self.evaluate_auto_hide();
            }
        }
        self.sync_watchdog_timer();
    }

    fn apply_config(&mut self, cfg: AppConfig) {
        let old_hide = self.model.config.dock.hide_windows_taskbar;
        let old_blur = self.effective_blur_enabled();
        let old_dark = self.model.config.theme.dark_mode;
        let old_enabled = self.model.config.dock.enabled;
        let old_mon_mode = self.model.config.dock.monitor_mode;
        let old_mon_idx = self.model.config.dock.monitor_index;
        let old_budget = self.model.config.performance.memory_budget();
        let system_buttons_changed = self.model.config.dock.show_start_button
            != cfg.dock.show_start_button
            || self.model.config.dock.show_launchpad_button != cfg.dock.show_launchpad_button
            || self.model.config.dock.show_search_button != cfg.dock.show_search_button;
        let dark = cfg.theme.dark_mode;
        let enabled = cfg.dock.enabled;
        let reenable_tx =
            plan_dock_enabled_transition(old_enabled, enabled, self.model.is_fullscreen_hidden);
        let monitor_changed =
            old_mon_mode != cfg.dock.monitor_mode || old_mon_idx != cfg.dock.monitor_index;
        if system_buttons_changed {
            self.press_origin_item_idx = None;
            self.reorder_candidate_pinned_idx = None;
            self.reorder_dragging = false;
            self.reorder_moved = false;
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_hit_rgn_px = None;
        }
        if !cfg.dock.enabled {
            // Never strand Windows taskbar hidden when the user disables GlassShell Dock.
            self.taskbar_guard.set_hidden(false);
        } else if old_hide != cfg.dock.hide_windows_taskbar
            || reenable_tx.map(|t| t.sync_taskbar_hidden).unwrap_or(false)
        {
            self.taskbar_guard.set_hidden(cfg.dock.hide_windows_taskbar);
        }
        let slide_closing = self.model.visible_slide.target > self.model.visible_slide.value;
        self.model.visible_slide.config = glass_core::SpringConfig::scaled_dock_hide(
            cfg.dock.slide_speed * cfg.animations.effective_intensity(),
            slide_closing,
        );
        self.model.config = cfg;
        let budget = self.model.config.performance.memory_budget();
        if old_budget != budget {
            self.renderer.update_memory_budget(budget);
        }
        self.refresh_battery_saver_state();
        let blur = self.effective_blur_enabled();
        let backdrop_dirty = old_blur != blur || old_dark != dark || old_enabled != enabled;
        if self.composition_blur.is_none() && backdrop_dirty {
            apply_backdrop_ex(
                self.backdrop_hwnd,
                if blur {
                    BackdropStyle::BlurBehind
                } else {
                    BackdropStyle::None
                },
                dark,
                true,
            );
        } else if !blur {
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            if self.backdrop_shown {
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.backdrop_shown = false;
        }
        if let Some(ref p) = self.preview {
            p.update_settings_themed_ex(&self.model.config.dock, &self.model.config.theme, blur);
            p.set_language(glass_win_shell::detect_os_lang(
                &self.model.config.general.language,
            ));
        }
        if backdrop_dirty {
            unsafe {
                if !enabled {
                    if let Some(ref mut cb) = self.composition_blur {
                        cb.set_visible(false);
                    }
                    self.backdrop_shown = false;
                    self.dock_window_visible = false;
                    self.tracking_mouse = false;
                    self.edge_revealed = false;
                    if self.watchdog_armed {
                        let _ = KillTimer(self.dock_hwnd, TIMER_WATCHDOG_ID);
                        self.watchdog_armed = false;
                    }
                    let _ = ShowWindow(self.dock_hwnd, SW_HIDE);
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                    glass_gfx::trim_gpu_memory();
                } else if let Some(tx) = reenable_tx {
                    if tx.clear_slid_hidden {
                        self.dock_slid_hidden = false;
                    }
                    if tx.force_edge_reveal {
                        self.edge_revealed = true;
                    }
                    self.backdrop_shown = false;
                    self.last_pill_rect_px = (0, 0, 0, 0);
                    self.last_pill_radius_px = 0;
                    if tx.show_immediately {
                        self.dock_window_visible = true;
                        let anim_on = self.model.config.animations.enabled
                            && !self.model.config.animations.reduced_motion;
                        if anim_on {
                            let hide_dist = self.hide_slide_distance_dip();
                            self.model.visible_slide.snap(hide_dist);
                        } else {
                            self.model.visible_slide.snap(0.0);
                        }
                        self.model.visible_slide.set_target(0.0);
                        let _ = SetWindowPos(
                            self.dock_hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                } else if !self.model.is_fullscreen_hidden && !self.dock_slid_hidden {
                    self.dock_window_visible = true;
                    let _ = ShowWindow(self.dock_hwnd, SW_SHOWNOACTIVATE);
                    if blur && self.composition_blur.is_none() {
                        let _ = ShowWindow(self.backdrop_hwnd, SW_SHOWNOACTIVATE);
                    } else if !blur {
                        let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                    }
                }
            }
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
        }
        if !enabled || !blur {
            self.cancel_backdrop_recreate();
        }
        if monitor_changed {
            self.recompute_display_metrics(true);
            self.schedule_backdrop_recreate(180);
        } else {
            self.sync_bottom_appbar();
            self.refresh_windows_inner(true);
        }
        // Turning the Dock off or changing its screen mode also adds or removes the strips.
        self.sync_follow_sensors();
        if let Some(tx) = reenable_tx {
            if tx.show_immediately {
                self.sync_overlay_bounds(false);
                self.mark_animating();
                self.render_step();
            }
        }
    }

    fn capture_minimized_thumb_if_enabled(&mut self, hwnd: isize) {
        if !self.model.config.dock.show_minimized_windows || self.model.is_fullscreen_hidden {
            return;
        }
        if let Some(snap) = capture_window_snapshot(hwnd, 240, 160) {
            self.renderer
                .store_minimized_snapshot(&self.surface, hwnd, &snap);
        }
    }

    fn take_left_click_action(&mut self, x_dip: f32, y_dip: f32) -> DockClickAction {
        if let Some(idx) = self.model.hit_test_icon(x_dip, y_dip) {
            self.model.trigger_bounce(idx);
            self.mark_animating();

            let item = self.model.items[idx].clone();
            match &item.kind {
                DockItemKind::StartMenu => DockClickAction::StartMenu,
                DockItemKind::Launchpad => DockClickAction::Launchpad,
                DockItemKind::Search => DockClickAction::Search,
                DockItemKind::Calendar => DockClickAction::Calendar,
                DockItemKind::RecycleBin => DockClickAction::RecycleBin,
                DockItemKind::MinimizedWindow { hwnd, .. } => {
                    self.schedule_backdrop_zorder_settle(380);
                    DockClickAction::ActivateWindow(*hwnd)
                }
                DockItemKind::Pinned { path, args, .. } => {
                    self.schedule_backdrop_zorder_settle(380);
                    if item.windows.len() > 1 {
                        if let Some(pos) = item.windows.iter().position(|w| w.is_active) {
                            let next = &item.windows[(pos + 1) % item.windows.len()];
                            return DockClickAction::FocusWindow(next.hwnd);
                        }
                    }
                    if let Some(hwnd) = item.primary_hwnd() {
                        if item.is_active() {
                            self.capture_minimized_thumb_if_enabled(hwnd);
                        }
                        DockClickAction::ActivateWindow(hwnd)
                    } else {
                        DockClickAction::LaunchApp {
                            path: path.clone(),
                            args: args.clone(),
                        }
                    }
                }
                DockItemKind::RunningApp { .. } => {
                    if item.windows.len() > 1 {
                        if let Some(pos) = item.windows.iter().position(|w| w.is_active) {
                            let next = &item.windows[(pos + 1) % item.windows.len()];
                            self.schedule_backdrop_zorder_settle(380);
                            return DockClickAction::FocusWindow(next.hwnd);
                        }
                    }
                    if let Some(hwnd) = item.primary_hwnd() {
                        if item.is_active() {
                            self.capture_minimized_thumb_if_enabled(hwnd);
                        }
                        self.schedule_backdrop_zorder_settle(380);
                        DockClickAction::ActivateWindow(hwnd)
                    } else {
                        DockClickAction::None
                    }
                }
                DockItemKind::Separator | DockItemKind::UserSeparator { .. } => {
                    DockClickAction::None
                }
            }
        } else {
            DockClickAction::None
        }
    }

    fn take_middle_click_action(&mut self, x_dip: f32, y_dip: f32) -> DockClickAction {
        if let Some(idx) = self.model.hit_test_context_item(x_dip, y_dip) {
            let item = self.model.items[idx].clone();
            match &item.kind {
                DockItemKind::Pinned { path, args, .. } => {
                    self.model.trigger_bounce(idx);
                    self.mark_animating();
                    DockClickAction::LaunchApp {
                        path: path.clone(),
                        args: args.clone(),
                    }
                }
                // Our own icon is Settings: a second copy of the shell would only exit.
                DockItemKind::RunningApp { .. } if dock_item_is_own(&item) => DockClickAction::None,
                DockItemKind::RunningApp { exe_path } => {
                    let target = item
                        .primary_hwnd()
                        .and_then(|hwnd| item.windows.iter().find(|w| w.hwnd == hwnd))
                        .or_else(|| item.windows.first())
                        .map(|w| crate::model::resolve_canonical_window_app(w).2);
                    if let Some(pin) = target {
                        if !pin.path.is_empty() {
                            self.model.trigger_bounce(idx);
                            self.mark_animating();
                            return DockClickAction::LaunchApp {
                                path: pin.path,
                                args: pin.args,
                            };
                        }
                    } else if !exe_path.is_empty() {
                        self.model.trigger_bounce(idx);
                        self.mark_animating();
                        return DockClickAction::LaunchApp {
                            path: exe_path.clone(),
                            args: String::new(),
                        };
                    }
                    DockClickAction::None
                }
                DockItemKind::RecycleBin => {
                    self.model.trigger_bounce(idx);
                    self.mark_animating();
                    DockClickAction::RecycleBin
                }
                _ => DockClickAction::None,
            }
        } else {
            DockClickAction::None
        }
    }

    fn handle_drag_over_screen(&mut self, screen_x: i32) {
        self.drag_active = true;
        self.edge_revealed = true;
        self.cancel_pending_preview();
        if let Some(ref p) = self.preview {
            p.hide();
        }
        self.model.preview_visible = false;
        self.sync_overlay_bounds(true);
        self.evaluate_auto_hide();
        let x_dip = px_to_dip(screen_x - self.overlay_x_px, self.dpi);
        self.model.set_mouse_position(Some(x_dip));

        // Detect whether cursor is hovering directly over a Dock app icon during OLE drag
        let hit_item_idx = self.model.items.iter().enumerate().find_map(|(i, it)| {
            if it.is_separator() {
                return None;
            }
            let half = (it.layout_size * 0.50).max(18.0);
            ((x_dip - it.layout_cx).abs() <= half).then_some(i)
        });
        self.model.drop_target_item_idx = hit_item_idx;

        let hover_is_running_app = hit_item_idx
            .and_then(|i| self.model.items.get(i))
            .map(|it| {
                it.is_running()
                    || matches!(
                        it.kind,
                        DockItemKind::MinimizedWindow { .. }
                            | DockItemKind::Pinned { .. }
                            | DockItemKind::RunningApp { .. }
                    )
            })
            .unwrap_or(false);

        // Only show pin-insertion gap bar when NOT hovering squarely over a running app
        self.model.drop_hover_x = if hover_is_running_app {
            None
        } else {
            Some(x_dip)
        };

        if hit_item_idx != self.drag_hover_item_idx {
            self.drag_hover_item_idx = hit_item_idx;
            self.drag_hover_activated_idx = None;
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_DRAG_ACTIVATE_ID);
            }
            if let Some(idx) = hit_item_idx {
                if let Some(it) = self.model.items.get(idx) {
                    let has_window = it.primary_hwnd().is_some()
                        || matches!(it.kind, DockItemKind::MinimizedWindow { .. });
                    if has_window {
                        unsafe {
                            let _ = SetTimer(
                                self.dock_hwnd,
                                TIMER_DRAG_ACTIVATE_ID,
                                DRAG_HOVER_ACTIVATE_MS,
                                None,
                            );
                        }
                    }
                }
            }
        }
        self.mark_animating();
    }

    fn fire_drag_hover_activate(&mut self) {
        if !self.drag_active {
            return;
        }
        let Some(idx) = self.drag_hover_item_idx else {
            return;
        };
        if self.drag_hover_activated_idx == Some(idx) {
            return;
        }
        let Some(item) = self.model.items.get(idx).cloned() else {
            return;
        };
        let target_hwnd = match &item.kind {
            DockItemKind::MinimizedWindow { hwnd, .. } => Some(*hwnd),
            _ => item.primary_hwnd(),
        };
        if let Some(hwnd) = target_hwnd {
            self.drag_hover_activated_idx = Some(idx);
            self.model.trigger_bounce(idx);
            self.mark_animating();
            restore_and_focus_window(hwnd);
        }
    }

    fn handle_drag_leave(&mut self) {
        self.drag_active = false;
        self.drag_hover_item_idx = None;
        self.drag_hover_activated_idx = None;
        self.model.drop_target_item_idx = None;
        self.model.drop_hover_x = None;
        self.model.set_mouse_position(None);
        unsafe {
            let _ = KillTimer(self.dock_hwnd, TIMER_DRAG_ACTIVATE_ID);
        }
        self.mark_animating();
        if self.model.config.dock.auto_hide || self.model.config.dock.auto_hide_maximized {
            let delay = self.model.config.dock.auto_hide_delay_ms.clamp(80, 1500);
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID, delay, None);
            }
        }
    }

    fn handle_dropped_paths(&mut self, screen_x: i32, paths: Vec<String>) {
        self.drag_active = false;
        self.drag_state.on_drop();
        self.drag_hover_item_idx = None;
        self.drag_hover_activated_idx = None;
        unsafe {
            let _ = KillTimer(self.dock_hwnd, TIMER_DRAG_ACTIVATE_ID);
        }
        let x_dip = px_to_dip(screen_x - self.overlay_x_px, self.dpi);
        self.model.drop_hover_x = None;
        self.model.set_mouse_position(None);

        // If dropped directly onto an existing app icon with document/media/folder files
        // (i.e. not pinning a new .exe/.lnk shortcut), open those files directly in that app!
        let all_pin_shortcuts = !paths.is_empty()
            && paths.iter().all(|p| {
                let lower = p.to_ascii_lowercase();
                lower.ends_with(".exe") || lower.ends_with(".lnk") || lower.ends_with(".url")
            });

        let direct_hit_app = self.model.items.iter().enumerate().find_map(|(i, it)| {
            let half = (it.layout_size * 0.50).max(18.0);
            if (x_dip - it.layout_cx).abs() > half {
                return None;
            }
            match &it.kind {
                DockItemKind::Pinned { path, .. } if !path.is_empty() => Some((i, path.clone())),
                DockItemKind::RunningApp { exe_path } if !exe_path.is_empty() => {
                    Some((i, exe_path.clone()))
                }
                _ => None,
            }
        });

        if !all_pin_shortcuts {
            if let Some((idx, app_exe)) = direct_hit_app {
                self.model.trigger_bounce(idx);
                self.mark_animating();
                open_paths_with_app(&app_exe, &paths);
                if self.model.config.dock.auto_hide || self.model.config.dock.auto_hide_maximized {
                    let delay = self.model.config.dock.auto_hide_delay_ms.clamp(120, 1500);
                    unsafe {
                        let _ = SetTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID, delay, None);
                    }
                }
                return;
            }
        }

        let mut insert_idx = self.model.drop_insert_pinned_index(x_dip);

        let mut added_any = false;
        let mut bounce_entries = Vec::new();
        for raw in paths {
            if let Some(resolved) = resolve_dropped_path(&raw) {
                let entry = PinnedApp {
                    name: resolved.name,
                    path: resolved.path,
                    args: resolved.args,
                    icon_path: resolved.icon_path,
                    aumid: resolved.aumid,
                };
                if self
                    .model
                    .pin_app_entry(entry.clone(), Some(insert_idx))
                    .is_some()
                {
                    added_any = true;
                    insert_idx += 1;
                    bounce_entries.push(entry);
                }
            }
        }

        if added_any {
            trigger_haptic(HapticCue::Snap);
            let cfg = self.model.config.clone();
            self.refresh_windows();
            // Bounce newly pinned icons for joyful macOS feedback!
            for be in &bounce_entries {
                if let Some(i) = self.model.items.iter().position(|it| {
                    matches!(
                        &it.kind,
                        DockItemKind::Pinned { path, args, aumid }
                            if crate::model::pinned_entries_match(
                                &PinnedApp {
                                    name: String::new(),
                                    path: path.clone(),
                                    args: args.clone(),
                                    icon_path: None,
                                    aumid: aumid.clone(),
                                },
                                be,
                            )
                    )
                }) {
                    self.model.trigger_bounce(i);
                }
            }
            self.mark_animating();
            (self.action_callback)(DockAction::ConfigChanged(cfg));
        } else {
            self.mark_animating();
        }

        if self.model.config.dock.auto_hide || self.model.config.dock.auto_hide_maximized {
            let delay = self.model.config.dock.auto_hide_delay_ms.clamp(120, 1500);
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID, delay, None);
            }
        }
    }

    fn prepare_context_menu(
        &mut self,
        x_dip: f32,
        y_dip: f32,
    ) -> (
        i32,
        i32,
        ThemeConfig,
        bool,
        Option<crate::model::DockItem>,
        Vec<PopoverEntry>,
    ) {
        if let Some(ref mut p) = self.preview {
            p.hide();
        }

        let hit_idx = if x_dip >= 0.0 {
            self.model.hit_test_context_item(x_dip, y_dip)
        } else {
            None
        };
        let hit_item = hit_idx.and_then(|i| self.model.items.get(i).cloned());

        let (anchor_x, anchor_y) = if let Some(ref item) = hit_item {
            let ax = self.overlay_x_px + dip_to_px(item.layout_cx, self.dpi);
            let dock_top_dip = if self.last_pill_rect_dip.2 > 1.0 {
                self.last_pill_rect_dip.1
            } else {
                px_to_dip(self.overlay_h_px, self.dpi)
                    - self.model.config.dock.bottom_margin
                    - (self.model.fit().icon_size + self.model.config.dock.padding_y * 2.0 + 4.0)
            };
            let hovered_icon_top_dip = (!item.is_separator() && item.layout_size > 1.0)
                .then_some(item.layout_bottom - item.layout_size);
            let ay_dip = compute_dock_menu_anchor_y_dip(dock_top_dip, hovered_icon_top_dip);
            let ay = self.overlay_y_px + dip_to_px(ay_dip, self.dpi);
            (ax, ay)
        } else {
            let mut pt = windows::Win32::Foundation::POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            // A disabled Dock never gets overlay bounds, so there is no top edge to clear.
            let dock_top_px = self.model.config.dock.enabled.then(|| {
                self.overlay_y_px
                    + dip_to_px(
                        if self.last_pill_rect_dip.2 > 1.0 {
                            self.last_pill_rect_dip.1
                        } else {
                            px_to_dip(self.overlay_h_px, self.dpi)
                                - self.model.config.dock.bottom_margin
                                - (self.model.fit().icon_size
                                    + self.model.config.dock.padding_y * 2.0
                                    + 4.0)
                        },
                        self.dpi,
                    )
            });
            let gap_px = dip_to_px(10.0, self.dpi);
            (
                pt.x,
                compute_dock_free_menu_anchor_y_px(pt.y, dock_top_px, gap_px),
            )
        };

        let theme = self.model.config.theme.clone();
        let lang = glass_win_shell::detect_os_lang(&self.model.config.general.language);

        // Menu 1 — `Start` (`Win+X`) & Menu 2 — `Launchpad`: share the exact same Win+X entries
        // and single command dispatcher (`is_winx = true`) so both menus stay 100% in sync.
        if let Some(ref item) = hit_item {
            if matches!(item.kind, DockItemKind::StartMenu) {
                let has_wt = find_windows_terminal_exe().is_some();
                let entries = build_start_winx_menu(lang, has_wt);
                return (anchor_x, anchor_y, theme, true, hit_item, entries);
            }
            if matches!(item.kind, DockItemKind::Launchpad) {
                let has_wt = find_windows_terminal_exe().is_some();
                let entries = build_launchpad_menu(lang, has_wt);
                return (anchor_x, anchor_y, theme, true, hit_item, entries);
            }
        }

        let mut entries = Vec::new();
        if let Some(ref item) = hit_item {
            match &item.kind {
                DockItemKind::Pinned { .. } => {
                    let has_real_path = dock_item_has_real_file_path(item);
                    if item.is_running() {
                        // Menu 4a — Running Pinned App
                        if item.windows.len() > 1 {
                            for (wi, w) in
                                item.windows.iter().take(MAX_WINDOW_MENU_ITEMS).enumerate()
                            {
                                let title = if w.title.trim().is_empty() {
                                    item.label.clone()
                                } else {
                                    menu_label(&w.title)
                                };
                                entries.push(PopoverEntry::action(
                                    CMD_ACTIVATE_WIN_BASE + wi,
                                    title,
                                    None,
                                    w.is_active,
                                    false,
                                ));
                            }
                            entries.push(PopoverEntry::action(
                                CMD_CLOSE_ALL_WINS,
                                format!(
                                    "{} ({})",
                                    lang.t("dock.close_all_windows"),
                                    item.windows.len()
                                ),
                                None,
                                false,
                                false,
                            ));
                            entries.push(PopoverEntry::Separator);
                        }
                        entries.push(PopoverEntry::action(
                            CMD_ACTIVATE,
                            lang.t("dock.show_minimize"),
                            None,
                            false,
                            false,
                        ));
                        let is_aot = item.primary_hwnd().is_some_and(is_window_topmost);
                        entries.push(PopoverEntry::action(
                            CMD_TOGGLE_ALWAYS_ON_TOP,
                            lang.t("dock.always_on_top"),
                            Some("Win+Ctrl+T"),
                            is_aot,
                            false,
                        ));
                        entries.push(PopoverEntry::action(
                            CMD_LAUNCH_NEW,
                            lang.t("dock.new_window"),
                            None,
                            false,
                            false,
                        ));
                        entries.push(PopoverEntry::action(
                            CMD_HIDE_TO_TRAY,
                            lang.t("dock.hide_to_tray"),
                            None,
                            false,
                            false,
                        ));
                        entries.push(PopoverEntry::Separator);
                        if has_real_path {
                            entries.push(PopoverEntry::action(
                                CMD_OPEN_LOCATION,
                                lang.t("lp.open_location"),
                                None,
                                false,
                                false,
                            ));
                            entries.push(PopoverEntry::action(
                                CMD_RUN_AS_ADMIN,
                                lang.t("lp.run_admin"),
                                None,
                                false,
                                false,
                            ));
                        }
                        entries.push(PopoverEntry::action(
                            CMD_PIN_TOGGLE,
                            lang.t("dock.remove_from_dock"),
                            None,
                            false,
                            false,
                        ));
                        entries.push(PopoverEntry::Separator);
                        entries.push(PopoverEntry::action(
                            CMD_CLOSE_WIN,
                            lang.t("dock.close_window"),
                            None,
                            false,
                            false,
                        ));
                        if dock_item_can_force_quit(item) {
                            entries.push(PopoverEntry::action(
                                CMD_FORCE_QUIT,
                                lang.t("dock.force_quit"),
                                None,
                                false,
                                true,
                            ));
                        }
                    } else {
                        // Menu 4b — Pinned Non-Running App
                        entries.push(PopoverEntry::action(
                            CMD_LAUNCH_NEW,
                            lang.t("common.open_verb"),
                            None,
                            false,
                            false,
                        ));
                        if has_real_path {
                            entries.push(PopoverEntry::action(
                                CMD_RUN_AS_ADMIN,
                                lang.t("lp.run_admin"),
                                None,
                                false,
                                false,
                            ));
                            entries.push(PopoverEntry::action(
                                CMD_OPEN_LOCATION,
                                lang.t("lp.open_location"),
                                None,
                                false,
                                false,
                            ));
                        }
                        entries.push(PopoverEntry::Separator);
                        entries.push(PopoverEntry::action(
                            CMD_PIN_TOGGLE,
                            lang.t("dock.remove_from_dock"),
                            None,
                            false,
                            true,
                        ));
                    }
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                DockItemKind::RunningApp { .. } => {
                    let has_real_path = dock_item_has_real_file_path(item);
                    if item.windows.len() > 1 {
                        for (wi, w) in item.windows.iter().take(MAX_WINDOW_MENU_ITEMS).enumerate() {
                            let title = if w.title.trim().is_empty() {
                                item.label.clone()
                            } else if w.title.chars().count() > 42 {
                                let mut s: String = w.title.chars().take(41).collect();
                                s.push('…');
                                s
                            } else {
                                w.title.clone()
                            };
                            entries.push(PopoverEntry::action(
                                CMD_ACTIVATE_WIN_BASE + wi,
                                title,
                                None,
                                w.is_active,
                                false,
                            ));
                        }
                        entries.push(PopoverEntry::action(
                            CMD_CLOSE_ALL_WINS,
                            format!(
                                "{} ({})",
                                lang.t("dock.close_all_windows"),
                                item.windows.len()
                            ),
                            None,
                            false,
                            false,
                        ));
                        entries.push(PopoverEntry::Separator);
                    }
                    entries.push(PopoverEntry::action(
                        CMD_ACTIVATE,
                        lang.t("dock.show_minimize"),
                        None,
                        false,
                        false,
                    ));
                    let is_aot = item.primary_hwnd().is_some_and(is_window_topmost);
                    entries.push(PopoverEntry::action(
                        CMD_TOGGLE_ALWAYS_ON_TOP,
                        lang.t("dock.always_on_top"),
                        Some("Win+Ctrl+T"),
                        is_aot,
                        false,
                    ));
                    if dock_item_executable_path(item).is_some() {
                        entries.push(PopoverEntry::action(
                            CMD_LAUNCH_NEW,
                            lang.t("dock.new_window"),
                            None,
                            false,
                            false,
                        ));
                    }
                    entries.push(PopoverEntry::action(
                        CMD_HIDE_TO_TRAY,
                        lang.t("dock.hide_to_tray"),
                        None,
                        false,
                        false,
                    ));
                    entries.push(PopoverEntry::Separator);
                    if has_real_path {
                        entries.push(PopoverEntry::action(
                            CMD_OPEN_LOCATION,
                            lang.t("lp.open_location"),
                            None,
                            false,
                            false,
                        ));
                        entries.push(PopoverEntry::action(
                            CMD_RUN_AS_ADMIN,
                            lang.t("lp.run_admin"),
                            None,
                            false,
                            false,
                        ));
                    }
                    entries.push(PopoverEntry::action(
                        CMD_PIN_TOGGLE,
                        lang.t("dock.keep_in_dock"),
                        None,
                        false,
                        false,
                    ));
                    entries.push(PopoverEntry::Separator);
                    entries.push(PopoverEntry::action(
                        CMD_CLOSE_WIN,
                        lang.t("dock.close_window"),
                        None,
                        false,
                        false,
                    ));
                    if dock_item_can_force_quit(item) {
                        entries.push(PopoverEntry::action(
                            CMD_FORCE_QUIT,
                            lang.t("dock.force_quit"),
                            None,
                            false,
                            true,
                        ));
                    }
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                DockItemKind::MinimizedWindow { .. } => {
                    let has_real_path = dock_item_has_real_file_path(item);
                    entries.push(PopoverEntry::action(
                        CMD_ACTIVATE,
                        lang.t("dock.restore_window"),
                        None,
                        false,
                        false,
                    ));
                    let is_aot = item.primary_hwnd().is_some_and(is_window_topmost);
                    entries.push(PopoverEntry::action(
                        CMD_TOGGLE_ALWAYS_ON_TOP,
                        lang.t("dock.always_on_top"),
                        Some("Win+Ctrl+T"),
                        is_aot,
                        false,
                    ));
                    entries.push(PopoverEntry::action(
                        CMD_HIDE_TO_TRAY,
                        lang.t("dock.hide_to_tray"),
                        None,
                        false,
                        false,
                    ));
                    if has_real_path {
                        entries.push(PopoverEntry::Separator);
                        entries.push(PopoverEntry::action(
                            CMD_OPEN_LOCATION,
                            lang.t("lp.open_location"),
                            None,
                            false,
                            false,
                        ));
                    }
                    entries.push(PopoverEntry::Separator);
                    entries.push(PopoverEntry::action(
                        CMD_CLOSE_WIN,
                        lang.t("dock.close_window"),
                        None,
                        false,
                        false,
                    ));
                    if dock_item_can_force_quit(item) {
                        entries.push(PopoverEntry::action(
                            CMD_FORCE_QUIT,
                            lang.t("dock.force_quit"),
                            None,
                            false,
                            true,
                        ));
                    }
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                DockItemKind::Search => {
                    // Menu 3 — `Spotlight`
                    return (
                        anchor_x,
                        anchor_y,
                        theme,
                        false,
                        hit_item,
                        build_spotlight_menu(lang),
                    );
                }
                DockItemKind::RecycleBin => {
                    entries.push(PopoverEntry::action(
                        CMD_ACTIVATE,
                        lang.t("dock.open_trash"),
                        None,
                        false,
                        false,
                    ));
                    entries.push(PopoverEntry::Separator);
                    entries.push(PopoverEntry::action(
                        CMD_EMPTY_RECYCLE_BIN,
                        lang.t("tb.empty_trash"),
                        None,
                        false,
                        true,
                    ));
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                _ => {}
            }
        }

        // Menu 5 — Dock Empty Space / Separator (`Visibility ▸`, `Hover Magnification`, `+ Add Item ▸`, ...)
        let on_separator = matches!(
            hit_item.as_ref().map(|i| &i.kind),
            Some(DockItemKind::UserSeparator { .. })
        );
        let vis_always =
            !self.model.config.dock.auto_hide && !self.model.config.dock.auto_hide_maximized;
        let vis_max =
            !self.model.config.dock.auto_hide && self.model.config.dock.auto_hide_maximized;
        let vis_auto = self.model.config.dock.auto_hide;
        let visibility_items = vec![
            PopoverEntry::action(
                CMD_VIS_ALWAYS,
                lang.t("dock.vis_always"),
                None,
                vis_always,
                false,
            ),
            PopoverEntry::action(
                CMD_VIS_MAXIMIZED,
                lang.t("dock.vis_maximized"),
                None,
                vis_max,
                false,
            ),
            PopoverEntry::action(
                CMD_VIS_AUTOHIDE,
                lang.t("dock.vis_auto"),
                None,
                vis_auto,
                false,
            ),
        ];
        let add_items = vec![
            PopoverEntry::action(
                CMD_ADD_START,
                lang.t("dock.start_menu"),
                None,
                self.model.config.dock.show_start_button,
                false,
            ),
            PopoverEntry::action(
                CMD_ADD_LAUNCHPAD,
                lang.t("set.launchpad_title"),
                None,
                self.model.config.dock.show_launchpad_button,
                false,
            ),
            PopoverEntry::action(
                CMD_ADD_SPOTLIGHT,
                "Spotlight",
                None,
                self.model.config.dock.show_search_button,
                false,
            ),
            PopoverEntry::action(
                CMD_ADD_SEPARATOR,
                lang.t("dock.separator"),
                None,
                false,
                false,
            ),
        ];
        let mag_on = self.model.config.dock.max_icon_size > self.model.config.dock.icon_size + 1.0;

        entries.push(PopoverEntry::submenu(
            lang.t("settings.dock_visibility"),
            visibility_items,
        ));
        entries.push(PopoverEntry::action(
            CMD_TOGGLE_MAGNIFICATION,
            lang.t("dock_cfg.magnification"),
            None,
            mag_on,
            false,
        ));
        entries.push(PopoverEntry::submenu(lang.t("dock.add_item"), add_items));
        if on_separator {
            entries.push(PopoverEntry::action(
                CMD_REMOVE_SEPARATOR,
                lang.t("dock.remove_sep"),
                None,
                false,
                true,
            ));
        }
        entries.push(PopoverEntry::action(
            CMD_OPEN_DOCK_SETTINGS,
            lang.t("dock.dock_settings"),
            None,
            false,
            false,
        ));
        entries.push(PopoverEntry::Separator);
        entries.push(PopoverEntry::action(
            CMD_OPEN_WIDGETS,
            lang.t("widgets.menu_open"),
            None,
            false,
            false,
        ));
        entries.push(PopoverEntry::action(
            CMD_SHOW_DESKTOP,
            lang.t("dock.show_desktop"),
            None,
            false,
            false,
        ));
        entries.push(PopoverEntry::Separator);
        entries.push(PopoverEntry::action(
            CMD_TOGGLE_TASKBAR,
            if self.taskbar_guard.is_hidden() {
                lang.t("dock.show_taskbar")
            } else {
                lang.t("dock.hide_taskbar")
            },
            None,
            false,
            false,
        ));
        entries.push(PopoverEntry::action(
            CMD_OPEN_SETTINGS,
            lang.t("dock.settings_menu"),
            None,
            false,
            false,
        ));
        entries.push(PopoverEntry::action(
            CMD_DISABLE_DOCK,
            if self.model.config.dock.enabled {
                lang.t("dock.disable_dock")
            } else {
                lang.t("dock.enable_dock")
            },
            None,
            false,
            self.model.config.dock.enabled,
        ));

        (anchor_x, anchor_y, theme, false, hit_item, entries)
    }

    /// Applies Dock-state-only context menu commands while returning any deferred `DockAction`
    /// so external callbacks and Win32 operations always execute after dropping the `HOST` borrow.
    fn execute_menu_command_state_only(
        &mut self,
        cmd_id: usize,
        hit_item: Option<crate::model::DockItem>,
    ) -> Option<DockAction> {
        match cmd_id {
            CMD_PIN_TOGGLE => {
                let item = hit_item?;
                match item.kind {
                    DockItemKind::Pinned { path, args, aumid } => {
                        self.model.unpin_app_entry(&path, &args, aumid.as_deref());
                        trigger_haptic(HapticCue::Snap);
                        let cfg = self.model.config.clone();
                        self.refresh_windows();
                        Some(DockAction::ConfigChanged(cfg))
                    }
                    DockItemKind::RunningApp { ref exe_path } => {
                        let pin_opt = item
                            .primary_hwnd()
                            .and_then(|hwnd| item.windows.iter().find(|w| w.hwnd == hwnd))
                            .or_else(|| item.windows.first())
                            .map(|w| crate::model::resolve_canonical_window_app(w).2)
                            .filter(|p| !p.path.is_empty());
                        if let Some(pin) = pin_opt {
                            self.model.pin_app_entry(pin, None);
                        } else if !exe_path.is_empty() {
                            self.model.pin_app(item.label, exe_path.clone());
                        } else {
                            return None;
                        }
                        trigger_haptic(HapticCue::Snap);
                        let cfg = self.model.config.clone();
                        self.refresh_windows();
                        Some(DockAction::ConfigChanged(cfg))
                    }
                    _ => None,
                }
            }
            CMD_ADD_SEPARATOR => {
                let insert_after = hit_item.and_then(|item| {
                    if let DockItemKind::Pinned { path, args, aumid } = item.kind {
                        let probe = PinnedApp {
                            name: String::new(),
                            path,
                            args,
                            icon_path: None,
                            aumid,
                        };
                        self.model
                            .config
                            .dock
                            .pinned_apps
                            .iter()
                            .position(|p| crate::model::pinned_entries_match(p, &probe))
                    } else if let DockItemKind::UserSeparator { pinned_idx } = item.kind {
                        Some(pinned_idx)
                    } else {
                        None
                    }
                });
                apply_dock_add_item_cmd(&mut self.model.config, CMD_ADD_SEPARATOR, insert_after);
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.refresh_windows_inner(true);
                Some(DockAction::ConfigChanged(cfg))
            }
            CMD_REMOVE_SEPARATOR => {
                let item = hit_item?;
                if let DockItemKind::UserSeparator { pinned_idx } = item.kind {
                    self.model.remove_separator(pinned_idx);
                    let _ = self.model.config.save();
                    let cfg = self.model.config.clone();
                    self.refresh_windows_inner(true);
                    return Some(DockAction::ConfigChanged(cfg));
                }
                None
            }
            CMD_HIDE_TO_TRAY => {
                let item = hit_item?;
                let hwnd = item.primary_hwnd()?;
                if hide_window_to_tray(hwnd).is_some() {
                    self.refresh_windows_inner(true);
                    return Some(DockAction::TopBarRefresh);
                }
                None
            }
            CMD_DISABLE_DOCK => {
                let mut cfg = self.model.config.clone();
                cfg.dock.enabled = !cfg.dock.enabled;
                let _ = cfg.save();
                Some(DockAction::ConfigChanged(cfg))
            }
            CMD_TOGGLE_MAGNIFICATION => {
                let icon_sz = self.model.config.dock.icon_size;
                let mag_on = self.model.config.dock.max_icon_size > icon_sz + 1.0;
                self.model.config.dock.max_icon_size = if mag_on {
                    icon_sz
                } else {
                    (icon_sz * 1.48)
                        .round()
                        .clamp(icon_sz + 12.0, (icon_sz + 12.0).max(128.0))
                };
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.sync_overlay_bounds(false);
                self.render_step();
                Some(DockAction::ConfigChanged(cfg))
            }
            CMD_TOGGLE_TASKBAR => {
                let next = !self.taskbar_guard.is_hidden();
                self.taskbar_guard.set_hidden(next);
                self.model.config.dock.hide_windows_taskbar = next;
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                Some(DockAction::ConfigChanged(cfg))
            }
            CMD_TOGGLE_AUTOHIDE => {
                self.model.config.dock.auto_hide = !self.model.config.dock.auto_hide;
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.sync_bottom_appbar();
                self.evaluate_auto_hide();
                Some(DockAction::ConfigChanged(cfg))
            }
            CMD_REMOVE_SEARCH => {
                self.model.config.dock.show_search_button = false;
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.refresh_windows();
                Some(DockAction::ConfigChanged(cfg))
            }
            _ => None,
        }
    }
}

unsafe extern "system" fn backdrop_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        glass_gfx::theme_fade::stay_under_picture(msg, lparam);
        if glass_gfx::quits_on_close(msg) {
            return LRESULT(0);
        }
        backdrop_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn backdrop_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_WINDOWPOSCHANGING => {
            if lparam.0 != 0 {
                let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                if (wp.flags & SWP_NOZORDER).0 == 0 {
                    HOST.with(|cell| {
                        if let Ok(guard) = cell.try_borrow() {
                            if let Some(host) = guard.as_ref() {
                                if !host.dock_hwnd.0.is_null()
                                    && IsWindowVisible(host.dock_hwnd).as_bool()
                                {
                                    wp.hwndInsertAfter = host.dock_hwnd;
                                }
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            paint_transparent_backdrop(hwnd);
            LRESULT(0)
        }
        _ => {
            let tc = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
            if tc != 0 && msg == tc {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            if host.taskbar_guard.is_hidden() {
                                enforce_taskbar_hidden();
                            }
                            add_tray_icon(
                                host.dock_hwnd,
                                glass_win_shell::detect_os_lang(
                                    &host.model.config.general.language,
                                ),
                            );
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

unsafe extern "system" fn edge_trigger_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        edge_trigger_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn edge_trigger_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        if host.follow_sensors.contains(&hwnd) {
                            // Always a short dwell, so passing by doesn't drag the Dock along.
                            let delay = host.model.config.dock.effective_reveal_delay_ms().min(800);
                            let _ = SetTimer(hwnd, TIMER_REVEAL_ID, delay, None);
                            return;
                        }
                        let delay = host.model.config.dock.effective_reveal_delay_ms();
                        if delay <= 10 {
                            host.reveal_timer_armed = false;
                            host.edge_revealed = true;
                            host.evaluate_auto_hide();
                            host.sync_watchdog_timer();
                            let hide_ms = host.model.config.dock.auto_hide_delay_ms.clamp(50, 1500);
                            let _ = SetTimer(host.dock_hwnd, TIMER_AUTOHIDE_ID, hide_ms, None);
                        } else if !host.reveal_timer_armed {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            host.reveal_timer_armed = true;
                            let _ = SetTimer(hwnd, TIMER_REVEAL_ID, delay.clamp(10, 800), None);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let _ = KillTimer(hwnd, TIMER_REVEAL_ID);
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        host.reveal_timer_armed = false;
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_REVEAL_ID {
                let _ = KillTimer(hwnd, TIMER_REVEAL_ID);
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            if host.follow_sensors.contains(&hwnd) {
                                host.follow_to(hwnd);
                                return;
                            }
                            host.reveal_timer_armed = false;
                            if host.is_cursor_in_dock_or_bottom_edge() {
                                if host.taskbar_guard.is_hidden() {
                                    enforce_taskbar_hidden();
                                }
                                host.edge_revealed = true;
                                host.evaluate_auto_hide();
                                host.sync_watchdog_timer();
                                let hide_ms =
                                    host.model.config.dock.auto_hide_delay_ms.clamp(50, 1500);
                                let _ = SetTimer(host.dock_hwnd, TIMER_AUTOHIDE_ID, hide_ms, None);
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        _ => {
            let tc = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
            if tc != 0 && msg == tc {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            if host.taskbar_guard.is_hidden() {
                                enforce_taskbar_hidden();
                            }
                            add_tray_icon(
                                host.dock_hwnd,
                                glass_win_shell::detect_os_lang(
                                    &host.model.config.general.language,
                                ),
                            );
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

fn is_app_item(item: &crate::model::DockItem) -> bool {
    matches!(
        item.kind,
        DockItemKind::Pinned { .. }
            | DockItemKind::RunningApp { .. }
            | DockItemKind::MinimizedWindow { .. }
    )
}

/// `true` when the menu at this point may open over Settings. The other menus change settings or
/// need the shell's command queue, so they close it first.
fn menu_leaves_settings_open(lparam: LPARAM) -> bool {
    if !top_modal_stays_open() {
        return false;
    }
    let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
    let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    HOST.with(|cell| {
        cell.try_borrow().ok().is_some_and(|guard| {
            guard.as_ref().is_some_and(|host| {
                host.model
                    .hit_test_context_item(px_to_dip(x_px, host.dpi), px_to_dip(y_px, host.dpi))
                    .and_then(|i| host.model.items.get(i))
                    .is_some_and(is_app_item)
            })
        })
    })
}

/// The app whose recent documents belong in the menu of this item.
fn recent_docs_aumid(item: &crate::model::DockItem) -> Option<String> {
    (is_app_item(item) && !dock_item_is_own(item))
        .then(|| crate::model::dock_item_aumid(item))
        .flatten()
}

/// The menu opens when the button goes up: by then the list of documents is usually there.
fn prepare_dock_context_menu(x_px: i32, y_px: i32) {
    let aumid = HOST.with(|cell| {
        let guard = cell.try_borrow().ok()?;
        let host = guard.as_ref()?;
        let index = host
            .model
            .hit_test_context_item(px_to_dip(x_px, host.dpi), px_to_dip(y_px, host.dpi))?;
        host.model.items.get(index).and_then(recent_docs_aumid)
    });
    if let Some(aumid) = aumid {
        prepare_recent_documents(&aumid, recent_ready_notifier());
    }
}

fn open_dock_context_menu_safe(x_px: i32, y_px: i32, from_tray: bool) {
    // 1. Lock dock open (`menu_open = true`, `menu_locked = true` to freeze magnification wave)
    //    and prepare menu data, then IMMEDIATELY release the HOST RefCell borrow before entering
    //    the modal popover message loop!
    let prepared = HOST.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return None;
        };
        let host = guard.as_mut()?;
        host.menu_open = true;
        host.model.menu_locked = true;
        host.model.tooltip_alpha.snap(0.0);
        unsafe {
            let _ = KillTimer(host.dock_hwnd, TIMER_AUTOHIDE_ID);
        }
        let (xd, yd) = if from_tray {
            (-1.0, -1.0)
        } else {
            (px_to_dip(x_px, host.dpi), px_to_dip(y_px, host.dpi))
        };
        let lang = glass_win_shell::detect_os_lang(&host.model.config.general.language);
        Some((host.prepare_context_menu(xd, yd), lang))
    });

    let Some(((ax, ay, theme, is_winx, hit_item, entries), menu_lang)) = prepared else {
        return;
    };
    let rtl = menu_lang.is_rtl();
    let mut entries = match &hit_item {
        Some(item) if is_app_item(item) => {
            trim_item_menu(entries, dock_item_is_own(item), persistent_modal_open())
        }
        _ => entries,
    };
    let recent = hit_item
        .as_ref()
        .and_then(recent_docs_aumid)
        .and_then(|aumid| {
            let from = recent_documents(&aumid, recent_ready_notifier())?;
            let docs = from.try_recv().ok();
            Some(RecentMenu {
                aumid,
                lang: menu_lang,
                from,
                docs,
            })
        });
    if let Some(menu) = &recent {
        add_recent_submenu(&mut entries, menu.docs.as_deref(), menu_lang);
    }
    RECENT_MENU.with(|cell| cell.replace(recent));

    // 2. Run modal pure-typography glass popover with NO active RefCell borrows!
    let was_open = MENU_SHOWN.replace(true);
    let selected =
        show_glass_popover_themed_rtl(ax, ay, PopoverAnchor::AboveDock, &theme, rtl, entries);
    MENU_SHOWN.set(was_open);
    let recent = RECENT_MENU.with(|cell| cell.take());

    // 3. Release menu lock & snapshot state while dropping HOST `RefCell` borrow BEFORE executing
    //    ANY external command (`WinXAction::execute`, `empty_recycle_bin`, `launch_app`,
    //    `terminate_app_process`, confirm dialog, `action_callback`, `SetTimer`, etc.)!
    let post = HOST.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return None;
        };
        let host = guard.as_mut()?;
        host.menu_open = false;
        host.model.menu_locked = false;
        host.mark_animating();
        let confirm_dest = host.model.config.general.confirm_destructive_actions;
        let lang = glass_win_shell::detect_os_lang(&host.model.config.general.language);
        let theme_now = host.model.config.theme.clone();
        let auto_arm = (host.model.config.dock.auto_hide
            || host.model.config.dock.auto_hide_maximized)
            .then(|| host.model.config.dock.auto_hide_delay_ms.clamp(50, 1500));
        let dock_hwnd = host.dock_hwnd;
        Some((confirm_dest, lang, theme_now, auto_arm, dock_hwnd))
    });

    let Some((confirm_dest, lang, theme_now, auto_arm, dock_hwnd)) = post else {
        return;
    };

    if let Some(cmd) = selected {
        let picked_doc = recent.as_ref().and_then(|menu| {
            let docs = menu.docs.as_ref()?;
            let doc = docs.get(cmd.checked_sub(CMD_RECENT_BASE)?)?;
            Some((&menu.aumid, doc))
        });
        if is_winx {
            dispatch_shared_winx_command(cmd);
        } else if let Some((aumid, doc)) = picked_doc {
            let exe = hit_item.as_ref().and_then(dock_item_document_exe);
            open_recent_document(doc, aumid, exe.as_deref());
        } else {
            execute_dock_menu_command_unlocked(cmd, hit_item, confirm_dest, lang, &theme_now);
        }
    }

    if let Some(delay) = auto_arm {
        unsafe {
            let _ = SetTimer(dock_hwnd, TIMER_AUTOHIDE_ID, delay, None);
        }
    }
}

/// Single shared command dispatcher for both `Start` (`Win+X`) and `Launchpad` right-click menus.
fn dispatch_shared_winx_command(cmd: usize) {
    let mut deferred_action: Option<DockAction> = None;
    let mut winx_exec: Option<WinXAction> = None;
    match cmd {
        WINX_OPEN_LAUNCHPAD => deferred_action = Some(DockAction::OpenLaunchpad),
        WINX_REFRESH_LAUNCHPAD => prewarm_installed_apps_async(),
        WINX_PROGRAMS => winx_exec = Some(WinXAction::ProgramsAndFeatures),
        WINX_MOBILITY => winx_exec = Some(WinXAction::MobilityCenter),
        WINX_POWER => winx_exec = Some(WinXAction::PowerOptions),
        WINX_EVENT => winx_exec = Some(WinXAction::EventViewer),
        WINX_SYSTEM => winx_exec = Some(WinXAction::System),
        WINX_DEVMAN => winx_exec = Some(WinXAction::DeviceManager),
        WINX_NET => winx_exec = Some(WinXAction::NetworkConnections),
        WINX_DISK => winx_exec = Some(WinXAction::DiskManagement),
        WINX_COMPMGMT => winx_exec = Some(WinXAction::ComputerManagement),
        WINX_PWSH => winx_exec = Some(WinXAction::PowerShell),
        WINX_PWSH_ADMIN => winx_exec = Some(WinXAction::PowerShellAdmin),
        WINX_TASKMGR => winx_exec = Some(WinXAction::TaskManager),
        WINX_CONTROL => winx_exec = Some(WinXAction::ControlPanel),
        WINX_EXPLORER => winx_exec = Some(WinXAction::FileExplorer),
        WINX_SEARCH => deferred_action = Some(DockAction::OpenSpotlight),
        WINX_RUN => winx_exec = Some(WinXAction::RunDialog),
        WINX_DESKTOP => winx_exec = Some(WinXAction::ShowDesktop),
        WINX_REMOVE_START | WINX_REMOVE_LAUNCHPAD => {
            let remove_start = cmd == WINX_REMOVE_START;
            deferred_action = HOST.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return None;
                };
                let host = guard.as_mut()?;
                if remove_start {
                    host.model.config.dock.show_start_button = false;
                } else {
                    host.model.config.dock.show_launchpad_button = false;
                }
                let _ = host.model.config.save();
                let cfg = host.model.config.clone();
                host.refresh_windows();
                Some(DockAction::ConfigChanged(cfg))
            });
        }
        _ => {}
    }
    if let Some(wx) = winx_exec {
        wx.execute();
    }
    if let Some(act) = deferred_action {
        invoke_dock_action_unlocked(act);
    }
}

/// Safely invokes `DockHostState::action_callback` with NO active `HOST` `RefCell` borrow held.
fn invoke_dock_action_unlocked(action: DockAction) {
    let mut cb_opt = HOST.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        let host = guard.as_mut()?;
        Some(std::mem::replace(
            &mut host.action_callback,
            Box::new(|_| {}),
        ))
    });
    if let Some(ref mut cb) = cb_opt {
        cb(action);
    }
    if let Some(cb) = cb_opt {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.action_callback = cb;
                }
            }
        });
    }
}

/// Dispatches non-Win+X Dock context menu commands with ZERO `HOST` `RefCell` borrows held
/// across external Win32 calls (`WinXAction::execute`, `empty_recycle_bin`, `launch_app`,
/// `close_window`, `terminate_app_process`, confirm dialogs, `action_callback`).
fn execute_dock_menu_command_unlocked(
    cmd_id: usize,
    hit_item: Option<crate::model::DockItem>,
    confirm_destructive: bool,
    lang: UiLang,
    theme: &ThemeConfig,
) {
    if (CMD_ACTIVATE_WIN_BASE..CMD_ACTIVATE_WIN_BASE + MAX_WINDOW_MENU_ITEMS).contains(&cmd_id) {
        let wi = cmd_id - CMD_ACTIVATE_WIN_BASE;
        if let Some(item) = hit_item {
            if let Some(w) = item.windows.get(wi) {
                restore_and_focus_window(w.hwnd);
            }
        }
        return;
    }

    match cmd_id {
        CMD_OPEN_LAUNCHPAD => {
            invoke_dock_action_unlocked(DockAction::OpenLaunchpad);
        }
        CMD_CLIPBOARD_HISTORY => {
            open_clipboard_history();
        }
        CMD_TOGGLE_ALWAYS_ON_TOP => {
            if let Some(item) = hit_item {
                if let Some(hwnd) = item.primary_hwnd() {
                    let _ = toggle_window_topmost(hwnd);
                }
            }
        }
        CMD_ACTIVATE => {
            if let Some(item) = hit_item {
                if matches!(item.kind, DockItemKind::RecycleBin) {
                    open_recycle_bin();
                } else if let Some(hwnd) = item.primary_hwnd() {
                    activate_window(hwnd);
                }
            }
        }
        CMD_LAUNCH_NEW => {
            if let Some(item) = hit_item {
                match &item.kind {
                    DockItemKind::Pinned { path, args, .. } => launch_app(path, args),
                    _ => {
                        let canonical = item
                            .primary_hwnd()
                            .and_then(|hwnd| item.windows.iter().find(|w| w.hwnd == hwnd))
                            .or_else(|| item.windows.first())
                            .map(|w| crate::model::resolve_canonical_window_app(w).2);
                        if let Some(pin) = canonical {
                            if !pin.path.is_empty() {
                                launch_app(&pin.path, &pin.args);
                            }
                        } else if let Some(exe) = dock_item_executable_path(&item) {
                            launch_app(&exe, "");
                        }
                    }
                }
            }
        }
        CMD_OPEN_LOCATION => {
            if let Some(item) = hit_item {
                if let Some(path) = dock_item_executable_path(&item) {
                    open_file_location(&path);
                }
            }
        }
        CMD_RUN_AS_ADMIN => {
            if let Some(item) = hit_item {
                if let Some(path) = dock_item_executable_path(&item) {
                    launch_app_as_admin(&path);
                }
            }
        }
        CMD_CLOSE_WIN => {
            if let Some(item) = hit_item {
                if let Some(hwnd) = item.primary_hwnd() {
                    close_window(hwnd);
                }
            }
        }
        CMD_CLOSE_ALL_WINS => {
            if let Some(item) = hit_item {
                let hwnds: Vec<isize> = item.windows.iter().map(|w| w.hwnd).collect();
                close_all_windows(&hwnds);
            }
        }
        CMD_FORCE_QUIT => {
            if let Some(item) = hit_item {
                if let Some(hwnd) = item.primary_hwnd() {
                    let proceed = if confirm_destructive {
                        let msg =
                            format!("{}\nUnsaved changes in this app may be lost.", item.label);
                        show_macos_confirm_dialog(&ConfirmDialogOptions {
                            icon: ConfirmDialogIcon::AppQuit,
                            title: lang.t("dock.force_quit"),
                            message: &msg,
                            confirm_label: lang.t("dock.force_quit"),
                            cancel_label: lang.t("common.cancel"),
                            danger: true,
                            rtl: lang.is_rtl(),
                            theme,
                        })
                    } else {
                        true
                    };
                    if proceed && terminate_app_process(hwnd) {
                        HOST.with(|cell| {
                            if let Ok(mut guard) = cell.try_borrow_mut() {
                                if let Some(host) = guard.as_mut() {
                                    host.refresh_windows_inner(true);
                                }
                            }
                        });
                        // Notify the main shell loop so fullscreen/game-silence occlusion,
                        // TopBar, tray reader, and Win-key suppression reset immediately.
                        invoke_dock_action_unlocked(DockAction::WindowsChanged);
                    }
                }
            }
        }
        CMD_EMPTY_RECYCLE_BIN => {
            let proceed = if confirm_destructive {
                show_macos_confirm_dialog(&ConfirmDialogOptions {
                    icon: ConfirmDialogIcon::AppQuit,
                    title: lang.t("tb.empty_trash"),
                    message: lang.t("dock.empty_bin_prompt"),
                    confirm_label: lang.t("tb.empty_trash"),
                    cancel_label: lang.t("common.cancel"),
                    danger: true,
                    rtl: lang.is_rtl(),
                    theme,
                })
            } else {
                true
            };
            if proceed {
                let _ = glass_win_shell::empty_recycle_bin();
            }
        }
        CMD_SHOW_DESKTOP => WinXAction::ShowDesktop.execute(),
        CMD_VIS_ALWAYS | CMD_VIS_MAXIMIZED | CMD_VIS_AUTOHIDE => {
            let act = HOST.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return None;
                };
                let host = guard.as_mut()?;
                match cmd_id {
                    CMD_VIS_ALWAYS => {
                        host.model.config.dock.auto_hide = false;
                        host.model.config.dock.auto_hide_maximized = false;
                    }
                    CMD_VIS_MAXIMIZED => {
                        host.model.config.dock.auto_hide = false;
                        host.model.config.dock.auto_hide_maximized = true;
                    }
                    _ => {
                        host.model.config.dock.auto_hide = true;
                    }
                }
                let _ = host.model.config.save();
                let cfg = host.model.config.clone();
                host.apply_config(cfg.clone());
                Some(DockAction::ConfigChanged(cfg))
            });
            if let Some(a) = act {
                invoke_dock_action_unlocked(a);
            }
        }
        CMD_ADD_START | CMD_ADD_LAUNCHPAD | CMD_ADD_SPOTLIGHT => {
            let act = HOST.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return None;
                };
                let host = guard.as_mut()?;
                if apply_dock_add_item_cmd(&mut host.model.config, cmd_id, None) {
                    let _ = host.model.config.save();
                    let cfg = host.model.config.clone();
                    host.refresh_windows_inner(true);
                    Some(DockAction::ConfigChanged(cfg))
                } else {
                    None
                }
            });
            if let Some(a) = act {
                invoke_dock_action_unlocked(a);
            }
        }
        CMD_OPEN_SETTINGS => invoke_dock_action_unlocked(DockAction::OpenSettings),
        CMD_OPEN_DOCK_SETTINGS => invoke_dock_action_unlocked(DockAction::OpenDockSettings),
        CMD_OPEN_WIDGETS => invoke_dock_action_unlocked(DockAction::OpenWidgetGallery),
        CMD_OPEN_SPOTLIGHT => invoke_dock_action_unlocked(DockAction::OpenSpotlight),
        _ => {
            let act = HOST.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return None;
                };
                let host = guard.as_mut()?;
                host.execute_menu_command_state_only(cmd_id, hit_item)
            });
            if let Some(a) = act {
                invoke_dock_action_unlocked(a);
            }
        }
    }
}

struct DockHostDropCallbacks;

impl DropCallbacks for DockHostDropCallbacks {
    fn on_drag_enter(&self, screen_x: i32, _screen_y: i32) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.drag_state.on_dock_enter_or_over();
                    host.handle_drag_over_screen(screen_x);
                }
            }
        });
    }

    fn on_drag_over(&self, screen_x: i32, _screen_y: i32) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.drag_state.on_dock_enter_or_over();
                    host.handle_drag_over_screen(screen_x);
                }
            }
        });
    }

    fn on_drag_leave(&self) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    if host.drag_state.on_dock_leave() {
                        host.handle_drag_leave();
                    }
                }
            }
        });
    }

    fn on_drop(&self, screen_x: i32, _screen_y: i32, paths: Vec<String>) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.handle_dropped_paths(screen_x, paths);
                }
            }
        });
    }
}

struct EdgeDropCallbacks;

impl DropCallbacks for EdgeDropCallbacks {
    fn on_drag_enter(&self, screen_x: i32, _screen_y: i32) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.drag_state.on_edge_enter_or_over();
                    host.handle_drag_over_screen(screen_x);
                }
            }
        });
    }

    fn on_drag_over(&self, screen_x: i32, _screen_y: i32) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.drag_state.on_edge_enter_or_over();
                    host.handle_drag_over_screen(screen_x);
                }
            }
        });
    }

    fn on_drag_leave(&self) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    if host.drag_state.on_edge_leave() {
                        host.handle_drag_leave();
                    }
                }
            }
        });
    }

    fn on_drop(&self, screen_x: i32, _screen_y: i32, paths: Vec<String>) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.handle_dropped_paths(screen_x, paths);
                }
            }
        });
    }
}

unsafe extern "system" fn dock_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        glass_gfx::theme_fade::stay_under_picture(msg, lparam);
        if glass_gfx::quits_on_close(msg) {
            return LRESULT(0);
        }
        dock_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn dock_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Explorer may be waiting for us right now, see `deferred`.
    if glass_win_shell::deferred::postpone_display_change(hwnd, msg, wparam) {
        return LRESULT(0);
    }
    match msg {
        glass_win_shell::deferred::WM_APP_DISPLAY_CHANGED => {
            dock_wnd_proc_inner(hwnd, wparam.0 as u32, WPARAM(lparam.0 as usize), LPARAM(0))
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let _ = SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        let x_dip = px_to_dip(x_px, host.dpi);
                        let y_dip = px_to_dip(y_px, host.dpi);
                        let hit_icon = host.model.hit_test_icon(x_dip, y_dip);
                        host.press_origin_item_idx = hit_icon;
                        if host.model.pressed_index != hit_icon {
                            host.model.pressed_index = hit_icon;
                            host.mark_animating();
                        }
                        let mut should_capture = hit_icon.is_some();
                        if let Some(item_idx) = host.model.hit_test_context_item(x_dip, y_dip) {
                            if let Some(pi) = host.model.pinned_index_for_item(item_idx) {
                                host.reorder_candidate_pinned_idx = Some(pi);
                                host.reorder_press_x_dip = x_dip;
                                host.reorder_press_y_dip = y_dip;
                                host.reorder_dragging = false;
                                host.reorder_moved = false;
                                should_capture = true;
                            }
                        }
                        host.press_captured = should_capture;
                        if should_capture {
                            let _ = SetCapture(hwnd);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        let x_dip = px_to_dip(x_px, host.dpi);
                        let y_dip = px_to_dip(y_px, host.dpi);
                        if let Some(cur_pi) = host.reorder_candidate_pinned_idx {
                            if !host.reorder_dragging
                                && ((x_dip - host.reorder_press_x_dip).abs() >= 6.0
                                    || (y_dip - host.reorder_press_y_dip).abs() >= 8.0)
                            {
                                host.reorder_dragging = true;
                                host.drag_active = true;
                                host.model.pressed_index = None;
                                host.press_origin_item_idx = None;
                                host.cancel_pending_preview();
                                if let Some(ref p) = host.preview {
                                    p.hide();
                                }
                                host.model.preview_visible = false;
                                host.model.dragging_pinned_idx = Some(cur_pi);
                            }
                            if host.reorder_dragging {
                                host.model.drag_cursor_x = Some(x_dip);
                                host.model.set_mouse_position(Some(x_dip));
                                let next_pi = host.model.reorder_target_for_x(x_dip, cur_pi);
                                if next_pi != cur_pi && host.model.move_pinned_item(cur_pi, next_pi)
                                {
                                    host.reorder_candidate_pinned_idx = Some(next_pi);
                                    host.model.dragging_pinned_idx = Some(next_pi);
                                    host.reorder_moved = true;
                                }
                                host.mark_animating();
                                return;
                            }
                        }
                        if let Some(orig) = host.press_origin_item_idx {
                            let next_pressed = (host.model.hit_test_icon(x_dip, y_dip)
                                == Some(orig))
                            .then_some(orig);
                            if host.model.pressed_index != next_pressed {
                                host.model.pressed_index = next_pressed;
                                host.mark_animating();
                            }
                        }
                        if host.is_point_in_active_dock_dip(x_dip, y_dip) {
                            let just_entered = !host.tracking_mouse;
                            if just_entered {
                                let mut tme = TRACKMOUSEEVENT {
                                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    dwHoverTime: 0,
                                };
                                let _ = TrackMouseEvent(&mut tme);
                                host.tracking_mouse = true;
                                host.edge_revealed = true;
                                host.sync_watchdog_timer();
                                host.sync_overlay_bounds(true);
                                host.evaluate_auto_hide();
                                if (host.model.config.dock.auto_hide
                                    || host.model.config.dock.auto_hide_maximized)
                                    && !host.menu_open
                                {
                                    let watch_ms =
                                        host.model.config.dock.auto_hide_delay_ms.clamp(120, 400);
                                    let _ = SetTimer(hwnd, TIMER_AUTOHIDE_ID, watch_ms, None);
                                }
                            }
                            let moved_enough = host
                                .model
                                .mouse_x
                                .map(|prev| (prev - x_dip).abs() >= 0.25)
                                .unwrap_or(true);
                            if just_entered || host.animating || moved_enough {
                                host.model.set_mouse_position(Some(x_dip));
                                host.mark_animating();
                            }
                        } else if host.tracking_mouse {
                            host.tracking_mouse = false;
                            host.sync_watchdog_timer();
                            host.model.set_mouse_position(None);
                            // Collapse the hit region in this same message so a fast click on the
                            // Start Menu pager is not swallowed by the expanded overlay.
                            host.sync_dock_hit_region(false);
                            host.cancel_pending_preview();
                            if let Some(ref p) = host.preview {
                                p.set_hovered_icon_rect(None);
                                p.schedule_hide_if_left();
                            }
                            if (host.model.config.dock.auto_hide
                                || host.model.config.dock.auto_hide_maximized)
                                && !host.menu_open
                            {
                                let delay =
                                    host.model.config.dock.auto_hide_delay_ms.clamp(50, 1500);
                                let _ = SetTimer(hwnd, TIMER_AUTOHIDE_ID, delay, None);
                            }
                            host.mark_animating();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        host.tracking_mouse = false;
                        host.model.pressed_index = None;
                        host.sync_watchdog_timer();
                        host.model.set_mouse_position(None);
                        // Collapse the hit region now so a fast click on the Start Menu pager is
                        // not swallowed by a stale expanded overlay.
                        host.sync_dock_hit_region(false);
                        host.cancel_pending_preview();
                        if let Some(ref p) = host.preview {
                            p.set_hovered_icon_rect(None);
                            p.schedule_hide_if_left();
                        }
                        if (host.model.config.dock.auto_hide
                            || host.model.config.dock.auto_hide_maximized)
                            && !host.menu_open
                        {
                            let delay = host.model.config.dock.auto_hide_delay_ms.clamp(50, 1500);
                            let _ = SetTimer(hwnd, TIMER_AUTOHIDE_ID, delay, None);
                        }
                        host.mark_animating();
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_AUTOHIDE_ID {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            let auto_cfg = host.model.config.dock.auto_hide
                                || host.model.config.dock.auto_hide_maximized;
                            if !auto_cfg
                                || host.dock_slid_hidden
                                || host.menu_open
                                || host.drag_active
                            {
                                let _ = KillTimer(hwnd, TIMER_AUTOHIDE_ID);
                                return;
                            }
                            if host.is_cursor_in_dock_or_bottom_edge() {
                                // Stop firing repeatedly while cursor stays inside Dock; WM_MOUSELEAVE will re-arm.
                                let _ = KillTimer(hwnd, TIMER_AUTOHIDE_ID);
                                return;
                            }
                            let _ = KillTimer(hwnd, TIMER_AUTOHIDE_ID);
                            host.tracking_mouse = false;
                            host.edge_revealed = false;
                            host.sync_watchdog_timer();
                            host.model.set_mouse_position(None);
                            host.cancel_pending_preview();
                            host.evaluate_auto_hide();
                            host.mark_animating();
                        }
                    }
                });
            } else if wparam.0 == TIMER_PREVIEW_SHOW_ID {
                let _ = KillTimer(hwnd, TIMER_PREVIEW_SHOW_ID);
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.fire_pending_preview();
                        }
                    }
                });
            } else if wparam.0 == TIMER_WATCHDOG_ID {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.watchdog_tick();
                        }
                    }
                });
            } else if wparam.0 == TIMER_DRAG_ACTIVATE_ID {
                let _ = KillTimer(hwnd, TIMER_DRAG_ACTIVATE_ID);
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.fire_drag_hover_activate();
                        }
                    }
                });
            } else if wparam.0 == TIMER_BACKDROP_SETTLE_ID {
                let _ = KillTimer(hwnd, TIMER_BACKDROP_SETTLE_ID);
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.backdrop_recreate_pending = false;
                            let force_recreate = std::mem::take(&mut host.backdrop_recreate_force);
                            host.settle_backdrop_window(force_recreate);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let paths = glass_win_shell::file_drop::extract_paths_from_hdrop(hdrop);
            DragFinish(hdrop);
            if !paths.is_empty() {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.handle_dropped_paths(pt.x, paths);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            // Switching apps leaves Settings open, as with any other window.
            let settings_stay = top_modal_stays_open();
            if !settings_stay {
                let _ = dismiss_active_modal();
            }
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut click_action = DockClickAction::None;
            let mut callback_action: Option<DockAction> = None;
            let mut extracted_cb: Option<Box<dyn FnMut(DockAction)>> = None;
            let mut need_release = false;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        let had_pressed = host.model.pressed_index.take().is_some();
                        let press_origin = host.press_origin_item_idx.take();
                        let was_captured = host.press_captured;
                        host.press_captured = false;
                        if host.reorder_dragging {
                            // The new order is saved by the shell once Settings has closed.
                            if settings_stay {
                                let _ = dismiss_active_modal();
                            }
                            host.cancel_reorder_drag(true);
                            if (host.model.config.dock.auto_hide
                                || host.model.config.dock.auto_hide_maximized)
                                && !host.menu_open
                            {
                                let delay =
                                    host.model.config.dock.auto_hide_delay_ms.clamp(80, 1500);
                                let _ = SetTimer(hwnd, TIMER_AUTOHIDE_ID, delay, None);
                            }
                            return;
                        }
                        if host.reorder_candidate_pinned_idx.take().is_some() || was_captured {
                            host.reorder_moved = false;
                            need_release = true;
                        }
                        let x_dip = px_to_dip(x_px, host.dpi);
                        let y_dip = px_to_dip(y_px, host.dpi);
                        let canceled = press_origin
                            .map(|orig| host.model.hit_test_icon(x_dip, y_dip) != Some(orig))
                            .unwrap_or(false);
                        if had_pressed {
                            host.mark_animating();
                        }
                        if !canceled {
                            click_action = host.take_left_click_action(x_dip, y_dip);
                            match click_action {
                                DockClickAction::StartMenu => {
                                    callback_action = Some(DockAction::ToggleStart);
                                    extracted_cb = Some(std::mem::replace(
                                        &mut host.action_callback,
                                        Box::new(|_| {}),
                                    ));
                                }
                                DockClickAction::Launchpad => {
                                    callback_action = Some(DockAction::OpenLaunchpad);
                                    extracted_cb = Some(std::mem::replace(
                                        &mut host.action_callback,
                                        Box::new(|_| {}),
                                    ));
                                }
                                DockClickAction::Search => {
                                    callback_action = Some(DockAction::OpenSpotlight);
                                    extracted_cb = Some(std::mem::replace(
                                        &mut host.action_callback,
                                        Box::new(|_| {}),
                                    ));
                                }
                                _ => {}
                            }
                        }
                        if (host.model.config.dock.auto_hide
                            || host.model.config.dock.auto_hide_maximized)
                            && !host.menu_open
                        {
                            let delay = host.model.config.dock.auto_hide_delay_ms.clamp(80, 1500);
                            let _ = SetTimer(hwnd, TIMER_AUTOHIDE_ID, delay, None);
                        }
                    }
                }
            });
            // Execute ReleaseCapture, ShellExecuteW, and action_callback
            // strictly OUTSIDE any `HOST` RefCell borrow!
            if need_release {
                let _ = ReleaseCapture();
            }
            if let (Some(mut cb), Some(act)) = (extracted_cb, callback_action) {
                // Start, Launchpad and search wait in the queue until Settings closes.
                if settings_stay {
                    let _ = dismiss_active_modal();
                }
                (cb)(act);
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.action_callback = cb;
                        }
                    }
                });
            } else if click_action.is_some() {
                match click_action {
                    DockClickAction::Calendar => WinXAction::WindowsSettings.execute(),
                    DockClickAction::RecycleBin => open_recycle_bin(),
                    DockClickAction::ActivateWindow(h) => {
                        if is_window_minimized(h) && !is_own_window(h) {
                            restore_and_focus_window(h);
                        } else {
                            activate_window(h);
                        }
                    }
                    DockClickAction::FocusWindow(h) => restore_and_focus_window(h),
                    DockClickAction::LaunchApp { path, args } => launch_app(&path, &args),
                    DockClickAction::StartMenu
                    | DockClickAction::Launchpad
                    | DockClickAction::Search
                    | DockClickAction::None => {}
                }
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        host.press_captured = false;
                        host.press_origin_item_idx = None;
                        if host.model.pressed_index.take().is_some() {
                            host.mark_animating();
                        }
                        if host.reorder_dragging || host.reorder_candidate_pinned_idx.is_some() {
                            host.cancel_reorder_drag(false);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            if !top_modal_stays_open() {
                let _ = dismiss_active_modal();
            }
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let click_action = HOST.with(|cell| {
                cell.try_borrow_mut()
                    .ok()
                    .and_then(|mut guard| {
                        guard.as_mut().map(|host| {
                            let x_dip = px_to_dip(x_px, host.dpi);
                            let y_dip = px_to_dip(y_px, host.dpi);
                            host.take_middle_click_action(x_dip, y_dip)
                        })
                    })
                    .unwrap_or(DockClickAction::None)
            });
            match click_action {
                DockClickAction::LaunchApp { path, args } => launch_app(&path, &args),
                DockClickAction::RecycleBin => open_recycle_bin(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            prepare_dock_context_menu(x_px, y_px);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if menu_leaves_settings_open(lparam)
                || !defer_until_modal_closed(hwnd, WM_APP_DEFERRED_DOCK_RCLICK, wparam, lparam)
            {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                open_dock_context_menu_safe(x_px, y_px, false);
            }
            LRESULT(0)
        }
        WM_APP_DEFERRED_DOCK_RCLICK => {
            if !menu_leaves_settings_open(lparam)
                && defer_until_modal_closed(hwnd, WM_APP_DEFERRED_DOCK_RCLICK, wparam, lparam)
            {
                return LRESULT(0);
            }
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            open_dock_context_menu_safe(x_px, y_px, false);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = dpi_from_wm_dpichanged(wparam, lparam).map(|(d, _)| d);
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        if let Some(d) = new_dpi {
                            host.dpi = d;
                        }
                        glass_win_shell::deferred::post_display_change(
                            hwnd,
                            WM_DISPLAYCHANGE,
                            WPARAM(0),
                        );
                    }
                }
            });
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        host.recompute_display_metrics(true);
                        host.schedule_backdrop_recreate(260);
                        if host.taskbar_guard.is_hidden() {
                            enforce_taskbar_hidden();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        if host.recompute_display_metrics(false) {
                            host.schedule_backdrop_recreate(260);
                        }
                        if host.taskbar_guard.is_hidden() {
                            enforce_taskbar_hidden();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_DOCK_RECENT_READY => {
            fill_open_recent_menu();
            LRESULT(0)
        }
        WM_APP_DOCK_ICON_READY => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        if host.renderer.drain_ready_icons(&host.surface) {
                            host.mark_animating();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            let parsed = parse_energy_saver_broadcast(wparam.0, lparam.0);
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        let changed = match parsed {
                            Some(true) => {
                                let effective =
                                    host.model.config.battery.reduce_effects_on_battery_saver;
                                host.set_battery_saver_active(effective)
                            }
                            Some(false) | None => host.refresh_battery_saver_state(),
                        };
                        if changed {
                            host.mark_animating();
                        }
                    }
                }
            });
            LRESULT(1)
        }
        WM_APP_WINDOWS_CHANGED => {
            take_window_list_change();
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        host.refresh_windows();
                    }
                }
            });
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let mouse_msg = lparam.0 as u32;
            if mouse_msg == WM_RBUTTONUP || mouse_msg == WM_LBUTTONUP {
                open_dock_context_menu_safe(0, 0, true);
            }
            LRESULT(0)
        }
        // The empty canvas of the Dock reaches over the lower rows of its menu. A raise while the
        // menu is open would give the Dock the clicks meant for those rows.
        WM_WINDOWPOSCHANGING if MENU_SHOWN.get() && lparam.0 != 0 => {
            // SAFETY: for this message `lparam` points to the `WINDOWPOS` being applied.
            unsafe { (*(lparam.0 as *mut WINDOWPOS)).flags |= SWP_NOZORDER };
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_WINDOWPOSCHANGED => {
            HOST.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(host) = guard.as_ref() {
                        host.ensure_backdrop_below_dock();
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_QUERYENDSESSION | WM_ENDSESSION => {
            LRESULT(handle_end_session_window_msg(msg, wparam.0).unwrap_or(0))
        }
        WM_DESTROY => {
            restore_taskbar();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            let tc = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
            if tc != 0 && msg == tc {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            if host.taskbar_guard.is_hidden() {
                                enforce_taskbar_hidden();
                            }
                            add_tray_icon(
                                host.dock_hwnd,
                                glass_win_shell::detect_os_lang(
                                    &host.model.config.general.language,
                                ),
                            );
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

fn add_tray_icon(hwnd: HWND, lang: UiLang) {
    unsafe {
        let hicon = GetModuleHandleW(None)
            .ok()
            .and_then(|hinst| LoadIconW(hinst, glass_gfx::APP_ICON_RES_ID).ok())
            .or_else(|| LoadIconW(None, IDI_APPLICATION).ok())
            .unwrap_or_default();
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY_ICON,
            hIcon: hicon,
            ..Default::default()
        };
        let tip: Vec<u16> = lang.t("dock.tray_tip").encode_utf16().collect();
        let len = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..len].copy_from_slice(&tip[..len]);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    unsafe {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

/// Controller owned by the main GlassShell shell coordinator so Dock, TopBar, Spotlight, Launchpad,
/// and Settings share one unified zero-idle Win32 event loop.
pub struct DockController {
    pub hwnd: HWND,
    backdrop_hwnd: HWND,
    edge_trigger_hwnd: HWND,
}

impl DockController {
    pub fn create(
        config: AppConfig,
        action_callback: Box<dyn FnMut(DockAction)>,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;

            let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

            let backdrop_class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(backdrop_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: arrow,
                lpszClassName: w!("GlassShellBackdrop"),
                ..Default::default()
            };
            RegisterClassExW(&backdrop_class);

            let edge_class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(edge_trigger_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: arrow,
                lpszClassName: w!("GlassShellEdgeTrigger"),
                ..Default::default()
            };
            RegisterClassExW(&edge_class);

            let app_icon = windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                hinstance,
                glass_gfx::APP_ICON_RES_ID,
            )
            .unwrap_or_default();
            let dock_class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(dock_wnd_proc),
                hInstance: hinstance.into(),
                hIcon: app_icon,
                hIconSm: app_icon,
                hCursor: arrow,
                lpszClassName: w!("GlassShellDock"),
                ..Default::default()
            };
            RegisterClassExW(&dock_class);

            let mon = resolve_dock_monitor(&config.dock);
            let screen_w_px = mon.width().max(320);
            let screen_h_px = mon.height().max(240);

            struct HwndGuard(HWND);
            impl HwndGuard {
                fn hwnd(&self) -> HWND {
                    self.0
                }
                fn take(mut self) -> HWND {
                    let h = self.0;
                    self.0 = HWND::default();
                    h
                }
            }
            impl Drop for HwndGuard {
                fn drop(&mut self) {
                    if !self.0 .0.is_null() {
                        unsafe {
                            let _ = DestroyWindow(self.0);
                        }
                    }
                }
            }

            // 3px invisible bottom-edge trigger for zero-CPU auto-hide wake-up
            let edge_trigger_guard = HwndGuard(CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("GlassShellEdgeTrigger"),
                w!(""),
                WS_POPUP,
                mon.rect.left,
                mon.rect.bottom - 3,
                screen_w_px,
                3,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )?);
            let _ =
                SetLayeredWindowAttributes(edge_trigger_guard.hwnd(), COLORREF(0), 1, LWA_ALPHA);

            let initial_backdrop_guard = HwndGuard(CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST,
                w!("GlassShellBackdrop"),
                w!(""),
                WS_POPUP,
                0,
                0,
                100,
                60,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )?);

            let battery_saver_active = if config.battery.reduce_effects_on_battery_saver {
                is_energy_saver_effective()
            } else {
                false
            };
            let initial_blur = config.effective_blur(battery_saver_active);

            let native = glass_gfx::has_native_blur()
                .then(|| {
                    RoundedBlurBackdrop::new(
                        initial_backdrop_guard.hwnd(),
                        glass_core::SurfaceRole::DesktopChrome.blur_dip(),
                    )
                    .map_err(|e| {
                        glass_core::logging::log_msg(
                            glass_core::LogLevel::Warn,
                            "dock",
                            &format!("Native blur failed, using the backdrop window: {e}"),
                        );
                    })
                    .ok()
                })
                .flatten();
            let (backdrop_guard, composition_blur) = match native {
                Some(cb) => (initial_backdrop_guard, Some(cb)),
                None => {
                    drop(initial_backdrop_guard);
                    let fallback_guard = HwndGuard(CreateWindowExW(
                        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                        w!("GlassShellBackdrop"),
                        w!(""),
                        WS_POPUP,
                        0,
                        0,
                        100,
                        60,
                        HWND::default(),
                        HMENU::default(),
                        hinstance,
                        None,
                    )?);
                    apply_backdrop_ex(
                        fallback_guard.hwnd(),
                        if initial_blur {
                            BackdropStyle::BlurBehind
                        } else {
                            BackdropStyle::None
                        },
                        config.theme.dark_mode,
                        true,
                    );
                    (fallback_guard, None)
                }
            };

            let dock_guard = HwndGuard(CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("GlassShellDock"),
                w!("GlassShell"),
                WS_POPUP,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                600,
                80,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )?);

            let dpi = (mon.dpi as f32).max(96.0);
            let hide_tb = config.dock.enabled && config.dock.hide_windows_taskbar;
            let dark = config.theme.dark_mode;
            let taskbar_guard = TaskbarGuard::new(hide_tb);

            let preview = DwmPreviewPopup::new_themed(&config.dock, &config.theme);
            if let Some(ref p) = preview {
                p.update_settings_themed_ex(&config.dock, &config.theme, initial_blur);
                p.set_language(glass_win_shell::detect_os_lang(&config.general.language));
            }
            let _dark = dark;
            let surface = GfxSurface::new_with_options(
                dock_guard.hwnd(),
                600,
                80,
                dpi,
                config.performance.hardware_acceleration,
            )?;
            let edge_trigger_hwnd = edge_trigger_guard.take();
            let backdrop_hwnd = backdrop_guard.take();
            let dock_hwnd = dock_guard.take();
            let power_notify = PowerSettingNotifyGuard::register_energy_saver(dock_hwnd);
            let tray_lang = glass_win_shell::detect_os_lang(&config.general.language);
            let model = DockModel::new(config);
            let renderer = DockRenderer::new();

            let mut state = DockHostState {
                dock_hwnd,
                backdrop_hwnd,
                composition_blur,
                follow_sensors: Vec::new(),
                edge_trigger_hwnd,
                surface,
                model,
                renderer,
                preview,
                taskbar_guard,
                bottom_appbar: None,
                _power_notify: power_notify,
                action_callback,
                dpi,
                monitor_rect: mon.rect,
                screen_w_px,
                screen_h_px,
                overlay_x_px: 0,
                overlay_y_px: 0,
                overlay_w_px: 0,
                overlay_h_px: 0,
                tracking_mouse: false,
                apps_notify_alive: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
                on_desktop: true,
                has_maximized_or_overlapping: false,
                edge_revealed: false,
                drag_active: false,
                drag_state: DockDragState::default(),
                drag_hover_item_idx: None,
                drag_hover_activated_idx: None,
                press_origin_item_idx: None,
                press_captured: false,
                reorder_candidate_pinned_idx: None,
                reorder_press_x_dip: 0.0,
                reorder_press_y_dip: 0.0,
                reorder_dragging: false,
                reorder_moved: false,
                menu_open: false,
                dock_slid_hidden: false,
                dock_window_visible: false,
                raised_above_start_menu: false,
                backdrop_shown: false,
                backdrop_recreate_pending: false,
                backdrop_recreate_force: false,
                backdrop_nudged: false,
                battery_saver_active,
                reveal_timer_armed: false,
                watchdog_armed: false,
                is_expanded: false,
                needs_render: true,
                surface_drawn_once: false,
                last_visual_slide_px: f32::NAN,
                animating: false,
                only_beat: false,
                rim_lit: false,
                last_frame: Instant::now(),
                last_cache_prune: Instant::now(),
                last_pill_rect_px: (0, 0, 0, 0),
                last_pill_rect_dip: (0.0, 0.0, 0.0, 0.0),
                last_pill_radius_px: 0,
                last_hit_rgn_px: None,
                pending_preview_id: None,
                pending_preview_windows: Vec::new(),
                pending_preview_anchor: (0, 0),
                pending_preview_icon_rect: None,
                last_fg_hwnd: 0,
            };

            state.refresh_windows();
            set_window_list_listener(dock_hwnd.0 as isize, WM_APP_WINDOWS_CHANGED);
            glass_win_shell::request_apps_scan_notify(
                dock_hwnd.0 as isize,
                WM_APP_WINDOWS_CHANGED,
                std::sync::Arc::clone(&state.apps_notify_alive),
            );
            if state.model.config.dock.enabled {
                state.sync_overlay_bounds(false);
                state.sync_bottom_appbar();

                if !state.dock_slid_hidden && !state.model.is_fullscreen_hidden {
                    state.dock_window_visible = true;
                    let _ = SetWindowPos(
                        dock_hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                state.render_step();
                state.ensure_backdrop_below_dock();
            } else {
                let _ = ShowWindow(dock_hwnd, SW_HIDE);
                let _ = ShowWindow(backdrop_hwnd, SW_HIDE);
            }
            add_tray_icon(dock_hwnd, tray_lang);

            // Enable Desktop-to-Dock Drag & Drop (OLE IDropTarget + WM_DROPFILES fallback)
            let dock_drop_target = DockDropTarget::new(DockHostDropCallbacks);
            let _ = RegisterDragDrop(dock_hwnd, &dock_drop_target);
            let edge_drop_target = DockDropTarget::new(EdgeDropCallbacks);
            let _ = RegisterDragDrop(edge_trigger_hwnd, &edge_drop_target);
            DragAcceptFiles(dock_hwnd, true);
            let _ = ChangeWindowMessageFilterEx(dock_hwnd, WM_DROPFILES, MSGFLT_ALLOW, None);
            let _ = ChangeWindowMessageFilterEx(dock_hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
            let _ = ChangeWindowMessageFilterEx(dock_hwnd, WM_COPYGLOBALDATA, MSGFLT_ALLOW, None);

            // Register Explorer TaskbarCreated broadcast so taskbar hiding & tray icon recover
            // event-driven without any permanent 750ms idle polling timer.
            TASKBAR_CREATED_MSG.store(
                RegisterWindowMessageW(w!("TaskbarCreated")),
                Ordering::Relaxed,
            );
            state.sync_watchdog_timer();
            state.sync_follow_sensors();

            HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    *g = Some(state);
                }
            });

            Ok(Self {
                hwnd: dock_hwnd,
                backdrop_hwnd,
                edge_trigger_hwnd,
            })
        }
    }

    /// Returns the live bottom clearance occupied by the Dock in DIPs (`0.0` when hidden or disabled).
    pub fn current_bottom_clearance_dip(&self) -> f32 {
        HOST.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|h| h.bottom_clearance_dip()))
                .unwrap_or(0.0)
        })
    }

    pub fn set_media_playing(&self, playing: bool) {
        HOST.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    if host.model.media_playing != playing {
                        host.model.media_playing = playing;
                        host.sync_dock_viz_lease();
                        if host.model.config.dock.visualizer_beat_border {
                            host.mark_animating();
                        }
                    }
                }
            }
        });
    }

    pub fn is_animating(&self) -> bool {
        is_dock_animating_global()
    }

    pub fn step_frame(&self) {
        let _ = step_dock_frame_global();
    }

    /// Rebuilds the Dock on the new GPU device and repaints it.
    pub fn handle_device_lost(&self) {
        HOST.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    if host
                        .surface
                        .recover_from_device_loss(host.dock_hwnd, "dock")
                    {
                        host.renderer.clear_gpu_bitmaps();
                        host.surface_drawn_once = false;
                        host.last_visual_slide_px = f32::NAN;
                        host.needs_render = true;
                    }
                    host.refresh_windows_inner(true);
                }
            }
        });
    }

    pub fn refresh_windows(&self) {
        HOST.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.refresh_windows();
                }
            }
        });
    }

    pub fn check_window_bounds(&self) {
        HOST.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.check_window_bounds_lightweight();
                }
            }
        });
    }

    pub fn apply_config(&self, cfg: AppConfig) {
        apply_dock_config_global(cfg);
    }

    /// Captures the minimized-dock thumbnail while the window is still on screen. The
    /// minimize animation itself is the native Windows one.
    pub fn on_external_minimize_start(&self, hwnd: isize) {
        HOST.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.capture_minimized_thumb_if_enabled(hwnd);
                    host.schedule_backdrop_zorder_settle(380);
                }
            }
        });
    }
}

impl Drop for DockController {
    fn drop(&mut self) {
        audio_viz_set_client(VIZ_CLIENT_DOCK, false);
        set_window_list_listener(0, 0);
        remove_tray_icon(self.hwnd);
        let active_backdrop = HOST
            .with(|c| {
                c.try_borrow_mut()
                    .ok()
                    .and_then(|mut g| g.take())
                    .map(|mut h| {
                        h.apps_notify_alive.store(false, Ordering::Release);
                        h.drop_follow_sensors();
                        h.backdrop_hwnd
                    })
            })
            .unwrap_or(self.backdrop_hwnd);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_AUTOHIDE_ID);
            let _ = KillTimer(self.hwnd, TIMER_PREVIEW_SHOW_ID);
            let _ = KillTimer(self.hwnd, TIMER_WATCHDOG_ID);
            let _ = KillTimer(self.hwnd, TIMER_BACKDROP_SETTLE_ID);
            let _ = KillTimer(self.hwnd, TIMER_DRAG_ACTIVATE_ID);
            let _ = KillTimer(self.hwnd, TIMER_REVEAL_ID);
            if !self.hwnd.0.is_null() {
                let _ = RevokeDragDrop(self.hwnd);
                let _ = DestroyWindow(self.hwnd);
            }
            if !active_backdrop.0.is_null() {
                let _ = DestroyWindow(active_backdrop);
            }
            if !self.edge_trigger_hwnd.0.is_null() {
                let _ = RevokeDragDrop(self.edge_trigger_hwnd);
                let _ = DestroyWindow(self.edge_trigger_hwnd);
            }
        }
        restore_taskbar();
    }
}

/// Applies one of the 4 Dock `+ Add Item ▸` submenu actions directly to `cfg`.
/// Returns `true` if `cmd` matched and modified `cfg`.
pub fn apply_dock_add_item_cmd(
    cfg: &mut AppConfig,
    cmd: usize,
    insert_after_pinned_idx: Option<usize>,
) -> bool {
    match cmd {
        CMD_ADD_START => {
            cfg.dock.show_start_button = !cfg.dock.show_start_button;
            true
        }
        CMD_ADD_LAUNCHPAD => {
            cfg.dock.show_launchpad_button = !cfg.dock.show_launchpad_button;
            true
        }
        CMD_ADD_SPOTLIGHT => {
            cfg.dock.show_search_button = !cfg.dock.show_search_button;
            true
        }
        CMD_ADD_SEPARATOR => {
            let len = cfg.dock.pinned_apps.len();
            let idx = match insert_after_pinned_idx {
                Some(after) => (after + 1).min(len),
                None => cfg
                    .dock
                    .pinned_apps
                    .iter()
                    .rposition(|p| !p.is_separator())
                    .map(|last| (last + 1).min(len))
                    .unwrap_or(len),
            };
            cfg.dock.pinned_apps.insert(idx, PinnedApp::separator());
            true
        }
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DockEnabledTransition {
    pub sync_taskbar_hidden: bool,
    pub clear_slid_hidden: bool,
    pub force_edge_reveal: bool,
    pub show_immediately: bool,
}

fn plan_dock_enabled_transition(
    old_enabled: bool,
    new_enabled: bool,
    is_fullscreen_hidden: bool,
) -> Option<DockEnabledTransition> {
    if !old_enabled && new_enabled {
        Some(DockEnabledTransition {
            sync_taskbar_hidden: true,
            clear_slid_hidden: true,
            force_edge_reveal: true,
            show_immediately: !is_fullscreen_hidden,
        })
    } else {
        None
    }
}

/// Applies a rectangle (window-local px) as a window hit region, or clears it with `None`.
/// On success Windows owns the HRGN; delete it only if `SetWindowRgn` fails.
fn apply_window_hit_region(hwnd: HWND, rect: Option<(i32, i32, i32, i32)>) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let rgn = match rect {
            Some((l, t, r, b)) => CreateRectRgn(l, t, r, b),
            None => HRGN::default(),
        };
        if SetWindowRgn(hwnd, rgn, false) == 0 && !rgn.0.is_null() {
            let _ = windows::Win32::Graphics::Gdi::DeleteObject(rgn);
        }
    }
}

/// Active hover band height from the Dock bottom edge, in DIP.
/// While the Start Menu keeps the Dock visible, hover collapses to the resting pill band so the
/// Start Menu pager above it stays clickable.
fn dock_active_height_dip(
    pill_h_dip: f32,
    max_icon_size_dip: f32,
    bottom_margin_dip: f32,
    tracking_or_expanded: bool,
    keep_visible: bool,
) -> f32 {
    if keep_visible || !tracking_or_expanded {
        pill_h_dip + bottom_margin_dip + 12.0
    } else {
        max_icon_size_dip + bottom_margin_dip + 24.0
    }
}

fn should_raise_dock_above_start_menu(keep_visible: bool, visible: bool, active: bool) -> bool {
    keep_visible && visible && active
}

/// While the Start Menu keeps the Dock visible, the overlay stays clipped to the resting pill
/// except while the cursor is inside the Dock (so magnified icons and their tooltips draw without
/// being cut by `SetWindowRgn`). Any other time it stays clipped so it does not swallow
/// clicks/wheel aimed at the Start Menu footer above it.
fn dock_hit_region_may_unclip(
    keep_visible: bool,
    expanded: bool,
    any_magnified: bool,
    preview_open: bool,
    mouse_inside: bool,
    drop_hover: bool,
) -> bool {
    if keep_visible {
        return mouse_inside;
    }
    expanded || any_magnified || preview_open || mouse_inside || drop_hover
}

/// Re-evaluates Dock auto-hide when the Start Menu asks to keep the Dock visible or releases it.
pub fn sync_start_menu_dock_override() {
    HOST.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(host) = guard.as_mut() {
                let keep_visible = glass_gfx::start_menu_keep_dock_visible();
                if keep_visible {
                    glass_gfx::set_start_menu_keep_dock_hwnd(host.dock_hwnd.0 as isize);
                } else {
                    host.raised_above_start_menu = false;
                    glass_gfx::set_start_menu_keep_dock_hwnd(0);
                }
                host.evaluate_auto_hide();
                host.mark_animating();
            }
        }
    });
}
/// [`DockController::apply_config`] for code that runs while a popup holds the main loop.
pub fn apply_dock_config_global(cfg: AppConfig) {
    HOST.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(host) = guard.as_mut() {
                host.apply_config(cfg);
            }
        }
    });
}

/// `false` while only the music pulse of the rim needs frames: the loop may skip display frames
/// until the next visualizer snapshot, the Dock would paint the same picture.
pub fn dock_needs_every_frame_global() -> bool {
    HOST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|h| h.needs_render || !h.only_beat))
            .unwrap_or(false)
    }) && is_dock_animating_global()
}

pub fn is_dock_animating_global() -> bool {
    HOST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| {
                g.as_ref().map(|h| {
                    let preview_moving = h
                        .preview
                        .as_ref()
                        .map(|p| p.is_animating())
                        .unwrap_or(false);
                    h.animating || h.needs_render || preview_moving || h.listens_for_beat()
                })
            })
            .unwrap_or(false)
    })
}

pub fn step_dock_frame_global() -> bool {
    HOST.with(|c| {
        c.try_borrow_mut()
            .ok()
            .and_then(|mut guard| {
                let host = guard.as_mut()?;
                host.raise_above_start_menu_if_needed();
                host.render_step();
                Some(host.animating || host.needs_render)
            })
            .unwrap_or(false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_icon_column_extends_to_monitor_bottom_and_keeps_bottom_edge_in_corridor() {
        let icon_column = preview_icon_column_rect_px(0, 900, 590.0, 160.0, 60.0, 1080, 96.0);
        assert_eq!(icon_column, (560, 1000, 620, 1080));
        let preview = (400, 760, 800, 960);
        assert!(crate::preview::is_cursor_inside_dock_preview_corridor(
            (590, 1079),
            preview,
            Some(icon_column),
            96.0
        ));
        assert!(!crate::preview::is_cursor_inside_dock_preview_corridor(
            (590, 1079),
            preview,
            Some((560, 1000, 620, 1060)),
            96.0
        ));
    }

    #[test]
    fn dock_raises_above_start_menu_only_while_keep_visible_and_active() {
        assert!(should_raise_dock_above_start_menu(true, true, true));
        assert!(!should_raise_dock_above_start_menu(false, true, true));
        assert!(!should_raise_dock_above_start_menu(true, false, true));
        assert!(!should_raise_dock_above_start_menu(true, true, false));
    }

    #[test]
    fn dock_hit_region_stays_clipped_while_start_menu_is_open() {
        // Cursor inside the Dock: unclip so magnified icons and their tooltips are not cut.
        assert!(dock_hit_region_may_unclip(
            true, false, false, false, true, false
        ));
        assert!(dock_hit_region_may_unclip(
            true, true, true, true, true, true
        ));
        // Cursor outside the Dock: always clipped to the pill even if icons/bounce/preview/drop
        // flags are still set, so the Start Menu pager and footer stay clickable.
        assert!(!dock_hit_region_may_unclip(
            true, true, true, true, false, true
        ));
        assert!(!dock_hit_region_may_unclip(
            true, false, false, false, false, false
        ));
        // Without the Start Menu open, behavior is unchanged.
        assert!(dock_hit_region_may_unclip(
            false, true, false, false, false, false
        ));
        assert!(dock_hit_region_may_unclip(
            false, false, true, false, false, false
        ));
        assert!(dock_hit_region_may_unclip(
            false, false, false, true, false, false
        ));
        assert!(dock_hit_region_may_unclip(
            false, false, false, false, true, false
        ));
        assert!(dock_hit_region_may_unclip(
            false, false, false, false, false, true
        ));
        assert!(!dock_hit_region_may_unclip(
            false, false, false, false, false, false
        ));
    }

    #[test]
    fn dock_active_height_collapses_to_resting_pill_while_start_menu_open() {
        let pill_h = 54.0;
        let max_icon = 90.0;
        let margin = 8.0;
        let resting = pill_h + margin + 12.0;
        let expanded = max_icon + margin + 24.0;
        assert_eq!(
            dock_active_height_dip(pill_h, max_icon, margin, true, true),
            resting
        );
        assert_eq!(
            dock_active_height_dip(pill_h, max_icon, margin, false, true),
            resting
        );
        assert_eq!(
            dock_active_height_dip(pill_h, max_icon, margin, true, false),
            expanded
        );
        assert_eq!(
            dock_active_height_dip(pill_h, max_icon, margin, false, false),
            resting
        );
    }

    #[test]
    fn own_window_menu_has_nothing_that_acts_on_the_shell() {
        let action = |id| PopoverEntry::action(id, "x", None, false, false);
        let menu = || {
            vec![
                action(CMD_ACTIVATE),
                action(CMD_TOGGLE_ALWAYS_ON_TOP),
                action(CMD_LAUNCH_NEW),
                action(CMD_HIDE_TO_TRAY),
                PopoverEntry::Separator,
                action(CMD_RUN_AS_ADMIN),
                action(CMD_PIN_TOGGLE),
                PopoverEntry::Separator,
                action(CMD_CLOSE_WIN),
                action(CMD_FORCE_QUIT),
            ]
        };
        let ids = |entries: Vec<PopoverEntry>| -> Vec<usize> {
            entries
                .iter()
                .map(|e| match e {
                    PopoverEntry::Action { id, .. } => *id,
                    _ => 0,
                })
                .collect()
        };
        assert_eq!(
            ids(trim_item_menu(menu(), true, true)),
            vec![CMD_ACTIVATE, 0, CMD_CLOSE_WIN]
        );
        let other_app = ids(trim_item_menu(menu(), false, true));
        assert!(!other_app.contains(&CMD_PIN_TOGGLE));
        assert!(other_app.contains(&CMD_FORCE_QUIT));
        assert_eq!(ids(trim_item_menu(menu(), false, false)).len(), 10);
    }

    #[test]
    fn a_click_on_the_wallpaper_does_not_bring_a_hidden_dock() {
        // (auto_hide, auto_hide_maximized, always_show_on_desktop, desktop free, covered, held)
        let show = |hide, hide_max, on_desktop, free, covered, held| {
            let cfg = DockConfig {
                auto_hide: hide,
                auto_hide_maximized: hide_max,
                always_show_on_desktop: on_desktop,
                ..DockConfig::default()
            };
            dock_should_show(&cfg, free, covered, held)
        };
        // An open window above the Dock, whatever has the focus.
        assert!(!show(true, true, true, false, false, false));
        // Free desktop: only with the setting.
        assert!(show(true, true, true, true, false, false));
        assert!(!show(true, true, false, true, false, false));
        // The pointer, a drag or a menu always wins.
        assert!(show(true, true, true, false, true, true));
        // Hiding under windows only.
        assert!(show(false, true, true, false, false, false));
        assert!(!show(false, true, true, false, true, false));
        // Always on the screen.
        assert!(show(false, false, false, false, true, false));
    }

    #[test]
    fn dock_reserves_work_area_only_when_pinned_visible() {
        let mut cfg = DockConfig::default();
        // Default has auto_hide=true & auto_hide_maximized=true -> no bottom reservation.
        assert!(!should_dock_reserve_work_area(&cfg));

        // Turning off only auto_hide while auto_hide_maximized stays on -> still no reservation.
        cfg.auto_hide = false;
        assert!(!should_dock_reserve_work_area(&cfg));

        // Pinned visible with reserve_work_area=true -> reserve exact resting height.
        cfg.auto_hide_maximized = false;
        cfg.reserve_work_area = true;
        assert!(should_dock_reserve_work_area(&cfg));

        // Explicit opt-out -> no reservation.
        cfg.reserve_work_area = false;
        assert!(!should_dock_reserve_work_area(&cfg));

        // Disabled dock -> no reservation.
        cfg.reserve_work_area = true;
        cfg.enabled = false;
        assert!(!should_dock_reserve_work_area(&cfg));
    }

    #[test]
    fn recent_documents_go_on_top_only_when_there_are_some() {
        let mut entries = vec![PopoverEntry::action(CMD_ACTIVATE, "x", None, false, false)];
        add_recent_submenu(&mut entries, Some(&[]), UiLang::En);
        assert_eq!(entries.len(), 1);
        let docs = [RecentDoc {
            name: "a".repeat(60),
            path: r"C:\a.txt".into(),
            args: String::new(),
        }];
        add_recent_submenu(&mut entries, Some(&docs), UiLang::En);
        assert_eq!(entries.len(), 3);
        let PopoverEntry::Submenu { items, .. } = &entries[0] else {
            panic!("submenu first");
        };
        assert_eq!(items[0].id(), Some(CMD_RECENT_BASE));
        assert_eq!(items[0].label().map(|l| l.chars().count()), Some(42));

        // A list that is late keeps its place with a note, whatever it turns out to be.
        let mut entries = vec![PopoverEntry::action(CMD_ACTIVATE, "x", None, false, false)];
        add_recent_submenu(&mut entries, None, UiLang::En);
        assert_eq!(entries.len(), 3);
        for rows in [
            recent_rows(None, UiLang::En),
            recent_rows(Some(&[]), UiLang::En),
        ] {
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id(), Some(CMD_RECENT_NOTE));
        }
    }

    #[test]
    fn a_late_list_fills_its_own_menu_only() {
        let open = || {
            let (tx, from) = std::sync::mpsc::channel();
            let menu = RecentMenu {
                aumid: "a".into(),
                lang: UiLang::En,
                from,
                docs: None,
            };
            RECENT_MENU.with(|cell| cell.replace(Some(menu)));
            tx
        };
        let has_list =
            || RECENT_MENU.with(|c| c.borrow().as_ref().is_some_and(|m| m.docs.is_some()));
        let first = open();
        fill_open_recent_menu();
        assert!(!has_list(), "nothing has come yet");
        let second = open();
        assert!(first.send(Vec::new()).is_err(), "its menu is closed");
        fill_open_recent_menu();
        assert!(!has_list());
        second.send(Vec::new()).unwrap();
        fill_open_recent_menu();
        assert!(has_list());
        RECENT_MENU.with(|cell| cell.take());
    }

    #[test]
    fn launchpad_menu_shares_winx_entries_in_exact_order() {
        let lp = build_launchpad_menu(glass_core::UiLang::En, true);
        let start = build_start_winx_menu(glass_core::UiLang::En, true);
        let lp_ids: Vec<Option<usize>> = lp.iter().map(|e| e.id()).collect();
        let start_ids: Vec<Option<usize>> = start.iter().map(|e| e.id()).collect();

        // Top: Open Launchpad, Refresh Apps, Separator
        assert_eq!(lp_ids[0], Some(WINX_OPEN_LAUNCHPAD));
        assert_eq!(lp_ids[1], Some(WINX_REFRESH_LAUNCHPAD));
        assert!(matches!(lp[2], PopoverEntry::Separator));

        // Middle: exact shared Win+X section (excluding Start's trailing Remove from Dock)
        let shared_len = start.len() - 2;
        assert_eq!(&lp_ids[3..3 + shared_len], &start_ids[..shared_len]);
        let lp_sub = lp.iter().find_map(|e| match e {
            PopoverEntry::Submenu { items, .. }
                if items.iter().any(|i| i.id() == Some(WINX_EVENT)) =>
            {
                Some(items)
            }
            _ => None,
        });
        let start_sub = start.iter().find_map(|e| match e {
            PopoverEntry::Submenu { items, .. }
                if items.iter().any(|i| i.id() == Some(WINX_EVENT)) =>
            {
                Some(items)
            }
            _ => None,
        });
        assert_eq!(
            lp_sub.map(|v| v.iter().map(|e| e.id()).collect::<Vec<_>>()),
            start_sub.map(|v| v.iter().map(|e| e.id()).collect::<Vec<_>>())
        );

        // Tail: Separator, red Remove from Dock (Launchpad)
        assert!(matches!(lp[lp.len() - 2], PopoverEntry::Separator));
        assert_eq!(lp[lp.len() - 1].id(), Some(WINX_REMOVE_LAUNCHPAD));
        assert!(lp[lp.len() - 1].is_danger());
    }

    #[test]
    fn start_menu_groups_seven_secondary_items_in_system_tools_submenu() {
        let start = build_start_winx_menu(glass_core::UiLang::En, true);
        let sub = start.iter().find_map(|e| match e {
            PopoverEntry::Submenu { items, .. }
                if items.iter().any(|i| i.id() == Some(WINX_EVENT)) =>
            {
                Some(items)
            }
            _ => None,
        });
        let items = sub.expect("System Tools submenu missing");
        let sub_ids: Vec<usize> = items.iter().filter_map(|e| e.id()).collect();
        assert_eq!(
            sub_ids,
            vec![
                WINX_EVENT,
                WINX_DEVMAN,
                WINX_DISK,
                WINX_COMPMGMT,
                WINX_NET,
                WINX_CONTROL,
                WINX_MOBILITY,
            ]
        );
        // Verify Windows Terminal preferred and keycaps attached.
        assert!(start.iter().any(|e| e.label() == Some("Windows Terminal")));
        assert!(start
            .iter()
            .any(|e| e.label() == Some("Windows Terminal (Admin)")));
        assert!(start
            .iter()
            .any(|e| e.id() == Some(WINX_SEARCH) && e.shortcut() == Some("Alt+Space")));
        assert!(start
            .iter()
            .any(|e| e.id() == Some(WINX_RUN) && e.shortcut() == Some("Win+R")));
        assert!(start
            .iter()
            .any(|e| e.id() == Some(WINX_TASKMGR) && e.shortcut() == Some("Ctrl+Shift+Esc")));
    }

    #[test]
    fn dock_menu_anchor_clears_magnified_icon_and_dock_by_ten_dip() {
        // Magnified Steam icon rises above dock_top -> anchor clears icon top by 10 DIP.
        assert!((compute_dock_menu_anchor_y_dip(1000.0, Some(962.0)) - 952.0).abs() < 1e-4);
        // Non-magnified icon below dock_top -> anchor clears dock_top by 10 DIP.
        assert!((compute_dock_menu_anchor_y_dip(1000.0, Some(1008.0)) - 990.0).abs() < 1e-4);
        // Empty space click -> anchor clears dock_top by 10 DIP.
        assert!((compute_dock_menu_anchor_y_dip(1000.0, None) - 990.0).abs() < 1e-4);
    }

    #[test]
    fn tray_menu_without_a_dock_opens_at_the_pointer() {
        assert_eq!(compute_dock_free_menu_anchor_y_px(1430, None, 10), 1420);
        assert_eq!(
            compute_dock_free_menu_anchor_y_px(1430, Some(1350), 10),
            1340
        );
    }

    #[test]
    fn compute_backdrop_pill_px_scales_and_clamps_radius() {
        let (x, y, w, h, r) = compute_backdrop_pill_px((10.0, 20.0, 200.0, 50.0), 30.0, 96.0);
        assert_eq!((x, y, w, h), (10.5, 20.5, 199.0, 49.0));
        assert!(
            (r - 23.5).abs() < 1e-4,
            "corner radius should clamp to 0.48 * h = 24 - 0.5"
        );

        let (x2, y2, w2, h2, r2) = compute_backdrop_pill_px((10.0, 20.0, 200.0, 60.0), 20.0, 144.0);
        assert_eq!((x2, y2, w2, h2), (15.5, 30.5, 299.0, 89.0));
        assert!((r2 - 29.5).abs() < 1e-4);
    }

    #[test]
    fn dock_watchdog_interval_is_none_at_idle_and_750ms_while_hovering() {
        assert_eq!(
            compute_dock_watchdog_interval_ms(true, false, false, false),
            None
        );
        assert_eq!(
            compute_dock_watchdog_interval_ms(true, true, true, true),
            None
        );
        assert_eq!(
            compute_dock_watchdog_interval_ms(false, false, true, false),
            None
        );
        assert_eq!(
            compute_dock_watchdog_interval_ms(true, false, true, false),
            Some(750)
        );
        assert_eq!(
            compute_dock_watchdog_interval_ms(true, false, false, true),
            Some(750)
        );
    }

    #[test]
    fn edge_drag_leave_resets_drag_active_and_handles_edge_to_dock_handoff() {
        let mut ds = DockDragState::default();
        assert!(!ds.is_active());

        // Case 1: Enter edge trigger, then leave without entering Dock -> resets cleanly
        ds.on_edge_enter_or_over();
        assert!(ds.is_active());
        assert!(ds.on_edge_leave());
        assert!(!ds.is_active());

        // Case 2: Enter edge trigger, move onto Dock, then edge fires leave -> stays active until Dock leaves
        ds.on_edge_enter_or_over();
        ds.on_dock_enter_or_over();
        assert!(!ds.on_edge_leave());
        assert!(ds.is_active());
        assert!(ds.on_dock_leave());
        assert!(!ds.is_active());

        // Case 3: Drop clears both flags immediately
        ds.on_edge_enter_or_over();
        ds.on_dock_enter_or_over();
        ds.on_drop();
        assert!(!ds.is_active());
    }

    #[test]
    fn dock_context_menu_does_not_use_broken_wifi_open_network_key() {
        let src = include_str!("window.rs");
        assert!(
            !src.contains("lang.t(\"wifi.open_network\")"),
            "Dock context menu must use common.open_verb, never wifi.open_network"
        );
        assert_ne!(
            glass_core::UiLang::En.t("common.open_verb"),
            "common.open_verb"
        );
    }

    #[test]
    fn dock_reenable_transition_forces_sync_and_immediate_reveal() {
        assert_eq!(plan_dock_enabled_transition(false, false, false), None);
        assert_eq!(plan_dock_enabled_transition(true, true, false), None);
        assert_eq!(plan_dock_enabled_transition(true, false, false), None);

        let tx = plan_dock_enabled_transition(false, true, false)
            .expect("re-enabling dock must plan reveal transition");
        assert!(tx.sync_taskbar_hidden);
        assert!(tx.clear_slid_hidden);
        assert!(tx.force_edge_reveal);
        assert!(tx.show_immediately);

        let tx_fs = plan_dock_enabled_transition(false, true, true)
            .expect("re-enabling dock in fullscreen must still reset hidden flags");
        assert!(tx_fs.sync_taskbar_hidden);
        assert!(tx_fs.clear_slid_hidden);
        assert!(tx_fs.force_edge_reveal);
        assert!(!tx_fs.show_immediately);
    }

    #[test]
    fn dock_add_item_submenu_actions_and_separator_roundtrip_toml() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps.clear();
        cfg.dock.pinned_apps.push(PinnedApp {
            name: "Explorer".into(),
            path: r"C:\Windows\explorer.exe".into(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        });
        cfg.dock.pinned_apps.push(PinnedApp {
            name: "Notepad".into(),
            path: r"C:\Windows\System32\notepad.exe".into(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        });
        let init_start = cfg.dock.show_start_button;
        let init_lp = cfg.dock.show_launchpad_button;
        let init_search = cfg.dock.show_search_button;

        assert!(apply_dock_add_item_cmd(&mut cfg, CMD_ADD_START, None));
        assert_eq!(cfg.dock.show_start_button, !init_start);
        assert!(apply_dock_add_item_cmd(&mut cfg, CMD_ADD_LAUNCHPAD, None));
        assert_eq!(cfg.dock.show_launchpad_button, !init_lp);
        assert!(apply_dock_add_item_cmd(&mut cfg, CMD_ADD_SPOTLIGHT, None));
        assert_eq!(cfg.dock.show_search_button, !init_search);
        assert!(apply_dock_add_item_cmd(
            &mut cfg,
            CMD_ADD_SEPARATOR,
            Some(0)
        ));
        assert!(cfg.dock.pinned_apps[1].is_separator());

        // Empty-space separator appends cleanly after last non-separator app
        assert!(apply_dock_add_item_cmd(&mut cfg, CMD_ADD_SEPARATOR, None));
        assert_eq!(cfg.dock.pinned_apps.len(), 4);
        assert!(cfg.dock.pinned_apps[3].is_separator());
        assert!(!apply_dock_add_item_cmd(&mut cfg, 99999, None));

        // Full TOML persistence round-trip via AppConfig export/load (no extra crate deps)
        let tmp_path = std::env::temp_dir().join(format!(
            "glass_dock_add_item_roundtrip_{}.toml",
            std::process::id()
        ));
        cfg.export_to_path(&tmp_path).expect("export config");
        let parsed = AppConfig::load_from_path(&tmp_path).expect("load config");
        let _ = std::fs::remove_file(&tmp_path);
        assert_eq!(parsed.dock.show_start_button, !init_start);
        assert_eq!(parsed.dock.show_launchpad_button, !init_lp);
        assert_eq!(parsed.dock.show_search_button, !init_search);
        assert_eq!(
            parsed
                .dock
                .pinned_apps
                .iter()
                .filter(|p| p.is_separator())
                .count(),
            2
        );

        // Remove separator keeps everything else synced
        let mut model = crate::model::DockModel::new(parsed);
        model.remove_separator(1);
        assert!(
            model
                .config
                .dock
                .pinned_apps
                .iter()
                .filter(|p| p.is_separator())
                .count()
                == 1
        );
    }

    #[test]
    fn dock_reserved_height_and_clearance_avoid_double_subtraction() {
        let mut cfg = DockConfig::default();
        cfg.enabled = true;
        cfg.icon_size = 48.0;
        cfg.padding_y = 6.0;
        cfg.bottom_margin = 8.0;

        // Exact Dock pill height (48 + 12 + 4 = 64) + bottom_margin (8) + 2 DIP gap = 74 DIP.
        assert!((compute_dock_resting_reserved_height_dip(&cfg) - 74.0).abs() < f32::EPSILON);

        // AlwaysShow + reserve_work_area = true: work_rect already excludes Dock, so extra clearance is 0.
        cfg.auto_hide = false;
        cfg.auto_hide_maximized = false;
        cfg.reserve_work_area = true;
        assert!(should_dock_reserve_work_area(&cfg));
        assert_eq!(compute_dock_bottom_clearance_dip(&cfg, false, false), 0.0);

        // AlwaysShow + reserve_work_area = false: work_rect reaches monitor bottom, so popups clear Dock.
        cfg.reserve_work_area = false;
        assert!(!should_dock_reserve_work_area(&cfg));
        assert!(compute_dock_bottom_clearance_dip(&cfg, false, false) >= 74.0);

        // AutoHide: zero reserved work area; clearance is 0 while slid hidden and > 0 while hovered open.
        cfg.auto_hide = true;
        cfg.reserve_work_area = true;
        assert!(!should_dock_reserve_work_area(&cfg));
        assert_eq!(compute_dock_bottom_clearance_dip(&cfg, false, true), 0.0);
        assert!(compute_dock_bottom_clearance_dip(&cfg, false, false) >= 74.0);

        // Fullscreen hidden always yields 0 clearance.
        assert_eq!(compute_dock_bottom_clearance_dip(&cfg, true, false), 0.0);
    }
}
