use glass_core::{
    BoundedLruCache, MemoryBudget, PerformanceConfig, Spring, ThemeConfig, UiLang,
};
use glass_gfx::{
    apply_backdrop_ex, color_with_alpha, dpi_from_wm_dpichanged, draw_vec_search,
    force_foreground_window, monitor_from_cursor, show_glass_popover_themed_rtl, ActiveModalGuard,
    BackdropStyle, DesignTokens, FontWeight, GfxSurface, IconBitmap, PopoverAnchor, PopoverEntry,
    TextAlign,
};
use glass_win_shell::{
    extract_icon_for_app, get_cached_installed_apps_with_rev, is_apps_scan_in_progress,
    is_installed_apps_cache_fresh, launch_app, launch_app_as_admin, open_file_location,
    request_apps_scan_notify, ComApartmentGuard, InstalledApp, WinXAction,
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
    CreateWindowExW, DefWindowProcW, DispatchMessageW, IsWindow, LoadCursorW, PeekMessageW,
    PostMessageW, PostQuitMessage, RegisterClassExW, SetWindowPos, ShowWindow, TranslateMessage,
    WaitMessage, HMENU, HWND_TOPMOST, IDC_ARROW, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED,
    WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONUP, WNDCLASSEXW,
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

const WX_PROGRAMS: usize = 101;
const WX_POWER: usize = 102;
const WX_EVENT: usize = 103;
const WX_SYSTEM: usize = 104;
const WX_DEVMGMT: usize = 105;
const WX_NET: usize = 106;
const WX_DISK: usize = 107;
const WX_PS: usize = 108;
const WX_PS_ADMIN: usize = 109;
const WX_TASKMGR: usize = 110;
const WX_CONTROL: usize = 111;
const WX_EXPLORER: usize = 112;
const WX_RUN: usize = 113;
const WX_DESKTOP: usize = 114;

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
    // High-Hz normalized macOS Launchpad springs + gesture swipe state
    open_spring: Spring,
    page_spring: Spring,
    hover_springs: [Spring; PER_PAGE],
    drag_active: bool,
    drag_moved: bool,
    drag_start_x_dip: f32,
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
        let sw = 280.0;
        let sh = 32.0;
        let sx = (self.w_dip - sw) * 0.5;
        let sy = 40.0;
        D2D_RECT_F { left: sx, top: sy, right: sx + sw, bottom: sy + sh }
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

    fn hit_test_grid(&self, x: f32, y: f32) -> Option<usize> {
        let (gl, gt, cw, ch) = self.grid_metrics();
        if x < gl || y < gt {
            return None;
        }
        let col = ((x - gl) / cw) as usize;
        let row = ((y - gt) / ch) as usize;
        if col >= COLS || row >= ROWS {
            return None;
        }
        let slot = row * COLS + col;
        let slice = self.page_slice();
        if slot < slice.len() {
            Some(slot)
        } else {
            None
        }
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
                if let Some(Some(cached_px)) =
                    cache_guard.as_deref_mut().and_then(|g| g.get(&path))
                {
                    ready_from_ram.push((path, Some(cached_px.clone())));
                } else if self.queued_icons.insert(path.clone()) {
                    missing_items.push((path, icon_path));
                }
            }
        }

        for (path, raw) in ready_from_ram {
            let bmp = raw.and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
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
                    if batch % 3 == 0 && alive.load(Ordering::Relaxed) {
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
                let bmp = raw.and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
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
            let bmp = raw.and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
            self.icons.insert(path, bmp);
            uploaded = true;
        }
        self.trim_distant_page_icons();
        uploaded
    }

    fn sync_apps_from_cache(&mut self) -> bool {
        let (rev, cached) = get_cached_installed_apps_with_rev();
        let scanning = is_apps_scan_in_progress();
        let changed = rev != self.apps_rev || cached.len() != self.apps.len() || scanning != self.is_scanning;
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
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0005, 0.025);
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
            let target = if self.hovered == Some(i) && !self.closing && !(self.drag_active && self.drag_moved) {
                1.13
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

        if self.apps.is_empty() && (self.is_scanning || is_apps_scan_in_progress()) && motion.enabled {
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
                D2D1_COLOR_F { r: 0.04, g: 0.05, b: 0.08, a: 0.66 * open_t }
            } else {
                color_with_alpha(tokens.surface_glass, 0.78 * open_t)
            };
            let search_c = color_with_alpha(tokens.surface_idle, open_t);
            let border_c = color_with_alpha(tokens.border, open_t);
            let text_c = color_with_alpha(tokens.text, 0.96 * open_t);
            let sub_c = color_with_alpha(tokens.muted, 0.78 * open_t);
            let dot_active_c = text_c;
            let dot_idle_c = color_with_alpha(tokens.muted, 0.36 * open_t);

            let draw_ok = (|| -> Option<()> {
                let bg_b = self.surface.get_or_create_brush(bg_c).ok()?;
                let search_b = self.surface.get_or_create_brush(search_c).ok()?;
                let border_b = self.surface.get_or_create_brush(border_c).ok()?;
                let text_b = self.surface.get_or_create_brush(text_c).ok()?;
                let sub_b = self.surface.get_or_create_brush(sub_c).ok()?;
                let dot_active_b = self.surface.get_or_create_brush(dot_active_c).ok()?;
                let dot_idle_b = self.surface.get_or_create_brush(dot_idle_c).ok()?;
                let pin_b = self
                    .surface
                    .get_or_create_brush(color_with_alpha(tokens.accent, 0.95 * open_t))
                    .ok()?;
                let lp_pin_b = self
                    .surface
                    .get_or_create_brush(color_with_alpha(tokens.warning, 0.98 * open_t))
                    .ok()?;
                let fallback_b = self
                    .surface
                    .get_or_create_brush(color_with_alpha(tokens.accent, 0.85 * open_t))
                    .ok()?;
                let white_b = self
                    .surface
                    .get_or_create_brush(color_with_alpha(tokens.text_inverse, 0.96 * open_t))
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
                            .create_font_ex(14.5 * ts, FontWeight::Regular, TextAlign::Center, rtl)
                            .ok()?;
                        let label = self
                            .surface
                            .create_font_ex(12.0 * ts, FontWeight::Regular, TextAlign::Center, rtl)
                            .ok()?;
                        let initial = self
                            .surface
                            .create_font_ex(22.0 * ts, FontWeight::Bold, TextAlign::Center, rtl)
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
                    &D2D_RECT_F { left: 0.0, top: 0.0, right: self.w_dip, bottom: self.h_dip },
                    &bg_b,
                );

                // Centered macOS Launchpad search bar
                let srect = self.search_rect();
                let srr = D2D1_ROUNDED_RECT { rect: srect, radiusX: 9.0, radiusY: 9.0 };
                ctx.FillRoundedRectangle(&srr, &search_b);
                ctx.DrawRoundedRectangle(&srr, &border_b, 0.9, None);

                let placeholder = self.lang.t("dock.search");
                let icon_col = if self.query.is_empty() { sub_c } else { text_c };
                let _ = draw_vec_search(
                    &self.surface,
                    srect.left + 17.0,
                    (srect.top + srect.bottom) * 0.5,
                    14.5,
                    icon_col,
                );
                let label_str = if self.query.is_empty() {
                    placeholder.to_string()
                } else {
                    format!("{}|", self.query)
                };
                let lw: Vec<u16> = label_str.encode_utf16().collect();
                let text_rect = D2D_RECT_F {
                    left: srect.left + 28.0,
                    top: srect.top,
                    right: srect.right - 12.0,
                    bottom: srect.bottom,
                };
                ctx.DrawText(
                    &lw,
                    &font_search,
                    &text_rect,
                    if self.query.is_empty() { &sub_b } else { &text_b },
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );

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
                            &D2D_RECT_F { left: 0.0, top: gt + 104.0, right: self.w_dip, bottom: gt + 148.0 },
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
                            &D2D_RECT_F { left: 0.0, top: gt + 80.0, right: self.w_dip, bottom: gt + 130.0 },
                            &sub_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }

                // Render visible page(s) during smooth horizontal spring swipe!
                let base_icon_sz = 64.0_f32;
                let first_vis_p = (page_pos.floor() as isize).max(0) as usize;
                let last_vis_p = ((page_pos.ceil() as isize).max(0) as usize).min(pages.saturating_sub(1));

                for p in first_vis_p..=last_vis_p {
                    let page_dx = (p as f32 - page_pos) * page_stride_x;
                    let page_alpha = (1.0 - (p as f32 - page_pos).abs() * 0.55).clamp(0.0, 1.0) * open_t;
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
                            self.hover_springs[slot].value.clamp(0.95, 1.25)
                        } else {
                            1.0
                        };
                        let hover_t = ((hover_scale - 1.0) / 0.13).clamp(0.0, 1.0);
                        let icon_sz = base_icon_sz * zoom * hover_scale;
                        let lift_y = -4.0 * hover_t;

                        if hover_t > 0.04 && p == self.page {
                            let hc = color_with_alpha(tokens.surface_hover, open_t * hover_t);
                            if let Ok(hb) = self.surface.get_or_create_brush(hc) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: D2D_RECT_F {
                                            left: cx - 58.0 * zoom,
                                            top: cell_top + 2.0,
                                            right: cx + 58.0 * zoom,
                                            bottom: cell_top + base_icon_sz * zoom + 46.0,
                                        },
                                        radiusX: 14.0,
                                        radiusY: 14.0,
                                    },
                                    &hb,
                                );
                            }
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
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT { rect: dest, radiusX: 15.0, radiusY: 15.0 },
                                &fallback_b,
                            );
                            let init: String = app.name.chars().take(1).collect::<String>().to_uppercase();
                            let iw: Vec<u16> = init.encode_utf16().collect();
                            ctx.DrawText(
                                &iw,
                                &font_initial,
                                &dest,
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
                                    point: D2D_POINT_2F { x: dest.right - 4.0, y: dest.top + 4.0 },
                                    radiusX: 5.0,
                                    radiusY: 5.0,
                                },
                                &lp_pin_b,
                            );
                        } else if in_dock {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: dest.right - 4.0, y: dest.top + 4.0 },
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
                        ctx.DrawText(
                            &nw,
                            &font_label,
                            &D2D_RECT_F {
                                left: cx - cw * 0.46,
                                top: label_top,
                                right: cx + cw * 0.46,
                                bottom: label_top + 28.0,
                            },
                            &text_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }

                // Pagination dots at the bottom
                let dy = self.dots_y();
                let spacing = 18.0_f32;
                let total_w = (pages.saturating_sub(1)) as f32 * spacing;
                let start_x = self.w_dip * 0.5 - total_w * 0.5;
                for p in 0..pages {
                    let cx = start_x + p as f32 * spacing;
                    let active = p == self.page;
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: dy },
                            radiusX: if active { 4.2 } else { 3.2 },
                            radiusY: if active { 4.2 } else { 3.2 },
                        },
                        if active { &dot_active_b } else { &dot_idle_b },
                    );
                }
                Some(())
            })();
            let _ = draw_ok;
        }
        let _ = frame.finish_immediate(&self.surface);
    }
}

