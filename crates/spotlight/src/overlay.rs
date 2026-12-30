use crate::calc::{eval_math_expression, format_calc_number};
use glass_core::{MemoryBudget, Spring, ThemeConfig, UiLang, R_POPOVER};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged, draw_glass_surface,
    draw_keycap_badge, draw_vec_bolt, draw_vec_lock, draw_vec_search, draw_vec_theme,
    force_foreground_window, monitor_from_cursor, os_backdrop_tier, ActiveModalGuard, DesignTokens,
    FontWeight, GfxSurface, GlassBackdropWindow, GlassSurfaceLevel, IconBitmap, OsBackdropTier,
    PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign, HAIRLINE_DARK, HAIRLINE_LIGHT,
};
use glass_win_shell::file_search::{parent_folder, FileHit, FolderScan, SearchIndex};
pub(crate) use glass_win_shell::fuzzy_app_score;
use glass_win_shell::open_file_location;
use glass_win_shell::{
    activate_or_toggle_window, clear_clipboard_history, copy_text_to_clipboard,
    enumerate_switchable_windows, extract_icon_for_app, extract_icon_from_hwnd,
    get_cached_installed_apps_with_rev, is_apps_scan_in_progress, is_clipboard_history_enabled,
    is_clipboard_paused, is_installed_apps_cache_fresh, launch_app,
    load_clipboard_image_thumbnail_bgra, request_apps_scan_notify, restore_clipboard_entry,
    search_clipboard_history, set_clipboard_paused_until_unix, ClipboardEntry, ClipboardEntryKind,
    ComApartmentGuard, InstalledApp, WinXAction, WindowInfo,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetDoubleClickTime, GetKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK,
    VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_MENU, VK_RETURN, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetForegroundWindow, IsWindow, LoadCursorW, PostMessageW,
    RegisterClassExW, SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CHAR, WM_CLOSE,
    WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_SYSKEYDOWN, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

const WM_APP_SPOT_APPS_READY: u32 = WM_APP + 61;
const WM_APP_SPOT_FILES_READY: u32 = WM_APP + 63;
/// Rows kept for files when something matches, so programs cannot push them all out.
const FILE_ROWS: usize = 4;

/// The last answer of the file search: the query it was for and what it found.
type FileInbox = Arc<Mutex<Option<(String, Vec<FileHit>)>>>;

/// Windows Search, or the user's own folders when it does not answer. Newest query only; the
/// thread ends when the panel drops the sender.
fn start_file_worker(hwnd: isize, inbox: FileInbox) -> Option<Sender<String>> {
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let spawned = std::thread::Builder::new()
        .name("glass-spot-files".into())
        .spawn(move || {
            // Declared first so COM outlives the index connection.
            let _com = ComApartmentGuard::init_sta().ok();
            let index = SearchIndex::open();
            let mut scan: Option<FolderScan> = None;
            while let Ok(mut query) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    query = newer;
                }
                let hits = match index {
                    Some(ref index) => index.search(&query, FILE_ROWS),
                    None => scan
                        .get_or_insert_with(FolderScan::of_user_folders)
                        .search(&query, FILE_ROWS),
                };
                if let Ok(mut slot) = inbox.lock() {
                    *slot = Some((query, hits));
                }
                // Fails only when the panel has already closed.
                let _ = unsafe {
                    PostMessageW(
                        HWND(hwnd as *mut _),
                        WM_APP_SPOT_FILES_READY,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
        });
    match spawned {
        Ok(_) => Some(tx),
        Err(e) => {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Error,
                "spotlight",
                &format!("Cannot start the file search: {e}"),
            );
            None
        }
    }
}
pub(crate) const WM_APP_SPOT_ICON_READY: u32 = WM_APP + 62;

pub(crate) type SpotRawIcon = Option<(u32, u32, Vec<u8>)>;

pub(crate) enum SpotIconJobKind {
    App {
        launch_path: String,
        icon_path: Option<String>,
    },
    Window {
        hwnd: isize,
        exe_path: String,
    },
    ClipImage {
        image_id: String,
    },
}

pub(crate) struct SpotIconJob {
    pub(crate) key: String,
    pub(crate) kind: SpotIconJobKind,
}

pub(crate) struct SpotIconWorker {
    pub(crate) tx: Sender<SpotIconJob>,
    pub(crate) ready: Arc<Mutex<Vec<(String, SpotRawIcon)>>>,
}

impl SpotIconWorker {
    pub(crate) fn start(notify_hwnd: isize, alive: Arc<AtomicBool>) -> Self {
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
                        SpotIconJobKind::ClipImage { image_id } => {
                            load_clipboard_image_thumbnail_bgra(&image_id, 64)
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
    NextWallpaper,
    ToggleWallpaperBlur,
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
    NextWallpaper,
    ToggleWallpaperBlur,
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
        Self::NextWallpaper,
        Self::ToggleWallpaperBlur,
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
            Self::NextWallpaper => "spot.cmd_next_wallpaper",
            Self::ToggleWallpaperBlur => "spot.cmd_toggle_wallpaper_blur",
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
            Self::NextWallpaper => "wallpaper next background slideshow обои следующие шпалери фон",
            Self::ToggleWallpaperBlur => "wallpaper blur focus размытие обоев блюр шпалери",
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

    /// Commands that can lose work or data run only after a second Enter or click.
    fn needs_confirm(self) -> bool {
        matches!(self, Self::Sleep | Self::Restart | Self::ClearClipboard)
    }

    /// Relevance on the same scale as `fuzzy_app_score`. Only word starts match, so `start`
    /// does not find `restart`.
    fn score(self, lang: UiLang, ql: &str) -> Option<i32> {
        let localized = self.title(lang).to_lowercase();
        let en = self.title(UiLang::En).to_lowercase();
        let keywords = self.keywords();
        if localized == ql || en == ql || keywords.split(' ').any(|w| w == ql) {
            return Some(900);
        }
        if localized.starts_with(ql) || en.starts_with(ql) {
            return Some(740);
        }
        [localized.as_str(), en.as_str(), keywords]
            .iter()
            .any(|text| matches_at_word_start(text, ql))
            .then_some(600)
    }
}

#[derive(Debug, Clone)]
enum SearchResult {
    File(FileHit),
    Calc(String),
    Window(WindowInfo),
    App(InstalledApp),
    SystemCmd(SpotSystemCmd),
    Clipboard(ClipboardEntry),
    Web(String),
}

impl SearchResult {
    /// The same thing in a list that was built again.
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::File(a), Self::File(b)) => a.path == b.path,
            (Self::Window(a), Self::Window(b)) => a.hwnd == b.hwnd,
            (Self::App(a), Self::App(b)) => a.launch_path == b.launch_path,
            (Self::SystemCmd(a), Self::SystemCmd(b)) => a == b,
            (Self::Clipboard(a), Self::Clipboard(b)) => a.id == b.id,
            (Self::Calc(a), Self::Calc(b)) | (Self::Web(a), Self::Web(b)) => a == b,
            _ => false,
        }
    }
}

