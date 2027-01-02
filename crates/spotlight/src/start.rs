//! The GlassShell Start menu: pinned and recent items, all apps, power, and a search over apps,
//! settings and files that behaves like the Windows one (results on the left, actions on the right).

mod input;
mod menus;
mod paint;
mod tabs;
mod view;
mod wndproc;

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
    launch_app, launch_app_as_admin, list_recent_items, lookup_cached_exe_display_name,
    open_file_location, request_apps_scan_notify, start_app_drag, ComApartmentGuard, InstalledApp,
    RecentItem,
};
use menus::{context_menu, home_menu, link_menu, power_menu, tab_app_menu, tab_menu};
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
use wndproc::start_wnd_proc;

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

/// How many pinned apps a page shows without scrolling. `body_h` is the space of the page,
/// `tab_rows` the app rows of its tab, `None` without tabs. Two rows of Recent stay visible.
fn pins_that_fit(body_h: f32, cols: usize, tab_rows: Option<usize>, show_recent: bool) -> usize {
    let tabs_h = tab_rows.map_or(0.0, |rows| {
        12.0 + TAB_ROW + TAB_BODY_PAD * 2.0 + rows.max(1) as f32 * CELL_H + 12.0
    });
    let recent_h = if show_recent {
        8.0 + HEADER_H + 4.0 + RECENT_ROW_H * 2.0
    } else {
        0.0
    };
    let rows = ((body_h - tabs_h - recent_h) / CELL_H).floor().max(1.0);
    rows as usize * cols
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
/// The pins of the Dock, which lives in another crate.
#[derive(Debug, Clone, Copy)]
pub struct DockPins {
    /// Takes the launch path of an app.
    pub is_pinned: fn(&str) -> bool,
    /// Takes the name and the launch path.
    pub toggle: fn(&str, &str),
}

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
    dock_pins: DockPins,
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
    /// The page that was open before the switch; its dot shrinks while the new one grows.
    page_prev: usize,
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
    /// A pressed app that has no place to move to in Start: it leaves for the Dock or the desktop.
    drag_out: Option<(String, f32, f32)>,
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
            // A pin from the settings is a plain program file: it has its file name only ("msedge").
            None => Entry::App(InstalledApp {
                name: lookup_cached_exe_display_name(&glass_core::paths::expand_portable_path(
                    path, None,
                ))
                .unwrap_or_else(|| fallback_name.to_string()),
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

    /// Sends the pinned apps that do not fit to other pages. Follows `path` when it is one of them.
    fn settle_pins(&mut self, path: &str) {
        let active = self.prefs.active_page_index();
        if self.prefs.pinned_page_index(path) != Some(active) {
            return;
        }
        let cols = self.grid_cols();
        let show_recent = self.show_recent;
        // The page dots appear with the second page.
        let body_h = self.footer_top() - PAGER_BAND - BODY_Y;
        self.prefs.spill_pinned(|page| {
            let tab_rows = page
                .groups
                .iter()
                .find(|g| g.id == page.active_group)
                .or(page.groups.first())
                .map(|g| g.apps.len().div_ceil(cols));
            pins_that_fit(body_h, cols, tab_rows, show_recent)
        });
        let Some(index) = self.prefs.pinned_page_index(path) else {
            return;
        };
        if index == active {
            return;
        }
        if self.view == View::Home {
            self.set_page_index(index, 1);
        } else {
            let id = self.prefs.pages[index].id.clone();
            self.prefs.set_active_page(&id);
        }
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

/// Opens the Start menu and runs it until it closes. `pins` seed the base page when no Start Menu
/// preferences file exists.
pub fn show_start(
    theme: &ThemeConfig,
    lang: UiLang,
    pins: &[String],
    start_menu: &StartMenuConfig,
    show_power: PowerMenuFn,
    dock_pins: DockPins,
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

    let prefs = StartMenuPrefs::load_or_create_with_pins(pins);
    let Some(state) = create_state(
        theme,
        lang,
        prefs,
        start_menu,
        show_power,
        dock_pins,
        dock_inset_dip,
    ) else {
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
    dock_pins: DockPins,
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
            dock_pins,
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
            page_prev: 0,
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
            drag_out: None,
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
    fn a_page_holds_the_pins_that_fit_beside_tabs_and_recent() {
        let body = HEIGHT - PAD - PAGER_BAND - BODY_Y;
        assert_eq!(pins_that_fit(body, 5, None, false), 30);
        assert_eq!(pins_that_fit(body, 5, None, true), 20);
        assert_eq!(pins_that_fit(body, 5, Some(0), true), 10);
        assert_eq!(pins_that_fit(50.0, 5, Some(4), true), 5);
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
