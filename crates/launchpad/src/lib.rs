use glass_core::config::GeneralConfig;
use glass_core::{
    BoundedLruCache, GlassPreset, MemoryBudget, PerformanceConfig, Spring, ThemeConfig, UiLang,
};
use glass_gfx::{
    color_with_alpha, dpi_from_wm_dpichanged, draw_specular_rim, draw_tile_plate, draw_vec_search,
    force_foreground_window, monitor_from_cursor, os_backdrop_tier, show_glass_popover_themed_rtl,
    ActiveModalGuard, DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, IconBitmap,
    OsBackdropTier, PopoverAnchor, PopoverEntry, RoundedBlurBackdrop, TextAlign,
};
use glass_win_shell::fuzzy_app_score;
use glass_win_shell::{
    extract_icon_for_app, get_cached_installed_apps_with_rev, is_apps_scan_in_progress,
    is_installed_apps_cache_fresh, launch_app, launch_app_as_admin, open_file_location,
    request_apps_scan_notify, ComApartmentGuard, InstalledApp,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{w, Interface};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, IDWriteTextLayout};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_DOWN,
    VK_ESCAPE, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, IsWindow, LoadCursorW, PostMessageW,
    RegisterClassExW, SetCursor, SetWindowPos, ShowWindow, HMENU, HTCLIENT, HWND_TOPMOST,
    IDC_ARROW, IDC_IBEAM, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE,
    WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEHWHEEL,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_LP_ICON_READY: u32 = WM_APP + 77;
const WM_APP_LP_APPS_READY: u32 = WM_APP + 78;
const MAX_ICON_UPLOADS_PER_FRAME: usize = 2;
const LAUNCHPAD_OPEN_ZOOM_EXTRA: f32 = 0.045;
const LAUNCHPAD_BLUR_DIP: f32 = 28.0;
const LAUNCHPAD_PAGE_SPRING_RESPONSE: f32 = 0.42;
const LAUNCHPAD_PAGE_SPRING_DAMPING: f32 = 0.93;
const WHEEL_IDLE_RESET_MS: u64 = 180;
const WHEEL_PAGE_COOLDOWN_MS: u64 = 210;

type RawIconData = Option<(u32, u32, Arc<Vec<u8>>)>;

/// Deliberate macOS Launchpad page-switch spring (`0.40–0.44s`, `ζ = 0.93`), silky & bounce-free.
fn launchpad_page_spring_config(motion: glass_gfx::MotionTokens) -> glass_core::SpringConfig {
    motion.paced(glass_core::SpringConfig::from_response(
        LAUNCHPAD_PAGE_SPRING_RESPONSE,
        LAUNCHPAD_PAGE_SPRING_DAMPING,
        0.001,
    ))
}

/// Clamps outward swipe velocity when released past the first/last page boundary.
fn clamp_boundary_release_vel(pos: f32, max_p: f32, vel: f32) -> f32 {
    if (pos <= 0.0 && vel < 0.0) || (pos >= max_p && vel > 0.0) {
        0.0
    } else {
        vel.clamp(-8.0, 8.0)
    }
}

/// Coalesces wheel/trackpad deltas so one crisp notch advances strictly 1 page (never double-skips).
fn step_wheel_page(
    accum: &mut i32,
    last_at: &mut Option<Instant>,
    last_page_at: &mut Option<Instant>,
    delta: i32,
    threshold: i32,
    now: Instant,
) -> i32 {
    if delta == 0 {
        return 0;
    }
    if last_at
        .map(|prev| {
            now.saturating_duration_since(prev) > Duration::from_millis(WHEEL_IDLE_RESET_MS)
        })
        .unwrap_or(false)
    {
        *accum = 0;
    }
    if (*accum > 0 && delta < 0) || (*accum < 0 && delta > 0) {
        *accum = 0;
    }
    *last_at = Some(now);
    *accum = accum.saturating_add(delta);
    if accum.abs() < threshold {
        return 0;
    }
    let dir = if *accum > 0 { 1 } else { -1 };
    *accum = 0;
    if last_page_at
        .map(|prev| {
            now.saturating_duration_since(prev) < Duration::from_millis(WHEEL_PAGE_COOLDOWN_MS)
        })
        .unwrap_or(false)
    {
        return 0;
    }
    *last_page_at = Some(now);
    dir
}

/// Returns Launchpad pin badge state (`2` = Launchpad pinned, `1` = Dock pinned, `0` = unpinned).
fn compute_pin_flag(
    path: &str,
    lp_pinned_lower_ranks: &HashMap<String, usize>,
    dock_pinned_lower: &HashSet<String>,
) -> u8 {
    let lower = path.to_ascii_lowercase();
    if lp_pinned_lower_ranks.contains_key(&lower) {
        2
    } else if dock_pinned_lower.contains(&lower) {
        1
    } else {
        0
    }
}

/// Mirrors a visual pagination dot slot index for RTL layouts.
fn visual_dot_index(logical_page: usize, page_count: usize, rtl: bool) -> usize {
    if rtl {
        page_count.saturating_sub(1).saturating_sub(logical_page)
    } else {
        logical_page
    }
}

/// Apple-style progressive rubber-band resistance for overscrolling past page `0` or `max_page`.
pub fn rubberband_page_offset(raw: f32, max_page: f32) -> f32 {
    if !raw.is_finite() {
        return 0.0;
    }
    let mp = max_page.max(0.0);
    let c = 0.35_f32;
    let max_over = 0.28_f32;
    if raw < 0.0 {
        let over = -raw;
        -((over * c) / (1.0 + c * over)).min(max_over)
    } else if raw > mp {
        let over = raw - mp;
        mp + ((over * c) / (1.0 + c * over)).min(max_over)
    } else {
        raw
    }
}

/// Computes Launchpad's translucent frost alpha matching the live-glass specification:
/// Dark `0.34..=0.46`, Light `0.56..=0.68` when live blur is active.
pub fn compute_launchpad_frost_alpha(
    is_dark: bool,
    blur_active: bool,
    high_contrast: bool,
    preset: GlassPreset,
    custom_opacity: f32,
) -> f32 {
    if high_contrast || !blur_active {
        return if is_dark { 0.84 } else { 0.90 };
    }
    let d = match preset {
        GlassPreset::Clear => 0.0,
        GlassPreset::Balanced => 0.5,
        GlassPreset::Tinted => 1.0,
        GlassPreset::Custom => {
            if custom_opacity.is_finite() {
                ((custom_opacity - 0.15) / 0.80).clamp(0.0, 1.0)
            } else {
                0.5
            }
        }
    };
    if is_dark {
        0.34 + 0.12 * d
    } else {
        0.56 + 0.12 * d
    }
}

struct LpIconJob {
    path: String,
    icon_path: Option<String>,
    extract_px: u32,
    hwnd_raw: isize,
    alive: Arc<AtomicBool>,
    pending_uploads: Arc<Mutex<Vec<(String, RawIconData)>>>,
    has_pending: Arc<AtomicBool>,
}

struct LpIconWorkerState {
    queue: VecDeque<LpIconJob>,
    shutdown: bool,
}

/// Single serialized Condvar-sleeping background worker for Launchpad icon extraction
/// (prevents spawning unbounded STA COM threads during rapid paging/searching).
struct LpIconWorker {
    inner: Arc<(Mutex<LpIconWorkerState>, Condvar)>,
}

