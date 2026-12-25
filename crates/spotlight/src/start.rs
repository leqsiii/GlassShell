//! The GlassShell Start menu: pinned and recent items, all apps, power, and a search over apps,
//! settings and files that behaves like the Windows one (results on the left, actions on the right).

use crate::calc::{eval_math_expression, format_calc_number};
use crate::overlay::{
    fuzzy_app_score, looks_like_url, url_encode_query, SpotIconJob, SpotIconJobKind,
    SpotIconWorker, SpotRawIcon, WM_APP_SPOT_ICON_READY,
};
use glass_core::logging::log_msg;
use glass_core::{LogLevel, Spring, SurfaceRole, ThemeConfig, UiLang, R_POPOVER};
use glass_gfx::motion::{
    bezier_enter, CARD_ENTER_SLIDE_DIP, POPOVER_ENTER_SCALE, REDUCED_MOTION_FADE_MS, SCROLL_BOUNCE,
    STAGGER_MS,
};
use glass_gfx::{
    draw_glass_surface, draw_search_field, draw_specular_rim, draw_tile_plate, draw_vec_gear,
    draw_vec_search, force_foreground_window, monitor_from_cursor, os_backdrop_tier,
    show_glass_popover_themed_rtl, ActiveModalGuard, ControlState, DesignTokens, FontWeight,
    GfxSurface, GlassBackdropWindow, GlassSurfaceLevel, HoverFade, IconBitmap, OsBackdropTier,
    PopoverAnchor, PopoverEntry, RoundedBlurBackdrop, TextAlign, HAIRLINE_DARK, HAIRLINE_LIGHT,
};
use glass_win_shell::file_search::{
    list_settings_tasks, open_settings_task, parent_folder, FileHit, FolderScan, SearchIndex,
    SettingsTask,
};
use glass_win_shell::user_profile::{quick_links, user_picture};
use glass_win_shell::{
    get_cached_installed_apps_with_rev, is_installed_apps_cache_fresh, launch_app,
    launch_app_as_admin, list_recent_items, open_file_location, request_apps_scan_notify,
    ComApartmentGuard, InstalledApp, RecentItem,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_APPS, VK_BACK, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, IsWindow, LoadCursorW,
    PostMessageW, RegisterClassExW, SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW,
    SWP_SHOWWINDOW, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONUP, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_START_DATA: u32 = WM_APP + 63;
const WM_APP_START_APPS: u32 = WM_APP + 64;

// Layout in DIPs.
/// Search and results on the left, the user's column on the right.
const MAIN_W: f32 = 520.0;
const SIDE_W: f32 = 200.0;
const WIDTH: f32 = MAIN_W + SIDE_W;
const HEIGHT: f32 = 680.0;
/// Below this the whole panel is scaled down.
const MIN_HEIGHT: f32 = 560.0;
const PAD: f32 = 16.0;
const SEARCH_H: f32 = 40.0;
const HEADER_Y: f32 = PAD + SEARCH_H + 12.0;
const HEADER_H: f32 = 24.0;
const BODY_Y: f32 = HEADER_Y + HEADER_H + 8.0;
const AVATAR: f32 = 72.0;
const LINKS_Y: f32 = 136.0;
const LINK_H: f32 = 34.0;
const POWER_H: f32 = 34.0;
const COLS: usize = 5;
const PIN_ROWS: usize = 3;
const CELL_H: f32 = 86.0;
const ROW_H: f32 = 40.0;
const RECENT_ROW_H: f32 = 44.0;
const LIST_W: f32 = 270.0;
/// The tile radius of the Power menu.
const R_ITEM: f32 = R_POPOVER - 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartOutcome {
    None,
    OpenSettings,
}

pub struct StartResult {
    pub outcome: StartOutcome,
    /// Set when the user pinned or unpinned something.
    pub updated_pins: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Home,
    AllApps,
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Pinned,
    Recent,
    AllApps,
    Calc,
    Apps,
    Settings,
    Files,
    Web,
}

#[derive(Debug, Clone)]
enum Entry {
    App(InstalledApp),
    Recent(RecentItem),
    Task(SettingsTask),
    File(FileHit),
    Calc(String),
    Web(String),
}

impl Entry {
    fn name(&self, lang: UiLang) -> String {
        match self {
            Self::App(a) => a.name.clone(),
            Self::Recent(r) => r.name.clone(),
            Self::Task(t) => t.name.clone(),
            Self::File(f) => f.name.clone(),
            Self::Calc(v) => v.clone(),
            Self::Web(q) => format!("{} \"{q}\"", lang.t("spot.search_web_prefix")),
        }
    }

    fn icon_source(&self) -> Option<(String, Option<String>)> {
        match self {
            Self::App(a) => Some((a.launch_path.clone(), a.icon_path.clone())),
            Self::Recent(r) => Some((r.path.clone(), None)),
            Self::File(f) => Some((f.path.clone(), None)),
            Self::Task(_) | Self::Calc(_) | Self::Web(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Open,
    Admin,
    Location,
    Pin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Entry(usize),
    Button(Action),
    /// "All apps" on the home view, "Back" on the list of all apps.
    ViewToggle,
    /// The cross in the search field.
    Clear,
    /// A row of the side column.
    Link(usize),
    Power,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Link {
    Shell(SettingsTask),
    WindowsSettings,
    GlassShell,
}

/// What to do once the window is gone, so nothing runs while its state is borrowed.
#[derive(Debug, Clone)]
enum Pending {
    Run(Entry, Action),
    Link(Link),
}

/// Shows the shell's Power menu at a screen point; true when an action was chosen.
pub type PowerMenuFn = fn(Option<i32>, Option<i32>, UiLang, &ThemeConfig) -> bool;

#[derive(Default)]
struct Inbox {
    links: Option<Vec<SettingsTask>>,
    picture: Option<(u32, u32, Vec<u8>)>,
    recent: Option<Vec<RecentItem>>,
    tasks: Option<Vec<SettingsTask>>,
    files: Option<(String, Vec<FileHit>)>,
    /// Windows Search doesn't answer, so only the user's own folders are searched.
    index_off: bool,
}

/// Loads recent items and settings tasks, then answers file queries, newest query only.
fn start_search_worker(hwnd: isize, inbox: Arc<Mutex<Inbox>>) -> Sender<String> {
    let (tx, rx) = mpsc::channel::<String>();
    let notify = move || unsafe {
        // Fails only when the menu has already closed, and then nobody needs the data.
        let _ = PostMessageW(
            HWND(hwnd as *mut _),
            WM_APP_START_DATA,
            WPARAM(0),
            LPARAM(0),
        );
    };
    let spawned = thread::Builder::new()
        .name("glass-start-search".into())
        .spawn(move || {
            // Declared first so COM outlives the index connection.
            let _com = ComApartmentGuard::init_sta().ok();
            if let Ok(mut i) = inbox.lock() {
                i.links = Some(quick_links());
                i.picture = user_picture();
            }
            notify();
            if let Ok(mut i) = inbox.lock() {
                i.recent = Some(list_recent_items(16));
            }
            notify();
            if let Ok(mut i) = inbox.lock() {
                i.tasks = Some(list_settings_tasks());
            }
            notify();
            let index = SearchIndex::open();
            if index.is_none() {
                if let Ok(mut i) = inbox.lock() {
                    i.index_off = true;
                }
                notify();
            }
            let mut scan: Option<FolderScan> = None;
            while let Ok(mut query) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    query = newer;
                }
                let hits = match index {
                    Some(ref index) => index.search(&query, 8),
                    None => scan
                        .get_or_insert_with(FolderScan::of_user_folders)
                        .search(&query, 8),
                };
                if let Ok(mut i) = inbox.lock() {
                    i.files = Some((query, hits));
                }
                notify();
            }
        });
    if let Err(e) = spawned {
        log_msg(
            LogLevel::Error,
            "start",
            &format!("Cannot start the search thread: {e}"),
        );
    }
    tx
}

struct StartState {
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    tokens: DesignTokens,
    /// Menus opened from here use the same theme as the panel.
    theme: ThemeConfig,
    show_power: PowerMenuFn,
    lang: UiLang,
    dpi: f32,
    height: f32,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,

    view: View,
    query: String,
    apps: Vec<InstalledApp>,
    apps_rev: u64,
    pins: Vec<String>,
    pins_changed: bool,
    fallback_pins: Vec<String>,
    recent: Vec<RecentItem>,
    recent_loaded: bool,
    index_off: bool,
    tasks: Vec<SettingsTask>,
    links: Vec<SettingsTask>,
    picture: Option<IconBitmap>,
    /// Keyboard focus in the side column, entered with Tab.
    side_focus: Option<usize>,
    files: Vec<FileHit>,
    entries: Vec<(Section, Entry)>,
    selected: usize,
    scroll: f32,
    hover: Option<Target>,
    hits: Vec<(D2D_RECT_F, Target)>,

    icons: HashMap<String, Option<IconBitmap>>,
    in_flight: HashSet<String>,
    icon_worker: Option<SpotIconWorker>,
    search_tx: Sender<String>,
    inbox: Arc<Mutex<Inbox>>,
    alive: Arc<AtomicBool>,

    open_spring: Spring,
    /// Opacity of the whole panel when Windows asks for reduced motion.
    fade: f32,
    /// 0 when a view has just been switched to, 1 once it has arrived.
    view_spring: Spring,
    view_from: (f32, f32),
    /// The keyboard's highlight, which glides between items: x, y, width, height.
    pill: [Spring; 4],
    /// The next highlight was chosen with a key, so it is there at once.
    pill_at_once: bool,
    pill_alpha: Spring,
    /// The mouse's highlight. It lights up in place, because a gliding one trails a fast pointer.
    glow: HoverFade<Target>,
    /// What is focused was pointed at, not reached with the keys.
    by_pointer: bool,
    /// Home and the app list show no highlight until the mouse or the arrows ask for one.
    focus_visible: bool,
    pressed: Option<Target>,
    press: Spring,
    scroll_spring: Spring,
    closing: bool,
    closed: bool,
    animating: bool,
    last_frame: Instant,
    /// What a gliding highlight leaves as it is, see [`PanelLayers`].
    layers: Option<PanelLayers>,
    applied_pose: Option<(f32, f32, f32)>,
    activated: bool,
    opened_at: Instant,
    prev_fg: HWND,
    pending: Option<Pending>,
    outcome: StartOutcome,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

fn shifted(r: D2D_RECT_F, dy: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        top: r.top + dy,
        bottom: r.bottom + dy,
        ..r
    }
}

fn contains(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// The panel as two pictures, one below the highlight and one above it. While only the highlight
/// moves, a frame is these two and the highlight, so it fits into one refresh of a 240 Hz screen.
struct PanelLayers {
    below: glass_gfx::FrameSnapshot,
    above: glass_gfx::FrameSnapshot,
    look: HoverLook,
}

/// What the pointer changes besides the highlight: the focus ring of the search field and the
/// button under the pointer.
type HoverLook = (bool, Option<Target>);

impl StartState {
    fn hover_look(&self) -> HoverLook {
        let lit = self
            .hover
            .filter(|t| !matches!(t, Target::Entry(_) | Target::Link(_)));
        (self.side_focus.is_none(), lit)
    }

    fn footer_top(&self) -> f32 {
        self.height - PAD
    }

    fn links(&self) -> Vec<Link> {
        let mut out: Vec<Link> = self.links.iter().cloned().map(Link::Shell).collect();
        out.push(Link::WindowsSettings);
        out.push(Link::GlassShell);
        out
    }

    fn activate_link(&mut self, index: usize) {
        match self.links().get(index) {
            Some(Link::GlassShell) => self.outcome = StartOutcome::OpenSettings,
            Some(link) => self.pending = Some(Pending::Link(link.clone())),
            None => return,
        }
        self.request_close();
    }

    fn pinned_apps(&self) -> Vec<InstalledApp> {
        let paths = if self.pins.is_empty() {
            &self.fallback_pins
        } else {
            &self.pins
        };
        let mut found: Vec<InstalledApp> = paths
            .iter()
            .filter_map(|p| {
                self.apps
                    .iter()
                    .find(|a| a.launch_path.eq_ignore_ascii_case(p))
                    .cloned()
            })
            .collect();
        if found.is_empty() {
            found = self.apps.clone();
        }
        found.truncate(COLS * PIN_ROWS);
        found
    }

    fn is_pinned(&self, path: &str) -> bool {
        self.pins.iter().any(|p| p.eq_ignore_ascii_case(path))
    }

    fn rebuild(&mut self) {
        self.entries.clear();
        match self.view {
            View::Home => {
                let pinned = self.pinned_apps();
                self.entries
                    .extend(pinned.into_iter().map(|a| (Section::Pinned, Entry::App(a))));
                self.entries.extend(
                    self.recent
                        .iter()
                        .map(|r| (Section::Recent, Entry::Recent(r.clone()))),
                );
            }
            View::AllApps => {
                let mut apps = self.apps.clone();
                apps.sort_by_key(|a| a.name.to_lowercase());
                self.entries
                    .extend(apps.into_iter().map(|a| (Section::AllApps, Entry::App(a))));
            }
            View::Search => self.rebuild_search(),
        }
        // Drop what would fall below the footer; the list of all apps scrolls instead.
        if self.view != View::AllApps {
            let keep = (0..self.entries.len())
                .take_while(|&i| {
                    self.entry_rect(i)
                        .is_some_and(|r| r.bottom <= self.footer_top())
                })
                .count();
            self.entries.truncate(keep);
        }
        self.selected = self.selected.min(self.entries.len().saturating_sub(1));
        self.request_icons();
    }

    fn rebuild_search(&mut self) {
        let q = self.query.trim().to_string();
        let ql = q.to_lowercase();
        if let Some(value) = eval_math_expression(&q) {
            self.entries.push((
                Section::Calc,
                Entry::Calc(format!("= {}", format_calc_number(value))),
            ));
        }
        let mut apps: Vec<(i32, &InstalledApp)> = self
            .apps
            .iter()
            .filter_map(|a| fuzzy_app_score(&a.name, &ql).map(|s| (s, a)))
            .collect();
        apps.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        self.entries.extend(
            apps.into_iter()
                .take(5)
                .map(|(_, a)| (Section::Apps, Entry::App(a.clone()))),
        );
        let words: Vec<&str> = ql.split_whitespace().collect();
        self.entries.extend(
            self.tasks
                .iter()
                .filter(|t| {
                    let name = t.name.to_lowercase();
                    words.iter().all(|w| name.contains(w))
                })
                .take(4)
                .map(|t| (Section::Settings, Entry::Task(t.clone()))),
        );
        self.entries.extend(
            self.files
                .iter()
                .take(5)
                .map(|f| (Section::Files, Entry::File(f.clone()))),
        );
        // The web entry always stays on screen: make room for it.
        while self
            .entries
            .len()
            .checked_sub(1)
            .and_then(|i| self.entry_rect(i))
            .is_some_and(|r| r.bottom + HEADER_H * 2.0 + ROW_H > self.footer_top())
        {
            self.entries.pop();
        }
        self.entries.push((Section::Web, Entry::Web(q)));
    }

    fn query_changed(&mut self) {
        let q = self.query.trim().to_string();
        self.set_view(if q.is_empty() {
            View::Home
        } else {
            View::Search
        });
        self.selected = 0;
        self.side_focus = None;
        // Old hits would describe the previous query until the worker answers.
        self.files.retain(|f| {
            let name = f.name.to_lowercase();
            q.to_lowercase()
                .split_whitespace()
                .all(|w| name.contains(w))
        });
        if !q.is_empty() && self.search_tx.send(q).is_err() {
            log_msg(LogLevel::Warn, "start", "The search thread has stopped");
        }
        self.rebuild();
    }

    /// Left-to-right layout; `mirror` flips it for right-to-left languages.
    fn entry_rect(&self, i: usize) -> Option<D2D_RECT_F> {
        let (section, _) = self.entries.get(i)?;
        let full_w = MAIN_W - PAD * 2.0;
        Some(match section {
            Section::Pinned => {
                let cw = full_w / COLS as f32;
                rect(
                    PAD + (i % COLS) as f32 * cw,
                    BODY_Y + (i / COLS) as f32 * CELL_H,
                    cw,
                    CELL_H,
                )
            }
            Section::Recent => {
                let pinned = self.entries[..i]
                    .iter()
                    .filter(|(s, _)| *s == Section::Pinned)
                    .count();
                let n = i - pinned;
                let top = BODY_Y + pinned.div_ceil(COLS) as f32 * CELL_H + HEADER_H + 12.0;
                let cw = full_w / 2.0;
                rect(
                    PAD + (n % 2) as f32 * cw,
                    top + (n / 2) as f32 * RECENT_ROW_H,
                    cw,
                    RECENT_ROW_H,
                )
            }
            Section::AllApps => rect(PAD, BODY_Y + i as f32 * ROW_H - self.scroll, full_w, ROW_H),
            _ => {
                let headers = 1 + self.entries[..=i]
                    .windows(2)
                    .filter(|w| w[0].0 != w[1].0)
                    .count();
                rect(
                    PAD,
                    HEADER_Y + headers as f32 * HEADER_H + i as f32 * ROW_H,
                    LIST_W,
                    ROW_H,
                )
            }
        })
    }

    fn mirror(&self, r: D2D_RECT_F) -> D2D_RECT_F {
        if self.lang.is_rtl() {
            D2D_RECT_F {
                left: WIDTH - r.right,
                right: WIDTH - r.left,
                ..r
            }
        } else {
            r
        }
    }

    fn actions_for(&self, entry: &Entry) -> Vec<(Action, &'static str)> {
        let lang = self.lang;
        let mut out = vec![(Action::Open, lang.t("common.open_verb"))];
        match entry {
            Entry::App(a) => {
                out.push((Action::Admin, lang.t("lp.run_admin")));
                out.push((Action::Location, lang.t("lp.open_location")));
                out.push((
                    Action::Pin,
                    lang.t(if self.is_pinned(&a.launch_path) {
                        "start.unpin"
                    } else {
                        "start.pin"
                    }),
                ));
            }
            Entry::File(_) => out.push((Action::Location, lang.t("lp.open_location"))),
            Entry::Recent(_) | Entry::Task(_) | Entry::Calc(_) | Entry::Web(_) => {}
        }
        out
    }

    fn activate(&mut self, index: usize, action: Action) {
        let Some((_, entry)) = self.entries.get(index).cloned() else {
            return;
        };
        if action == Action::Pin {
            if let Entry::App(a) = entry {
                if self.is_pinned(&a.launch_path) {
                    self.pins
                        .retain(|p| !p.eq_ignore_ascii_case(&a.launch_path));
                } else {
                    // The first pin keeps what was on screen.
                    if self.pins.is_empty() {
                        self.pins = self.fallback_pins.clone();
                    }
                    self.pins.push(a.launch_path);
                }
                self.pins_changed = true;
                self.rebuild();
            }
            return;
        }
        self.pending = Some(Pending::Run(entry, action));
        self.request_close();
    }

    fn request_icons(&mut self) {
        let wanted: Vec<(String, Option<String>)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                self.entry_rect(*i)
                    .is_some_and(|r| r.bottom >= BODY_Y - ROW_H && r.top <= self.footer_top())
            })
            .filter_map(|(_, (_, e))| e.icon_source())
            .chain(self.links.iter().map(|l| (l.id.clone(), None)))
            .filter(|(key, _)| !self.icons.contains_key(key) && !self.in_flight.contains(key))
            .collect();
        if wanted.is_empty() {
            return;
        }
        let worker = self.icon_worker.get_or_insert_with(|| {
            SpotIconWorker::start(self.hwnd.0 as isize, Arc::clone(&self.alive))
        });
        for (key, icon_path) in wanted {
            let job = SpotIconJob {
                key: key.clone(),
                kind: SpotIconJobKind::App {
                    launch_path: key.clone(),
                    icon_path,
                },
            };
            if worker.tx.send(job).is_ok() {
                self.in_flight.insert(key);
            }
        }
    }

    fn drain_icons(&mut self) {
        let Some(ref worker) = self.icon_worker else {
            return;
        };
        let batch: Vec<(String, SpotRawIcon)> = worker
            .ready
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        for (key, raw) in batch {
            self.in_flight.remove(&key);
            let bitmap = raw.and_then(|(w, h, px)| self.surface.create_icon_bitmap(w, h, &px).ok());
            self.icons.insert(key, bitmap);
        }
    }

    fn drain_inbox(&mut self) {
        let Ok((index_off, recent, tasks, files, links, picture)) =
            self.inbox.lock().map(|mut i| {
                (
                    i.index_off,
                    i.recent.take(),
                    i.tasks.take(),
                    i.files.take(),
                    i.links.take(),
                    i.picture.take(),
                )
            })
        else {
            return;
        };
        self.index_off = index_off;
        if let Some(r) = recent {
            self.recent_loaded = true;
            self.recent = r;
        }
        if let Some(t) = tasks {
            self.tasks = t;
        }
        if let Some(links) = links {
            self.links = links;
        }
        if let Some((w, h, px)) = picture {
            self.picture = self
                .surface
                .create_icon_bitmap(w, h, &px)
                .map_err(|e| log_msg(LogLevel::Warn, "start", &format!("No avatar: {e}")))
                .ok();
        }
        if let Some((query, hits)) = files {
            if query == self.query.trim() {
                self.files = hits;
            }
        }
        self.rebuild();
    }

    fn scroll_by(&mut self, delta: f32) {
        if self.view != View::AllApps {
            return;
        }
        let content = self.entries.len() as f32 * ROW_H;
        let max = (content - (self.footer_top() - BODY_Y)).max(0.0);
        let wanted = self.scroll_spring.target + delta;
        self.scroll_spring.set_target(wanted.clamp(0.0, max));
        if !self.tokens.motion.enabled {
            self.scroll_spring.snap(self.scroll_spring.target);
            self.scroll = self.scroll_spring.value;
            self.request_icons();
        } else {
            // Pushing past an end gives a short elastic bounce.
            self.scroll_spring
                .impulse((wanted - self.scroll_spring.target) * SCROLL_BOUNCE);
        }
    }

    fn move_selection(&mut self, vk: u16) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        // The first arrow press only shows where the selection is.
        if !std::mem::replace(&mut self.focus_visible, true) && self.view != View::Search {
            return;
        }
        let horizontal = vk == VK_LEFT.0 || vk == VK_RIGHT.0;
        let forward = if self.lang.is_rtl() && horizontal {
            vk == VK_LEFT.0
        } else {
            vk == VK_RIGHT.0 || vk == VK_DOWN.0
        };
        let step = match (self.view, horizontal) {
            (View::Home, false) => match self.entries[self.selected].0 {
                Section::Pinned => COLS,
                _ => 2,
            },
            (_, true) if self.view != View::Home => return,
            _ => 1,
        };
        self.selected = if forward {
            (self.selected + step).min(len - 1)
        } else {
            self.selected.saturating_sub(step)
        };
        if self.view == View::AllApps {
            if let Some(r) = self.entry_rect(self.selected) {
                // Measured against where the list is heading, not where it is mid-scroll.
                let shift = self.scroll - self.scroll_spring.target;
                if r.top + shift < BODY_Y {
                    self.scroll_by(r.top + shift - BODY_Y);
                } else if r.bottom + shift > self.footer_top() {
                    self.scroll_by(r.bottom + shift - self.footer_top());
                }
            }
        }
    }

    fn request_close(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        if self.tokens.motion.enabled || self.tokens.motion.reduced_motion {
            self.open_spring.config = self.tokens.motion.popover_preset(false);
            self.open_spring.set_target(0.0);
            self.kick();
        } else {
            self.closed = true;
        }
    }

    /// Wakes the frame loop; an idle menu draws nothing.
    fn kick(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
            self.animating = true;
        }
    }

    /// Scale, downward offset (DIPs) and opacity of the panel at this instant.
    fn pose(&self) -> (f32, f32, f32) {
        if self.tokens.motion.reduced_motion {
            return (1.0, 0.0, self.fade);
        }
        let p = self.open_spring.value;
        (
            POPOVER_ENTER_SCALE + (1.0 - POPOVER_ENTER_SCALE) * p,
            (1.0 - p) * CARD_ENTER_SLIDE_DIP,
            // Opacity arrives ahead of the movement, so the panel is solid while it settles.
            (p * 1.6).clamp(0.0, 1.0),
        )
    }

    /// Moves content and glass together, growing out of the bottom edge next to the Dock.
    fn apply_pose(&mut self) {
        let pose = self.pose();
        if self.applied_pose == Some(pose) {
            return;
        }
        let (scale, offset, opacity) = pose;
        let k = self.dpi / 96.0;
        let (w, h) = (self.w_px as f32, self.height * k);
        let offset_px = offset * k;
        // Only a pose that reached the window is remembered, so a failed one is tried again.
        self.applied_pose = match self.surface.set_visual_transform_and_opacity(
            scale,
            scale,
            w * 0.5,
            h,
            0.0,
            offset_px,
            opacity,
        ) {
            Ok(()) => Some(pose),
            Err(e) => {
                log_msg(LogLevel::Warn, "start", &format!("Cannot animate: {e}"));
                None
            }
        };
        let (x0, y0) = (w * (1.0 - scale) * 0.5, h * (1.0 - scale) + offset_px);
        let radius = R_POPOVER * k * scale;
        if let Some(ref mut cb) = self.comp_blur {
            if self.tokens.effects.blur_enabled {
                if self.tokens.dark {
                    cb.set_dark(true);
                } else {
                    cb.set_window_dark(false);
                }
                cb.update_pill_opacity(x0, y0, w * scale, h * scale, radius.round(), opacity);
            } else {
                cb.set_visible(false);
            }
        }
        if let Some(ref bd) = self.backdrop {
            // This glass can't fade, so it comes and goes while the content is mostly there.
            if opacity < 0.4 {
                bd.hide();
            } else {
                bd.sync_rounded(
                    self.hwnd,
                    self.x_px + x0.round() as i32,
                    self.y_px + y0.round() as i32,
                    (w * scale).round() as i32,
                    (h * scale).round() as i32,
                    radius.round() as i32,
                );
            }
        }
    }

    fn show(&mut self) {
        // Posed while still hidden, so the first visible frame is the start of the motion.
        self.apply_pose();
        if let Err(e) = unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.x_px,
                self.y_px,
                self.w_px,
                self.h_px,
                SWP_SHOWWINDOW,
            )
        } {
            log_msg(LogLevel::Warn, "start", &format!("Cannot show: {e}"));
        }
        // The backdrop window has to be put behind the panel again now that it is on the screen.
        self.applied_pose = None;
    }

    /// Entrance of one row of the home view: a short cascade from top to bottom.
    fn reveal(&self, row: usize) -> (f32, f32) {
        if !self.tokens.motion.enabled || self.closing {
            return (0.0, 1.0);
        }
        let ms = self.opened_at.elapsed().as_secs_f32() * 1000.0 - row as f32 * STAGGER_MS;
        let e = bezier_enter((ms / self.tokens.motion.emphasized_ms.max(1.0)).clamp(0.0, 1.0));
        ((1.0 - e) * CARD_ENTER_SLIDE_DIP, e)
    }

    fn cascading(&self) -> bool {
        self.tokens.motion.enabled
            && self.opened_at.elapsed().as_secs_f32() * 1000.0
                < self.tokens.motion.emphasized_ms + STAGGER_MS * 10.0
    }

    fn set_view(&mut self, view: View) {
        if view == self.view {
            return;
        }
        // The list of all apps is "further in": it comes from the side the button points to.
        let side = if self.lang.is_rtl() {
            -CARD_ENTER_SLIDE_DIP
        } else {
            CARD_ENTER_SLIDE_DIP
        };
        self.view_from = match (self.view, view) {
            (_, View::AllApps) => (side * 2.0, 0.0),
            (View::AllApps, _) => (-side * 2.0, 0.0),
            _ => (0.0, CARD_ENTER_SLIDE_DIP),
        };
        self.view = view;
        self.view_spring.snap(0.0);
        self.view_spring.set_target(1.0);
        self.selected = 0;
        self.side_focus = None;
        self.focus_visible = false;
        self.pill_alpha.snap(0.0);
        self.glow = HoverFade::default();
        self.scroll = 0.0;
        self.scroll_spring.snap(0.0);
    }

    fn link_rect(&self, i: usize) -> D2D_RECT_F {
        self.mirror(rect(
            MAIN_W + 8.0,
            LINKS_Y + i as f32 * LINK_H,
            SIDE_W - 16.0,
            LINK_H,
        ))
    }

    /// Aims the highlight at what is focused; it keeps its velocity when retargeted mid-flight.
    /// Its vertical position is kept in list coordinates so scrolling carries it along.
    fn sync_pill(&mut self) {
        let by_key = std::mem::take(&mut self.pill_at_once);
        let pointed = self.pointed();
        self.glow.follow(pointed, &self.tokens.motion);
        let target = match self.side_focus {
            _ if pointed.is_some() => None,
            Some(i) => Some((self.link_rect(i), 0.0)),
            None if self.focus_visible || self.view == View::Search => self
                .entry_rect(self.selected)
                .map(|r| (self.mirror(r), self.scroll)),
            None => None,
        };
        match target {
            Some((r, scroll)) => {
                let to = [r.left, r.top + scroll, r.right - r.left, r.bottom - r.top];
                let jump = by_key || self.pill_alpha.value < 0.05 || !self.tokens.motion.enabled;
                for (spring, value) in self.pill.iter_mut().zip(to) {
                    if jump {
                        spring.snap(value);
                    } else {
                        spring.set_target(value);
                    }
                }
                self.pill_alpha.set_target(1.0);
                if by_key {
                    self.pill_alpha.snap(1.0);
                }
            }
            None => self.pill_alpha.set_target(0.0),
        }
        if !self.tokens.motion.enabled {
            self.pill_alpha.snap(self.pill_alpha.target);
            self.view_spring.snap(1.0);
            self.press.snap(1.0);
        }
    }

    /// The item the mouse highlights. In the results the highlight stays on the selection.
    fn pointed(&self) -> Option<Target> {
        if !self.by_pointer {
            return None;
        }
        match self.side_focus {
            Some(i) => Some(Target::Link(i)),
            None => (self.focus_visible && self.view != View::Search)
                .then_some(Target::Entry(self.selected)),
        }
    }

    fn draw_glow(&self) {
        let links = (0..self.links().len()).map(|i| (Target::Link(i), Some(self.link_rect(i))));
        for (target, r) in links {
            self.draw_glow_at(target, r);
        }
        if self.view == View::Search {
            return;
        }
        let in_list = self.view == View::AllApps;
        if in_list {
            let clip = rect(0.0, BODY_Y, WIDTH, self.footer_top() - BODY_Y);
            unsafe {
                self.surface
                    .d2d_ctx
                    .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
        }
        for i in 0..self.entries.len() {
            let r = self.entry_rect(i).map(|r| self.mirror(r));
            self.draw_glow_at(Target::Entry(i), r);
        }
        if in_list {
            unsafe {
                self.surface.d2d_ctx.PopAxisAlignedClip();
            }
        }
    }

    fn draw_glow_at(&self, target: Target, r: Option<D2D_RECT_F>) {
        let level = self.glow.level(target);
        if let Some(r) = r.filter(|_| level > 0.0) {
            self.wash(self.pressed_rect(target, r), level);
        }
    }

    fn draw_pill(&self) {
        self.draw_glow();
        let alpha = self.pill_alpha.value.clamp(0.0, 1.0);
        if alpha <= 0.01 {
            return;
        }
        let [x, y, w, h] = [0, 1, 2, 3].map(|i| self.pill[i].value);
        let in_list = self.view == View::AllApps && self.side_focus.is_none();
        let top = if in_list { y - self.scroll } else { y };
        let r = self.pressed_rect(
            self.side_focus
                .map_or(Target::Entry(self.selected), Target::Link),
            rect(x, top, w, h),
        );
        if in_list {
            let clip = rect(0.0, BODY_Y, WIDTH, self.footer_top() - BODY_Y);
            unsafe {
                self.surface
                    .d2d_ctx
                    .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            self.wash(r, alpha);
            unsafe {
                self.surface.d2d_ctx.PopAxisAlignedClip();
            }
        } else {
            self.wash(r, alpha);
        }
    }

    /// Hover and selection.
    fn wash(&self, r: D2D_RECT_F, fade: f32) {
        draw_tile_plate(&self.surface, r, R_ITEM, &self.tokens, 1.0, fade);
    }

    /// A resting chip, pane or icon well.
    fn chip(&self, r: D2D_RECT_F, radius: f32) {
        draw_tile_plate(&self.surface, r, radius, &self.tokens, 0.0, 1.0);
    }

    /// `r` shrunk about its centre while `target` is held down or springing back.
    fn pressed_rect(&self, target: Target, r: D2D_RECT_F) -> D2D_RECT_F {
        if self.pressed != Some(target) {
            return r;
        }
        let k = (1.0 - self.press.value) * 0.5;
        let (dx, dy) = ((r.right - r.left) * k, (r.bottom - r.top) * k);
        D2D_RECT_F {
            left: r.left + dx,
            top: r.top + dy,
            right: r.right - dx,
            bottom: r.bottom - dy,
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;
        let motion = self.tokens.motion;

        let mut opening = false;
        if motion.reduced_motion {
            let to = if self.closing { 0.0 } else { 1.0 };
            (self.fade, opening) = glass_gfx::MotionTokens {
                enabled: true,
                ..motion
            }
            .approach(self.fade, to, dt, REDUCED_MOTION_FADE_MS);
            if self.closing && self.fade <= 0.02 {
                self.closed = true;
            }
        } else {
            opening |= motion.step_spring(&mut self.open_spring, dt);
            if self.closing && self.open_spring.value <= 0.02 {
                self.closed = true;
            }
        }
        if self.closed {
            self.animating = false;
            return;
        }

        let mut content = self.cascading();
        content |= motion.step_spring(&mut self.view_spring, dt);
        content |= motion.step_spring(&mut self.press, dt);
        if motion.step_spring(&mut self.scroll_spring, dt)
            || self.scroll != self.scroll_spring.value
        {
            self.scroll = self.scroll_spring.value;
            self.request_icons();
            content = true;
        }
        // In the results a passing pointer also marks rows, so they are always painted whole.
        let only_highlight = !content && self.view != View::Search;
        content |= self.glow.is_moving();
        content |= motion.step_spring(&mut self.pill_alpha, dt);
        for spring in &mut self.pill {
            content |= motion.step_spring(spring, dt);
        }

        // Also on the step that settles a spring: that position still has to be drawn.
        if only_highlight {
            self.render_highlight();
        } else {
            self.render();
        }
        self.apply_pose();
        self.animating = opening || content;
    }

    fn text(
        &self,
        text: &str,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        r: D2D_RECT_F,
        color: D2D1_COLOR_F,
    ) {
        self.surface
            .draw_tabular_line(text, size, weight, align, self.lang.is_rtl(), r, color);
    }

    fn fill(&self, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
        if let Ok(brush) = self.surface.get_or_create_brush(color) {
            let rounded = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                self.surface.d2d_ctx.FillRoundedRectangle(&rounded, &brush);
            }
        }
    }

    fn rule(&self, y: f32, x0: f32, x1: f32) {
        let color = if self.tokens.dark {
            HAIRLINE_DARK
        } else {
            HAIRLINE_LIGHT
        };
        if let Ok(brush) = self.surface.get_or_create_brush(color) {
            unsafe {
                self.surface.d2d_ctx.DrawLine(
                    D2D_POINT_2F { x: x0, y },
                    D2D_POINT_2F { x: x1, y },
                    &brush,
                    1.0,
                    None,
                );
            }
        }
    }

    fn icon(&self, entry: &Entry, r: D2D_RECT_F) {
        let bitmap = entry
            .icon_source()
            .and_then(|(key, _)| self.icons.get(&key))
            .and_then(Option::as_ref);
        if let Some(bmp) = bitmap {
            self.bitmap(bmp, r);
            return;
        }
        let (cx, cy) = ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
        let size = (r.right - r.left) * 0.7;
        let drawn = match entry {
            Entry::Task(_) => draw_vec_gear(&self.surface, cx, cy, size, self.tokens.muted),
            Entry::Web(_) | Entry::Calc(_) => {
                draw_vec_search(&self.surface, cx, cy, size, self.tokens.muted)
            }
            // Still loading, or Windows has no icon for it.
            _ => {
                self.chip(r, R_ITEM);
                Ok(())
            }
        };
        if let Err(e) = drawn {
            log_msg(
                LogLevel::Warn,
                "start",
                &format!("Cannot draw a glyph: {e}"),
            );
        }
    }

    fn section_title(&self, section: Section) -> &'static str {
        self.lang.t(match section {
            Section::Pinned => "start.pinned",
            Section::Recent => "color_ed.recent",
            Section::AllApps => "start.all_apps",
            Section::Calc => "start.calculator",
            Section::Apps => "start.apps",
            Section::Settings => "settings.title",
            Section::Files => "start.files",
            Section::Web => "spot.tag_web",
        })
    }

    fn button(&mut self, r: D2D_RECT_F, label: &str, target: Target) {
        let r = self.mirror(r);
        let shown = self.pressed_rect(target, r);
        let lit = if self.hover == Some(target) { 1.0 } else { 0.0 };
        draw_tile_plate(&self.surface, shown, R_ITEM, &self.tokens, lit, 1.0);
        let top = shown.top + (shown.bottom - shown.top - 18.0) * 0.5;
        self.text(
            label,
            glass_core::T_SECONDARY,
            FontWeight::Medium,
            TextAlign::Center,
            rect(shown.left, top, shown.right - shown.left, 18.0),
            self.tokens.text,
        );
        self.hits.push((r, target));
    }

    /// Paints the whole panel.
    fn render(&mut self) {
        self.layers = None;
        self.sync_pill();
        // The guard borrows the context, not the state, so hit rects can be recorded.
        let frame = self.surface.begin_frame_guard();
        self.hits.clear();
        self.draw_below();
        self.draw_pill();
        self.draw_above();
        self.finish(frame);
    }

    /// Paints a frame in which nothing but the highlight has moved.
    fn render_highlight(&mut self) {
        self.sync_pill();
        let look = self.hover_look();
        let frame = self.surface.begin_frame_guard();
        let layers = self.layers.take().filter(|l| {
            l.look == look
                && self.surface.snapshot_is_current(&l.below)
                && self.surface.snapshot_is_current(&l.above)
        });
        let layers = match layers.map_or_else(|| self.capture_layers(look), Ok) {
            Ok(layers) => layers,
            Err(e) => {
                log_msg(LogLevel::Warn, "start", &format!("No panel layers: {e}"));
                self.surface.clear_frame();
                self.hits.clear();
                self.draw_below();
                self.draw_pill();
                self.draw_above();
                self.finish(frame);
                return;
            }
        };
        self.surface.draw_snapshot(&layers.below);
        self.draw_pill();
        self.surface.draw_snapshot_over(&layers.above);
        self.layers = Some(layers);
        self.finish(frame);
    }

    /// Paints both layers into the open frame, one after the other, and copies them.
    fn capture_layers(&mut self, look: HoverLook) -> windows::core::Result<PanelLayers> {
        self.hits.clear();
        self.draw_below();
        let below = self.surface.capture_frame(self.surface.height_px())?;
        self.surface.clear_frame();
        self.draw_above();
        let above = self.surface.capture_frame(self.surface.height_px())?;
        Ok(PanelLayers { below, above, look })
    }

    fn finish(&self, frame: glass_gfx::FrameGuard) {
        if let Err(e) = frame.finish_immediate(&self.surface) {
            log_msg(LogLevel::Warn, "start", &format!("Cannot present: {e}"));
        }
    }

    /// The glass of the panel and the search field.
    fn draw_below(&mut self) {
        let panel = rect(0.5, 0.5, WIDTH - 1.0, self.height - 1.0);
        if self.tokens.dark {
            draw_glass_surface(
                &self.surface,
                panel,
                R_POPOVER,
                GlassSurfaceLevel::Floating,
                &self.tokens,
                1.0,
            );
        } else {
            // A large panel full of small text needs the denser sheet glass on light themes,
            // or a grey window behind turns it muddy.
            self.fill(
                panel,
                R_POPOVER,
                self.tokens.window_glass(SurfaceRole::ModalSheet),
            );
            draw_specular_rim(&self.surface, panel, R_POPOVER, &self.tokens, 1.0);
        }
        self.search_field();
    }

    /// The lists, the buttons and the side column.
    fn draw_above(&mut self) {
        let arrived = self.view_spring.value;
        let (dx, dy) = (
            self.view_from.0 * (1.0 - arrived),
            self.view_from.1 * (1.0 - arrived),
        );
        let main = self.mirror(rect(0.0, HEADER_Y - 4.0, MAIN_W, self.height - HEADER_Y));
        unsafe {
            self.surface
                .d2d_ctx
                .SetTransform(&Matrix3x2::translation(dx, dy));
        }
        {
            let _fade = self.surface.push_opacity_layer(arrived, main);
            match self.view {
                View::Home => self.draw_home(),
                View::AllApps => self.draw_all_apps(),
                View::Search => self.draw_search(),
            }
        }
        unsafe {
            self.surface.d2d_ctx.SetTransform(&Matrix3x2::identity());
        }
        self.draw_side();
    }

    fn search_field(&mut self) {
        let field = self.mirror(rect(PAD, PAD, MAIN_W - PAD * 2.0, SEARCH_H));
        let state = ControlState {
            hovered: self.hover == Some(Target::Clear),
            ..ControlState::normal()
        };
        let clear = draw_search_field(
            &self.surface,
            field,
            &self.query,
            self.lang.t("start.search_placeholder"),
            self.side_focus.is_none(),
            true,
            state,
            &self.tokens,
            1.0,
            self.lang.is_rtl(),
        );
        if let Some(r) = clear {
            self.hits.push((r, Target::Clear));
        }
    }

    /// A quiet line that explains an empty or reduced section.
    fn note(&self, text: &str, r: D2D_RECT_F) {
        self.text(
            text,
            glass_core::T_CAPTION,
            FontWeight::Regular,
            TextAlign::Leading,
            self.mirror(rect(
                r.left + 8.0,
                r.top + 2.0,
                r.right - r.left - 16.0,
                r.bottom - r.top,
            )),
            self.tokens.text_secondary,
        );
    }

    fn header(&self, title: &str, x: f32, y: f32, w: f32) {
        self.text(
            title,
            glass_core::T_SECONDARY,
            FontWeight::SemiBold,
            TextAlign::Leading,
            self.mirror(rect(x + 8.0, y + 4.0, w - 16.0, HEADER_H - 4.0)),
            self.tokens.text_secondary,
        );
    }

    /// The mouse's place in the results; the gliding highlight marks the selection.
    fn highlight(&self, r: D2D_RECT_F, i: usize) {
        if self.view == View::Search && i != self.selected && self.hover == Some(Target::Entry(i)) {
            self.wash(r, 1.0);
        }
    }

    /// Icon, name and an optional second line, the shape shared by every list.
    fn row(&mut self, i: usize, r: D2D_RECT_F, detail: Option<String>) {
        let Some((_, entry)) = self.entries.get(i).cloned() else {
            return;
        };
        let shown = self.mirror(r);
        self.highlight(shown, i);
        let h = r.bottom - r.top;
        let icon = self.mirror(rect(r.left + 8.0, r.top + (h - 24.0) * 0.5, 24.0, 24.0));
        self.icon(&entry, self.pressed_rect(Target::Entry(i), icon));
        let tx = r.left + 42.0;
        let tw = r.right - tx - 8.0;
        let name_top = if detail.is_some() {
            r.top + 5.0
        } else {
            r.top + (h - 18.0) * 0.5
        };
        self.text(
            &entry.name(self.lang),
            glass_core::T_BODY,
            FontWeight::Regular,
            TextAlign::Leading,
            self.mirror(rect(tx, name_top, tw, 18.0)),
            self.tokens.text,
        );
        if let Some(detail) = detail {
            self.text(
                &detail,
                glass_core::T_CAPTION,
                FontWeight::Regular,
                TextAlign::Leading,
                self.mirror(rect(tx, r.top + 23.0, tw, 16.0)),
                self.tokens.muted,
            );
        }
        self.hits.push((shown, Target::Entry(i)));
    }

    fn draw_home(&mut self) {
        let full_w = MAIN_W - PAD * 2.0;
        self.header(
            self.section_title(Section::Pinned),
            PAD,
            HEADER_Y,
            full_w - 140.0,
        );
        self.button(
            rect(MAIN_W - PAD - 132.0, HEADER_Y - 2.0, 132.0, 28.0),
            self.lang.t("start.all_apps"),
            Target::ViewToggle,
        );
        if self.apps.is_empty() {
            self.note(
                self.lang.t("common.loading"),
                rect(PAD, BODY_Y + 8.0, full_w, HEADER_H),
            );
        }
        if self.recent_loaded && self.recent.is_empty() {
            let pinned = self.entries.len().div_ceil(COLS);
            let top = BODY_Y + pinned as f32 * CELL_H + 8.0;
            self.header(self.section_title(Section::Recent), PAD, top, full_w);
            self.note(
                self.lang.t("logo.no_recent"),
                rect(PAD, top + HEADER_H + 4.0, full_w, HEADER_H),
            );
        }
        let mut recent_header = false;
        for i in 0..self.entries.len() {
            let Some(r) = self.entry_rect(i) else {
                continue;
            };
            match self.entries[i].0 {
                Section::Pinned => {
                    let Some((_, entry)) = self.entries.get(i).cloned() else {
                        continue;
                    };
                    let shown = self.mirror(r);
                    let (rise, alpha) = self.reveal(i / COLS);
                    let _fade = self.surface.push_opacity_layer(alpha, shifted(shown, rise));
                    let cell = shifted(shown, rise);
                    let cx = (cell.left + cell.right) * 0.5;
                    self.icon(
                        &entry,
                        self.pressed_rect(
                            Target::Entry(i),
                            rect(cx - 18.0, cell.top + 12.0, 36.0, 36.0),
                        ),
                    );
                    self.text(
                        &entry.name(self.lang),
                        glass_core::T_CAPTION,
                        FontWeight::Regular,
                        TextAlign::Center,
                        rect(
                            cell.left + 6.0,
                            cell.top + 58.0,
                            cell.right - cell.left - 12.0,
                            18.0,
                        ),
                        self.tokens.text,
                    );
                    self.hits.push((shown, Target::Entry(i)));
                }
                _ => {
                    if !recent_header {
                        recent_header = true;
                        self.header(
                            self.section_title(Section::Recent),
                            PAD,
                            r.top - HEADER_H - 4.0,
                            full_w,
                        );
                    }
                    let (rise, alpha) = self.reveal(PIN_ROWS);
                    let _fade = self
                        .surface
                        .push_opacity_layer(alpha, shifted(self.mirror(r), rise));
                    self.row(i, shifted(r, rise), None);
                }
            }
        }
    }

    fn draw_all_apps(&mut self) {
        let full_w = MAIN_W - PAD * 2.0;
        self.header(
            self.section_title(Section::AllApps),
            PAD,
            HEADER_Y,
            full_w - 140.0,
        );
        self.button(
            rect(MAIN_W - PAD - 132.0, HEADER_Y - 2.0, 132.0, 28.0),
            self.lang.t("start.back"),
            Target::ViewToggle,
        );
        let clip = self.mirror(rect(0.0, BODY_Y, MAIN_W, self.footer_top() - BODY_Y));
        unsafe {
            self.surface
                .d2d_ctx
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let first_hit = self.hits.len();
        for i in 0..self.entries.len() {
            match self.entry_rect(i) {
                Some(r) if r.bottom > BODY_Y && r.top < self.footer_top() => self.row(i, r, None),
                _ => {}
            }
        }
        unsafe {
            self.surface.d2d_ctx.PopAxisAlignedClip();
        }
        // A half-hidden row is only clickable where it shows.
        let bottom = self.footer_top();
        for (r, _) in &mut self.hits[first_hit..] {
            r.top = r.top.max(BODY_Y);
            r.bottom = r.bottom.min(bottom);
        }
    }

    fn draw_search(&mut self) {
        let mut last = None;
        for i in 0..self.entries.len() {
            let Some(r) = self.entry_rect(i) else {
                continue;
            };
            let section = self.entries[i].0;
            if last != Some(section) {
                last = Some(section);
                self.header(self.section_title(section), PAD, r.top - HEADER_H, LIST_W);
            }
            let detail = match &self.entries[i].1 {
                Entry::File(f) => Some(parent_folder(&f.path)),
                _ => None,
            };
            self.row(i, r, detail);
        }

        if self.index_off {
            // Under the last row, where the user looks for the missing files.
            if let Some(r) = self
                .entries
                .len()
                .checked_sub(1)
                .and_then(|i| self.entry_rect(i))
            {
                self.note(
                    self.lang.t("start.index_off"),
                    rect(PAD, r.bottom + 4.0, LIST_W, HEADER_H),
                );
            }
        }

        let pane_x = PAD + LIST_W + 12.0;
        let pane_w = MAIN_W - PAD - pane_x;
        let pane = rect(pane_x, HEADER_Y, pane_w, self.footer_top() - HEADER_Y - 8.0);
        self.chip(self.mirror(pane), R_ITEM);
        let Some((section, entry)) = self.entries.get(self.selected).cloned() else {
            return;
        };
        let cx = pane_x + pane_w * 0.5;
        self.icon(
            &entry,
            self.mirror(rect(cx - 32.0, HEADER_Y + 28.0, 64.0, 64.0)),
        );
        let line = |y: f32| rect(pane_x + 12.0, y, pane_w - 24.0, 20.0);
        self.text(
            &entry.name(self.lang),
            glass_core::T_TITLE,
            FontWeight::SemiBold,
            TextAlign::Center,
            self.mirror(line(HEADER_Y + 108.0)),
            self.tokens.text,
        );
        let kind = match &entry {
            Entry::File(f) => parent_folder(&f.path),
            _ => self.section_title(section).to_string(),
        };
        self.text(
            &kind,
            glass_core::T_CAPTION,
            FontWeight::Regular,
            TextAlign::Center,
            self.mirror(line(HEADER_Y + 130.0)),
            self.tokens.muted,
        );
        self.rule(
            HEADER_Y + 164.0,
            self.mirror(pane).left + 12.0,
            self.mirror(pane).right - 12.0,
        );
        for (n, (action, label)) in self.actions_for(&entry).into_iter().enumerate() {
            self.button(
                rect(
                    pane_x + 12.0,
                    HEADER_Y + 176.0 + n as f32 * 38.0,
                    pane_w - 24.0,
                    32.0,
                ),
                label,
                Target::Button(action),
            );
        }
    }

    fn draw_side(&mut self) {
        let edge = self.mirror(rect(MAIN_W, 0.0, SIDE_W, self.height));
        let line_x = if self.lang.is_rtl() {
            edge.right
        } else {
            edge.left
        };
        self.fill(
            rect(line_x - 0.5, PAD, 1.0, self.height - PAD * 2.0),
            0.0,
            if self.tokens.dark {
                HAIRLINE_DARK
            } else {
                HAIRLINE_LIGHT
            },
        );

        let user = std::env::var("USERNAME").unwrap_or_default();
        self.draw_avatar(
            self.mirror(rect(MAIN_W + (SIDE_W - AVATAR) * 0.5, PAD, AVATAR, AVATAR)),
            &user,
        );
        self.text(
            &user,
            glass_core::T_TITLE,
            FontWeight::SemiBold,
            TextAlign::Center,
            self.mirror(rect(MAIN_W + 8.0, PAD + AVATAR + 12.0, SIDE_W - 16.0, 22.0)),
            self.tokens.text,
        );

        let links = self.links();
        for (i, link) in links.iter().enumerate() {
            let hit = self.link_rect(i);
            if hit.bottom > self.height - PAD - POWER_H {
                break;
            }
            let (rise, alpha) = self.reveal(i);
            let r = shifted(hit, rise);
            let _fade = self.surface.push_opacity_layer(alpha, r);
            let name = match link {
                Link::Shell(t) => t.name.clone(),
                Link::WindowsSettings => self.lang.t("settings.title").to_string(),
                Link::GlassShell => "GlassShell".to_string(),
            };
            let icon_x = MAIN_W + 16.0;
            let icon_r = self.pressed_rect(
                Target::Link(i),
                self.mirror(rect(icon_x, r.top + 8.0, 18.0, 18.0)),
            );
            let bitmap = match link {
                Link::Shell(t) => self.icons.get(&t.id).and_then(Option::as_ref),
                _ => None,
            };
            match bitmap {
                Some(bmp) => self.bitmap(bmp, icon_r),
                None => {
                    if let Err(e) = draw_vec_gear(
                        &self.surface,
                        (icon_r.left + icon_r.right) * 0.5,
                        (icon_r.top + icon_r.bottom) * 0.5,
                        14.0,
                        self.tokens.muted,
                    ) {
                        log_msg(
                            LogLevel::Warn,
                            "start",
                            &format!("Cannot draw a glyph: {e}"),
                        );
                    }
                }
            }
            self.text(
                &name,
                glass_core::T_BODY,
                FontWeight::Regular,
                TextAlign::Leading,
                self.mirror(rect(icon_x + 28.0, r.top + 8.0, SIDE_W - 52.0, 18.0)),
                self.tokens.text,
            );
            self.hits.push((hit, Target::Link(i)));
        }

        self.button(
            rect(
                MAIN_W + 16.0,
                self.height - PAD - POWER_H,
                SIDE_W - 32.0,
                POWER_H,
            ),
            self.lang.t("power.title"),
            Target::Power,
        );
    }

    /// The account picture in a circle, or the user's initial when there is none.
    fn draw_avatar(&self, r: D2D_RECT_F, user: &str) {
        let radius = (r.right - r.left) * 0.5;
        self.chip(r, radius);
        let Some(ref bmp) = self.picture else {
            let initial: String = user.chars().take(1).flat_map(char::to_uppercase).collect();
            self.text(
                &initial,
                glass_core::T_DISPLAY,
                FontWeight::SemiBold,
                TextAlign::Center,
                rect(r.left, r.top + radius - 14.0, r.right - r.left, 28.0),
                self.tokens.text,
            );
            return;
        };
        let circle = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        let Ok(geometry) = self.surface.get_or_create_rounded_rect_geometry(circle) else {
            return;
        };
        let mut layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: r,
            geometricMask: ManuallyDrop::new(Some(geometry.into())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            self.surface.d2d_ctx.PushLayer(&layer, None);
            self.bitmap(bmp, r);
            self.surface.d2d_ctx.PopLayer();
            // PushLayer took its own reference.
            ManuallyDrop::drop(&mut layer.geometricMask);
        }
    }

    fn bitmap(&self, bmp: &IconBitmap, r: D2D_RECT_F) {
        let src = rect(0.0, 0.0, bmp.width as f32, bmp.height as f32);
        unsafe {
            self.surface.d2d_ctx.DrawBitmap(
                &bmp.bitmap,
                Some(&r),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                Some(&src),
                None,
            );
        }
    }

    /// Retargets hover springs and wakes the frame loop without a blocking paint.
    /// Under a popup of ours only the popup's loop runs, so the panel is painted here.
    fn refresh(&mut self) {
        self.layers = None;
        self.refresh_highlight();
    }

    /// [`Self::refresh`] after a change that [`HoverLook`] and the highlight show in full.
    fn refresh_highlight(&mut self) {
        if IN_POPUP.get() {
            self.render();
        } else {
            self.sync_pill();
        }
        self.kick();
    }

    fn target_at(&self, x_px: i32, y_px: i32) -> Option<Target> {
        let (x, y) = (x_px as f32 * 96.0 / self.dpi, y_px as f32 * 96.0 / self.dpi);
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| contains(r, x, y))
            .map(|(_, t)| *t)
    }
}

