use glass_core::{BoundedLruCache, MemoryBudget, PerformanceConfig, Spring, ThemeConfig, UiLang};
use glass_gfx::{
    apply_backdrop_ex, color_with_alpha, dpi_from_wm_dpichanged, draw_specular_rim,
    draw_vec_search, force_foreground_window, monitor_from_cursor, show_glass_popover_themed_rtl,
    ActiveModalGuard, BackdropStyle, DesignTokens, FontWeight, GfxSurface, IconBitmap,
    PopoverAnchor, PopoverEntry, TextAlign,
};
use glass_win_shell::{
    extract_icon_for_app, get_cached_installed_apps_with_rev, is_apps_scan_in_progress,
    is_installed_apps_cache_fresh, launch_app, launch_app_as_admin, open_file_location,
    request_apps_scan_notify, ComApartmentGuard, InstalledApp,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_ESCAPE,
    VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, IsWindow, LoadCursorW,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW, SetCursor, SetWindowPos,
    ShowWindow, TranslateMessage, WaitMessage, HMENU, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_IBEAM,
    MSG, PM_REMOVE, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE,
    WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCHITTEST, WM_QUIT, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_LP_ICON_READY: u32 = WM_APP + 77;
const WM_APP_LP_APPS_READY: u32 = WM_APP + 78;

type RawIconData = Option<(u32, u32, Vec<u8>)>;

static LP_BUDGET: Mutex<Option<MemoryBudget>> = Mutex::new(None);
/// Bounded LRU/TTL RAM cache for decoded Launchpad icons.
static LP_RAW_ICON_CACHE: OnceLock<Mutex<BoundedLruCache<String, RawIconData>>> = OnceLock::new();

fn current_lp_budget() -> MemoryBudget {
    LP_BUDGET
        .lock()
        .ok()
        .and_then(|g| *g)
        .unwrap_or_else(|| PerformanceConfig::default().memory_budget())
}

/// Updates Launchpad's raw icon LRU cache bounds from the active `MemoryBudget`.
pub fn set_launchpad_memory_budget(budget: MemoryBudget) {
    if let Ok(mut b) = LP_BUDGET.lock() {
        *b = Some(budget);
    }
    if let Some(cache_mtx) = LP_RAW_ICON_CACHE.get() {
        if let Ok(mut guard) = cache_mtx.lock() {
            guard.set_limits(
                budget.launchpad_raw_icon_max_entries,
                budget.launchpad_raw_icon_max_bytes,
                Some(Duration::from_secs(budget.cache_ttl_secs)),
            );
        }
    }
}

fn raw_icon_cache() -> &'static Mutex<BoundedLruCache<String, RawIconData>> {
    LP_RAW_ICON_CACHE.get_or_init(|| {
        let budget = current_lp_budget();
        Mutex::new(BoundedLruCache::new(
            budget.launchpad_raw_icon_max_entries,
            budget.launchpad_raw_icon_max_bytes,
            Some(Duration::from_secs(budget.cache_ttl_secs)),
        ))
    })
}

/// Result returned when the user pins/unpins an app from Launchpad.
#[derive(Debug, Clone)]
pub enum LaunchpadOutcome {
    None,
    PinToDock { name: String, path: String },
    UnpinFromDock { path: String },
}

/// Complete return value of `show_launchpad`, including any Dock action and updated Launchpad pins.
#[derive(Debug, Clone)]
pub struct LaunchpadResult {
    pub dock_action: LaunchpadOutcome,
    pub updated_launchpad_pins: Option<Vec<String>>,
}

const COLS: usize = 7;
const ROWS: usize = 5;
const PER_PAGE: usize = COLS * ROWS;

const APP_OPEN: usize = 1;
const APP_ADMIN: usize = 2;
const APP_LP_PIN_TOGGLE: usize = 3;
const APP_PIN_TOGGLE: usize = 4;
const APP_LOCATION: usize = 5;

struct LpHost {
    hwnd: HWND,
}

struct CachedLaunchpadFonts {
    gfx_gen: u64,
    ts_q: u16,
    rtl: bool,
    search: IDWriteTextFormat,
    label: IDWriteTextFormat,
    initial: IDWriteTextFormat,
}

struct LaunchpadState {
    hwnd: HWND,
    surface: GfxSurface,
    cached_fonts: RefCell<Option<CachedLaunchpadFonts>>,
    lang: UiLang,
    theme: ThemeConfig,
    tokens: DesignTokens,
    dpi: f32,
    origin_x: i32,
    origin_y: i32,
    w_dip: f32,
    h_dip: f32,
    tracking_mouse: bool,
    query: String,
    apps: Vec<InstalledApp>,
    apps_rev: u64,
    is_scanning: bool,
    filtered: Vec<usize>,
    pinned_lower: HashSet<String>,
    lp_pinned_order: Vec<String>,
    lp_pins_dirty: bool,
    icons: HashMap<String, Option<IconBitmap>>,
    queued_icons: HashSet<String>,
    pending_icon_uploads: Arc<Mutex<Vec<(String, RawIconData)>>>,
    has_pending_icons: Arc<AtomicBool>,
    loader_alive: Arc<AtomicBool>,
    page: usize,
    hovered: Option<usize>,
    pressed_slot: Option<usize>,
    pressed_on_dots: bool,
    search_focused: bool,
    search_hovered: bool,
    clear_hovered: bool,
    // High-Hz normalized macOS Launchpad springs + gesture swipe state
    open_spring: Spring,
    page_spring: Spring,
    hover_springs: [Spring; PER_PAGE],
    drag_active: bool,
    drag_moved: bool,
    pointer_moved: bool,
    drag_start_x_dip: f32,
    drag_start_y_dip: f32,
    drag_last_x_dip: f32,
    drag_base_page: f32,
    drag_vel_pages: f32,
    drag_last_t: Instant,
    wheel_accum: i32,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    menu_open: bool,
    activated: bool,
    opened_at: Instant,
    outcome: LaunchpadOutcome,
    closed: bool,
    destroyed: bool,
}

thread_local! {
    static LP: RefCell<Option<LaunchpadState>> = const { RefCell::new(None) };
    static LP_HOST: RefCell<Option<LpHost>> = const { RefCell::new(None) };
    static LP_REG: RefCell<bool> = const { RefCell::new(false) };
}
static LP_OPEN: AtomicBool = AtomicBool::new(false);

