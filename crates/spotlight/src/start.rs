//! The GlassShell Start menu: pinned and recent items, all apps, power, and a search over apps,
//! settings and files that behaves like the Windows one (results on the left, actions on the right).

use crate::calc::{eval_math_expression, format_calc_number};
use crate::overlay::{
    fuzzy_app_score, looks_like_url, url_encode_query, SpotIconJob, SpotIconJobKind,
    SpotIconWorker, SpotRawIcon, WM_APP_SPOT_ICON_READY,
};
use glass_core::logging::log_msg;
use glass_core::{
    DockMonitorMode, LogLevel, Spring, StartMenuConfig, StartMenuGroupApp, StartMenuPrefs,
    SurfaceRole, ThemeConfig, UiLang, MAX_START_MENU_GROUPS, MAX_START_MENU_GROUP_NAME_CHARS,
    MAX_START_MENU_PAGES, MAX_START_MENU_PAGE_NAME_CHARS, R_POPOVER, START_MENU_MAX_HEIGHT,
    START_MENU_MAX_WIDTH, START_MENU_MIN_HEIGHT, START_MENU_MIN_WIDTH,
};
use glass_gfx::motion::{
    bezier_enter, CARD_ENTER_SLIDE_DIP, POPOVER_ENTER_SCALE, REDUCED_MOTION_FADE_MS, STAGGER_MS,
};
use glass_gfx::{
    color_with_alpha, draw_glass_surface, draw_search_field_editing, draw_specular_rim,
    draw_tile_plate, draw_vec_chevron_left, draw_vec_chevron_right, draw_vec_gear, draw_vec_power,
    draw_vec_search, force_foreground_window, monitor_from_cursor, monitor_from_point,
    os_backdrop_tier, search_field_text_rect, show_glass_popover_themed_rtl,
    show_macos_confirm_dialog, ActiveModalGuard, ConfirmDialogIcon, ConfirmDialogOptions,
    ControlState, DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, GlassSurfaceLevel,
    HoverFade, IconBitmap, OsBackdropTier, PopoverAnchor, PopoverEntry, RoundedBlurBackdrop,
    TextAlign, HAIRLINE_DARK, HAIRLINE_LIGHT,
};
use glass_win_shell::file_search::{
    list_settings_tasks, open_settings_task, parent_folder, FileHit, FolderScan, SearchIndex,
    SettingsTask,
};
use glass_win_shell::user_profile::{quick_links, user_picture};
use glass_win_shell::{
    enumerate_monitors, get_cached_installed_apps_with_rev, is_installed_apps_cache_fresh,
    launch_app, launch_app_as_admin, list_recent_items, open_file_location,
    request_apps_scan_notify, ComApartmentGuard, InstalledApp, RecentItem,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_FILL_MODE_WINDING, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1PathGeometry, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_SMALL, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE,
    D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE,
};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_APPS,
    VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN,
    VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetForegroundWindow, IsWindow,
    LoadCursorW, PostMessageW, RegisterClassExW, SetCursor, SetWindowPos, ShowWindow, HMENU,
    HWND_TOPMOST, IDC_ARROW, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, SWP_NOACTIVATE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED,
    WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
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
const POWER_R: f32 = 17.0;
const POWER_GLYPH: f32 = 14.0;
const POWER_BAND: f32 = POWER_R * 2.0 + 8.0;
const GRID_MIN_CELL_W: f32 = 94.0;
const GRID_GAP_X: f32 = 4.0;
const GRID_MIN_COLS: usize = 3;
const GRID_MAX_COLS: usize = 8;
const SCROLLBAR_W: f32 = 4.0;
const SCROLLBAR_MIN_THUMB: f32 = 28.0;
const SCROLLBAR_HIT_PAD: f32 = 4.0;
const PIN_ROWS: usize = 3;
const CELL_H: f32 = 86.0;
const ROW_H: f32 = 40.0;
const RECENT_ROW_H: f32 = 44.0;
const LIST_W: f32 = 270.0;
/// The tile radius of the Power menu.
const R_ITEM: f32 = R_POPOVER - 12.0;
/// Tabs/pages layout.
const TAB_H: f32 = 30.0;
const TAB_ROW: f32 = 34.0;
const TAB_GAP: f32 = 6.0;
const TAB_MIN_W: f32 = 44.0;
const TAB_TEXT_PAD: f32 = 24.0;
const TAB_HANDLE_W: f32 = 24.0;
const TAB_HANDLE_GAP: f32 = 6.0;
const TAB_BODY_R: f32 = 10.0;
const TAB_BODY_PAD: f32 = 12.0;
const PAGER_BAND: f32 = 32.0;
const RESIZE_ZONE: f32 = 7.0;
const RESIZE_SLOP: f32 = 2.0;
const DRAG_THRESHOLD: f32 = 4.0;
const PAGER_HOVER_SWITCH_MS: u128 = 450;
const TOAST_MS: u128 = 2200;
const SCROLLBAR_SHOW_MS: u64 = 2500;

pub const START_MENU_DEFAULT_WIDTH: f32 = WIDTH;
pub const START_MENU_DEFAULT_HEIGHT: f32 = HEIGHT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizeEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl ResizeEdge {
    fn has_left(self) -> bool {
        matches!(self, Self::Left | Self::TopLeft | Self::BottomLeft)
    }
    fn has_right(self) -> bool {
        matches!(self, Self::Right | Self::TopRight | Self::BottomRight)
    }
    fn has_top(self) -> bool {
        matches!(self, Self::Top | Self::TopLeft | Self::TopRight)
    }
    fn has_bottom(self) -> bool {
        matches!(self, Self::Bottom | Self::BottomLeft | Self::BottomRight)
    }
}

fn resize_edge_at(width: f32, height: f32, x: f32, y: f32, locked: bool) -> Option<ResizeEdge> {
    if locked {
        return None;
    }
    if x < -RESIZE_SLOP || x > width + RESIZE_SLOP || y < -RESIZE_SLOP || y > height + RESIZE_SLOP {
        return None;
    }
    let left = x <= RESIZE_ZONE;
    let right = x >= width - RESIZE_ZONE;
    let top = y <= RESIZE_ZONE;
    let bottom = y >= height - RESIZE_ZONE;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeEdge::TopLeft),
        (_, true, true, _) => Some(ResizeEdge::TopRight),
        (true, _, _, true) => Some(ResizeEdge::BottomLeft),
        (_, true, _, true) => Some(ResizeEdge::BottomRight),
        (true, _, _, _) => Some(ResizeEdge::Left),
        (_, true, _, _) => Some(ResizeEdge::Right),
        (_, _, true, _) => Some(ResizeEdge::Top),
        (_, _, _, true) => Some(ResizeEdge::Bottom),
        _ => None,
    }
}

fn edge_cursor(edge: ResizeEdge) -> PCWSTR {
    match edge {
        ResizeEdge::Left | ResizeEdge::Right => IDC_SIZEWE,
        ResizeEdge::Top | ResizeEdge::Bottom => IDC_SIZENS,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => IDC_SIZENWSE,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => IDC_SIZENESW,
    }
}

fn block_drag_top(y: f32, scroll: f32, grab_offset: f32, rows: usize) -> f32 {
    let min_top = BODY_Y + 12.0;
    let max_top = BODY_Y + rows as f32 * CELL_H + 12.0;
    (y + scroll - grab_offset).clamp(min_top, max_top)
}

fn block_slot_for_top(top: f32, rows: usize) -> usize {
    ((top - BODY_Y - 12.0) / CELL_H)
        .round()
        .clamp(0.0, rows as f32) as usize
}

fn pointer_in_tab_row_zone(
    x: f32,
    y: f32,
    scroll: f32,
    strip_top: f32,
    body_top: f32,
    full_w: f32,
) -> bool {
    let content_y = y + scroll;
    let near_handle = x >= PAD + full_w - TAB_HANDLE_W - 10.0
        && x <= PAD + full_w + 10.0
        && content_y >= strip_top - 8.0
        && content_y <= strip_top + 32.0;
    near_handle
        || (x >= PAD
            && x <= PAD + full_w + 10.0
            && content_y >= strip_top - 8.0
            && content_y <= body_top + 6.0)
}

fn tab_pill_width(measured_text: f32, max_w: f32) -> f32 {
    let max_w = max_w.max(TAB_MIN_W);
    (measured_text + TAB_TEXT_PAD).max(TAB_MIN_W).min(max_w)
}
fn visible_group_label(name: &str, number: usize, fallback: &str) -> String {
    if name.trim().is_empty() {
        format!("{fallback} {number}")
    } else {
        name.to_string()
    }
}

/// Columns that fit the pinned/tab grid; 3 at minimum width, 5 at the default 720 DIP, 8 at max width.
fn grid_cols_for_width(full_w: f32) -> usize {
    if !full_w.is_finite() || full_w <= 0.0 {
        return GRID_MIN_COLS;
    }
    (((full_w + GRID_GAP_X) / (GRID_MIN_CELL_W + GRID_GAP_X)).floor() as usize)
        .clamp(GRID_MIN_COLS, GRID_MAX_COLS)
}

/// Clamped scroll target; `None` when the content fits.
fn plan_scroll(max: f32, current: f32, delta: f32) -> Option<f32> {
    if max <= 0.0 {
        return None;
    }
    Some((current + delta).clamp(0.0, max))
}

const TAB_GRAY: f32 = 0.36;

fn neutral_gray(alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: TAB_GRAY,
        g: TAB_GRAY,
        b: TAB_GRAY,
        a: alpha,
    }
}

/// A tab app under the pointer lights up, else the keyboard selection does.
fn pointer_target(
    hover: Option<Target>,
    focus_visible: bool,
    selected: usize,
    view: View,
) -> Option<Target> {
    match hover {
        Some(t @ Target::TabApp(..)) if view == View::Home => Some(t),
        _ => (focus_visible && view != View::Search).then_some(Target::Entry(selected)),
    }
}

fn click_keeps_search_focus(target: Option<Target>) -> bool {
    matches!(target, Some(Target::SearchField | Target::Clear))
}

fn point_in_home_body(x: f32, y: f32, main_w: f32, content_bottom: f32) -> bool {
    x >= 0.0 && x <= main_w && content_bottom > BODY_Y && y >= BODY_Y && y <= content_bottom
}

fn pinned_drop_slot_at_tops(
    x: f32,
    y: f32,
    scroll: f32,
    full_w: f32,
    cols: usize,
    pinned_count: usize,
    tops: &[f32],
) -> Option<usize> {
    if cols == 0 || tops.is_empty() || x < PAD || x > PAD + full_w {
        return None;
    }
    let row = tops.iter().position(|&top| {
        let visual = top - scroll;
        y >= visual && y <= visual + CELL_H
    })?;
    let cell_w = full_w / cols as f32;
    let col = (((x - PAD) / cell_w).floor().max(0.0) as usize).min(cols - 1);
    Some((row * cols + col).min(pinned_count))
}
fn reorder_preview_order(len: usize, from: usize, to: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..len).collect();
    if from < len && to < len && from != to {
        let item = order.remove(from);
        order.insert(to, item);
    }
    order
}

fn pager_page_index(target: Target, current: usize, pages: usize) -> Option<usize> {
    match target {
        Target::PageDot(i) if i < pages && i != current => Some(i),
        Target::PagePrev if pages > 1 => Some((current + pages - 1) % pages),
        Target::PageNext if pages > 1 => Some((current + 1) % pages),
        _ => None,
    }
}

fn page_slide_from(direction: i32, rtl: bool) -> (f32, f32) {
    let d = direction.signum() as f32;
    let sign = if rtl { -1.0 } else { 1.0 };
    (d * sign * CARD_ENTER_SLIDE_DIP * 2.0, 0.0)
}

fn scrollbar_recent(activity: Option<Instant>, now: Instant) -> bool {
    activity
        .is_some_and(|t| now.saturating_duration_since(t).as_millis() < SCROLLBAR_SHOW_MS as u128)
}

fn scrollbar_should_show(
    all_apps: bool,
    has_scroll: bool,
    dragging: bool,
    hovering: bool,
    recent: bool,
) -> bool {
    all_apps && has_scroll && (dragging || hovering || recent)
}

fn char_boundary(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map_or(text.len(), |(i, _)| i)
}

fn clamp_cursor(text: &str, cursor: &mut usize) {
    *cursor = (*cursor).min(text.chars().count());
}

fn insert_char_at(text: &mut String, cursor: &mut usize, ch: char, max_chars: usize) -> bool {
    if text.chars().count() >= max_chars {
        return false;
    }
    clamp_cursor(text, cursor);
    let at = char_boundary(text, *cursor);
    text.insert(at, ch);
    *cursor += 1;
    true
}

fn backspace_at(text: &mut String, cursor: &mut usize) -> bool {
    clamp_cursor(text, cursor);
    if *cursor == 0 {
        return false;
    }
    let end = char_boundary(text, *cursor);
    let start = char_boundary(text, *cursor - 1);
    text.replace_range(start..end, "");
    *cursor -= 1;
    true
}

fn delete_at(text: &mut String, cursor: &mut usize) -> bool {
    clamp_cursor(text, cursor);
    if *cursor >= text.chars().count() {
        return false;
    }
    let start = char_boundary(text, *cursor);
    let end = char_boundary(text, *cursor + 1);
    text.replace_range(start..end, "");
    true
}

fn cursor_left(cursor: &mut usize) {
    *cursor = cursor.saturating_sub(1);
}

fn cursor_right(text: &str, cursor: &mut usize) {
    if *cursor < text.chars().count() {
        *cursor += 1;
    }
}

fn cursor_home(cursor: &mut usize) {
    *cursor = 0;
}

fn cursor_end(text: &str, cursor: &mut usize) {
    *cursor = text.chars().count();
}

fn text_prefix(text: &str, count: usize) -> String {
    text.chars().take(count).collect()
}

/// Returns `(thumb_top, thumb_height)` when `content_h` overflows `visible_h`.
fn scrollbar_thumb(
    visible_top: f32,
    visible_h: f32,
    content_h: f32,
    scroll: f32,
    max_scroll: f32,
) -> Option<(f32, f32)> {
    if visible_h <= 0.0 || content_h <= visible_h || max_scroll <= 0.0 {
        return None;
    }
    let thumb_h =
        (visible_h * visible_h / content_h).clamp(SCROLLBAR_MIN_THUMB.min(visible_h), visible_h);
    let t = (scroll / max_scroll).clamp(0.0, 1.0);
    Some((visible_top + (visible_h - thumb_h) * t, thumb_h))
}

#[derive(Debug, Clone)]
struct TabGeom {
    rect: D2D_RECT_F,
    index: usize,
}

#[derive(Debug, Clone)]
struct TabTileGeom {
    rect: D2D_RECT_F,
    group: usize,
    app: usize,
}