impl LpIconWorker {
    fn global() -> &'static Self {
        static WORKER: OnceLock<LpIconWorker> = OnceLock::new();
        WORKER.get_or_init(|| {
            let inner = Arc::new((
                Mutex::new(LpIconWorkerState {
                    queue: VecDeque::new(),
                    shutdown: false,
                }),
                Condvar::new(),
            ));
            let bg = Arc::clone(&inner);
            let _ = std::thread::Builder::new()
                .name("glass-lp-icons".to_string())
                .spawn(move || {
                    let _com = ComApartmentGuard::ensure_sta();
                    loop {
                        let batch = {
                            let (mtx, cv) = &*bg;
                            let Ok(mut guard) = mtx.lock() else {
                                return;
                            };
                            while guard.queue.is_empty() && !guard.shutdown {
                                guard = match cv.wait(guard) {
                                    Ok(g) => g,
                                    Err(e) => e.into_inner(),
                                };
                            }
                            if guard.shutdown {
                                return;
                            }
                            let mut jobs = Vec::with_capacity(guard.queue.len().min(32));
                            while jobs.len() < 32 {
                                if let Some(j) = guard.queue.pop_front() {
                                    jobs.push(j);
                                } else {
                                    break;
                                }
                            }
                            jobs
                        };

                        let mut processed = 0usize;
                        let mut last_notify: Option<(isize, Arc<AtomicBool>)> = None;
                        for job in batch {
                            if !job.alive.load(Ordering::Acquire) {
                                continue;
                            }
                            let raw: RawIconData = extract_icon_for_app(
                                &job.path,
                                job.icon_path.as_deref(),
                                job.extract_px,
                            )
                            .map(|(w, h, px)| (w, h, Arc::new(px)));
                            if let Some((_, _, ref px)) = raw {
                                let byte_est = px.len();
                                if let Ok(mut guard) = raw_icon_cache().lock() {
                                    guard.insert(job.path.clone(), raw.clone(), byte_est);
                                }
                            }
                            if let Ok(mut up) = job.pending_uploads.lock() {
                                up.push((job.path, raw));
                                job.has_pending.store(true, Ordering::Release);
                            }
                            processed += 1;
                            last_notify = Some((job.hwnd_raw, Arc::clone(&job.alive)));
                            if processed.is_multiple_of(4) && job.alive.load(Ordering::Acquire) {
                                unsafe {
                                    let _ = PostMessageW(
                                        HWND(job.hwnd_raw as *mut _),
                                        WM_APP_LP_ICON_READY,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        }
                        if let Some((hwnd_raw, alive)) = last_notify {
                            if alive.load(Ordering::Acquire) {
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
                    }
                });
            Self { inner }
        })
    }

    fn enqueue_batch(&self, jobs: Vec<LpIconJob>, front: bool) {
        if jobs.is_empty() {
            return;
        }
        let (mtx, cv) = &*self.inner;
        if let Ok(mut guard) = mtx.lock() {
            // Keep queue bounded so stale off-screen requests never starve visible pages.
            if guard.queue.len() > 160 {
                guard.queue.retain(|j| j.alive.load(Ordering::Relaxed));
            }
            if front {
                for job in jobs.into_iter().rev() {
                    guard.queue.push_front(job);
                }
            } else {
                for job in jobs {
                    guard.queue.push_back(job);
                }
            }
            cv.notify_one();
        }
    }
}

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
    pub updated_hidden: Option<Vec<String>>,
    /// Name in lower case of the program started from here.
    pub launched: Option<String>,
}

const COLS: usize = 7;
const ROWS: usize = 5;
const PER_PAGE: usize = COLS * ROWS;

const APP_OPEN: usize = 1;
const APP_ADMIN: usize = 2;
const APP_LP_PIN_TOGGLE: usize = 3;
const APP_PIN_TOGGLE: usize = 4;
const APP_LOCATION: usize = 5;
const APP_HIDE_TOGGLE: usize = 6;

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
    hidden: Vec<String>,
    hidden_dirty: bool,
    /// The grid lists the hidden programs, to bring one back.
    show_hidden: bool,
    launches: std::collections::BTreeMap<String, u32>,
    /// Path of the program started from here.
    launched: Option<String>,
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    win10_backdrop: Option<GlassBackdropWindow>,
    backdrop_tier: OsBackdropTier,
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
    cached_labels_utf16: Vec<Vec<u16>>,
    cached_initials_utf16: Vec<Vec<u16>>,
    cached_label_layouts: RefCell<Vec<Option<IDWriteTextLayout>>>,
    cached_label_layout_key: Cell<(u64, u16, u16, bool)>,
    cached_pin_flags: Vec<u8>,
    pinned_lower: HashSet<String>,
    lp_pinned_order: Vec<String>,
    lp_pinned_lower_ranks: HashMap<String, usize>,
    lp_pins_dirty: bool,
    icons: HashMap<String, Option<IconBitmap>>,
    queued_icons: HashSet<String>,
    ram_ready_queue: VecDeque<(String, RawIconData)>,
    pending_icon_uploads: Arc<Mutex<Vec<(String, RawIconData)>>>,
    has_pending_icons: Arc<AtomicBool>,
    loader_alive: Arc<AtomicBool>,
    page: usize,
    hovered: Option<usize>,
    /// Tile chosen with the arrow keys; it shares the hover highlight and is what Enter opens.
    /// The icon chosen with the arrows. Apart from `hovered`: it is lit at once and does not grow.
    key_slot: Option<usize>,
    pressed_slot: Option<usize>,
    pressed_on_dots: bool,
    search_focused: bool,
    search_hovered: bool,
    clear_hovered: bool,
    // High-Hz normalized macOS Launchpad springs + gesture swipe state
    open_spring: Spring,
    page_spring: Spring,
    hover_springs: [Spring; PER_PAGE],
    /// The one plate under the pointed tile (x, y of its slot) and its opacity.
    plate: [Spring; 2],
    plate_alpha: Spring,
    drag_active: bool,
    drag_moved: bool,
    pointer_moved: bool,
    /// Where the last frame had a tile out of its resting look.
    lit_area: Option<D2D_RECT_F>,
    drag_start_x_dip: f32,
    drag_start_y_dip: f32,
    drag_last_x_dip: f32,
    drag_base_page: f32,
    drag_vel_pages: f32,
    drag_last_t: Instant,
    wheel_accum: i32,
    hwheel_accum: i32,
    last_wheel_at: Option<Instant>,
    last_hwheel_at: Option<Instant>,
    last_wheel_page_at: Option<Instant>,
    last_win10_bd_shown: bool,
    last_comp_open_t: f32,
    last_comp_size_px: (f32, f32),
    content_dirty: bool,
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
    static LP_REG: Cell<bool> = const { Cell::new(false) };
}
static LP_OPEN: AtomicBool = AtomicBool::new(false);

/// Starts the closing animation if Launchpad is on screen.
pub fn close_launchpad_if_open() -> bool {
    LP_OPEN.load(Ordering::SeqCst)
        && LP.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| {
                    g.as_mut().map(|st| {
                        st.request_close();
                        st.mark_animating();
                    })
                })
                .is_some()
        })
}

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
            self.open_spring.config = self.tokens.motion.space_preset(false);
            self.open_spring.set_target(0.0);
            self.mark_animating();
        }
    }

    fn set_page(&mut self, next_page: usize) {
        let clamped = next_page.min(self.page_count().saturating_sub(1));
        if clamped != self.page {
            self.page = clamped;
            self.hovered = None;
            self.key_slot = None;
            self.page_spring.config = launchpad_page_spring_config(self.tokens.motion);
            self.page_spring.set_target(clamped as f32);
            self.trim_distant_page_icons();
            self.schedule_visible_icons();
            self.content_dirty = true;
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

    fn select_with_keys(&mut self, dx: i32, dy: i32) {
        let len = self.page_slice().len();
        let dx = if self.lang.is_rtl() { -dx } else { dx };
        match key_step(self.key_slot, dx, dy, len) {
            KeyStep::Slot(slot) => {
                self.key_slot = Some(slot);
                self.hovered = None;
                self.content_dirty = true;
                self.mark_animating();
            }
            KeyStep::NextPage if self.page + 1 < self.page_count() => {
                self.set_page(self.page + 1);
                self.select_with_keys(0, 0);
            }
            KeyStep::PrevPage if self.page > 0 => {
                self.set_page(self.page - 1);
                let last = self.page_slice().len().saturating_sub(1);
                self.key_slot = Some(last);
                self.hovered = None;
            }
            _ => {}
        }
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

    fn rebuild_lp_pin_ranks(&mut self) {
        self.lp_pinned_lower_ranks.clear();
        for (i, p) in self.lp_pinned_order.iter().enumerate() {
            self.lp_pinned_lower_ranks
                .entry(p.to_ascii_lowercase())
                .or_insert(i);
        }
    }

    fn prewarm_label_layouts(&self) {
        let (_, _, cw, _) = self.grid_metrics();
        let label_max_w = (cw * 0.92).max(16.0);
        let ts = self.tokens.text_scale.clamp(0.8, 1.4);
        let ts_q = (ts * 100.0).round() as u16;
        let cw_q = (label_max_w * 4.0).round() as u16;
        let rtl = self.lang.is_rtl();
        let gfx_gen = self.surface.generation();
        let font_label = {
            let Ok(mut slot) = self.cached_fonts.try_borrow_mut() else {
                return;
            };
            let need = slot
                .as_ref()
                .map(|f| f.gfx_gen != gfx_gen || f.ts_q != ts_q || f.rtl != rtl)
                .unwrap_or(true);
            if need {
                let (Ok(search), Ok(label), Ok(initial)) = (
                    self.surface.create_font_ex(
                        glass_core::T_TITLE * ts,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_SECONDARY * ts,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_DISPLAY * ts,
                        FontWeight::Bold,
                        TextAlign::Center,
                        rtl,
                    ),
                ) else {
                    return;
                };
                *slot = Some(CachedLaunchpadFonts {
                    gfx_gen,
                    ts_q,
                    rtl,
                    search,
                    label,
                    initial,
                });
            }
            let Some(cf) = slot.as_ref() else {
                return;
            };
            cf.label.clone()
        };
        let layout_key = (gfx_gen, ts_q, cw_q, rtl);
        let Ok(mut layouts) = self.cached_label_layouts.try_borrow_mut() else {
            return;
        };
        if self.cached_label_layout_key.get() != layout_key || layouts.len() != self.apps.len() {
            layouts.clear();
            layouts.resize(self.apps.len(), None);
            self.cached_label_layout_key.set(layout_key);
        }
        let max_prewarm = (PER_PAGE * 4).min(self.filtered.len());
        for &app_idx in self.filtered.iter().take(max_prewarm) {
            if let (Some(slot_ref), Some(nw)) = (
                layouts.get_mut(app_idx),
                self.cached_labels_utf16.get(app_idx),
            ) {
                if slot_ref.is_none() {
                    // SAFETY: Thread-confined DirectWrite factory creating immutable text layout.
                    *slot_ref = unsafe {
                        self.surface
                            .dwrite_factory
                            .CreateTextLayout(nw, &font_label, label_max_w, 28.0)
                            .ok()
                    };
                }
            }
        }
    }

    fn rebuild_label_caches(&mut self) {
        self.cached_labels_utf16.clear();
        self.cached_initials_utf16.clear();
        self.cached_labels_utf16.reserve(self.apps.len());
        self.cached_initials_utf16.reserve(self.apps.len());
        for app in &self.apps {
            let short_name: String = if app.name.chars().count() > 16 {
                let mut s: String = app.name.chars().take(15).collect();
                s.push('…');
                s
            } else {
                app.name.clone()
            };
            self.cached_labels_utf16
                .push(short_name.encode_utf16().collect());
            let init: String = app
                .name
                .chars()
                .find(|c| c.is_alphanumeric())
                .or_else(|| app.name.chars().next())
                .into_iter()
                .collect::<String>()
                .to_uppercase();
            self.cached_initials_utf16
                .push(init.encode_utf16().collect());
        }
        if let Ok(mut layouts) = self.cached_label_layouts.try_borrow_mut() {
            layouts.clear();
        }
        self.cached_label_layout_key.set((0, 0, 0, false));
        self.rebuild_pin_flags();
    }

    fn rebuild_pin_flags(&mut self) {
        self.cached_pin_flags.clear();
        self.cached_pin_flags.reserve(self.apps.len());
        for app in &self.apps {
            self.cached_pin_flags.push(compute_pin_flag(
                &app.launch_path,
                &self.lp_pinned_lower_ranks,
                &self.pinned_lower,
            ));
        }
    }

    fn lp_pin_rank(&self, path: &str) -> Option<usize> {
        self.lp_pinned_lower_ranks
            .get(&path.to_ascii_lowercase())
            .copied()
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
        self.rebuild_lp_pin_ranks();
        self.rebuild_pin_flags();
        self.lp_pins_dirty = true;
        self.refilter();
    }

    fn toggle_hidden(&mut self, name: &str) {
        let lower = name.to_lowercase();
        if let Some(pos) = self.hidden.iter().position(|h| *h == lower) {
            self.hidden.remove(pos);
        } else {
            self.hidden.push(lower);
        }
        // Nothing left to bring back.
        self.show_hidden &= !self.hidden.is_empty();
        self.hidden_dirty = true;
        self.refilter();
    }

    fn refilter(&mut self) {
        if self.cached_labels_utf16.len() != self.apps.len() {
            self.rebuild_label_caches();
        }
        let ql = self.query.trim().to_lowercase();
        let mut keys: Vec<(usize, Option<usize>, String, i32)> = self
            .apps
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let lower_name = a.name.to_lowercase();
                if self.hidden.contains(&lower_name) != self.show_hidden {
                    return None;
                }
                let score = if ql.is_empty() {
                    0
                } else {
                    let used = self.launches.get(&lower_name).copied().unwrap_or(0);
                    fuzzy_app_score(&a.name, &ql)? + used.min(20) as i32 * 10
                };
                Some((i, self.lp_pin_rank(&a.launch_path), lower_name, score))
            })
            .collect();
        // Pinned Launchpad apps always appear first in user's pin order (zero allocs inside comparator!).
        // A search puts the best answer first; pins decide between equal ones.
        keys.sort_by(|a, b| {
            b.3.cmp(&a.3).then_with(|| match (a.1, b.1) {
                (Some(ra), Some(rb)) => ra.cmp(&rb),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.2.cmp(&b.2),
            })
        });
        self.filtered = keys.into_iter().map(|(i, ..)| i).collect();
        let pages = self.page_count();
        let max_p = pages.saturating_sub(1);
        if pages <= 1 || self.page > max_p {
            self.page = self.page.min(max_p);
            self.page_spring.snap(self.page as f32);
        }
        self.hovered = None;
        self.key_slot = None;
        self.schedule_visible_icons();
        self.content_dirty = true;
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
        if self.lang.is_rtl() {
            let left = sr.left + 9.0;
            Some(D2D_RECT_F {
                left,
                top: cy - 10.0,
                right: left + 20.0,
                bottom: cy + 10.0,
            })
        } else {
            let right = sr.right - 9.0;
            Some(D2D_RECT_F {
                left: right - 20.0,
                top: cy - 10.0,
                right,
                bottom: cy + 10.0,
            })
        }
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
        let spacing = glass_core::design::PAGE_MARK_STEP;
        let total_w = (pages.saturating_sub(1)) as f32 * spacing;
        let start_x = self.w_dip * 0.5 - total_w * 0.5;
        let rtl = self.lang.is_rtl();
        for p in 0..pages {
            let draw_p = visual_dot_index(p, pages, rtl);
            let cx = start_x + draw_p as f32 * spacing;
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
        let spacing = glass_core::design::PAGE_MARK_STEP;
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

    /// Centre x and top of a tile on the resting page.
    fn slot_origin(&self, slot: usize) -> [f32; 2] {
        let (gl, gt, cw, ch) = self.grid_metrics();
        let raw = slot % COLS;
        let col = if self.lang.is_rtl() {
            COLS - 1 - raw
        } else {
            raw
        };
        [
            gl + col as f32 * cw + cw * 0.5,
            gt + (slot / COLS) as f32 * ch,
        ]
    }

    fn hit_test_grid(&self, x: f32, y: f32) -> Option<usize> {
        let (gl, gt, cw, ch) = self.grid_metrics();
        let page_dx = (self.page as f32 - self.page_spring.value) * (self.w_dip * 0.84);
        hit_test_grid_tile_rtl(
            x - page_dx,
            y,
            gl,
            gt,
            cw,
            ch,
            self.page_slice().len(),
            self.lang.is_rtl(),
        )
    }

    /// Queues RAM-cached icons for budgeted GPU upload (zero frame-1 stall!) and dispatches
    /// missing icons to the single serialized `LpIconWorker`.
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
                    if self.queued_icons.insert(path.clone()) {
                        self.ram_ready_queue
                            .push_back((path, Some(cached_px.clone())));
                    }
                } else if self.queued_icons.insert(path.clone()) {
                    missing_items.push((path, icon_path));
                }
            }
        }

        // Upload a small budget immediately only if there are pending RAM hits (zero blocking 105-texture upload!).
        let _ = self.upload_pending_icons_budgeted(MAX_ICON_UPLOADS_PER_FRAME);

        if !missing_items.is_empty() {
            let hwnd_raw = self.hwnd.0 as isize;
            let extract_px = current_lp_budget().icon_extract_px;
            let jobs: Vec<LpIconJob> = missing_items
                .into_iter()
                .map(|(path, icon_path)| LpIconJob {
                    path,
                    icon_path,
                    extract_px,
                    hwnd_raw,
                    alive: Arc::clone(&self.loader_alive),
                    pending_uploads: Arc::clone(&self.pending_icon_uploads),
                    has_pending: Arc::clone(&self.has_pending_icons),
                })
                .collect();
            LpIconWorker::global().enqueue_batch(jobs, true);
        }
    }

    fn upload_pending_icons_budgeted(&mut self, max_uploads: usize) -> bool {
        if self.has_pending_icons.load(Ordering::Acquire) {
            self.has_pending_icons.store(false, Ordering::Release);
            let arrived: Vec<(String, RawIconData)> = self
                .pending_icon_uploads
                .lock()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default();
            for item in arrived {
                self.ram_ready_queue.push_back(item);
            }
        }

        let mut uploaded = false;
        let mut count = 0usize;
        while count < max_uploads {
            let Some((path, raw)) = self.ram_ready_queue.pop_front() else {
                break;
            };
            if !matches!(self.icons.get(&path), Some(Some(_))) {
                let bmp =
                    raw.and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
                self.icons.insert(path, bmp);
                uploaded = true;
                count += 1;
            }
        }
        if uploaded {
            self.content_dirty = true;
        }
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
            self.rebuild_label_caches();
            self.refilter();
            return true;
        }
        if changed {
            self.content_dirty = true;
            self.mark_animating();
        }
        false
    }

    fn is_pinned(&self, path: &str) -> bool {
        self.pinned_lower.contains(&path.to_ascii_lowercase())
    }

    fn step_frame(&mut self) {
        let page_active =
            !self.drag_active && (self.page_spring.value - self.page_spring.target).abs() > 0.002;
        let open_active = (self.open_spring.value - self.open_spring.target).abs() > 0.005;
        let uploaded = if !page_active && !open_active {
            self.upload_pending_icons_budgeted(MAX_ICON_UPLOADS_PER_FRAME)
        } else {
            false
        };
        let more_icons_pending = !self.ram_ready_queue.is_empty();
        let now = Instant::now();
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;

        let motion = self.tokens.motion;
        let mut still = more_icons_pending;
        // What the springs below move is painted alone; any other change repaints the window.
        let all_changed = self.content_dirty || uploaded;
        let open_moving = motion.step_presence(&mut self.open_spring, dt);
        if open_moving {
            still = true;
        }
        let page_moving = !self.drag_active && motion.step_spring(&mut self.page_spring, dt);
        if page_moving {
            still = true;
        }
        if self.drag_active && self.drag_moved {
            still = true;
        }
        let mut hover_moving = false;
        for (i, sp) in self.hover_springs.iter_mut().enumerate() {
            let target = if self.closing || (self.drag_active && self.drag_moved) {
                1.0
            } else if self.pressed_slot == Some(i) && self.hovered == Some(i) {
                0.95
            } else if self.hovered == Some(i) {
                1.08
            } else {
                1.0
            };
            sp.set_target(target);
            if motion.step_spring(sp, dt) {
                hover_moving = true;
                still = true;
            }
        }
        let by_key = self.key_slot.is_some();
        let shown = self
            .key_slot
            .or(self.hovered)
            .filter(|_| !self.closing && !(self.drag_active && self.drag_moved));
        match shown {
            Some(slot) => {
                let origin = self.slot_origin(slot);
                // A plate that was not on screen appears in place instead of flying in.
                let jump = by_key || self.plate_alpha.value < 0.05 || !motion.enabled;
                for (spring, to) in self.plate.iter_mut().zip(origin) {
                    if jump {
                        spring.snap(to);
                    } else {
                        spring.set_target(to);
                    }
                }
                self.plate_alpha.set_target(1.0);
                if by_key {
                    self.plate_alpha.snap(1.0);
                }
            }
            None => self.plate_alpha.set_target(0.0),
        }
        for spring in self.plate.iter_mut().chain([&mut self.plate_alpha]) {
            if motion.step_spring(spring, dt) {
                hover_moving = true;
                still = true;
            }
        }

        if self.closing && self.open_spring.value <= 0.02 {
            self.closed = true;
            self.animating = false;
            return;
        }

        let loading_empty = self.apps.is_empty()
            && (self.is_scanning || is_apps_scan_in_progress())
            && motion.enabled;
        if loading_empty {
            still = true;
        }

        if all_changed || loading_empty {
            self.render();
        } else if page_moving || (self.drag_active && self.drag_moved) {
            self.render_changed(Some(self.pages_area()));
        } else if hover_moving || self.lit_area() != self.lit_area {
            self.render_changed(None);
        }
        self.content_dirty = false;
        self.apply_compositor_transforms();
        self.animating = still;
    }

    fn apply_compositor_transforms(&mut self) {
        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        let sw_px = (self.w_dip * self.dpi / 96.0).round().max(1.0);
        let sh_px = (self.h_dip * self.dpi / 96.0).round().max(1.0);
        if (open_t - self.last_comp_open_t).abs() < 0.0005
            && (sw_px - self.last_comp_size_px.0).abs() < 0.5
            && (sh_px - self.last_comp_size_px.1).abs() < 0.5
        {
            return;
        }
        self.last_comp_open_t = open_t;
        self.last_comp_size_px = (sw_px, sh_px);
        if let Some(ref mut cb) = self.comp_blur {
            cb.set_dark(self.tokens.dark);
            cb.update_pill_opacity(0.0, 0.0, sw_px, sh_px, 0.0, open_t);
        }
        if let Some(ref bd) = self.win10_backdrop {
            let want_show = open_t > 0.02;
            if want_show {
                if !self.last_win10_bd_shown || open_t < 0.998 {
                    bd.sync_rounded(
                        self.hwnd,
                        self.origin_x,
                        self.origin_y,
                        sw_px as i32,
                        sh_px as i32,
                        0,
                    );
                    self.last_win10_bd_shown = true;
                }
            } else if self.last_win10_bd_shown {
                bd.hide();
                self.last_win10_bd_shown = false;
            }
        }
        let scale = 1.0 + (1.0 - self.tokens.motion.travel(open_t)) * LAUNCHPAD_OPEN_ZOOM_EXTRA;
        let _ = self.surface.set_visual_transform_and_opacity(
            scale,
            scale,
            sw_px * 0.5,
            sh_px * 0.5,
            0.0,
            0.0,
            open_t,
        );
    }

    /// The pages with the dots under them; they slide over the whole width.
    fn pages_area(&self) -> D2D_RECT_F {
        let (_, gt, _, _) = self.grid_metrics();
        D2D_RECT_F {
            left: 0.0,
            top: gt - 8.0,
            right: self.w_dip,
            bottom: self.dots_y() + 14.0,
        }
    }

    /// The tiles that are not at rest and the plate behind them.
    fn lit_area(&self) -> Option<D2D_RECT_F> {
        let (_, _, cw, ch) = self.grid_metrics();
        let half = (cw * 0.5).max(58.0);
        let tiles = self
            .hover_springs
            .iter()
            .enumerate()
            .filter(|(_, s)| s.value != 1.0)
            .map(|(slot, _)| self.slot_origin(slot));
        let plate = (self.plate_alpha.value > 0.0).then(|| self.plate.each_ref().map(|s| s.value));
        tiles
            .chain(plate)
            .map(|[cx, top]| D2D_RECT_F {
                left: cx - half,
                top: top - 8.0,
                right: cx + half,
                bottom: top + ch.max(116.0),
            })
            .reduce(union_rect)
    }

    fn render(&mut self) {
        self.lit_area = self.lit_area();
        let frame = self.surface.begin_frame_guard_no_clear();
        self.paint(frame, None);
    }

    /// Paints when only `area` changed, or only the tiles under the pointer with `None`. On a wide
    /// screen a full repaint for one tile is more than a laptop GPU on battery can do.
    fn render_changed(&mut self, area: Option<D2D_RECT_F>) {
        let lit = self.lit_area();
        let before = std::mem::replace(&mut self.lit_area, lit);
        let Some(changed) = [area, before, lit].into_iter().flatten().reduce(union_rect) else {
            return;
        };
        let (frame, clip) = self.surface.begin_frame_guard_changed(changed);
        self.paint(frame, Some(clip));
    }

    fn paint(&mut self, frame: glass_gfx::FrameGuard, clip: Option<D2D_RECT_F>) {
        let ctx = &self.surface.d2d_ctx;
        let (gl, gt, cw, ch) = self.grid_metrics();
        let pages = self.page_count();
        let page_pos = self.page_spring.value;
        let page_moving =
            (page_pos - page_pos.round()).abs() > 0.002 || (self.drag_active && self.drag_moved);
        let page_stride_x = self.w_dip * 0.84;

        let tokens = &self.tokens;
        let ts = tokens.text_scale.clamp(0.8, 1.4);
        let rtl = self.lang.is_rtl();
        let blur_active = (self.comp_blur.is_some()
            || self
                .win10_backdrop
                .as_ref()
                .is_some_and(|b| b.is_blur_enabled()))
            && !matches!(self.backdrop_tier, OsBackdropTier::BasicFallback)
            && tokens.effects.blur_enabled;
        unsafe {
            let clipped = std::cell::Cell::new(clip.is_some());
            if let Some(clip) = clip {
                ctx.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            }
            // Pure live-glass translucent frost (Dark 0.34–0.46, Light 0.56–0.68) with ZERO muddy washes.
            let base_alpha = compute_launchpad_frost_alpha(
                tokens.dark,
                blur_active,
                tokens.effects.high_contrast,
                tokens.glass_preset,
                tokens.effects.glass_opacity,
            );
            let bg_c = if tokens.dark {
                D2D1_COLOR_F {
                    r: 20.0 / 255.0,
                    g: 21.0 / 255.0,
                    b: 24.0 / 255.0,
                    a: base_alpha,
                }
            } else {
                D2D1_COLOR_F {
                    r: 242.0 / 255.0,
                    g: 244.0 / 255.0,
                    b: 248.0 / 255.0,
                    a: base_alpha,
                }
            };
            let text_c = color_with_alpha(tokens.text, 0.97);
            // High-contrast WCAG AA secondary foreground for placeholder & search icon
            let sub_c = color_with_alpha(
                tokens.text_secondary,
                if self.search_focused { 0.92 } else { 0.84 },
            );
            let accent_c = color_with_alpha(tokens.accent, 0.88);

            let draw_ok = (|| -> Option<()> {
                let bg_b = self.surface.get_or_create_brush(bg_c).ok()?;
                let text_b = self.surface.get_or_create_brush(text_c).ok()?;
                let sub_b = self.surface.get_or_create_brush(sub_c).ok()?;
                let accent_b = self.surface.get_or_create_brush(accent_c).ok()?;
                let shadow_b = self
                    .surface
                    .get_or_create_brush(D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: if tokens.dark { 0.28 } else { 0.11 },
                    })
                    .ok()?;
                let label_shadow_b = self
                    .surface
                    .get_or_create_brush(D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: if tokens.dark { 0.46 } else { 0.0 },
                    })
                    .ok()?;
                let pin_b = self
                    .surface
                    .get_or_create_brush(color_with_alpha(tokens.accent, 0.95))
                    .ok()?;
                let lp_pin_b = self
                    .surface
                    .get_or_create_brush(color_with_alpha(tokens.warning, 0.98))
                    .ok()?;
                let white_b = self
                    .surface
                    .get_or_create_brush(D2D1_COLOR_F {
                        r: 0.98,
                        g: 0.99,
                        b: 1.0,
                        a: 0.96,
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
                            .create_font_ex(
                                glass_core::T_TITLE * ts,
                                FontWeight::Medium,
                                TextAlign::Center,
                                rtl,
                            )
                            .ok()?;
                        let label = self
                            .surface
                            .create_font_ex(
                                glass_core::T_SECONDARY * ts,
                                FontWeight::Medium,
                                TextAlign::Center,
                                rtl,
                            )
                            .ok()?;
                        let initial = self
                            .surface
                            .create_font_ex(
                                glass_core::T_DISPLAY * ts,
                                FontWeight::Bold,
                                TextAlign::Center,
                                rtl,
                            )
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

                ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                ctx.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: self.w_dip,
                        bottom: self.h_dip,
                    },
                    &bg_b,
                );
                ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
                ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

                // Centered elevated macOS Launchpad frosted search capsule with crisp focus ring & specular rim
                let srect = self.search_rect();
                let srad = (srect.bottom - srect.top) * 0.5;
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
                let srr = D2D1_ROUNDED_RECT {
                    rect: srect,
                    radiusX: srad,
                    radiusY: srad,
                };
                let search_lit = if self.search_hovered { 1.0 } else { 0.0 };
                draw_tile_plate(&self.surface, srect, srad, tokens, search_lit, 1.0);
                if self.search_focused || !self.query.is_empty() {
                    // Single crisp focus ring replacing stacked outer halo + specular + inner border.
                    ctx.DrawRoundedRectangle(&srr, &accent_b, 1.4, None);
                }

                let placeholder = self.lang.t("dock.search");
                let icon_col = if !self.query.is_empty() || self.search_focused {
                    text_c
                } else {
                    sub_c
                };
                let scy = (srect.top + srect.bottom) * 0.5;
                let search_icon_x = if rtl {
                    srect.right - 19.0
                } else {
                    srect.left + 19.0
                };
                let _ = draw_vec_search(&self.surface, search_icon_x, scy, 14.5, icon_col);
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
                        if rtl {
                            (text_mid + ph_w * 0.5 + 2.0).min(text_rect.right - 2.0)
                        } else {
                            (text_mid - ph_w * 0.5 - 2.0).max(text_rect.left + 2.0)
                        }
                    } else if rtl {
                        (text_mid - measured_q * 0.5 - 2.0).max(text_rect.left + 2.0)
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
                    let well = D2D_RECT_F {
                        left: ccx - tokens.radii.control,
                        top: ccy - tokens.radii.control,
                        right: ccx + tokens.radii.control,
                        bottom: ccy + tokens.radii.control,
                    };
                    let lit = if self.clear_hovered { 1.0 } else { 0.0 };
                    draw_tile_plate(&self.surface, well, tokens.radii.control, tokens, lit, 1.0);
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
                        let t = self.opened_at.elapsed().as_secs_f32();
                        let spin_cx = self.w_dip * 0.5;
                        let spin_cy = gt + 76.0;
                        let r_orbit = 14.0_f32;
                        for k in 0..8 {
                            let fade = ((8 - k) as f32 / 8.0).powf(1.6);
                            let mut dot_c = text_c;
                            dot_c.a = (0.85 * fade).clamp(0.05, 0.92);
                            if let Ok(db) = self.surface.get_or_create_brush(dot_c) {
                                let angle = t * 4.0 + (k as f32) * (std::f32::consts::TAU / 8.0);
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

                // Render visible page(s) during smooth horizontal spring swipe + rubber-band!
                let base_icon_sz = 64.0_f32;
                let first_vis_p = (page_pos.floor() as isize).max(0) as usize;
                let last_vis_p =
                    ((page_pos.ceil() as isize).max(0) as usize).min(pages.saturating_sub(1));
                let interp_mode = if page_moving {
                    D2D1_INTERPOLATION_MODE_LINEAR
                } else {
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
                };

                let label_max_w = (cw * 0.92).max(16.0);
                let cw_q = (label_max_w * 4.0).round() as u16;
                let layout_key = (gfx_gen, ts_q, cw_q, rtl);
                if let Ok(mut layouts) = self.cached_label_layouts.try_borrow_mut() {
                    if self.cached_label_layout_key.get() != layout_key
                        || layouts.len() != self.apps.len()
                    {
                        layouts.clear();
                        layouts.resize(self.apps.len(), None);
                        self.cached_label_layout_key.set(layout_key);
                    }
                }
                let text_brush: ID2D1Brush = text_b.cast().ok()?;
                let label_shadow_brush: ID2D1Brush = label_shadow_b.cast().ok()?;

                // The motion blur of a page cannot be drawn inside a clip.
                if page_moving && clipped.replace(false) {
                    ctx.PopAxisAlignedClip();
                }
                let page_blur = self
                    .surface
                    .push_motion_blur(-self.page_spring.velocity * page_stride_x, 0.0);
                let plate_alpha = self.plate_alpha.value.clamp(0.0, 1.0);
                if plate_alpha > 0.01 {
                    let [cx, top] = [self.plate[0].value, self.plate[1].value];
                    let cx = cx + (self.page as f32 - page_pos) * page_stride_x;
                    let plate = D2D_RECT_F {
                        left: cx - 54.0,
                        top: top + 2.0,
                        right: cx + 54.0,
                        bottom: top + base_icon_sz + 44.0,
                    };
                    draw_tile_plate(
                        &self.surface,
                        plate,
                        glass_core::concentric_radius(tokens.radii.popover, 12.0),
                        tokens,
                        0.5,
                        plate_alpha,
                    );
                }

                for p in first_vis_p..=last_vis_p {
                    let page_dx = (p as f32 - page_pos) * page_stride_x;
                    let page_alpha = (1.0 - (p as f32 - page_pos).abs() * 0.55).clamp(0.0, 1.0);
                    if page_alpha <= 0.01 {
                        continue;
                    }
                    let modulate_page = page_alpha < 0.999;
                    let _op_text =
                        modulate_page.then(|| GfxSurface::with_brush_opacity(&text_b, page_alpha));
                    let _op_lsh = modulate_page
                        .then(|| GfxSurface::with_brush_opacity(&label_shadow_b, page_alpha));
                    let _op_pin =
                        modulate_page.then(|| GfxSurface::with_brush_opacity(&pin_b, page_alpha));
                    let _op_lp_pin = modulate_page
                        .then(|| GfxSurface::with_brush_opacity(&lp_pin_b, page_alpha));
                    let _op_sh = modulate_page
                        .then(|| GfxSurface::with_brush_opacity(&shadow_b, page_alpha));
                    let _op_white =
                        modulate_page.then(|| GfxSurface::with_brush_opacity(&white_b, page_alpha));

                    let slice = self.page_slice_at(p);
                    // Pass 1: hover cards, app icons / fallback squircles, and pin dots (zero
                    // per-tile SetAntialiasMode switches so Direct2D batches all bitmaps cleanly).
                    for (slot, &app_idx) in slice.iter().enumerate() {
                        let raw_col = slot % COLS;
                        let col = if rtl { COLS - 1 - raw_col } else { raw_col };
                        let row = slot / COLS;
                        let cx = gl + col as f32 * cw + cw * 0.5 + page_dx;
                        if cx + cw * 0.5 < 0.0 || cx - cw * 0.5 > self.w_dip {
                            continue;
                        }
                        let cell_top = gt + row as f32 * ch;

                        let page_focus = (1.0 - (p as f32 - page_pos).abs()).clamp(0.0, 1.0);
                        let raw_hover_scale = if p == self.page {
                            self.hover_springs[slot].value.clamp(0.90, 1.18)
                        } else {
                            1.0
                        };
                        let hover_scale = 1.0 + (raw_hover_scale - 1.0) * page_focus;
                        // The spring overshoots below 1.0 on the way back; that is not a press.
                        let hover_t = ((hover_scale - 1.0) / 0.08).clamp(0.0, 1.0);
                        let icon_sz = base_icon_sz * hover_scale;
                        let lift_y = if hover_scale >= 1.0 {
                            -3.0 * hover_t
                        } else {
                            1.0
                        };

                        let app = &self.apps[app_idx];
                        let icon_cy = cell_top + 10.0 + base_icon_sz * 0.5 + lift_y;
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
                                interp_mode,
                                Some(&src),
                                None,
                            );
                        } else {
                            // Optically weighted jewel-toned macOS squircle fallback tile
                            let inset =
                                (icon_sz * glass_core::design::ICON_MARGIN).round().max(2.0);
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
                                a: 0.95,
                            };
                            let bot_f = D2D1_COLOR_F {
                                r: c_bot[0],
                                g: c_bot[1],
                                b: c_bot[2],
                                a: 0.97,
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
                                let _op = modulate_page
                                    .then(|| GfxSurface::with_brush_opacity(&fgb, page_alpha));
                                ctx.FillRoundedRectangle(&tile_rr, &fgb);
                            } else if let Ok(fb) = self.surface.get_or_create_brush(bot_f) {
                                let _op = modulate_page
                                    .then(|| GfxSurface::with_brush_opacity(&fb, page_alpha));
                                ctx.FillRoundedRectangle(&tile_rr, &fb);
                            }
                            if !page_moving {
                                draw_specular_rim(
                                    &self.surface,
                                    tile_r,
                                    tile_rad,
                                    tokens,
                                    page_alpha,
                                );
                            }
                            if let Some(iw) = self.cached_initials_utf16.get(app_idx) {
                                ctx.DrawText(
                                    iw,
                                    &font_initial,
                                    &tile_r,
                                    &white_b,
                                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                        }

                        // Golden badge if pinned in Launchpad, blue badge if pinned in Dock
                        let pin_flag = self.cached_pin_flags.get(app_idx).copied().unwrap_or(0);
                        if pin_flag == 2 {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: if rtl {
                                            dest.left + 4.0
                                        } else {
                                            dest.right - 4.0
                                        },
                                        y: dest.top + 4.0,
                                    },
                                    radiusX: tokens.radii.sm,
                                    radiusY: tokens.radii.sm,
                                },
                                &lp_pin_b,
                            );
                        } else if pin_flag == 1 {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: if rtl {
                                            dest.left + 4.0
                                        } else {
                                            dest.right - 4.0
                                        },
                                        y: dest.top + 4.0,
                                    },
                                    radiusX: 4.0,
                                    radiusY: 4.0,
                                },
                                &pin_b,
                            );
                        }
                    }

                    // Pass 2: batch all visible app labels together with a single RefCell borrow.
                    if let Ok(mut layouts) = self.cached_label_layouts.try_borrow_mut() {
                        for (slot, &app_idx) in slice.iter().enumerate() {
                            let raw_col = slot % COLS;
                            let col = if rtl { COLS - 1 - raw_col } else { raw_col };
                            let row = slot / COLS;
                            let cx = gl + col as f32 * cw + cw * 0.5 + page_dx;
                            if cx + cw * 0.5 < 0.0 || cx - cw * 0.5 > self.w_dip {
                                continue;
                            }
                            let Some(nw) = self.cached_labels_utf16.get(app_idx) else {
                                continue;
                            };
                            let Some(slot_ref) = layouts.get_mut(app_idx) else {
                                continue;
                            };
                            if slot_ref.is_none() {
                                *slot_ref = self
                                    .surface
                                    .dwrite_factory
                                    .CreateTextLayout(nw, &font_label, label_max_w, 28.0)
                                    .ok();
                            }
                            let Some(layout) = slot_ref.as_ref() else {
                                continue;
                            };
                            let cell_top = gt + row as f32 * ch;
                            let label_top = cell_top + 10.0 + base_icon_sz + 6.0;
                            let lbl_left = cx - label_max_w * 0.5;
                            if tokens.dark && !page_moving {
                                ctx.DrawTextLayout(
                                    D2D_POINT_2F {
                                        x: lbl_left,
                                        y: label_top + 0.9,
                                    },
                                    layout,
                                    &label_shadow_brush,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                );
                            }
                            ctx.DrawTextLayout(
                                D2D_POINT_2F {
                                    x: lbl_left,
                                    y: label_top,
                                },
                                layout,
                                &text_brush,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            );
                        }
                    }
                }

                drop(page_blur);

                // Soft frosted pagination capsule + spring-interpolated pill dots at the bottom
                if pages > 1 {
                    let dy = self.dots_y();
                    let spacing = glass_core::design::PAGE_MARK_STEP;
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
                    draw_tile_plate(&self.surface, pager_pill, pill_h * 0.5, tokens, 0.0, 1.0);

                    for p in 0..pages {
                        let draw_p = visual_dot_index(p, pages, rtl);
                        let cx = start_x + draw_p as f32 * spacing;
                        let shown = (1.0 - (p as f32 - page_pos).abs()).max(0.0);
                        let mark = glass_gfx::StateMark::page(shown, false);
                        if let Err(e) =
                            glass_gfx::draw_state_mark(&self.surface, cx, dy, mark, tokens, 1.0)
                        {
                            glass_core::logging::log_msg(
                                glass_core::LogLevel::Warn,
                                "launchpad",
                                &format!("Cannot draw page dot: {e}"),
                            );
                        }
                    }
                }
                Some(())
            })();
            let _ = draw_ok;
            if clipped.get() {
                ctx.PopAxisAlignedClip();
            }
        }
        if let Err(e) = frame.finish_immediate(&self.surface) {
            if matches!(
                self.surface.recover_after_error(self.hwnd, e.code().0),
                Ok(true)
            ) {
                if let Ok(mut layouts) = self.cached_label_layouts.try_borrow_mut() {
                    layouts.clear();
                }
                self.cached_label_layout_key.set((0, 0, 0, false));
            }
        }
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
/// Where an arrow key leads from the current tile.
#[derive(Debug, PartialEq, Eq)]
enum KeyStep {
    Slot(usize),
    NextPage,
    PrevPage,
    Stay,
}