fn handle_launchpad_rclick(x_px: i32, y_px: i32) {
    let info = LP.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return None;
        };
        let st = guard.as_mut()?;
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
        st.menu_open = true;
        Some((
            st.hwnd,
            st.lang,
            st.theme.clone(),
            st.origin_x + x_px,
            st.origin_y + y_px,
            hit_app,
        ))
    });

    let Some((lp_hwnd, lang, theme, screen_x_px, screen_y_px, hit_app)) = info else {
        return;
    };

    if let Some((name, path, is_lp_pinned, is_dock_pinned)) = hit_app {
        let entries = vec![
            PopoverEntry::Item {
                id: APP_OPEN,
                label: lang.t("common.open_verb").into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: APP_ADMIN,
                label: lang
                    .t("lp.run_admin")
                    .into(),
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
                label: lang
                    .t("lp.open_location")
                    .into(),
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
    } else {
        // Win+X Power User menu on empty Launchpad background
        let entries = vec![
            PopoverEntry::Item {
                id: WX_PROGRAMS,
                label: lang.t("dock.programs_features").into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: WX_POWER,
                label: lang.t("dock.power_options").into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: WX_EVENT,
                label: lang.t("dock.event_viewer").into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: WX_SYSTEM,
                label: lang.t("theme.system").into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: WX_DEVMGMT,
                label: lang.t("dock.device_manager").into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: WX_NET,
                label: lang.t("dock.network_connections").into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: WX_DISK,
                label: lang.t("dock.disk_management").into(),
                danger: false,
            },
            PopoverEntry::Separator,
            PopoverEntry::Item {
                id: WX_PS,
                label: "PowerShell".into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: WX_PS_ADMIN,
                label: lang
                    .t("lp.pwsh_admin")
                    .into(),
                danger: false,
            },
            PopoverEntry::Separator,
            PopoverEntry::Item {
                id: WX_TASKMGR,
                label: lang.t("dock.task_manager").into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: WX_CONTROL,
                label: lang.t("dock.control_panel").into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: WX_EXPLORER,
                label: lang.t("dock.file_explorer").into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: WX_RUN,
                label: lang.t("dock.run").into(),
                danger: false,
            },
            PopoverEntry::Item {
                id: WX_DESKTOP,
                label: lang.t("dock.desktop").into(),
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
                    if let Some(cmd) = choice {
                        let action = match cmd {
                            WX_PROGRAMS => Some(WinXAction::ProgramsAndFeatures),
                            WX_POWER => Some(WinXAction::PowerOptions),
                            WX_EVENT => Some(WinXAction::EventViewer),
                            WX_SYSTEM => Some(WinXAction::System),
                            WX_DEVMGMT => Some(WinXAction::DeviceManager),
                            WX_NET => Some(WinXAction::NetworkConnections),
                            WX_DISK => Some(WinXAction::DiskManagement),
                            WX_PS => Some(WinXAction::PowerShell),
                            WX_PS_ADMIN => Some(WinXAction::PowerShellAdmin),
                            WX_TASKMGR => Some(WinXAction::TaskManager),
                            WX_CONTROL => Some(WinXAction::ControlPanel),
                            WX_EXPLORER => Some(WinXAction::FileExplorer),
                            WX_RUN => Some(WinXAction::RunDialog),
                            WX_DESKTOP => Some(WinXAction::ShowDesktop),
                            _ => None,
                        };
                        if let Some(a) = action {
                            a.execute();
                            st.closed = true;
                        }
                    } else {
                        force_foreground_window(lp_hwnd);
                        st.render();
                    }
                }
            }
        });
    }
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