impl LaunchpadState {
    fn mark_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
    }

    fn request_close(&mut self) {
        if !self.closing {
            self.closing = true;
            if !self.tokens.motion.enabled {
                self.closed = true;
                self.animating = false;
                return;
            }
            self.open_spring.config = self.tokens.motion.close_spring;
            self.open_spring.set_target(0.0);
            self.mark_animating();
        }
    }

    fn set_page(&mut self, next_page: usize) {
        let clamped = next_page.min(self.page_count().saturating_sub(1));
        if clamped != self.page {
            self.page = clamped;
            self.hovered = None;
            self.page_spring.set_target(clamped as f32);
            self.trim_distant_page_icons();
            self.schedule_visible_icons();
            self.mark_animating();
        }
    }

    fn trim_distant_page_icons(&mut self) {
        if self.icons.len() <= PER_PAGE * 3 {
            return;
        }
        let pages = self.page_count();
        let mut keep: HashSet<String> = HashSet::with_capacity(PER_PAGE * 3);
        let candidate_pages = [
            self.page.saturating_sub(1),
            self.page,
            (self.page + 1).min(pages.saturating_sub(1)),
        ];
        for p in candidate_pages {
            for &idx in self.page_slice_at(p) {
                keep.insert(self.apps[idx].launch_path.clone());
            }
        }
        self.icons.retain(|k, _| keep.contains(k));
        self.queued_icons.retain(|k| keep.contains(k));
    }

    fn page_count(&self) -> usize {
        self.filtered.len().div_ceil(PER_PAGE).max(1)
    }

    fn page_slice_at(&self, page: usize) -> &[usize] {
        let start = page * PER_PAGE;
        if start >= self.filtered.len() {
            return &[];
        }
        let end = (start + PER_PAGE).min(self.filtered.len());
        &self.filtered[start..end]
    }

    fn page_slice(&self) -> &[usize] {
        self.page_slice_at(self.page)
    }

    fn lp_pin_rank(&self, path: &str) -> Option<usize> {
        let lower = path.to_ascii_lowercase();
        self.lp_pinned_order
            .iter()
            .position(|p| p.to_ascii_lowercase() == lower)
    }

    fn is_lp_pinned(&self, path: &str) -> bool {
        self.lp_pin_rank(path).is_some()
    }

    fn toggle_lp_pin(&mut self, path: &str) {
        let lower = path.to_ascii_lowercase();
        if let Some(pos) = self
            .lp_pinned_order
            .iter()
            .position(|p| p.to_ascii_lowercase() == lower)
        {
            self.lp_pinned_order.remove(pos);
        } else {
            self.lp_pinned_order.push(path.to_string());
        }
        self.lp_pins_dirty = true;
        self.refilter();
    }

    fn refilter(&mut self) {
        let ql = self.query.trim().to_lowercase();
        let mut indices: Vec<usize> = self
            .apps
            .iter()
            .enumerate()
            .filter(|(_, a)| ql.is_empty() || a.name.to_lowercase().contains(&ql))
            .map(|(i, _)| i)
            .collect();
        // Pinned Launchpad apps always appear first in user's pin order!
        indices.sort_by(|&ia, &ib| {
            let ra = self.lp_pin_rank(&self.apps[ia].launch_path);
            let rb = self.lp_pin_rank(&self.apps[ib].launch_path);
            match (ra, rb) {
                (Some(a), Some(b)) => a.cmp(&b),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => self.apps[ia]
                    .name
                    .to_lowercase()
                    .cmp(&self.apps[ib].name.to_lowercase()),
            }
        });
        self.filtered = indices;
        let max_p = self.page_count().saturating_sub(1);
        if self.page > max_p {
            self.page = max_p;
            self.page_spring.snap(self.page as f32);
        }
        self.hovered = None;
        self.schedule_visible_icons();
        self.mark_animating();
    }

    fn search_rect(&self) -> D2D_RECT_F {
        let sw = 316.0;
        let sh = 36.0;
        let sx = (self.w_dip - sw) * 0.5;
        let sy = 38.0;
        D2D_RECT_F {
            left: sx,
            top: sy,
            right: sx + sw,
            bottom: sy + sh,
        }
    }

    fn search_clear_rect(&self) -> Option<D2D_RECT_F> {
        if self.query.is_empty() {
            return None;
        }
        let sr = self.search_rect();
        let cy = (sr.top + sr.bottom) * 0.5;
        let right = sr.right - 9.0;
        Some(D2D_RECT_F {
            left: right - 20.0,
            top: cy - 10.0,
            right,
            bottom: cy + 10.0,
        })
    }

    fn grid_metrics(&self) -> (f32, f32, f32, f32) {
        let grid_w = (self.w_dip * 0.76).clamp(660.0, 1280.0);
        let grid_h = (self.h_dip * 0.70).clamp(400.0, 780.0);
        let left = (self.w_dip - grid_w) * 0.5;
        let top = 104.0;
        (left, top, grid_w / COLS as f32, grid_h / ROWS as f32)
    }

    fn dots_y(&self) -> f32 {
        let (_, gt, _, ch) = self.grid_metrics();
        (gt + ch * ROWS as f32 + 22.0).min(self.h_dip - 88.0)
    }

    fn hit_test_dot(&self, x: f32, y: f32) -> Option<usize> {
        let pages = self.page_count();
        if pages <= 1 {
            return None;
        }
        let dy = self.dots_y();
        if (y - dy).abs() > 16.0 {
            return None;
        }
        let spacing = 18.0_f32;
        let total_w = (pages.saturating_sub(1)) as f32 * spacing;
        let start_x = self.w_dip * 0.5 - total_w * 0.5;
        for p in 0..pages {
            let cx = start_x + p as f32 * spacing;
            if (x - cx).abs() <= 8.5 {
                return Some(p);
            }
        }
        None
    }

    fn dots_pill_rect(&self) -> Option<D2D_RECT_F> {
        let pages = self.page_count();
        if pages <= 1 {
            return None;
        }
        let dy = self.dots_y();
        let spacing = 18.0_f32;
        let total_w = (pages.saturating_sub(1)) as f32 * spacing;
        let start_x = self.w_dip * 0.5 - total_w * 0.5;
        let pill_pad_x = 16.0_f32;
        let pill_half_h = 14.0_f32;
        Some(D2D_RECT_F {
            left: start_x - pill_pad_x,
            top: dy - pill_half_h,
            right: start_x + total_w + pill_pad_x,
            bottom: dy + pill_half_h,
        })
    }

    fn is_in_search_area(&self, x: f32, y: f32) -> bool {
        let sr = self.search_rect();
        x >= sr.left - 8.0 && x <= sr.right + 8.0 && y >= sr.top - 6.0 && y <= sr.bottom + 6.0
    }

    fn is_in_dots_area(&self, x: f32, y: f32) -> bool {
        self.dots_pill_rect()
            .map(|r| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
            .unwrap_or(false)
    }

    fn hit_test_grid(&self, x: f32, y: f32) -> Option<usize> {
        let (gl, gt, cw, ch) = self.grid_metrics();
        hit_test_grid_tile(x, y, gl, gt, cw, ch, self.page_slice().len())
    }

    /// Uploads any already-cached icons from RAM to GPU immediately, and dispatches missing
    /// icons for current + neighbor pages to a background worker thread so UI never blocks!
    fn schedule_visible_icons(&mut self) {
        let pages = self.page_count();
        let mut target_pages = vec![self.page];
        if self.page + 1 < pages {
            target_pages.push(self.page + 1);
        }
        if self.page > 0 {
            target_pages.push(self.page - 1);
        }

        let mut missing_items: Vec<(String, Option<String>)> = Vec::new();
        let mut ready_from_ram: Vec<(String, RawIconData)> = Vec::new();

        {
            let mut cache_guard = raw_icon_cache().lock().ok();
            let mut candidate_items = Vec::new();
            for p in target_pages {
                for &idx in self.page_slice_at(p) {
                    let app = &self.apps[idx];
                    if !self.icons.contains_key(&app.launch_path) {
                        candidate_items.push((app.launch_path.clone(), app.icon_path.clone()));
                    }
                }
            }
            for (path, icon_path) in candidate_items {
                if let Some(Some(cached_px)) = cache_guard.as_deref_mut().and_then(|g| g.get(&path))
                {
                    ready_from_ram.push((path, Some(cached_px.clone())));
                } else if self.queued_icons.insert(path.clone()) {
                    missing_items.push((path, icon_path));
                }
            }
        }

        for (path, raw) in ready_from_ram {
            let bmp =
                raw.and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
            if bmp.is_some() {
                self.icons.insert(path, bmp);
            }
        }

        if !missing_items.is_empty() {
            let hwnd_raw = self.hwnd.0 as isize;
            let alive = Arc::clone(&self.loader_alive);
            let pending_uploads = Arc::clone(&self.pending_icon_uploads);
            let has_pending = Arc::clone(&self.has_pending_icons);
            let extract_px = current_lp_budget().icon_extract_px;
            std::thread::spawn(move || {
                // Keep a single STA COM apartment alive for the entire extraction batch
                let _com_batch = ComApartmentGuard::ensure_sta();
                let mut batch = 0usize;
                for (path, icon_path) in missing_items {
                    if !alive.load(Ordering::Relaxed) {
                        return;
                    }
                    let raw = extract_icon_for_app(&path, icon_path.as_deref(), extract_px);
                    // Only cache successful icon extractions in RAM so transient Shell hiccups
                    // never lock an app into a fallback letter tile for the cache TTL.
                    if let Some((_, _, ref px)) = raw {
                        let byte_est = px.len();
                        if let Ok(mut guard) = raw_icon_cache().lock() {
                            guard.insert(path.clone(), raw.clone(), byte_est);
                        }
                    }
                    if let Ok(mut up) = pending_uploads.lock() {
                        up.push((path, raw));
                        has_pending.store(true, Ordering::Release);
                    }
                    batch += 1;
                    // Post progressive batches every 3 icons so icons pop in smoothly with zero stall
                    if batch.is_multiple_of(3) && alive.load(Ordering::Relaxed) {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_APP_LP_ICON_READY,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
                if alive.load(Ordering::Relaxed) {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_LP_ICON_READY,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
        }
    }

    fn pull_ready_icons_from_cache(&mut self) -> bool {
        let mut uploaded = false;
        self.has_pending_icons.store(false, Ordering::Release);
        let pending: Vec<(String, RawIconData)> = self
            .pending_icon_uploads
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        for (path, raw) in pending {
            if !matches!(self.icons.get(&path), Some(Some(_))) {
                let bmp =
                    raw.and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
                self.icons.insert(path, bmp);
                uploaded = true;
            }
        }

        let pages = self.page_count();
        let mut check_pages = vec![self.page];
        if self.page + 1 < pages {
            check_pages.push(self.page + 1);
        }
        if self.page > 0 {
            check_pages.push(self.page - 1);
        }

        let mut to_upload: Vec<(String, RawIconData)> = Vec::new();
        if let Ok(mut guard) = raw_icon_cache().lock() {
            for p in check_pages {
                for &idx in self.page_slice_at(p) {
                    let path = &self.apps[idx].launch_path;
                    if !self.icons.contains_key(path) {
                        if let Some(raw) = guard.get(path) {
                            to_upload.push((path.clone(), raw.clone()));
                        }
                    }
                }
            }
        }
        for (path, raw) in to_upload {
            let bmp =
                raw.and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
            self.icons.insert(path, bmp);
            uploaded = true;
        }
        self.trim_distant_page_icons();
        uploaded
    }

    fn sync_apps_from_cache(&mut self) -> bool {
        let (rev, cached) = get_cached_installed_apps_with_rev();
        let scanning = is_apps_scan_in_progress();
        let changed =
            rev != self.apps_rev || cached.len() != self.apps.len() || scanning != self.is_scanning;
        self.is_scanning = scanning;
        if rev != self.apps_rev || cached.len() != self.apps.len() {
            self.apps_rev = rev;
            self.apps = cached;
            self.refilter();
            return true;
        }
        if changed {
            self.mark_animating();
        }
        false
    }

    fn is_pinned(&self, path: &str) -> bool {
        self.pinned_lower.contains(&path.to_ascii_lowercase())
    }

    fn step_frame(&mut self) {
        if self.has_pending_icons.load(Ordering::Acquire) {
            let _ = self.pull_ready_icons_from_cache();
        }
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.05);
        self.last_frame = now;

        let motion = self.tokens.motion;
        let mut still = false;
        if motion.step_spring(&mut self.open_spring, dt) {
            still = true;
        }
        if !(self.drag_active && self.drag_moved) && motion.step_spring(&mut self.page_spring, dt) {
            still = true;
        }
        for (i, sp) in self.hover_springs.iter_mut().enumerate() {
            let target = if self.closing || (self.drag_active && self.drag_moved) {
                1.0
            } else if self.pressed_slot == Some(i) && self.hovered == Some(i) {
                0.93
            } else if self.hovered == Some(i) {
                1.065
            } else {
                1.0
            };
            sp.set_target(target);
            if motion.step_spring(sp, dt) {
                still = true;
            }
        }

        if self.closing && self.open_spring.value <= 0.02 {
            self.closed = true;
            self.animating = false;
            return;
        }

        if self.apps.is_empty()
            && (self.is_scanning || is_apps_scan_in_progress())
            && motion.enabled
        {
            still = true;
        }

        self.render();
        self.animating = still;
    }

    fn render(&mut self) {
        let ctx = &self.surface.d2d_ctx;
        let (gl, gt, cw, ch) = self.grid_metrics();
        let pages = self.page_count();
        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        // Authentic macOS Launchpad zoom-in (1.065x -> 1.0x) and fade
        let zoom = 1.0 + (1.0 - open_t) * 0.065;
        let cx_screen = self.w_dip * 0.5;
        let cy_screen = self.h_dip * 0.5;
        let page_pos = self.page_spring.value;
        let page_stride_x = self.w_dip * 0.84;

        let tokens = &self.tokens;
        let ts = tokens.text_scale.clamp(0.8, 1.4);
        let rtl = self.lang.is_rtl();
        let frame = self.surface.begin_frame_guard();
        unsafe {
            let bg_c = if tokens.dark {
                D2D1_COLOR_F {
                    r: 0.04,
                    g: 0.05,
                    b: 0.08,
                    a: 0.68 * open_t,
                }
            } else {
                color_with_alpha(tokens.surface_glass, 0.80 * open_t)
            };
            let search_top_c = if tokens.dark {
                D2D1_COLOR_F {
                    r: 0.20,
                    g: 0.22,
                    b: 0.29,
                    a: (if self.search_focused {
                        0.78
                    } else if self.search_hovered {
                        0.70
                    } else {
                        0.62
                    }) * open_t,
                }
            } else {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: (if self.search_focused {
                        0.92
                    } else if self.search_hovered {
                        0.86
                    } else {
                        0.80
                    }) * open_t,
                }
            };
            let search_bot_c = if tokens.dark {
                D2D1_COLOR_F {
                    r: 0.13,
                    g: 0.15,
                    b: 0.21,
                    a: (if self.search_focused {
                        0.74
                    } else if self.search_hovered {
                        0.66
                    } else {
                        0.58
                    }) * open_t,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.95,
                    g: 0.96,
                    b: 0.99,
                    a: (if self.search_focused {
                        0.88
                    } else if self.search_hovered {
                        0.82
                    } else {
                        0.76
                    }) * open_t,
                }
            };
            let text_c = color_with_alpha(tokens.text, 0.97 * open_t);
            // High-contrast WCAG AA secondary foreground for placeholder & search icon
            let sub_c = color_with_alpha(
                tokens.text_secondary,
                (if self.search_focused { 0.90 } else { 0.82 }) * open_t,
            );
            let accent_c = color_with_alpha(tokens.accent, 0.88 * open_t);
            let accent_halo_c = color_with_alpha(tokens.accent, 0.22 * open_t);

            let draw_ok = (|| -> Option<()> {
                let bg_b = self.surface.get_or_create_brush(bg_c).ok()?;
                let search_fallback_b = self.surface.get_or_create_brush(search_bot_c).ok()?;
                let text_b = self.surface.get_or_create_brush(text_c).ok()?;
                let sub_b = self.surface.get_or_create_brush(sub_c).ok()?;
                let accent_b = self.surface.get_or_create_brush(accent_c).ok()?;
                let accent_halo_b = self.surface.get_or_create_brush(accent_halo_c).ok()?;
                let shadow_b = self
                    .surface
                    .get_or_create_brush(D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: (if tokens.dark { 0.26 } else { 0.10 }) * open_t,
                    })
                    .ok()?;
                let label_shadow_b = self
                    .surface
                    .get_or_create_brush(D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: (if tokens.dark { 0.44 } else { 0.0 }) * open_t,
                    })
                    .ok()?;
                let pin_b = self
                    .surface
                    .get_or_create_brush(color_with_alpha(tokens.accent, 0.95 * open_t))
                    .ok()?;
                let lp_pin_b = self
                    .surface
                    .get_or_create_brush(color_with_alpha(tokens.warning, 0.98 * open_t))
                    .ok()?;
                let white_b = self
                    .surface
                    .get_or_create_brush(D2D1_COLOR_F {
                        r: 0.98,
                        g: 0.99,
                        b: 1.0,
                        a: 0.96 * open_t,
                    })
                    .ok()?;

                let ts_q = (ts * 100.0).round() as u16;
                let gfx_gen = self.surface.generation();
                let (font_search, font_label, font_initial) = {
                    let mut slot = self.cached_fonts.try_borrow_mut().ok()?;
                    let need = slot
                        .as_ref()
                        .map(|f| f.gfx_gen != gfx_gen || f.ts_q != ts_q || f.rtl != rtl)
                        .unwrap_or(true);
                    if need {
                        let search = self
                            .surface
                            .create_font_ex(14.0 * ts, FontWeight::Medium, TextAlign::Center, rtl)
                            .ok()?;
                        let label = self
                            .surface
                            .create_font_ex(12.0 * ts, FontWeight::Medium, TextAlign::Center, rtl)
                            .ok()?;
                        let initial = self
                            .surface
                            .create_font_ex(21.0 * ts, FontWeight::Bold, TextAlign::Center, rtl)
                            .ok()?;
                        *slot = Some(CachedLaunchpadFonts {
                            gfx_gen,
                            ts_q,
                            rtl,
                            search,
                            label,
                            initial,
                        });
                    }
                    let cf = slot.as_ref()?;
                    (cf.search.clone(), cf.label.clone(), cf.initial.clone())
                };

                ctx.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: self.w_dip,
                        bottom: self.h_dip,
                    },
                    &bg_b,
                );

                // Centered elevated macOS Launchpad search capsule with crisp focus ring & specular rim
                let srect = self.search_rect();
                let srad = 11.0_f32;
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: srect.left + 0.5,
                            top: srect.top + 2.0,
                            right: srect.right - 0.5,
                            bottom: srect.bottom + 2.5,
                        },
                        radiusX: srad,
                        radiusY: srad,
                    },
                    &shadow_b,
                );
                if self.search_focused || !self.query.is_empty() {
                    ctx.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: srect.left - 1.2,
                                top: srect.top - 1.2,
                                right: srect.right + 1.2,
                                bottom: srect.bottom + 1.2,
                            },
                            radiusX: srad + 1.2,
                            radiusY: srad + 1.2,
                        },
                        &accent_halo_b,
                        2.4,
                        None,
                    );
                }
                let srr = D2D1_ROUNDED_RECT {
                    rect: srect,
                    radiusX: srad,
                    radiusY: srad,
                };
                if let Ok(sgb) = self.surface.get_or_create_vertical_gradient(
                    search_top_c,
                    search_bot_c,
                    srect.top,
                    srect.bottom,
                ) {
                    ctx.FillRoundedRectangle(&srr, &sgb);
                } else {
                    ctx.FillRoundedRectangle(&srr, &search_fallback_b);
                }
                draw_specular_rim(&self.surface, srect, srad, tokens, open_t);
                if self.search_focused || !self.query.is_empty() {
                    ctx.DrawRoundedRectangle(&srr, &accent_b, 1.2, None);
                }

                let placeholder = self.lang.t("dock.search");
                let icon_col = if !self.query.is_empty() || self.search_focused {
                    text_c
                } else {
                    sub_c
                };
                let scy = (srect.top + srect.bottom) * 0.5;
                let _ = draw_vec_search(&self.surface, srect.left + 19.0, scy, 14.5, icon_col);
                let label_str = if self.query.is_empty() {
                    placeholder
                } else {
                    self.query.as_str()
                };
                let lw: Vec<u16> = label_str.encode_utf16().collect();
                let text_rect = D2D_RECT_F {
                    left: srect.left + 34.0,
                    top: srect.top,
                    right: srect.right - 34.0,
                    bottom: srect.bottom,
                };
                ctx.DrawText(
                    &lw,
                    &font_search,
                    &text_rect,
                    if self.query.is_empty() {
                        &sub_b
                    } else {
                        &text_b
                    },
                    windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );

                // Clean accent caret when focused
                if self.search_focused {
                    let measured_q = if self.query.is_empty() {
                        0.0
                    } else {
                        self.surface.measure_text_width(&self.query, &font_search)
                    };
                    let text_mid = (text_rect.left + text_rect.right) * 0.5;
                    let caret_x = if self.query.is_empty() {
                        let ph_w = self.surface.measure_text_width(placeholder, &font_search);
                        (text_mid - ph_w * 0.5 - 2.0).max(text_rect.left + 2.0)
                    } else {
                        (text_mid + measured_q * 0.5 + 2.0).min(text_rect.right - 2.0)
                    };
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: caret_x,
                            y: scy - 7.5,
                        },
                        D2D_POINT_2F {
                            x: caret_x,
                            y: scy + 7.5,
                        },
                        &accent_b,
                        1.6,
                        None,
                    );
                }

                // Tactile clear `×` button when query is non-empty
                if let Some(cr) = self.search_clear_rect() {
                    let ccx = (cr.left + cr.right) * 0.5;
                    let ccy = (cr.top + cr.bottom) * 0.5;
                    let clear_bg = color_with_alpha(
                        if self.clear_hovered {
                            tokens.surface_hover
                        } else {
                            tokens.pill_glass_bg
                        },
                        open_t,
                    );
                    if let Ok(cb) = self.surface.get_or_create_brush(clear_bg) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: ccx, y: ccy },
                                radiusX: 8.5,
                                radiusY: 8.5,
                            },
                            &cb,
                        );
                    }
                    let d = 2.8;
                    let xb = if self.clear_hovered { &text_b } else { &sub_b };
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: ccx - d,
                            y: ccy - d,
                        },
                        D2D_POINT_2F {
                            x: ccx + d,
                            y: ccy + d,
                        },
                        xb,
                        1.4,
                        None,
                    );
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: ccx + d,
                            y: ccy - d,
                        },
                        D2D_POINT_2F {
                            x: ccx - d,
                            y: ccy + d,
                        },
                        xb,
                        1.4,
                        None,
                    );
                }

                if self.filtered.is_empty() {
                    let show_loading =
                        self.apps.is_empty() && (self.is_scanning || is_apps_scan_in_progress());
                    if show_loading {
                        // Draw smooth orbiting loading dots while first-launch scan is running
                        let t = self.opened_at.elapsed().as_secs_f32();
                        let spin_cx = self.w_dip * 0.5;
                        let spin_cy = gt + 76.0;
                        let r_orbit = 14.0_f32;
                        for k in 0..8 {
                            let phase = t * 5.2 - (k as f32) * (std::f32::consts::TAU / 8.0);
                            let fade = ((8 - k) as f32 / 8.0).powf(1.6) * open_t;
                            let mut dot_c = text_c;
                            dot_c.a = (0.85 * fade).clamp(0.05, 0.92);
                            if let Ok(db) = self.surface.get_or_create_brush(dot_c) {
                                let angle = t * 4.0 + (k as f32) * (std::f32::consts::TAU / 8.0);
                                let _ = phase;
                                let dx = spin_cx + angle.cos() * r_orbit;
                                let dy = spin_cy + angle.sin() * r_orbit;
                                let rad = 2.0 + 1.1 * ((8 - k) as f32 / 8.0);
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: dx, y: dy },
                                        radiusX: rad,
                                        radiusY: rad,
                                    },
                                    &db,
                                );
                            }
                        }
                        let loading_msg = self.lang.t("lp.loading");
                        let ew: Vec<u16> = loading_msg.encode_utf16().collect();
                        ctx.DrawText(
                            &ew,
                            &font_search,
                            &D2D_RECT_F {
                                left: 0.0,
                                top: gt + 104.0,
                                right: self.w_dip,
                                bottom: gt + 148.0,
                            },
                            &sub_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    } else {
                        let empty_msg = self.lang.t("lp.no_apps");
                        let ew: Vec<u16> = empty_msg.encode_utf16().collect();
                        ctx.DrawText(
                            &ew,
                            &font_search,
                            &D2D_RECT_F {
                                left: 0.0,
                                top: gt + 80.0,
                                right: self.w_dip,
                                bottom: gt + 130.0,
                            },
                            &sub_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }

                // Render visible page(s) during smooth horizontal spring swipe!
                let base_icon_sz = 64.0_f32;
                let first_vis_p = (page_pos.floor() as isize).max(0) as usize;
                let last_vis_p =
                    ((page_pos.ceil() as isize).max(0) as usize).min(pages.saturating_sub(1));

                for p in first_vis_p..=last_vis_p {
                    let page_dx = (p as f32 - page_pos) * page_stride_x;
                    let page_alpha =
                        (1.0 - (p as f32 - page_pos).abs() * 0.55).clamp(0.0, 1.0) * open_t;
                    if page_alpha <= 0.01 {
                        continue;
                    }
                    let slice = self.page_slice_at(p);
                    for (slot, &app_idx) in slice.iter().enumerate() {
                        let col = slot % COLS;
                        let row = slot / COLS;
                        let raw_cx = gl + col as f32 * cw + cw * 0.5 + page_dx;
                        let raw_top = gt + row as f32 * ch;
                        // Apply smooth macOS Launchpad open/close zoom centered on screen
                        let cx = cx_screen + (raw_cx - cx_screen) * zoom;
                        let cell_top = cy_screen + (raw_top - cy_screen) * zoom;

                        let hover_scale = if p == self.page {
                            self.hover_springs[slot].value.clamp(0.88, 1.20)
                        } else {
                            1.0
                        };
                        let hover_t = if hover_scale >= 1.0 {
                            ((hover_scale - 1.0) / 0.065).clamp(0.0, 1.0)
                        } else {
                            0.45
                        };
                        let icon_sz = base_icon_sz * zoom * hover_scale;
                        let lift_y = if hover_scale >= 1.0 {
                            -2.5 * hover_t
                        } else {
                            0.8
                        };

                        if hover_t > 0.04 && p == self.page {
                            let hov_rect = D2D_RECT_F {
                                left: cx - 54.0 * zoom,
                                top: cell_top + 2.0,
                                right: cx + 54.0 * zoom,
                                bottom: cell_top + base_icon_sz * zoom + 44.0,
                            };
                            let hc = color_with_alpha(
                                tokens.pill_glass_bg,
                                (if tokens.dark { 0.72 } else { 0.85 }) * open_t * hover_t,
                            );
                            if let Ok(hb) = self.surface.get_or_create_brush(hc) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: hov_rect,
                                        radiusX: tokens.radii.popover,
                                        radiusY: tokens.radii.popover,
                                    },
                                    &hb,
                                );
                            }
                            draw_specular_rim(
                                &self.surface,
                                hov_rect,
                                tokens.radii.popover,
                                tokens,
                                0.55 * open_t * hover_t,
                            );
                        }

                        let app = &self.apps[app_idx];
                        let icon_cy = cell_top + 10.0 + base_icon_sz * zoom * 0.5 + lift_y;
                        let dest = D2D_RECT_F {
                            left: cx - icon_sz * 0.5,
                            top: icon_cy - icon_sz * 0.5,
                            right: cx + icon_sz * 0.5,
                            bottom: icon_cy + icon_sz * 0.5,
                        };

                        if let Some(Some(bmp)) = self.icons.get(&app.launch_path) {
                            let src = D2D_RECT_F {
                                left: 0.0,
                                top: 0.0,
                                right: bmp.width as f32,
                                bottom: bmp.height as f32,
                            };
                            ctx.DrawBitmap(
                                &bmp.bitmap,
                                Some(&dest),
                                page_alpha,
                                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                Some(&src),
                                None,
                            );
                        } else {
                            // Optically weighted jewel-toned macOS squircle fallback tile
                            let inset = (icon_sz * 0.085).round().max(2.0);
                            let tile_r = D2D_RECT_F {
                                left: dest.left + inset,
                                top: dest.top + inset,
                                right: dest.right - inset,
                                bottom: dest.bottom - inset,
                            };
                            let tile_rad = ((tile_r.right - tile_r.left) * 0.24).max(8.0);
                            let mut h_val: u32 = 2166136261;
                            for b in app.name.as_bytes() {
                                h_val = h_val.wrapping_mul(16777619) ^ (*b as u32);
                            }
                            const FALLBACK_PALETTES: [([f32; 3], [f32; 3]); 6] = [
                                ([0.22, 0.58, 0.98], [0.10, 0.36, 0.84]),
                                ([0.58, 0.38, 0.96], [0.36, 0.20, 0.78]),
                                ([0.16, 0.76, 0.68], [0.08, 0.50, 0.56]),
                                ([0.96, 0.44, 0.36], [0.78, 0.22, 0.28]),
                                ([0.26, 0.78, 0.46], [0.12, 0.54, 0.30]),
                                ([0.38, 0.48, 0.94], [0.22, 0.28, 0.72]),
                            ];
                            let (c_top, c_bot) =
                                FALLBACK_PALETTES[(h_val as usize) % FALLBACK_PALETTES.len()];
                            let top_f = D2D1_COLOR_F {
                                r: c_top[0],
                                g: c_top[1],
                                b: c_top[2],
                                a: 0.95 * page_alpha,
                            };
                            let bot_f = D2D1_COLOR_F {
                                r: c_bot[0],
                                g: c_bot[1],
                                b: c_bot[2],
                                a: 0.97 * page_alpha,
                            };
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: tile_r.left + 0.5,
                                        top: tile_r.top + 1.8,
                                        right: tile_r.right - 0.5,
                                        bottom: tile_r.bottom + 2.2,
                                    },
                                    radiusX: tile_rad,
                                    radiusY: tile_rad,
                                },
                                &shadow_b,
                            );
                            let tile_rr = D2D1_ROUNDED_RECT {
                                rect: tile_r,
                                radiusX: tile_rad,
                                radiusY: tile_rad,
                            };
                            if let Ok(fgb) = self.surface.get_or_create_vertical_gradient(
                                top_f,
                                bot_f,
                                tile_r.top,
                                tile_r.bottom,
                            ) {
                                ctx.FillRoundedRectangle(&tile_rr, &fgb);
                            } else if let Ok(fb) = self.surface.get_or_create_brush(bot_f) {
                                ctx.FillRoundedRectangle(&tile_rr, &fb);
                            }
                            draw_specular_rim(&self.surface, tile_r, tile_rad, tokens, page_alpha);
                            let init: String = app
                                .name
                                .chars()
                                .find(|c| c.is_alphanumeric())
                                .or_else(|| app.name.chars().next())
                                .into_iter()
                                .collect::<String>()
                                .to_uppercase();
                            let iw: Vec<u16> = init.encode_utf16().collect();
                            ctx.DrawText(
                                &iw,
                                &font_initial,
                                &tile_r,
                                &white_b,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }

                        // Golden badge if pinned in Launchpad, blue badge if pinned in Dock
                        let in_lp = self.is_lp_pinned(&app.launch_path);
                        let in_dock = self.is_pinned(&app.launch_path);
                        if in_lp {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: dest.right - 4.0,
                                        y: dest.top + 4.0,
                                    },
                                    radiusX: 5.0,
                                    radiusY: 5.0,
                                },
                                &lp_pin_b,
                            );
                        } else if in_dock {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: dest.right - 4.0,
                                        y: dest.top + 4.0,
                                    },
                                    radiusX: 4.0,
                                    radiusY: 4.0,
                                },
                                &pin_b,
                            );
                        }

                        let short_name: String = if app.name.chars().count() > 16 {
                            let mut s: String = app.name.chars().take(15).collect();
                            s.push('…');
                            s
                        } else {
                            app.name.clone()
                        };
                        let nw: Vec<u16> = short_name.encode_utf16().collect();
                        let label_top = cell_top + 10.0 + base_icon_sz * zoom + 6.0;
                        let lbl_rect = D2D_RECT_F {
                            left: cx - cw * 0.46,
                            top: label_top,
                            right: cx + cw * 0.46,
                            bottom: label_top + 28.0,
                        };
                        if tokens.dark {
                            ctx.DrawText(
                                &nw,
                                &font_label,
                                &D2D_RECT_F {
                                    left: lbl_rect.left,
                                    top: lbl_rect.top + 0.9,
                                    right: lbl_rect.right,
                                    bottom: lbl_rect.bottom + 0.9,
                                },
                                &label_shadow_b,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        ctx.DrawText(
                            &nw,
                            &font_label,
                            &lbl_rect,
                            &text_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }

                // Soft frosted pagination capsule + spring-interpolated pill dots at the bottom
                if pages > 1 {
                    let dy = self.dots_y();
                    let spacing = 18.0_f32;
                    let total_w = (pages.saturating_sub(1)) as f32 * spacing;
                    let start_x = self.w_dip * 0.5 - total_w * 0.5;
                    let pill_pad_x = 13.0_f32;
                    let pill_h = 20.0_f32;
                    let pager_pill = D2D_RECT_F {
                        left: start_x - pill_pad_x,
                        top: dy - pill_h * 0.5,
                        right: start_x + total_w + pill_pad_x,
                        bottom: dy + pill_h * 0.5,
                    };
                    if let Ok(pb) = self.surface.get_or_create_brush(color_with_alpha(
                        tokens.pill_glass_bg,
                        (if tokens.dark { 0.80 } else { 0.88 }) * open_t,
                    )) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: pager_pill,
                                radiusX: pill_h * 0.5,
                                radiusY: pill_h * 0.5,
                            },
                            &pb,
                        );
                    }
                    draw_specular_rim(
                        &self.surface,
                        pager_pill,
                        pill_h * 0.5,
                        tokens,
                        0.70 * open_t,
                    );

                    for p in 0..pages {
                        let cx = start_x + p as f32 * spacing;
                        let focus = (1.0 - (p as f32 - page_pos).abs()).clamp(0.0, 1.0);
                        let half_w = 2.9 + focus * 3.1;
                        let half_h = 2.9;
                        let dot_alpha = (0.34 + focus * 0.58) * open_t;
                        let dot_c = color_with_alpha(tokens.text, dot_alpha);
                        if let Ok(db) = self.surface.get_or_create_brush(dot_c) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: cx - half_w,
                                        top: dy - half_h,
                                        right: cx + half_w,
                                        bottom: dy + half_h,
                                    },
                                    radiusX: half_h,
                                    radiusY: half_h,
                                },
                                &db,
                            );
                        }
                    }
                }
                Some(())
            })();
            let _ = draw_ok;
        }
        let _ = frame.finish_immediate(&self.surface);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LaunchpadClickAction {
    FinishSwipe,
    SelectPage(usize),
    LaunchSlot(usize),
    Dismiss,
    Ignore,
}