/// Where the selected row is after late results came in. A row the new ones pushed out goes back to
/// its place, so that Enter runs what the user sees selected.
fn keep_selected(chosen: SearchResult, at: usize, results: &mut Vec<SearchResult>) -> usize {
    if let Some(i) = results.iter().position(|r| r.is_same(&chosen)) {
        return i;
    }
    let at = at.min(results.len()).min(MAX_RESULTS - 1);
    results.insert(at, chosen);
    results.truncate(MAX_RESULTS);
    at
}

struct SpotHost {
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    dark_mode: bool,
    blur_enabled: bool,
}

struct SpotlightState {
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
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
    files: Vec<FileHit>,
    file_inbox: FileInbox,
    file_tx: Option<Sender<String>>,
    selected: usize,
    /// Command waiting for its second Enter or click, and when the first one came.
    armed: Option<(SpotSystemCmd, Instant)>,
    pause_pill_rect: Option<D2D_RECT_F>,
    hover_pause_pill: bool,
    clip_paused: bool,
    now_unix: u64,
    open_spring: Spring,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    loader_alive: Arc<AtomicBool>,
    activated: bool,
    tracking_mouse: bool,
    opened_at: Instant,
    prev_fg: HWND,
    executed_action: bool,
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
const SECTION_HDR_H: f32 = 24.0;
const MAX_RESULTS: usize = 9;

/// Pure helper computing the next `paused_until_unix` value when toggling the `Pause 5m` pill.
pub fn toggle_clipboard_pause_5m(now_unix: u64, currently_paused: bool) -> Option<u64> {
    if currently_paused {
        None
    } else {
        Some(now_unix.saturating_add(300))
    }
}

fn format_clip_age(ts_unix: u64, now_unix: u64) -> String {
    if ts_unix == 0 || now_unix <= ts_unix {
        return "now".to_string();
    }
    let delta = now_unix.saturating_sub(ts_unix);
    if delta < 60 {
        "now".to_string()
    } else if delta < 3_600 {
        format!("{}m", delta / 60)
    } else if delta < 86_400 {
        format!("{}h", delta / 3_600)
    } else {
        format!("{}d", delta / 86_400)
    }
}

fn spot_radius_dip(tokens: &DesignTokens) -> f32 {
    (R_POPOVER * tokens.radii.scale).clamp(10.0, R_POPOVER + 6.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpotSection {
    Files,
    OpenWindows,
    Clipboard,
}

fn row_section(res: &SearchResult) -> Option<SpotSection> {
    match res {
        SearchResult::Window(_) => Some(SpotSection::OpenWindows),
        SearchResult::Clipboard(_) => Some(SpotSection::Clipboard),
        SearchResult::File(_) => Some(SpotSection::Files),
        _ => None,
    }
}

fn compute_row_slots(results: &[SearchResult]) -> (Vec<(f32, Option<SpotSection>)>, f32) {
    if results.is_empty() {
        return (Vec::new(), INPUT_H + 4.0);
    }
    let mut slots = Vec::with_capacity(results.len());
    let mut y = INPUT_H + 8.0;
    let mut prev_sec: Option<SpotSection> = None;
    for (i, r) in results.iter().enumerate() {
        let sec = row_section(r);
        let emit_hdr = if sec.is_some() && sec != prev_sec {
            if i > 0 {
                y += 6.0;
            }
            y += SECTION_HDR_H;
            sec
        } else {
            None
        };
        slots.push((y, emit_hdr));
        y += ROW_H;
        prev_sec = sec;
    }
    (slots, y + 10.0)
}

pub(crate) fn url_encode_query(s: &str) -> String {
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

/// Endings that name a file far more often than a site.
const FILE_EXTENSIONS: &[&str] = &[
    "7z", "avi", "bak", "bat", "bmp", "c", "cmd", "conf", "cpp", "cs", "css", "csv", "dat", "dll",
    "doc", "docx", "exe", "gif", "gz", "h", "htm", "html", "ini", "iso", "java", "jpeg", "jpg",
    "js", "json", "jsx", "lnk", "log", "md", "mkv", "mov", "mp3", "mp4", "msi", "pdf", "php",
    "png", "ppt", "pptx", "ps1", "py", "rar", "reg", "rs", "rtf", "sh", "sql", "svg", "tar", "tmp",
    "toml", "ts", "tsx", "txt", "wav", "webp", "xls", "xlsx", "xml", "yaml", "yml", "zip",
];

pub(crate) fn looks_like_url(q: &str) -> bool {
    let ql = q.to_lowercase();
    if ql.starts_with("http://") || ql.starts_with("https://") {
        return true;
    }
    if ql.contains(char::is_whitespace) {
        return false;
    }
    let authority = ql.split(['/', '?', '#']).next().unwrap_or("");
    let has_path = authority.len() < ql.len();
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() => host,
        Some(_) => return false,
        None => authority,
    };
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let Some((name, tld)) = host.rsplit_once('.') else {
        return false;
    };
    let labels_ok = name
        .split('.')
        .all(|label| !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-'));
    let tld_ok = tld.starts_with("xn--")
        || (tld.chars().count() >= 2 && tld.chars().all(char::is_alphabetic));
    labels_ok && tld_ok && (has_path || name.starts_with("www.") || !FILE_EXTENSIONS.contains(&tld))
}

/// Scripts written without spaces, where a word start cannot be found.
fn is_unspaced_script(c: char) -> bool {
    matches!(c as u32, 0x0E00..=0x0E7F | 0x2E80..=0xD7FF | 0xF900..=0xFAFF)
}

fn matches_at_word_start(text: &str, ql: &str) -> bool {
    let unspaced = ql.chars().next().is_some_and(is_unspaced_script);
    text.match_indices(ql).any(|(pos, _)| {
        unspaced
            || text[..pos]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric())
    })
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
                    SearchResult::File(file) => Some(file.path.clone()),
                    SearchResult::Window(win) => Some(format!("win:{}", win.exe_path)),
                    SearchResult::Clipboard(entry) => match &entry.kind {
                        ClipboardEntryKind::Image { image_id, .. } => {
                            Some(format!("clip:{image_id}"))
                        }
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            self.icons.retain(|k, _| active.contains(k));
            if self.icons.len() >= max_icons {
                self.icons.clear();
            }
        }
        for res in &self.results {
            // A file gets its icon from the shell, the same way as a program.
            let shell_item = match res {
                SearchResult::App(app) => Some((&app.launch_path, app.icon_path.clone())),
                SearchResult::File(file) => Some((&file.path, None)),
                _ => None,
            };
            match res {
                SearchResult::App(_) | SearchResult::File(_) => {
                    let Some((path, icon_path)) = shell_item else {
                        continue;
                    };
                    if !self.icons.contains_key(path) && !self.in_flight_icons.contains(path) {
                        let worker = self.icon_worker.get_or_insert_with(|| {
                            SpotIconWorker::start(
                                self.hwnd.0 as isize,
                                Arc::clone(&self.loader_alive),
                            )
                        });
                        if worker
                            .tx
                            .send(SpotIconJob {
                                key: path.clone(),
                                kind: SpotIconJobKind::App {
                                    launch_path: path.clone(),
                                    icon_path,
                                },
                            })
                            .is_ok()
                        {
                            self.in_flight_icons.insert(path.clone());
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
                SearchResult::Clipboard(entry) => {
                    if let ClipboardEntryKind::Image { ref image_id, .. } = entry.kind {
                        let key = format!("clip:{image_id}");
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
                                    kind: SpotIconJobKind::ClipImage {
                                        image_id: image_id.clone(),
                                    },
                                })
                                .is_ok()
                            {
                                self.in_flight_icons.insert(key);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn rebuild_results(&mut self) {
        self.results.clear();
        self.armed = None;
        let q = self.query.trim();

        if let Some(val) = eval_math_expression(q) {
            self.results
                .push(SearchResult::Calc(format!("= {}", format_calc_number(val))));
        }

        let ql = q.to_lowercase();

        if ql.is_empty() {
            // Empty query: show active open windows, recent DPAPI clipboard entries (if enabled),
            // and quick system actions matching Card 4D.
            let win_cap = if is_clipboard_history_enabled() { 3 } else { 4 };
            for win in self.windows.iter().take(win_cap) {
                self.results.push(SearchResult::Window(win.clone()));
            }
            if is_clipboard_history_enabled() {
                for entry in search_clipboard_history("", 2) {
                    if self.results.len() >= MAX_RESULTS {
                        break;
                    }
                    self.results.push(SearchResult::Clipboard(entry));
                }
            }
            for cmd in [
                SpotSystemCmd::Settings,
                SpotSystemCmd::ToggleTheme,
                SpotSystemCmd::NextWallpaper,
                SpotSystemCmd::ToggleWallpaperBlur,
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

                // Apps and system commands share one relevance order; apps win ties.
                let apps = self.apps.iter().filter_map(|app| {
                    let score = fuzzy_app_score(&app.name, &ql)?;
                    Some((score, app.name.as_str(), SearchResult::App(app.clone())))
                });
                let cmds = SpotSystemCmd::ALL.iter().filter_map(|&cmd| {
                    let score = cmd.score(self.lang, &ql)?;
                    Some((score, "", SearchResult::SystemCmd(cmd)))
                });
                let mut scored: Vec<(i32, &str, SearchResult)> = apps.chain(cmds).collect();
                scored.sort_by(|a, b| {
                    let is_cmd = |r: &SearchResult| matches!(r, SearchResult::SystemCmd(_));
                    b.0.cmp(&a.0)
                        .then_with(|| is_cmd(&a.2).cmp(&is_cmd(&b.2)))
                        .then_with(|| a.1.cmp(b.1))
                });

                // Always reserve 1 slot for the web/URL search action
                let app_cap = MAX_RESULTS.saturating_sub(1);
                let free = app_cap.saturating_sub(self.results.len() + self.files.len());
                self.results
                    .extend(scored.into_iter().take(free).map(|(_, _, res)| res));
                let spare = app_cap.saturating_sub(self.results.len());
                self.results.extend(
                    self.files
                        .iter()
                        .take(spare)
                        .cloned()
                        .map(SearchResult::File),
                );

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

    /// New text: new results, the best one selected.
    fn query_changed(&mut self) {
        self.selected = 0;
        self.search_files();
        self.rebuild_results();
        self.render();
    }

    /// Results for the same text that came later. The armed command stays armed.
    fn late_results(&mut self) {
        let chosen = self.results.get(self.selected).cloned();
        let (at, armed) = (self.selected, self.armed);
        self.rebuild_results();
        // The untouched web fallback gives way to the files it was standing in for.
        let untouched_web = at == 0 && matches!(chosen, Some(SearchResult::Web(_)));
        if let Some(chosen) = chosen.filter(|_| !untouched_web) {
            self.selected = keep_selected(chosen, at, &mut self.results);
            self.armed = armed;
            self.ensure_visible_icons();
        }
        self.render();
    }

    /// Asks for files for the text in the field. The answer comes as `WM_APP_SPOT_FILES_READY`.
    fn search_files(&mut self) {
        self.files.clear();
        let q = self.query.trim();
        if q.chars().count() < 2 {
            return;
        }
        if self.file_tx.is_none() {
            self.file_tx = start_file_worker(self.hwnd.0 as isize, Arc::clone(&self.file_inbox));
        }
        if let Some(tx) = &self.file_tx {
            if tx.send(q.to_string()).is_err() {
                self.file_tx = None;
            }
        }
    }

    fn select(&mut self, idx: usize) {
        if idx != self.selected {
            self.selected = idx;
            self.armed = None;
        }
    }

    /// First call arms the command, a later one confirms it. The second half of a double-click
    /// is too early to count.
    fn confirm_command(&mut self, cmd: SpotSystemCmd) -> bool {
        match self.armed {
            Some((armed, since)) if armed == cmd => {
                since.elapsed().as_millis() > u128::from(unsafe { GetDoubleClickTime() })
            }
            _ => {
                self.armed = Some((cmd, Instant::now()));
                false
            }
        }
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
                self.executed_action = true;
                activate_or_toggle_window(win.hwnd);
                self.closed = true;
            }
            SearchResult::App(app) => {
                self.executed_action = true;
                launch_app(&app.launch_path, "");
                self.closed = true;
            }
            SearchResult::SystemCmd(cmd) => {
                if cmd.needs_confirm() && !self.confirm_command(cmd) {
                    self.render();
                    return;
                }
                self.executed_action = true;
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
                    SpotSystemCmd::NextWallpaper => self.outcome = SpotlightOutcome::NextWallpaper,
                    SpotSystemCmd::ToggleWallpaperBlur => {
                        self.outcome = SpotlightOutcome::ToggleWallpaperBlur
                    }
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
            SearchResult::File(file) => {
                self.executed_action = true;
                // SAFETY: reads the key state of the message being handled.
                if unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 {
                    open_file_location(&file.path);
                } else {
                    launch_app(&file.path, "");
                }
                self.closed = true;
            }
            SearchResult::Web(q) => {
                self.executed_action = true;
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
            self.open_spring.config = self.tokens.motion.popover_preset(false);
            self.open_spring.set_target(0.0);
            if !self.animating {
                self.last_frame = Instant::now();
            }
            self.animating = true;
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;

        let still = self.tokens.motion.step_presence(&mut self.open_spring, dt);
        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }
        let slide_y =
            ((1.0 - self.tokens.motion.travel(t)) * -14.0 * self.dpi / 96.0).round() as i32;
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
        self.animating = still || self.closing;
        self.render();
    }

    fn render(&mut self) {
        let ctx = &self.surface.d2d_ctx;
        let a = self.open_spring.value.clamp(0.0, 1.0);
        let (slots, visible_h) = compute_row_slots(&self.results);
        let vis_h_px = (visible_h * self.dpi / 96.0).round() as i32;
        let rad_dip = spot_radius_dip(&self.tokens);
        let rad_px = (rad_dip * self.dpi / 96.0).round() as i32;
        // Every frame, not only on a new height: the glass has to fade together with the content.
        if let Some(ref mut cb) = self.comp_blur {
            if self.tokens.effects.blur_enabled {
                cb.set_dark(self.tokens.dark);
                cb.update_pill_opacity(
                    0.0,
                    0.0,
                    self.w_px as f32,
                    vis_h_px.max(20) as f32,
                    rad_px as f32,
                    a,
                );
            } else {
                cb.set_visible(false);
            }
        }
        if vis_h_px != self.last_rgn_h_px {
            self.last_rgn_h_px = vis_h_px;
            if let Some(ref bd) = self.backdrop {
                let t = self.open_spring.value.clamp(0.0, 1.0);
                let slide_y =
                    ((1.0 - self.tokens.motion.travel(t)) * -14.0 * self.dpi / 96.0).round() as i32;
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
        self.pause_pill_rect = None;
        let frame = self.surface.begin_frame_guard();
        unsafe {
            let bounds = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: self.width_dip,
                bottom: visible_h,
            };
            let _opacity_layer = self.surface.push_opacity_layer(a, bounds);
            let border_c = if tokens.dark {
                HAIRLINE_DARK
            } else {
                HAIRLINE_LIGHT
            };
            let text_c = tokens.text;
            let placeholder_c = color_with_alpha(tokens.muted, 0.92);
            let tag_c = color_with_alpha(tokens.muted, 0.90);
            // An accent wash turns muddy on light glass; the selected row is frosted there.
            let sel_c = tokens.frosted(color_with_alpha(tokens.accent, 0.22), false, 1.0);
            let badge_c = if tokens.dark {
                windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.08,
                }
            } else {
                windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.06,
                }
            };
            let badge_c = tokens.frosted(badge_c, false, 1.0);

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
            let Ok(badge_bg_b) = self.surface.get_or_create_brush(badge_c) else {
                return;
            };
            let Ok(spec_line_b) = self
                .surface
                .get_or_create_brush(color_with_alpha(tokens.specular_top, 0.34))
            else {
                return;
            };
            let mono_font = self
                .surface
                .create_mono_font(
                    glass_core::T_SECONDARY * ts,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    false,
                )
                .ok();
            let sec_font = self
                .surface
                .create_font_ex(
                    glass_core::T_CAPTION * ts,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                )
                .ok();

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
                            glass_core::T_PAGE * ts,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_BODY * ts,
                            FontWeight::Medium,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_CAPTION * ts,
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

            let card_rect = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: self.width_dip - 0.5,
                bottom: visible_h - 0.5,
            };
            // Single-layer neutral crystal glass shell (R_POPOVER = 24 DIP, Light parity).
            draw_glass_surface(
                &self.surface,
                card_rect,
                rad_dip,
                GlassSurfaceLevel::Floating,
                tokens,
                1.0,
            );

            // Crisp vector magnifying glass inside the input bar (mirrored in RTL)
            let search_cx = if rtl { self.width_dip - 26.0 } else { 26.0 };
            let _ = draw_vec_search(
                &self.surface,
                search_cx,
                INPUT_H * 0.5 + 1.0,
                16.0,
                placeholder_c,
            );

            // Crisp Alt+Space keycap badge
            let kc_w = 72.0;
            let kc_h = 22.0;
            let kc_top = (INPUT_H - kc_h) * 0.5;
            let kc_rect = if rtl {
                D2D_RECT_F {
                    left: 16.0,
                    top: kc_top,
                    right: 16.0 + kc_w,
                    bottom: kc_top + kc_h,
                }
            } else {
                D2D_RECT_F {
                    left: self.width_dip - 16.0 - kc_w,
                    top: kc_top,
                    right: self.width_dip - 16.0,
                    bottom: kc_top + kc_h,
                }
            };
            draw_keycap_badge(&self.surface, kc_rect, "Alt+Space", tokens);

            let input_rect = if rtl {
                D2D_RECT_F {
                    left: kc_rect.right + 12.0,
                    top: 4.0,
                    right: self.width_dip - 46.0,
                    bottom: INPUT_H,
                }
            } else {
                D2D_RECT_F {
                    left: 46.0,
                    top: 4.0,
                    right: kc_rect.left - 12.0,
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
                        y: INPUT_H + 1.0,
                    },
                    D2D_POINT_2F {
                        x: self.width_dip - 16.0,
                        y: INPUT_H + 1.0,
                    },
                    &border_b,
                    1.0,
                    None,
                );

                for (i, (res, &(y, hdr_opt))) in self.results.iter().zip(slots.iter()).enumerate() {
                    if let Some(sec) = hdr_opt {
                        let hdr_top = y - SECTION_HDR_H;
                        if i > 0 {
                            ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: 16.0,
                                    y: hdr_top - 3.0,
                                },
                                D2D_POINT_2F {
                                    x: self.width_dip - 16.0,
                                    y: hdr_top - 3.0,
                                },
                                &border_b,
                                1.0,
                                None,
                            );
                        }
                        if let Some(ref sf) = sec_font {
                            let hdr_lbl = match sec {
                                SpotSection::Files => self.lang.t("start.files").to_uppercase(),
                                SpotSection::OpenWindows => {
                                    self.lang.t("spot.open_windows").to_uppercase()
                                }
                                SpotSection::Clipboard => {
                                    format!(
                                        "{} (cb)",
                                        self.lang
                                            .t("pt_cfg.clipboard_history_title")
                                            .to_uppercase()
                                    )
                                }
                            };
                            let hr = if rtl {
                                D2D_RECT_F {
                                    left: 200.0,
                                    top: hdr_top,
                                    right: self.width_dip - 18.0,
                                    bottom: y,
                                }
                            } else {
                                D2D_RECT_F {
                                    left: 18.0,
                                    top: hdr_top,
                                    right: self.width_dip - 200.0,
                                    bottom: y,
                                }
                            };
                            let hw: Vec<u16> = hdr_lbl.encode_utf16().collect();
                            ctx.DrawText(
                                &hw,
                                sf,
                                &hr,
                                &tag_b,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        if sec == SpotSection::Clipboard {
                            let pause_lbl = if self.clip_paused {
                                self.lang.t("spot.clip_resume")
                            } else {
                                self.lang.t("spot.clip_pause")
                            };
                            let pr_w = 64.0;
                            let pr_top = hdr_top + 2.0;
                            let pr_bot = y - 2.0;
                            let pr = if rtl {
                                D2D_RECT_F {
                                    left: 18.0,
                                    top: pr_top,
                                    right: 18.0 + pr_w,
                                    bottom: pr_bot,
                                }
                            } else {
                                D2D_RECT_F {
                                    left: self.width_dip - 18.0 - pr_w,
                                    top: pr_top,
                                    right: self.width_dip - 18.0,
                                    bottom: pr_bot,
                                }
                            };
                            self.pause_pill_rect = Some(pr);
                            let prr = D2D1_ROUNDED_RECT {
                                rect: pr,
                                radiusX: tokens.radii.control,
                                radiusY: tokens.radii.control,
                            };
                            let pfill = if self.clip_paused {
                                color_with_alpha(tokens.accent, 0.22)
                            } else if self.hover_pause_pill {
                                tokens.surface_hover
                            } else {
                                badge_c
                            };
                            if let Ok(pfb) = self.surface.get_or_create_brush(pfill) {
                                ctx.FillRoundedRectangle(&prr, &pfb);
                            }
                            if let Ok(pf) = self.surface.create_font_ex(
                                glass_core::T_CAPTION * ts,
                                FontWeight::SemiBold,
                                TextAlign::Center,
                                false,
                            ) {
                                let pw: Vec<u16> = pause_lbl.encode_utf16().collect();
                                ctx.DrawText(
                                    &pw,
                                    &pf,
                                    &pr,
                                    if self.clip_paused { &text_b } else { &tag_b },
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                            // Lock icon + DPAPI Local badge next to Pause 5m pill
                            let lock_lbl = "DPAPI Local";
                            let dpapi_r = if rtl {
                                D2D_RECT_F {
                                    left: pr.right + 20.0,
                                    top: hdr_top,
                                    right: pr.right + 96.0,
                                    bottom: y,
                                }
                            } else {
                                D2D_RECT_F {
                                    left: pr.left - 80.0,
                                    top: hdr_top,
                                    right: pr.left - 8.0,
                                    bottom: y,
                                }
                            };
                            let lock_cx = if rtl {
                                pr.right + 12.0
                            } else {
                                dpapi_r.left - 8.0
                            };
                            let _ = draw_vec_lock(
                                &self.surface,
                                lock_cx,
                                (hdr_top + y) * 0.5,
                                10.0,
                                tag_c,
                            );
                            if let Some(ref sf) = sec_font {
                                let lw: Vec<u16> = lock_lbl.encode_utf16().collect();
                                ctx.DrawText(
                                    &lw,
                                    sf,
                                    &dpapi_r,
                                    &tag_b,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                        }
                    }

                    let is_sel = i == self.selected;
                    if is_sel {
                        let sel_r = D2D_RECT_F {
                            left: 12.0,
                            top: y + 1.0,
                            right: self.width_dip - 12.0,
                            bottom: y + ROW_H - 1.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: sel_r,
                                radiusX: tokens.radii.card,
                                radiusY: tokens.radii.card,
                            },
                            &sel_b,
                        );
                        // Soft top catchlight only (matches Card 4D, zero harsh solid blue block).
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: sel_r.left + 12.0,
                                y: sel_r.top + 0.6,
                            },
                            D2D_POINT_2F {
                                x: sel_r.right - 12.0,
                                y: sel_r.top + 0.6,
                            },
                            &spec_line_b,
                            0.9,
                            None,
                        );
                    }

                    let icon_cx = if rtl { self.width_dip - 30.0 } else { 30.0 };
                    let icon_cy = y + ROW_H * 0.5;
                    let icon_rect = D2D_RECT_F {
                        left: icon_cx - 11.0,
                        top: icon_cy - 11.0,
                        right: icon_cx + 11.0,
                        bottom: icon_cy + 11.0,
                    };
                    let icon_color = if is_sel {
                        tokens.text
                    } else {
                        tokens.text_secondary
                    };

                    match res {
                        SearchResult::App(_) | SearchResult::File(_) => {
                            let key = match res {
                                SearchResult::App(app) => Some(&app.launch_path),
                                SearchResult::File(file) => Some(&file.path),
                                _ => None,
                            };
                            if let Some(Some(bmp)) = key.and_then(|k| self.icons.get(k)) {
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
                                &D2D_RECT_F {
                                    left: icon_rect.left + 6.5,
                                    top: y,
                                    right: icon_rect.right,
                                    bottom: y + ROW_H,
                                },
                                &text_b,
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
                        SearchResult::Clipboard(entry) => match entry.kind {
                            ClipboardEntryKind::Text(_) => {
                                let chip_rr = D2D1_ROUNDED_RECT {
                                    rect: icon_rect,
                                    radiusX: tokens.radii.sm,
                                    radiusY: tokens.radii.sm,
                                };
                                ctx.FillRoundedRectangle(&chip_rr, &badge_bg_b);
                                if let Ok(cf) = self.surface.create_mono_font(
                                    glass_core::T_CAPTION * ts,
                                    FontWeight::SemiBold,
                                    TextAlign::Center,
                                    false,
                                ) {
                                    let gw: Vec<u16> = ">_".encode_utf16().collect();
                                    ctx.DrawText(
                                        &gw,
                                        &cf,
                                        &icon_rect,
                                        &tag_b,
                                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                }
                            }
                            ClipboardEntryKind::Image { ref image_id, .. } => {
                                let thumb_rr = D2D1_ROUNDED_RECT {
                                    rect: icon_rect,
                                    radiusX: tokens.radii.sm,
                                    radiusY: tokens.radii.sm,
                                };
                                let cache_key = format!("clip:{image_id}");
                                if let Some(Some(bmp)) = self.icons.get(&cache_key) {
                                    let bw = bmp.width.max(1) as f32;
                                    let bh = bmp.height.max(1) as f32;
                                    let src_aspect = bw / bh;
                                    let src = if src_aspect > 1.0 {
                                        let crop_w = bh;
                                        let ox = (bw - crop_w) * 0.5;
                                        D2D_RECT_F {
                                            left: ox,
                                            top: 0.0,
                                            right: ox + crop_w,
                                            bottom: bh,
                                        }
                                    } else {
                                        let crop_h = bw;
                                        let oy = (bh - crop_h) * 0.5;
                                        D2D_RECT_F {
                                            left: 0.0,
                                            top: oy,
                                            right: bw,
                                            bottom: oy + crop_h,
                                        }
                                    };
                                    ctx.PushAxisAlignedClip(
                                        &icon_rect,
                                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                    );
                                    ctx.DrawBitmap(
                                        &bmp.bitmap,
                                        Some(&icon_rect),
                                        1.0,
                                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                        Some(&src),
                                        None,
                                    );
                                    ctx.PopAxisAlignedClip();
                                } else if let Ok(tb) = self.surface.get_or_create_vertical_gradient(
                                    color_with_alpha(tokens.accent, 0.85),
                                    windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                                        r: 0.62,
                                        g: 0.13,
                                        b: 0.21,
                                        a: 0.92,
                                    },
                                    icon_rect.top,
                                    icon_rect.bottom,
                                ) {
                                    ctx.FillRoundedRectangle(&thumb_rr, &tb);
                                }
                                ctx.DrawRoundedRectangle(&thumb_rr, &border_b, 0.9, None);
                            }
                        },
                        SearchResult::Web(_) => {
                            let _ =
                                draw_vec_search(&self.surface, icon_cx, icon_cy, 15.0, icon_color);
                        }
                    }

                    let (label, tag, is_mono, is_tabular_tag): (String, String, bool, bool) =
                        match res {
                            SearchResult::Calc(ans) => (
                                format!("{}  {ans}", self.lang.t("spot.calc_prefix")),
                                self.lang.t("spot.tag_copy").to_string(),
                                false,
                                true,
                            ),
                            SearchResult::Window(w) => (
                                if w.title.chars().count() > 54 {
                                    format!("{}…", w.title.chars().take(52).collect::<String>())
                                } else {
                                    w.title.clone()
                                },
                                self.lang.t("spot.tag_window").to_string(),
                                false,
                                false,
                            ),
                            SearchResult::App(app) => (
                                app.name.clone(),
                                self.lang.t("spot.tag_app").to_string(),
                                false,
                                false,
                            ),
                            SearchResult::SystemCmd(cmd) => (
                                cmd.title(self.lang).to_string(),
                                if matches!(self.armed, Some((armed, _)) if armed == *cmd) {
                                    self.lang.t("power.confirm_restart").to_string()
                                } else {
                                    self.lang.t("spot.tag_command").to_string()
                                },
                                false,
                                false,
                            ),
                            SearchResult::Clipboard(entry) => {
                                let age = format_clip_age(entry.timestamp_unix, self.now_unix);
                                match &entry.kind {
                                    ClipboardEntryKind::Text(_) => {
                                        let p = entry.preview_line(52);
                                        let lbl = if p.is_empty() {
                                            self.lang.t("spot.tag_clipboard").to_string()
                                        } else {
                                            p
                                        };
                                        (lbl, age, true, true)
                                    }
                                    ClipboardEntryKind::Image { width, height, .. } => (
                                        format!(
                                            "{} · {width}×{height}",
                                            self.lang.t("spot.clip_image_label")
                                        ),
                                        age,
                                        false,
                                        true,
                                    ),
                                }
                            }
                            SearchResult::File(file) => (
                                if file.name.chars().count() > 54 {
                                    format!("{}…", file.name.chars().take(52).collect::<String>())
                                } else {
                                    file.name.clone()
                                },
                                // Which of two files with one name: its folder.
                                Path::new(&parent_folder(&file.path))
                                    .file_name()
                                    .map(|n| n.to_string_lossy().chars().take(24).collect())
                                    .unwrap_or_default(),
                                false,
                                false,
                            ),
                            SearchResult::Web(q) => (
                                if looks_like_url(q) {
                                    format!("{}  {q}", self.lang.t("spot.open_url_prefix"))
                                } else {
                                    format!("{} \"{q}\"", self.lang.t("spot.search_web_prefix"))
                                },
                                self.lang.t("spot.tag_web").to_string(),
                                false,
                                false,
                            ),
                        };

                    let tag_w = self.surface.measure_text_width(&tag, &font_tag).max(28.0);
                    let (tag_rect, label_rect) = if rtl {
                        let tr = D2D_RECT_F {
                            left: 20.0,
                            top: y,
                            right: (20.0 + tag_w + 4.0).min(self.width_dip - 120.0),
                            bottom: y + ROW_H,
                        };
                        let lr = D2D_RECT_F {
                            left: tr.right + 12.0,
                            top: y,
                            right: self.width_dip - 48.0,
                            bottom: y + ROW_H,
                        };
                        (tr, lr)
                    } else {
                        let tag_left = (self.width_dip - 20.0 - tag_w).max(60.0);
                        let tr = D2D_RECT_F {
                            left: tag_left,
                            top: y,
                            right: self.width_dip - 20.0,
                            bottom: y + ROW_H,
                        };
                        let lr = D2D_RECT_F {
                            left: 48.0,
                            top: y,
                            right: (tag_left - 12.0).max(48.0),
                            bottom: y + ROW_H,
                        };
                        (tr, lr)
                    };
                    if is_tabular_tag {
                        self.surface.draw_tabular_line(
                            &tag,
                            glass_core::T_CAPTION * ts,
                            FontWeight::Regular,
                            if rtl {
                                TextAlign::Leading
                            } else {
                                TextAlign::Trailing
                            },
                            false,
                            tag_rect,
                            if is_sel { tokens.text_secondary } else { tag_c },
                        );
                    } else {
                        let tw: Vec<u16> = tag.encode_utf16().collect();
                        let is_armed = matches!(
                            (res, self.armed),
                            (SearchResult::SystemCmd(cmd), Some((armed, _))) if armed == *cmd
                        );
                        let armed_b = is_armed
                            .then(|| self.surface.get_or_create_brush(tokens.danger_text).ok())
                            .flatten();
                        ctx.DrawText(
                            &tw,
                            &font_tag,
                            &tag_rect,
                            armed_b.as_ref().unwrap_or(&tag_b),
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }

                    let use_font = if is_mono {
                        mono_font.as_ref().unwrap_or(&font_row)
                    } else {
                        &font_row
                    };
                    let lw: Vec<u16> = label.encode_utf16().collect();
                    ctx.DrawText(
                        &lw,
                        use_font,
                        &label_rect,
                        &text_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
        }
        // Without an animation no later frame repairs a dropped one: the glass would already have
        // the new height and the list would still be the old one.
        let shown = if self.animating {
            frame.finish_immediate(&self.surface)
        } else {
            frame.finish_always_shown(&self.surface)
        };
        if let Err(e) = shown {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Warn,
                "spotlight",
                &format!("frame not shown: {e}"),
            );
        }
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
    if glass_gfx::is_user_input(msg)
        && SPOT.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
    match msg {
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            SPOT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "spotlight") {
                            st.icons.clear();
                            st.ensure_visible_icons();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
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
        WM_APP_SPOT_FILES_READY => {
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let found = st.file_inbox.lock().ok().and_then(|mut slot| slot.take());
                        // An answer for an older text is dropped.
                        if let Some((_, hits)) = found.filter(|(q, _)| q == st.query.trim()) {
                            st.files = hits;
                            st.late_results();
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
                            let first = st.apps.is_empty();
                            st.apps = fresh;
                            if first {
                                // Without any apps the list had little to choose from.
                                st.rebuild_results();
                                st.render();
                            } else {
                                st.late_results();
                            }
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
                                st.query_changed();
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
                            st.query_changed();
                        } else if vk == VK_DOWN.0 && !st.results.is_empty() {
                            st.select((st.selected + 1) % st.results.len());
                            st.render();
                        } else if vk == VK_UP.0 && !st.results.is_empty() {
                            st.select(if st.selected == 0 {
                                st.results.len() - 1
                            } else {
                                st.selected - 1
                            });
                            st.render();
                        } else if vk == VK_RETURN.0 {
                            // Bit 30: auto-repeat of a held key, which must not confirm anything.
                            if lparam.0 & (1 << 30) == 0 {
                                st.execute_selected();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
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
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let hov_pause = st
                            .pause_pill_rect
                            .map(|pr| {
                                x >= pr.left && x <= pr.right && y >= pr.top && y <= pr.bottom
                            })
                            .unwrap_or(false);
                        let mut dirty = hov_pause != st.hover_pause_pill;
                        st.hover_pause_pill = hov_pause;
                        if !hov_pause {
                            let (slots, _) = compute_row_slots(&st.results);
                            if let Some(idx) =
                                slots.iter().position(|&(sy, _)| y >= sy && y < sy + ROW_H)
                            {
                                if idx != st.selected {
                                    st.select(idx);
                                    dirty = true;
                                }
                            }
                        }
                        if dirty {
                            st.render();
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
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            SPOT.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        if let Some(pr) = st.pause_pill_rect {
                            if x >= pr.left && x <= pr.right && y >= pr.top && y <= pr.bottom {
                                let now = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_secs())
                                    .unwrap_or(0);
                                let next_until = toggle_clipboard_pause_5m(now, st.clip_paused);
                                set_clipboard_paused_until_unix(next_until);
                                st.clip_paused = next_until.is_some();
                                st.now_unix = now;
                                st.render();
                                return;
                            }
                        }
                        let (slots, _) = compute_row_slots(&st.results);
                        if let Some(idx) =
                            slots.iter().position(|&(sy, _)| y >= sy && y < sy + ROW_H)
                        {
                            st.select(idx);
                            st.execute_selected();
                        } else if y > INPUT_H + 8.0 {
                            st.request_close();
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
    show_spotlight_themed(&theme, UiLang::En, false)
}

/// `by_key`: called with the hotkey, which people press many times a day, so it is there at once.
pub fn show_spotlight_themed(theme: &ThemeConfig, lang: UiLang, by_key: bool) -> SpotlightOutcome {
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
        let height_dip = INPUT_H + 24.0 + SECTION_HDR_H * 3.0 + (MAX_RESULTS as f32 * ROW_H);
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
        // Read while the window is still hidden: ink and glass follow what lies under it.
        let tokens = DesignTokens::sampled(theme, x_px, y_px, w_px, h_px);
        let dark_mode = tokens.dark;
        let blur_enabled = tokens.effects.blur_enabled;
        let prev_fg = GetForegroundWindow();

        let mut host_opt = SPOT_HOST.with(|h| h.borrow_mut().take());
        let (hwnd, comp_blur, backdrop, mut surface) = if let Some(host) = host_opt.take() {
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
                (host.hwnd, host.comp_blur, host.backdrop, surface)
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
                let comp_blur = if matches!(os_backdrop_tier(), OsBackdropTier::Win11RoundedBlur) {
                    RoundedBlurBackdrop::new(hwnd, tokens.effects.blur_sigma).ok()
                } else {
                    None
                };
                let backdrop = if comp_blur.is_none() {
                    GlassBackdropWindow::new_with_blur(dark_mode, blur_enabled)
                } else {
                    None
                };
                let Ok(surface) =
                    GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi)
                else {
                    if let Some(ref bd) = backdrop {
                        bd.hide();
                    }
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                    return SpotlightOutcome::None;
                };
                (hwnd, comp_blur, backdrop, surface)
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
            let comp_blur = if matches!(os_backdrop_tier(), OsBackdropTier::Win11RoundedBlur) {
                RoundedBlurBackdrop::new(hwnd, tokens.effects.blur_sigma).ok()
            } else {
                None
            };
            let backdrop = if comp_blur.is_none() {
                GlassBackdropWindow::new_with_blur(dark_mode, blur_enabled)
            } else {
                None
            };
            let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi)
            else {
                if let Some(ref bd) = backdrop {
                    bd.hide();
                }
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                return SpotlightOutcome::None;
            };
            (hwnd, comp_blur, backdrop, surface)
        };
        let icons = HashMap::new();

        let (apps_rev, cached_apps) = get_cached_installed_apps_with_rev();
        let needs_scan = !is_installed_apps_cache_fresh()
            || cached_apps.is_empty()
            || is_apps_scan_in_progress();
        let loader_alive = Arc::new(AtomicBool::new(true));

        let windows: Vec<WindowInfo> = enumerate_switchable_windows()
            .into_iter()
            .filter(|w| {
                !w.exe_name.eq_ignore_ascii_case("glass_shell") && !w.title.trim().is_empty()
            })
            .collect();

        let anim_on = tokens.motion.enabled && !by_key;
        let slide_y0 = if anim_on {
            (-14.0 * dpi / 96.0).round() as i32
        } else {
            0
        };
        let mut open_spring = Spring::new(0.0, tokens.motion.popover_preset(true));
        open_spring.set_target(1.0);
        if by_key {
            open_spring.snap(1.0);
        }

        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let clip_paused = is_clipboard_paused();
        let _ = &mut surface;
        let mut st = SpotlightState {
            hwnd,
            comp_blur,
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
            files: Vec::new(),
            file_inbox: FileInbox::default(),
            file_tx: None,
            selected: 0,
            pause_pill_rect: None,
            hover_pause_pill: false,
            clip_paused,
            now_unix,
            open_spring,
            closing: false,
            animating: true,
            last_frame: Instant::now(),
            loader_alive: Arc::clone(&loader_alive),
            activated: false,
            tracking_mouse: false,
            opened_at: Instant::now(),
            prev_fg,
            armed: None,
            executed_action: false,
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
                        (spot_radius_dip(&st_ref.tokens) * dpi / 96.0).round() as i32,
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

        glass_gfx::run_modal_frame_loop(
            || {
                SPOT.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| (s.closed, s.animating)))
                        .unwrap_or((true, false))
                })
            },
            || {
                SPOT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return st.animating && !st.closed;
                        }
                    }
                    false
                })
            },
        );

        let (outcome, restore_fg, host_back) = SPOT.with(|c| {
            if let Some(mut s) = c.borrow_mut().take() {
                s.loader_alive.store(false, Ordering::Relaxed);
                let outcome = s.outcome;
                // Commands that only change the look leave the user where they were.
                let stays = !s.executed_action
                    || matches!(
                        outcome,
                        SpotlightOutcome::ToggleTheme
                            | SpotlightOutcome::NextWallpaper
                            | SpotlightOutcome::ToggleWallpaperBlur
                    );
                let restore = if stays
                    && !s.prev_fg.0.is_null()
                    && s.prev_fg != s.hwnd
                    && IsWindow(s.prev_fg).as_bool()
                {
                    Some(s.prev_fg)
                } else {
                    None
                };
                if let Some(ref mut cb) = s.comp_blur {
                    cb.set_visible(false);
                }
                // While Spotlight still is the foreground window. Hidden first, Windows picks the
                // next app itself, and the desktop never gets the focus back.
                if let Some(fg) = restore {
                    force_foreground_window(fg);
                }
                let host = if !s.destroyed && IsWindow(s.hwnd).as_bool() {
                    let _ = ShowWindow(s.hwnd, SW_HIDE);
                    let _ = SetWindowPos(s.hwnd, HWND::default(), 0, 0, 1, 1, SWP_NOACTIVATE);
                    if let Some(ref bd) = s.backdrop {
                        bd.hide();
                    }
                    Some(SpotHost {
                        hwnd: s.hwnd,
                        comp_blur: s.comp_blur,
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
                (outcome, restore, host)
            } else {
                (SpotlightOutcome::None, None, None)
            }
        });
        SPOT_HOST.with(|h| *h.borrow_mut() = host_back);
        glass_gfx::trim_gpu_memory();
        if let Some(fg) = restore_fg.filter(|fg| GetForegroundWindow() != *fg) {
            force_foreground_window(fg);
        }
        outcome
    }
}

/// Destroys any cached hidden Spotlight window and clears pending buffers on shutdown.
pub fn destroy_spotlight() {
    SPOT_HOST.with(|h| {
        if let Some(mut host) = h.borrow_mut().take() {
            if let Some(ref mut cb) = host.comp_blur {
                cb.set_visible(false);
            }
            host.comp_blur = None;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_results_do_not_change_what_enter_runs() {
        let file = |n: usize| {
            SearchResult::File(FileHit {
                name: format!("{n}"),
                path: format!("C:\\{n}"),
                is_dir: false,
            })
        };
        let chosen = SearchResult::SystemCmd(SpotSystemCmd::Settings);
        // Files came in above it.
        let mut list = vec![
            file(1),
            file(2),
            chosen.clone(),
            SearchResult::Web("a".into()),
        ];
        let at = keep_selected(chosen.clone(), 0, &mut list);
        assert!(at == 2 && list.len() == 4);
        // They filled the list and pushed it out.
        let mut list: Vec<_> = (0..MAX_RESULTS).map(file).collect();
        for before in [1, MAX_RESULTS + 5] {
            let at = keep_selected(chosen.clone(), before, &mut list);
            assert!(list[at].is_same(&chosen));
            assert_eq!(list.len(), MAX_RESULTS);
            list.retain(|r| !r.is_same(&chosen));
        }
        // The same name in another folder is another file.
        assert!(!file(1).is_same(&file(2)));
    }

    #[test]
    fn restart_is_not_found_by_the_middle_of_a_word() {
        let restart = |q: &str| SpotSystemCmd::Restart.score(UiLang::En, q);
        assert_eq!(restart("start"), None);
        assert_eq!(restart("boot"), None);
        assert!(restart("rest").is_some());
        assert!(restart("перезаг").is_some());
        // An app whose name starts with the query goes above a command that does too.
        assert!(fuzzy_app_score("Restaurant", "rest") > restart("rest"));
        assert!(SpotSystemCmd::Restart.needs_confirm() && SpotSystemCmd::Sleep.needs_confirm());
    }

    #[test]
    fn word_start_matching_handles_phrases_and_unspaced_scripts() {
        assert!(matches_at_word_start(
            "export glassshell backup",
            "glassshell b"
        ));
        assert!(!matches_at_word_start("restart", "start"));
        assert!(matches_at_word_start("重新启动", "启动"));
    }

    #[test]
    fn file_names_and_versions_are_not_urls() {
        for q in [
            "readme.txt",
            "node.js",
            "v1.1",
            "main.rs",
            "a..b",
            "3.14",
            "e.g.",
        ] {
            assert!(!looks_like_url(q), "{q}");
        }
        for q in [
            "github.com",
            "https://x",
            "192.168.1.1",
            "192.168.1.1:8080/admin",
            "docs.rs/windows",
            "пример.рф",
        ] {
            assert!(looks_like_url(q), "{q}");
        }
    }

    #[test]
    fn spotlight_clipboard_pause_5m_toggle_and_age_formatting() {
        assert_eq!(toggle_clipboard_pause_5m(1_000, false), Some(1_300));
        assert_eq!(toggle_clipboard_pause_5m(1_000, true), None);
        assert_eq!(format_clip_age(0, 1_000), "now");
        assert_eq!(format_clip_age(970, 1_000), "now");
        assert_eq!(format_clip_age(940, 1_000), "1m");
        assert_eq!(format_clip_age(760, 1_000), "4m");
        assert_eq!(format_clip_age(10_000 - 3_600, 10_000), "1h");
    }
}