fn union_rect(a: D2D_RECT_F, b: D2D_RECT_F) -> D2D_RECT_F {
    D2D_RECT_F {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

fn key_step(from: Option<usize>, dx: i32, dy: i32, len: usize) -> KeyStep {
    if len == 0 {
        return KeyStep::Stay;
    }
    // The first key press only shows where the selection is.
    let Some(from) = from else {
        return KeyStep::Slot(0);
    };
    let to = from as i32 + dx + dy * COLS as i32;
    if to < 0 {
        if dx < 0 {
            KeyStep::PrevPage
        } else {
            KeyStep::Stay
        }
    } else if (to as usize) < len {
        KeyStep::Slot(to as usize)
    } else if dx > 0 {
        KeyStep::NextPage
    } else if from / COLS < (len - 1) / COLS {
        // The last row is shorter: land on its last tile.
        KeyStep::Slot(len - 1)
    } else {
        KeyStep::Stay
    }
}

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

#[cfg(test)]
fn hit_test_grid_tile(
    x: f32,
    y: f32,
    gl: f32,
    gt: f32,
    cw: f32,
    ch: f32,
    page_len: usize,
) -> Option<usize> {
    hit_test_grid_tile_rtl(x, y, gl, gt, cw, ch, page_len, false)
}

#[allow(clippy::too_many_arguments)]
fn hit_test_grid_tile_rtl(
    x: f32,
    y: f32,
    gl: f32,
    gt: f32,
    cw: f32,
    ch: f32,
    page_len: usize,
    rtl: bool,
) -> Option<usize> {
    if x < gl || y < gt || cw <= 1.0 || ch <= 1.0 {
        return None;
    }
    let visual_col = ((x - gl) / cw) as usize;
    let row = ((y - gt) / ch) as usize;
    if visual_col >= COLS || row >= ROWS {
        return None;
    }
    let col = if rtl {
        COLS - 1 - visual_col
    } else {
        visual_col
    };
    let slot = row * COLS + col;
    if slot >= page_len {
        return None;
    }
    // Match the rendered visual app tile (icon + label hover capsule) so clicks in
    // empty margins between icons are recognized as unused background and dismiss cleanly.
    let cx = gl + visual_col as f32 * cw + cw * 0.5;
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
                st.hidden.contains(&app.name.to_lowercase()),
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
        let empty = !st.is_in_search_area(xd, yd) && !st.is_in_dots_area(xd, yd);
        if empty && !st.hidden.is_empty() {
            st.menu_open = true;
            return Some((
                st.hwnd,
                st.lang,
                st.theme.clone(),
                st.origin_x + x_px,
                st.origin_y + y_px,
                None,
            ));
        }
        // Right-clicking unused empty Launchpad background (outside tiles, search bar, and
        // pagination dots) smoothly dismisses Launchpad like macOS.
        if !st.is_in_search_area(xd, yd) && !st.is_in_dots_area(xd, yd) {
            st.request_close();
        }
        None
    });

    let Some((lp_hwnd, lang, theme, screen_x_px, screen_y_px, hit_app)) = info else {
        return;
    };
    let Some((name, path, is_lp_pinned, is_dock_pinned, is_hidden)) = hit_app else {
        show_hidden_menu(lp_hwnd, lang, &theme, screen_x_px, screen_y_px);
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
        PopoverEntry::Item {
            id: APP_HIDE_TOGGLE,
            label: lang
                .t(if is_hidden { "lp.unhide" } else { "lp.hide" })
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
    let mut external_action: u8 = 0;
    LP.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.menu_open = false;
                match choice {
                    Some(APP_HIDE_TOGGLE) => {
                        st.toggle_hidden(&name);
                        external_action = 4;
                    }
                    Some(APP_OPEN) => {
                        st.launched = Some(path.clone());
                        external_action = 1;
                        st.closed = true;
                    }
                    Some(APP_ADMIN) => {
                        st.launched = Some(path.clone());
                        external_action = 2;
                        st.closed = true;
                    }
                    Some(APP_LP_PIN_TOGGLE) => {
                        st.toggle_lp_pin(&path);
                        external_action = 4;
                    }
                    Some(APP_PIN_TOGGLE) => {
                        if is_dock_pinned {
                            st.pinned_lower.remove(&path.to_ascii_lowercase());
                            st.outcome = LaunchpadOutcome::UnpinFromDock { path: path.clone() };
                        } else {
                            st.pinned_lower.insert(path.to_ascii_lowercase());
                            st.outcome = LaunchpadOutcome::PinToDock {
                                name,
                                path: path.clone(),
                            };
                        }
                        st.rebuild_pin_flags();
                        st.closed = true;
                    }
                    Some(APP_LOCATION) => {
                        external_action = 3;
                        st.closed = true;
                    }
                    _ => {
                        external_action = 4;
                    }
                }
            }
        }
    });
    // Execute Win32 Shell / focus calls strictly OUTSIDE any `LP` RefCell borrow!
    match external_action {
        1 => launch_app(&path, ""),
        2 => launch_app_as_admin(&path),
        3 => open_file_location(&path),
        4 => {
            force_foreground_window(lp_hwnd);
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.render();
                    }
                }
            });
        }
        _ => {}
    }
}