#[allow(clippy::too_many_arguments)]
fn decide_launchpad_lbuttonup(
    was_drag_active: bool,
    was_dragged: bool,
    was_pointer_moved: bool,
    menu_open: bool,
    prev_pressed: Option<usize>,
    pressed_on_dots: bool,
    in_search: bool,
    hit_dot: Option<usize>,
    in_dots: bool,
    hit_slot: Option<usize>,
) -> LaunchpadClickAction {
    if was_dragged {
        return LaunchpadClickAction::FinishSwipe;
    }
    if !was_drag_active || menu_open {
        return LaunchpadClickAction::Ignore;
    }
    if in_search {
        return LaunchpadClickAction::Ignore;
    }
    if let Some(p) = hit_dot {
        return LaunchpadClickAction::SelectPage(p);
    }
    if in_dots || pressed_on_dots {
        return LaunchpadClickAction::Ignore;
    }
    if let Some(slot) = hit_slot {
        // Cancel-on-drag-off: only launch if released on the originally pressed slot without dragging
        if prev_pressed == Some(slot) && !was_pointer_moved {
            LaunchpadClickAction::LaunchSlot(slot)
        } else {
            LaunchpadClickAction::Ignore
        }
    } else if prev_pressed.is_some() {
        // Started on an app tile and dragged off onto empty background -> cancel cleanly without closing
        LaunchpadClickAction::Ignore
    } else {
        // Clicked unused empty background -> smoothly dismiss Launchpad like macOS
        LaunchpadClickAction::Dismiss
    }
}