thread_local! {
    static START: RefCell<Option<StartState>> = const { RefCell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    /// A popup menu of ours is up: losing activation to it must not close the menu.
    static IN_POPUP: Cell<bool> = const { Cell::new(false) };
}

static START_OPEN: AtomicBool = AtomicBool::new(false);

fn with_state<R>(f: impl FnOnce(&mut StartState) -> R) -> Option<R> {
    START.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub fn is_start_open() -> bool {
    START_OPEN.load(Ordering::SeqCst)
}

pub fn close_start_if_open() -> bool {
    if !is_start_open() {
        return false;
    }
    if IN_POPUP.get() {
        glass_gfx::dismiss_active_modal();
    }
    with_state(|st| {
        st.request_close();
        st.kick();
    })
    .is_some()
}

/// Opens the Start menu and runs it until it closes. `fallback_pins` are shown until the user
/// pins something of their own.
pub fn show_start(
    theme: &ThemeConfig,
    lang: UiLang,
    pins: &[String],
    fallback_pins: Vec<String>,
    show_power: PowerMenuFn,
    dock_inset_dip: f32,
) -> StartResult {
    let none = || StartResult {
        outcome: StartOutcome::None,
        updated_pins: None,
    };
    if START_OPEN.swap(true, Ordering::SeqCst) {
        return none();
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            START_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _guard = Guard;

    let Some(state) = create_state(theme, lang, pins, fallback_pins, show_power, dock_inset_dip)
    else {
        return none();
    };
    let hwnd = state.hwnd;
    let _modal = ActiveModalGuard::register_transient(hwnd);
    START.with(|c| *c.borrow_mut() = Some(state));
    with_state(|st| {
        st.rebuild();
        st.render();
        st.show();
        st.opened_at = Instant::now();
        st.animating = false;
        st.kick();
    });
    unsafe {
        // The previous state of the window is of no interest.
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    force_foreground_window(hwnd);

    glass_gfx::run_modal_frame_loop(
        || with_state(|s| (s.closed, s.animating)).unwrap_or((true, false)),
        || {
            with_state(|st| {
                if !st.closed {
                    st.step_frame();
                }
                st.animating && !st.closed
            })
            .unwrap_or(false)
        },
    );

    let Some(mut state) = START.with(|c| c.borrow_mut().take()) else {
        return none();
    };
    state.alive.store(false, Ordering::Relaxed);
    let pending = state.pending.take();
    let result = StartResult {
        outcome: state.outcome,
        updated_pins: state.pins_changed.then(|| state.pins.clone()),
    };
    let restore =
        (pending.is_none() && state.outcome == StartOutcome::None).then_some(state.prev_fg);
    drop(state);
    unsafe {
        // Before the menu goes away: later Windows would pick the next app itself.
        if let Some(fg) = restore.filter(|fg| IsWindow(*fg).as_bool()) {
            force_foreground_window(fg);
        }
        if IsWindow(hwnd).as_bool() {
            if let Err(e) = DestroyWindow(hwnd) {
                log_msg(LogLevel::Warn, "start", &format!("Cannot destroy: {e}"));
            }
        }
    }
    glass_gfx::trim_gpu_memory();

    match pending {
        Some(Pending::Run(entry, action)) => run_entry(entry, action),
        Some(Pending::Link(Link::Shell(t))) => open_settings_task(&t.id),
        Some(Pending::Link(Link::WindowsSettings)) => launch_app("ms-settings:", ""),
        Some(Pending::Link(Link::GlassShell)) | None => {}
    }
    result
}

fn run_entry(entry: Entry, action: Action) {
    match (entry, action) {
        (Entry::App(a), Action::Open) => launch_app(&a.launch_path, ""),
        (Entry::App(a), Action::Admin) => launch_app_as_admin(&a.launch_path),
        (Entry::App(a), Action::Location) => open_file_location(&a.launch_path),
        (Entry::Recent(r), _) => launch_app(&r.path, ""),
        (Entry::File(f), Action::Location) => open_file_location(&f.path),
        (Entry::File(f), _) => launch_app(&f.path, ""),
        (Entry::Task(t), _) => open_settings_task(&t.id),
        (Entry::Calc(v), _) => {
            if !glass_win_shell::copy_text_to_clipboard(v.trim_start_matches("= ")) {
                log_msg(LogLevel::Warn, "start", "Cannot copy the result");
            }
        }
        (Entry::Web(q), _) => {
            let lower = q.to_ascii_lowercase();
            let target = if lower.starts_with("http://") || lower.starts_with("https://") {
                q
            } else if looks_like_url(&q) {
                format!("https://{q}")
            } else {
                format!("https://www.google.com/search?q={}", url_encode_query(&q))
            };
            launch_app(&target, "");
        }
        (Entry::App(_), Action::Pin) => {}
    }
}

fn create_state(
    theme: &ThemeConfig,
    lang: UiLang,
    pins: &[String],
    fallback_pins: Vec<String>,
    show_power: PowerMenuFn,
    dock_inset_dip: f32,
) -> Option<StartState> {
    let mon = monitor_from_cursor();
    let work = mon.work_rect;
    let inset = (dock_inset_dip * mon.dpi / 96.0).round() as i32;
    // A screen too small for the panel gets all of it at a smaller scale, not a cut one.
    let fit_w = (work.right - work.left) as f32 * 96.0 / WIDTH;
    let fit_h = (work.bottom - work.top - inset) as f32 * 96.0 / MIN_HEIGHT;
    let dpi = mon.dpi.min(fit_w).min(fit_h).max(48.0);
    let px = |dip: f32| (dip * dpi / 96.0).round() as i32;
    let margin = px(12.0);
    let w_px = px(WIDTH).min(work.right - work.left);
    let panel_h_px = px(HEIGHT)
        .min(work.bottom - work.top - inset - margin * 2)
        .max(1);
    let h_px = panel_h_px + px(CARD_ENTER_SLIDE_DIP);
    let x_px = work.left + (work.right - work.left - w_px) / 2;
    let y_px = work.bottom - inset - margin - panel_h_px;
    let tokens = DesignTokens::sampled(theme, x_px, y_px, w_px, panel_h_px);
    unsafe {
        let hinstance = match GetModuleHandleW(None) {
            Ok(h) => h,
            Err(e) => {
                log_msg(LogLevel::Error, "start", &format!("No module handle: {e}"));
                return None;
            }
        };
        if !REGISTERED.get() {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(start_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: w!("GlassShellStart"),
                ..Default::default()
            };
            REGISTERED.set(RegisterClassExW(&wc) != 0);
        }
        let prev_fg = GetForegroundWindow();
        let hwnd = match CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellStart"),
            w!("Start"),
            WS_POPUP,
            x_px,
            y_px,
            w_px,
            h_px,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) {
            Ok(h) => h,
            Err(e) => {
                log_msg(LogLevel::Error, "start", &format!("Cannot create: {e}"));
                return None;
            }
        };
        let comp_blur = if matches!(os_backdrop_tier(), OsBackdropTier::Win11RoundedBlur) {
            RoundedBlurBackdrop::new(hwnd, tokens.effects.blur_sigma)
                .map_err(|e| {
                    log_msg(
                        LogLevel::Warn,
                        "start",
                        &format!("No composition blur: {e}"),
                    )
                })
                .ok()
        } else {
            None
        };
        let backdrop = if comp_blur.is_none() {
            GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled)
        } else {
            None
        };
        let surface = match GfxSurface::new(hwnd, w_px.max(1) as u32, h_px as u32, dpi) {
            Ok(s) => s,
            Err(e) => {
                log_msg(LogLevel::Error, "start", &format!("No surface: {e}"));
                drop(backdrop);
                if let Err(e) = DestroyWindow(hwnd) {
                    log_msg(LogLevel::Warn, "start", &format!("Cannot destroy: {e}"));
                }
                return None;
            }
        };

        let (apps_rev, apps) = get_cached_installed_apps_with_rev();
        let alive = Arc::new(AtomicBool::new(true));
        if apps.is_empty() || !is_installed_apps_cache_fresh() {
            request_apps_scan_notify(hwnd.0 as isize, WM_APP_START_APPS, Arc::clone(&alive));
        }
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let search_tx = start_search_worker(hwnd.0 as isize, Arc::clone(&inbox));

        let animating = tokens.motion.enabled;
        let mut open_spring = Spring::new(0.0, tokens.motion.popover_preset(true));
        let snappy = tokens.motion.snappy_preset(true);
        let morph = tokens.motion.morph_preset(true);
        if animating {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        Some(StartState {
            hwnd,
            comp_blur,
            backdrop,
            surface,
            tokens,
            theme: theme.clone(),
            show_power,
            lang,
            dpi,
            height: panel_h_px as f32 * 96.0 / dpi,
            x_px,
            y_px,
            w_px,
            h_px,
            view: View::Home,
            query: String::new(),
            apps,
            apps_rev,
            pins: pins.to_vec(),
            pins_changed: false,
            fallback_pins,
            recent: Vec::new(),
            recent_loaded: false,
            index_off: false,
            tasks: Vec::new(),
            links: Vec::new(),
            picture: None,
            side_focus: None,
            files: Vec::new(),
            entries: Vec::new(),
            selected: 0,
            scroll: 0.0,
            hover: None,
            hits: Vec::new(),
            icons: HashMap::new(),
            in_flight: HashSet::new(),
            icon_worker: None,
            search_tx,
            inbox,
            alive,
            open_spring,
            fade: 0.0,
            view_spring: Spring::new(1.0, morph),
            view_from: (0.0, 0.0),
            pill: [Spring::new(0.0, snappy); 4],
            pill_at_once: false,
            pill_alpha: Spring::new(0.0, snappy),
            glow: HoverFade::default(),
            by_pointer: false,
            focus_visible: false,
            pressed: None,
            press: Spring::new(1.0, snappy),
            scroll_spring: Spring::new(0.0, snappy),
            closing: false,
            closed: false,
            animating,
            last_frame: Instant::now(),
            layers: None,
            applied_pose: None,
            activated: false,
            opened_at: Instant::now(),
            prev_fg,
            pending: None,
            outcome: StartOutcome::None,
        })
    }
}

/// Shows a popup menu at a client point. Must be called with the state not borrowed.
fn popup(hwnd: HWND, x_px: i32, y_px: i32, entries: Vec<PopoverEntry>) -> Option<usize> {
    let (theme, rtl) = with_state(|s| {
        // The frame loop stands still under the popup: show the selected row before it opens.
        s.render();
        (s.theme.clone(), s.lang.is_rtl())
    })?;
    let mut point = POINT { x: x_px, y: y_px };
    if !unsafe { ClientToScreen(hwnd, &mut point) }.as_bool() {
        return None;
    }
    IN_POPUP.set(true);
    let choice = show_glass_popover_themed_rtl(
        point.x,
        point.y,
        PopoverAnchor::AboveDock,
        &theme,
        rtl,
        entries,
    );
    IN_POPUP.set(false);
    force_foreground_window(hwnd);
    choice
}

fn power_menu(hwnd: HWND, x_px: i32, y_px: i32) {
    let Some((show, lang, theme)) = with_state(|s| {
        s.render();
        (s.show_power, s.lang, s.theme.clone())
    }) else {
        return;
    };
    let mut point = POINT { x: x_px, y: y_px };
    if !unsafe { ClientToScreen(hwnd, &mut point) }.as_bool() {
        return;
    }
    IN_POPUP.set(true);
    let chosen = show(Some(point.x), Some(point.y), lang, &theme);
    IN_POPUP.set(false);
    if chosen {
        with_state(|st| {
            st.request_close();
            st.refresh();
        });
    } else {
        force_foreground_window(hwnd);
    }
}

/// Right click on a row of the side column.
fn link_menu(hwnd: HWND, index: usize, x_px: i32, y_px: i32) {
    let Some(lang) = with_state(|s| s.lang) else {
        return;
    };
    let open = vec![PopoverEntry::Item {
        id: 1,
        label: lang.t("common.open_verb").into(),
        danger: false,
    }];
    if popup(hwnd, x_px, y_px, open).is_some() {
        with_state(|st| {
            st.activate_link(index);
            st.refresh();
        });
    }
}

fn context_menu(hwnd: HWND, index: usize, x_px: i32, y_px: i32) {
    let Some(actions) = with_state(|s| {
        s.entries
            .get(index)
            .map(|(_, e)| s.actions_for(e))
            .unwrap_or_default()
    }) else {
        return;
    };
    if actions.is_empty() {
        return;
    }
    let entries = actions
        .iter()
        .enumerate()
        .map(|(i, (_, label))| PopoverEntry::Item {
            id: i + 1,
            label: (*label).into(),
            danger: false,
        })
        .collect();
    let chosen =
        popup(hwnd, x_px, y_px, entries).and_then(|id| actions.get(id.wrapping_sub(1)).copied());
    with_state(|st| {
        if let Some((action, _)) = chosen {
            st.activate(index, action);
        }
        st.render();
    });
}

fn point_of(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 & 0xFFFF) as i16 as i32,
        ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    )
}

unsafe extern "system" fn start_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        start_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn start_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if glass_gfx::is_user_input(msg)
        && START.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
    match msg {
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            with_state(|st| {
                if st.surface.recover_from_device_loss(hwnd, "start") {
                    st.applied_pose = None;
                    st.icons.clear();
                    st.request_icons();
                    st.refresh();
                }
            });
        }
        WM_APP_SPOT_ICON_READY => {
            with_state(|st| {
                st.drain_icons();
                st.refresh();
            });
        }
        WM_APP_START_DATA => {
            with_state(|st| {
                st.drain_inbox();
                st.refresh();
            });
        }
        WM_APP_START_APPS => {
            let (rev, apps) = get_cached_installed_apps_with_rev();
            with_state(|st| {
                if rev != st.apps_rev || apps.len() != st.apps.len() {
                    st.apps_rev = rev;
                    st.apps = apps;
                    st.rebuild();
                    st.refresh();
                }
            });
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(wparam.0 as u32).filter(|c| !c.is_control()) {
                with_state(|st| {
                    if st.query.chars().count() < 128 {
                        st.query.push(c);
                        st.query_changed();
                        st.refresh();
                    }
                });
            }
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_APPS.0 => {
            let at = with_state(|st| {
                st.focus_visible = true;
                let r = st.mirror(st.entry_rect(st.selected)?);
                let k = st.dpi / 96.0;
                Some((
                    st.selected,
                    ((r.left + r.right) * 0.5 * k) as i32,
                    ((r.top + r.bottom) * 0.5 * k) as i32,
                ))
            })
            .flatten();
            if let Some((index, x, y)) = at {
                context_menu(hwnd, index, x, y);
            }
        }
        // The panel was placed for the old layout of the screens.
        WM_DISPLAYCHANGE => {
            with_state(|st| {
                st.request_close();
                st.refresh();
            });
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            with_state(|st| {
                let moves_focus = [
                    VK_TAB.0,
                    VK_ESCAPE.0,
                    VK_UP.0,
                    VK_DOWN.0,
                    VK_LEFT.0,
                    VK_RIGHT.0,
                ];
                if moves_focus.contains(&vk) {
                    st.by_pointer = false;
                }
                if vk == VK_TAB.0 {
                    st.side_focus = match st.side_focus {
                        Some(_) => None,
                        None => Some(0),
                    };
                } else if let Some(focus) = st
                    .side_focus
                    .filter(|_| [VK_UP.0, VK_DOWN.0, VK_RETURN.0, VK_ESCAPE.0].contains(&vk))
                {
                    let last = st.links().len() - 1;
                    match vk {
                        v if v == VK_UP.0 => st.side_focus = Some(focus.saturating_sub(1)),
                        v if v == VK_DOWN.0 => st.side_focus = Some((focus + 1).min(last)),
                        v if v == VK_RETURN.0 => st.activate_link(focus),
                        _ => st.side_focus = None,
                    }
                } else if vk == VK_ESCAPE.0 {
                    if !st.query.is_empty() {
                        st.query.clear();
                        st.query_changed();
                    } else if st.view == View::AllApps {
                        st.set_view(View::Home);
                        st.rebuild();
                    } else {
                        st.request_close();
                    }
                } else if vk == VK_BACK.0 {
                    if (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 {
                        st.query.clear();
                    } else {
                        st.query.pop();
                    }
                    st.query_changed();
                } else if [VK_UP.0, VK_DOWN.0, VK_LEFT.0, VK_RIGHT.0].contains(&vk) {
                    st.move_selection(vk);
                } else if vk == VK_RETURN.0 && lparam.0 & (1 << 30) == 0 {
                    let down = |key: u16| (GetKeyState(key as i32) as u16 & 0x8000) != 0;
                    let admin = down(VK_CONTROL.0)
                        && down(VK_SHIFT.0)
                        && matches!(st.entries.get(st.selected), Some((_, Entry::App(_))));
                    st.activate(
                        st.selected,
                        if admin { Action::Admin } else { Action::Open },
                    );
                }
                st.pill_at_once = true;
                st.refresh();
            });
        }
        WM_MOUSEMOVE => {
            let (x, y) = point_of(lparam);
            with_state(|st| {
                let target = st.target_at(x, y);
                if target != st.hover {
                    st.hover = target;
                    st.by_pointer = true;
                    // In the results the selection moves by click or arrows only, so the action
                    // pane doesn't change under a passing pointer.
                    match target {
                        Some(Target::Entry(i)) if st.view != View::Search => {
                            st.selected = i;
                            st.side_focus = None;
                            st.focus_visible = true;
                        }
                        Some(Target::Link(i)) => st.side_focus = Some(i),
                        _ => {
                            st.side_focus = None;
                            st.focus_visible = false;
                        }
                    }
                    st.refresh_highlight();
                }
            });
        }
        WM_MOUSEWHEEL => {
            let notches = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            with_state(|st| {
                st.scroll_by(-notches * ROW_H * 2.0);
                st.refresh();
            });
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point_of(lparam);
            with_state(|st| {
                st.pressed = st.target_at(x, y);
                st.press.set_target(st.tokens.motion.press_scale);
                st.refresh();
            });
        }
        WM_LBUTTONUP => {
            let (x, y) = point_of(lparam);
            let power = with_state(|st| {
                st.press.set_target(1.0);
                match st.target_at(x, y) {
                    Some(Target::Entry(i)) => {
                        st.selected = i;
                        st.activate(i, Action::Open);
                    }
                    Some(Target::Button(action)) => st.activate(st.selected, action),
                    Some(Target::Clear) => {
                        st.query.clear();
                        st.query_changed();
                    }
                    Some(Target::ViewToggle) => {
                        st.set_view(if st.view == View::AllApps {
                            View::Home
                        } else {
                            View::AllApps
                        });
                        st.rebuild();
                    }
                    Some(Target::Link(i)) => st.activate_link(i),
                    Some(Target::Power) => return true,
                    None => {}
                }
                st.refresh();
                false
            });
            if power == Some(true) {
                power_menu(hwnd, x, y);
            }
        }
        WM_RBUTTONUP => {
            let (x, y) = point_of(lparam);
            let target = with_state(|st| {
                let target = st.target_at(x, y);
                if let Some(Target::Entry(i)) = target {
                    st.selected = i;
                    st.focus_visible = true;
                    st.refresh();
                }
                target
            })
            .flatten();
            match target {
                Some(Target::Entry(i)) => context_menu(hwnd, i, x, y),
                Some(Target::Link(i)) => link_menu(hwnd, i, x, y),
                Some(Target::Power) => power_menu(hwnd, x, y),
                _ => {}
            }
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            with_state(|st| {
                if state != WA_INACTIVE {
                    st.activated = true;
                } else if st.activated && !IN_POPUP.get() && st.opened_at.elapsed().as_millis() > 50
                {
                    st.request_close();
                }
            });
        }
        // The panel is transient: reopening at the new scale is cheaper than relaying out.
        WM_DPICHANGED => {
            with_state(|st| st.request_close());
        }
        WM_CLOSE => {
            with_state(|st| st.request_close());
        }
        WM_DESTROY => {
            with_state(|st| st.closed = true);
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    LRESULT(0)
}
