use crate::calc::eval_math_expression;
use glass_core::{MemoryBudget, Spring, ThemeConfig, UiLang};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged, draw_specular_rim,
    draw_vec_bolt, draw_vec_lock, draw_vec_search, draw_vec_theme, force_foreground_window,
    monitor_from_cursor, ActiveModalGuard, DesignTokens, FontWeight, GfxSurface,
    GlassBackdropWindow, IconBitmap, PopupAlignX, PopupAlignY, TextAlign,
};
use glass_win_shell::{
    activate_or_toggle_window, clear_clipboard_history, copy_text_to_clipboard,
    enumerate_app_windows, extract_icon_for_app, extract_icon_from_hwnd,
    get_cached_installed_apps_with_rev, is_apps_scan_in_progress, is_clipboard_history_enabled,
    is_installed_apps_cache_fresh, launch_app, request_apps_scan_notify, restore_clipboard_entry,
    search_clipboard_history, ClipboardEntry, ClipboardEntryKind, ComApartmentGuard, InstalledApp,
    WinXAction, WindowInfo,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_CONTROL, VK_DOWN,
    VK_ESCAPE, VK_MENU, VK_RETURN, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, IsWindow, LoadCursorW, PeekMessageW,
    PostMessageW, PostQuitMessage, RegisterClassExW, SetWindowPos, ShowWindow, TranslateMessage,
    WaitMessage, HMENU, HWND_TOPMOST, IDC_ARROW, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SW_HIDE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_SYSKEYDOWN,
    WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_SPOT_APPS_READY: u32 = WM_APP + 61;
const WM_APP_SPOT_ICON_READY: u32 = WM_APP + 62;

type SpotRawIcon = Option<(u32, u32, Vec<u8>)>;

enum SpotIconJobKind {
    App {
        launch_path: String,
        icon_path: Option<String>,
    },
    Window {
        hwnd: isize,
        exe_path: String,
    },
}

struct SpotIconJob {
    key: String,
    kind: SpotIconJobKind,
}

struct SpotIconWorker {
    tx: Sender<SpotIconJob>,
    ready: Arc<Mutex<Vec<(String, SpotRawIcon)>>>,
}

impl SpotIconWorker {
    fn start(notify_hwnd: isize, alive: Arc<AtomicBool>) -> Self {
        let (tx, rx) = mpsc::channel::<SpotIconJob>();
        let ready = Arc::new(Mutex::new(Vec::<(String, SpotRawIcon)>::new()));
        let ready_bg = Arc::clone(&ready);
        let _ = thread::Builder::new()
            .name("glass-spot-icons".into())
            .spawn(move || {
                let _com = ComApartmentGuard::init_sta().ok();
                while let Ok(job) = rx.recv() {
                    if !alive.load(Ordering::Acquire) {
                        break;
                    }
                    let raw = match job.kind {
                        SpotIconJobKind::App {
                            launch_path,
                            icon_path,
                        } => extract_icon_for_app(&launch_path, icon_path.as_deref(), 24),
                        SpotIconJobKind::Window { hwnd, exe_path } => {
                            extract_icon_from_hwnd(hwnd, &exe_path, 24)
                        }
                    };
                    if !alive.load(Ordering::Acquire) {
                        break;
                    }
                    let should_post = if let Ok(mut q) = ready_bg.lock() {
                        let was_empty = q.is_empty();
                        q.push((job.key, raw));
                        was_empty
                    } else {
                        false
                    };
                    if should_post && notify_hwnd != 0 {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(notify_hwnd as *mut _),
                                WM_APP_SPOT_ICON_READY,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            });
        Self { tx, ready }
    }
}

struct CachedSpotFonts {
    gfx_gen: u64,
    ts_q: u16,
    rtl: bool,
    input: IDWriteTextFormat,
    row: IDWriteTextFormat,
    tag: IDWriteTextFormat,
}

#[derive(Debug, Clone)]
pub enum SpotlightOutcome {
    None,
    OpenSettings,
    OpenUpdates,
    OpenBackup,
    OpenFootprint,
    ExportDiagnostics,
    ReportBug,
    RequestFeature,
    ToggleTheme,
    ExportBackup,
    ImportBackup,
    CleanUninstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpotSystemCmd {
    Settings,
    Updates,
    Backup,
    Footprint,
    Diagnostics,
    ReportBug,
    RequestFeature,
    ToggleTheme,
    ExportBackup,
    ImportBackup,
    Uninstall,
    TaskManager,
    ControlPanel,
    LockScreen,
    Sleep,
    Restart,
    ClearClipboard,
}

impl SpotSystemCmd {
    const ALL: &'static [Self] = &[
        Self::Settings,
        Self::Updates,
        Self::Backup,
        Self::Footprint,
        Self::Diagnostics,
        Self::ReportBug,
        Self::RequestFeature,
        Self::ToggleTheme,
        Self::ExportBackup,
        Self::ImportBackup,
        Self::Uninstall,
        Self::TaskManager,
        Self::ControlPanel,
        Self::LockScreen,
        Self::Sleep,
        Self::Restart,
        Self::ClearClipboard,
    ];

    fn title(self, lang: UiLang) -> &'static str {
        let key = match self {
            Self::Settings => "spot.cmd_settings",
            Self::Updates => "spot.cmd_updates",
            Self::Backup => "spot.cmd_backup",
            Self::Footprint => "spot.cmd_footprint",
            Self::Diagnostics => "spot.cmd_diagnostics",
            Self::ReportBug => "spot.cmd_report_bug",
            Self::RequestFeature => "spot.cmd_request_feature",
            Self::ToggleTheme => "spot.cmd_toggle_theme",
            Self::ExportBackup => "spot.cmd_export_backup",
            Self::ImportBackup => "spot.cmd_import_backup",
            Self::Uninstall => "spot.cmd_uninstall",
            Self::TaskManager => "spot.cmd_taskmgr",
            Self::ControlPanel => "spot.cmd_control_panel",
            Self::LockScreen => "spot.cmd_lock",
            Self::Sleep => "spot.cmd_sleep",
            Self::Restart => "spot.cmd_restart",
            Self::ClearClipboard => "spot.cmd_clear_clipboard",
        };
        lang.t(key)
    }

    fn keywords(self) -> &'static str {
        match self {
            Self::Settings => "settings настройки налаштування glassshell",
            Self::Updates => "update updates release github оновлення обновления",
            Self::Backup => "backup restore copy резервна копія бэкап",
            Self::Footprint => "footprint cleanup manifest слід очистка",
            Self::Diagnostics => "diagnostics logs debug zip діагностика логи диагностика",
            Self::ReportBug => "bug report issue crash github feedback баг ошибка помилка",
            Self::RequestFeature => {
                "feature request idea discussions github фича идея ідея пропозиція"
            }
            Self::ToggleTheme => "theme dark light appearance тема темная светлая",
            Self::ExportBackup => "backup export бэкап экспорт",
            Self::ImportBackup => "import restore импорт",
            Self::Uninstall => "uninstall remove удалить видалити",
            Self::TaskManager => "task manager taskmgr диспетчер",
            Self::ControlPanel => "control panel панель управления",
            Self::LockScreen => "lock блокировка",
            Self::Sleep => "sleep сон",
            Self::Restart => "restart reboot перезагрузка",
            Self::ClearClipboard => "clear clipboard history clip cb очистить буфер обміну обмена",
        }
    }
}

#[derive(Debug, Clone)]
enum SearchResult {
    Calc(String),
    Window(WindowInfo),
    App(InstalledApp),
    SystemCmd(SpotSystemCmd),
    Clipboard(ClipboardEntry),
    Web(String),
}

struct SpotHost {
    hwnd: HWND,
    backdrop: Option<GlassBackdropWindow>,
    dark_mode: bool,
    blur_enabled: bool,
}

struct SpotlightState {
    hwnd: HWND,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    cached_fonts: RefCell<Option<CachedSpotFonts>>,
    icons: HashMap<String, Option<IconBitmap>>,
    in_flight_icons: HashSet<String>,
    icon_worker: Option<SpotIconWorker>,
    tokens: DesignTokens,
    lang: UiLang,
    dpi: f32,
    width_dip: f32,
    x_px: i32,
    target_y_px: i32,
    last_win_y_px: i32,
    w_px: i32,
    h_px: i32,
    last_rgn_h_px: i32,
    query: String,
    apps: Vec<InstalledApp>,
    apps_rev: u64,
    windows: Vec<WindowInfo>,
    results: Vec<SearchResult>,
    selected: usize,
    open_spring: Spring,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    loader_alive: Arc<AtomicBool>,
    activated: bool,
    tracking_mouse: bool,
    opened_at: Instant,
    outcome: SpotlightOutcome,
    closed: bool,
    destroyed: bool,
}

thread_local! {
    static SPOT: RefCell<Option<SpotlightState>> = const { RefCell::new(None) };
    static SPOT_HOST: RefCell<Option<SpotHost>> = const { RefCell::new(None) };
    static SPOT_REG: RefCell<bool> = const { RefCell::new(false) };
}
static SPOT_OPEN: AtomicBool = AtomicBool::new(false);
static SPOT_ICON_MAX: AtomicUsize = AtomicUsize::new(40);

/// Applies the active performance-profile Spotlight icon cache limit (`12..=128`).
pub fn set_spotlight_memory_budget(budget: MemoryBudget) {
    SPOT_ICON_MAX.store(
        budget.spotlight_icon_max_entries.clamp(12, 128),
        Ordering::Relaxed,
    );
}

const INPUT_H: f32 = 54.0;
const ROW_H: f32 = 38.0;
const MAX_RESULTS: usize = 7;

fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            other => {
                use std::fmt::Write;
                let _ = write!(&mut out, "%{other:02X}");
            }
        }
    }
    out
}