fn hit_test_grid_tile(
    x: f32,
    y: f32,
    gl: f32,
    gt: f32,
    cw: f32,
    ch: f32,
    page_len: usize,
) -> Option<usize> {
    if x < gl || y < gt || cw <= 1.0 || ch <= 1.0 {
        return None;
    }
    let col = ((x - gl) / cw) as usize;
    let row = ((y - gt) / ch) as usize;
    if col >= COLS || row >= ROWS {
        return None;
    }
    let slot = row * COLS + col;
    if slot >= page_len {
        return None;
    }
    // Match the rendered visual app tile (icon + label hover capsule) so clicks in
    // empty margins between icons are recognized as unused background and dismiss cleanly.
    let cx = gl + col as f32 * cw + cw * 0.5;
    let cell_top = gt + row as f32 * ch;
    let half_w = 54.0_f32.min(cw * 0.48);
    let tile_top = cell_top + 2.0;
    let tile_bot = (cell_top + 108.0).min(cell_top + ch);
    if x >= cx - half_w && x <= cx + half_w && y >= tile_top && y <= tile_bot {
        Some(slot)
    } else {
        None
    }
}

fn handle_launchpad_rclick(x_px: i32, y_px: i32) {
    let info = LP.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return None;
        };
        let st = guard.as_mut()?;
        if st.menu_open || st.closing {
            return None;
        }
        let xd = x_px as f32 * 96.0 / st.dpi;
        let yd = y_px as f32 * 96.0 / st.dpi;
        let hit_app = st.hit_test_grid(xd, yd).and_then(|slot| {
            let app_idx = *st.page_slice().get(slot)?;
            let app = &st.apps[app_idx];
            Some((
                app.name.clone(),
                app.launch_path.clone(),
                st.is_lp_pinned(&app.launch_path),
                st.is_pinned(&app.launch_path),
            ))
        });
        if hit_app.is_some() {
            st.menu_open = true;
            return Some((
                st.hwnd,
                st.lang,
                st.theme.clone(),
                st.origin_x + x_px,
                st.origin_y + y_px,
                hit_app,
            ));
        }
        // Right-clicking unused empty Launchpad background (outside tiles, search bar, and
        // pagination dots) smoothly dismisses Launchpad like macOS.
        if !st.is_in_search_area(xd, yd) && !st.is_in_dots_area(xd, yd) {
            st.request_close();
        }
        None
    });

    let Some((
        lp_hwnd,
        lang,
        theme,
        screen_x_px,
        screen_y_px,
        Some((name, path, is_lp_pinned, is_dock_pinned)),
    )) = info
    else {
        return;
    };

    let entries = vec![
        PopoverEntry::Item {
            id: APP_OPEN,
            label: lang.t("common.open_verb").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: APP_ADMIN,
            label: lang.t("lp.run_admin").into(),
            danger: false,
        },
        PopoverEntry::Separator,
        PopoverEntry::Item {
            id: APP_LP_PIN_TOGGLE,
            label: if is_lp_pinned {
                lang.t("lp.unpin")
            } else {
                lang.t("lp.pin")
            }
            .into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: APP_PIN_TOGGLE,
            label: if is_dock_pinned {
                lang.t("dock.unpin")
            } else {
                lang.t("lp.pin_dock")
            }
            .into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: APP_LOCATION,
            label: lang.t("lp.open_location").into(),
            danger: false,
        },
    ];

    let choice = show_glass_popover_themed_rtl(
        screen_x_px,
        screen_y_px,
        PopoverAnchor::BelowTopBar,
        &theme,
        lang.is_rtl(),
        entries,
    );
    LP.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.menu_open = false;
                match choice {
                    Some(APP_OPEN) => {
                        launch_app(&path, "");
                        st.closed = true;
                    }
                    Some(APP_ADMIN) => {
                        launch_app_as_admin(&path);
                        st.closed = true;
                    }
                    Some(APP_LP_PIN_TOGGLE) => {
                        st.toggle_lp_pin(&path);
                        force_foreground_window(lp_hwnd);
                        st.render();
                    }
                    Some(APP_PIN_TOGGLE) => {
                        if is_dock_pinned {
                            st.pinned_lower.remove(&path.to_ascii_lowercase());
                            st.outcome = LaunchpadOutcome::UnpinFromDock { path };
                        } else {
                            st.pinned_lower.insert(path.to_ascii_lowercase());
                            st.outcome = LaunchpadOutcome::PinToDock { name, path };
                        }
                        st.closed = true;
                    }
                    Some(APP_LOCATION) => {
                        open_file_location(&path);
                        st.closed = true;
                    }
                    _ => {
                        force_foreground_window(lp_hwnd);
                        st.render();
                    }
                }
            }
        }
    });
}