unsafe fn lp_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let xd = x as f32 * 96.0 / st.dpi;
                        st.drag_active = true;
                        st.drag_moved = false;
                        st.drag_start_x_dip = xd;
                        st.drag_last_x_dip = xd;
                        st.drag_base_page = st.page_spring.value;
                        st.drag_vel_pages = 0.0;
                        st.drag_last_t = Instant::now();
                        let _ = SetCapture(hwnd);
                    }
                }
            });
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
                            if dx.abs() > 8.0 {
                                st.drag_moved = true;
                                st.hovered = None;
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
                            }
                            return;
                        }
                        let next = st.hit_test_grid(xd, yd);
                        if next != st.hovered {
                            st.hovered = next;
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
                        if st.hovered.is_some() {
                            st.hovered = None;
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
                            *st.cached_fonts.borrow_mut() = None;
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
                        if st.drag_active {
                            st.drag_active = false;
                            if st.drag_moved {
                                let max_p = st.page_count().saturating_sub(1);
                                let projected = (st.page_spring.value + st.drag_vel_pages * 0.14)
                                    .round()
                                    .clamp(0.0, max_p as f32) as usize;
                                st.page = projected;
                                st.page_spring.set_target(projected as f32);
                                st.schedule_visible_icons();
                                st.mark_animating();
                            }
                            st.drag_moved = false;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let _ = ReleaseCapture();
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let was_dragged = st.drag_active && st.drag_moved;
                        st.drag_active = false;
                        st.drag_moved = false;
                        if was_dragged {
                            let max_p = st.page_count().saturating_sub(1);
                            let projected = (st.page_spring.value + st.drag_vel_pages * 0.14)
                                .round()
                                .clamp(0.0, max_p as f32) as usize;
                            st.page = projected;
                            st.page_spring.set_target(projected as f32);
                            st.schedule_visible_icons();
                            st.mark_animating();
                            return;
                        }

                        let xd = x as f32 * 96.0 / st.dpi;
                        let yd = y as f32 * 96.0 / st.dpi;
                        let sr = st.search_rect();
                        if xd >= sr.left - 8.0
                            && xd <= sr.right + 8.0
                            && yd >= sr.top - 6.0
                            && yd <= sr.bottom + 6.0
                        {
                            return;
                        }
                        if let Some(p) = st.hit_test_dot(xd, yd) {
                            st.set_page(p);
                            return;
                        }
                        if let Some(slot) = st.hit_test_grid(xd, yd) {
                            if let Some(&app_idx) = st.page_slice().get(slot) {
                                launch_app(&st.apps[app_idx].launch_path, "");
                            }
                        }
                        st.request_close();
                    }
                }
            });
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
                            st.request_close();
                        } else if vk == VK_BACK.0 {
                            st.query.pop();
                            st.refilter();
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
        WM_CLOSE | WM_DESTROY => {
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
                drop(host);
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
        let needs_scan =
            !is_installed_apps_cache_fresh() || initial_apps.is_empty() || is_apps_scan_in_progress();
        let loader_alive = Arc::new(AtomicBool::new(true));

        let pinned_lower: HashSet<String> =
            dock_pinned_paths.iter().map(|p| p.to_ascii_lowercase()).collect();

        let anim_on = tokens.motion.enabled;
        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if anim_on {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let page_spring = Spring::new(0.0, tokens.motion.open_spring);
        let hover_springs =
            std::array::from_fn(|_| Spring::new(1.0, tokens.motion.snappy_spring));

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
            open_spring,
            page_spring,
            hover_springs,
            drag_active: false,
            drag_moved: false,
            drag_start_x_dip: 0.0,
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
            request_apps_scan_notify(hwnd.0 as isize, WM_APP_LP_APPS_READY, Arc::clone(&loader_alive));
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
}