fn looks_like_url(q: &str) -> bool {
    let ql = q.to_ascii_lowercase();
    if ql.starts_with("http://") || ql.starts_with("https://") {
        return true;
    }
    !q.contains(' ') && q.contains('.') && q.len() >= 4 && !q.ends_with('.')
}

fn fuzzy_app_score(name: &str, ql: &str) -> Option<i32> {
    let nl = name.to_lowercase();
    if nl == ql {
        return Some(1000);
    }
    if nl.starts_with(ql) {
        return Some(800 - (nl.len().min(60) as i32));
    }
    if nl
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w.starts_with(ql))
    {
        return Some(650 - (nl.len().min(60) as i32));
    }
    if let Some(pos) = nl.find(ql) {
        return Some(450 - (pos.min(80) as i32) * 2 - (nl.len().min(60) as i32));
    }
    // Ordered character subsequence fallback
    let mut q_chars = ql.chars();
    let mut cur = q_chars.next()?;
    let mut gaps = 0i32;
    let mut started = false;
    for ch in nl.chars() {
        if ch == cur {
            started = true;
            if let Some(next) = q_chars.next() {
                cur = next;
            } else {
                return Some((220 - gaps * 4).max(10));
            }
        } else if started {
            gaps += 1;
        }
    }
    None
}

impl SpotlightState {
    fn drain_ready_icons(&mut self) -> bool {
        let Some(ref worker) = self.icon_worker else {
            return false;
        };
        let batch: Vec<(String, SpotRawIcon)> = worker
            .ready
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        if batch.is_empty() {
            return false;
        }
        let mut any = false;
        for (key, raw) in batch {
            self.in_flight_icons.remove(&key);
            let bmp = raw.and_then(|(w, h, px)| self.surface.create_icon_bitmap(w, h, &px).ok());
            if bmp.is_some() {
                any = true;
            }
            self.icons.insert(key, bmp);
        }
        any
    }