unsafe extern "system" fn lp_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        lp_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn lp_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut use_ibeam = false;
                LP.with(|c| {
                    if let Ok(guard) = c.try_borrow() {
                        if let Some(st) = guard.as_ref() {
                            let mut pt = windows::Win32::Foundation::POINT::default();
                            if GetCursorPos(&mut pt).is_ok() {
                                let _ =
                                    windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
                                let xd = pt.x as f32 * 96.0 / st.dpi;
                                let yd = pt.y as f32 * 96.0 / st.dpi;
                                let sr = st.search_rect();
                                let in_clear = st
                                    .search_clear_rect()
                                    .map(|cr| {
                                        xd >= cr.left
                                            && xd <= cr.right
                                            && yd >= cr.top
                                            && yd <= cr.bottom
                                    })
                                    .unwrap_or(false);
                                if !in_clear
                                    && xd >= sr.left
                                    && xd <= sr.right
                                    && yd >= sr.top
                                    && yd <= sr.bottom
                                {
                                    use_ibeam = true;
                                }
                            }
                        }
                    }
                });
                let cur = LoadCursorW(None, if use_ibeam { IDC_IBEAM } else { IDC_ARROW })
                    .unwrap_or_default();
                let _ = SetCursor(cur);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut need_capture = false;
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.closing || st.menu_open {
                            return;
                        }
                        let xd = x as f32 * 96.0 / st.dpi;
                        let yd = y as f32 * 96.0 / st.dpi;
                        if st.is_in_search_area(xd, yd) {
                            let clicked_clear = st
                                .search_clear_rect()
                                .map(|cr| {
                                    xd >= cr.left
                                        && xd <= cr.right
                                        && yd >= cr.top
                                        && yd <= cr.bottom
                                })
                                .unwrap_or(false);
                            st.search_focused = true;
                            st.drag_active = false;
                            st.drag_moved = false;
                            st.pointer_moved = false;
                            st.pressed_slot = None;
                            st.pressed_on_dots = false;
                            if clicked_clear {
                                st.query.clear();
                                st.clear_hovered = false;
                                st.refilter();
                            }
                            st.render();
                            return;
                        }
                        if st.search_focused {
                            st.search_focused = false;
                        }
                        st.pressed_on_dots = st.is_in_dots_area(xd, yd);
                        st.pressed_slot = if st.pressed_on_dots {
                            None
                        } else {
                            st.hit_test_grid(xd, yd)
                        };
                        st.drag_active = true;
                        st.drag_moved = false;
                        st.pointer_moved = false;
                        st.drag_start_x_dip = xd;
                        st.drag_start_y_dip = yd;
                        st.drag_last_x_dip = xd;
                        st.drag_base_page = st.page_spring.value;
                        st.drag_vel_pages = 0.0;
                        st.drag_last_t = Instant::now();
                        st.mark_animating();
                        need_capture = true;
                    }
                }
            });
            if need_capture {
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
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
                        let xd = x as f32 * 96.0 / st.dpi;
                        let yd = y as f32 * 96.0 / st.dpi;
                        if st.drag_active {
                            let dx = xd - st.drag_start_x_dip;
                            let dy = yd - st.drag_start_y_dip;
                            if dx.hypot(dy) > 10.0 {
                                st.pointer_moved = true;
                            }
                            let can_swipe = !st.pressed_on_dots && st.page_count() > 1;
                            if can_swipe
                                && (st.drag_moved
                                    || (dx.abs() > 12.0 && dx.abs() >= dy.abs() * 1.1))
                            {
                                st.drag_moved = true;
                                st.hovered = None;
                                st.pressed_slot = None;
                                let stride = (st.w_dip * 0.84).max(320.0);
                                let max_p = st.page_count().saturating_sub(1) as f32;
                                let raw_p = st.drag_base_page - dx / stride;
                                let clamped = if raw_p < 0.0 {
                                    raw_p * 0.28
                                } else if raw_p > max_p {
                                    max_p + (raw_p - max_p) * 0.28
                                } else {
                                    raw_p
                                };
                                let now = Instant::now();
                                let dt = (now - st.drag_last_t).as_secs_f32().max(0.001);
                                let inst_v = -(xd - st.drag_last_x_dip) / stride / dt;
                                st.drag_vel_pages = st.drag_vel_pages * 0.6 + inst_v * 0.4;
                                st.drag_last_x_dip = xd;
                                st.drag_last_t = now;
                                st.page_spring.snap(clamped);
                                st.mark_animating();
                                return;
                            }
                        }
                        let sr = st.search_rect();
                        let next_sh =
                            xd >= sr.left && xd <= sr.right && yd >= sr.top && yd <= sr.bottom;
                        let next_ch = st
                            .search_clear_rect()
                            .map(|cr| {
                                xd >= cr.left && xd <= cr.right && yd >= cr.top && yd <= cr.bottom
                            })
                            .unwrap_or(false);
                        let next = st.hit_test_grid(xd, yd);
                        if next != st.hovered
                            || next_sh != st.search_hovered
                            || next_ch != st.clear_hovered
                        {
                            st.hovered = next;
                            st.search_hovered = next_sh;
                            st.clear_hovered = next_ch;
                            st.mark_animating();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        if st.hovered.is_some()
                            || st.pressed_slot.is_some()
                            || st.search_hovered
                            || st.clear_hovered
                        {
                            st.hovered = None;
                            st.pressed_slot = None;
                            st.search_hovered = false;
                            st.clear_hovered = false;
                            st.mark_animating();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                LP.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let w = (r.right - r.left).max(1);
                            let h = (r.bottom - r.top).max(1);
                            st.dpi = new_dpi;
                            st.origin_x = r.left;
                            st.origin_y = r.top;
                            st.w_dip = w as f32 * 96.0 / new_dpi;
                            st.h_dip = h as f32 * 96.0 / new_dpi;
                            let _ = SetWindowPos(
                                hwnd,
                                HWND::default(),
                                r.left,
                                r.top,
                                w,
                                h,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                            let _ = st.surface.resize(w as u32, h as u32, new_dpi);
                            *st.cached_fonts.get_mut() = None;
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.drag_active {
                            st.pointer_moved = true;
                        }
                        let pages = st.page_count();
                        st.wheel_accum += delta;
                        if st.wheel_accum <= -120 {
                            st.wheel_accum = 0;
                            if st.page + 1 < pages {
                                let next = st.page + 1;
                                st.set_page(next);
                            }
                        } else if st.wheel_accum >= 120 {
                            st.wheel_accum = 0;
                            if st.page > 0 {
                                let prev = st.page - 1;
                                st.set_page(prev);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.pressed_slot.take().is_some() {
                            st.mark_animating();
                        }
                        st.pressed_on_dots = false;
                        if st.drag_active {
                            st.drag_active = false;
                            if st.drag_moved {
                                let max_p = st.page_count().saturating_sub(1);
                                let projected = (st.page_spring.value + st.drag_vel_pages * 0.14)
                                    .round()
                                    .clamp(0.0, max_p as f32)
                                    as usize;
                                st.page = projected;
                                st.page_spring.set_target(projected as f32);
                                st.schedule_visible_icons();
                                st.mark_animating();
                            }
                            st.drag_moved = false;
                            st.pointer_moved = false;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut should_release_capture = false;
            let mut launch_target: Option<String> = None;
            // Read and clear drag/press state BEFORE calling ReleaseCapture(), because
            // Win32 ReleaseCapture() synchronously sends WM_CAPTURECHANGED which resets drag state!
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let prev_pressed = st.pressed_slot.take();
                        let pressed_on_dots = st.pressed_on_dots;
                        st.pressed_on_dots = false;
                        if prev_pressed.is_some() {
                            st.mark_animating();
                        }
                        let was_drag_active = st.drag_active;
                        let was_dragged = st.drag_active && st.drag_moved;
                        let was_pointer_moved = st.drag_active && st.pointer_moved;
                        should_release_capture = was_drag_active;
                        st.drag_active = false;
                        st.drag_moved = false;
                        st.pointer_moved = false;

                        let xd = x as f32 * 96.0 / st.dpi;
                        let yd = y as f32 * 96.0 / st.dpi;
                        let action = decide_launchpad_lbuttonup(
                            was_drag_active,
                            was_dragged,
                            was_pointer_moved,
                            st.menu_open,
                            prev_pressed,
                            pressed_on_dots,
                            st.is_in_search_area(xd, yd),
                            st.hit_test_dot(xd, yd),
                            st.is_in_dots_area(xd, yd),
                            st.hit_test_grid(xd, yd),
                        );

                        match action {
                            LaunchpadClickAction::FinishSwipe => {
                                let max_p = st.page_count().saturating_sub(1);
                                let projected = (st.page_spring.value + st.drag_vel_pages * 0.14)
                                    .round()
                                    .clamp(0.0, max_p as f32)
                                    as usize;
                                st.page = projected;
                                st.page_spring.set_target(projected as f32);
                                st.schedule_visible_icons();
                                st.mark_animating();
                            }
                            LaunchpadClickAction::SelectPage(p) => {
                                st.set_page(p);
                            }
                            LaunchpadClickAction::LaunchSlot(slot) => {
                                if let Some(&app_idx) = st.page_slice().get(slot) {
                                    launch_target = Some(st.apps[app_idx].launch_path.clone());
                                }
                                st.request_close();
                            }
                            LaunchpadClickAction::Dismiss => {
                                st.request_close();
                            }
                            LaunchpadClickAction::Ignore => {}
                        }
                    }
                }
            });
            if should_release_capture {
                let _ = ReleaseCapture();
            }
            if let Some(path) = launch_target {
                launch_app(&path, "");
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            handle_launchpad_rclick(x, y);
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                if !ch.is_control() {
                    LP.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.search_focused = true;
                                st.query.push(ch);
                                st.refilter();
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            if !st.query.is_empty() {
                                st.query.clear();
                                st.search_focused = false;
                                st.refilter();
                            } else if st.search_focused {
                                st.search_focused = false;
                                st.render();
                            } else {
                                st.request_close();
                            }
                        } else if vk == VK_BACK.0 {
                            if st.search_focused || !st.query.is_empty() {
                                st.query.pop();
                                if st.query.is_empty() {
                                    st.search_focused = false;
                                }
                                st.refilter();
                            }
                        } else if vk == VK_RETURN.0 {
                            if let Some(&first) = st.page_slice().first() {
                                launch_app(&st.apps[first].launch_path, "");
                                st.request_close();
                            }
                        } else if (vk == VK_RIGHT.0 || vk == VK_NEXT.0)
                            && st.page + 1 < st.page_count()
                        {
                            let next = st.page + 1;
                            st.set_page(next);
                        } else if (vk == VK_LEFT.0 || vk == VK_PRIOR.0) && st.page > 0 {
                            let prev = st.page - 1;
                            st.set_page(prev);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_LP_ICON_READY => {
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.pull_ready_icons_from_cache() {
                            st.mark_animating();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_LP_APPS_READY => {
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.sync_apps_from_cache();
                    }
                }
            });
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if state != WA_INACTIVE {
                            st.activated = true;
                        } else if !st.menu_open
                            && st.activated
                            && st.opened_at.elapsed().as_millis() > 180
                        {
                            st.request_close();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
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

pub fn show_launchpad(
    dock_pinned_paths: &[String],
    launchpad_pinned_paths: &[String],
    lang: UiLang,
    dark_mode: bool,
) -> LaunchpadResult {
    let theme = ThemeConfig {
        dark_mode,
        ..ThemeConfig::default()
    };
    show_launchpad_themed(dock_pinned_paths, launchpad_pinned_paths, lang, &theme)
}

pub fn show_launchpad_themed(
    dock_pinned_paths: &[String],
    launchpad_pinned_paths: &[String],
    lang: UiLang,
    theme: &ThemeConfig,
) -> LaunchpadResult {
    let tokens = DesignTokens::from_theme(theme);
    let dark_mode = tokens.dark;
    let empty_res = LaunchpadResult {
        dock_action: LaunchpadOutcome::None,
        updated_launchpad_pins: None,
    };
    if LP_OPEN.swap(true, Ordering::SeqCst) {
        return empty_res;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            LP_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return empty_res;
        };
        LP_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(lp_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellLaunchpad"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let mon = monitor_from_cursor();
        let ox = mon.rect.left;
        let oy = mon.rect.top;
        let sw = mon.width();
        let sh = mon.height();
        let dpi = mon.dpi;
        let backdrop_style = if tokens.effects.blur_enabled {
            BackdropStyle::BlurBehind
        } else {
            BackdropStyle::None
        };

        let mut host_opt = LP_HOST.with(|h| h.borrow_mut().take());
        let (hwnd, surface) = if let Some(host) = host_opt.take() {
            if IsWindow(host.hwnd).as_bool() {
                apply_backdrop_ex(host.hwnd, backdrop_style, dark_mode, false);
                let _ = SetWindowPos(host.hwnd, HWND_TOPMOST, ox, oy, sw, sh, SWP_NOACTIVATE);
                let Ok(surface) =
                    GfxSurface::new(host.hwnd, sw.max(1) as u32, sh.max(1) as u32, dpi)
                else {
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(host.hwnd);
                    return empty_res;
                };
                (host.hwnd, surface)
            } else {
                let _ = host;
                let Ok(hwnd) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    w!("GlassShellLaunchpad"),
                    w!("Launchpad"),
                    WS_POPUP,
                    ox,
                    oy,
                    sw,
                    sh,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                ) else {
                    return empty_res;
                };
                apply_backdrop_ex(hwnd, backdrop_style, dark_mode, false);
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, ox, oy, sw, sh, SWP_NOACTIVATE);
                let Ok(surface) = GfxSurface::new(hwnd, sw.max(1) as u32, sh.max(1) as u32, dpi)
                else {
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                    return empty_res;
                };
                (hwnd, surface)
            }
        } else {
            let Ok(hwnd) = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                w!("GlassShellLaunchpad"),
                w!("Launchpad"),
                WS_POPUP,
                ox,
                oy,
                sw,
                sh,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return empty_res;
            };

            apply_backdrop_ex(hwnd, backdrop_style, dark_mode, false);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, ox, oy, sw, sh, SWP_NOACTIVATE);

            let Ok(surface) = GfxSurface::new(hwnd, sw.max(1) as u32, sh.max(1) as u32, dpi) else {
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                return empty_res;
            };
            (hwnd, surface)
        };
        let icons = HashMap::new();

        // Instant open from in-memory or persistent disk cache; single-flight background scan
        // updates progressively if cache is missing, from disk, or stale.
        let (apps_rev, initial_apps) = get_cached_installed_apps_with_rev();
        let needs_scan = !is_installed_apps_cache_fresh()
            || initial_apps.is_empty()
            || is_apps_scan_in_progress();
        let loader_alive = Arc::new(AtomicBool::new(true));

        let pinned_lower: HashSet<String> = dock_pinned_paths
            .iter()
            .map(|p| p.to_ascii_lowercase())
            .collect();

        let anim_on = tokens.motion.enabled;
        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if anim_on {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let page_spring = Spring::new(0.0, tokens.motion.open_spring);
        let hover_springs = std::array::from_fn(|_| Spring::new(1.0, tokens.motion.snappy_spring));

        let st = LaunchpadState {
            hwnd,
            surface,
            cached_fonts: RefCell::new(None),
            lang,
            theme: theme.clone(),
            tokens,
            dpi,
            origin_x: ox,
            origin_y: oy,
            w_dip: sw as f32 * 96.0 / dpi,
            h_dip: sh as f32 * 96.0 / dpi,
            tracking_mouse: false,
            query: String::new(),
            apps: initial_apps,
            apps_rev,
            is_scanning: needs_scan || is_apps_scan_in_progress(),
            filtered: Vec::new(),
            pinned_lower,
            lp_pinned_order: launchpad_pinned_paths.to_vec(),
            lp_pins_dirty: false,
            icons,
            queued_icons: HashSet::new(),
            pending_icon_uploads: Arc::new(Mutex::new(Vec::new())),
            has_pending_icons: Arc::new(AtomicBool::new(false)),
            loader_alive: Arc::clone(&loader_alive),
            page: 0,
            hovered: None,
            pressed_slot: None,
            pressed_on_dots: false,
            search_focused: false,
            search_hovered: false,
            clear_hovered: false,
            open_spring,
            page_spring,
            hover_springs,
            drag_active: false,
            drag_moved: false,
            pointer_moved: false,
            drag_start_x_dip: 0.0,
            drag_start_y_dip: 0.0,
            drag_last_x_dip: 0.0,
            drag_base_page: 0.0,
            drag_vel_pages: 0.0,
            drag_last_t: Instant::now(),
            wheel_accum: 0,
            closing: false,
            animating: anim_on,
            last_frame: Instant::now(),
            menu_open: false,
            activated: false,
            opened_at: Instant::now(),
            outcome: LaunchpadOutcome::None,
            closed: false,
            destroyed: false,
        };
        // Install state into LP BEFORE spawning background icon/app workers so early
        // WM_APP_LP_ICON_READY / WM_APP_LP_APPS_READY messages are never dropped.
        LP.with(|c| *c.borrow_mut() = Some(st));
        LP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.refilter();
                    st.render();
                }
            }
        });
        let _modal_guard = ActiveModalGuard::register(hwnd);

        if needs_scan {
            request_apps_scan_notify(
                hwnd.0 as isize,
                WM_APP_LP_APPS_READY,
                Arc::clone(&loader_alive),
            );
        }
        LP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.sync_apps_from_cache();
                }
            }
        });

        let _ = SetWindowPos(hwnd, HWND_TOPMOST, ox, oy, sw, sh, SWP_SHOWWINDOW);
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);
        LP.with(|c| {
            if let Some(st) = c.borrow_mut().as_mut() {
                st.last_frame = Instant::now();
            }
        });

        let mut msg = MSG::default();
        loop {
            let closed = LP.with(|c| c.borrow().as_ref().map(|s| s.closed).unwrap_or(true));
            if closed {
                break;
            }
            let mut quit_received = false;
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
            let (closed_after, anim_after) = LP.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|s| (s.closed, s.animating))
                    .unwrap_or((true, false))
            });
            if closed_after {
                break;
            }
            if anim_after {
                let still_anim = LP.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.step_frame();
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
            }
        }

        loader_alive.store(false, Ordering::Relaxed);
        let (result, host_back) = LP.with(|c| {
            if let Some(s) = c.borrow_mut().take() {
                let res = LaunchpadResult {
                    dock_action: s.outcome,
                    updated_launchpad_pins: if s.lp_pins_dirty {
                        Some(s.lp_pinned_order)
                    } else {
                        None
                    },
                };
                let host = if !s.destroyed && IsWindow(s.hwnd).as_bool() {
                    let _ = ShowWindow(s.hwnd, SW_HIDE);
                    apply_backdrop_ex(s.hwnd, BackdropStyle::None, s.tokens.dark, false);
                    let _ = SetWindowPos(
                        s.hwnd,
                        HWND::default(),
                        0,
                        0,
                        1,
                        1,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW,
                    );
                    Some(LpHost { hwnd: s.hwnd })
                } else {
                    None
                };
                drop(s.icons);
                drop(s.surface);
                drop(s.apps);
                (res, host)
            } else {
                (empty_res, None)
            }
        });
        LP_HOST.with(|h| *h.borrow_mut() = host_back);
        if let Ok(mut guard) = raw_icon_cache().lock() {
            guard.prune_expired();
        }
        glass_gfx::trim_gpu_memory();
        result
    }
}