/// Right click on the empty background while programs are hidden: list them, or go back.
fn show_hidden_menu(lp_hwnd: HWND, lang: UiLang, theme: &ThemeConfig, x_px: i32, y_px: i32) {
    let label = LP.with(|c| {
        let guard = c.try_borrow().ok()?;
        let st = guard.as_ref()?;
        Some(if st.show_hidden {
            lang.t("lp.show_all").to_string()
        } else {
            format!("{} ({})", lang.t("lp.show_hidden"), st.hidden.len())
        })
    });
    let choice = label.and_then(|label| {
        show_glass_popover_themed_rtl(
            x_px,
            y_px,
            PopoverAnchor::BelowTopBar,
            theme,
            lang.is_rtl(),
            vec![PopoverEntry::Item {
                id: 1,
                label,
                danger: false,
            }],
        )
    });
    LP.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.menu_open = false;
                if choice.is_some() {
                    st.show_hidden = !st.show_hidden;
                    st.page = 0;
                    st.page_spring.snap(0.0);
                    st.refilter();
                }
            }
        }
    });
    force_foreground_window(lp_hwnd);
    LP.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.render();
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
    if glass_gfx::is_user_input(msg)
        && LP.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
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
                            st.content_dirty = true;
                            st.mark_animating();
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
                                let clamped = rubberband_page_offset(raw_p, max_p);
                                let now = Instant::now();
                                let dt = (now - st.drag_last_t).as_secs_f32().max(0.001);
                                let inst_v = -(xd - st.drag_last_x_dip) / stride / dt;
                                st.drag_vel_pages =
                                    (st.drag_vel_pages * 0.55 + inst_v * 0.45).clamp(-8.0, 8.0);
                                st.drag_last_x_dip = xd;
                                st.drag_last_t = now;
                                st.page_spring.snap(clamped);
                                st.content_dirty = true;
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
                            st.content_dirty |=
                                next_sh != st.search_hovered || next_ch != st.clear_hovered;
                            st.hovered = next;
                            st.key_slot = None;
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
                            st.content_dirty |= st.search_hovered || st.clear_hovered;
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
                let w = (r.right - r.left).max(1);
                let h = (r.bottom - r.top).max(1);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    r.left,
                    r.top,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                LP.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dpi = new_dpi;
                            st.origin_x = r.left;
                            st.origin_y = r.top;
                            st.w_dip = w as f32 * 96.0 / new_dpi;
                            st.h_dip = h as f32 * 96.0 / new_dpi;
                            let _ = st.surface.resize(w as u32, h as u32, new_dpi);
                            *st.cached_fonts.get_mut() = None;
                            st.cached_label_layouts.get_mut().clear();
                            st.cached_label_layout_key.set((0, 0, 0, false));
                            st.last_comp_open_t = -1.0;
                            st.content_dirty = true;
                            st.mark_animating();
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
                        if st.drag_active || st.closing {
                            if st.drag_active {
                                st.pointer_moved = true;
                            }
                            return;
                        }
                        let pages = st.page_count();
                        let step = step_wheel_page(
                            &mut st.wheel_accum,
                            &mut st.last_wheel_at,
                            &mut st.last_wheel_page_at,
                            -delta,
                            120,
                            Instant::now(),
                        );
                        if step > 0 {
                            if st.page + 1 < pages {
                                let next = st.page + 1;
                                st.set_page(next);
                            } else if pages > 1 && st.tokens.motion.enabled {
                                st.page_spring.velocity = (st.page_spring.velocity + 1.4).min(2.6);
                                st.content_dirty = true;
                                st.mark_animating();
                            }
                        } else if step < 0 {
                            if st.page > 0 {
                                let prev = st.page - 1;
                                st.set_page(prev);
                            } else if pages > 1 && st.tokens.motion.enabled {
                                st.page_spring.velocity = (st.page_spring.velocity - 1.4).max(-2.6);
                                st.content_dirty = true;
                                st.mark_animating();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            LP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.drag_active || st.closing {
                            if st.drag_active {
                                st.pointer_moved = true;
                            }
                            return;
                        }
                        let pages = st.page_count();
                        let dir = if st.lang.is_rtl() { -delta } else { delta };
                        let step = step_wheel_page(
                            &mut st.hwheel_accum,
                            &mut st.last_hwheel_at,
                            &mut st.last_wheel_page_at,
                            dir,
                            120,
                            Instant::now(),
                        );
                        if step > 0 {
                            if st.page + 1 < pages {
                                let next = st.page + 1;
                                st.set_page(next);
                            } else if pages > 1 && st.tokens.motion.enabled {
                                st.page_spring.velocity = (st.page_spring.velocity + 1.4).min(2.6);
                                st.content_dirty = true;
                                st.mark_animating();
                            }
                        } else if step < 0 {
                            if st.page > 0 {
                                let prev = st.page - 1;
                                st.set_page(prev);
                            } else if pages > 1 && st.tokens.motion.enabled {
                                st.page_spring.velocity = (st.page_spring.velocity - 1.4).max(-2.6);
                                st.content_dirty = true;
                                st.mark_animating();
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
                            st.content_dirty = true;
                            st.mark_animating();
                        }
                        st.pressed_on_dots = false;
                        if st.drag_active {
                            st.drag_active = false;
                            if st.drag_moved {
                                let max_p = st.page_count().saturating_sub(1);
                                let release_v = clamp_boundary_release_vel(
                                    st.page_spring.value,
                                    max_p as f32,
                                    st.drag_vel_pages,
                                );
                                let projected = (st.page_spring.value + release_v * 0.16)
                                    .round()
                                    .clamp(0.0, max_p as f32)
                                    as usize;
                                st.page = projected;
                                st.page_spring.config =
                                    launchpad_page_spring_config(st.tokens.motion);
                                // Exact velocity handoff from pointer drag to silky page spring!
                                st.page_spring.velocity = release_v;
                                st.page_spring.set_target(projected as f32);
                                st.trim_distant_page_icons();
                                st.schedule_visible_icons();
                                st.content_dirty = true;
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
                                let release_v = clamp_boundary_release_vel(
                                    st.page_spring.value,
                                    max_p as f32,
                                    st.drag_vel_pages,
                                );
                                let projected = (st.page_spring.value + release_v * 0.16)
                                    .round()
                                    .clamp(0.0, max_p as f32)
                                    as usize;
                                st.page = projected;
                                st.page_spring.config =
                                    launchpad_page_spring_config(st.tokens.motion);
                                // Seamless velocity handoff into silky Launchpad glide spring
                                st.page_spring.velocity = release_v;
                                st.page_spring.set_target(projected as f32);
                                st.trim_distant_page_icons();
                                st.schedule_visible_icons();
                                st.content_dirty = true;
                                st.mark_animating();
                            }
                            LaunchpadClickAction::SelectPage(p) => {
                                st.set_page(p);
                            }
                            LaunchpadClickAction::LaunchSlot(slot) => {
                                if let Some(&app_idx) = st.page_slice().get(slot) {
                                    launch_target = Some(st.apps[app_idx].launch_path.clone());
                                    st.launched = launch_target.clone();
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
                            if st.show_hidden && st.query.is_empty() {
                                st.show_hidden = false;
                                st.refilter();
                            } else if !st.query.is_empty() {
                                st.query.clear();
                                st.search_focused = false;
                                st.refilter();
                            } else if st.search_focused {
                                st.search_focused = false;
                                st.content_dirty = true;
                                st.mark_animating();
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
                            let slot = st.key_slot.unwrap_or(0);
                            if let Some(&app) = st.page_slice().get(slot) {
                                launch_app(&st.apps[app].launch_path, "");
                                st.launched = Some(st.apps[app].launch_path.clone());
                                st.request_close();
                            }
                        } else if vk == VK_NEXT.0 && st.page + 1 < st.page_count() {
                            st.set_page(st.page + 1);
                        } else if vk == VK_PRIOR.0 && st.page > 0 {
                            st.set_page(st.page - 1);
                        } else if vk == VK_RIGHT.0 {
                            st.select_with_keys(1, 0);
                        } else if vk == VK_LEFT.0 {
                            st.select_with_keys(-1, 0);
                        } else if vk == VK_DOWN.0 {
                            st.select_with_keys(0, 1);
                        } else if vk == VK_UP.0 {
                            st.select_with_keys(0, -1);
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
                        if st.upload_pending_icons_budgeted(MAX_ICON_UPLOADS_PER_FRAME)
                            || !st.ram_ready_queue.is_empty()
                        {
                            st.content_dirty = true;
                            st.mark_animating();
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

pub fn show_launchpad_themed(
    dock_pinned_paths: &[String],
    general: &GeneralConfig,
    lang: UiLang,
    theme: &ThemeConfig,
) -> LaunchpadResult {
    let launchpad_pinned_paths = general.launchpad_pinned_apps.as_slice();
    let tokens = DesignTokens::from_theme(theme);
    let dark_mode = tokens.dark;
    let empty_res = LaunchpadResult {
        dock_action: LaunchpadOutcome::None,
        updated_launchpad_pins: None,
        updated_hidden: None,
        launched: None,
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
            if !reg.get() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(lp_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellLaunchpad"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                reg.set(true);
            }
        });

        let mon = monitor_from_cursor();
        let ox = mon.rect.left;
        let oy = mon.rect.top;
        let sw = mon.width();
        let sh = mon.height();
        let dpi = mon.dpi;
        let backdrop_tier = os_backdrop_tier();
        let mut host_opt = LP_HOST.with(|h| h.try_borrow_mut().ok().and_then(|mut g| g.take()));
        let mut hwnd = if let Some(host) = host_opt.take() {
            if IsWindow(host.hwnd).as_bool() {
                let _ = SetWindowPos(host.hwnd, HWND_TOPMOST, ox, oy, sw, sh, SWP_NOACTIVATE);
                host.hwnd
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
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, ox, oy, sw, sh, SWP_NOACTIVATE);
                hwnd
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
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, ox, oy, sw, sh, SWP_NOACTIVATE);
            hwnd
        };

        // Create live backdrop BEFORE GfxSurface so Win11 HostBackdropBrush target stacks cleanly behind D2D!
        let blur_wanted = tokens.effects.blur_enabled && !tokens.effects.high_contrast;
        let comp_blur = if blur_wanted && backdrop_tier == OsBackdropTier::Win11RoundedBlur {
            match RoundedBlurBackdrop::new(hwnd, LAUNCHPAD_BLUR_DIP) {
                Ok(cb) => Some(cb),
                Err(_) => {
                    // Recreate recycled HWND once if WinRT DesktopWindowTarget rejected reuse.
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                    let Ok(fresh_hwnd) = CreateWindowExW(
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
                    let _ = SetWindowPos(fresh_hwnd, HWND_TOPMOST, ox, oy, sw, sh, SWP_NOACTIVATE);
                    hwnd = fresh_hwnd;
                    RoundedBlurBackdrop::new(hwnd, LAUNCHPAD_BLUR_DIP).ok()
                }
            }
        } else {
            None
        };
        let win10_backdrop = if blur_wanted
            && comp_blur.is_none()
            && !matches!(backdrop_tier, OsBackdropTier::BasicFallback)
        {
            GlassBackdropWindow::new_with_blur(dark_mode, true)
        } else {
            None
        };

        let Ok(surface) = GfxSurface::new(hwnd, sw.max(1) as u32, sh.max(1) as u32, dpi) else {
            drop(comp_blur);
            drop(win10_backdrop);
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
            return empty_res;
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

        let mut open_spring = Spring::new(0.0, tokens.motion.space_preset(true));
        open_spring.set_target(1.0);
        let page_spring = Spring::new(0.0, launchpad_page_spring_config(tokens.motion));
        let hover_springs =
            std::array::from_fn(|_| Spring::new(1.0, tokens.motion.snappy_preset(true)));
        let lp_pinned_order = launchpad_pinned_paths.to_vec();
        let mut lp_pinned_lower_ranks = HashMap::with_capacity(lp_pinned_order.len());
        for (i, p) in lp_pinned_order.iter().enumerate() {
            lp_pinned_lower_ranks
                .entry(p.to_ascii_lowercase())
                .or_insert(i);
        }

        let mut st = LaunchpadState {
            hwnd,
            comp_blur,
            win10_backdrop,
            backdrop_tier,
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
            cached_labels_utf16: Vec::new(),
            cached_initials_utf16: Vec::new(),
            cached_label_layouts: RefCell::new(Vec::new()),
            cached_label_layout_key: Cell::new((0, 0, 0, false)),
            cached_pin_flags: Vec::new(),
            pinned_lower,
            lp_pinned_order,
            lp_pinned_lower_ranks,
            lp_pins_dirty: false,
            hidden: general.launchpad_hidden.clone(),
            hidden_dirty: false,
            show_hidden: false,
            launches: general.launchpad_launches.clone(),
            launched: None,
            icons,
            queued_icons: HashSet::new(),
            ram_ready_queue: VecDeque::new(),
            pending_icon_uploads: Arc::new(Mutex::new(Vec::new())),
            has_pending_icons: Arc::new(AtomicBool::new(false)),
            loader_alive: Arc::clone(&loader_alive),
            page: 0,
            hovered: None,
            key_slot: None,
            pressed_slot: None,
            pressed_on_dots: false,
            search_focused: false,
            search_hovered: false,
            clear_hovered: false,
            open_spring,
            page_spring,
            plate: [Spring::new(0.0, tokens.motion.snappy_preset(true)); 2],
            plate_alpha: Spring::new(0.0, tokens.motion.snappy_preset(true)),
            hover_springs,
            drag_active: false,
            drag_moved: false,
            pointer_moved: false,
            lit_area: None,
            drag_start_x_dip: 0.0,
            drag_start_y_dip: 0.0,
            drag_last_x_dip: 0.0,
            drag_base_page: 0.0,
            drag_vel_pages: 0.0,
            drag_last_t: Instant::now(),
            wheel_accum: 0,
            hwheel_accum: 0,
            last_wheel_at: None,
            last_hwheel_at: None,
            last_wheel_page_at: None,
            last_win10_bd_shown: false,
            last_comp_open_t: -1.0,
            last_comp_size_px: (0.0, 0.0),
            content_dirty: true,
            closing: false,
            animating: true,
            last_frame: Instant::now(),
            menu_open: false,
            activated: false,
            opened_at: Instant::now(),
            outcome: LaunchpadOutcome::None,
            closed: false,
            destroyed: false,
        };
        st.rebuild_label_caches();
        // Install state into LP BEFORE spawning background icon/app workers so early
        // WM_APP_LP_ICON_READY / WM_APP_LP_APPS_READY messages are never dropped.
        LP.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(st);
            }
        });
        LP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.refilter();
                    st.render();
                    st.prewarm_label_layouts();
                    st.content_dirty = false;
                    st.apply_compositor_transforms();
                }
            }
        });
        let _modal_guard = ActiveModalGuard::register_overlay(hwnd);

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
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(st) = g.as_mut() {
                    st.last_frame = Instant::now();
                }
            }
        });

        struct BgShellPauseGuard(bool);
        impl Drop for BgShellPauseGuard {
            fn drop(&mut self) {
                glass_gfx::set_bg_shell_ticks_paused(self.0);
            }
        }
        let _bg_pause = BgShellPauseGuard(glass_gfx::is_bg_shell_ticks_paused());
        glass_gfx::set_bg_shell_ticks_paused(true);

        glass_gfx::run_modal_frame_loop(
            || {
                LP.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| (s.closed, s.animating)))
                        .unwrap_or((true, false))
                })
            },
            || {
                LP.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.step_frame();
                            return st.animating && !st.closed;
                        }
                    }
                    false
                })
            },
        );

        loader_alive.store(false, Ordering::Release);
        let (result, host_back) = LP.with(|c| {
            if let Some(s) = c.try_borrow_mut().ok().and_then(|mut g| g.take()) {
                let launched = s.launched.as_ref().and_then(|path| {
                    let app = s.apps.iter().find(|a| a.launch_path == *path)?;
                    Some(app.name.to_lowercase())
                });
                let res = LaunchpadResult {
                    updated_hidden: s.hidden_dirty.then(|| s.hidden.clone()),
                    launched,
                    dock_action: s.outcome,
                    updated_launchpad_pins: if s.lp_pins_dirty {
                        Some(s.lp_pinned_order)
                    } else {
                        None
                    },
                };
                let host = if !s.destroyed && IsWindow(s.hwnd).as_bool() {
                    let _ = ShowWindow(s.hwnd, SW_HIDE);
                    if let Some(ref bd) = s.win10_backdrop {
                        bd.hide();
                    }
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
                drop(s.comp_blur);
                drop(s.win10_backdrop);
                drop(s.surface);
                drop(s.apps);
                (res, host)
            } else {
                (empty_res, None)
            }
        });
        LP_HOST.with(|h| {
            if let Ok(mut g) = h.try_borrow_mut() {
                *g = host_back;
            }
        });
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
        if let Some(host) = h.try_borrow_mut().ok().and_then(|mut g| g.take()) {
            unsafe {
                if IsWindow(host.hwnd).as_bool() {
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(host.hwnd);
                }
            }
        }
    });
    if let Ok(mut g) = LpIconWorker::global().inner.0.lock() {
        g.shutdown = true;
        g.queue.clear();
        LpIconWorker::global().inner.1.notify_all();
    }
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
    fn arrow_keys_walk_the_grid_and_pages() {
        use super::{key_step, KeyStep};

        assert_eq!(key_step(None, 1, 0, 10), KeyStep::Slot(0));
        assert_eq!(key_step(Some(0), 1, 0, 10), KeyStep::Slot(1));
        assert_eq!(key_step(Some(5), 0, 1, 10), KeyStep::Slot(9));
        assert_eq!(key_step(Some(9), 0, 1, 10), KeyStep::Stay);
        assert_eq!(key_step(Some(9), 1, 0, 10), KeyStep::NextPage);
        assert_eq!(key_step(Some(0), -1, 0, 10), KeyStep::PrevPage);
        assert_eq!(key_step(Some(3), 0, -1, 10), KeyStep::Stay);
        assert_eq!(key_step(None, 0, 1, 0), KeyStep::Stay);
    }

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

    #[test]
    fn launchpad_frost_alpha_and_rubberband_stay_in_spec() {
        use super::{compute_launchpad_frost_alpha, rubberband_page_offset};
        use glass_core::GlassPreset;

        for p in [
            GlassPreset::Clear,
            GlassPreset::Balanced,
            GlassPreset::Tinted,
        ] {
            let da = compute_launchpad_frost_alpha(true, true, false, p, 0.55);
            let la = compute_launchpad_frost_alpha(false, true, false, p, 0.55);
            assert!(
                (0.34..=0.46).contains(&da),
                "dark frost alpha out of range for {p:?}: {da}"
            );
            assert!(
                (0.56..=0.68).contains(&la),
                "light frost alpha out of range for {p:?}: {la}"
            );
        }
        assert!(rubberband_page_offset(-0.5, 3.0) < 0.0);
        assert!(rubberband_page_offset(-10.0, 3.0) >= -0.281);
        assert!(rubberband_page_offset(3.5, 3.0) > 3.0);
        assert!(rubberband_page_offset(10.0, 3.0) <= 3.281);
        assert_eq!(rubberband_page_offset(1.4, 3.0), 1.4);
    }

    #[test]
    fn launchpad_page_spring_and_wheel_coalescing_v25() {
        use super::{
            clamp_boundary_release_vel, launchpad_page_spring_config, step_wheel_page,
            visual_dot_index, LAUNCHPAD_PAGE_SPRING_DAMPING, LAUNCHPAD_PAGE_SPRING_RESPONSE,
        };
        use std::time::{Duration, Instant};

        assert!((0.40..=0.44).contains(&LAUNCHPAD_PAGE_SPRING_RESPONSE));
        assert!((0.92..=0.94).contains(&LAUNCHPAD_PAGE_SPRING_DAMPING));
        let cfg = launchpad_page_spring_config(glass_gfx::MotionTokens::default());
        assert!(cfg.stiffness > 100.0 && cfg.damping > 20.0);

        // Coalescing: 1 crisp notch = strictly 1 page; rapid bounce within 210ms is absorbed.
        let mut accum = 0;
        let mut last_at = None;
        let mut last_page_at = None;
        let t0 = Instant::now();
        assert_eq!(
            step_wheel_page(&mut accum, &mut last_at, &mut last_page_at, 120, 120, t0),
            1
        );
        assert_eq!(
            step_wheel_page(
                &mut accum,
                &mut last_at,
                &mut last_page_at,
                120,
                120,
                t0 + Duration::from_millis(60)
            ),
            0
        );
        assert_eq!(
            step_wheel_page(
                &mut accum,
                &mut last_at,
                &mut last_page_at,
                120,
                120,
                t0 + Duration::from_millis(260)
            ),
            1
        );
        // Polarity flip resets accumulator.
        assert_eq!(
            step_wheel_page(
                &mut accum,
                &mut last_at,
                &mut last_page_at,
                60,
                120,
                t0 + Duration::from_millis(500)
            ),
            0
        );
        assert_eq!(
            step_wheel_page(
                &mut accum,
                &mut last_at,
                &mut last_page_at,
                -120,
                120,
                t0 + Duration::from_millis(540)
            ),
            -1
        );

        // Boundary outward velocity clamp & RTL dot mirroring
        assert_eq!(clamp_boundary_release_vel(-0.1, 3.0, -4.0), 0.0);
        assert_eq!(clamp_boundary_release_vel(3.1, 3.0, 4.0), 0.0);
        assert_eq!(clamp_boundary_release_vel(-0.1, 3.0, 2.0), 2.0);
        assert_eq!(visual_dot_index(0, 4, false), 0);
        assert_eq!(visual_dot_index(0, 4, true), 3);
        assert_eq!(visual_dot_index(1, 4, true), 2);
    }

    #[test]
    fn compute_pin_flag_prioritizes_lp_over_dock_case_insensitively() {
        use super::compute_pin_flag;
        use std::collections::{HashMap, HashSet};

        let mut lp = HashMap::new();
        lp.insert("c:\\apps\\both.exe".to_string(), 0);
        lp.insert("c:\\apps\\lp.exe".to_string(), 1);
        let mut dock = HashSet::new();
        dock.insert("c:\\apps\\both.exe".to_string());
        dock.insert("c:\\apps\\dock.exe".to_string());

        assert_eq!(compute_pin_flag("C:\\Apps\\Both.exe", &lp, &dock), 2);
        assert_eq!(compute_pin_flag("C:\\Apps\\LP.EXE", &lp, &dock), 2);
        assert_eq!(compute_pin_flag("C:\\Apps\\Dock.exe", &lp, &dock), 1);
        assert_eq!(compute_pin_flag("C:\\Apps\\Other.exe", &lp, &dock), 0);
    }
}