    fn ensure_visible_icons(&mut self) {
        self.drain_ready_icons();
        let max_icons = SPOT_ICON_MAX.load(Ordering::Relaxed);
        if self.icons.len() >= max_icons {
            let active: HashSet<String> = self
                .results
                .iter()
                .filter_map(|res| match res {
                    SearchResult::App(app) => Some(app.launch_path.clone()),
                    SearchResult::Window(win) => Some(format!("win:{}", win.exe_path)),
                    _ => None,
                })
                .collect();
            self.icons.retain(|k, _| active.contains(k));
            if self.icons.len() >= max_icons {
                self.icons.clear();
            }
        }
        for res in &self.results {
            match res {
                SearchResult::App(app) => {
                    if !self.icons.contains_key(&app.launch_path)
                        && !self.in_flight_icons.contains(&app.launch_path)
                    {
                        let worker = self.icon_worker.get_or_insert_with(|| {
                            SpotIconWorker::start(
                                self.hwnd.0 as isize,
                                Arc::clone(&self.loader_alive),
                            )
                        });
                        if worker
                            .tx
                            .send(SpotIconJob {
                                key: app.launch_path.clone(),
                                kind: SpotIconJobKind::App {
                                    launch_path: app.launch_path.clone(),
                                    icon_path: app.icon_path.clone(),
                                },
                            })
                            .is_ok()
                        {
                            self.in_flight_icons.insert(app.launch_path.clone());
                        }
                    }
                }
                SearchResult::Window(win) => {
                    let key = format!("win:{}", win.exe_path);
                    if !self.icons.contains_key(&key) && !self.in_flight_icons.contains(&key) {
                        let worker = self.icon_worker.get_or_insert_with(|| {
                            SpotIconWorker::start(
                                self.hwnd.0 as isize,
                                Arc::clone(&self.loader_alive),
                            )
                        });
                        if worker
                            .tx
                            .send(SpotIconJob {
                                key: key.clone(),
                                kind: SpotIconJobKind::Window {
                                    hwnd: win.hwnd,
                                    exe_path: win.exe_path.clone(),
                                },
                            })
                            .is_ok()
                        {
                            self.in_flight_icons.insert(key);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn rebuild_results(&mut self) {
        self.results.clear();
        let q = self.query.trim();

        if let Some(val) = eval_math_expression(q) {
            let formatted = if (val - val.round()).abs() < 1e-9 {
                format!("= {}", val.round() as i64)
            } else {
                format!("= {:.4}", val)
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string()
            };
            self.results.push(SearchResult::Calc(formatted));
        }

        let ql = q.to_lowercase();

        if ql.is_empty() {
            // Empty query: show active open windows first, then quick system actions (no OEM bloat list!)
            for win in self.windows.iter().take(4) {
                self.results.push(SearchResult::Window(win.clone()));
            }
            for cmd in [
                SpotSystemCmd::Settings,
                SpotSystemCmd::ToggleTheme,
                SpotSystemCmd::TaskManager,
            ] {
                if self.results.len() >= MAX_RESULTS {
                    break;
                }
                self.results.push(SearchResult::SystemCmd(cmd));
            }
        } else {
            // Dedicated clipboard query prefixes (`cb`, `cb <filter>`, `clip <filter>`, `clipboard`)
            let clip_prefix_query = if is_clipboard_history_enabled() {
                if ql == "cb" || ql == "clip" || ql == "clipboard" || ql == "буфер" {
                    Some("")
                } else if let Some(rest) = ql.strip_prefix("cb ") {
                    Some(rest.trim())
                } else if let Some(rest) = ql.strip_prefix("clip ") {
                    Some(rest.trim())
                } else {
                    ql.strip_prefix("cb:").map(str::trim)
                }
            } else {
                None
            };

            if let Some(cq) = clip_prefix_query {
                for entry in search_clipboard_history(cq, MAX_RESULTS.saturating_sub(1)) {
                    self.results.push(SearchResult::Clipboard(entry));
                }
                if self.results.len() < MAX_RESULTS {
                    self.results
                        .push(SearchResult::SystemCmd(SpotSystemCmd::ClearClipboard));
                }
            } else {
                // Matching open windows first (up to 2)
                let mut win_hits = 0usize;
                for win in &self.windows {
                    let tl = win.title.to_lowercase();
                    let el = win.exe_name.to_lowercase();
                    if tl.contains(&ql) || el.contains(&ql) {
                        self.results.push(SearchResult::Window(win.clone()));
                        win_hits += 1;
                        if win_hits >= 2 || self.results.len() >= MAX_RESULTS {
                            break;
                        }
                    }
                }

                // System commands (match localized title, English title, and multilingual keywords)
                for &cmd in SpotSystemCmd::ALL {
                    if self.results.len() >= MAX_RESULTS {
                        break;
                    }
                    let localized = cmd.title(self.lang).to_lowercase();
                    let en = cmd.title(UiLang::En).to_lowercase();
                    if localized.contains(&ql) || en.contains(&ql) || cmd.keywords().contains(&ql) {
                        self.results.push(SearchResult::SystemCmd(cmd));
                    }
                }

                // Fuzzy/relevance ranked apps
                let mut scored: Vec<(i32, &InstalledApp)> = self
                    .apps
                    .iter()
                    .filter_map(|app| fuzzy_app_score(&app.name, &ql).map(|sc| (sc, app)))
                    .collect();
                scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));

                // Always reserve 1 slot for the web/URL search action (whether URL-like or general query)
                let _is_url = looks_like_url(q);
                let app_cap = MAX_RESULTS.saturating_sub(1);
                for (_, app) in scored {
                    if self.results.len() >= app_cap {
                        break;
                    }
                    self.results.push(SearchResult::App(app.clone()));
                }

                // Optional Clipboard History matches appended only into spare slots (never displaces calc/windows/apps)
                if is_clipboard_history_enabled() && self.results.len() < app_cap && ql.len() >= 2 {
                    let spare = (app_cap - self.results.len()).min(2);
                    for entry in search_clipboard_history(q, spare) {
                        self.results.push(SearchResult::Clipboard(entry));
                    }
                }

                if self.results.len() < MAX_RESULTS {
                    self.results.push(SearchResult::Web(q.to_string()));
                }
            }
        }

        self.results.truncate(MAX_RESULTS);
        if self.selected >= self.results.len() {
            self.selected = 0;
        }
        self.ensure_visible_icons();
    }

    fn execute_selected(&mut self) {
        let Some(item) = self.results.get(self.selected).cloned() else {
            return;
        };
        match item {
            SearchResult::Calc(ans) => {
                let clean = ans.trim_start_matches('=').trim();
                let _ = copy_text_to_clipboard(clean);
                self.closed = true;
            }
            SearchResult::Window(win) => {
                activate_or_toggle_window(win.hwnd);
                self.closed = true;
            }
            SearchResult::App(app) => {
                launch_app(&app.launch_path, "");
                self.closed = true;
            }
            SearchResult::SystemCmd(cmd) => {
                match cmd {
                    SpotSystemCmd::Settings => self.outcome = SpotlightOutcome::OpenSettings,
                    SpotSystemCmd::Updates => self.outcome = SpotlightOutcome::OpenUpdates,
                    SpotSystemCmd::Backup => self.outcome = SpotlightOutcome::OpenBackup,
                    SpotSystemCmd::Footprint => self.outcome = SpotlightOutcome::OpenFootprint,
                    SpotSystemCmd::Diagnostics => {
                        self.outcome = SpotlightOutcome::ExportDiagnostics
                    }
                    SpotSystemCmd::ReportBug => self.outcome = SpotlightOutcome::ReportBug,
                    SpotSystemCmd::RequestFeature => {
                        self.outcome = SpotlightOutcome::RequestFeature
                    }
                    SpotSystemCmd::ToggleTheme => self.outcome = SpotlightOutcome::ToggleTheme,
                    SpotSystemCmd::ExportBackup => self.outcome = SpotlightOutcome::ExportBackup,
                    SpotSystemCmd::ImportBackup => self.outcome = SpotlightOutcome::ImportBackup,
                    SpotSystemCmd::Uninstall => self.outcome = SpotlightOutcome::CleanUninstall,
                    SpotSystemCmd::TaskManager => WinXAction::TaskManager.execute(),
                    SpotSystemCmd::ControlPanel => WinXAction::ControlPanel.execute(),
                    SpotSystemCmd::LockScreen => WinXAction::LockScreen.execute(),
                    SpotSystemCmd::Sleep => WinXAction::Sleep.execute(),
                    SpotSystemCmd::Restart => WinXAction::Restart.execute(),
                    SpotSystemCmd::ClearClipboard => {
                        let _ = clear_clipboard_history();
                    }
                }
                self.closed = true;
            }
            SearchResult::Clipboard(entry) => {
                let _ = restore_clipboard_entry(entry.id);
                self.closed = true;
            }
            SearchResult::Web(q) => {
                let target = if q.to_ascii_lowercase().starts_with("http://")
                    || q.to_ascii_lowercase().starts_with("https://")
                {
                    q
                } else if looks_like_url(&q) {
                    format!("https://{q}")
                } else {
                    format!("https://www.google.com/search?q={}", url_encode_query(&q))
                };
                launch_app(&target, "");
                self.closed = true;
            }
        }
    }

    fn request_close(&mut self) {
        if !self.closing {
            self.closing = true;
            if !self.tokens.motion.enabled {
                self.closed = true;
                self.animating = false;
                if let Some(ref bd) = self.backdrop {
                    bd.hide();
                }
                return;
            }
            self.open_spring.config = self.tokens.motion.close_spring;
            self.open_spring.set_target(0.0);
            if !self.animating {
                self.last_frame = Instant::now();
            }
            self.animating = true;
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.018);
        self.last_frame = now;

        let still = self.tokens.motion.step_spring(&mut self.open_spring, dt);
        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }
        let slide_y = ((1.0 - t) * -14.0 * self.dpi / 96.0).round() as i32;
        let new_y_px = self.target_y_px + slide_y;
        let moved = new_y_px != self.last_win_y_px;
        if self.closing && t <= 0.25 {
            if let Some(ref bd) = self.backdrop {
                bd.hide();
            }
            if moved {
                self.last_win_y_px = new_y_px;
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.x_px,
                        new_y_px,
                        self.w_px,
                        self.h_px,
                        SWP_NOACTIVATE,
                    );
                }
            }
        } else if moved {
            self.last_win_y_px = new_y_px;
            if let Some(ref bd) = self.backdrop {
                if bd.is_blur_enabled() {
                    let bh = self.last_rgn_h_px.max(20);
                    let rad_px = (self.tokens.radius_popover * self.dpi / 96.0).round() as i32;
                    let (ix, iy, _) = glass_gfx::compute_backdrop_inset_for_os(
                        rad_px,
                        self.dpi,
                        glass_gfx::is_windows_11_or_newer(),
                    );
                    unsafe {
                        glass_gfx::defer_window_pos_pair(
                            (
                                self.hwnd,
                                HWND_TOPMOST,
                                self.x_px,
                                new_y_px,
                                self.w_px,
                                self.h_px,
                                SWP_NOACTIVATE,
                            ),
                            (
                                bd.hwnd,
                                self.hwnd,
                                self.x_px + ix,
                                new_y_px + iy,
                                (self.w_px - ix * 2).max(2),
                                (bh - iy * 2).max(2),
                                SWP_NOACTIVATE,
                            ),
                        );
                    }
                } else {
                    unsafe {
                        let _ = SetWindowPos(
                            self.hwnd,
                            HWND_TOPMOST,
                            self.x_px,
                            new_y_px,
                            self.w_px,
                            self.h_px,
                            SWP_NOACTIVATE,
                        );
                    }
                }
            } else {
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.x_px,
                        new_y_px,
                        self.w_px,
                        self.h_px,
                        SWP_NOACTIVATE,
                    );
                }
            }
        }
        self.render();
        self.animating = still || self.closing;
    }

    fn render(&mut self) {
        let ctx = &self.surface.d2d_ctx;
        let a = self.open_spring.value.clamp(0.0, 1.0);
        let visible_h = if self.results.is_empty() {
            INPUT_H + 4.0
        } else {
            INPUT_H + 10.0 + (self.results.len() as f32 * ROW_H) + 8.0
        };
        let vis_h_px = (visible_h * self.dpi / 96.0).round() as i32;
        if vis_h_px != self.last_rgn_h_px {
            self.last_rgn_h_px = vis_h_px;
            if let Some(ref bd) = self.backdrop {
                let rad_px = (self.tokens.radius_popover * self.dpi / 96.0).round() as i32;
                let t = self.open_spring.value.clamp(0.0, 1.0);
                let slide_y = ((1.0 - t) * -14.0 * self.dpi / 96.0).round() as i32;
                bd.sync_rounded(
                    self.hwnd,
                    self.x_px,
                    self.target_y_px + slide_y,
                    self.w_px,
                    vis_h_px.max(20),
                    rad_px,
                );
            }
        }

        let tokens = &self.tokens;
        let ts = tokens.text_scale.clamp(0.8, 1.4);
        let rtl = self.lang.is_rtl();
        let frame = self.surface.begin_frame_guard();
        unsafe {
            let bounds = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: self.width_dip,
                bottom: visible_h,
            };
            let _opacity_layer = self.surface.push_opacity_layer(a, bounds);
            let top_c = tokens.surface_elevated;
            let bot_c = tokens.surface_glass;
            let border_c = tokens.hairline_divider;
            let text_c = tokens.text;
            let placeholder_c = color_with_alpha(tokens.muted, 0.85);
            let tag_c = color_with_alpha(tokens.muted, 0.72);
            let sel_c = color_with_alpha(tokens.accent, 0.90);
            let inv_c = tokens.accent_text;
            let inv_sub_c = color_with_alpha(tokens.accent_text, 0.78);
            let badge_c = tokens.surface_idle;

            let Ok(bg_b) = self
                .surface
                .get_or_create_vertical_gradient(top_c, bot_c, 0.0, visible_h)
            else {
                return;
            };

            let Ok(border_b) = self.surface.get_or_create_brush(border_c) else {
                return;
            };
            let Ok(text_b) = self.surface.get_or_create_brush(text_c) else {
                return;
            };
            let Ok(ph_b) = self.surface.get_or_create_brush(placeholder_c) else {
                return;
            };
            let Ok(tag_b) = self.surface.get_or_create_brush(tag_c) else {
                return;
            };
            let Ok(sel_b) = self.surface.get_or_create_brush(sel_c) else {
                return;
            };
            let Ok(white_b) = self.surface.get_or_create_brush(inv_c) else {
                return;
            };
            let Ok(white_sub_b) = self.surface.get_or_create_brush(inv_sub_c) else {
                return;
            };
            let Ok(badge_bg_b) = self.surface.get_or_create_brush(badge_c) else {
                return;
            };

            let ts_q = (ts * 100.0).round() as u16;
            let gfx_gen = self.surface.generation();
            let (font_input, font_row, font_tag) = {
                let Ok(mut slot) = self.cached_fonts.try_borrow_mut() else {
                    return;
                };
                let need = slot
                    .as_ref()
                    .map(|f| f.gfx_gen != gfx_gen || f.ts_q != ts_q || f.rtl != rtl)
                    .unwrap_or(true);
                if need {
                    let (Ok(input), Ok(row), Ok(tag)) = (
                        self.surface.create_font_ex(
                            19.0 * ts,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            13.5 * ts,
                            FontWeight::Medium,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            11.5 * ts,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                        ),
                    ) else {
                        return;
                    };
                    *slot = Some(CachedSpotFonts {
                        gfx_gen,
                        ts_q,
                        rtl,
                        input,
                        row,
                        tag,
                    });
                }
                let Some(ref cf) = *slot else {
                    return;
                };
                (cf.input.clone(), cf.row.clone(), cf.tag.clone())
            };

            let card = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: self.width_dip - 0.5,
                    bottom: visible_h - 0.5,
                },
                radiusX: tokens.radii.popover,
                radiusY: tokens.radii.popover,
            };
            ctx.FillRoundedRectangle(&card, &bg_b);
            draw_specular_rim(&self.surface, card.rect, tokens.radii.popover, tokens, 0.86);

            // Crisp vector magnifying glass inside the input bar (mirrored in RTL)
            let search_cx = if rtl { self.width_dip - 26.0 } else { 26.0 };
            let _ = draw_vec_search(
                &self.surface,
                search_cx,
                INPUT_H * 0.5 + 1.0,
                17.0,
                placeholder_c,
            );

            let input_rect = if rtl {
                D2D_RECT_F {
                    left: 20.0,
                    top: 4.0,
                    right: self.width_dip - 46.0,
                    bottom: INPUT_H,
                }
            } else {
                D2D_RECT_F {
                    left: 46.0,
                    top: 4.0,
                    right: self.width_dip - 20.0,
                    bottom: INPUT_H,
                }
            };
            if self.query.is_empty() {
                let ph: Vec<u16> = self.lang.t("spot.placeholder").encode_utf16().collect();
                ctx.DrawText(
                    &ph,
                    &font_input,
                    &input_rect,
                    &ph_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            } else {
                let q_disp = format!("{}|", self.query);
                let qw: Vec<u16> = q_disp.encode_utf16().collect();
                ctx.DrawText(
                    &qw,
                    &font_input,
                    &input_rect,
                    &text_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            if !self.results.is_empty() {
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: 16.0,
                        y: INPUT_H + 3.0,
                    },
                    D2D_POINT_2F {
                        x: self.width_dip - 16.0,
                        y: INPUT_H + 3.0,
                    },
                    &border_b,
                    1.0,
                    None,
                );

                let mut y = INPUT_H + 10.0;
                for (i, res) in self.results.iter().enumerate() {
                    let is_sel = i == self.selected;
                    if is_sel {
                        let sel_r = D2D_RECT_F {
                            left: 10.0,
                            top: y + 1.0,
                            right: self.width_dip - 10.0,
                            bottom: y + ROW_H - 1.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: sel_r,
                                radiusX: tokens.radii.control,
                                radiusY: tokens.radii.control,
                            },
                            &sel_b,
                        );
                        draw_specular_rim(&self.surface, sel_r, tokens.radii.control, tokens, 0.42);
                    }

                    let icon_cx = if rtl { self.width_dip - 28.0 } else { 28.0 };
                    let icon_cy = y + ROW_H * 0.5;
                    let icon_rect = D2D_RECT_F {
                        left: icon_cx - 10.0,
                        top: icon_cy - 10.0,
                        right: icon_cx + 10.0,
                        bottom: icon_cy + 10.0,
                    };
                    let icon_color = if is_sel { tokens.accent_text } else { text_c };

                    match res {
                        SearchResult::App(app) => {
                            if let Some(Some(bmp)) = self.icons.get(&app.launch_path) {
                                let src = D2D_RECT_F {
                                    left: 0.0,
                                    top: 0.0,
                                    right: bmp.width as f32,
                                    bottom: bmp.height as f32,
                                };
                                ctx.DrawBitmap(
                                    &bmp.bitmap,
                                    Some(&icon_rect),
                                    1.0,
                                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                    Some(&src),
                                    None,
                                );
                            } else {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: icon_rect,
                                        radiusX: tokens.radii.sm,
                                        radiusY: tokens.radii.sm,
                                    },
                                    &badge_bg_b,
                                );
                            }
                        }
                        SearchResult::Window(win) => {
                            let key = format!("win:{}", win.exe_path);
                            if let Some(Some(bmp)) = self.icons.get(&key) {
                                let src = D2D_RECT_F {
                                    left: 0.0,
                                    top: 0.0,
                                    right: bmp.width as f32,
                                    bottom: bmp.height as f32,
                                };
                                ctx.DrawBitmap(
                                    &bmp.bitmap,
                                    Some(&icon_rect),
                                    1.0,
                                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                    Some(&src),
                                    None,
                                );
                            } else {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: icon_rect,
                                        radiusX: tokens.radii.sm,
                                        radiusY: tokens.radii.sm,
                                    },
                                    &badge_bg_b,
                                );
                            }
                        }
                        SearchResult::Calc(_) => {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: icon_rect,
                                    radiusX: tokens.radii.sm,
                                    radiusY: tokens.radii.sm,
                                },
                                &badge_bg_b,
                            );
                            let eq: Vec<u16> = "=".encode_utf16().collect();
                            ctx.DrawText(
                                &eq,
                                &font_row,
                                &D2D_RECT_F { left: icon_rect.left + 5.5, top: y, right: icon_rect.right, bottom: y + ROW_H },
                                if is_sel { &white_b } else { &text_b },
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        SearchResult::SystemCmd(cmd) => {
                            if *cmd == SpotSystemCmd::ToggleTheme {
                                let _ = draw_vec_theme(
                                    &self.surface,
                                    icon_cx,
                                    icon_cy,
                                    15.0,
                                    icon_color,
                                );
                            } else if *cmd == SpotSystemCmd::LockScreen {
                                let _ = draw_vec_lock(
                                    &self.surface,
                                    icon_cx,
                                    icon_cy,
                                    15.0,
                                    icon_color,
                                );
                            } else {
                                let _ = draw_vec_bolt(
                                    &self.surface,
                                    icon_cx,
                                    icon_cy,
                                    15.0,
                                    icon_color,
                                );
                            }
                        }
                        SearchResult::Clipboard(_) => {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: icon_rect,
                                    radiusX: tokens.radii.sm,
                                    radiusY: tokens.radii.sm,
                                },
                                &badge_bg_b,
                            );
                            let _ =
                                draw_vec_bolt(&self.surface, icon_cx, icon_cy, 12.5, icon_color);
                        }
                        SearchResult::Web(_) => {
                            let _ =
                                draw_vec_search(&self.surface, icon_cx, icon_cy, 15.0, icon_color);
                        }
                    }

                    let (label, tag): (String, &str) = match res {
                        SearchResult::Calc(ans) => (
                            format!("{}  {ans}", self.lang.t("spot.calc_prefix")),
                            self.lang.t("spot.tag_copy"),
                        ),
                        SearchResult::Window(w) => (
                            if w.title.chars().count() > 54 {
                                format!("{}...", w.title.chars().take(52).collect::<String>())
                            } else {
                                w.title.clone()
                            },
                            self.lang.t("spot.tag_window"),
                        ),
                        SearchResult::App(app) => (app.name.clone(), self.lang.t("spot.tag_app")),
                        SearchResult::SystemCmd(cmd) => (
                            cmd.title(self.lang).to_string(),
                            self.lang.t("spot.tag_command"),
                        ),
                        SearchResult::Clipboard(entry) => {
                            let label = match &entry.kind {
                                ClipboardEntryKind::Text(_) => {
                                    let p = entry.preview_line(52);
                                    if p.is_empty() {
                                        self.lang.t("spot.tag_clipboard").to_string()
                                    } else {
                                        p
                                    }
                                }
                                ClipboardEntryKind::Image { width, height, .. } => format!(
                                    "{} ({width}×{height})",
                                    self.lang.t("spot.clip_image_label")
                                ),
                            };
                            (label, self.lang.t("spot.tag_clipboard"))
                        }
                        SearchResult::Web(q) => (
                            if looks_like_url(q) {
                                format!("{}  {q}", self.lang.t("spot.open_url_prefix"))
                            } else {
                                format!("{} \"{q}\"", self.lang.t("spot.search_web_prefix"))
                            },
                            self.lang.t("spot.tag_web"),
                        ),
                    };

                    let tag_w = self.surface.measure_text_width(tag, &font_tag);
                    let (tag_rect, label_rect) = if rtl {
                        let tr = D2D_RECT_F {
                            left: 18.0,
                            top: y,
                            right: (18.0 + tag_w + 4.0).min(self.width_dip - 120.0),
                            bottom: y + ROW_H,
                        };
                        let lr = D2D_RECT_F {
                            left: tr.right + 12.0,
                            top: y,
                            right: self.width_dip - 46.0,
                            bottom: y + ROW_H,
                        };
                        (tr, lr)
                    } else {
                        let tag_left = (self.width_dip - 18.0 - tag_w).max(60.0);
                        let tr = D2D_RECT_F {
                            left: tag_left,
                            top: y,
                            right: self.width_dip - 18.0,
                            bottom: y + ROW_H,
                        };
                        let lr = D2D_RECT_F {
                            left: 46.0,
                            top: y,
                            right: (tag_left - 12.0).max(46.0),
                            bottom: y + ROW_H,
                        };
                        (tr, lr)
                    };
                    let tw: Vec<u16> = tag.encode_utf16().collect();
                    ctx.DrawText(
                        &tw,
                        &font_tag,
                        &tag_rect,
                        if is_sel { &white_sub_b } else { &tag_b },
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );

                    let lw: Vec<u16> = label.encode_utf16().collect();
                    ctx.DrawText(
                        &lw,
                        &font_row,
                        &label_rect,
                        if is_sel { &white_b } else { &text_b },
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                    y += ROW_H;
                }
            }
        }
        let _ = frame.finish_immediate(&self.surface);
    }
}