/// Destroys the cached hidden Launchpad window and clears its icon cache on shutdown.
pub fn destroy_launchpad() {
    LP_HOST.with(|h| {
        if let Some(host) = h.borrow_mut().take() {
            unsafe {
                if IsWindow(host.hwnd).as_bool() {
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(host.hwnd);
                }
            }
        }
    });
    if let Some(cache_mtx) = LP_RAW_ICON_CACHE.get() {
        if let Ok(mut guard) = cache_mtx.lock() {
            guard.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use glass_core::UiLang;

    #[test]
    fn launchpad_context_menu_does_not_use_broken_wifi_open_network_key() {
        let src = include_str!("lib.rs");
        let needle = concat!("wifi.", "open_network");
        assert!(
            !src.contains(needle),
            "Launchpad must not reference broken i18n key {needle}"
        );
        assert_ne!(UiLang::En.t("common.open_verb"), "common.open_verb");
    }

    #[test]
    fn launchpad_grid_hitbox_treats_empty_margins_as_background() {
        // 7x5 grid starting at (200, 120) with wide 180x140 cells
        let (gl, gt, cw, ch) = (200.0, 120.0, 180.0, 140.0);
        // Center of slot 0 (col 0, row 0) -> cx = 290, cell_top = 120
        assert_eq!(
            super::hit_test_grid_tile(290.0, 165.0, gl, gt, cw, ch, 10),
            Some(0)
        );
        // Empty horizontal margin near cell edge (x = 205 < cx - 54 = 236) -> None (background)
        assert_eq!(
            super::hit_test_grid_tile(205.0, 165.0, gl, gt, cw, ch, 10),
            None
        );
        // Empty vertical margin below label (y = 250 > 120 + 108 = 228) -> None (background)
        assert_eq!(
            super::hit_test_grid_tile(290.0, 250.0, gl, gt, cw, ch, 10),
            None
        );
        // Empty slot beyond page_len -> None
        assert_eq!(
            super::hit_test_grid_tile(290.0, 120.0 + ch * 2.0 + 40.0, gl, gt, cw, ch, 10),
            None
        );
        // Outside grid -> None
        assert_eq!(
            super::hit_test_grid_tile(50.0, 50.0, gl, gt, cw, ch, 10),
            None
        );
    }

    #[test]
    fn launchpad_lbuttonup_dismisses_on_unused_background_and_preserves_controls() {
        use super::{decide_launchpad_lbuttonup, LaunchpadClickAction};

        // Click on unused empty background (even with minor hand jitter) -> Dismiss
        assert_eq!(
            decide_launchpad_lbuttonup(
                true, false, false, false, None, false, false, None, false, None
            ),
            LaunchpadClickAction::Dismiss
        );
        assert_eq!(
            decide_launchpad_lbuttonup(
                true, false, true, false, None, false, false, None, false, None
            ),
            LaunchpadClickAction::Dismiss
        );

        // Horizontal swipe -> FinishSwipe (never dismisses)
        assert_eq!(
            decide_launchpad_lbuttonup(
                true, true, true, false, None, false, false, None, false, None
            ),
            LaunchpadClickAction::FinishSwipe
        );

        // Click on app tile -> LaunchSlot; drag off app tile onto background -> Ignore
        assert_eq!(
            decide_launchpad_lbuttonup(
                true,
                false,
                false,
                false,
                Some(3),
                false,
                false,
                None,
                false,
                Some(3)
            ),
            LaunchpadClickAction::LaunchSlot(3)
        );
        assert_eq!(
            decide_launchpad_lbuttonup(
                true,
                false,
                false,
                false,
                Some(3),
                false,
                false,
                None,
                false,
                None
            ),
            LaunchpadClickAction::Ignore
        );

        // Search box and pagination dots -> do not dismiss
        assert_eq!(
            decide_launchpad_lbuttonup(
                true, false, false, false, None, false, true, None, false, None
            ),
            LaunchpadClickAction::Ignore
        );
        assert_eq!(
            decide_launchpad_lbuttonup(
                true,
                false,
                false,
                false,
                None,
                true,
                false,
                Some(2),
                true,
                None
            ),
            LaunchpadClickAction::SelectPage(2)
        );
        assert_eq!(
            decide_launchpad_lbuttonup(
                true, false, false, false, None, true, false, None, true, None
            ),
            LaunchpadClickAction::Ignore
        );
    }
}