#[derive(Debug, Clone)]
struct TabLayout {
    tabs: Vec<TabGeom>,
    add: Option<D2D_RECT_F>,
    body: D2D_RECT_F,
    tiles: Vec<TabTileGeom>,
    bottom: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppSource {
    Pinned,
    Tab(usize, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DropSlot {
    Pinned(usize),
    Group(usize),
}

#[derive(Debug, Clone)]
struct DragApp {
    launch_path: String,
    name: String,
    source: AppSource,
    source_page: String,
    source_group: Option<String>,
    start_x: f32,
    start_y: f32,
    x: f32,
    y: f32,
    active: bool,
    drop_slot: Option<DropSlot>,
    page_hover: Option<(usize, Instant)>,
}

struct ReorderPos {
    x: Spring,
    y: Spring,
    target_x: f32,
    target_y: f32,
    delay: f32,
}

const ROW_STAGGER_S: f32 = 0.015;

fn row_stagger_delay(row: usize) -> f32 {
    row as f32 * ROW_STAGGER_S
}

#[derive(Debug, Clone)]
struct DragBlock {
    grab_offset: f32,
    start_y: f32,
    y: f32,
    active: bool,
    slot: usize,
}

#[derive(Debug, Clone)]
struct DragTab {
    group_id: String,
    name: String,
    start_x: f32,
    start_y: f32,
    x: f32,
    y: f32,
    active: bool,
    insert_slot: usize,
}

#[derive(Debug, Clone)]
enum DragState {
    App(DragApp),
    Tab(DragTab),
    TabBlock(DragBlock),
}

#[derive(Debug, Clone)]
struct RenameState {
    group_id: String,
    buffer: String,
    cursor: usize,
}

impl RenameState {
    fn new(group_id: String, buffer: String) -> Self {
        let cursor = buffer.chars().count();
        Self {
            group_id,
            buffer,
            cursor,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ResizeDrag {
    edge: ResizeEdge,
    start_cursor_px: (i32, i32),
    start_rect_px: (i32, i32, i32, i32),
    dpi: f32,
    inset_px: i32,
    work_px: (i32, i32, i32, i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartOutcome {
    None,
    OpenSettings,
}

pub struct StartResult {
    pub outcome: StartOutcome,
    /// New width/height (DIPs) when the user resized the Start Menu.
    pub updated_size: Option<(f32, f32)>,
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
    /// Avatar and user name: opens the account settings.
    Account,
    /// A row of the side column.
    Link(usize),
    Power,
    Tab(usize),
    TabBlockGrip,
    TabAdd,
    TabApp(usize, usize),
    PagePrev,
    PageNext,
    PageDot(usize),
    PageTitle,
    // Actions beyond the scrollable viewport are drawn from state.
    Scrollbar,
    SearchField,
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
    Account,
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
    width: f32,
    height: f32,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    work_px: (i32, i32, i32, i32),
    inset_px: i32,

    view: View,
    query: String,
    query_cursor: usize,
    apps: Vec<InstalledApp>,
    apps_rev: u64,
    prefs: StartMenuPrefs,
    prefs_changed: bool,
    size_locked: bool,
    size_changed: bool,
    recent: Vec<RecentItem>,
    recent_loaded: bool,
    index_off: bool,
    tasks: Vec<SettingsTask>,
    links: Vec<SettingsTask>,
    picture: Option<IconBitmap>,
    /// Keyboard focus in the side column, entered with Tab.
    side_focus: Option<usize>,
    search_focused: bool,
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
    /// Page slide inside Home: 0 when a page has just been switched to, 1 once it has arrived.
    page_spring: Spring,
    page_from: (f32, f32),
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
    scrollbar_drag: Option<f32>,
    scrollbar_alpha: Spring,
    scrollbar_last_activity: Option<Instant>,
    tracking_mouse: bool,
    show_recent: bool,
    rename_page: Option<RenameState>,
    last_title_click: Option<Instant>,
    rename_group: Option<RenameState>,
    drag: Option<DragState>,
    pointer: Option<(f32, f32)>,
    reorder_springs: HashMap<String, ReorderPos>,
    resize_drag: Option<ResizeDrag>,
    toast: Option<(String, Instant)>,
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
    fn main_w(&self) -> f32 {
        (self.width - SIDE_W).max(1.0)
    }

    fn grid_cols(&self) -> usize {
        grid_cols_for_width(self.main_w() - PAD * 2.0)
    }

    fn list_w(&self) -> f32 {
        LIST_W.min(((self.main_w() - PAD * 2.0 - 12.0) * 0.58).max(140.0))
    }

    fn hover_look(&self) -> HoverLook {
        let lit = self
            .hover
            .filter(|t| !matches!(t, Target::Entry(_) | Target::Link(_) | Target::TabApp(..)));
        (self.side_focus.is_none(), lit)
    }

    fn footer_top(&self) -> f32 {
        self.height - PAD
    }

    fn pager_visible(&self) -> bool {
        self.view == View::Home && self.prefs.pages.len() > 1
    }

    fn pager_page_target_at(&self, x: f32, y: f32) -> Option<usize> {
        let target = self.hits.iter().rev().find_map(|(r, t)| {
            (contains(r, x, y)
                && matches!(t, Target::PageDot(_) | Target::PagePrev | Target::PageNext))
            .then_some(*t)
        })?;
        pager_page_index(
            target,
            self.prefs.active_page_index(),
            self.prefs.pages.len(),
        )
    }

    fn content_bottom(&self) -> f32 {
        if self.pager_visible() {
            self.footer_top() - PAGER_BAND
        } else {
            self.footer_top()
        }
    }

    fn active_group_index(&self) -> Option<usize> {
        let page = self.prefs.active_page();
        if page.groups.is_empty() {
            None
        } else {
            Some(
                page.groups
                    .iter()
                    .position(|g| g.id == page.active_group)
                    .unwrap_or(0),
            )
        }
    }

    fn widget_slot_for(&self, rows: usize) -> usize {
        self.prefs
            .active_page()
            .tabs_row
            .map(|r| r.min(rows))
            .unwrap_or(rows)
    }

    fn effective_widget_slot(&self) -> usize {
        let rows = self.pinned_row_count();
        if let Some(DragState::TabBlock(b)) = &self.drag {
            if b.active {
                return b.slot.min(rows);
            }
        }
        self.widget_slot_for(rows)
    }

    fn widget_strip_top(&self) -> f32 {
        BODY_Y + self.effective_widget_slot() as f32 * CELL_H + 12.0
    }

    fn tab_handle_rect(&self) -> D2D_RECT_F {
        let full_w = self.main_w() - PAD * 2.0;
        rect(
            PAD + full_w - TAB_HANDLE_W,
            self.widget_strip_top() + 5.0,
            TAB_HANDLE_W,
            24.0,
        )
    }

    fn pointer_in_tab_rows(&self, x: f32, y: f32) -> bool {
        let Some(layout) = self.tab_layout() else {
            return false;
        };
        let full_w = self.main_w() - PAD * 2.0;
        pointer_in_tab_row_zone(
            x,
            y,
            self.scroll,
            self.widget_strip_top(),
            layout.body.top,
            full_w,
        )
    }

    fn show_tab_block_handle(&self) -> bool {
        matches!(self.drag, Some(DragState::TabBlock(_)))
            || matches!(
                self.hover,
                Some(Target::Tab(_) | Target::TabAdd | Target::TabBlockGrip)
            )
            || self
                .pointer
                .is_some_and(|(x, y)| self.pointer_in_tab_rows(x, y))
    }

    fn block_slot_at_y(&self, y: f32) -> usize {
        let rows = self.pinned_row_count();
        let Some(DragState::TabBlock(b)) = &self.drag else {
            return self.effective_widget_slot();
        };
        let top = block_drag_top(y, self.scroll, b.grab_offset, rows);
        block_slot_for_top(top, rows)
    }

    fn block_drag_offset(&self) -> f32 {
        let Some(DragState::TabBlock(b)) = &self.drag else {
            return 0.0;
        };
        if !b.active {
            return 0.0;
        }
        let rows = self.pinned_row_count();
        let top = block_drag_top(b.y, self.scroll, b.grab_offset, rows);
        let slot_top = BODY_Y + b.slot.min(rows) as f32 * CELL_H + 12.0;
        top - slot_top
    }

    fn pinned_row_top(&self, row: usize) -> f32 {
        let Some(layout) = self.tab_layout() else {
            return BODY_Y + row as f32 * CELL_H;
        };
        let slot = self.effective_widget_slot();
        if row < slot {
            BODY_Y + row as f32 * CELL_H
        } else {
            layout.bottom + 12.0 + (row - slot) as f32 * CELL_H
        }
    }

    fn pinned_menu_at(&self, x_px: i32, y_px: i32) -> bool {
        if self.view != View::Home {
            return false;
        }
        let x = x_px as f32 * 96.0 / self.dpi;
        let y = y_px as f32 * 96.0 / self.dpi;
        point_in_home_body(x, y, self.main_w(), self.content_bottom())
    }

    fn entry_for_path(&self, path: &str, fallback_name: &str) -> Entry {
        match self
            .apps
            .iter()
            .find(|a| a.launch_path.eq_ignore_ascii_case(path))
        {
            Some(a) => Entry::App(a.clone()),
            None => Entry::App(InstalledApp {
                name: fallback_name.to_string(),
                launch_path: path.to_string(),
                icon_path: None,
            }),
        }
    }

    fn pinned_apps(&self) -> Vec<InstalledApp> {
        self.prefs
            .active_page()
            .pinned
            .iter()
            .map(|p| match self.entry_for_path(&p.launch_path, &p.name) {
                Entry::App(a) => a,
                _ => unreachable!(),
            })
            .collect()
    }

    fn is_pinned(&self, path: &str) -> bool {
        self.prefs.is_pinned(path)
    }

    fn show_toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
        self.kick();
    }

    fn rebuild(&mut self) {
        self.entries.clear();
        match self.view {
            View::Home => {
                let pinned = self.pinned_apps();
                self.entries
                    .extend(pinned.into_iter().map(|a| (Section::Pinned, Entry::App(a))));
                if self.show_recent {
                    self.entries.extend(
                        self.recent
                            .iter()
                            .map(|r| (Section::Recent, Entry::Recent(r.clone()))),
                    );
                }
            }
            View::AllApps => {
                let mut apps = self.apps.clone();
                apps.sort_by_key(|a| a.name.to_lowercase());
                self.entries
                    .extend(apps.into_iter().map(|a| (Section::AllApps, Entry::App(a))));
            }
            View::Search => self.rebuild_search(),
        }
        // Search drops what would fall below the footer; Home and AllApps scroll instead.
        if self.view == View::Search {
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
    fn activate_account(&mut self) {
        self.pending = Some(Pending::Account);
        self.request_close();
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
        clamp_cursor(&self.query, &mut self.query_cursor);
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

    fn pinned_count(&self) -> usize {
        self.entries
            .iter()
            .take_while(|(s, _)| *s == Section::Pinned)
            .count()
    }

    fn pinned_row_count(&self) -> usize {
        self.pinned_count().div_ceil(self.grid_cols())
    }

    fn pinned_drop_slot_at(&self, x: f32, y: f32) -> Option<usize> {
        if self.view != View::Home {
            return None;
        }
        let rows = self.pinned_row_count();
        let tops: Vec<f32> = (0..rows).map(|row| self.pinned_row_top(row)).collect();
        pinned_drop_slot_at_tops(
            x,
            y,
            self.scroll,
            self.main_w() - PAD * 2.0,
            self.grid_cols(),
            self.pinned_count(),
            &tops,
        )
    }

    fn pinned_cell_rect(&self, slot: usize, full_w: f32) -> D2D_RECT_F {
        let cols = self.grid_cols();
        let cw = full_w / cols as f32;
        rect(
            PAD + (slot % cols) as f32 * cw,
            self.pinned_row_top(slot / cols) - self.scroll,
            cw,
            CELL_H,
        )
    }

    fn tab_layout(&self) -> Option<TabLayout> {
        self.tab_layout_at(self.effective_widget_slot())
    }

    fn tab_layout_at(&self, slot: usize) -> Option<TabLayout> {
        let page = self.prefs.active_page();
        if page.groups.is_empty() {
            return None;
        }
        let full_w = self.main_w() - PAD * 2.0;
        let strip_top = BODY_Y + slot.min(self.pinned_row_count()) as f32 * CELL_H + 12.0;
        let row_limit = (PAD + full_w - TAB_HANDLE_W - TAB_HANDLE_GAP).max(PAD + 24.0);
        let mut tabs = Vec::new();
        let mut x = PAD;
        let mut row_y = strip_top;
        for (i, group) in page.groups.iter().enumerate() {
            let w = self.tab_width(&self.group_name(i, &group.name));
            if x > PAD && x + w > row_limit {
                x = PAD;
                row_y += TAB_ROW;
            }
            tabs.push(TabGeom {
                rect: rect(x, row_y + 4.0, w, TAB_H),
                index: i,
            });
            x += w + TAB_GAP;
        }
        if x + 24.0 > row_limit && x > PAD {
            x = PAD;
            row_y += TAB_ROW;
        }
        let add = Some(rect(x, row_y + 5.0, 24.0, 24.0));
        let body_top = row_y + TAB_ROW;
        let active_idx = self
            .active_group_index()
            .unwrap_or(0)
            .min(page.groups.len() - 1);
        let active_group = &page.groups[active_idx];
        let cols = self.grid_cols();
        let rows = active_group.apps.len().div_ceil(cols).max(1);
        let tile_w = ((full_w - TAB_BODY_PAD * 2.0) / cols as f32).max(1.0);
        let body_h = TAB_BODY_PAD * 2.0 + rows as f32 * CELL_H;
        let body = rect(PAD, body_top, full_w, body_h);
        let mut tiles = Vec::new();
        for (ai, _) in active_group.apps.iter().enumerate() {
            let col = ai % cols;
            let row = ai / cols;
            tiles.push(TabTileGeom {
                rect: rect(
                    body.left + TAB_BODY_PAD + col as f32 * tile_w,
                    body.top + TAB_BODY_PAD + row as f32 * CELL_H,
                    tile_w,
                    CELL_H,
                ),
                group: active_idx,
                app: ai,
            });
        }
        Some(TabLayout {
            tabs,
            add,
            body,
            tiles,
            bottom: body.bottom,
        })
    }

    fn home_tabs_bottom(&self) -> f32 {
        let rows = self.pinned_row_count();
        let mut bottom = if rows > 0 {
            self.pinned_row_top(rows - 1) + CELL_H
        } else {
            BODY_Y
        };
        if let Some(layout) = self.tab_layout() {
            bottom = bottom.max(layout.bottom);
        }
        bottom
    }

    fn recent_header_top(&self) -> f32 {
        self.home_tabs_bottom() + 8.0
    }

    fn recent_entries_top(&self) -> f32 {
        self.recent_header_top() + HEADER_H + 4.0
    }

    fn home_content_height(&self) -> f32 {
        if !self.show_recent {
            return (self.home_tabs_bottom() - BODY_Y + 8.0).max(0.0);
        }
        let recent_count = self
            .entries
            .iter()
            .filter(|(s, _)| *s == Section::Recent)
            .count();
        let bottom = if recent_count > 0 {
            self.recent_entries_top() + recent_count.div_ceil(2) as f32 * RECENT_ROW_H
        } else if self.recent_loaded {
            self.recent_header_top() + HEADER_H * 2.0 + 8.0
        } else {
            self.home_tabs_bottom()
        };
        (bottom - BODY_Y + 8.0).max(0.0)
    }

    fn tab_at(&self, x: f32, y: f32) -> Option<usize> {
        let layout = self.tab_layout()?;
        let y = y + self.scroll;
        layout
            .tabs
            .iter()
            .find(|t| contains(&t.rect, x, y))
            .map(|t| t.index)
    }

    fn tab_body_at(&self, x: f32, y: f32) -> bool {
        let Some(layout) = self.tab_layout() else {
            return false;
        };
        contains(&layout.body, x, y + self.scroll)
    }

    fn tab_drag_order(&self, drag: &DragTab) -> Vec<usize> {
        let page = self.prefs.active_page();
        let len = page.groups.len();
        let Some(from) = page.groups.iter().position(|g| g.id == drag.group_id) else {
            return (0..len).collect();
        };
        let slot = drag.insert_slot.min(len);
        let target = if slot > from { slot - 1 } else { slot };
        reorder_preview_order(len, from, target)
    }

    fn preview_tab_tabs(&self, order: &[usize]) -> (Vec<TabGeom>, Option<D2D_RECT_F>) {
        let page = self.prefs.active_page();
        let full_w = self.main_w() - PAD * 2.0;
        let strip_top = self.widget_strip_top();
        let row_limit = (PAD + full_w - TAB_HANDLE_W - TAB_HANDLE_GAP).max(PAD + 24.0);
        let mut tabs = Vec::new();
        let mut x = PAD;
        let mut row_y = strip_top;
        for &i in order {
            let Some(group) = page.groups.get(i) else {
                continue;
            };
            let w = self.tab_width(&self.group_name(i, &group.name));
            if x > PAD && x + w > row_limit {
                x = PAD;
                row_y += TAB_ROW;
            }
            tabs.push(TabGeom {
                rect: rect(x, row_y + 4.0, w, TAB_H),
                index: i,
            });
            x += w + TAB_GAP;
        }
        if x + 24.0 > row_limit && x > PAD {
            x = PAD;
            row_y += TAB_ROW;
        }
        (tabs, Some(rect(x, row_y + 5.0, 24.0, 24.0)))
    }

    fn tab_insert_slot(&self, x: f32, y: f32) -> usize {
        let Some(layout) = self.tab_layout() else {
            return 0;
        };
        let y = y + self.scroll;
        let tabs = &layout.tabs;
        if tabs.is_empty() {
            return 0;
        }
        let mut chosen_start = 0;
        let mut chosen_end = 0;
        let mut best = f32::INFINITY;
        let mut i = 0;
        while i < tabs.len() {
            let row_cy = (tabs[i].rect.top + tabs[i].rect.bottom) * 0.5;
            let dist = (y - row_cy).abs();
            if dist < best {
                best = dist;
                chosen_start = i;
                let mut j = i;
                while j + 1 < tabs.len() && (tabs[j + 1].rect.top - tabs[i].rect.top).abs() < 1.0 {
                    j += 1;
                }
                chosen_end = j;
            }
            let row_top = tabs[i].rect.top;
            let mut j = i;
            while j + 1 < tabs.len() && (tabs[j + 1].rect.top - row_top).abs() < 1.0 {
                j += 1;
            }
            i = j + 1;
        }
        for (offset, tab) in tabs[chosen_start..=chosen_end].iter().enumerate() {
            if x < (tab.rect.left + tab.rect.right) * 0.5 {
                return chosen_start + offset;
            }
        }
        chosen_end + 1
    }

    /// Left-to-right layout; `mirror` flips it for right-to-left languages.
    fn entry_rect(&self, i: usize) -> Option<D2D_RECT_F> {
        let (section, _) = self.entries.get(i)?;
        let full_w = self.main_w() - PAD * 2.0;
        Some(match section {
            Section::Pinned => {
                let cols = self.grid_cols();
                let cw = full_w / cols as f32;
                rect(
                    PAD + (i % cols) as f32 * cw,
                    self.pinned_row_top(i / cols) - self.scroll,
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
                let top = self.recent_entries_top() - self.scroll;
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
                    self.list_w(),
                    ROW_H,
                )
            }
        })
    }

    fn mirror(&self, r: D2D_RECT_F) -> D2D_RECT_F {
        if self.lang.is_rtl() {
            D2D_RECT_F {
                left: self.width - r.right,
                right: self.width - r.left,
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
                let app = StartMenuGroupApp {
                    name: a.name.clone(),
                    launch_path: a.launch_path.clone(),
                };
                match self.prefs.toggle_pin(&app) {
                    Ok(true) => {
                        self.prefs_changed = true;
                        self.show_toast(self.lang.t("sm.pinned_toast"));
                    }
                    Ok(false) => {
                        self.prefs_changed = true;
                        self.show_toast(self.lang.t("sm.unpinned_toast"));
                    }
                    Err(_) => self.show_toast(self.lang.t("sm.group_full")),
                }
                self.rebuild();
            }
            return;
        }
        self.pending = Some(Pending::Run(entry, action));
        self.request_close();
    }

    fn request_icons(&mut self) {
        let mut wanted: Vec<(String, Option<String>)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                self.entry_rect(*i)
                    .is_some_and(|r| r.bottom >= BODY_Y - ROW_H && r.top <= self.content_bottom())
            })
            .filter_map(|(_, (_, e))| e.icon_source())
            .collect();
        if let Some(layout) = self.tab_layout() {
            if let Some(active) = self.active_group_index() {
                if let Some(group) = self.prefs.active_page().groups.get(active) {
                    for tile in &layout.tiles {
                        if let Some(app) = group.apps.get(tile.app) {
                            let r = shifted(tile.rect, -self.scroll);
                            if r.bottom >= BODY_Y && r.top <= self.content_bottom() {
                                wanted.push((app.launch_path.clone(), None));
                            }
                        }
                    }
                }
            }
        }
        wanted.extend(self.links.iter().map(|l| (l.id.clone(), None)));
        let wanted: Vec<(String, Option<String>)> = wanted
            .into_iter()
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

    fn all_apps_scroll_max(&self) -> f32 {
        (self.entries.len() as f32 * ROW_H - (self.footer_top() - BODY_Y)).max(0.0)
    }

    fn all_apps_scrollbar(&self) -> Option<(D2D_RECT_F, f32, f32)> {
        if self.view != View::AllApps {
            return None;
        }
        let visible_h = self.footer_top() - BODY_Y;
        let content_h = self.entries.len() as f32 * ROW_H;
        let max = self.all_apps_scroll_max();
        let (top, thumb_h) = scrollbar_thumb(BODY_Y, visible_h, content_h, self.scroll, max)?;
        let x = self.main_w() - 7.0;
        let hit = self.mirror(rect(x - SCROLLBAR_W * 0.5, top, SCROLLBAR_W, thumb_h));
        Some((hit, thumb_h, max))
    }

    fn scrollbar_contains(&self, x: f32, y: f32) -> bool {
        if self.view != View::AllApps || self.all_apps_scroll_max() <= 0.0 {
            return false;
        }
        let visible_h = self.footer_top() - BODY_Y;
        let content_h = self.entries.len() as f32 * ROW_H;
        let max = self.all_apps_scroll_max();
        if scrollbar_thumb(BODY_Y, visible_h, content_h, self.scroll, max).is_none() {
            return false;
        }
        let x_center = self.main_w() - 7.0;
        let x_center = if self.lang.is_rtl() {
            self.width - x_center
        } else {
            x_center
        };
        x >= x_center - SCROLLBAR_W * 0.5 - SCROLLBAR_HIT_PAD
            && x <= x_center + SCROLLBAR_W * 0.5 + SCROLLBAR_HIT_PAD
            && y >= BODY_Y
            && y <= self.footer_top()
    }

    fn begin_scrollbar_drag(&mut self, y: f32) -> bool {
        if self.view != View::AllApps || self.all_apps_scroll_max() <= 0.0 {
            return false;
        }
        let visible_h = self.footer_top() - BODY_Y;
        let content_h = self.entries.len() as f32 * ROW_H;
        let max = self.all_apps_scroll_max();
        let Some((top, thumb_h)) = scrollbar_thumb(BODY_Y, visible_h, content_h, self.scroll, max)
        else {
            return false;
        };
        let offset = if y >= top && y <= top + thumb_h {
            y - top
        } else {
            thumb_h * 0.5
        };
        self.scrollbar_drag = Some(offset);
        self.scrollbar_drag_to(y);
        true
    }

    fn scrollbar_drag_to(&mut self, y: f32) {
        let Some(offset) = self.scrollbar_drag else {
            return;
        };
        let visible_h = self.footer_top() - BODY_Y;
        let content_h = self.entries.len() as f32 * ROW_H;
        let max = self.all_apps_scroll_max();
        let Some((_, thumb_h)) = scrollbar_thumb(BODY_Y, visible_h, content_h, self.scroll, max)
        else {
            return;
        };
        let max_top = (visible_h - thumb_h).max(1.0);
        let top = (y - offset - BODY_Y).clamp(0.0, max_top);
        let target = (top / max_top * max).clamp(0.0, max);
        self.scroll_spring.set_target(target);
        self.scroll_spring.snap(target);
        self.scroll = self.scroll_spring.value;
        self.layers = None;
        self.scrollbar_last_activity = Some(Instant::now());
        self.request_icons();
    }

    fn draw_scrollbar(&mut self) {
        let alpha = self.scrollbar_alpha.value.clamp(0.0, 1.0);
        if alpha <= 0.01 {
            return;
        }
        let Some((r, _, _)) = self.all_apps_scrollbar() else {
            return;
        };
        let active = self.scrollbar_drag.is_some() || self.hover == Some(Target::Scrollbar);
        let mut color = if active {
            self.tokens.muted
        } else {
            self.tokens.border
        };
        color.a *= alpha;
        self.fill(r, SCROLLBAR_W * 0.5, color);
    }

    fn scroll_by(&mut self, delta: f32) {
        let content = match self.view {
            View::Home => {
                let viewport = (self.content_bottom() - BODY_Y).max(1.0);
                (self.home_content_height() - viewport).max(0.0)
            }
            View::AllApps => {
                (self.entries.len() as f32 * ROW_H - (self.footer_top() - BODY_Y)).max(0.0)
            }
            View::Search => return,
        };
        let Some(target) = plan_scroll(content, self.scroll_spring.target, delta) else {
            if self.scroll_spring.target != 0.0 || self.scroll != 0.0 {
                self.scroll_spring.snap(0.0);
                self.scroll = 0.0;
                self.request_icons();
            }
            return;
        };
        if self.view == View::AllApps && target != self.scroll_spring.target {
            self.scrollbar_last_activity = Some(Instant::now());
        }
        self.scroll_spring.set_target(target);
        if !self.tokens.motion.enabled {
            self.scroll_spring.snap(self.scroll_spring.target);
            self.scroll = self.scroll_spring.value;
            self.request_icons();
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
                Section::Pinned => self.grid_cols(),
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
        self.commit_rename();
        self.commit_page_rename();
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
        self.apply_pose_inner(true);
    }

    fn apply_pose_deferred(&mut self) {
        self.apply_pose_inner(false);
    }

    fn apply_pose_inner(&mut self, commit: bool) {
        let pose = self.pose();
        if self.applied_pose == Some(pose) {
            return;
        }
        let (scale, offset, opacity) = pose;
        let k = self.dpi / 96.0;
        let (w, h) = (self.w_px as f32, self.height * k);
        let offset_px = offset * k;
        let applied = if commit {
            self.surface.set_visual_transform_and_opacity(
                scale,
                scale,
                w * 0.5,
                h,
                0.0,
                offset_px,
                opacity,
            )
        } else {
            self.surface.set_visual_transform_and_opacity_deferred(
                scale,
                scale,
                w * 0.5,
                h,
                0.0,
                offset_px,
                opacity,
            )
        };
        // Only a pose that reached the window is remembered, so a failed one is tried again.
        self.applied_pose = match applied {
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
        self.scroll = 0.0;
        self.scroll_spring.snap(0.0);
        self.rename_group = None;
        self.commit_page_rename();
        self.last_title_click = None;
        self.drag = None;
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
        self.scrollbar_last_activity = None;
        self.scrollbar_alpha.snap(0.0);
    }

    fn link_rect(&self, i: usize) -> D2D_RECT_F {
        self.mirror(rect(
            self.main_w() + 8.0,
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
            self.page_spring.snap(1.0);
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
            None => pointer_target(self.hover, self.focus_visible, self.selected, self.view),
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
            let clip = rect(0.0, BODY_Y, self.width, self.footer_top() - BODY_Y);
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
        if self.view == View::Home {
            if let Some(layout) = self.tab_layout() {
                for tile in &layout.tiles {
                    let r = Some(self.mirror(shifted(tile.rect, -self.scroll)));
                    self.draw_glow_at(Target::TabApp(tile.group, tile.app), r);
                }
            }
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
        let in_list = matches!(self.view, View::Home | View::AllApps) && self.side_focus.is_none();
        let top = if in_list { y - self.scroll } else { y };
        let r = self.pressed_rect(
            self.side_focus
                .map_or(Target::Entry(self.selected), Target::Link),
            rect(x, top, w, h),
        );
        if in_list {
            let bottom = if self.view == View::Home {
                self.content_bottom()
            } else {
                self.footer_top()
            };
            let clip = self.mirror(rect(0.0, BODY_Y, self.main_w(), (bottom - BODY_Y).max(0.0)));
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
        if self.resize_drag.is_some() {
            self.handle_resize_move(self.hwnd);
        }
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
        content |= motion.step_spring(&mut self.page_spring, dt);
        content |= motion.step_spring(&mut self.press, dt);
        if motion.step_spring(&mut self.scroll_spring, dt)
            || self.scroll != self.scroll_spring.value
        {
            self.scroll = self.scroll_spring.value;
            self.request_icons();
            content = true;
        }
        for pos in self.reorder_springs.values_mut() {
            if pos.delay > 0.0 {
                pos.delay -= dt;
                if pos.delay > 0.0 {
                    content = true;
                    continue;
                }
                if motion.enabled {
                    pos.x.set_target(pos.target_x);
                    pos.y.set_target(pos.target_y);
                } else {
                    pos.x.snap(pos.target_x);
                    pos.y.snap(pos.target_y);
                }
            }
            content |= motion.step_spring(&mut pos.x, dt);
            content |= motion.step_spring(&mut pos.y, dt);
        }
        // Toast and drag overlay are painted live, never cached in hover snapshots.
        let had_toast = self.toast.is_some();
        let page_drag_hover = match &self.drag {
            Some(DragState::App(d)) if d.active => d.page_hover,
            _ => None,
        };
        if let Some((target, since)) = page_drag_hover {
            let current = self.prefs.active_page_index();
            if target != current {
                content = true;
                if since.elapsed().as_millis() >= PAGER_HOVER_SWITCH_MS {
                    let dir = if target > current { 1 } else { -1 };
                    self.set_page_index(target, dir);
                    if let Some(DragState::App(d)) = self.drag.as_mut() {
                        d.page_hover = None;
                        d.drop_slot = None;
                    }
                }
            }
        }
        let recent = scrollbar_recent(self.scrollbar_last_activity, now);
        let sb_wanted = scrollbar_should_show(
            self.view == View::AllApps,
            self.all_apps_scroll_max() > 0.0,
            self.scrollbar_drag.is_some(),
            self.hover == Some(Target::Scrollbar),
            recent,
        );
        if self.view == View::AllApps && recent {
            content = true;
        }
        let sb_target = if sb_wanted { 1.0 } else { 0.0 };
        if motion.enabled {
            self.scrollbar_alpha.set_target(sb_target);
            content |= motion.step_spring(&mut self.scrollbar_alpha, dt);
        } else {
            self.scrollbar_alpha.snap(sb_target);
        }
        // In the results a passing pointer also marks rows, so they are always painted whole.
        let only_highlight = !content
            && self.view != View::Search
            && !had_toast
            && self.drag.is_none()
            && self.scrollbar_drag.is_none()
            && self.resize_drag.is_none();
        content |= self.glow.is_moving();
        content |= motion.step_spring(&mut self.pill_alpha, dt);
        for spring in &mut self.pill {
            content |= motion.step_spring(spring, dt);
        }

        let toast_active = self
            .toast
            .as_ref()
            .is_some_and(|(_, started)| started.elapsed().as_millis() < TOAST_MS);
        if !toast_active {
            self.toast = None;
        }
        // Also on the step that settles a spring: that position still has to be drawn.
        if only_highlight {
            self.render_highlight();
        } else {
            self.render();
        }
        self.apply_pose();
        self.animating = opening || content || toast_active;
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

    /// Rounded top corners, square bottom, single fill pass for the active tab.
    fn fill_top_rounded(&self, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let rad = radius.min(w * 0.5).min(h * 0.5);
        if h <= rad {
            self.fill(r, rad, color);
            return;
        }
        let clip = rect(r.left, r.top, w, h - rad);
        unsafe {
            self.surface
                .d2d_ctx
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        self.fill(r, rad, color);
        unsafe {
            self.surface.d2d_ctx.PopAxisAlignedClip();
        }
        self.fill(rect(r.left, r.bottom - rad, w, rad), 0.0, color);
    }

    /// Rounded tab cap open along the bottom so it joins the tab body border.
    fn tab_cap_path(&self, r: D2D_RECT_F, radius: f32) -> Option<ID2D1PathGeometry> {
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let rad = radius.min(w * 0.5).min(h * 0.5);
        let point = |x: f32, y: f32| D2D_POINT_2F { x, y };
        let arc = |p: D2D_POINT_2F, rad: f32| D2D1_ARC_SEGMENT {
            point: p,
            size: D2D_SIZE_F {
                width: rad,
                height: rad,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        unsafe {
            let factory = self.surface.d2d_ctx.GetFactory().ok()?;
            let geometry = factory.CreatePathGeometry().ok()?;
            let sink = geometry.Open().ok()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            sink.BeginFigure(point(r.left, r.bottom), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(point(r.left, r.top + rad));
            if rad > 0.0 {
                let seg = arc(point(r.left + rad, r.top), rad);
                sink.AddArc(&seg);
            }
            sink.AddLine(point(r.right - rad, r.top));
            if rad > 0.0 {
                let seg = arc(point(r.right, r.top + rad), rad);
                sink.AddArc(&seg);
            }
            sink.AddLine(point(r.right, r.bottom));
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close().ok()?;
            drop(sink);
            Some(geometry)
        }
    }

    /// Rounded-rect path with per-corner radii (TL, TR, BR, BL). `cut_top` leaves the top
    /// border open between its two x coordinates so the connected tab hides the seam.
    fn rounded_tab_path(
        &self,
        r: D2D_RECT_F,
        radii: [f32; 4],
        cut_top: Option<(f32, f32)>,
    ) -> Option<ID2D1PathGeometry> {
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let max_r = (w * 0.5).min(h * 0.5);
        let [tl, tr, br, bl] = radii.map(|v| v.clamp(0.0, max_r));
        let point = |x: f32, y: f32| D2D_POINT_2F { x, y };
        let arc = |p: D2D_POINT_2F, rad: f32| D2D1_ARC_SEGMENT {
            point: p,
            size: D2D_SIZE_F {
                width: rad,
                height: rad,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        unsafe {
            let factory = self.surface.d2d_ctx.GetFactory().ok()?;
            let geometry = factory.CreatePathGeometry().ok()?;
            let sink = geometry.Open().ok()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            let (start, begin) = match cut_top {
                None => (point(r.left + tl, r.top), D2D1_FIGURE_BEGIN_FILLED),
                Some((a, b)) => {
                    let a = a.clamp(r.left + tl, r.right - tr);
                    let b = b.clamp(a, r.right - tr);
                    (point(b, r.top), D2D1_FIGURE_BEGIN_HOLLOW)
                }
            };
            sink.BeginFigure(start, begin);
            sink.AddLine(point(r.right - tr, r.top));
            if tr > 0.0 {
                let seg = arc(point(r.right, r.top + tr), tr);
                sink.AddArc(&seg);
            }
            sink.AddLine(point(r.right, r.bottom - br));
            if br > 0.0 {
                let seg = arc(point(r.right - br, r.bottom), br);
                sink.AddArc(&seg);
            }
            sink.AddLine(point(r.left + bl, r.bottom));
            if bl > 0.0 {
                let seg = arc(point(r.left, r.bottom - bl), bl);
                sink.AddArc(&seg);
            }
            sink.AddLine(point(r.left, r.top + tl));
            if tl > 0.0 {
                let seg = arc(point(r.left + tl, r.top), tl);
                sink.AddArc(&seg);
            }
            match cut_top {
                None => sink.EndFigure(D2D1_FIGURE_END_CLOSED),
                Some((a, _)) => {
                    let a = a.clamp(r.left + tl, r.right - tr);
                    if a > r.left + tl {
                        sink.AddLine(point(a, r.top));
                    }
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                }
            }
            sink.Close().ok()?;
            drop(sink);
            Some(geometry)
        }
    }

    fn text_width(&self, text: &str, size: f32, weight: FontWeight) -> f32 {
        self.surface
            .create_font_ex(size, weight, TextAlign::Leading, self.lang.is_rtl())
            .map(|font| self.surface.measure_text_width(text, &font))
            .unwrap_or(0.0)
    }

    fn caret_x(
        &self,
        text: &str,
        cursor: usize,
        r: D2D_RECT_F,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
    ) -> f32 {
        let cursor = cursor.min(text.chars().count());
        let full = self.text_width(text, size, weight);
        let prefix = self.text_width(&text_prefix(text, cursor), size, weight);
        match align {
            TextAlign::Center => {
                let cx = (r.left + r.right) * 0.5;
                if self.lang.is_rtl() {
                    cx + full * 0.5 - prefix
                } else {
                    cx - full * 0.5 + prefix
                }
            }
            _ => {
                if self.lang.is_rtl() {
                    r.right - prefix
                } else {
                    r.left + prefix
                }
            }
        }
    }

    fn cursor_from_click(
        &self,
        text: &str,
        x: f32,
        r: D2D_RECT_F,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
    ) -> usize {
        let count = text.chars().count();
        let mut best = 0;
        let mut best_dist = f32::INFINITY;
        for i in 0..=count {
            let cx = self.caret_x(text, i, r, size, weight, align);
            let dist = (cx - x).abs();
            if dist < best_dist {
                best_dist = dist;
                best = i;
            }
        }
        best
    }

    fn draw_text_caret(&self, x: f32, cy: f32) {
        let color = color_with_alpha(self.tokens.accent, 0.95);
        if let Ok(brush) = self.surface.get_or_create_brush(color) {
            unsafe {
                self.surface.d2d_ctx.DrawLine(
                    D2D_POINT_2F { x, y: cy - 7.5 },
                    D2D_POINT_2F { x, y: cy + 7.5 },
                    &brush,
                    1.5,
                    None,
                );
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
        let panel = rect(0.5, 0.5, self.width - 1.0, self.height - 1.0);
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
        let page_arrived = self.page_spring.value;
        let (pdx, pdy) = if self.view == View::Home {
            (
                self.page_from.0 * (1.0 - page_arrived),
                self.page_from.1 * (1.0 - page_arrived),
            )
        } else {
            (0.0, 0.0)
        };
        let main = self.mirror(rect(
            0.0,
            HEADER_Y - 4.0,
            self.main_w(),
            self.height - HEADER_Y,
        ));
        unsafe {
            self.surface
                .d2d_ctx
                .SetTransform(&Matrix3x2::translation(dx + pdx, dy + pdy));
        }
        {
            let _fade = self.surface.push_opacity_layer(arrived, main);
            if self.view == View::Home && page_arrived < 1.0 {
                let _page_fade = self.surface.push_opacity_layer(page_arrived, main);
                self.draw_home();
            } else {
                match self.view {
                    View::Home => self.draw_home(),
                    View::AllApps => self.draw_all_apps(),
                    View::Search => self.draw_search(),
                }
            }
        }
        unsafe {
            self.surface
                .d2d_ctx
                .SetTransform(&Matrix3x2::translation(dx, dy));
        }
        if self.view == View::Home {
            let _fade = self.surface.push_opacity_layer(arrived, main);
            self.draw_view_toggle_button();
            self.draw_pager();
        }
        unsafe {
            self.surface.d2d_ctx.SetTransform(&Matrix3x2::identity());
        }
        self.draw_side();
        self.draw_toast();
        self.draw_drag_overlay();
    }

    fn grid_label(&self, text: &str, cell: D2D_RECT_F) {
        let label = rect(
            cell.left + 6.0,
            cell.top + 51.0,
            (cell.right - cell.left - 12.0).max(1.0),
            32.0,
        );
        if let Ok(brush) = self.surface.get_or_create_brush(self.tokens.text) {
            if let Ok(font) = self.surface.create_font_ex(
                glass_core::T_CAPTION,
                FontWeight::Regular,
                TextAlign::Center,
                self.lang.is_rtl(),
            ) {
                self.surface
                    .draw_text_wrapped_centered_ellipsis(text, &font, label, &brush);
            }
        }
    }

    fn search_field_rect(&self) -> D2D_RECT_F {
        self.mirror(rect(PAD, PAD, self.main_w() - PAD * 2.0, SEARCH_H))
    }

    fn page_title_text_rect(&self, header_w: f32) -> D2D_RECT_F {
        self.mirror(rect(
            PAD + 8.0,
            HEADER_Y,
            (header_w - 16.0).max(1.0),
            HEADER_H,
        ))
    }

    fn set_query_cursor_from_x(&mut self, x: f32) {
        let field = self.search_field_rect();
        let text_rect = search_field_text_rect(field, self.lang.is_rtl(), !self.query.is_empty());
        self.query_cursor = self.cursor_from_click(
            &self.query,
            x,
            text_rect,
            self.tokens.typography.body,
            FontWeight::Regular,
            TextAlign::Leading,
        );
    }

    fn set_page_title_cursor_from_x(&mut self, x: f32) {
        let header_w = (self.main_w() - PAD * 2.0) - 140.0;
        let text_rect = self.page_title_text_rect(header_w);
        let Some(rn) = self.rename_page.as_ref() else {
            return;
        };
        let cursor = self.cursor_from_click(
            &rn.buffer,
            x,
            text_rect,
            glass_core::T_SECONDARY,
            FontWeight::SemiBold,
            TextAlign::Leading,
        );
        if let Some(rn) = self.rename_page.as_mut() {
            rn.cursor = cursor;
        }
    }

    fn renaming_tab_index(&self) -> Option<usize> {
        let rn = self.rename_group.as_ref()?;
        self.prefs
            .active_page()
            .groups
            .iter()
            .position(|g| g.id == rn.group_id)
    }

    fn tab_label_rect(&self, index: usize) -> Option<D2D_RECT_F> {
        let layout = self.tab_layout()?;
        let tab = layout.tabs.iter().find(|t| t.index == index)?;
        let r = self.mirror(shifted(tab.rect, -self.scroll));
        Some(rect(
            r.left + 4.0,
            r.top + 3.5,
            (r.right - r.left - 8.0).max(1.0),
            20.0,
        ))
    }

    fn set_tab_cursor_from_x(&mut self, index: usize, x: f32) {
        let Some(label_rect) = self.tab_label_rect(index) else {
            return;
        };
        let weight = if self.active_group_index() == Some(index) {
            FontWeight::SemiBold
        } else {
            FontWeight::Medium
        };
        let Some(rn) = self.rename_group.as_ref() else {
            return;
        };
        let cursor = self.cursor_from_click(
            &rn.buffer,
            x,
            label_rect,
            glass_core::T_SECONDARY,
            weight,
            TextAlign::Center,
        );
        if let Some(rn) = self.rename_group.as_mut() {
            rn.cursor = cursor;
        }
    }
    fn search_field(&mut self) {
        let field = self.search_field_rect();
        let state = ControlState {
            hovered: self.hover == Some(Target::Clear),
            ..ControlState::normal()
        };
        let clear = draw_search_field_editing(
            &self.surface,
            field,
            &self.query,
            self.query_cursor,
            self.lang.t("start.search_placeholder"),
            self.search_focused,
            true,
            state,
            &self.tokens,
            1.0,
            self.lang.is_rtl(),
        );
        self.hits.push((field, Target::SearchField));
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

    fn stroke_round(&self, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F, width: f32) {
        if let Ok(brush) = self.surface.get_or_create_brush(color) {
            let rounded = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                self.surface
                    .d2d_ctx
                    .DrawRoundedRectangle(&rounded, &brush, width, None);
            }
        }
    }

    fn draw_tab_layout(&mut self, layout: &TabLayout) {
        let scroll = self.scroll;
        let active = self.active_group_index();
        let page = self.prefs.active_page().clone();
        let self_rename = self.rename_group.clone();
        let drag_tab_target = self.drag_tab_target();
        let drag_body_target = self.drag_body_target();
        let active_page_id = self.prefs.active_page().id.clone();
        let app_drag = match &self.drag {
            Some(DragState::App(d)) if d.active && d.source_page == active_page_id => {
                Some((d.source, d.drop_slot, d.launch_path.clone()))
            }
            _ => None,
        };
        let tab_dragging = matches!(&self.drag, Some(DragState::Tab(t)) if t.active);
        let tab_order = match &self.drag {
            Some(DragState::Tab(t)) if t.active => self.tab_drag_order(t),
            _ => (0..page.groups.len()).collect(),
        };
        let (visual_tabs, visual_add) = if tab_dragging {
            self.preview_tab_tabs(&tab_order)
        } else {
            (layout.tabs.clone(), layout.add)
        };
        let block_dragging = matches!(&self.drag, Some(DragState::TabBlock(b)) if b.active);
        let block_dy = self.block_drag_offset();
        let body_color = neutral_gray(0.50);
        let mut active_tab: Option<(D2D_RECT_F, usize)> = None;
        for tab in &visual_tabs {
            let Some(group) = page.groups.get(tab.index) else {
                continue;
            };
            let content = self.mirror(shifted(tab.rect, block_dy));
            let key = format!("tab:{}", group.id);
            let animated = self.reorder_rect_tracking(key, content, block_dragging);
            let r = shifted(animated, -scroll);
            if active == Some(tab.index) {
                active_tab = Some((r, tab.index));
                continue;
            }
            let hovered = self.hover == Some(Target::Tab(tab.index));
            let drop_target = drag_tab_target == Some(tab.index);
            let pill = rect(
                r.left,
                r.top,
                r.right - r.left,
                (r.bottom - r.top - 3.0).max(1.0),
            );
            self.fill(pill, 8.0, neutral_gray(if hovered { 0.44 } else { 0.32 }));
            self.stroke_round(
                pill,
                8.0,
                if drop_target {
                    color_with_alpha(self.tokens.accent, 0.95)
                } else {
                    self.tokens.border
                },
                if drop_target { 1.5 } else { 1.0 },
            );
            let label_rect = rect(
                r.left + 8.0,
                r.top + 3.5,
                (r.right - r.left - 16.0).max(1.0),
                20.0,
            );
            let label = match &self_rename {
                Some(rn) if rn.group_id == group.id => rn.buffer.clone(),
                _ => self.group_name(tab.index, &group.name),
            };
            self.tab_label(
                &label,
                FontWeight::Medium,
                label_rect,
                if hovered {
                    self.tokens.text
                } else {
                    self.tokens.text_secondary
                },
            );
            if let Some(rn) = &self_rename {
                if rn.group_id == group.id {
                    let cx = self.caret_x(
                        &rn.buffer,
                        rn.cursor,
                        label_rect,
                        glass_core::T_SECONDARY,
                        FontWeight::Medium,
                        TextAlign::Center,
                    );
                    self.draw_text_caret(cx, (label_rect.top + label_rect.bottom) * 0.5);
                }
            }
            self.hits.push((r, Target::Tab(tab.index)));
        }
        if let Some(add) = visual_add {
            let add_target = self.mirror(shifted(add, block_dy));
            let add_anim =
                self.reorder_rect_tracking("tabadd".to_string(), add_target, block_dragging);
            let r = shifted(add_anim, -scroll);
            let hovered = self.hover == Some(Target::TabAdd);
            self.fill(r, 7.0, neutral_gray(if hovered { 0.44 } else { 0.32 }));
            self.stroke_round(r, 7.0, self.tokens.border, 1.0);
            self.text(
                "+",
                glass_core::T_BODY,
                FontWeight::SemiBold,
                TextAlign::Center,
                rect(r.left, r.top + 2.0, r.right - r.left, 18.0),
                if hovered {
                    self.tokens.text
                } else {
                    self.tokens.text_secondary
                },
            );
            self.hits.push((r, Target::TabAdd));
        }
        let handle_target = self.mirror(shifted(self.tab_handle_rect(), block_dy));
        let handle_anim =
            self.reorder_rect_tracking("tabhandle".to_string(), handle_target, block_dragging);
        let r = shifted(handle_anim, -scroll);
        if self.show_tab_block_handle() {
            let hot = self.hover == Some(Target::TabBlockGrip)
                || matches!(self.drag, Some(DragState::TabBlock(_)));
            self.fill(r, 7.0, neutral_gray(if hot { 0.44 } else { 0.32 }));
            if hot {
                self.stroke_round(r, 7.0, color_with_alpha(self.tokens.accent, 0.55), 1.0);
            }
            let color = color_with_alpha(self.tokens.text_secondary, if hot { 0.95 } else { 0.70 });
            let gx = r.left + (r.right - r.left - 6.0) * 0.5;
            let gy = r.top + (r.bottom - r.top - 10.0) * 0.5;
            for row in 0..3 {
                for col in 0..2 {
                    self.fill(
                        rect(gx + col as f32 * 4.0, gy + row as f32 * 4.0, 2.0, 2.0),
                        1.0,
                        color,
                    );
                }
            }
            self.hits.push((r, Target::TabBlockGrip));
        }
        let body_target = self.mirror(shifted(layout.body, block_dy));
        let body_animated =
            self.reorder_rect_tracking("tabbody".to_string(), body_target, block_dragging);
        let body = shifted(body_animated, -scroll);
        let active_drop = active_tab
            .as_ref()
            .is_some_and(|(_, index)| drag_body_target || drag_tab_target == Some(*index));
        let body_border = if active_drop {
            color_with_alpha(self.tokens.accent, 0.95)
        } else {
            self.tokens.border
        };
        let body_border_w = if active_drop { 1.5 } else { 1.0 };
        let gap = active_tab.map(|(r, _)| (r.left, r.right));
        let top_left = if gap.is_some_and(|(a, _)| a <= body.left + 0.5) {
            0.0
        } else {
            TAB_BODY_R
        };
        let body_radii = [top_left, TAB_BODY_R, TAB_BODY_R, TAB_BODY_R];
        if let Some(geometry) = self.rounded_tab_path(body, body_radii, None) {
            if let Ok(brush) = self.surface.get_or_create_brush(body_color) {
                unsafe {
                    self.surface
                        .d2d_ctx
                        .FillGeometry(&geometry, &brush, None::<&ID2D1Brush>);
                }
            }
        }
        if let Some(geometry) = self.rounded_tab_path(body, body_radii, gap) {
            if let Ok(brush) = self.surface.get_or_create_brush(body_border) {
                unsafe {
                    self.surface
                        .d2d_ctx
                        .DrawGeometry(&geometry, &brush, body_border_w, None);
                }
            }
        }
        if let Some((r, index)) = active_tab {
            let active_rect = rect(r.left, r.top, r.right - r.left, (body.top - r.top).max(1.0));
            self.fill_top_rounded(active_rect, 8.0, body_color);
            if active_drop {
                if let Some(geometry) = self.tab_cap_path(active_rect, 8.0) {
                    if let Ok(brush) = self.surface.get_or_create_brush(body_border) {
                        unsafe {
                            self.surface.d2d_ctx.DrawGeometry(
                                &geometry,
                                &brush,
                                body_border_w,
                                None,
                            );
                        }
                    }
                }
            }
            if let Some(group) = page.groups.get(index) {
                let label_rect = rect(
                    r.left + 8.0,
                    r.top + 3.5,
                    (r.right - r.left - 16.0).max(1.0),
                    20.0,
                );
                let label = match &self_rename {
                    Some(rn) if rn.group_id == group.id => rn.buffer.clone(),
                    _ => self.group_name(index, &group.name),
                };
                self.tab_label(&label, FontWeight::SemiBold, label_rect, self.tokens.text);
                if let Some(rn) = &self_rename {
                    if rn.group_id == group.id {
                        let cx = self.caret_x(
                            &rn.buffer,
                            rn.cursor,
                            label_rect,
                            glass_core::T_SECONDARY,
                            FontWeight::SemiBold,
                            TextAlign::Center,
                        );
                        self.draw_text_caret(cx, (label_rect.top + label_rect.bottom) * 0.5);
                    }
                }
            }
            self.hits.push((r, Target::Tab(index)));
        }
        let tile_group = layout.tiles.first().map(|t| t.group);
        let tile_order = tile_group
            .and_then(|g| page.groups.get(g))
            .map(|group| {
                let len = group.apps.len();
                match app_drag.as_ref() {
                    Some((AppSource::Tab(src_group, from), Some(DropSlot::Group(to)), _))
                        if Some(*src_group) == tile_group && active == tile_group =>
                    {
                        reorder_preview_order(len, *from, *to)
                    }
                    _ => (0..len).collect(),
                }
            })
            .unwrap_or_default();
        for (slot, tile) in layout.tiles.iter().enumerate() {
            let Some(group) = page.groups.get(tile.group) else {
                continue;
            };
            let Some(&app_index) = tile_order.get(slot) else {
                continue;
            };
            let Some(app) = group.apps.get(app_index) else {
                continue;
            };
            let entry = self.entry_for_path(&app.launch_path, &app.name);
            let content = self.mirror(shifted(tile.rect, block_dy));
            let key = format!("t:{}:{}", group.id, app.launch_path);
            let cols = self.grid_cols();
            let animated = if block_dragging {
                self.reorder_rect_tracking(key, content, true)
            } else {
                let delay = if matches!(app_drag, Some((AppSource::Tab(..), _, _))) {
                    row_stagger_delay(slot / cols)
                } else {
                    0.0
                };
                self.reorder_rect_delayed(key, content, delay)
            };
            let cell = shifted(animated, -scroll);
            let cx = (cell.left + cell.right) * 0.5;
            let target = Target::TabApp(tile.group, app_index);
            let dragging_this = app_drag.as_ref().is_some_and(|(source, _, path)| {
                matches!(source, AppSource::Tab(g, _) if *g == tile.group)
                    && path.eq_ignore_ascii_case(&app.launch_path)
            });
            if dragging_this {
                continue;
            }
            let icon_r = rect(cx - 18.0, cell.top + 12.0, 36.0, 36.0);
            self.icon(&entry, self.pressed_rect(target, icon_r));
            self.grid_label(&entry.name(self.lang), cell);
            self.hits.push((cell, target));
        }
    }

    fn draw_pager(&mut self) {
        if !self.pager_visible() {
            return;
        }
        let pages = self.prefs.pages.len();
        let current = self.prefs.active_page_index();
        let drag_hover_page = match &self.drag {
            Some(DragState::App(d)) if d.active => d.page_hover.map(|(i, _)| i),
            _ => None,
        };
        let cx = self.main_w() * 0.5;
        let cy = self.footer_top() - 14.0;
        let half = (pages.saturating_sub(1) as f32) * 7.0;
        let prev = rect(cx - half - 30.0, cy - 11.0, 22.0, 22.0);
        let next = rect(cx + half + 8.0, cy - 11.0, 22.0, 22.0);
        for (target, r, hovered) in [
            (Target::PagePrev, prev, self.hover == Some(Target::PagePrev)),
            (Target::PageNext, next, self.hover == Some(Target::PageNext)),
        ] {
            if hovered {
                self.fill(r, 6.0, color_with_alpha(self.tokens.text, 0.07));
            }
            let color = color_with_alpha(self.tokens.text, if hovered { 1.0 } else { 0.55 });
            let center_x = (r.left + r.right) * 0.5;
            let center_y = (r.top + r.bottom) * 0.5;
            let drawn = if target == Target::PagePrev {
                draw_vec_chevron_left(&self.surface, center_x, center_y, 14.0, color)
            } else {
                draw_vec_chevron_right(&self.surface, center_x, center_y, 14.0, color)
            };
            if let Err(e) = drawn {
                log_msg(
                    LogLevel::Warn,
                    "start",
                    &format!("Cannot draw pager arrow: {e}"),
                );
            }
            self.hits.push((r, target));
        }
        for i in 0..pages {
            let dx = cx + (i as f32 - (pages - 1) as f32 * 0.5) * 14.0;
            let hovered = self.hover == Some(Target::PageDot(i)) || drag_hover_page == Some(i);
            let active = i == current;
            let radius = if active { 4.5 } else { 3.0 };
            let color = color_with_alpha(
                self.tokens.text,
                if active {
                    1.0
                } else if hovered {
                    0.70
                } else {
                    0.36
                },
            );
            self.fill(
                rect(dx - radius, cy - radius, radius * 2.0, radius * 2.0),
                radius,
                color,
            );
            self.hits
                .push((rect(dx - 9.0, cy - 9.0, 18.0, 18.0), Target::PageDot(i)));
        }
    }

    fn draw_view_toggle_button(&mut self) {
        self.button(
            rect(self.main_w() - PAD - 132.0, HEADER_Y - 2.0, 132.0, 28.0),
            self.lang.t("start.all_apps"),
            Target::ViewToggle,
        );
    }

    fn draw_home(&mut self) {
        let full_w = self.main_w() - PAD * 2.0;
        let header_w = full_w - 140.0;
        if self.rename_page.is_some() {
            self.fill(
                rect(PAD, HEADER_Y, header_w, HEADER_H),
                6.0,
                color_with_alpha(self.tokens.text, 0.07),
            );
            self.stroke_round(
                rect(PAD, HEADER_Y, header_w, HEADER_H),
                6.0,
                color_with_alpha(self.tokens.text, 0.22),
                1.0,
            );
            let text_rect = self.page_title_text_rect(header_w);
            if let Some(rn) = &self.rename_page {
                if !rn.buffer.is_empty() {
                    self.text(
                        &rn.buffer,
                        glass_core::T_SECONDARY,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        text_rect,
                        self.tokens.text_secondary,
                    );
                }
                let cx = self.caret_x(
                    &rn.buffer,
                    rn.cursor,
                    text_rect,
                    glass_core::T_SECONDARY,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                );
                self.draw_text_caret(cx, HEADER_Y + HEADER_H * 0.5);
            }
        } else {
            let title = self.page_title();
            self.text(
                &title,
                glass_core::T_SECONDARY,
                FontWeight::SemiBold,
                TextAlign::Leading,
                self.page_title_text_rect(header_w),
                self.tokens.text_secondary,
            );
        }
        self.hits.push((
            self.mirror(rect(PAD, HEADER_Y, header_w, HEADER_H)),
            Target::PageTitle,
        ));
        if self.apps.is_empty() && self.entries.is_empty() {
            self.note(
                self.lang.t("common.loading"),
                rect(PAD, BODY_Y + 8.0, full_w, HEADER_H),
            );
        }
        let viewport_bottom = self.content_bottom();
        let clip = self.mirror(rect(0.0, BODY_Y, self.main_w(), viewport_bottom - BODY_Y));
        unsafe {
            self.surface
                .d2d_ctx
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let first_hit = self.hits.len();
        if let Some(layout) = self.tab_layout() {
            self.draw_tab_layout(&layout);
        }
        if self.show_recent && self.recent_loaded && self.recent.is_empty() {
            let top = self.recent_header_top() - self.scroll;
            self.header(self.section_title(Section::Recent), PAD, top, full_w);
            self.note(
                self.lang.t("logo.no_recent"),
                rect(PAD, top + HEADER_H + 4.0, full_w, HEADER_H),
            );
        }
        let pinned_total = self
            .entries
            .iter()
            .take_while(|(s, _)| *s == Section::Pinned)
            .count();
        let active_page_id = self.prefs.active_page().id.clone();
        let app_drag = match &self.drag {
            Some(DragState::App(d)) if d.active && d.source_page == active_page_id => {
                Some((d.source, d.drop_slot, d.launch_path.clone()))
            }
            _ => None,
        };
        let cross_page_pinned_slot = match &self.drag {
            Some(DragState::App(d)) if d.active && d.source_page != active_page_id => {
                match d.drop_slot {
                    Some(DropSlot::Pinned(idx)) => Some(idx),
                    _ => None,
                }
            }
            _ => None,
        };
        let pinned_order = match app_drag.as_ref() {
            Some((AppSource::Pinned, Some(DropSlot::Pinned(to)), path)) => {
                let from = self.entries[..pinned_total].iter().position(
                    |(_, e)| matches!(e, Entry::App(a) if a.launch_path.eq_ignore_ascii_case(path)),
                );
                from.map(|from| reorder_preview_order(pinned_total, from, *to))
                    .unwrap_or_else(|| (0..pinned_total).collect())
            }
            _ => (0..pinned_total).collect(),
        };
        let mut recent_header = false;
        for i in 0..self.entries.len() {
            let slot = if self.entries[i].0 == Section::Pinned {
                pinned_order.iter().position(|&orig| orig == i).unwrap_or(i)
            } else {
                i
            };
            let Some(r) = self.entry_rect(slot) else {
                continue;
            };
            if r.bottom <= BODY_Y || r.top >= viewport_bottom {
                continue;
            }
            match self.entries[i].0 {
                Section::Pinned => {
                    let Some((_, entry)) = self.entries.get(i).cloned() else {
                        continue;
                    };
                    let Some(path) = (match &entry {
                        Entry::App(a) => Some(a.launch_path.as_str()),
                        _ => None,
                    }) else {
                        continue;
                    };
                    let content = self.mirror(shifted(r, self.scroll));
                    let key = format!("p:{path}");
                    let row = slot / self.grid_cols();
                    let delay = if matches!(app_drag.as_ref(), Some((AppSource::Pinned, _, _))) {
                        row_stagger_delay(row)
                    } else {
                        0.0
                    };
                    let animated = self.reorder_rect_delayed(key, content, delay);
                    let shown = shifted(animated, -self.scroll);
                    let dragging_this = app_drag.as_ref().is_some_and(|(source, _, drag_path)| {
                        matches!(source, AppSource::Pinned) && drag_path.eq_ignore_ascii_case(path)
                    });
                    if dragging_this {
                        continue;
                    }
                    let (rise, alpha) = self.reveal(slot / self.grid_cols());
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
                    self.grid_label(&entry.name(self.lang), cell);
                    self.hits.push((shown, Target::Entry(i)));
                }
                _ => {
                    if !recent_header {
                        recent_header = true;
                        self.header(
                            self.section_title(Section::Recent),
                            PAD,
                            self.recent_header_top() - self.scroll,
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
        unsafe {
            self.surface.d2d_ctx.PopAxisAlignedClip();
        }
        let bottom = viewport_bottom;
        for (r, _) in &mut self.hits[first_hit..] {
            r.top = r.top.max(BODY_Y);
            r.bottom = r.bottom.min(bottom);
        }
        let pinned_slot_highlight = match app_drag.as_ref() {
            Some((AppSource::Tab(..), Some(DropSlot::Pinned(idx)), _)) => Some(*idx),
            _ => cross_page_pinned_slot,
        };
        if let Some(idx) = pinned_slot_highlight {
            let cell = self.pinned_cell_rect(idx, full_w);
            if cell.bottom > BODY_Y && cell.top < bottom {
                let r = self.mirror(rect(
                    cell.left + 4.0,
                    cell.top + 4.0,
                    (cell.right - cell.left - 8.0).max(1.0),
                    (cell.bottom - cell.top - 8.0).max(1.0),
                ));
                self.fill(r, 10.0, color_with_alpha(self.tokens.accent, 0.14));
                self.stroke_round(r, 10.0, color_with_alpha(self.tokens.accent, 0.85), 1.5);
            }
        }
    }

    fn draw_all_apps(&mut self) {
        let full_w = self.main_w() - PAD * 2.0;
        self.header(
            self.section_title(Section::AllApps),
            PAD,
            HEADER_Y,
            full_w - 140.0,
        );
        self.button(
            rect(self.main_w() - PAD - 132.0, HEADER_Y - 2.0, 132.0, 28.0),
            self.lang.t("start.back"),
            Target::ViewToggle,
        );
        let clip = self.mirror(rect(0.0, BODY_Y, self.main_w(), self.footer_top() - BODY_Y));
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
        self.draw_scrollbar();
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
                self.header(
                    self.section_title(section),
                    PAD,
                    r.top - HEADER_H,
                    self.list_w(),
                );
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
                    rect(PAD, r.bottom + 4.0, self.list_w(), HEADER_H),
                );
            }
        }

        let pane_x = PAD + self.list_w() + 12.0;
        let pane_w = (self.main_w() - PAD - pane_x).max(60.0);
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
        let edge = self.mirror(rect(self.main_w(), 0.0, SIDE_W, self.height));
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
            self.mirror(rect(
                self.main_w() + (SIDE_W - AVATAR) * 0.5,
                PAD,
                AVATAR,
                AVATAR,
            )),
            &user,
        );
        self.text(
            &user,
            glass_core::T_TITLE,
            FontWeight::SemiBold,
            TextAlign::Center,
            self.mirror(rect(
                self.main_w() + 8.0,
                PAD + AVATAR + 12.0,
                SIDE_W - 16.0,
                22.0,
            )),
            self.tokens.text,
        );
        self.hits.push((
            self.mirror(rect(
                self.main_w() + 8.0,
                PAD - 4.0,
                SIDE_W - 16.0,
                AVATAR + 12.0 + 22.0 + 8.0,
            )),
            Target::Account,
        ));

        let links = self.links();
        for (i, link) in links.iter().enumerate() {
            let hit = self.link_rect(i);
            if hit.bottom > self.height - PAD - POWER_BAND {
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
            let icon_x = self.main_w() + 16.0;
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

        let cx = self.main_w() + SIDE_W * 0.5;
        let cy = self.height - PAD - POWER_R;
        let hit = self.mirror(rect(
            cx - POWER_R,
            cy - POWER_R,
            POWER_R * 2.0,
            POWER_R * 2.0,
        ));
        let hot = self.hover == Some(Target::Power);
        let pressed = self.pressed == Some(Target::Power);
        let plate = self.pressed_rect(Target::Power, hit);
        let fill_alpha = if pressed && hot {
            0.10
        } else if hot {
            0.07
        } else {
            0.0
        };
        if fill_alpha > 0.0 {
            self.fill(
                plate,
                POWER_R,
                color_with_alpha(self.tokens.text, fill_alpha),
            );
        }
        let _ = draw_vec_power(
            &self.surface,
            (hit.left + hit.right) * 0.5,
            (hit.top + hit.bottom) * 0.5,
            POWER_GLYPH,
            self.tokens.text,
        );
        self.hits.push((hit, Target::Power));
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

    fn commit_rename(&mut self) {
        let Some(rn) = self.rename_group.take() else {
            return;
        };
        if self.prefs.set_group_name(&rn.group_id, &rn.buffer) {
            self.prefs_changed = true;
            self.rebuild();
        }
    }

    fn page_title(&self) -> String {
        let page = self.prefs.active_page();
        if page.name.is_empty() {
            self.lang.t("start.pinned").to_string()
        } else {
            page.name.clone()
        }
    }

    fn begin_rename_page(&mut self) {
        let page = self.prefs.active_page();
        let title = self.page_title();
        self.rename_group = None;
        self.rename_page = Some(RenameState::new(page.id.clone(), title));
        self.kick();
    }

    fn commit_page_rename(&mut self) {
        let Some(rn) = self.rename_page.take() else {
            return;
        };
        let clean =
            glass_core::sanitize_start_menu_name(&rn.buffer, MAX_START_MENU_PAGE_NAME_CHARS);
        let stored = if clean == self.lang.t("start.pinned") {
            ""
        } else {
            rn.buffer.as_str()
        };
        let before = self
            .prefs
            .pages
            .iter()
            .find(|p| p.id == rn.group_id)
            .map(|p| p.name.clone());
        if self.prefs.set_page_name(&rn.group_id, stored) {
            let after = self
                .prefs
                .pages
                .iter()
                .find(|p| p.id == rn.group_id)
                .map(|p| p.name.clone());
            if before != after {
                self.prefs_changed = true;
            }
        }
    }

    fn group_name(&self, index: usize, stored: &str) -> String {
        visible_group_label(stored, index + 1, self.lang.t("sm.group_label"))
    }

    fn tab_width(&self, label: &str) -> f32 {
        let max_w = (self.main_w() - PAD * 2.0).max(TAB_MIN_W);
        let measured = self
            .surface
            .create_font_ex(
                glass_core::T_SECONDARY,
                FontWeight::Medium,
                TextAlign::Center,
                self.lang.is_rtl(),
            )
            .map(|font| self.surface.measure_text_width(label, &font))
            .unwrap_or_else(|_| label.chars().count() as f32 * 6.9);
        tab_pill_width(measured, max_w)
    }

    fn tab_label(&self, label: &str, weight: FontWeight, rect: D2D_RECT_F, color: D2D1_COLOR_F) {
        if label.is_empty() {
            return;
        }
        let Ok(font) = self.surface.create_font_ex(
            glass_core::T_SECONDARY,
            weight,
            TextAlign::Center,
            self.lang.is_rtl(),
        ) else {
            return;
        };
        let Ok(brush) = self.surface.get_or_create_brush(color) else {
            return;
        };
        self.surface
            .draw_text_single_line_centered_ellipsis(label, &font, rect, &brush);
    }

    fn begin_rename_group(&mut self, group_id: &str) {
        let page = self.prefs.active_page();
        let Some((index, group)) = page
            .groups
            .iter()
            .enumerate()
            .find(|(_, g)| g.id == group_id)
        else {
            return;
        };
        let name = self.group_name(index, &group.name);
        self.rename_page = None;
        self.last_title_click = None;
        self.rename_group = Some(RenameState::new(group_id.to_string(), name));
        self.kick();
    }

    fn select_tab(&mut self, index: usize) {
        let Some(id) = self
            .prefs
            .active_page()
            .groups
            .get(index)
            .map(|g| g.id.clone())
        else {
            return;
        };
        if self.prefs.active_page().active_group != id {
            self.prefs.active_page_mut().active_group = id;
            self.prefs_changed = true;
            self.rebuild();
        }
    }

    fn add_tab_group(&mut self) {
        if self.prefs.active_page().groups.len() >= MAX_START_MENU_GROUPS {
            self.show_toast(self.lang.t("sm.max_tabs"));
            return;
        }
        if let Some(id) = self.prefs.add_empty_group() {
            self.prefs_changed = true;
            self.rebuild();
            self.begin_rename_group(&id);
        }
    }

    fn delete_tab_group(&mut self, index: usize) {
        let Some(id) = self
            .prefs
            .active_page()
            .groups
            .get(index)
            .map(|g| g.id.clone())
        else {
            return;
        };
        if self.prefs.remove_group(&id) {
            self.prefs_changed = true;
            self.rebuild();
        }
    }

    fn add_page_action(&mut self) {
        if self.prefs.pages.len() >= MAX_START_MENU_PAGES {
            self.show_toast(self.lang.t("sm.max_pages"));
            return;
        }
        if self.prefs.add_page().is_some() {
            self.prefs_changed = true;
            self.scroll = 0.0;
            self.scroll_spring.snap(0.0);
            self.rebuild();
        }
    }

    fn delete_page_action(&mut self) {
        if self.prefs.remove_active_page() {
            self.prefs_changed = true;
            self.scroll = 0.0;
            self.scroll_spring.snap(0.0);
            self.rebuild();
        }
    }

    fn switch_page(&mut self, delta: i32) {
        let pages = self.prefs.pages.len();
        if pages <= 1 {
            return;
        }
        let current = self.prefs.active_page_index();
        let next = (current as i32 + delta).rem_euclid(pages as i32) as usize;
        self.set_page_index(next, delta.signum());
    }

    fn set_page_index(&mut self, index: usize, direction: i32) {
        let Some(id) = self.prefs.pages.get(index).map(|p| p.id.clone()) else {
            return;
        };
        if self.prefs.set_active_page(&id) {
            self.prefs_changed = true;
            self.scroll = 0.0;
            self.scroll_spring.snap(0.0);
            self.rename_group = None;
            self.rename_page = None;
            self.last_title_click = None;
            self.rebuild();
            self.hover = None;
            self.glow = HoverFade::default();
            self.pressed = None;
            if direction != 0 && self.tokens.motion.enabled {
                self.page_from = page_slide_from(direction, self.lang.is_rtl());
                self.page_spring.snap(0.0);
                self.page_spring.set_target(1.0);
            } else {
                self.page_from = (0.0, 0.0);
                self.page_spring.snap(1.0);
            }
        }
    }

    fn reorder_rect(&mut self, key: String, target: D2D_RECT_F) -> D2D_RECT_F {
        self.reorder_rect_delayed(key, target, 0.0)
    }

    fn reorder_rect_tracking(
        &mut self,
        key: String,
        target: D2D_RECT_F,
        track: bool,
    ) -> D2D_RECT_F {
        let animated = self.reorder_rect(key.clone(), target);
        if !track {
            return animated;
        }
        if let Some(pos) = self.reorder_springs.get_mut(&key) {
            pos.x.snap(target.left);
            pos.y.snap(target.top);
            pos.target_x = target.left;
            pos.target_y = target.top;
            pos.delay = 0.0;
        }
        target
    }
    fn reorder_rect_delayed(&mut self, key: String, target: D2D_RECT_F, delay: f32) -> D2D_RECT_F {
        let motion = self.tokens.motion;
        let config = motion.snappy_preset(true);
        let current = self
            .reorder_springs
            .entry(key)
            .or_insert_with(|| ReorderPos {
                x: Spring::new(target.left, config),
                y: Spring::new(target.top, config),
                target_x: target.left,
                target_y: target.top,
                delay: 0.0,
            });
        let changed = (current.target_x - target.left).abs() > 0.01
            || (current.target_y - target.top).abs() > 0.01;
        if changed {
            current.target_x = target.left;
            current.target_y = target.top;
            if motion.enabled && delay > 0.0 {
                current.delay = delay;
            } else if motion.enabled {
                current.delay = 0.0;
                current.x.set_target(target.left);
                current.y.set_target(target.top);
            } else {
                current.delay = 0.0;
                current.x.snap(target.left);
                current.y.snap(target.top);
            }
        }
        D2D_RECT_F {
            left: current.x.value,
            top: current.y.value,
            right: current.x.value + (target.right - target.left),
            bottom: current.y.value + (target.bottom - target.top),
        }
    }

    fn reorder_slot_at(&self, source: AppSource, x: f32, y: f32) -> Option<DropSlot> {
        match source {
            AppSource::Pinned => {
                if self.view != View::Home {
                    return None;
                }
                (0..self.pinned_count()).find_map(|slot| {
                    self.entry_rect(slot)
                        .is_some_and(|r| contains(&self.mirror(r), x, y))
                        .then_some(DropSlot::Pinned(slot))
                })
            }
            AppSource::Tab(group, _) => {
                if let Some(idx) = self.pinned_drop_slot_at(x, y) {
                    return Some(DropSlot::Pinned(idx));
                }
                if self.active_group_index() != Some(group) {
                    return None;
                }
                let layout = self.tab_layout()?;
                layout.tiles.iter().find_map(|tile| {
                    let visual = shifted(self.mirror(tile.rect), -self.scroll);
                    contains(&visual, x, y).then_some(DropSlot::Group(tile.app))
                })
            }
        }
    }

    fn drag_tab_target(&self) -> Option<usize> {
        match &self.drag {
            Some(DragState::App(d)) if d.active => self.tab_at(d.x, d.y),
            _ => None,
        }
    }

    fn drag_body_target(&self) -> bool {
        match &self.drag {
            Some(DragState::App(d)) if d.active => self.tab_body_at(d.x, d.y),
            _ => false,
        }
    }

    fn drag_update(&mut self, x: f32, y: f32) -> bool {
        let Some(drag) = self.drag.as_mut() else {
            return false;
        };
        match drag {
            DragState::App(d) => {
                d.x = x;
                d.y = y;
                if !d.active {
                    let dist = ((x - d.start_x).powi(2) + (y - d.start_y).powi(2)).sqrt();
                    if dist >= DRAG_THRESHOLD {
                        d.active = true;
                    }
                }
            }
            DragState::TabBlock(b) => {
                b.y = y;
                if !b.active && (y - b.start_y).abs() >= DRAG_THRESHOLD {
                    b.active = true;
                }
            }
            DragState::Tab(t) => {
                t.x = x;
                t.y = y;
                if !t.active {
                    let dist = ((x - t.start_x).powi(2) + (y - t.start_y).powi(2)).sqrt();
                    if dist >= DRAG_THRESHOLD {
                        t.active = true;
                    }
                }
            }
        }
        let app_drag = match &self.drag {
            Some(DragState::App(d)) if d.active => {
                Some((d.source, d.source_page.clone(), d.page_hover))
            }
            _ => None,
        };
        if let Some((source, source_page, page_hover)) = app_drag {
            let active_id = self.prefs.active_page().id.clone();
            let pager_target = self.pager_page_target_at(x, y);
            let slot = if pager_target.is_some() {
                None
            } else if source_page == active_id {
                self.reorder_slot_at(source, x, y)
            } else {
                self.pinned_drop_slot_at(x, y).map(DropSlot::Pinned)
            };
            if let Some(DragState::App(d)) = self.drag.as_mut() {
                d.page_hover = match pager_target {
                    Some(target) => match page_hover {
                        Some((i, since)) if i == target => Some((i, since)),
                        _ => Some((target, Instant::now())),
                    },
                    None => None,
                };
                d.drop_slot = slot;
            }
        }
        let block_active = matches!(&self.drag, Some(DragState::TabBlock(b)) if b.active);
        if block_active {
            let slot = self.block_slot_at_y(y);
            if let Some(DragState::TabBlock(b)) = self.drag.as_mut() {
                b.slot = slot;
            }
        }
        let tab_active = matches!(&self.drag, Some(DragState::Tab(t)) if t.active);
        if tab_active {
            let slot = self.tab_insert_slot(x, y);
            if let Some(DragState::Tab(t)) = self.drag.as_mut() {
                t.insert_slot = slot;
            }
        }
        true
    }

    fn activate_tab_app(&mut self, group: usize, app: usize) {
        self.run_tab_app_action(group, app, Action::Open);
    }
    fn run_tab_app_action(&mut self, group: usize, app: usize, action: Action) {
        let Some(app) = self
            .prefs
            .active_page()
            .groups
            .get(group)
            .and_then(|g| g.apps.get(app))
            .cloned()
        else {
            return;
        };
        let entry = self.entry_for_path(&app.launch_path, &app.name);
        self.pending = Some(Pending::Run(entry, action));
        self.request_close();
    }
    fn remove_tab_app(&mut self, group: usize, app: usize) {
        let Some((group_id, launch_path)) =
            self.prefs.active_page().groups.get(group).and_then(|g| {
                g.apps
                    .get(app)
                    .map(|a| (g.id.clone(), a.launch_path.clone()))
            })
        else {
            return;
        };
        if self.prefs.remove_group_app(&group_id, &launch_path) {
            self.prefs_changed = true;
            self.rebuild();
        }
    }

    fn finish_drag_drop(&mut self, drag: DragState, x: f32, y: f32) {
        match drag {
            DragState::TabBlock(b) if b.active => {
                let slot = b.slot.min(self.pinned_row_count());
                if self.prefs.set_tabs_row(Some(slot)) {
                    self.prefs_changed = true;
                }
                self.rebuild();
            }
            DragState::App(d) if d.active => {
                let active_id = self.prefs.active_page().id.clone();
                if d.source_page != active_id {
                    let page = self.prefs.active_page().clone();
                    let to_group = self
                        .tab_at(x, y)
                        .and_then(|idx| page.groups.get(idx).map(|g| g.id.clone()))
                        .or_else(|| {
                            if self.tab_body_at(x, y) {
                                self.active_group_index()
                                    .and_then(|idx| page.groups.get(idx).map(|g| g.id.clone()))
                            } else {
                                None
                            }
                        });
                    let changed = match to_group {
                        Some(gid) => self.prefs.move_app_to_page_group(
                            &d.source_page,
                            d.source_group.as_deref(),
                            &d.launch_path,
                            &active_id,
                            &gid,
                        ),
                        None => {
                            let idx = self.pinned_drop_slot_at(x, y).unwrap_or(page.pinned.len());
                            self.prefs.move_app_to_page_pinned(
                                &d.source_page,
                                d.source_group.as_deref(),
                                &d.launch_path,
                                &active_id,
                                idx,
                            )
                        }
                    };
                    if changed {
                        self.prefs_changed = true;
                        self.rebuild();
                    }
                    return;
                }
                let page = self.prefs.active_page().clone();
                if let Some(to) = d.drop_slot {
                    let changed = match (d.source, to) {
                        (AppSource::Pinned, DropSlot::Pinned(to)) => {
                            self.prefs.reorder_pinned(&d.launch_path, to)
                        }
                        (AppSource::Tab(group, _), DropSlot::Group(to)) => {
                            if self.active_group_index() != Some(group) {
                                false
                            } else {
                                page.groups.get(group).is_some_and(|g| {
                                    self.prefs.reorder_group_app(&g.id, &d.launch_path, to)
                                })
                            }
                        }
                        (AppSource::Tab(group, _), DropSlot::Pinned(to)) => {
                            page.groups.get(group).is_some_and(|g| {
                                self.prefs
                                    .move_group_app_to_pinned(&g.id, &d.launch_path, to)
                            })
                        }
                        (AppSource::Pinned, DropSlot::Group(_)) => false,
                    };
                    if changed {
                        self.prefs_changed = true;
                        self.rebuild();
                    }
                    return;
                }
                if let Some(target_idx) = self.tab_at(x, y) {
                    let Some(target) = page.groups.get(target_idx) else {
                        return;
                    };
                    let changed = match d.source {
                        AppSource::Pinned => {
                            self.prefs.move_pinned_to_group(&d.launch_path, &target.id)
                        }
                        AppSource::Tab(from, _) => {
                            if from == target_idx {
                                false
                            } else {
                                let from_id = page
                                    .groups
                                    .get(from)
                                    .map(|g| g.id.clone())
                                    .unwrap_or_default();
                                self.prefs.move_group_app_to_group(
                                    &from_id,
                                    &d.launch_path,
                                    &target.id,
                                )
                            }
                        }
                    };
                    if changed {
                        self.prefs_changed = true;
                        self.rebuild();
                    } else if !matches!(d.source, AppSource::Tab(from, _) if from == target_idx) {
                        self.show_toast(self.lang.t("sm.group_full"));
                    }
                } else if self.tab_body_at(x, y) {
                    if let Some(active) = self.active_group_index() {
                        let Some(target) = page.groups.get(active) else {
                            return;
                        };
                        let changed = match d.source {
                            AppSource::Pinned => {
                                self.prefs.move_pinned_to_group(&d.launch_path, &target.id)
                            }
                            AppSource::Tab(from, _) if from != active => {
                                let from_id = page
                                    .groups
                                    .get(from)
                                    .map(|g| g.id.clone())
                                    .unwrap_or_default();
                                self.prefs.move_group_app_to_group(
                                    &from_id,
                                    &d.launch_path,
                                    &target.id,
                                )
                            }
                            AppSource::Tab(_, _) => false,
                        };
                        if changed {
                            self.prefs_changed = true;
                            self.rebuild();
                        } else if !matches!(d.source, AppSource::Tab(from, _) if from == active) {
                            self.show_toast(self.lang.t("sm.group_full"));
                        }
                    }
                }
            }
            DragState::Tab(t) if t.active => {
                let slot = self.tab_insert_slot(x, y);
                let from = self
                    .prefs
                    .active_page()
                    .groups
                    .iter()
                    .position(|g| g.id == t.group_id);
                if let Some(from) = from {
                    let target = if slot > from { slot - 1 } else { slot };
                    if self.prefs.reorder_group(&t.group_id, target) {
                        self.prefs_changed = true;
                        self.rebuild();
                    }
                }
            }
            _ => {}
        }
    }

    fn begin_resize(&mut self, hwnd: HWND, edge: ResizeEdge) -> bool {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        let panel_h_px = ((self.height * self.dpi / 96.0).round() as i32).max(1);
        self.resize_drag = Some(ResizeDrag {
            edge,
            start_cursor_px: (pt.x, pt.y),
            start_rect_px: (self.x_px, self.y_px, self.w_px, panel_h_px),
            dpi: self.dpi,
            inset_px: self.inset_px,
            work_px: self.work_px,
        });
        self.drag = None;
        self.pressed = None;
        self.hover = None;
        self.rename_group = None;
        unsafe {
            let _ = SetCapture(hwnd);
        }
        self.kick();
        true
    }

    fn handle_resize_move(&mut self, hwnd: HWND) {
        let Some(drag) = self.resize_drag else {
            return;
        };
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return;
        }
        let dx = pt.x - drag.start_cursor_px.0;
        let dy = pt.y - drag.start_cursor_px.1;
        let (sx, sy, sw, sh) = drag.start_rect_px;
        let mut left = sx;
        let mut top = sy;
        let mut right = sx + sw;
        let mut bottom = sy + sh;
        if drag.edge.has_left() {
            left = sx + dx;
        }
        if drag.edge.has_right() {
            right = sx + sw + dx;
        }
        if drag.edge.has_top() {
            top = sy + dy;
        }
        if drag.edge.has_bottom() {
            bottom = sy + sh + dy;
        }
        let scale = drag.dpi / 96.0;
        let (wl, wt, wr, wb) = drag.work_px;
        let margin_px = (12.0 * scale).round() as i32;
        let bottom_limit = wb - drag.inset_px - margin_px;
        let cap_w = ((START_MENU_MAX_WIDTH * scale).round() as i32).max(1);
        let cap_h = ((START_MENU_MAX_HEIGHT * scale).round() as i32).max(1);
        let min_w = ((START_MENU_MIN_WIDTH * scale).round() as i32).min(cap_w);
        let min_h = ((START_MENU_MIN_HEIGHT * scale).round() as i32).min(cap_h);
        if drag.edge.has_left() {
            left = left.clamp(right - cap_w, right - min_w).max(wl);
        } else if drag.edge.has_right() {
            right = right.clamp(left + min_w, left + cap_w).min(wr);
        }
        if drag.edge.has_top() {
            top = top.clamp(bottom - cap_h, bottom - min_h).max(wt);
        } else if drag.edge.has_bottom() {
            bottom = bottom
                .clamp(top + min_h, top + cap_h)
                .min(bottom_limit)
                .max(top + min_h);
        }
        let new_w = (right - left).max(1);
        let panel_h = (bottom - top).max(1);
        let panel_h_px = ((self.height * scale).round() as i32).max(1);
        if new_w == self.w_px && panel_h == panel_h_px && left == self.x_px && top == self.y_px {
            return;
        }
        let slide_px = (CARD_ENTER_SLIDE_DIP * scale).round() as i32;
        self.x_px = left;
        self.y_px = top;
        self.w_px = new_w;
        self.width = new_w as f32 * 96.0 / drag.dpi;
        self.height = panel_h as f32 * 96.0 / drag.dpi;
        self.h_px = panel_h + slide_px;
        self.size_changed = true;
        self.layers = None;
        self.applied_pose = None;
        if let Err(e) = self
            .surface
            .resize(new_w.max(1) as u32, self.h_px.max(1) as u32, self.dpi)
        {
            log_msg(LogLevel::Warn, "start", &format!("Cannot resize: {e}"));
        }
        if let Err(e) = unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                left,
                top,
                new_w,
                self.h_px,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        } {
            log_msg(LogLevel::Warn, "start", &format!("Cannot place: {e}"));
        }
        let max_scroll = (self.home_content_height() - (self.content_bottom() - BODY_Y)).max(0.0);
        if self.scroll_spring.target > max_scroll {
            self.scroll_spring.set_target(max_scroll);
        }
        self.apply_pose_deferred();
    }

    fn finish_resize(&mut self) {
        if self.resize_drag.is_some() {
            self.handle_resize_move(self.hwnd);
            self.resize_drag = None;
            self.pressed = None;
            self.hover = None;
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }

    fn draw_toast(&self) {
        let Some((text, started)) = &self.toast else {
            return;
        };
        let elapsed = started.elapsed().as_millis();
        if elapsed >= TOAST_MS {
            return;
        }
        let fade = ((TOAST_MS - elapsed) as f32 / 220.0).clamp(0.0, 1.0);
        let w =
            (text.chars().count() as f32 * 6.6 + 36.0).clamp(80.0, (self.width - 32.0).max(80.0));
        let h = 36.0;
        let r = rect((self.width - w) * 0.5, self.height - 24.0 - h, w, h);
        self.fill(
            self.mirror(r),
            h * 0.5,
            color_with_alpha(self.tokens.pill_glass_bg, 0.92 * fade),
        );
        self.stroke_round(
            self.mirror(r),
            h * 0.5,
            color_with_alpha(self.tokens.border, fade),
            1.0,
        );
        self.text(
            text,
            glass_core::T_BODY,
            FontWeight::Regular,
            TextAlign::Center,
            self.mirror(rect(
                r.left + 12.0,
                r.top + 7.0,
                r.right - r.left - 24.0,
                20.0,
            )),
            color_with_alpha(self.tokens.text, fade),
        );
    }

    fn draw_drag_overlay(&self) {
        let Some(drag) = &self.drag else {
            return;
        };
        match drag {
            DragState::App(d) if d.active => {
                let entry = self.entry_for_path(&d.launch_path, &d.name);
                let gx = (d.x - 38.0).clamp(4.0, (self.width - 80.0).max(4.0));
                let gy = (d.y - 58.0).clamp(4.0, (self.height - 92.0).max(4.0));
                let r = self.mirror(rect(gx, gy, 76.0, 88.0));
                self.fill(r, 12.0, color_with_alpha(self.tokens.pill_glass_bg, 0.95));
                self.stroke_round(r, 12.0, self.tokens.border, 1.0);
                let cx = (r.left + r.right) * 0.5;
                self.icon(&entry, rect(cx - 19.0, r.top + 10.0, 38.0, 38.0));
                self.text(
                    &entry.name(self.lang),
                    glass_core::T_CAPTION,
                    FontWeight::Regular,
                    TextAlign::Center,
                    rect(r.left + 4.0, r.top + 54.0, r.right - r.left - 8.0, 24.0),
                    self.tokens.text,
                );
            }
            DragState::Tab(t) if t.active => {
                let w = self.tab_width(&t.name);
                let gx = (t.x - w * 0.5).clamp(4.0, (self.width - w - 4.0).max(4.0));
                let gy = (t.y - 32.0).clamp(4.0, (self.height - 32.0).max(4.0));
                let r = self.mirror(rect(gx, gy, w, 26.0));
                self.fill(r, 8.0, color_with_alpha(self.tokens.pill_glass_bg, 0.96));
                self.stroke_round(r, 8.0, self.tokens.border, 1.0);
                self.tab_label(
                    &t.name,
                    FontWeight::Medium,
                    rect(r.left + 8.0, r.top + 4.0, (w - 16.0).max(1.0), 18.0),
                    self.tokens.text,
                );
            }
            _ => {}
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
        if self.scrollbar_contains(x, y) {
            return Some(Target::Scrollbar);
        }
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

/// Opens the Start menu and runs it until it closes. `fallback_pins` seed the base page when no
/// Start Menu preferences file exists and `pins` is empty.
#[allow(clippy::too_many_arguments)]
pub fn show_start(
    theme: &ThemeConfig,
    lang: UiLang,
    pins: &[String],
    fallback_pins: Vec<String>,
    start_menu: &StartMenuConfig,
    show_power: PowerMenuFn,
    dock_inset_dip: f32,
) -> StartResult {
    let none = || StartResult {
        outcome: StartOutcome::None,
        updated_size: None,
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

    let initial_pins: Vec<String> = if pins.is_empty() {
        fallback_pins
    } else {
        pins.to_vec()
    };
    let prefs = StartMenuPrefs::load_or_create_with_pins(&initial_pins);
    let Some(state) = create_state(theme, lang, prefs, start_menu, show_power, dock_inset_dip)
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
    if state.prefs_changed {
        if let Err(e) = state.prefs.save_atomic() {
            log_msg(
                LogLevel::Error,
                "start",
                &format!("Cannot save Start Menu preferences: {e}"),
            );
        }
    }
    let pending = state.pending.take();
    let result = StartResult {
        outcome: state.outcome,
        updated_size: state.size_changed.then_some((state.width, state.height)),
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
        Some(Pending::Account) => launch_app("ms-settings:yourinfo", ""),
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

fn start_menu_monitor(cfg: &StartMenuConfig) -> glass_gfx::MonitorBounds {
    match cfg.monitor_mode {
        DockMonitorMode::Follow => monitor_from_cursor(),
        DockMonitorMode::Primary => monitor_from_point(POINT::default()),
        DockMonitorMode::Specific => {
            let monitors = enumerate_monitors();
            let idx = glass_core::resolve_dock_monitor_index(
                cfg.monitor_mode,
                cfg.monitor_index,
                monitors.len(),
            );
            monitors
                .get(idx)
                .map(|m| {
                    monitor_from_point(POINT {
                        x: m.rect.left + (m.rect.right - m.rect.left) / 2,
                        y: m.rect.top + (m.rect.bottom - m.rect.top) / 2,
                    })
                })
                .unwrap_or_else(|| monitor_from_point(POINT::default()))
        }
    }
}

/// Physical monitor rect where the Start Menu opens for `cfg`.
pub fn start_menu_monitor_rect(cfg: &StartMenuConfig) -> RECT {
    start_menu_monitor(cfg).rect
}

fn create_state(
    theme: &ThemeConfig,
    lang: UiLang,
    prefs: StartMenuPrefs,
    start_menu: &StartMenuConfig,
    show_power: PowerMenuFn,
    dock_inset_dip: f32,
) -> Option<StartState> {
    let mon = start_menu_monitor(start_menu);
    let work = mon.work_rect;
    let inset = (dock_inset_dip * mon.dpi / 96.0).round() as i32;
    let req_w = start_menu
        .width
        .clamp(START_MENU_MIN_WIDTH, START_MENU_MAX_WIDTH);
    let req_h = start_menu
        .height
        .clamp(START_MENU_MIN_HEIGHT, START_MENU_MAX_HEIGHT);
    // A screen too small for the panel gets all of it at a smaller scale, not a cut one.
    let fit_w = (work.right - work.left) as f32 * 96.0 / req_w;
    let fit_h = (work.bottom - work.top - inset) as f32 * 96.0 / MIN_HEIGHT;
    let dpi = mon.dpi.min(fit_w).min(fit_h).max(48.0);
    let px = |dip: f32| (dip * dpi / 96.0).round() as i32;
    let margin = px(12.0);
    let w_px = px(req_w).min(work.right - work.left);
    let panel_h_px = px(req_h)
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
            width: w_px as f32 * 96.0 / dpi,
            height: panel_h_px as f32 * 96.0 / dpi,
            x_px,
            y_px,
            w_px,
            h_px,
            work_px: (work.left, work.top, work.right, work.bottom),
            inset_px: inset,
            view: View::Home,
            query: String::new(),
            query_cursor: 0,
            apps,
            apps_rev,
            prefs,
            prefs_changed: false,
            size_locked: start_menu.size_locked,
            show_recent: start_menu.show_recent,
            size_changed: false,
            recent: Vec::new(),
            recent_loaded: false,
            index_off: false,
            tasks: Vec::new(),
            links: Vec::new(),
            picture: None,
            side_focus: None,
            search_focused: false,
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
            page_spring: Spring::new(1.0, morph),
            page_from: (0.0, 0.0),
            pill: [Spring::new(0.0, snappy); 4],
            pill_at_once: false,
            pill_alpha: Spring::new(0.0, snappy),
            glow: HoverFade::default(),
            by_pointer: false,
            focus_visible: false,
            pressed: None,
            press: Spring::new(1.0, snappy),
            scroll_spring: Spring::new(0.0, snappy),
            scrollbar_drag: None,
            scrollbar_alpha: Spring::new(0.0, snappy),
            scrollbar_last_activity: None,
            tracking_mouse: false,
            rename_page: None,
            last_title_click: None,
            rename_group: None,
            drag: None,
            pointer: None,
            reorder_springs: HashMap::new(),
            resize_drag: None,
            toast: None,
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

fn tab_app_menu(hwnd: HWND, x_px: i32, y_px: i32, group_idx: usize, app_idx: usize) {
    let Some(lang) = with_state(|st| {
        st.commit_rename();
        st.lang
    }) else {
        return;
    };
    let entries = vec![
        PopoverEntry::Item {
            id: 1,
            label: lang.t("common.open_verb").to_string(),
            danger: false,
        },
        PopoverEntry::Item {
            id: 2,
            label: lang.t("lp.run_admin").to_string(),
            danger: false,
        },
        PopoverEntry::Item {
            id: 3,
            label: lang.t("lp.open_location").to_string(),
            danger: false,
        },
        PopoverEntry::Item {
            id: 4,
            label: lang.t("start.unpin").to_string(),
            danger: false,
        },
    ];
    let Some(chosen) = popup(hwnd, x_px, y_px, entries) else {
        return;
    };
    with_state(|st| {
        match chosen {
            1 => st.run_tab_app_action(group_idx, app_idx, Action::Open),
            2 => st.run_tab_app_action(group_idx, app_idx, Action::Admin),
            3 => st.run_tab_app_action(group_idx, app_idx, Action::Location),
            4 => st.remove_tab_app(group_idx, app_idx),
            _ => {}
        }
        st.refresh();
    });
}
/// Asks before a delete that takes pinned apps with it. Call with no state borrow held.
fn confirm_delete(hwnd: HWND, label_key: &'static str, name: &str) -> bool {
    let Some((lang, theme)) = with_state(|s| {
        s.render();
        (s.lang, s.theme.clone())
    }) else {
        return false;
    };
    let label = lang.t(label_key);
    let title = if name.is_empty() {
        label.to_string()
    } else {
        format!("{label}: {name}")
    };
    IN_POPUP.set(true);
    let confirmed = show_macos_confirm_dialog(&ConfirmDialogOptions {
        icon: ConfirmDialogIcon::AppQuit,
        title: &title,
        message: lang.t("sm.delete_lost"),
        confirm_label: label,
        cancel_label: lang.t("common.cancel"),
        danger: true,
        rtl: lang.is_rtl(),
        theme: &theme,
    });
    IN_POPUP.set(false);
    force_foreground_window(hwnd);
    confirmed
}

fn tab_menu(hwnd: HWND, x_px: i32, y_px: i32, group_idx: usize) {
    let Some(lang) = with_state(|st| {
        st.commit_rename();
        st.lang
    }) else {
        return;
    };
    let entries = vec![
        PopoverEntry::Item {
            id: 1,
            label: lang.t("sm.rename_tab").into(),
            danger: false,
        },
        PopoverEntry::Separator,
        PopoverEntry::Item {
            id: 2,
            label: lang.t("sm.delete_tab").into(),
            danger: true,
        },
    ];
    let Some(chosen) = popup(hwnd, x_px, y_px, entries) else {
        return;
    };
    if chosen == 2 {
        // `Some` only when the group holds apps: an empty one goes without a question.
        let lost = with_state(|st| {
            let group = st.prefs.active_page().groups.get(group_idx)?;
            (!group.apps.is_empty()).then(|| group.name.clone())
        })
        .flatten();
        if lost.is_some_and(|name| !confirm_delete(hwnd, "sm.delete_tab", &name)) {
            return;
        }
    }
    with_state(|st| {
        match chosen {
            1 => {
                if let Some(id) = st
                    .prefs
                    .active_page()
                    .groups
                    .get(group_idx)
                    .map(|g| g.id.clone())
                {
                    st.begin_rename_group(&id);
                }
            }
            2 => st.delete_tab_group(group_idx),
            _ => {}
        }
        st.refresh();
    });
}

fn home_menu(hwnd: HWND, x_px: i32, y_px: i32) {
    let Some((lang, can_delete)) = with_state(|st| {
        st.commit_rename();
        (st.lang, st.prefs.pages.len() > 1)
    }) else {
        return;
    };
    let mut entries = vec![
        PopoverEntry::Item {
            id: 1,
            label: lang.t("sm.add_tab_group").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: 2,
            label: lang.t("sm.add_page").into(),
            danger: false,
        },
    ];
    if can_delete {
        entries.push(PopoverEntry::Separator);
        entries.push(PopoverEntry::Item {
            id: 3,
            label: lang.t("sm.delete_page").into(),
            danger: true,
        });
    }
    let Some(chosen) = popup(hwnd, x_px, y_px, entries) else {
        return;
    };
    if chosen == 3 {
        let lost = with_state(|st| {
            let page = st.prefs.active_page();
            let has_apps =
                !page.pinned.is_empty() || page.groups.iter().any(|g| !g.apps.is_empty());
            has_apps.then(|| page.name.clone())
        })
        .flatten();
        if lost.is_some_and(|name| !confirm_delete(hwnd, "sm.delete_page", &name)) {
            return;
        }
    }
    with_state(|st| {
        match chosen {
            1 => st.add_tab_group(),
            2 => st.add_page_action(),
            3 => st.delete_page_action(),
            _ => {}
        }
        st.refresh();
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
                    if let Some(rn) = st.rename_page.as_mut() {
                        insert_char_at(
                            &mut rn.buffer,
                            &mut rn.cursor,
                            c,
                            MAX_START_MENU_PAGE_NAME_CHARS,
                        );
                        st.refresh();
                        return;
                    }
                    if let Some(rn) = st.rename_group.as_mut() {
                        insert_char_at(
                            &mut rn.buffer,
                            &mut rn.cursor,
                            c,
                            MAX_START_MENU_GROUP_NAME_CHARS,
                        );
                        st.refresh();
                        return;
                    }
                    if insert_char_at(&mut st.query, &mut st.query_cursor, c, 128) {
                        st.search_focused = true;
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
                if st.rename_page.is_some() {
                    if let Some(rn) = st.rename_page.as_mut() {
                        match vk {
                            v if v == VK_RETURN.0 => {}
                            v if v == VK_ESCAPE.0 => {}
                            v if v == VK_BACK.0 => {
                                backspace_at(&mut rn.buffer, &mut rn.cursor);
                            }
                            v if v == VK_DELETE.0 => {
                                delete_at(&mut rn.buffer, &mut rn.cursor);
                            }
                            v if v == VK_LEFT.0 => cursor_left(&mut rn.cursor),
                            v if v == VK_RIGHT.0 => cursor_right(&rn.buffer, &mut rn.cursor),
                            v if v == VK_HOME.0 => cursor_home(&mut rn.cursor),
                            v if v == VK_END.0 => cursor_end(&rn.buffer, &mut rn.cursor),
                            _ => {}
                        }
                    }
                    match vk {
                        v if v == VK_RETURN.0 => st.commit_page_rename(),
                        v if v == VK_ESCAPE.0 => st.rename_page = None,
                        _ => {}
                    }
                    st.refresh();
                    return;
                }
                if st.rename_group.is_some() {
                    if let Some(rn) = st.rename_group.as_mut() {
                        match vk {
                            v if v == VK_RETURN.0 => {}
                            v if v == VK_ESCAPE.0 => {}
                            v if v == VK_BACK.0 => {
                                backspace_at(&mut rn.buffer, &mut rn.cursor);
                            }
                            v if v == VK_DELETE.0 => {
                                delete_at(&mut rn.buffer, &mut rn.cursor);
                            }
                            v if v == VK_LEFT.0 => cursor_left(&mut rn.cursor),
                            v if v == VK_RIGHT.0 => cursor_right(&rn.buffer, &mut rn.cursor),
                            v if v == VK_HOME.0 => cursor_home(&mut rn.cursor),
                            v if v == VK_END.0 => cursor_end(&rn.buffer, &mut rn.cursor),
                            _ => {}
                        }
                    }
                    match vk {
                        v if v == VK_RETURN.0 => st.commit_rename(),
                        v if v == VK_ESCAPE.0 => st.rename_group = None,
                        _ => {}
                    }
                    st.refresh();
                    return;
                }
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
                    st.search_focused = false;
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
                        st.query_cursor = 0;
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
                        st.query_cursor = 0;
                    } else {
                        backspace_at(&mut st.query, &mut st.query_cursor);
                    }
                    st.search_focused = true;
                    st.query_changed();
                } else if vk == VK_DELETE.0 {
                    if delete_at(&mut st.query, &mut st.query_cursor) {
                        st.search_focused = true;
                        st.query_changed();
                    }
                } else if !st.query.is_empty()
                    && [VK_LEFT.0, VK_RIGHT.0, VK_HOME.0, VK_END.0].contains(&vk)
                {
                    match vk {
                        v if v == VK_LEFT.0 => cursor_left(&mut st.query_cursor),
                        v if v == VK_RIGHT.0 => cursor_right(&st.query, &mut st.query_cursor),
                        v if v == VK_HOME.0 => cursor_home(&mut st.query_cursor),
                        _ => cursor_end(&st.query, &mut st.query_cursor),
                    }
                    clamp_cursor(&st.query, &mut st.query_cursor);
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
            let (x_px, y_px) = point_of(lparam);
            with_state(|st| {
                if !st.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = unsafe { TrackMouseEvent(&mut tme) };
                    st.tracking_mouse = true;
                }
                if st.resize_drag.is_some() {
                    st.kick();
                    return;
                }
                let x = x_px as f32 * 96.0 / st.dpi;
                let y = y_px as f32 * 96.0 / st.dpi;
                let was_tab_zone = st
                    .pointer
                    .is_some_and(|(px, py)| st.pointer_in_tab_rows(px, py));
                st.pointer = Some((x, y));
                if st.pointer_in_tab_rows(x, y) != was_tab_zone {
                    st.refresh();
                }
                if st.scrollbar_drag.is_some() {
                    st.scrollbar_drag_to(y);
                    st.hover = Some(Target::Scrollbar);
                    st.refresh();
                    return;
                }
                if st.drag.is_some() {
                    st.drag_update(x, y);
                    st.refresh();
                    return;
                }
                let cursor = resize_edge_at(st.width, st.height, x, y, st.size_locked)
                    .map(edge_cursor)
                    .unwrap_or(IDC_ARROW);
                unsafe {
                    if let Ok(cur) = LoadCursorW(None, cursor) {
                        let _ = SetCursor(cur);
                    }
                }
                let target = st.target_at(x_px, y_px);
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
                let mut over_pager = false;
                if st.pager_visible() {
                    let mut pt = POINT::default();
                    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                        let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
                        let y = pt.y as f32 * 96.0 / st.dpi;
                        over_pager = y >= st.footer_top() - PAGER_BAND && y <= st.footer_top();
                    }
                }
                if over_pager {
                    st.switch_page(if notches > 0.0 { -1 } else { 1 });
                } else {
                    let step = if st.view == View::Home {
                        RECENT_ROW_H * 1.5
                    } else {
                        ROW_H * 2.0
                    };
                    st.scroll_by(-notches * step);
                }
                st.refresh();
            });
        }
        WM_LBUTTONDOWN => {
            let (x_px, y_px) = point_of(lparam);
            with_state(|st| {
                let x = x_px as f32 * 96.0 / st.dpi;
                let y = y_px as f32 * 96.0 / st.dpi;
                let target = st.target_at(x_px, y_px);
                st.search_focused = click_keeps_search_focus(target);
                let renaming_tab_index = st.renaming_tab_index();
                let renaming_tab = renaming_tab_index.map(Target::Tab);
                if st.rename_group.is_some() && target != renaming_tab {
                    st.commit_rename();
                }
                if st.rename_page.is_some() && target != Some(Target::PageTitle) {
                    st.commit_page_rename();
                }
                if target == Some(Target::SearchField) {
                    st.side_focus = None;
                    st.set_query_cursor_from_x(x);
                    st.refresh();
                    return;
                }
                if target == Some(Target::PageTitle) && st.rename_page.is_some() {
                    st.set_page_title_cursor_from_x(x);
                    st.refresh();
                    return;
                }
                if let Some(index) = renaming_tab_index {
                    if target == Some(Target::Tab(index)) && st.rename_group.is_some() {
                        st.set_tab_cursor_from_x(index, x);
                        st.refresh();
                        return;
                    }
                }
                if st.view == View::Home {
                    if let Some(edge) = resize_edge_at(st.width, st.height, x, y, st.size_locked) {
                        if st.begin_resize(hwnd, edge) {
                            return;
                        }
                    }
                }
                if st.target_at(x_px, y_px) == Some(Target::Scrollbar) && st.begin_scrollbar_drag(y)
                {
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                    st.hover = Some(Target::Scrollbar);
                    st.kick();
                    st.refresh();
                    return;
                }
                st.pressed = target;
                st.press.set_target(st.tokens.motion.press_scale);
                if st.view == View::Home {
                    let start_drag = match target {
                        Some(Target::Entry(i)) => match st.entries.get(i).cloned() {
                            Some((Section::Pinned, Entry::App(a))) => {
                                Some(DragState::App(DragApp {
                                    launch_path: a.launch_path,
                                    name: a.name,
                                    source: AppSource::Pinned,
                                    source_page: st.prefs.active_page().id.clone(),
                                    source_group: None,
                                    start_x: x,
                                    start_y: y,
                                    x,
                                    y,
                                    active: false,
                                    drop_slot: None,
                                    page_hover: None,
                                }))
                            }
                            _ => None,
                        },
                        Some(Target::TabApp(g, ai)) => {
                            let source_page = st.prefs.active_page().id.clone();
                            let source_group =
                                st.prefs.active_page().groups.get(g).map(|gr| gr.id.clone());
                            st.prefs
                                .active_page()
                                .groups
                                .get(g)
                                .and_then(|gr| gr.apps.get(ai))
                                .cloned()
                                .map(|a| {
                                    DragState::App(DragApp {
                                        launch_path: a.launch_path,
                                        name: a.name,
                                        source: AppSource::Tab(g, ai),
                                        source_page,
                                        source_group,
                                        start_x: x,
                                        start_y: y,
                                        x,
                                        y,
                                        active: false,
                                        drop_slot: None,
                                        page_hover: None,
                                    })
                                })
                        }
                        Some(Target::TabBlockGrip) => Some(DragState::TabBlock(DragBlock {
                            grab_offset: (y + st.scroll) - st.widget_strip_top(),
                            start_y: y,
                            y,
                            active: false,
                            slot: st.effective_widget_slot(),
                        })),
                        Some(Target::Tab(idx)) => {
                            let page = st.prefs.active_page();
                            let group = page.groups.get(idx).cloned();
                            let name = group
                                .as_ref()
                                .map(|g| st.group_name(idx, &g.name))
                                .unwrap_or_default();
                            group.map(|g| {
                                DragState::Tab(DragTab {
                                    group_id: g.id,
                                    name,
                                    start_x: x,
                                    start_y: y,
                                    x,
                                    y,
                                    active: false,
                                    insert_slot: idx,
                                })
                            })
                        }
                        _ => None,
                    };
                    if let Some(drag) = start_drag {
                        st.drag = Some(drag);
                        unsafe {
                            let _ = SetCapture(hwnd);
                        }
                    }
                }
                st.refresh();
            });
        }
        WM_LBUTTONUP => {
            let (x_px, y_px) = point_of(lparam);
            let power = with_state(|st| {
                if st.resize_drag.is_some() {
                    st.finish_resize();
                    st.refresh();
                    return false;
                }
                if st.scrollbar_drag.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    st.refresh();
                    return false;
                }
                let x = x_px as f32 * 96.0 / st.dpi;
                let y = y_px as f32 * 96.0 / st.dpi;
                if let Some(drag) = st.drag.take() {
                    let active = match &drag {
                        DragState::App(d) => d.active,
                        DragState::Tab(t) => t.active,
                        DragState::TabBlock(b) => b.active,
                    };
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    if active {
                        st.finish_drag_drop(drag, x, y);
                        st.refresh();
                        return false;
                    }
                }
                st.press.set_target(1.0);
                let target = st.target_at(x_px, y_px);
                if target != Some(Target::PageTitle) {
                    st.last_title_click = None;
                }
                match target {
                    Some(Target::Scrollbar) => {}
                    Some(Target::Entry(i)) => {
                        st.selected = i;
                        st.activate(i, Action::Open);
                    }
                    Some(Target::Button(action)) => st.activate(st.selected, action),
                    Some(Target::Clear) => {
                        st.query.clear();
                        st.query_cursor = 0;
                        st.query_changed();
                    }
                    Some(Target::SearchField) => {}
                    Some(Target::ViewToggle) => {
                        st.set_view(if st.view == View::AllApps {
                            View::Home
                        } else {
                            View::AllApps
                        });
                        st.rebuild();
                    }
                    Some(Target::Link(i)) => st.activate_link(i),
                    Some(Target::Account) => st.activate_account(),
                    Some(Target::Power) => return true,
                    Some(Target::Tab(i)) => st.select_tab(i),
                    Some(Target::TabAdd) => st.add_tab_group(),
                    Some(Target::TabApp(g, a)) => st.activate_tab_app(g, a),
                    Some(Target::PagePrev) => st.switch_page(-1),
                    Some(Target::PageNext) => st.switch_page(1),
                    Some(Target::PageDot(i)) => {
                        let cur = st.prefs.active_page_index();
                        let dir = if i > cur {
                            1
                        } else if i < cur {
                            -1
                        } else {
                            0
                        };
                        st.set_page_index(i, dir);
                    }
                    Some(Target::PageTitle) if st.rename_page.is_none() => {
                        let now = Instant::now();
                        let double = st
                            .last_title_click
                            .is_some_and(|t| now.duration_since(t).as_millis() <= 450);
                        st.last_title_click = if double { None } else { Some(now) };
                        if double {
                            st.begin_rename_page();
                        }
                    }
                    _ => {}
                }
                st.refresh();
                false
            });
            if power == Some(true) {
                power_menu(hwnd, x_px, y_px);
            }
        }
        WM_CAPTURECHANGED => {
            with_state(|st| {
                st.drag = None;
                st.resize_drag = None;
                st.scrollbar_drag = None;
            });
        }
        WM_RBUTTONUP => {
            let (x_px, y_px) = point_of(lparam);
            let hit = with_state(|st| {
                st.commit_rename();
                st.commit_page_rename();
                let target = st.target_at(x_px, y_px);
                if let Some(Target::Entry(i)) = target {
                    st.selected = i;
                    st.focus_visible = true;
                    st.refresh();
                }
                (target, st.view == View::Home, st.pinned_menu_at(x_px, y_px))
            });
            let Some((target, is_home, over_pinned)) = hit else {
                return LRESULT(0);
            };
            match target {
                Some(Target::Entry(i)) => context_menu(hwnd, i, x_px, y_px),
                Some(Target::Link(i)) => link_menu(hwnd, i, x_px, y_px),
                Some(Target::Power) => power_menu(hwnd, x_px, y_px),
                Some(Target::Tab(i)) => tab_menu(hwnd, x_px, y_px, i),
                Some(Target::TabApp(g, ai)) => tab_app_menu(hwnd, x_px, y_px, g, ai),
                None if is_home && over_pinned => home_menu(hwnd, x_px, y_px),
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
        WM_MOUSELEAVE => {
            with_state(|st| {
                st.tracking_mouse = false;
                st.pointer = None;
                if st.hover == Some(Target::Scrollbar) {
                    st.hover = None;
                }
                st.refresh();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_body_region_covers_empty_space_and_excludes_chrome() {
        let (main_w, bottom) = (600.0, 650.0);
        assert!(point_in_home_body(300.0, 600.0, main_w, bottom));
        assert!(point_in_home_body(0.0, BODY_Y, main_w, bottom));
        assert!(point_in_home_body(main_w, bottom, main_w, bottom));
        assert!(!point_in_home_body(-1.0, 300.0, main_w, bottom));
        assert!(!point_in_home_body(main_w + 1.0, 300.0, main_w, bottom));
        assert!(!point_in_home_body(300.0, BODY_Y - 1.0, main_w, bottom));
        assert!(!point_in_home_body(300.0, bottom + 1.0, main_w, bottom));
        assert!(!point_in_home_body(300.0, BODY_Y, main_w, BODY_Y - 1.0));
    }
    #[test]
    fn pager_page_index_maps_dots_and_arrows() {
        assert_eq!(pager_page_index(Target::PageDot(2), 0, 3), Some(2));
        assert_eq!(pager_page_index(Target::PageDot(0), 0, 3), None);
        assert_eq!(pager_page_index(Target::PageDot(5), 0, 3), None);
        assert_eq!(pager_page_index(Target::PagePrev, 0, 3), Some(2));
        assert_eq!(pager_page_index(Target::PageNext, 2, 3), Some(0));
        assert_eq!(pager_page_index(Target::PageNext, 0, 1), None);
        assert_eq!(pager_page_index(Target::PagePrev, 0, 1), None);
        assert_eq!(pager_page_index(Target::Power, 0, 3), None);
    }

    #[test]
    fn page_slide_direction_mirrors_for_rtl() {
        let (fwd, fwd_y) = page_slide_from(1, false);
        let (back, back_y) = page_slide_from(-1, false);
        assert!(fwd > 0.0 && fwd_y == 0.0);
        assert!(back < 0.0 && back_y == 0.0);
        let (rtl_fwd, _) = page_slide_from(1, true);
        let (rtl_back, _) = page_slide_from(-1, true);
        assert!(rtl_fwd < 0.0);
        assert!(rtl_back > 0.0);
        assert_eq!(page_slide_from(0, false), (0.0, 0.0));
        assert_eq!(page_slide_from(0, true), (0.0, 0.0));
    }

    #[test]
    fn scrollbar_shows_only_in_all_apps_with_scroll_and_activity() {
        assert!(scrollbar_should_show(true, true, true, false, false));
        assert!(scrollbar_should_show(true, true, false, true, false));
        assert!(scrollbar_should_show(true, true, false, false, true));
        assert!(!scrollbar_should_show(true, true, false, false, false));
        assert!(!scrollbar_should_show(false, true, true, true, true));
        assert!(!scrollbar_should_show(true, false, true, true, true));
    }

    #[test]
    fn scrollbar_recent_expires_after_show_window() {
        let now = Instant::now();
        assert!(!scrollbar_recent(None, now));
        assert!(scrollbar_recent(
            Some(now - std::time::Duration::from_millis(SCROLLBAR_SHOW_MS - 1)),
            now
        ));
        assert!(!scrollbar_recent(
            Some(now - std::time::Duration::from_millis(SCROLLBAR_SHOW_MS)),
            now
        ));
    }

    #[test]
    fn pinned_drop_slot_maps_rows_and_clamps_to_end() {
        let (full_w, cols) = (400.0, 4);
        let tops = [100.0, 250.0];
        assert_eq!(
            pinned_drop_slot_at_tops(PAD + 1.0, 110.0, 0.0, full_w, cols, 6, &tops),
            Some(0)
        );
        assert_eq!(
            pinned_drop_slot_at_tops(PAD + full_w - 1.0, 110.0, 0.0, full_w, cols, 6, &tops),
            Some(3)
        );
        assert_eq!(
            pinned_drop_slot_at_tops(PAD + 10.0, 260.0, 0.0, full_w, cols, 6, &tops),
            Some(4)
        );
        assert_eq!(
            pinned_drop_slot_at_tops(PAD + full_w - 1.0, 260.0, 0.0, full_w, cols, 6, &tops),
            Some(6)
        );
        assert_eq!(
            pinned_drop_slot_at_tops(PAD, 200.0, 0.0, full_w, cols, 6, &tops),
            None
        );
        assert_eq!(
            pinned_drop_slot_at_tops(PAD - 1.0, 110.0, 0.0, full_w, cols, 6, &tops),
            None
        );
        assert_eq!(
            pinned_drop_slot_at_tops(PAD + 1.0, 240.0, 20.0, full_w, cols, 6, &tops),
            Some(4)
        );
        assert_eq!(
            pinned_drop_slot_at_tops(PAD + 1.0, 110.0, 0.0, full_w, 0, 6, &tops),
            None
        );
        assert_eq!(
            pinned_drop_slot_at_tops(PAD + 1.0, 110.0, 0.0, full_w, cols, 0, &[]),
            None
        );
    }
    #[test]
    fn resize_edges_match_corners_and_honor_lock() {
        assert_eq!(
            resize_edge_at(720.0, 680.0, 3.0, 3.0, false),
            Some(ResizeEdge::TopLeft)
        );
        assert_eq!(
            resize_edge_at(720.0, 680.0, 717.0, 360.0, false),
            Some(ResizeEdge::Right)
        );
        assert_eq!(
            resize_edge_at(720.0, 680.0, 360.0, 678.0, false),
            Some(ResizeEdge::Bottom)
        );
        assert_eq!(resize_edge_at(720.0, 680.0, 360.0, 200.0, false), None);
        assert_eq!(resize_edge_at(720.0, 680.0, 3.0, 3.0, true), None);
    }

    #[test]
    fn block_drag_top_clamps_and_rounds_to_row_slot() {
        let rows = 3usize;
        let grab = 20.0;
        assert_eq!(block_drag_top(0.0, 0.0, grab, rows), BODY_Y + 12.0);
        assert_eq!(
            block_drag_top(5000.0, 0.0, grab, rows),
            BODY_Y + 3.0 * CELL_H + 12.0
        );
        let y = BODY_Y + CELL_H + 12.0 + grab + 30.0;
        assert!(
            (block_drag_top(y, 0.0, grab, rows) - (BODY_Y + CELL_H + 12.0 + 30.0)).abs() < 0.01
        );
        assert_eq!(block_slot_for_top(BODY_Y + 12.0, rows), 0);
        assert_eq!(block_slot_for_top(BODY_Y + 3.0 * CELL_H + 12.0, rows), 3);
        assert_eq!(
            block_slot_for_top(BODY_Y + CELL_H + 12.0 + 0.6 * CELL_H, rows),
            2
        );
        assert_eq!(block_drag_top(0.0, 0.0, grab, 0), BODY_Y + 12.0);
    }
    #[test]
    fn tab_row_zone_covers_right_handle_area() {
        let (strip, body, full_w) = (300.0, 334.0, 480.0);
        assert!(pointer_in_tab_row_zone(
            60.0, 305.0, 0.0, strip, body, full_w
        ));
        assert!(pointer_in_tab_row_zone(
            PAD + full_w - 12.0,
            295.0,
            0.0,
            strip,
            body,
            full_w
        ));
        assert!(!pointer_in_tab_row_zone(
            60.0, 250.0, 0.0, strip, body, full_w
        ));
        assert!(!pointer_in_tab_row_zone(
            60.0, 360.0, 0.0, strip, body, full_w
        ));
    }
    #[test]
    fn tab_pill_width_fits_text_with_floor_and_clamp() {
        assert_eq!(tab_pill_width(0.0, 400.0), TAB_MIN_W);
        assert!(tab_pill_width(120.0, 400.0) > tab_pill_width(40.0, 400.0));
        assert_eq!(tab_pill_width(500.0, 120.0), 120.0);
    }

    #[test]
    fn scroll_plan_clamps_without_bounce_past_ends() {
        assert_eq!(plan_scroll(0.0, 0.0, 66.0), None);
        assert_eq!(plan_scroll(-4.0, 0.0, -66.0), None);
        assert_eq!(plan_scroll(100.0, 0.0, 66.0), Some(66.0));
        assert_eq!(plan_scroll(100.0, 90.0, 66.0), Some(100.0));
        assert_eq!(plan_scroll(100.0, 10.0, -66.0), Some(0.0));
    }
    #[test]
    fn grid_columns_scale_with_width_and_clamp() {
        // Content width = width - side column - horizontal padding.
        assert_eq!(grid_cols_for_width(0.0), GRID_MIN_COLS);
        assert_eq!(grid_cols_for_width(f32::NAN), GRID_MIN_COLS);
        assert_eq!(grid_cols_for_width(600.0 - SIDE_W - PAD * 2.0), 3);
        assert_eq!(grid_cols_for_width(720.0 - SIDE_W - PAD * 2.0), 5);
        assert_eq!(
            grid_cols_for_width(1400.0 - SIDE_W - PAD * 2.0),
            GRID_MAX_COLS
        );
        assert_eq!(grid_cols_for_width(5000.0), GRID_MAX_COLS);
    }
    #[test]
    fn scrollbar_thumb_reflects_overflow_and_position() {
        assert_eq!(scrollbar_thumb(100.0, 400.0, 400.0, 0.0, 0.0), None);
        let (top, h) = scrollbar_thumb(100.0, 400.0, 800.0, 0.0, 400.0).unwrap();
        assert!((top - 100.0).abs() < 0.001);
        assert!((h - 200.0).abs() < 0.001);
        let (top_end, _) = scrollbar_thumb(100.0, 400.0, 800.0, 400.0, 400.0).unwrap();
        assert!((top_end - 300.0).abs() < 0.001);
        let (_, small) = scrollbar_thumb(100.0, 400.0, 10_000.0, 0.0, 9_600.0).unwrap();
        assert!((small - SCROLLBAR_MIN_THUMB).abs() < 0.001);
    }
    #[test]
    fn text_edit_ops_insert_delete_and_move_mid_text() {
        let mut text = String::from("hola");
        let mut cursor = 2;
        assert!(insert_char_at(&mut text, &mut cursor, 'x', 32));
        assert_eq!(text, "hoxla");
        assert_eq!(cursor, 3);
        assert!(backspace_at(&mut text, &mut cursor));
        assert_eq!(text, "hola");
        assert_eq!(cursor, 2);
        assert!(delete_at(&mut text, &mut cursor));
        assert_eq!(text, "hoa");
        assert_eq!(cursor, 2);
        cursor_left(&mut cursor);
        assert_eq!(cursor, 1);
        cursor_home(&mut cursor);
        assert_eq!(cursor, 0);
        cursor_right(&text, &mut cursor);
        cursor_right(&text, &mut cursor);
        assert_eq!(cursor, 2);
        cursor_end(&text, &mut cursor);
        assert_eq!(cursor, 3);
        assert!(!insert_char_at(&mut text, &mut cursor, 'z', 3));
        assert_eq!(text, "hoa");
    }
    #[test]
    fn text_edit_ops_handle_unicode_boundaries() {
        let mut text = String::from("añ");
        let mut cursor = 2;
        assert!(backspace_at(&mut text, &mut cursor));
        assert_eq!(text, "a");
        assert_eq!(cursor, 1);
        assert!(insert_char_at(&mut text, &mut cursor, 'ñ', 4));
        assert_eq!(text, "añ");
        assert_eq!(text_prefix(&text, 1), "a");
        assert!(!delete_at(&mut text, &mut cursor));
        cursor_left(&mut cursor);
        assert!(delete_at(&mut text, &mut cursor));
        assert_eq!(text, "a");
    }
    #[test]
    fn neutral_gray_is_pure_gray() {
        let c = neutral_gray(0.5);
        assert_eq!(c.r, c.g);
        assert_eq!(c.g, c.b);
        assert_eq!(c.a, 0.5);
    }
    #[test]
    fn pointer_target_lights_hovered_tab_app() {
        let tab = Some(Target::TabApp(0, 1));
        assert_eq!(
            pointer_target(tab, false, 3, View::Home),
            Some(Target::TabApp(0, 1))
        );
        assert_eq!(
            pointer_target(None, true, 3, View::Home),
            Some(Target::Entry(3))
        );
        assert_eq!(pointer_target(None, false, 3, View::Home), None);
        assert_eq!(pointer_target(tab, false, 3, View::AllApps), None);
    }
    #[test]
    fn search_focus_stays_only_on_field_or_clear_clicks() {
        assert!(click_keeps_search_focus(Some(Target::SearchField)));
        assert!(click_keeps_search_focus(Some(Target::Clear)));
        assert!(!click_keeps_search_focus(Some(Target::Link(0))));
        assert!(!click_keeps_search_focus(Some(Target::TabApp(0, 0))));
        assert!(!click_keeps_search_focus(None));
    }
    #[test]
    fn rows_stagger_their_spring_delay() {
        assert_eq!(row_stagger_delay(0), 0.0);
        assert!(row_stagger_delay(1) > row_stagger_delay(0));
        assert!(row_stagger_delay(3) > row_stagger_delay(2));
    }
    #[test]
    fn unnamed_tab_groups_get_numbered_default_label() {
        assert_eq!(visible_group_label("", 1, "Tab"), "Tab 1");
        assert_eq!(visible_group_label("   ", 2, "Pestaña"), "Pestaña 2");
        assert_eq!(visible_group_label("Dock", 3, "Tab"), "Dock");
    }
    #[test]
    fn reorder_preview_moves_item_and_shifts_between() {
        assert_eq!(reorder_preview_order(4, 0, 2), vec![1, 2, 0, 3]);
        assert_eq!(reorder_preview_order(4, 3, 1), vec![0, 3, 1, 2]);
        assert_eq!(reorder_preview_order(4, 1, 1), vec![0, 1, 2, 3]);
        assert_eq!(reorder_preview_order(2, 5, 0), vec![0, 1]);
    }
}