unsafe extern "system" fn spot_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        spot_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn spot_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_APP_SPOT_ICON_READY => {
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.drain_ready_icons() {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_SPOT_APPS_READY => {
            let (rev, fresh) = get_cached_installed_apps_with_rev();
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if rev != st.apps_rev || fresh.len() != st.apps.len() {
                            st.apps_rev = rev;
                            st.apps = fresh;
                            st.rebuild_results();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CHAR => {
            let ch = char::from_u32(wparam.0 as u32);
            if let Some(c) = ch {
                if !c.is_control() {
                    SPOT.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.query.push(c);
                                st.rebuild_results();
                                st.render();
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            st.request_close();
                        } else if vk == VK_BACK.0 {
                            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                            if ctrl {
                                st.query.clear();
                            } else {
                                st.query.pop();
                            }
                            st.rebuild_results();
                            st.render();
                        } else if vk == VK_DOWN.0 && !st.results.is_empty() {
                            st.selected = (st.selected + 1) % st.results.len();
                            st.render();
                        } else if vk == VK_UP.0 && !st.results.is_empty() {
                            st.selected = if st.selected == 0 {
                                st.results.len() - 1
                            } else {
                                st.selected - 1
                            };
                            st.render();
                        } else if vk == VK_RETURN.0 {
                            st.execute_selected();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if !st.tracking_mouse {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            st.tracking_mouse = true;
                        }
                        let y = y_px as f32 * 96.0 / st.dpi;
                        if y >= INPUT_H + 10.0 {
                            let idx = ((y - (INPUT_H + 10.0)) / ROW_H) as usize;
                            if idx < st.results.len() && idx != st.selected {
                                st.selected = idx;
                                st.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, suggested)) = dpi_from_wm_dpichanged(wparam, lparam) {
                SPOT.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let height_dip = INPUT_H + 18.0 + (MAX_RESULTS as f32 * ROW_H);
                            st.dpi = new_dpi;
                            st.w_px = (st.width_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (height_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            st.x_px = suggested.left;
                            st.target_y_px = suggested.top;
                            st.last_win_y_px = suggested.top;
                            st.last_rgn_h_px = 0;
                            let _ = st.surface.resize(st.w_px as u32, st.h_px as u32, new_dpi);
                            let _ = SetWindowPos(
                                hwnd,
                                HWND_TOPMOST,
                                st.x_px,
                                st.target_y_px,
                                st.w_px,
                                st.h_px,
                                SWP_NOACTIVATE,
                            );
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_SYSKEYDOWN => {
            let vk = wparam.0 as u16;
            let alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
            if alt && vk == VK_SPACE.0 {
                SPOT.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.request_close();
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let visible_h_dip = if st.last_rgn_h_px > 0 {
                            st.last_rgn_h_px as f32 * 96.0 / st.dpi
                        } else {
                            INPUT_H
                        };
                        let y = y_px as f32 * 96.0 / st.dpi;
                        if y > visible_h_dip + 2.0 {
                            st.request_close();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let y = y_px as f32 * 96.0 / st.dpi;
                        if y >= INPUT_H + 10.0 {
                            let idx = ((y - (INPUT_H + 10.0)) / ROW_H) as usize;
                            if idx < st.results.len() {
                                st.selected = idx;
                                st.execute_selected();
                            } else {
                                st.request_close();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if state != WA_INACTIVE {
                            st.activated = true;
                        } else if st.activated && st.opened_at.elapsed().as_millis() > 50 {
                            st.request_close();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                        st.destroyed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn is_spotlight_open() -> bool {
    SPOT_OPEN.load(Ordering::SeqCst)
}

pub fn close_spotlight_if_open() -> bool {
    if !SPOT_OPEN.load(Ordering::SeqCst) {
        return false;
    }
    SPOT.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.request_close();
                return true;
            }
        }
        false
    })
}

pub fn show_spotlight(dark_mode: bool) -> SpotlightOutcome {
    let theme = ThemeConfig {
        dark_mode,
        ..ThemeConfig::default()
    };
    show_spotlight_themed(&theme, UiLang::En)
}

pub fn show_spotlight_themed(theme: &ThemeConfig, lang: UiLang) -> SpotlightOutcome {
    let tokens = DesignTokens::from_theme(theme);
    let dark_mode = tokens.dark;
    if SPOT_OPEN.swap(true, Ordering::SeqCst) {
        return SpotlightOutcome::None;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            SPOT_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return SpotlightOutcome::None;
        };
        SPOT_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(spot_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellSpotlight"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let width_dip = 620.0_f32;
        let height_dip = INPUT_H + 18.0 + (MAX_RESULTS as f32 * ROW_H);
        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let raw_w_px = (width_dip * dpi / 96.0).round() as i32;
        let raw_h_px = (height_dip * dpi / 96.0).round() as i32;
        let margin_px = (12.0 * dpi / 96.0).round() as i32;
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            0,
            0,
            raw_w_px,
            raw_h_px,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterInWorkArea,
            PopupAlignY::UpperFraction(0.22),
        );
        let width_dip = w_px as f32 * 96.0 / dpi;
        let blur_enabled = tokens.effects.blur_enabled;

        let mut host_opt = SPOT_HOST.with(|h| h.borrow_mut().take());
        let (hwnd, backdrop, mut surface) = if let Some(host) = host_opt.take() {
            if IsWindow(host.hwnd).as_bool() {
                if host.dark_mode != dark_mode || host.blur_enabled != blur_enabled {
                    if let Some(ref bd) = host.backdrop {
                        bd.set_blur_enabled(blur_enabled, dark_mode);
                    }
                }
                let Ok(surface) =
                    GfxSurface::new(host.hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi)
                else {
                    if let Some(ref bd) = host.backdrop {
                        bd.hide();
                    }
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(host.hwnd);
                    return SpotlightOutcome::None;
                };
                (host.hwnd, host.backdrop, surface)
            } else {
                drop(host);
                let Ok(hwnd) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    w!("GlassShellSpotlight"),
                    w!("Spotlight"),
                    WS_POPUP,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                ) else {
                    return SpotlightOutcome::None;
                };
                let backdrop = GlassBackdropWindow::new_with_blur(dark_mode, blur_enabled);
                let Ok(surface) =
                    GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi)
                else {
                    if let Some(ref bd) = backdrop {
                        bd.hide();
                    }
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                    return SpotlightOutcome::None;
                };
                (hwnd, backdrop, surface)
            }
        } else {
            let Ok(hwnd) = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                w!("GlassShellSpotlight"),
                w!("Spotlight"),
                WS_POPUP,
                x_px,
                y_px,
                w_px,
                h_px,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return SpotlightOutcome::None;
            };
            let backdrop = GlassBackdropWindow::new_with_blur(dark_mode, blur_enabled);
            let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi)
            else {
                if let Some(ref bd) = backdrop {
                    bd.hide();
                }
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                return SpotlightOutcome::None;
            };
            (hwnd, backdrop, surface)
        };
        let icons = HashMap::new();

        let (apps_rev, cached_apps) = get_cached_installed_apps_with_rev();
        let needs_scan = !is_installed_apps_cache_fresh()
            || cached_apps.is_empty()
            || is_apps_scan_in_progress();
        let loader_alive = Arc::new(AtomicBool::new(true));

        let windows: Vec<WindowInfo> = enumerate_app_windows()
            .into_iter()
            .filter(|w| {
                !w.exe_name.eq_ignore_ascii_case("glass_shell") && !w.title.trim().is_empty()
            })
            .collect();

        let anim_on = tokens.motion.enabled;
        let slide_y0 = if anim_on {
            (-14.0 * dpi / 96.0).round() as i32
        } else {
            0
        };
        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if anim_on {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }

        let _ = &mut surface;
        let mut st = SpotlightState {
            hwnd,
            backdrop,
            surface,
            cached_fonts: RefCell::new(None),
            icons,
            in_flight_icons: HashSet::new(),
            icon_worker: None,
            tokens,
            lang,
            dpi,
            width_dip,
            x_px,
            target_y_px: y_px,
            last_win_y_px: y_px + slide_y0,
            w_px,
            h_px,
            last_rgn_h_px: 0,
            query: String::new(),
            apps: cached_apps,
            apps_rev,
            windows,
            results: Vec::new(),
            selected: 0,
            open_spring,
            closing: false,
            animating: anim_on,
            last_frame: Instant::now(),
            loader_alive: Arc::clone(&loader_alive),
            activated: false,
            tracking_mouse: false,
            opened_at: Instant::now(),
            outcome: SpotlightOutcome::None,
            closed: false,
            destroyed: false,
        };
        st.rebuild_results();
        st.render();
        SPOT.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);

        if needs_scan {
            request_apps_scan_notify(
                hwnd.0 as isize,
                WM_APP_SPOT_APPS_READY,
                Arc::clone(&loader_alive),
            );
        }

        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x_px,
            y_px + slide_y0,
            w_px,
            h_px,
            SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        SPOT.with(|c| {
            if let Some(ref st_ref) = *c.borrow() {
                if let Some(ref bd) = st_ref.backdrop {
                    bd.sync_rounded(
                        hwnd,
                        x_px,
                        y_px + slide_y0,
                        w_px,
                        st_ref.last_rgn_h_px.max(20),
                        (14.0 * dpi / 96.0).round() as i32,
                    );
                }
            }
        });
        force_foreground_window(hwnd);
        SPOT.with(|c| {
            if let Some(st) = c.borrow_mut().as_mut() {
                st.last_frame = Instant::now();
            }
        });

        let mut msg = MSG::default();
        let mut quit_received = false;
        loop {
            let (closed, animating) = SPOT.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|s| (s.closed, s.animating))
                    .unwrap_or((true, false))
            });
            if closed {
                break;
            }
            if animating {
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        quit_received = true;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if quit_received {
                    break;
                }
                let still_anim = SPOT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return st.animating && !st.closed;
                        }
                    }
                    false
                });
                if still_anim {
                    glass_gfx::wait_for_vblank_or_fallback();
                }
            } else {
                let _ = WaitMessage();
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        quit_received = true;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if quit_received {
                    break;
                }
            }
        }

        let (outcome, host_back) = SPOT.with(|c| {
            if let Some(s) = c.borrow_mut().take() {
                s.loader_alive.store(false, Ordering::Relaxed);
                let outcome = s.outcome;
                let host = if !s.destroyed && IsWindow(s.hwnd).as_bool() {
                    let _ = ShowWindow(s.hwnd, SW_HIDE);
                    let _ = SetWindowPos(s.hwnd, HWND::default(), 0, 0, 1, 1, SWP_NOACTIVATE);
                    if let Some(ref bd) = s.backdrop {
                        bd.hide();
                    }
                    Some(SpotHost {
                        hwnd: s.hwnd,
                        backdrop: s.backdrop,
                        dark_mode: s.tokens.dark,
                        blur_enabled: s.tokens.effects.blur_enabled,
                    })
                } else {
                    None
                };
                drop(s.icons);
                drop(s.surface);
                drop(s.apps);
                drop(s.windows);
                drop(s.results);
                (outcome, host)
            } else {
                (SpotlightOutcome::None, None)
            }
        });
        SPOT_HOST.with(|h| *h.borrow_mut() = host_back);
        glass_gfx::trim_gpu_memory();
        outcome
    }
}

/// Destroys any cached hidden Spotlight window and clears pending buffers on shutdown.
pub fn destroy_spotlight() {
    SPOT_HOST.with(|h| {
        if let Some(host) = h.borrow_mut().take() {
            if let Some(ref bd) = host.backdrop {
                bd.hide();
            }
            unsafe {
                if IsWindow(host.hwnd).as_bool() {
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(host.hwnd);
                }
            }
        }
    });
}
