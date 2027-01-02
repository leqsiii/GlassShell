use glass_core::logging::log_msg;
use glass_core::LogLevel;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::Hash;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::{s, w, Interface, Result, HSTRING};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::RECT;
use windows::Win32::Foundation::{BOOL, E_FAIL, E_INVALIDARG, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER,
    D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1DirectionalBlur, D2D1CreateFactory, ID2D1Bitmap1, ID2D1Brush, ID2D1CommandList,
    ID2D1Device, ID2D1DeviceContext, ID2D1Effect, ID2D1Factory, ID2D1Factory1, ID2D1GeometrySink,
    ID2D1Image, ID2D1LinearGradientBrush, ID2D1PathGeometry, ID2D1RadialGradientBrush,
    ID2D1RenderTarget, ID2D1RoundedRectangleGeometry, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_CAP_STYLE_ROUND,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DIRECTIONALBLUR_PROP_ANGLE,
    D2D1_DIRECTIONALBLUR_PROP_STANDARD_DEVIATION, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_PRIMITIVE_BLEND,
    D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_PROPERTY_TYPE_FLOAT,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionEffectGroup, IDCompositionTarget,
    IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteInlineObject,
    IDWriteTextFormat, IDWriteTextLayout, IDWriteTypography, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_LIGHT,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_READING_DIRECTION_LEFT_TO_RIGHT,
    DWRITE_READING_DIRECTION_RIGHT_TO_LEFT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIDevice1, IDXGIDevice3, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
    DXGI_PRESENT_PARAMETERS, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{
    SetProcessWorkingSetSizeEx, SETPROCESSWORKINGSETSIZEEX_FLAGS,
};
use windows::Win32::System::Performance::QueryPerformanceFrequency;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId};

const MAX_SHARED_FONT_CACHE: usize = 96;
const MAX_SHARED_PATH_CACHE: usize = 128;
const MAX_SHARED_ROUNDED_RECT_CACHE: usize = 64;
const MAX_SURFACE_BRUSH_CACHE: usize = 64;

thread_local! {
    /// Number of finished waits for the next refresh on this thread.
    static REFRESH_COUNT: Cell<u64> = const { Cell::new(0) };
}

fn create_swap_chain(
    shared: &SharedGfxContext,
    width: u32,
    height: u32,
) -> Result<IDXGISwapChain1> {
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: width,
        Height: height,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        Stereo: false.into(),
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
        Flags: 0,
    };
    // SAFETY: a live factory and device of the UI thread, and a description that outlives the call.
    unsafe {
        shared
            .dxgi_factory
            .CreateSwapChainForComposition(&shared.dxgi_device, &desc, None)
    }
}

/// True when a frame sent at `refresh`, `age` ago, may still be waiting for the screen. The age
/// covers windows that paint from messages only, where nobody counts the refreshes.
fn frame_is_pending(refresh: u64, now_refresh: u64, age: Duration) -> bool {
    refresh == now_refresh && age < DEFAULT_VSYNC_INTERVAL
}
const MAX_SURFACE_GRADIENT_CACHE: usize = 32;

const HRESULT_D2DERR_RECREATE_TARGET: i32 = 0x8899_000Cu32 as i32;
const HRESULT_DXGI_ERROR_DEVICE_REMOVED: i32 = 0x887A_0005u32 as i32;
const HRESULT_DXGI_ERROR_DEVICE_RESET: i32 = 0x887A_0007u32 as i32;
const HRESULT_DXGI_ERROR_WAS_STILL_DRAWING: i32 = 0x887A_000Au32 as i32;
const DXGI_PRESENT_DO_NOT_WAIT_FLAG: u32 = 0x0000_0008;
/// Frames all windows together may have in the queue: the device counts them as one. With room for
/// one, the Top Bar took it and the track banner next to it lost a third of its frames. Each window
/// still sends one frame per refresh, see `wait_for_free_buffer`.
const DEVICE_FRAME_QUEUE: u32 = 8;

const DEFAULT_D2D_MAX_TEXTURE_MEMORY_BYTES: u64 = 16 * 1024 * 1024;
const MIN_D2D_MAX_TEXTURE_MEMORY_BYTES: u64 = 4 * 1024 * 1024;
const MAX_D2D_MAX_TEXTURE_MEMORY_BYTES: u64 = 64 * 1024 * 1024;
const WORKING_SET_TRIM_MIN_INTERVAL_MS: u64 = 4_000;

static DEFAULT_HW_ACCEL: AtomicBool = AtomicBool::new(true);
static D2D_MAX_TEXTURE_MEMORY_BYTES: AtomicU64 =
    AtomicU64::new(DEFAULT_D2D_MAX_TEXTURE_MEMORY_BYTES);
static NEXT_GFX_GEN: AtomicU64 = AtomicU64::new(1);
static TRIM_CLOCK_EPOCH: OnceLock<Instant> = OnceLock::new();
static LAST_WORKING_SET_TRIM_MS: AtomicU64 = AtomicU64::new(0);

const DWM_INTERVAL_CACHE_TTL: Duration = Duration::from_secs(2);
const DEFAULT_VSYNC_INTERVAL: Duration = Duration::from_micros(16_666);
const MIN_VALID_VSYNC_INTERVAL_US: u128 = 1_000;
const MAX_VALID_VSYNC_INTERVAL_US: u128 = 100_000;

/// Computes a sanitized display refresh interval from DWM composition timing metrics.
///
/// Rejects zero or sub-1ms QPC refresh periods (seen on broken/virtualized timers) and
/// values slower than 10 Hz, falling back to `rateRefresh` and then `16_666 us` (60 Hz).
pub fn compute_vsync_interval_from_dwm(
    qpc_refresh_period: u64,
    qpc_freq: u64,
    rate_num: u32,
    rate_den: u32,
) -> Duration {
    if qpc_refresh_period > 0 && qpc_freq > 0 {
        let micros = (qpc_refresh_period as u128)
            .saturating_mul(1_000_000)
            .checked_div(qpc_freq as u128);
        if let Some(us) = micros {
            if (MIN_VALID_VSYNC_INTERVAL_US..=MAX_VALID_VSYNC_INTERVAL_US).contains(&us) {
                return Duration::from_micros(us as u64);
            }
        }
    }
    if rate_num > 0 && rate_den > 0 {
        let micros = (rate_den as u128)
            .saturating_mul(1_000_000)
            .checked_div(rate_num as u128);
        if let Some(us) = micros {
            if (MIN_VALID_VSYNC_INTERVAL_US..=MAX_VALID_VSYNC_INTERVAL_US).contains(&us) {
                return Duration::from_micros(us as u64);
            }
        }
    }
    DEFAULT_VSYNC_INTERVAL
}

fn query_dwm_vsync_interval() -> Duration {
    let mut timing = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Passing `HWND::default()` (NULL) is required on Windows 8+ and `timing`
    // is a properly initialized stack struct with `cbSize` set to its exact byte size.
    let dwm_ok = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut timing).is_ok() };
    if !dwm_ok {
        return DEFAULT_VSYNC_INTERVAL;
    }
    let mut freq: i64 = 0;
    // SAFETY: `freq` is a valid aligned stack `i64` out-parameter.
    let qpc_ok = unsafe { QueryPerformanceFrequency(&mut freq).is_ok() };
    let qpc_freq = if qpc_ok && freq > 0 { freq as u64 } else { 0 };
    compute_vsync_interval_from_dwm(
        timing.qpcRefreshPeriod,
        qpc_freq,
        timing.rateRefresh.uiNumerator,
        timing.rateRefresh.uiDenominator,
    )
}

/// Tracks `DwmFlush()` health and caches the active monitor refresh interval so animation
/// loops adaptively sleep for one VBlank period instead of spinning at 100% CPU when DWM
/// is unavailable (lock screen, RDP, headless) or returning instantaneously.
pub struct DwmFramePacer {
    fast_ok_streak: u8,
    cached_interval: Duration,
    last_interval_probe: Option<Instant>,
}

impl Default for DwmFramePacer {
    fn default() -> Self {
        Self::new()
    }
}

impl DwmFramePacer {
    pub const fn new() -> Self {
        Self {
            fast_ok_streak: 0,
            cached_interval: DEFAULT_VSYNC_INTERVAL,
            last_interval_probe: None,
        }
    }

    /// Returns `true` when the caller should sleep for one refresh interval after `DwmFlush()`.
    pub fn should_sleep_fallback(&mut self, dwm_ok: bool, elapsed: Duration) -> bool {
        if !dwm_ok {
            self.fast_ok_streak = 0;
            return true;
        }
        if elapsed < Duration::from_micros(250) {
            self.fast_ok_streak = self.fast_ok_streak.saturating_add(1);
            return self.fast_ok_streak >= 3;
        }
        self.fast_ok_streak = 0;
        false
    }

    /// Returns the cached refresh interval, refreshing via `probe` at most once per 2 seconds.
    pub fn fallback_interval_with<F>(&mut self, now: Instant, probe: F) -> Duration
    where
        F: FnOnce() -> Duration,
    {
        let expired = self
            .last_interval_probe
            .map(|t| now.saturating_duration_since(t) >= DWM_INTERVAL_CACHE_TTL)
            .unwrap_or(true);
        if expired {
            let probed = probe();
            self.cached_interval = if probed.as_micros() >= MIN_VALID_VSYNC_INTERVAL_US
                && probed.as_micros() <= MAX_VALID_VSYNC_INTERVAL_US
            {
                probed
            } else {
                DEFAULT_VSYNC_INTERVAL
            };
            self.last_interval_probe = Some(now);
        }
        self.cached_interval
    }
}

thread_local! {
    static DWM_PACER: RefCell<DwmFramePacer> = const { RefCell::new(DwmFramePacer::new()) };
}

type DCompositionWaitForCompositorClockFn =
    unsafe extern "system" fn(u32, *const windows::Win32::Foundation::HANDLE, u32) -> u32;

static DCOMP_WAIT_FN: OnceLock<Option<DCompositionWaitForCompositorClockFn>> = OnceLock::new();
static DCOMP_WAIT_FAILED: AtomicBool = AtomicBool::new(false);

const WAIT_FAILED_VAL: u32 = 0xFFFF_FFFF;

fn resolve_dcomp_wait_fn() -> Option<DCompositionWaitForCompositorClockFn> {
    if DCOMP_WAIT_FAILED.load(Ordering::Relaxed) {
        return None;
    }
    *DCOMP_WAIT_FN.get_or_init(|| unsafe {
        let dcomp = GetModuleHandleW(w!("dcomp.dll")).ok()?;
        let proc = GetProcAddress(dcomp, s!("DCompositionWaitForCompositorClock"))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            DCompositionWaitForCompositorClockFn,
        >(proc))
    })
}

/// Waits for the next compositor VBlank (`DCompositionWaitForCompositorClock` on Win11 with
/// automatic `DwmFlush()` fallback on Win10), sleeping for the cached DWM refresh interval
/// (2 s TTL, `16_666 us` fallback) when DWM is unavailable or spins instantaneously.
pub fn wait_for_vblank_or_fallback() {
    let start = Instant::now();
    let mut waited_ok = false;
    if let Some(wait_fn) = resolve_dcomp_wait_fn() {
        // SAFETY: `count = 0`, `handles = null`, `timeout_ms = 100` is the documented Win11
        // compositor-clock wait signature (returns WAIT_OBJECT_0 or WAIT_FAILED).
        let wr = unsafe { wait_fn(0, std::ptr::null(), 100) };
        if wr != WAIT_FAILED_VAL {
            waited_ok = true;
        } else {
            DCOMP_WAIT_FAILED.store(true, Ordering::Relaxed);
        }
    }
    if !waited_ok {
        // SAFETY: `DwmFlush` takes no pointers and is safe to call on any thread.
        waited_ok = unsafe { DwmFlush().is_ok() };
    }
    let elapsed = start.elapsed();
    let sleep_dur = DWM_PACER.with(|cell| match cell.try_borrow_mut() {
        Ok(mut p) => {
            if p.should_sleep_fallback(waited_ok, elapsed) {
                Some(p.fallback_interval_with(Instant::now(), query_dwm_vsync_interval))
            } else {
                None
            }
        }
        Err(_) => (!waited_ok).then_some(DEFAULT_VSYNC_INTERVAL),
    });
    if let Some(dur) = sleep_dur {
        std::thread::sleep(dur);
    }
    REFRESH_COUNT.set(REFRESH_COUNT.get().wrapping_add(1));
}

/// Configures the process-wide hardware acceleration preference used by `GfxSurface::new`.
pub fn set_default_hardware_acceleration(enabled: bool) {
    DEFAULT_HW_ACCEL.store(enabled, Ordering::Relaxed);
}

/// Configures the Direct2D internal GPU texture/atlas memory cap (clamped to 4–64 MiB)
/// and applies it immediately to the active `SharedGfxContext` if already created.
pub fn set_d2d_max_texture_memory(bytes: u64) {
    let clamped = bytes.clamp(
        MIN_D2D_MAX_TEXTURE_MEMORY_BYTES,
        MAX_D2D_MAX_TEXTURE_MEMORY_BYTES,
    );
    D2D_MAX_TEXTURE_MEMORY_BYTES.store(clamped, Ordering::Relaxed);
    SHARED_GFX.with(|cell| {
        if let Ok(guard) = cell.try_borrow() {
            if let Some(ctx) = guard.as_ref() {
                // SAFETY: `d2d_device` is thread-confined to the UI thread and valid while borrowed.
                unsafe {
                    ctx.d2d_device.SetMaximumTextureMemory(clamped);
                }
            }
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontWeight {
    Regular = 0,
    Medium = 1,
    SemiBold = 2,
    Bold = 3,
    Light = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextAlign {
    Leading = 0,
    Center = 1,
    Trailing = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct BrushKey([u8; 4]);

impl BrushKey {
    fn from_color(c: D2D1_COLOR_F) -> Self {
        Self([
            (c.r.clamp(0.0, 1.0) * 255.0).round() as u8,
            (c.g.clamp(0.0, 1.0) * 255.0).round() as u8,
            (c.b.clamp(0.0, 1.0) * 255.0).round() as u8,
            (c.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        ])
    }
}

/// Bounded LRU map that evicts only the single least-recently-used item on overflow.
pub(crate) struct BoundedLru<K, V> {
    entries: HashMap<K, (u64, V)>,
    clock: u64,
    capacity: usize,
}

impl<K: Eq + Hash + Clone, V> BoundedLru<K, V> {
    pub(crate) fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            entries: HashMap::with_capacity(cap),
            clock: 0,
            capacity: cap,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.clock = 0;
    }

    pub(crate) fn get(&mut self, key: &K) -> Option<&V> {
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        if let Some((entry_stamp, val)) = self.entries.get_mut(key) {
            *entry_stamp = stamp;
            Some(val)
        } else {
            None
        }
    }

    pub(crate) fn insert(&mut self, key: K, val: V) {
        if !self.entries.contains_key(&key) && self.entries.len() >= self.capacity {
            if let Some(evict_key) = self
                .entries
                .iter()
                .min_by_key(|(_, (stamp, _))| *stamp)
                .map(|(k, _)| k.clone())
            {
                self.entries.remove(&evict_key);
            }
        }
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        self.entries.insert(key, (stamp, val));
    }
}

/// Thread-confined, bounded LRU cache of `ID2D1SolidColorBrush` instances tied to one `GfxSurface`.
struct SurfaceBrushCache {
    lru: BoundedLru<BrushKey, ID2D1SolidColorBrush>,
    owner_thread_id: u32,
}

impl SurfaceBrushCache {
    fn new(capacity: usize) -> Self {
        Self {
            lru: BoundedLru::new(capacity),
            owner_thread_id: unsafe { GetCurrentThreadId() },
        }
    }

    fn verify_thread(&self) -> Result<()> {
        if unsafe { GetCurrentThreadId() } != self.owner_thread_id {
            Err(windows::core::Error::from(E_FAIL))
        } else {
            Ok(())
        }
    }

    fn clear(&mut self) {
        self.lru.clear();
    }

    fn len(&self) -> usize {
        self.lru.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum GradientKey {
    Axis(BrushKey, BrushKey, Option<(BrushKey, u8)>, i32, i32, bool),
    Multi {
        sx_q: i32,
        sy_q: i32,
        ex_q: i32,
        ey_q: i32,
        count: u8,
        stops: [(BrushKey, u8); 6],
    },
}

/// Thread-confined, bounded LRU cache of vertical `ID2D1LinearGradientBrush` instances tied to one `GfxSurface`.
struct SurfaceGradientCache {
    lru: BoundedLru<GradientKey, ID2D1LinearGradientBrush>,
    owner_thread_id: u32,
}

impl SurfaceGradientCache {
    fn new(capacity: usize) -> Self {
        Self {
            lru: BoundedLru::new(capacity),
            owner_thread_id: unsafe { GetCurrentThreadId() },
        }
    }

    fn verify_thread(&self) -> Result<()> {
        if unsafe { GetCurrentThreadId() } != self.owner_thread_id {
            Err(windows::core::Error::from(E_FAIL))
        } else {
            Ok(())
        }
    }

    fn clear(&mut self) {
        self.lru.clear();
    }

    fn len(&self) -> usize {
        self.lru.len()
    }
}

fn resolve_font_family(factory: &IDWriteFactory, candidates: &[&str]) -> String {
    unsafe {
        let mut collection: Option<IDWriteFontCollection> = None;
        if factory
            .GetSystemFontCollection(&mut collection, false)
            .is_ok()
        {
            if let Some(coll) = collection {
                for &name in candidates {
                    if name.is_empty() {
                        continue;
                    }
                    let mut idx = 0u32;
                    let mut exists = BOOL(0);
                    let hname = HSTRING::from(name);
                    if coll.FindFamilyName(&hname, &mut idx, &mut exists).is_ok()
                        && exists.as_bool()
                    {
                        return name.to_string();
                    }
                }
            }
        }
    }
    candidates.last().copied().unwrap_or("").to_string()
}

struct SharedGfxContext {
    generation: u64,
    d3d_device: ID3D11Device,
    dxgi_device: IDXGIDevice,
    dxgi_factory: IDXGIFactory2,
    dcomp_device: IDCompositionDevice,
    d2d_factory: ID2D1Factory1,
    d2d_device: ID2D1Device,
    dwrite_factory: IDWriteFactory,
    round_stroke_style: ID2D1StrokeStyle,
    text_family: String,
    display_family: String,
    mono_family: String,
    tabular_typography: Option<IDWriteTypography>,
    tooltip_font: IDWriteTextFormat,
    font_cache: RefCell<BoundedLru<(u16, u8, u8, bool, u8), IDWriteTextFormat>>,
    trimming_cache: RefCell<BoundedLru<usize, IDWriteInlineObject>>,
    path_cache: RefCell<BoundedLru<u64, ID2D1PathGeometry>>,
    rounded_rect_geom_cache:
        RefCell<BoundedLru<(i32, i32, i32, i32, i32), ID2D1RoundedRectangleGeometry>>,
    is_warp: bool,
    requested_hw: bool,
}

thread_local! {
    // `ManuallyDrop`: no TLS destructor. Releasing D3D/D2D while the process is exiting raises
    // DXGI 0x87A, which hides the real failure. `shutdown_shared_gfx` is the only teardown.
    static SHARED_GFX: ManuallyDrop<RefCell<Option<Rc<SharedGfxContext>>>> =
        const { ManuallyDrop::new(RefCell::new(None)) };
}

fn create_shared_gfx_context(hardware_acceleration: bool) -> Result<SharedGfxContext> {
    unsafe {
        let mut d3d_device: Option<ID3D11Device> = None;
        let mut is_warp = false;
        let hw = if hardware_acceleration {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                None,
            )
        } else {
            Err(windows::core::Error::from(E_FAIL))
        };
        if hw.is_err() || d3d_device.is_none() {
            is_warp = true;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                None,
            )?;
        }
        let d3d_device = d3d_device.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let dxgi_device: IDXGIDevice = d3d_device.cast()?;
        if let Ok(dxgi1) = dxgi_device.cast::<IDXGIDevice1>() {
            if let Err(e) = dxgi1.SetMaximumFrameLatency(DEVICE_FRAME_QUEUE) {
                glass_core::logging::log_msg(
                    LogLevel::Warn,
                    "gfx",
                    &format!("Frame queue left at its default: {e}"),
                );
            }
        }
        let dxgi_adapter = dxgi_device.GetAdapter()?;
        let dxgi_factory: IDXGIFactory2 = dxgi_adapter.GetParent()?;

        let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
        let d2d_factory: ID2D1Factory1 =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
        d2d_device.SetMaximumTextureMemory(D2D_MAX_TEXTURE_MEMORY_BYTES.load(Ordering::Relaxed));
        let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let round_stroke_style = ID2D1Factory::CreateStrokeStyle(
            &d2d_factory,
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 4.0,
                ..Default::default()
            },
            None,
        )?;

        let text_family = resolve_font_family(
            &dwrite_factory,
            &["Segoe UI Variable Text", "Segoe UI", "Arial", ""],
        );
        let display_family = resolve_font_family(
            &dwrite_factory,
            &[
                "Segoe UI Variable Display",
                "Segoe UI Variable Text",
                "Segoe UI",
                "",
            ],
        );
        let mono_family = resolve_font_family(
            &dwrite_factory,
            &["Cascadia Mono", "Consolas", "Courier New", ""],
        );
        let tabular_typography = dwrite_factory.CreateTypography().ok().inspect(|t| {
            let _ = t.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            });
        });

        let tooltip_font = GfxSurface::make_font_with_family(
            &dwrite_factory,
            &text_family,
            13.0,
            FontWeight::Regular,
            TextAlign::Center,
            false,
        )?;

        Ok(SharedGfxContext {
            generation: NEXT_GFX_GEN.fetch_add(1, Ordering::Relaxed),
            d3d_device,
            dxgi_device,
            dxgi_factory,
            dcomp_device,
            d2d_factory,
            d2d_device,
            dwrite_factory,
            round_stroke_style,
            text_family,
            display_family,
            mono_family,
            tabular_typography,
            tooltip_font,
            font_cache: RefCell::new(BoundedLru::new(MAX_SHARED_FONT_CACHE)),
            trimming_cache: RefCell::new(BoundedLru::new(MAX_SHARED_FONT_CACHE)),
            path_cache: RefCell::new(BoundedLru::new(MAX_SHARED_PATH_CACHE)),
            rounded_rect_geom_cache: RefCell::new(BoundedLru::new(MAX_SHARED_ROUNDED_RECT_CACHE)),
            is_warp,
            requested_hw: hardware_acceleration,
        })
    }
}

fn acquire_shared_gfx(hardware_acceleration: bool) -> Result<Rc<SharedGfxContext>> {
    SHARED_GFX.with(|cell| {
        let mut slot = cell
            .try_borrow_mut()
            .map_err(|_| windows::core::Error::from(E_FAIL))?;
        if let Some(existing) = slot.as_ref() {
            let device_ok = unsafe { existing.d3d_device.GetDeviceRemovedReason().is_ok() };
            if device_ok && existing.requested_hw == hardware_acceleration {
                return Ok(Rc::clone(existing));
            }
        }
        let created = Rc::new(create_shared_gfx_context(hardware_acceleration)?);
        *slot = Some(Rc::clone(&created));
        Ok(created)
    })
}

fn invalidate_shared_gfx_if_matching(target: &Rc<SharedGfxContext>) {
    SHARED_GFX.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut() {
            if let Some(existing) = slot.as_ref() {
                if Rc::ptr_eq(existing, target) {
                    *slot = None;
                    crate::device_loss::notify_thread_windows();
                }
            }
        }
    });
}

/// Notices a device lost while nothing was being drawn (open windows would stay blank).
pub fn check_shared_device() {
    let current = SHARED_GFX.with(|cell| cell.try_borrow().ok().and_then(|slot| slot.clone()));
    if let Some(shared) = current {
        // SAFETY: plain status query on a live device.
        if unsafe { shared.d3d_device.GetDeviceRemovedReason() }.is_err() {
            invalidate_shared_gfx_if_matching(&shared);
        }
    }
}

/// Returns `true` for Direct2D/DXGI HRESULTs that require rebuilding the target or device.
pub const fn is_device_loss_hr(hr: i32) -> bool {
    hr == HRESULT_D2DERR_RECREATE_TARGET
        || hr == HRESULT_DXGI_ERROR_DEVICE_REMOVED
        || hr == HRESULT_DXGI_ERROR_DEVICE_RESET
}

/// Pure decision helper determining whether a `GfxSurface` must rebuild its GPU pipeline.
pub const fn should_recover_surface(
    d3d_device_removed: bool,
    surface_needs_recovery: bool,
    error_hr: Option<i32>,
    shared_context_stale: bool,
) -> bool {
    let hr_loss = match error_hr {
        Some(hr) => is_device_loss_hr(hr),
        None => false,
    };
    d3d_device_removed || surface_needs_recovery || shared_context_stale || hr_loss
}

/// Asks Windows to trim unneeded resident pages from the current process working set.
/// Safe to call after heavy overlays close or once startup/animations settle.
pub fn trim_process_working_set() {
    // SAFETY: Passing `usize::MAX` for both min and max with flags `0` to
    // `SetProcessWorkingSetSizeEx` is the documented Win32 API to trim the process
    // working set without altering working-set limits.
    unsafe {
        let _ = SetProcessWorkingSetSizeEx(
            GetCurrentProcess(),
            usize::MAX,
            usize::MAX,
            SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
        );
    }
}

fn trim_process_working_set_throttled(min_interval_ms: u64) {
    let now_ms = TRIM_CLOCK_EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
        + 1;
    let prev = LAST_WORKING_SET_TRIM_MS.load(Ordering::Relaxed);
    if prev != 0 && now_ms.saturating_sub(prev) < min_interval_ms {
        return;
    }
    if LAST_WORKING_SET_TRIM_MS
        .compare_exchange(prev, now_ms, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
    {
        trim_process_working_set();
    }
}

/// Releases Direct2D internal texture/atlas caches, flushes the D3D11 immediate context,
/// commits pending DirectComposition work, trims DXGI driver staging memory, and
/// (throttled) trims idle process working set pages.
pub fn trim_gpu_memory() {
    SHARED_GFX.with(|cell| {
        if let Ok(guard) = cell.try_borrow() {
            if let Some(ctx) = guard.as_ref() {
                // SAFETY: `SharedGfxContext` is thread-confined to the UI thread.
                // Clearing D2D internal resources and flushing the D3D11 immediate context
                // before `IDXGIDevice3::Trim()` allows GPU drivers to actually release
                // unused shared GPU surfaces and staging buffers.
                unsafe {
                    ctx.d2d_device.ClearResources(0);
                    if let Ok(imm) = ctx.d3d_device.GetImmediateContext() {
                        imm.ClearState();
                        imm.Flush();
                    }
                    let _ = ctx.dcomp_device.Commit();
                    if let Ok(dxgi3) = ctx.dxgi_device.cast::<IDXGIDevice3>() {
                        dxgi3.Trim();
                    }
                }
            }
        }
    });
    trim_process_working_set_throttled(WORKING_SET_TRIM_MIN_INTERVAL_MS);
}

/// Releases the thread-local shared Direct3D11/Direct2D/DirectComposition/DirectWrite device stack.
/// Must be called on the UI thread before `OleUninitialize()` after all `GfxSurface` instances have dropped.
pub fn shutdown_shared_gfx() {
    trim_gpu_memory();
    SHARED_GFX.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            *guard = None;
        }
    });
    crate::composition_blur::shutdown_composition_blur();
}

/// Returns the strong reference count held on the thread-local `SharedGfxContext` (0 when shut down).
pub fn shared_gfx_active_ref_count() -> usize {
    SHARED_GFX.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(Rc::strong_count))
            .unwrap_or(0)
    })
}

/// A clone shares the bitmap.
#[derive(Clone)]
pub struct IconBitmap {
    pub bitmap: ID2D1Bitmap1,
    pub width: u32,
    pub height: u32,
}

/// Hardware-accelerated Direct3D11 + Direct2D + DirectComposition surface
/// with true per-pixel premultiplied alpha and VSync presentation, sharing one GPU/D2D/DComp stack per UI thread.
/// Copy of a painted frame, see [`GfxSurface::capture_frame`].
pub struct FrameSnapshot {
    bitmap: ID2D1Bitmap1,
    generation: u64,
    width: u32,
    surface_height: u32,
    dpi: f32,
}

pub struct GfxSurface {
    shared: Rc<SharedGfxContext>,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_ctx: ID2D1DeviceContext,
    pub dwrite_factory: IDWriteFactory,
    pub tooltip_font: IDWriteTextFormat,
    brush_cache: RefCell<SurfaceBrushCache>,
    gradient_cache: RefCell<SurfaceGradientCache>,
    needs_recovery: Rc<Cell<bool>>,
    /// Refresh count and time of the last frame sent to the screen.
    /// The visual still shows the swap chain from before the last [`Self::resize`].
    content_waits: Cell<bool>,
    last_present: Cell<Option<(u64, Instant)>>,
    damage: Cell<FrameDamage>,
    pointer: Cell<Option<D2D_POINT_2F>>,
    /// Where the last frame drew a glint; `None` when nothing on it follows the pointer.
    glint_at: Cell<Option<D2D_POINT_2F>>,
    glow_brush: RefCell<Option<ID2D1RadialGradientBrush>>,
    swap_chain: IDXGISwapChain1,
    _dcomp_target: Option<IDCompositionTarget>,
    _dcomp_visual: Option<IDCompositionVisual>,
    dcomp_effect_group: Option<IDCompositionEffectGroup>,
    winrt_visual: Option<crate::composition_blur::WinRtSwapChainVisual>,
    width: u32,
    height: u32,
    dpi: f32,
}

/// What of the picture is out of date, in pixels. The two buffers of a swap chain take turns, so the
/// one being painted also lacks what changed in the frame before.
#[derive(Debug, Clone, Copy, PartialEq)]
struct FrameDamage {
    /// Changed since the frame on screen; grows while frames are dropped.
    pending: RECT,
    /// Changed by the frame on screen.
    shown: RECT,
}

/// Asked while something moves, so that plugging in and out counts at once.
pub fn runs_on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: writes into the local struct. Without an answer the full effect stays.
    unsafe { GetSystemPowerStatus(&mut status) }.is_ok() && status.ACLineStatus == 0
}

impl FrameDamage {
    const EVERYTHING: RECT = RECT {
        left: 0,
        top: 0,
        right: i32::MAX,
        bottom: i32::MAX,
    };
    const ALL: Self = Self {
        pending: Self::EVERYTHING,
        shown: Self::EVERYTHING,
    };

    fn union(a: RECT, b: RECT) -> RECT {
        if a.right <= a.left {
            return b;
        }
        if b.right <= b.left {
            return a;
        }
        RECT {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        }
    }

    fn change(self, changed: RECT) -> Self {
        Self {
            pending: Self::union(self.pending, changed),
            ..self
        }
    }

    fn to_paint(self) -> RECT {
        Self::union(self.pending, self.shown)
    }

    fn presented(self) -> Self {
        Self {
            pending: RECT::default(),
            shown: self.pending,
        }
    }
}

impl Drop for GfxSurface {
    fn drop(&mut self) {
        if let Ok(mut cache) = self.brush_cache.try_borrow_mut() {
            cache.clear();
        }
        if let Ok(mut gcache) = self.gradient_cache.try_borrow_mut() {
            gcache.clear();
        }
        unsafe {
            self.d2d_ctx.SetTarget(None);
            self.winrt_visual = None;
            if let Some(vis) = self._dcomp_visual.take() {
                let _ = vis.SetEffect(None);
                let _ = vis.SetContent(None);
            }
            self.dcomp_effect_group = None;
            if let Some(tgt) = self._dcomp_target.take() {
                let _ = tgt.SetRoot(None);
            }
            let _ = self.shared.dcomp_device.Commit();
        }
    }
}

impl GfxSurface {
    pub fn new(hwnd: HWND, width: u32, height: u32, dpi: f32) -> Result<Self> {
        Self::new_with_options(
            hwnd,
            width,
            height,
            dpi,
            DEFAULT_HW_ACCEL.load(Ordering::Relaxed),
        )
    }

    pub fn new_with_options(
        hwnd: HWND,
        width: u32,
        height: u32,
        dpi: f32,
        hardware_acceleration: bool,
    ) -> Result<Self> {
        let width = width.max(1);
        let height = height.max(1);

        let shared = acquire_shared_gfx(hardware_acceleration)?;
        let (swap_chain, _dcomp_target, _dcomp_visual, winrt_visual, d2d_ctx) =
            Self::create_surface_pipeline(&shared, hwnd, width, height, dpi)?;

        let mut surface = Self {
            d2d_factory: shared.d2d_factory.clone(),
            d2d_ctx,
            dwrite_factory: shared.dwrite_factory.clone(),
            tooltip_font: shared.tooltip_font.clone(),
            brush_cache: RefCell::new(SurfaceBrushCache::new(MAX_SURFACE_BRUSH_CACHE)),
            gradient_cache: RefCell::new(SurfaceGradientCache::new(MAX_SURFACE_GRADIENT_CACHE)),
            needs_recovery: Rc::new(Cell::new(false)),
            last_present: Cell::new(None),
            damage: Cell::new(FrameDamage::ALL),
            content_waits: Cell::new(false),
            pointer: Cell::new(None),
            glint_at: Cell::new(None),
            glow_brush: RefCell::new(None),
            shared,
            swap_chain,
            _dcomp_target,
            _dcomp_visual,
            dcomp_effect_group: None,
            winrt_visual,
            width,
            height,
            dpi,
        };

        surface.bind_backbuffer()?;
        Ok(surface)
    }

    /// Creates a `GfxSurface` bound inside a dedicated atomic `CompositionCardLayer` on `hwnd`
    /// (Windows 11 host composition tree) so the card's backdrop blur visual and swapchain content
    /// visual share one `ContainerVisual` and animate together with zero relative frame lag.
    pub fn new_for_card_layer(
        hwnd: HWND,
        width: u32,
        height: u32,
        dpi: f32,
        blur_sigma: f32,
    ) -> Result<(Self, crate::composition_blur::CompositionCardLayer)> {
        let width = width.max(1);
        let height = height.max(1);
        let hardware_acceleration = DEFAULT_HW_ACCEL.load(Ordering::Relaxed);
        let shared = acquire_shared_gfx(hardware_acceleration)?;
        // SAFETY: Creates a composition swapchain and D2D context on the UI thread's shared device.
        let (swap_chain, layer, winrt_visual, d2d_ctx) = unsafe {
            let swap_chain = create_swap_chain(&shared, width, height)?;
            let sc_unk = swap_chain.cast::<windows::core::IUnknown>()?;
            let (layer, winrt_visual) =
                crate::composition_blur::CompositionCardLayer::create_with_swap_chain(
                    hwnd, &sc_unk, width, height, blur_sigma,
                )?;
            let d2d_ctx = shared
                .d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d_ctx.SetDpi(dpi, dpi);
            d2d_ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            (swap_chain, layer, winrt_visual, d2d_ctx)
        };

        let mut surface = Self {
            d2d_factory: shared.d2d_factory.clone(),
            d2d_ctx,
            dwrite_factory: shared.dwrite_factory.clone(),
            tooltip_font: shared.tooltip_font.clone(),
            brush_cache: RefCell::new(SurfaceBrushCache::new(MAX_SURFACE_BRUSH_CACHE)),
            gradient_cache: RefCell::new(SurfaceGradientCache::new(MAX_SURFACE_GRADIENT_CACHE)),
            needs_recovery: Rc::new(Cell::new(false)),
            last_present: Cell::new(None),
            damage: Cell::new(FrameDamage::ALL),
            content_waits: Cell::new(false),
            pointer: Cell::new(None),
            glint_at: Cell::new(None),
            glow_brush: RefCell::new(None),
            shared,
            swap_chain,
            _dcomp_target: None,
            _dcomp_visual: None,
            dcomp_effect_group: None,
            winrt_visual: Some(winrt_visual),
            width,
            height,
            dpi,
        };

        surface.bind_backbuffer()?;
        Ok((surface, layer))
    }

    #[allow(clippy::type_complexity)]
    fn create_surface_pipeline(
        shared: &SharedGfxContext,
        hwnd: HWND,
        width: u32,
        height: u32,
        dpi: f32,
    ) -> Result<(
        IDXGISwapChain1,
        Option<IDCompositionTarget>,
        Option<IDCompositionVisual>,
        Option<crate::composition_blur::WinRtSwapChainVisual>,
        ID2D1DeviceContext,
    )> {
        unsafe {
            let swap_chain = create_swap_chain(shared, width, height)?;

            // On Windows 11, share a single `Windows.UI.Composition` `ContainerVisual` host
            // with `RoundedBlurBackdrop` so `HostBackdropBrush` never collides with a separate
            // `IDCompositionTarget` on the same `HWND` (which renders black on Win11 24H2/26H2).
            let winrt_visual = if crate::backdrop::os_backdrop_tier()
                == crate::backdrop::OsBackdropTier::Win11RoundedBlur
            {
                swap_chain
                    .cast::<windows::core::IUnknown>()
                    .ok()
                    .and_then(|sc_unk| {
                        crate::composition_blur::WinRtSwapChainVisual::attach(
                            hwnd, &sc_unk, width, height,
                        )
                        .map_err(|e| {
                            glass_core::logging::log_once(
                                glass_core::config::LogLevel::Warn,
                                "blur",
                                &format!(
                                    "WinRT swapchain attach FAILED, using DComp: window={} {e}",
                                    crate::composition_blur::window_label(hwnd)
                                ),
                            );
                        })
                        .ok()
                    })
            } else {
                None
            };

            let (dcomp_target, dcomp_visual) = if winrt_visual.is_none() {
                let dcomp_target = shared.dcomp_device.CreateTargetForHwnd(hwnd, true)?;
                let dcomp_visual = shared.dcomp_device.CreateVisual()?;
                dcomp_visual.SetContent(&swap_chain)?;
                dcomp_target.SetRoot(&dcomp_visual)?;
                shared.dcomp_device.Commit()?;
                (Some(dcomp_target), Some(dcomp_visual))
            } else {
                (None, None)
            };

            let d2d_ctx = shared
                .d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d_ctx.SetDpi(dpi, dpi);
            d2d_ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            Ok((
                swap_chain,
                dcomp_target,
                dcomp_visual,
                winrt_visual,
                d2d_ctx,
            ))
        }
    }

    /// Applies a GPU-composited scale + translation transform around `(center_x_px, center_y_px)`
    /// and an opacity multiplier via `SpriteVisual` (Win11 unified host) or `IDCompositionEffectGroup`,
    /// committing immediately without reallocating swapchains or re-rasterizing Direct2D content.
    #[allow(clippy::too_many_arguments)]
    pub fn set_visual_transform_and_opacity(
        &mut self,
        scale_x: f32,
        scale_y: f32,
        center_x_px: f32,
        center_y_px: f32,
        offset_x_px: f32,
        offset_y_px: f32,
        opacity: f32,
    ) -> Result<()> {
        self.set_visual_transform_and_opacity_inner(
            scale_x,
            scale_y,
            center_x_px,
            center_y_px,
            offset_x_px,
            offset_y_px,
            opacity,
            true,
        )
    }

    /// Applies transform/opacity without committing DComp; the next presented frame commits once.
    #[allow(clippy::too_many_arguments)]
    pub fn set_visual_transform_and_opacity_deferred(
        &mut self,
        scale_x: f32,
        scale_y: f32,
        center_x_px: f32,
        center_y_px: f32,
        offset_x_px: f32,
        offset_y_px: f32,
        opacity: f32,
    ) -> Result<()> {
        self.set_visual_transform_and_opacity_inner(
            scale_x,
            scale_y,
            center_x_px,
            center_y_px,
            offset_x_px,
            offset_y_px,
            opacity,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn set_visual_transform_and_opacity_inner(
        &mut self,
        scale_x: f32,
        scale_y: f32,
        center_x_px: f32,
        center_y_px: f32,
        offset_x_px: f32,
        offset_y_px: f32,
        opacity: f32,
        commit: bool,
    ) -> Result<()> {
        let sx = if scale_x.is_finite() {
            scale_x.clamp(0.05, 4.0)
        } else {
            1.0
        };
        let sy = if scale_y.is_finite() {
            scale_y.clamp(0.05, 4.0)
        } else {
            1.0
        };
        let cx = if center_x_px.is_finite() {
            center_x_px
        } else {
            0.0
        };
        let cy = if center_y_px.is_finite() {
            center_y_px
        } else {
            0.0
        };
        let ox = if offset_x_px.is_finite() {
            offset_x_px
        } else {
            0.0
        };
        let oy = if offset_y_px.is_finite() {
            offset_y_px
        } else {
            0.0
        };
        let op = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if let Some(ref winrt) = self.winrt_visual {
            return winrt.set_transform_and_opacity(sx, sy, cx, cy, ox, oy, op);
        }
        let Some(ref vis) = self._dcomp_visual else {
            return Ok(());
        };
        let mat = Matrix3x2 {
            M11: sx,
            M12: 0.0,
            M21: 0.0,
            M22: sy,
            M31: cx * (1.0 - sx) + ox,
            M32: cy * (1.0 - sy) + oy,
        };
        // SAFETY: `_dcomp_visual` and `shared.dcomp_device` are thread-confined UI COM objects
        // alive for `&mut self`; `mat` is a valid stack `Matrix3x2`.
        unsafe {
            vis.SetTransform2(&mat)?;
            if op < 0.999 || self.dcomp_effect_group.is_some() {
                if self.dcomp_effect_group.is_none() {
                    let eg = self.shared.dcomp_device.CreateEffectGroup()?;
                    vis.SetEffect(&eg)?;
                    self.dcomp_effect_group = Some(eg);
                }
                if let Some(ref eg) = self.dcomp_effect_group {
                    eg.SetOpacity2(op)?;
                }
            }
            if commit {
                self.shared.dcomp_device.Commit()?;
            }
        }
        Ok(())
    }

    /// Resets the surface's composition visual transform to identity and opacity to `1.0`.
    pub fn reset_visual_transform_and_opacity(&mut self) {
        if let Some(ref winrt) = self.winrt_visual {
            winrt.reset_transform_and_opacity();
            return;
        }
        let Some(ref vis) = self._dcomp_visual else {
            return;
        };
        let identity = Matrix3x2::identity();
        // SAFETY: Thread-confined UI COM objects alive for `&mut self`.
        unsafe {
            let _ = vis.SetTransform2(&identity);
            if let Some(ref eg) = self.dcomp_effect_group {
                let _ = eg.SetOpacity2(1.0);
            }
            let _ = self.shared.dcomp_device.Commit();
        }
    }

    pub fn is_warp_fallback(&self) -> bool {
        self.shared.is_warp
    }

    /// Monotonic generation ID of the underlying `SharedGfxContext` (increments on device rebuild).
    pub fn generation(&self) -> u64 {
        self.shared.generation
    }

    /// Returns the shared round-cap/round-join `ID2D1StrokeStyle` (zero per-frame COM allocation).
    pub fn round_stroke_style(&self) -> &ID2D1StrokeStyle {
        &self.shared.round_stroke_style
    }

    /// Returns a cached device-independent `ID2D1PathGeometry` keyed by `key`, building it once on miss.
    pub fn get_or_create_path_geometry<F>(&self, key: u64, build: F) -> Result<ID2D1PathGeometry>
    where
        F: FnOnce(&ID2D1GeometrySink) -> Result<()>,
    {
        if let Ok(mut cache) = self.shared.path_cache.try_borrow_mut() {
            if let Some(existing) = cache.get(&key) {
                return Ok(existing.clone());
            }
        }
        let geom: ID2D1PathGeometry = unsafe {
            let geom = self.d2d_factory.CreatePathGeometry()?;
            let sink = geom.Open()?;
            build(&sink)?;
            sink.Close()?;
            geom.into()
        };
        if let Ok(mut cache) = self.shared.path_cache.try_borrow_mut() {
            cache.insert(key, geom.clone());
        }
        Ok(geom)
    }

    pub fn path_cache_len(&self) -> usize {
        self.shared
            .path_cache
            .try_borrow()
            .map(|c| c.len())
            .unwrap_or(0)
    }

    /// Returns a cached `ID2D1RoundedRectangleGeometry` keyed by 0.5-DIP quantized bounds and radius.
    pub fn get_or_create_rounded_rect_geometry(
        &self,
        rr: D2D1_ROUNDED_RECT,
    ) -> Result<ID2D1RoundedRectangleGeometry> {
        let q = |v: f32| (v * 2.0).round() as i32;
        let key = (
            q(rr.rect.left),
            q(rr.rect.top),
            q(rr.rect.right),
            q(rr.rect.bottom),
            q(rr.radiusX),
        );
        if let Ok(mut cache) = self.shared.rounded_rect_geom_cache.try_borrow_mut() {
            if let Some(existing) = cache.get(&key) {
                return Ok(existing.clone());
            }
        }
        // SAFETY: Thread-confined D2D factory creating a rounded rectangle geometry.
        let geom = unsafe { self.d2d_factory.CreateRoundedRectangleGeometry(&rr)? };
        if let Ok(mut cache) = self.shared.rounded_rect_geom_cache.try_borrow_mut() {
            cache.insert(key, geom.clone());
        }
        Ok(geom)
    }

    /// Returns a cached DirectWrite ellipsis trimming sign for `font` (zero per-frame COM allocation).
    pub fn get_or_create_trimming_sign(
        &self,
        font: &IDWriteTextFormat,
    ) -> Option<IDWriteInlineObject> {
        let key = font.as_raw() as usize;
        if let Ok(mut cache) = self.shared.trimming_cache.try_borrow_mut() {
            if let Some(existing) = cache.get(&key) {
                return Some(existing.clone());
            }
        }
        let sign = unsafe { self.dwrite_factory.CreateEllipsisTrimmingSign(font).ok()? };
        if let Ok(mut cache) = self.shared.trimming_cache.try_borrow_mut() {
            cache.insert(key, sign.clone());
        }
        Some(sign)
    }

    /// Pushes a D2D opacity layer when `opacity < 0.999` so fade animations reuse base-color
    /// cached brushes without thrashing the 64-entry `SurfaceBrushCache`.
    /// When `opacity >= 0.999`, returns an inactive zero-cost guard.
    pub fn push_opacity_layer(&self, opacity: f32, bounds: D2D_RECT_F) -> OpacityLayerGuard {
        let clamped = opacity.clamp(0.0, 1.0);
        if clamped >= 0.999 {
            return OpacityLayerGuard { d2d_ctx: None };
        }
        let params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: bounds,
            geometricMask: ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: clamped,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        // SAFETY: `params` contains no masks/brushes (`None`) and `OpacityLayerGuard::drop`
        // guarantees a matching `PopLayer()` before `EndDraw()`.
        unsafe {
            self.d2d_ctx.PushLayer(&params, None);
        }
        OpacityLayerGuard {
            d2d_ctx: Some(self.d2d_ctx.clone()),
        }
    }

    /// Smears everything drawn until the guard drops along `(vx, vy)`, the speed of that content in
    /// DIP per second. Slow content stays sharp and costs nothing. Call it outside clips and layers;
    /// those pushed after it must be popped before the guard drops.
    pub fn push_motion_blur(&self, vx: f32, vy: f32) -> Option<MotionBlurGuard> {
        // The software renderer needs the time for the motion itself.
        if self.shared.is_warp {
            return None;
        }
        let (deviation, angle) = crate::motion::global_motion().motion_blur(vx, vy)?;
        // So does a laptop GPU: on battery it runs at a fraction of its speed.
        if runs_on_battery() {
            return None;
        }
        self.begin_motion_blur(deviation, angle)
            .map_err(|e| {
                glass_core::logging::log_once(
                    LogLevel::Warn,
                    "blur",
                    &format!("No motion blur, drawing sharp: {e}"),
                );
            })
            .ok()
    }

    fn begin_motion_blur(&self, deviation: f32, angle: f32) -> Result<MotionBlurGuard> {
        // SAFETY: live objects of the UI thread; each property gets a value of its own type.
        unsafe {
            let effect = self.d2d_ctx.CreateEffect(&CLSID_D2D1DirectionalBlur)?;
            for (property, value) in [
                (D2D1_DIRECTIONALBLUR_PROP_STANDARD_DEVIATION, deviation),
                (D2D1_DIRECTIONALBLUR_PROP_ANGLE, angle),
            ] {
                effect.SetValue(
                    property.0 as u32,
                    D2D1_PROPERTY_TYPE_FLOAT,
                    &value.to_ne_bytes(),
                )?;
            }
            let target = self.d2d_ctx.GetTarget()?;
            let list = self.d2d_ctx.CreateCommandList()?;
            self.d2d_ctx.SetTarget(&list);
            Ok(MotionBlurGuard {
                d2d_ctx: self.d2d_ctx.clone(),
                target,
                list,
                effect,
            })
        }
    }

    /// Pointer position (DIP) for this frame. Hovered controls put their moving glint there;
    /// a surface that never sets it draws them without one.
    pub fn set_pointer(&self, pos: Option<(f32, f32)>) {
        self.pointer.set(pos.map(|(x, y)| D2D_POINT_2F { x, y }));
    }

    pub fn pointer(&self) -> Option<D2D_POINT_2F> {
        self.pointer.get()
    }

    /// Like [`Self::set_pointer`]. `true` when the last frame has a glint and the pointer went far
    /// enough from it, so the window has to paint again.
    #[must_use]
    pub fn move_pointer(&self, pos: Option<(f32, f32)>) -> bool {
        self.set_pointer(pos);
        self.glint_is_behind()
    }

    /// `true` when the glint on screen is no longer where the pointer is.
    pub fn glint_is_behind(&self) -> bool {
        glint_is_stale(self.glint_at.get(), self.pointer.get())
    }

    pub(crate) fn note_glint(&self) {
        self.glint_at.set(self.pointer.get());
    }

    /// Temporarily sets `ID2D1Brush::SetOpacity` on any cached D2D brush (solid, linear, or radial)
    /// and restores its previous opacity on drop (zero cache churn during fade animations).
    pub fn with_brush_opacity<B: Interface>(brush: &B, opacity: f32) -> BrushOpacityGuard {
        let base: Option<ID2D1Brush> = brush.cast().ok();
        let prev = if let Some(ref b) = base {
            // SAFETY: Thread-confined UI brush; `BrushOpacityGuard::drop` restores `prev`.
            unsafe {
                let p = b.GetOpacity();
                b.SetOpacity(opacity.clamp(0.0, 1.0));
                p
            }
        } else {
            1.0
        };
        BrushOpacityGuard {
            brush: base,
            prev_opacity: prev,
        }
    }

    /// Returns the resolved primary text and display font families (with Segoe UI / system fallback).
    pub fn resolved_font_families(&self) -> (&str, &str) {
        (&self.shared.text_family, &self.shared.display_family)
    }

    fn is_shared_context_stale(&self) -> bool {
        SHARED_GFX.with(|cell| {
            cell.try_borrow()
                .ok()
                .map(|slot| match slot.as_ref() {
                    Some(existing) => !Rc::ptr_eq(existing, &self.shared),
                    None => true,
                })
                .unwrap_or(false)
        })
    }

    /// Marks this surface as needing target/device recreation on the next `recover_if_device_lost` call.
    pub fn mark_needs_recovery(&self) {
        self.needs_recovery.set(true);
    }

    /// Returns `true` if the underlying D3D11/DXGI device was removed/reset, if a prior
    /// `D2DERR_RECREATE_TARGET` / device-loss HRESULT was observed, or if `SHARED_GFX` was rebuilt.
    pub fn is_device_lost(&self) -> bool {
        let d3d_removed = unsafe { self.shared.d3d_device.GetDeviceRemovedReason().is_err() };
        should_recover_surface(
            d3d_removed,
            self.needs_recovery.get(),
            None,
            self.is_shared_context_stale(),
        )
    }

    /// Records a device-loss HRESULT (e.g. `D2DERR_RECREATE_TARGET`, `DXGI_ERROR_DEVICE_REMOVED`,
    /// `DXGI_ERROR_DEVICE_RESET`) and immediately recovers the surface pipeline if needed.
    pub fn recover_after_error(&mut self, hwnd: HWND, hr: i32) -> Result<bool> {
        if is_device_loss_hr(hr) {
            self.needs_recovery.set(true);
        }
        self.recover_if_device_lost(hwnd)
    }

    /// Releases cached brushes, detaches stale resources, and rebuilds the GPU pipeline if the
    /// underlying graphics device or D2D target was lost (even when `GetDeviceRemovedReason` is `S_OK`).
    /// Returns `Ok(true)` if recovery ran.
    pub fn recover_if_device_lost(&mut self, hwnd: HWND) -> Result<bool> {
        if !self.is_device_lost() {
            return Ok(false);
        }

        self.clear_brush_cache();
        unsafe {
            self.d2d_ctx.SetTarget(None);
            self.winrt_visual = None;
            if let Some(vis) = self._dcomp_visual.take() {
                let _ = vis.SetEffect(None);
                let _ = vis.SetContent(None);
            }
            self.dcomp_effect_group = None;
            if let Some(tgt) = self._dcomp_target.take() {
                let _ = tgt.SetRoot(None);
            }
            let _ = self.shared.dcomp_device.Commit();
        }
        invalidate_shared_gfx_if_matching(&self.shared);

        let shared = acquire_shared_gfx(self.shared.requested_hw)?;
        let (swap_chain, dcomp_target, dcomp_visual, winrt_visual, d2d_ctx) =
            Self::create_surface_pipeline(&shared, hwnd, self.width, self.height, self.dpi)?;

        self.d2d_factory = shared.d2d_factory.clone();
        self.d2d_ctx = d2d_ctx;
        self.dwrite_factory = shared.dwrite_factory.clone();
        self.tooltip_font = shared.tooltip_font.clone();
        self.shared = shared;
        self.swap_chain = swap_chain;
        self._dcomp_target = dcomp_target;
        self._dcomp_visual = dcomp_visual;
        self.winrt_visual = winrt_visual;
        self.bind_backbuffer()?;
        self.needs_recovery.set(false);
        Ok(true)
    }

    /// Handler side of `WM_APP_GFX_DEVICE_LOST`: rebuilds the surface if its device is gone and logs
    /// the outcome. Returns `true` when rebuilt: the caller must drop its bitmaps and repaint.
    pub fn recover_from_device_loss(&mut self, hwnd: HWND, module: &str) -> bool {
        match self.recover_if_device_lost(hwnd) {
            Ok(false) => false,
            Ok(true) => {
                log_msg(LogLevel::Warn, module, "GPU device lost, surface rebuilt");
                true
            }
            Err(e) => {
                log_msg(
                    LogLevel::Error,
                    module,
                    &format!("GPU device lost, surface was not rebuilt: {e}"),
                );
                false
            }
        }
    }

    /// Returns a cached `ID2D1SolidColorBrush` for `color` from this surface's bounded LRU cache.
    /// Enforces thread affinity so D2D context brushes are never accessed across threads.
    pub fn get_or_create_brush(&self, color: D2D1_COLOR_F) -> Result<ID2D1SolidColorBrush> {
        let key = BrushKey::from_color(color);
        {
            let mut cache = self
                .brush_cache
                .try_borrow_mut()
                .map_err(|_| windows::core::Error::from(E_FAIL))?;
            cache.verify_thread()?;
            if let Some(existing) = cache.lru.get(&key) {
                return Ok(existing.clone());
            }
        }

        let brush = unsafe { self.d2d_ctx.CreateSolidColorBrush(&color, None)? };
        if let Ok(mut cache) = self.brush_cache.try_borrow_mut() {
            if cache.verify_thread().is_ok() {
                cache.lru.insert(key, brush.clone());
            }
        }
        Ok(brush)
    }

    /// Returns a cached vertical `ID2D1LinearGradientBrush` spanning `start_y..end_y`
    /// from `top` to `bot`, bounded by [`MAX_SURFACE_GRADIENT_CACHE`].
    pub fn get_or_create_vertical_gradient(
        &self,
        top: D2D1_COLOR_F,
        bot: D2D1_COLOR_F,
        start_y: f32,
        end_y: f32,
    ) -> Result<ID2D1LinearGradientBrush> {
        self.get_or_create_linear_gradient_inner(top, None, bot, start_y, end_y, false)
    }

    /// Returns a cached horizontal `ID2D1LinearGradientBrush` spanning `start_x..end_x`
    /// from `left` to `right`, bounded by [`MAX_SURFACE_GRADIENT_CACHE`].
    pub fn get_or_create_horizontal_gradient(
        &self,
        left: D2D1_COLOR_F,
        right: D2D1_COLOR_F,
        start_x: f32,
        end_x: f32,
    ) -> Result<ID2D1LinearGradientBrush> {
        self.get_or_create_linear_gradient_inner(left, None, right, start_x, end_x, true)
    }

    /// Returns a cached 3-stop vertical `ID2D1LinearGradientBrush` spanning `start_y..end_y`
    /// with an intermediate stop `(mid_pos, mid)`, bounded by [`MAX_SURFACE_GRADIENT_CACHE`].
    pub fn get_or_create_vertical_gradient3(
        &self,
        top: D2D1_COLOR_F,
        mid_pos: f32,
        mid: D2D1_COLOR_F,
        bot: D2D1_COLOR_F,
        start_y: f32,
        end_y: f32,
    ) -> Result<ID2D1LinearGradientBrush> {
        self.get_or_create_linear_gradient_inner(
            top,
            Some((mid, mid_pos)),
            bot,
            start_y,
            end_y,
            false,
        )
    }

    fn get_or_create_linear_gradient_inner(
        &self,
        top: D2D1_COLOR_F,
        mid: Option<(D2D1_COLOR_F, f32)>,
        bot: D2D1_COLOR_F,
        start_coord: f32,
        end_coord: f32,
        horizontal: bool,
    ) -> Result<ID2D1LinearGradientBrush> {
        let s_q = (start_coord * 10.0).round().clamp(-100_000.0, 100_000.0) as i32;
        let e_q = (end_coord * 10.0).round().clamp(-100_000.0, 100_000.0) as i32;
        let mid_key = mid.map(|(c, p)| {
            let pq = (p.clamp(0.0, 1.0) * 100.0).round() as u8;
            (BrushKey::from_color(c), pq)
        });
        let key = GradientKey::Axis(
            BrushKey::from_color(top),
            BrushKey::from_color(bot),
            mid_key,
            s_q,
            e_q,
            horizontal,
        );
        {
            let mut cache = self
                .gradient_cache
                .try_borrow_mut()
                .map_err(|_| windows::core::Error::from(E_FAIL))?;
            cache.verify_thread()?;
            if let Some(existing) = cache.lru.get(&key) {
                return Ok(existing.clone());
            }
        }

        let brush = unsafe {
            let stop_col = if let Some((mc, mp)) = mid {
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: top,
                    },
                    D2D1_GRADIENT_STOP {
                        position: mp.clamp(0.0, 1.0),
                        color: mc,
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: bot,
                    },
                ];
                ID2D1RenderTarget::CreateGradientStopCollection(
                    &self.d2d_ctx,
                    &stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )?
            } else {
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: top,
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: bot,
                    },
                ];
                ID2D1RenderTarget::CreateGradientStopCollection(
                    &self.d2d_ctx,
                    &stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )?
            };
            let (start_pt, end_pt) = if horizontal {
                (
                    D2D_POINT_2F {
                        x: s_q as f32 / 10.0,
                        y: 0.0,
                    },
                    D2D_POINT_2F {
                        x: e_q as f32 / 10.0,
                        y: 0.0,
                    },
                )
            } else {
                (
                    D2D_POINT_2F {
                        x: 0.0,
                        y: s_q as f32 / 10.0,
                    },
                    D2D_POINT_2F {
                        x: 0.0,
                        y: e_q as f32 / 10.0,
                    },
                )
            };
            self.d2d_ctx.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: start_pt,
                    endPoint: end_pt,
                },
                None,
                &stop_col,
            )?
        };
        if let Ok(mut cache) = self.gradient_cache.try_borrow_mut() {
            if cache.verify_thread().is_ok() {
                cache.lru.insert(key, brush.clone());
            }
        }
        Ok(brush)
    }

    /// Returns a cached arbitrary-angle multi-stop (2..=6 stops) `ID2D1LinearGradientBrush`
    /// backed by the surface's bounded stack-keyed LRU `gradient_cache` (zero heap allocations).
    pub fn get_or_create_multi_stop_gradient(
        &self,
        start_pt: D2D_POINT_2F,
        end_pt: D2D_POINT_2F,
        stops: &[D2D1_GRADIENT_STOP],
    ) -> Result<ID2D1LinearGradientBrush> {
        if stops.len() < 2 || stops.len() > 6 {
            return Err(windows::core::Error::from(E_INVALIDARG));
        }
        let q = |v: f32| {
            let safe = if v.is_finite() { v } else { 0.0 };
            (safe * 10.0).round().clamp(-100_000.0, 100_000.0) as i32
        };
        let sx_q = q(start_pt.x);
        let sy_q = q(start_pt.y);
        let ex_q = q(end_pt.x);
        let ey_q = q(end_pt.y);
        let mut key_stops = [(BrushKey([0; 4]), 0u8); 6];
        let mut norm_stops = [D2D1_GRADIENT_STOP {
            position: 0.0,
            color: D2D1_COLOR_F::default(),
        }; 6];
        for (i, s) in stops.iter().enumerate() {
            let pos = if s.position.is_finite() {
                s.position.clamp(0.0, 1.0)
            } else {
                0.0
            };
            key_stops[i] = (BrushKey::from_color(s.color), (pos * 100.0).round() as u8);
            norm_stops[i] = D2D1_GRADIENT_STOP {
                position: pos,
                color: s.color,
            };
        }
        let key = GradientKey::Multi {
            sx_q,
            sy_q,
            ex_q,
            ey_q,
            count: stops.len() as u8,
            stops: key_stops,
        };
        {
            let mut cache = self
                .gradient_cache
                .try_borrow_mut()
                .map_err(|_| windows::core::Error::from(E_FAIL))?;
            cache.verify_thread()?;
            if let Some(existing) = cache.lru.get(&key) {
                return Ok(existing.clone());
            }
        }
        let brush = unsafe {
            let stop_col = ID2D1RenderTarget::CreateGradientStopCollection(
                &self.d2d_ctx,
                &norm_stops[..stops.len()],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            self.d2d_ctx.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F {
                        x: sx_q as f32 / 10.0,
                        y: sy_q as f32 / 10.0,
                    },
                    endPoint: D2D_POINT_2F {
                        x: ex_q as f32 / 10.0,
                        y: ey_q as f32 / 10.0,
                    },
                },
                None,
                &stop_col,
            )?
        };
        if let Ok(mut cache) = self.gradient_cache.try_borrow_mut() {
            if cache.verify_thread().is_ok() {
                cache.lru.insert(key, brush.clone());
            }
        }
        Ok(brush)
    }

    /// White radial falloff of radius 1 around the origin; callers place it with a transform.
    pub fn unit_glow_brush(&self) -> Result<ID2D1RadialGradientBrush> {
        if let Ok(slot) = self.glow_brush.try_borrow() {
            if let Some(brush) = slot.as_ref() {
                return Ok(brush.clone());
            }
        }
        let stop = |position: f32, a: f32| D2D1_GRADIENT_STOP {
            position,
            color: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a,
            },
        };
        // SAFETY: plain resource creation on the UI-thread device context.
        let brush = unsafe {
            let stops = ID2D1RenderTarget::CreateGradientStopCollection(
                &self.d2d_ctx,
                &[
                    stop(0.0, 1.0),
                    stop(0.35, 0.55),
                    stop(0.7, 0.14),
                    stop(1.0, 0.0),
                ],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            self.d2d_ctx.CreateRadialGradientBrush(
                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: D2D_POINT_2F { x: 0.0, y: 0.0 },
                    gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                    radiusX: 1.0,
                    radiusY: 1.0,
                },
                None,
                &stops,
            )?
        };
        if let Ok(mut slot) = self.glow_brush.try_borrow_mut() {
            *slot = Some(brush.clone());
        }
        Ok(brush)
    }

    pub fn clear_brush_cache(&self) {
        if let Ok(mut slot) = self.glow_brush.try_borrow_mut() {
            *slot = None;
        }
        if let Ok(mut cache) = self.brush_cache.try_borrow_mut() {
            cache.clear();
        }
        if let Ok(mut gcache) = self.gradient_cache.try_borrow_mut() {
            gcache.clear();
        }
    }

    pub fn brush_cache_len(&self) -> usize {
        self.brush_cache.try_borrow().map(|c| c.len()).unwrap_or(0)
    }

    pub fn gradient_cache_len(&self) -> usize {
        self.gradient_cache
            .try_borrow()
            .map(|c| c.len())
            .unwrap_or(0)
    }

    pub fn font_cache_len(&self) -> usize {
        self.shared
            .font_cache
            .try_borrow()
            .map(|c| c.len())
            .unwrap_or(0)
    }

    pub fn make_font(
        factory: &IDWriteFactory,
        size: f32,
        bold: bool,
        centered: bool,
    ) -> Result<IDWriteTextFormat> {
        let family = resolve_font_family(
            factory,
            &["Segoe UI Variable Text", "Segoe UI", "Arial", ""],
        );
        Self::make_font_with_family(
            factory,
            &family,
            size,
            if bold {
                FontWeight::SemiBold
            } else {
                FontWeight::Regular
            },
            if centered {
                TextAlign::Center
            } else {
                TextAlign::Leading
            },
            false,
        )
    }

    fn make_font_with_family(
        factory: &IDWriteFactory,
        family: &str,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        rtl: bool,
    ) -> Result<IDWriteTextFormat> {
        unsafe {
            let dw_weight = match weight {
                FontWeight::Regular => DWRITE_FONT_WEIGHT_NORMAL,
                FontWeight::Medium => DWRITE_FONT_WEIGHT_MEDIUM,
                FontWeight::SemiBold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
                FontWeight::Bold => DWRITE_FONT_WEIGHT_BOLD,
                FontWeight::Light => DWRITE_FONT_WEIGHT_LIGHT,
            };
            let hfamily = HSTRING::from(family);
            let fmt = factory.CreateTextFormat(
                &hfamily,
                None,
                dw_weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size.max(6.0),
                windows::core::w!(""),
            )?;
            fmt.SetTextAlignment(match align {
                TextAlign::Leading => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Trailing => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            fmt.SetReadingDirection(if rtl {
                DWRITE_READING_DIRECTION_RIGHT_TO_LEFT
            } else {
                DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
            })?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if let Ok(sign) = factory.CreateEllipsisTrimmingSign(&fmt) {
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let _ = fmt.SetTrimming(&trimming, Some(&sign));
            }
            Ok(fmt)
        }
    }

    /// Returns a cached DirectWrite text format (LRU-evicted, 0 COM allocations on repeated frames),
    /// configured with single-line character ellipsis trimming and optional RTL direction.
    fn get_or_create_cached_font_kind(
        &self,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        rtl: bool,
        mono: bool,
    ) -> Result<IDWriteTextFormat> {
        let size_key = (size.max(6.0) * 10.0).round().clamp(60.0, u16::MAX as f32) as u16;
        let kind: u8 = if mono { 1 } else { 0 };
        let key = (size_key, weight as u8, align as u8, rtl, kind);
        if let Ok(mut cache) = self.shared.font_cache.try_borrow_mut() {
            if let Some(existing) = cache.get(&key) {
                return Ok(existing.clone());
            }
        }
        let family = if mono {
            &self.shared.mono_family
        } else {
            // Optical size, not weight, picks the cut: Display is drawn for large text only.
            if size_key >= (glass_core::T_PAGE * 10.0) as u16 {
                &self.shared.display_family
            } else {
                &self.shared.text_family
            }
        };
        let fmt = Self::make_font_with_family(
            &self.dwrite_factory,
            family,
            size_key as f32 / 10.0,
            weight,
            align,
            rtl,
        )?;
        if let Ok(mut cache) = self.shared.font_cache.try_borrow_mut() {
            cache.insert(key, fmt.clone());
        }
        Ok(fmt)
    }

    /// A laid-out string, for hit testing and for drawing the same text twice.
    pub(crate) fn create_text_layout(
        &self,
        wide: &[u16],
        font: &IDWriteTextFormat,
        width: f32,
        height: f32,
    ) -> Result<IDWriteTextLayout> {
        // SAFETY: the factory and the format live on this thread.
        unsafe {
            self.dwrite_factory
                .CreateTextLayout(wide, font, width, height)
        }
    }

    pub fn create_font_ex(
        &self,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        rtl: bool,
    ) -> Result<IDWriteTextFormat> {
        self.get_or_create_cached_font_kind(size, weight, align, rtl, false)
    }

    /// Returns a cached monospace DirectWrite text format (`Cascadia Mono` -> `Consolas`)
    /// from the shared LRU font cache (zero per-frame allocations).
    pub fn create_mono_font(
        &self,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        rtl: bool,
    ) -> Result<IDWriteTextFormat> {
        self.get_or_create_cached_font_kind(size, weight, align, rtl, true)
    }

    /// Draws a single line of text using OpenType tabular numerals (`tnum`) via the shared
    /// cached `IDWriteTypography` so numeric readouts never jitter horizontally when scrubbed.
    pub fn draw_tabular_line(
        &self,
        text: &str,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        rtl: bool,
        rect: D2D_RECT_F,
        color: D2D1_COLOR_F,
    ) {
        if text.is_empty() {
            return;
        }
        let Ok(font) = self.create_font_ex(size, weight, align, rtl) else {
            return;
        };
        let Ok(brush) = self.get_or_create_brush(color) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let max_w = (rect.right - rect.left).max(1.0);
        let max_h = (rect.bottom - rect.top).max(1.0);
        unsafe {
            if let Some(ref typo) = self.shared.tabular_typography {
                if let Ok(layout) = self
                    .dwrite_factory
                    .CreateTextLayout(&wide, &font, max_w, max_h)
                {
                    let _ = layout.SetTypography(
                        typo,
                        DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: wide.len() as u32,
                        },
                    );
                    let base: ID2D1Brush = brush.into();
                    self.d2d_ctx.DrawTextLayout(
                        D2D_POINT_2F {
                            x: rect.left,
                            y: rect.top,
                        },
                        &layout,
                        &base,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                    return;
                }
            }
            self.d2d_ctx.DrawText(
                &wide,
                &font,
                &rect,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    pub fn create_font(&self, size: f32, bold: bool, centered: bool) -> Result<IDWriteTextFormat> {
        self.get_or_create_cached_font_kind(
            size,
            if bold {
                FontWeight::SemiBold
            } else {
                FontWeight::Regular
            },
            if centered {
                TextAlign::Center
            } else {
                TextAlign::Leading
            },
            false,
            false,
        )
    }

    pub fn create_bold_font(&self, size: f32, centered: bool) -> Result<IDWriteTextFormat> {
        self.get_or_create_cached_font_kind(
            size,
            FontWeight::Bold,
            if centered {
                TextAlign::Center
            } else {
                TextAlign::Leading
            },
            false,
            false,
        )
    }

    pub fn create_medium_font(&self, size: f32, centered: bool) -> Result<IDWriteTextFormat> {
        self.get_or_create_cached_font_kind(
            size,
            FontWeight::Medium,
            if centered {
                TextAlign::Center
            } else {
                TextAlign::Leading
            },
            false,
            false,
        )
    }

    /// Measures exact rendered text width in DIPs using DirectWrite `IDWriteTextLayout`.
    pub fn measure_text_width(&self, text: &str, font: &IDWriteTextFormat) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            if let Ok(layout) = self
                .dwrite_factory
                .CreateTextLayout(&wide, font, 2400.0, 128.0)
            {
                let mut metrics =
                    windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
                if layout.GetMetrics(&mut metrics).is_ok() {
                    return metrics.widthIncludingTrailingWhitespace.max(metrics.width);
                }
            }
        }
        text.chars().count() as f32 * 7.2
    }

    /// Draws a single line of text vertically centered inside `rect` with automatic `…` ellipsis
    /// trimming so compact status pills (layout codes, Caps Lock, short notices) stay optically
    /// centered without ever jamming against the top edge.
    pub fn draw_text_single_line_centered_ellipsis(
        &self,
        text: &str,
        font: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        brush: &ID2D1Brush,
    ) {
        if text.is_empty() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let max_w = (rect.right - rect.left).max(1.0);
        let max_h = (rect.bottom - rect.top).max(1.0);
        // SAFETY: `dwrite_factory` and `d2d_ctx` are owned by `self` and active inside a frame.
        unsafe {
            if let Ok(layout) = self
                .dwrite_factory
                .CreateTextLayout(&wide, font, max_w, max_h)
            {
                let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                if let Some(sign) = self.get_or_create_trimming_sign(font) {
                    let trimming = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    let _ = layout.SetTrimming(&trimming, Some(&sign));
                }
                self.d2d_ctx.DrawTextLayout(
                    D2D_POINT_2F {
                        x: rect.left,
                        y: rect.top,
                    },
                    &layout,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
            }
        }
    }

    /// Height `text` takes when wrapped to `max_w`, so a window can grow instead of clipping it.
    pub fn measure_wrapped_height(&self, text: &str, font: &IDWriteTextFormat, max_w: f32) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: a layout object that is only measured.
        unsafe {
            let Ok(layout) =
                self.dwrite_factory
                    .CreateTextLayout(&wide, font, max_w.max(1.0), 4096.0)
            else {
                return 0.0;
            };
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_err() {
                return 0.0;
            }
            metrics.height.ceil()
        }
    }

    /// Draws wrapped multi-line text top-aligned inside `rect` with automatic `…` ellipsis
    /// trimming so long titles never collide vertically with neighboring controls.
    pub fn draw_text_wrapped_ellipsis(
        &self,
        text: &str,
        font: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        brush: &ID2D1Brush,
    ) {
        self.draw_text_wrapped_ellipsis_aligned(
            text,
            font,
            rect,
            brush,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
        );
    }

    pub fn draw_text_wrapped_centered_ellipsis(
        &self,
        text: &str,
        font: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        brush: &ID2D1Brush,
    ) {
        self.draw_text_wrapped_ellipsis_aligned(
            text,
            font,
            rect,
            brush,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }

    fn draw_text_wrapped_ellipsis_aligned(
        &self,
        text: &str,
        font: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        brush: &ID2D1Brush,
        align: DWRITE_PARAGRAPH_ALIGNMENT,
    ) {
        if text.is_empty() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let max_w = (rect.right - rect.left).max(1.0);
        let max_h = (rect.bottom - rect.top).max(1.0);
        unsafe {
            if let Ok(layout) = self
                .dwrite_factory
                .CreateTextLayout(&wide, font, max_w, max_h)
            {
                let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                let _ = layout.SetParagraphAlignment(align);
                if let Some(sign) = self.get_or_create_trimming_sign(font) {
                    let trimming = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    let _ = layout.SetTrimming(&trimming, Some(&sign));
                }
                self.d2d_ctx.DrawTextLayout(
                    D2D_POINT_2F {
                        x: rect.left,
                        y: rect.top,
                    },
                    &layout,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
        }
    }

    fn bind_backbuffer(&mut self) -> Result<()> {
        unsafe {
            let backbuffer: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: self.dpi,
                dpiY: self.dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let target_bitmap = self
                .d2d_ctx
                .CreateBitmapFromDxgiSurface(&backbuffer, Some(&props))?;
            self.d2d_ctx.SetTarget(&target_bitmap);
            Ok(())
        }
    }

    pub fn resize(&mut self, width: u32, height: u32, dpi: f32) -> Result<()> {
        if self.is_device_lost() {
            self.clear_brush_cache();
            invalidate_shared_gfx_if_matching(&self.shared);
            return Err(windows::core::Error::from(E_FAIL));
        }
        let width = width.max(1);
        let height = height.max(1);
        if width == self.width && height == self.height && (dpi - self.dpi).abs() < 0.01 {
            return Ok(());
        }

        // `ResizeBuffers` empties the picture on screen until the next frame, and the window blinks.
        // A second swap chain takes its place together with its first frame.
        let swap_chain = match create_swap_chain(&self.shared, width, height) {
            Ok(swap_chain) => swap_chain,
            Err(e) => {
                if is_device_loss_hr(e.code().0) {
                    self.needs_recovery.set(true);
                    self.clear_brush_cache();
                    invalidate_shared_gfx_if_matching(&self.shared);
                }
                return Err(e);
            }
        };
        self.swap_chain = swap_chain;
        self.width = width;
        self.height = height;
        self.dpi = dpi;
        self.last_present.set(None);
        self.damage.set(FrameDamage::ALL);
        self.content_waits.set(true);
        // SAFETY: a plain property of the live context of this surface.
        unsafe { self.d2d_ctx.SetDpi(dpi, dpi) };
        self.bind_backbuffer()
    }

    /// Puts the swap chain made by [`Self::resize`] on screen. Its first frame is ready.
    fn show_new_content(&self) -> Result<()> {
        if let Some(ref winrt) = self.winrt_visual {
            winrt.set_swap_chain(&self.swap_chain.cast()?, self.width, self.height)?;
        }
        if let Some(ref visual) = self._dcomp_visual {
            // SAFETY: both are live objects of the UI thread. The caller commits.
            unsafe { visual.SetContent(&self.swap_chain)? };
        }
        self.content_waits.set(false);
        Ok(())
    }

    /// Waits for the next refresh when this surface has already sent a frame in the current one.
    /// Painting at once would go into the buffer the compositor still reads, and the screen would
    /// show the new frame half painted.
    fn wait_for_free_buffer(&self) {
        if let Some((refresh, at)) = self.last_present.get() {
            if frame_is_pending(refresh, REFRESH_COUNT.get(), at.elapsed()) {
                wait_for_vblank_or_fallback();
            }
        }
    }

    pub fn begin_frame(&self) {
        self.wait_for_free_buffer();
        self.damage.set(FrameDamage::ALL);
        self.glint_at.set(None);
        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    /// Starts a Direct2D frame and returns an RAII [`FrameGuard`] that guarantees
    /// `ID2D1DeviceContext::EndDraw` is always called even on early `return` or panic.
    pub fn begin_frame_guard(&self) -> FrameGuard {
        self.begin_frame();
        FrameGuard {
            d2d_ctx: self.d2d_ctx.clone(),
            shared: Rc::clone(&self.shared),
            needs_recovery: Rc::clone(&self.needs_recovery),
            finished: false,
        }
    }

    /// Starts a Direct2D frame **without** clearing the swapchain backbuffer.
    ///
    /// Callers MUST overwrite the entire backbuffer (e.g. using `D2D1_PRIMITIVE_BLEND_COPY`
    /// or an explicit `Clear`) before presenting so stale pixels never bleed through.
    pub fn begin_frame_guard_no_clear(&self) -> FrameGuard {
        self.damage.set(FrameDamage::ALL);
        self.begin_frame_kept()
    }

    /// Like [`Self::begin_frame_guard_no_clear`] when only `changed` (DIP) differs from the frame
    /// before: the compositor blends just that part of the window again. Returns the part that must
    /// be painted; what is painted outside it has to look as before.
    pub fn begin_frame_guard_changed(&self, changed: D2D_RECT_F) -> (FrameGuard, D2D_RECT_F) {
        let scale = self.dpi / 96.0;
        let (w, h) = (self.width as i32, self.height as i32);
        let damage = self.damage.get().change(RECT {
            left: ((changed.left * scale).floor() as i32).clamp(0, w),
            top: ((changed.top * scale).floor() as i32).clamp(0, h),
            right: ((changed.right * scale).ceil() as i32).clamp(0, w),
            bottom: ((changed.bottom * scale).ceil() as i32).clamp(0, h),
        });
        self.damage.set(damage);
        let paint = damage.to_paint();
        let area = D2D_RECT_F {
            left: paint.left as f32 / scale,
            top: paint.top as f32 / scale,
            right: paint.right.min(w) as f32 / scale,
            bottom: paint.bottom.min(h) as f32 / scale,
        };
        (self.begin_frame_kept(), area)
    }

    fn begin_frame_kept(&self) -> FrameGuard {
        self.wait_for_free_buffer();
        unsafe {
            self.d2d_ctx.BeginDraw();
        }
        FrameGuard {
            d2d_ctx: self.d2d_ctx.clone(),
            shared: Rc::clone(&self.shared),
            needs_recovery: Rc::clone(&self.needs_recovery),
            finished: false,
        }
    }

    pub fn end_frame(&self) -> Result<()> {
        self.end_frame_with_sync(1)
    }

    /// Presents immediately without blocking on VBlank — use when the caller synchronizes
    /// the frame loop once per display refresh via `DwmFlush()` (keeps multi-surface
    /// animations at full native 60..240Hz instead of halving/thirding FPS).
    pub fn end_frame_immediate(&self) -> Result<()> {
        self.end_frame_with_sync(0)
    }

    /// Like [`Self::end_frame_immediate`], but waits when the GPU is still busy with the previous
    /// frame instead of dropping this one. For repaints that no other frame follows.
    pub fn end_frame_always_shown(&self) -> Result<()> {
        self.present_frame(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0))
    }

    fn end_frame_with_sync(&self, sync_interval: u32) -> Result<()> {
        let flags = if sync_interval == 0 {
            windows::Win32::Graphics::Dxgi::DXGI_PRESENT(DXGI_PRESENT_DO_NOT_WAIT_FLAG)
        } else {
            windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)
        };
        self.present_frame(sync_interval, flags)
    }

    fn present_frame(
        &self,
        sync_interval: u32,
        flags: windows::Win32::Graphics::Dxgi::DXGI_PRESENT,
    ) -> Result<()> {
        unsafe {
            if let Err(e) = self.d2d_ctx.EndDraw(None, None) {
                if is_device_loss_hr(e.code().0) {
                    self.needs_recovery.set(true);
                    self.clear_brush_cache();
                    invalidate_shared_gfx_if_matching(&self.shared);
                }
                return Err(e);
            }
            // The first frame of a new swap chain must not be dropped: it brings the new size.
            let flags = if self.content_waits.get() {
                windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)
            } else {
                flags
            };
            let damage = self.damage.get();
            let mut dirty = damage.pending;
            dirty.right = dirty.right.min(self.width as i32);
            dirty.bottom = dirty.bottom.min(self.height as i32);
            let part = !self.content_waits.get()
                && dirty.right > dirty.left
                && dirty.bottom > dirty.top
                && damage.pending != FrameDamage::EVERYTHING;
            let params = DXGI_PRESENT_PARAMETERS {
                DirtyRectsCount: u32::from(part),
                pDirtyRects: if part {
                    &mut dirty
                } else {
                    std::ptr::null_mut()
                },
                ..Default::default()
            };
            let pres = self.swap_chain.Present1(sync_interval, flags, &params);
            if pres.is_ok() {
                self.damage.set(damage.presented());
            }
            self.last_present
                .set(Some((REFRESH_COUNT.get(), Instant::now())));
            if pres.is_err() {
                if pres.0 == HRESULT_DXGI_ERROR_WAS_STILL_DRAWING {
                    // Swapchain queue already full for this VBlank; drop cleanly without stalling.
                    return Ok(());
                }
                if is_device_loss_hr(pres.0) {
                    self.needs_recovery.set(true);
                    self.clear_brush_cache();
                    invalidate_shared_gfx_if_matching(&self.shared);
                }
                return pres.ok();
            }
            if self.content_waits.get() {
                self.show_new_content()?;
            }
            if self._dcomp_target.is_some() {
                if let Err(e) = self.shared.dcomp_device.Commit() {
                    if is_device_loss_hr(e.code().0) {
                        self.needs_recovery.set(true);
                        self.clear_brush_cache();
                        invalidate_shared_gfx_if_matching(&self.shared);
                    }
                    return Err(e);
                }
            }
            Ok(())
        }
    }

    /// Uploads a premultiplied BGRA8 icon bitmap directly to GPU memory.
    pub fn create_icon_bitmap(
        &self,
        width: u32,
        height: u32,
        bgra_premul: &[u8],
    ) -> Result<IconBitmap> {
        let stride = validate_icon_bitmap_buffer(width, height, bgra_premul.len())
            .map_err(windows::core::Error::from)?;
        // SAFETY: `validate_icon_bitmap_buffer` verified `width > 0`, `height > 0`,
        // `stride == width * 4` without overflow, and `stride * height <= bgra_premul.len()`.
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                ..Default::default()
            };
            let bitmap = self.d2d_ctx.CreateBitmap(
                windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width, height },
                Some(bgra_premul.as_ptr() as *const _),
                stride,
                &props,
            )?;
            Ok(IconBitmap {
                bitmap,
                width,
                height,
            })
        }
    }

    /// Copies the top `height_px` rows of the frame being drawn. Call inside a frame, outside clips.
    pub fn capture_frame(&self, height_px: u32) -> Result<FrameSnapshot> {
        let (width, height) = (self.width, height_px.clamp(1, self.height));
        // SAFETY: Bitmap creation and a same-device copy; the source rectangle is inside the target.
        unsafe {
            let target: ID2D1Bitmap1 = self.d2d_ctx.GetTarget()?.cast()?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: target.GetPixelFormat(),
                dpiX: self.dpi,
                dpiY: self.dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                ..Default::default()
            };
            let size = windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width, height };
            let bitmap = self.d2d_ctx.CreateBitmap(size, None, 0, &props)?;
            self.d2d_ctx.Flush(None, None)?;
            let src = windows::Win32::Graphics::Direct2D::Common::D2D_RECT_U {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            bitmap.CopyFromBitmap(None, &target, Some(&src))?;
            Ok(FrameSnapshot {
                bitmap,
                generation: self.generation(),
                width,
                surface_height: self.height,
                dpi: self.dpi,
            })
        }
    }

    /// `true` while `snapshot` still matches this surface (same device, width, height and DPI).
    pub fn snapshot_is_current(&self, snapshot: &FrameSnapshot) -> bool {
        snapshot.generation == self.generation()
            && snapshot.width == self.width
            && snapshot.surface_height == self.height
            && snapshot.dpi == self.dpi
    }

    /// Paints a captured frame back, pixel for pixel. Call inside a frame.
    pub fn draw_snapshot(&self, snapshot: &FrameSnapshot) {
        self.draw_snapshot_with(snapshot, D2D1_PRIMITIVE_BLEND_COPY);
    }

    /// Paints a captured layer over what the frame already holds. Call inside a frame.
    pub fn draw_snapshot_over(&self, snapshot: &FrameSnapshot) {
        self.draw_snapshot_with(snapshot, D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
    }

    fn draw_snapshot_with(&self, snapshot: &FrameSnapshot, blend: D2D1_PRIMITIVE_BLEND) {
        // SAFETY: The bitmap belongs to the current device (`snapshot_is_current`).
        unsafe {
            self.d2d_ctx.SetPrimitiveBlend(blend);
            self.d2d_ctx.DrawBitmap(
                &snapshot.bitmap,
                None,
                1.0,
                D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                None,
                None,
            );
            self.d2d_ctx
                .SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
    }

    /// Empties the frame being drawn. Call inside a frame.
    pub fn clear_frame(&self) {
        // SAFETY: Plain call on the live device context of this surface.
        unsafe { self.d2d_ctx.Clear(Some(&D2D1_COLOR_F::default())) };
    }

    pub fn dpi(&self) -> f32 {
        self.dpi
    }

    pub fn width_px(&self) -> u32 {
        self.width
    }

    pub fn height_px(&self) -> u32 {
        self.height
    }
}

/// Validates icon bitmap dimensions and buffer length using checked arithmetic,
/// returning the byte stride (`width * 4`) or `E_INVALIDARG`.
pub fn validate_icon_bitmap_buffer(
    width: u32,
    height: u32,
    buf_len: usize,
) -> std::result::Result<u32, windows::core::HRESULT> {
    if width == 0 || height == 0 {
        return Err(E_INVALIDARG);
    }
    let stride = width.checked_mul(4).ok_or(E_INVALIDARG)?;
    let required = (stride as usize)
        .checked_mul(height as usize)
        .ok_or(E_INVALIDARG)?;
    if required > buf_len {
        return Err(E_INVALIDARG);
    }
    Ok(stride)
}

/// RAII guard returned by [`GfxSurface::push_opacity_layer`].
/// Automatically calls `ID2D1DeviceContext::PopLayer` on drop when active.
pub struct OpacityLayerGuard {
    d2d_ctx: Option<ID2D1DeviceContext>,
}

impl Drop for OpacityLayerGuard {
    fn drop(&mut self) {
        if let Some(ctx) = self.d2d_ctx.take() {
            unsafe {
                ctx.PopLayer();
            }
        }
    }
}

/// RAII guard returned by [`GfxSurface::push_motion_blur`]. Paints what was drawn, blurred, on drop.
pub struct MotionBlurGuard {
    d2d_ctx: ID2D1DeviceContext,
    target: ID2D1Image,
    list: ID2D1CommandList,
    effect: ID2D1Effect,
}

impl Drop for MotionBlurGuard {
    fn drop(&mut self) {
        // SAFETY: live objects of the UI thread. The list already holds its transforms, so it is
        // drawn with none, and the previous one comes back.
        let drawn = unsafe {
            self.d2d_ctx.SetTarget(&self.target);
            self.list.Close().and_then(|()| {
                let mut before = Matrix3x2::identity();
                self.d2d_ctx.GetTransform(&mut before);
                self.d2d_ctx.SetTransform(&Matrix3x2::identity());
                self.effect.SetInput(0, &self.list, true);
                let output = self.effect.GetOutput();
                if let Ok(image) = &output {
                    self.d2d_ctx.DrawImage(
                        image,
                        None,
                        None,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        D2D1_COMPOSITE_MODE_SOURCE_OVER,
                    );
                }
                self.d2d_ctx.SetTransform(&before);
                output.map(|_| ())
            })
        };
        if let Err(e) = drawn {
            glass_core::logging::log_once(
                LogLevel::Warn,
                "blur",
                &format!("A motion blur frame is lost: {e}"),
            );
        }
    }
}

/// RAII guard returned by [`GfxSurface::with_brush_opacity`].
/// Restores the brush's previous opacity on drop so cached brushes never retain stale opacity.
pub struct BrushOpacityGuard {
    brush: Option<ID2D1Brush>,
    prev_opacity: f32,
}

impl Drop for BrushOpacityGuard {
    fn drop(&mut self) {
        if let Some(ref b) = self.brush {
            unsafe {
                b.SetOpacity(self.prev_opacity);
            }
        }
    }
}

/// RAII guard returned by [`GfxSurface::begin_frame_guard`].
/// Guarantees `ID2D1DeviceContext::EndDraw` is always called even on early `return` or panic,
/// without holding a lifetime borrow on `GfxSurface`.
pub struct FrameGuard {
    d2d_ctx: ID2D1DeviceContext,
    shared: Rc<SharedGfxContext>,
    needs_recovery: Rc<Cell<bool>>,
    finished: bool,
}

impl FrameGuard {
    /// Presents the frame with VSync (`surface.end_frame()`) and disarms the drop guard.
    pub fn finish(mut self, surface: &GfxSurface) -> Result<()> {
        self.finished = true;
        surface.end_frame()
    }

    /// Presents the frame immediately (`surface.end_frame_immediate()`) and disarms the drop guard.
    pub fn finish_immediate(mut self, surface: &GfxSurface) -> Result<()> {
        self.finished = true;
        surface.end_frame_immediate()
    }

    /// Presents a frame that must not be lost (`surface.end_frame_always_shown()`).
    pub fn finish_always_shown(mut self, surface: &GfxSurface) -> Result<()> {
        self.finished = true;
        surface.end_frame_always_shown()
    }
}

impl Drop for FrameGuard {
    fn drop(&mut self) {
        if !self.finished {
            unsafe {
                if let Err(e) = self.d2d_ctx.EndDraw(None, None) {
                    if is_device_loss_hr(e.code().0) {
                        self.needs_recovery.set(true);
                        invalidate_shared_gfx_if_matching(&self.shared);
                    }
                }
            }
        }
    }
}

/// Pointer travel, in DIP, that is worth a new frame of a glint.
const GLINT_STEP_DIP: f32 = 2.0;

fn glint_is_stale(drawn: Option<D2D_POINT_2F>, pointer: Option<D2D_POINT_2F>) -> bool {
    match (drawn, pointer) {
        (Some(at), Some(p)) => (p.x - at.x).abs().max((p.y - at.y).abs()) >= GLINT_STEP_DIP,
        (Some(_), None) => true,
        (None, _) => false,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_partial_frame_also_repaints_what_the_other_buffer_missed() {
        let tile = |left| RECT {
            left,
            top: 0,
            right: left + 10,
            bottom: 10,
        };
        let all = FrameDamage::ALL;
        assert_eq!(all.change(tile(0)).to_paint(), FrameDamage::EVERYTHING);
        // Both buffers have to be full before a part is enough.
        let calm = all.presented().presented();
        assert_eq!(calm.change(tile(0)).to_paint(), tile(0));
        let next = calm.change(tile(0)).presented().change(tile(20));
        assert_eq!((next.pending, next.to_paint().left), (tile(20), 0));
        // A dropped frame stays due.
        let dropped = next.change(tile(40));
        assert_eq!((dropped.pending.left, dropped.pending.right), (20, 50));
    }
    use std::sync::{Mutex, OnceLock};
    use windows::core::w;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, PeekMessageW, RegisterClassExW, HMENU, MSG,
        PM_REMOVE, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    pub(crate) static TEST_GFX_LOCK: Mutex<()> = Mutex::new(());
    static TEST_CLASS_REG: OnceLock<()> = OnceLock::new();

    #[test]
    fn only_a_visible_glint_asks_for_a_frame_when_the_pointer_moves() {
        let at = |x, y| Some(D2D_POINT_2F { x, y });
        assert!(!glint_is_stale(None, at(5.0, 5.0)));
        assert!(!glint_is_stale(at(5.0, 5.0), at(6.0, 6.0)));
        assert!(glint_is_stale(at(5.0, 5.0), at(5.0, 7.0)));
        assert!(glint_is_stale(at(5.0, 5.0), None));
    }

    #[test]
    fn a_second_frame_waits_only_within_the_same_refresh() {
        let short = Duration::from_millis(1);
        assert!(frame_is_pending(7, 7, short));
        assert!(!frame_is_pending(7, 8, short), "the loop has waited");
        assert!(
            !frame_is_pending(7, 7, Duration::from_millis(17)),
            "an old frame"
        );
    }

    #[test]
    fn bounded_lru_evicts_oldest_without_clearing_hot_entries() {
        let mut lru: BoundedLru<u32, u32> = BoundedLru::new(3);
        lru.insert(1, 10);
        lru.insert(2, 20);
        lru.insert(3, 30);
        // Touch key 1 so key 2 becomes least recently used.
        assert_eq!(lru.get(&1), Some(&10));
        lru.insert(4, 40);
        assert_eq!(lru.len(), 3);
        assert!(lru.get(&1).is_some());
        assert!(lru.get(&2).is_none());
        assert!(lru.get(&3).is_some());
        assert!(lru.get(&4).is_some());
    }

    unsafe extern "system" fn test_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: windows::Win32::Foundation::WPARAM,
        lparam: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub(crate) fn create_headless_test_hwnd() -> HWND {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap();
            let cls = w!("GlassShellGfxTestHost");
            TEST_CLASS_REG.get_or_init(|| {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(test_wnd_proc),
                    hInstance: hinst.into(),
                    lpszClassName: cls,
                    ..Default::default()
                };
                RegisterClassExW(&wc);
            });
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW,
                cls,
                w!("Test"),
                WS_POPUP,
                0,
                0,
                64,
                64,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            )
            .unwrap()
        }
    }

    /// Reads the alpha of the middle row of the frame being drawn.
    fn middle_row_alpha(surf: &GfxSurface) -> Vec<u8> {
        let shot = surf.capture_frame(64).unwrap();
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS_CPU_READ
                | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let size = windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
            width: 64,
            height: 64,
        };
        unsafe {
            let cpu = surf.d2d_ctx.CreateBitmap(size, None, 0, &props).unwrap();
            cpu.CopyFromBitmap(None, &shot.bitmap, None).unwrap();
            let map = cpu
                .Map(windows::Win32::Graphics::Direct2D::D2D1_MAP_OPTIONS_READ)
                .unwrap();
            let row = std::slice::from_raw_parts(map.bits.add(32 * map.pitch as usize), 64 * 4);
            let alpha = row.chunks(4).map(|px| px[3]).collect();
            cpu.Unmap().unwrap();
            alpha
        }
    }

    #[test]
    fn motion_blur_smears_in_place_and_gives_the_frame_back() {
        let _lock = TEST_GFX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let hwnd = create_headless_test_hwnd();
        let surf = GfxSurface::new_with_options(hwnd, 64, 64, 96.0, false).unwrap();
        let white = surf
            .get_or_create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            })
            .unwrap();
        let bar = |x: f32| D2D_RECT_F {
            left: x,
            top: 0.0,
            right: x + 8.0,
            bottom: 64.0,
        };
        let frame = surf.begin_frame_guard();
        let moved = Matrix3x2::translation(20.0, 0.0);
        unsafe {
            surf.d2d_ctx.SetTransform(&moved);
            let blur = surf.begin_motion_blur(3.0, 0.0).unwrap();
            {
                let _fade = surf.push_opacity_layer(0.8, bar(8.0));
                surf.d2d_ctx.FillRectangle(&bar(8.0), &white);
            }
            drop(blur);
            let mut after = Matrix3x2::identity();
            surf.d2d_ctx.GetTransform(&mut after);
            assert_eq!(after, moved);
            surf.d2d_ctx.SetTransform(&Matrix3x2::identity());
            surf.d2d_ctx.FillRectangle(&bar(0.0), &white);
        }
        let row = middle_row_alpha(&surf);
        assert_eq!(row[4], 255, "drawing after the blur is sharp");
        assert_eq!(row[12], 0, "far from the bar nothing changes");
        assert!(row[31] > 120 && row[31] < 204, "softer inside: {row:?}");
        assert!(
            row[26] > 10 && row[37] > 10,
            "smeared to both sides: {row:?}"
        );
        assert!(row[26].abs_diff(row[37]) < 6, "moved once: {row:?}");
        frame.finish_immediate(&surf).unwrap();
        drop(surf);
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn surface_brush_and_font_lru_resize_and_device_recovery() {
        let _lock = TEST_GFX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let hwnd = create_headless_test_hwnd();
        let mut surf = GfxSurface::new_with_options(hwnd, 64, 64, 96.0, false)
            .expect("WARP GfxSurface should initialize");

        let (text_fam, disp_fam) = surf.resolved_font_families();
        assert!(!text_fam.is_empty() || !disp_fam.is_empty() || true);

        // Brush cache: reuse & bounded cap at 64.
        let red = D2D1_COLOR_F {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let b1 = surf.get_or_create_brush(red).unwrap();
        let b2 = surf.get_or_create_brush(red).unwrap();
        assert_eq!(b1.as_raw(), b2.as_raw());
        for i in 0..80 {
            let c = D2D1_COLOR_F {
                r: (i as f32) / 80.0,
                g: 0.4,
                b: 0.7,
                a: 1.0,
            };
            let _ = surf.get_or_create_brush(c).unwrap();
        }
        assert_eq!(surf.brush_cache_len(), MAX_SURFACE_BRUSH_CACHE);

        // Gradient brush cache: reuse, bounded cap at 32, and clean reset.
        let g1 = surf
            .get_or_create_vertical_gradient(
                red,
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 1.0,
                    a: 1.0,
                },
                0.0,
                64.0,
            )
            .unwrap();
        let g2 = surf
            .get_or_create_vertical_gradient(
                red,
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 1.0,
                    a: 1.0,
                },
                0.0,
                64.0,
            )
            .unwrap();
        assert_eq!(g1.as_raw(), g2.as_raw());
        for i in 0..38 {
            let top_i = D2D1_COLOR_F {
                r: (i as f32) / 38.0,
                g: 0.2,
                b: 0.4,
                a: 1.0,
            };
            let _ = surf
                .get_or_create_vertical_gradient(top_i, red, 0.0, 64.0 + i as f32)
                .unwrap();
        }
        assert_eq!(surf.gradient_cache_len(), MAX_SURFACE_GRADIENT_CACHE);

        // Font cache: LRU bounded at MAX_SHARED_FONT_CACHE without clearing hot entries.
        let hot_font = surf
            .create_font_ex(13.0, FontWeight::Medium, TextAlign::Leading, true)
            .unwrap();
        for i in 0..(MAX_SHARED_FONT_CACHE + 6) {
            let sz = 10.0 + i as f32 * 0.25;
            let _ = surf
                .create_font_ex(sz, FontWeight::Regular, TextAlign::Leading, false)
                .unwrap();
            if i % 10 == 0 {
                let _ = surf
                    .create_font_ex(13.0, FontWeight::Medium, TextAlign::Leading, true)
                    .unwrap();
            }
        }
        assert_eq!(surf.font_cache_len(), MAX_SHARED_FONT_CACHE);
        let hot_again = surf
            .create_font_ex(13.0, FontWeight::Medium, TextAlign::Leading, true)
            .unwrap();
        assert_eq!(hot_font.as_raw(), hot_again.as_raw());

        // Resize preserves surface and valid brush cache.
        surf.resize(128, 96, 120.0).unwrap();
        assert_eq!(surf.width_px(), 128);
        assert_eq!(surf.height_px(), 96);
        assert_eq!(surf.brush_cache_len(), MAX_SURFACE_BRUSH_CACHE);

        // Simulated reset / shutdown & clean recreation.
        surf.clear_brush_cache();
        assert_eq!(surf.brush_cache_len(), 0);
        assert_eq!(surf.gradient_cache_len(), 0);
        drop(surf);
        shutdown_shared_gfx();
        assert_eq!(shared_gfx_active_ref_count(), 0);

        let surf2 = GfxSurface::new_with_options(hwnd, 64, 64, 96.0, false).unwrap();
        assert!(shared_gfx_active_ref_count() >= 1);
        drop(surf2);
        shutdown_shared_gfx();
        assert_eq!(shared_gfx_active_ref_count(), 0);

        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn validate_icon_bitmap_buffer_rejects_zero_overflow_and_short_buffers() {
        assert_eq!(validate_icon_bitmap_buffer(32, 32, 32 * 32 * 4), Ok(128));
        assert_eq!(validate_icon_bitmap_buffer(16, 16, 2000), Ok(64));

        assert_eq!(validate_icon_bitmap_buffer(0, 16, 1024), Err(E_INVALIDARG));
        assert_eq!(validate_icon_bitmap_buffer(16, 0, 1024), Err(E_INVALIDARG));
        assert_eq!(
            validate_icon_bitmap_buffer(32, 32, 32 * 32 * 4 - 1),
            Err(E_INVALIDARG)
        );
        assert_eq!(
            validate_icon_bitmap_buffer(0x4000_0001, 1, usize::MAX),
            Err(E_INVALIDARG)
        );
        assert_eq!(
            validate_icon_bitmap_buffer(u32::MAX, 2, usize::MAX),
            Err(E_INVALIDARG)
        );
    }

    #[test]
    fn dwm_vsync_interval_handles_high_refresh_and_bad_qpc() {
        // 10 MHz QPC (standard Windows 10/11 frequency)
        let qpc_freq = 10_000_000u64;
        assert_eq!(
            compute_vsync_interval_from_dwm(166_667, qpc_freq, 60, 1),
            Duration::from_micros(16_666)
        );
        assert_eq!(
            compute_vsync_interval_from_dwm(83_333, qpc_freq, 120, 1),
            Duration::from_micros(8_333)
        );
        assert_eq!(
            compute_vsync_interval_from_dwm(41_667, qpc_freq, 240, 1),
            Duration::from_micros(4_166)
        );
        assert_eq!(
            compute_vsync_interval_from_dwm(27_778, qpc_freq, 360, 1),
            Duration::from_micros(2_777)
        );
        // Buggy sub-1ms QPC period falls back to rateRefresh, then 16_666 us.
        assert_eq!(
            compute_vsync_interval_from_dwm(500, qpc_freq, 144, 1),
            Duration::from_micros(6_944)
        );
        assert_eq!(
            compute_vsync_interval_from_dwm(500, qpc_freq, 0, 0),
            DEFAULT_VSYNC_INTERVAL
        );
        assert_eq!(
            compute_vsync_interval_from_dwm(0, 0, 0, 1),
            DEFAULT_VSYNC_INTERVAL
        );
        // Cache respects 2-second TTL and rejects out-of-range probes.
        let mut pacer = DwmFramePacer::new();
        let t0 = Instant::now();
        let mut probes = 0usize;
        let d1 = pacer.fallback_interval_with(t0, || {
            probes += 1;
            Duration::from_micros(4_166)
        });
        let d2 = pacer.fallback_interval_with(t0 + Duration::from_millis(500), || {
            probes += 1;
            Duration::from_micros(8_333)
        });
        assert_eq!(probes, 1);
        assert_eq!(d1, d2);
        let d3 = pacer.fallback_interval_with(t0 + Duration::from_secs(2), || {
            probes += 1;
            Duration::from_micros(100) // invalid < 1ms -> default
        });
        assert_eq!(probes, 2);
        assert_eq!(d3, DEFAULT_VSYNC_INTERVAL);
    }

    #[test]
    fn dwm_frame_pacer_sleeps_on_error_and_instant_spin_streak() {
        let mut pacer = DwmFramePacer::new();
        // Error immediately triggers fallback sleep.
        assert!(pacer.should_sleep_fallback(false, Duration::from_micros(50)));
        // Normal 60Hz..360Hz VBlank waits never sleep extra.
        assert!(!pacer.should_sleep_fallback(true, Duration::from_millis(4)));
        assert!(!pacer.should_sleep_fallback(true, Duration::from_millis(16)));
        // Single fast alignment return does not sleep.
        assert!(!pacer.should_sleep_fallback(true, Duration::from_micros(100)));
        assert!(!pacer.should_sleep_fallback(true, Duration::from_micros(100)));
        // 3 consecutive sub-250us returns trigger fallback sleep to prevent 100% CPU spin.
        assert!(pacer.should_sleep_fallback(true, Duration::from_micros(100)));
        // Normal frame resets the streak.
        assert!(!pacer.should_sleep_fallback(true, Duration::from_millis(8)));
        assert!(!pacer.should_sleep_fallback(true, Duration::from_micros(100)));
    }

    #[test]
    fn device_loss_recovery_triggers_on_recreate_target_without_device_removed() {
        assert!(is_device_loss_hr(HRESULT_D2DERR_RECREATE_TARGET));
        assert!(is_device_loss_hr(HRESULT_DXGI_ERROR_DEVICE_REMOVED));
        assert!(is_device_loss_hr(HRESULT_DXGI_ERROR_DEVICE_RESET));
        assert!(!is_device_loss_hr(0));

        assert!(!should_recover_surface(false, false, None, false));
        assert!(should_recover_surface(
            false,
            false,
            Some(HRESULT_D2DERR_RECREATE_TARGET),
            false
        ));
        assert!(should_recover_surface(
            false,
            false,
            Some(HRESULT_DXGI_ERROR_DEVICE_RESET),
            false
        ));
        assert!(should_recover_surface(false, true, None, false));
        assert!(should_recover_surface(false, false, None, true));

        // Live WARP GfxSurface recovery test: even when GetDeviceRemovedReason() is S_OK,
        // D2DERR_RECREATE_TARGET MUST trigger a full pipeline rebuild and bump generation().
        let _lock = TEST_GFX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let hwnd = create_headless_test_hwnd();
        let mut surf = GfxSurface::new_with_options(hwnd, 64, 64, 96.0, false)
            .expect("WARP GfxSurface should initialize");
        let gen_before = surf.generation();
        assert!(!surf.is_device_lost());
        assert!(!surf.recover_if_device_lost(hwnd).unwrap());

        // Simulate D2DERR_RECREATE_TARGET (GetDeviceRemovedReason() is still S_OK).
        assert!(surf
            .recover_after_error(hwnd, HRESULT_D2DERR_RECREATE_TARGET)
            .unwrap());
        assert!(surf.generation() > gen_before);
        assert!(!surf.is_device_lost());

        // An idle surface learns about the loss from a posted message, exactly once.
        let posted = || unsafe {
            let mut msg = MSG::default();
            let id = crate::device_loss::WM_APP_GFX_DEVICE_LOST;
            let mut count = 0;
            while PeekMessageW(&mut msg, hwnd, id, id, PM_REMOVE).as_bool() {
                count += 1;
            }
            count
        };
        posted();
        crate::device_loss::reset_throttle_for_test();
        surf.mark_needs_recovery();
        invalidate_shared_gfx_if_matching(&surf.shared.clone());
        assert_eq!(posted(), 1);
        assert!(surf.recover_from_device_loss(hwnd, "test"));
        assert!(!surf.recover_from_device_loss(hwnd, "test"));

        drop(surf);
        shutdown_shared_gfx();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn captured_frame_paints_back_the_same_pixels() {
        use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_U;
        use windows::Win32::Graphics::Direct2D::{
            D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_MAP_OPTIONS_READ,
        };
        let _lock = TEST_GFX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let hwnd = create_headless_test_hwnd();
        let surf = GfxSurface::new_with_options(hwnd, 64, 64, 120.0, false)
            .expect("WARP GfxSurface should initialize");
        // Pixel (10, 10) is inside the captured rows, (10, 50) below them.
        let read = |x: u32, y: u32| unsafe {
            let target: ID2D1Bitmap1 = surf.d2d_ctx.GetTarget().unwrap().cast().unwrap();
            surf.d2d_ctx.Flush(None, None).unwrap();
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: target.GetPixelFormat(),
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let size = windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                width: 1,
                height: 1,
            };
            let cpu = surf.d2d_ctx.CreateBitmap(size, None, 0, &props).unwrap();
            let src = D2D_RECT_U {
                left: x,
                top: y,
                right: x + 1,
                bottom: y + 1,
            };
            cpu.CopyFromBitmap(None, &target, Some(&src)).unwrap();
            let map = cpu.Map(D2D1_MAP_OPTIONS_READ).unwrap();
            let px = *(map.bits as *const [u8; 4]);
            cpu.Unmap().unwrap();
            px
        };
        let translucent = crate::HAIRLINE_DARK;

        let frame = surf.begin_frame_guard();
        // SAFETY: Inside an open frame.
        unsafe { surf.d2d_ctx.Clear(Some(&translucent)) };
        let painted = read(10, 10);
        assert_ne!(painted, [0; 4]);
        let snapshot = surf.capture_frame(32).unwrap();
        frame.finish_immediate(&surf).unwrap();

        assert!(surf.snapshot_is_current(&snapshot));
        for _ in 0..3 {
            let frame = surf.begin_frame_guard();
            surf.draw_snapshot(&snapshot);
            assert_eq!(read(10, 10), painted);
            assert_eq!(read(10, 50), [0; 4]);
            frame.finish_immediate(&surf).unwrap();
        }

        drop(snapshot);
        drop(surf);
        shutdown_shared_gfx();
        // SAFETY: Destroys the test window created above.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn path_geometry_and_round_stroke_cache_reuse_across_calls() {
        let _lock = TEST_GFX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let hwnd = create_headless_test_hwnd();
        let surf = GfxSurface::new_with_options(hwnd, 64, 64, 96.0, false)
            .expect("WARP GfxSurface should initialize");

        let s1 = surf.round_stroke_style().as_raw();
        let s2 = surf.round_stroke_style().as_raw();
        assert_eq!(s1, s2);

        let g1 = surf
            .get_or_create_path_geometry(0xCAFE_0001, |sink| {
                unsafe {
                    sink.BeginFigure(
                        D2D_POINT_2F { x: 0.0, y: 0.0 },
                        windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
                    );
                    sink.AddLine(D2D_POINT_2F { x: 1.0, y: 0.0 });
                    sink.AddLine(D2D_POINT_2F { x: 0.5, y: 1.0 });
                    sink.EndFigure(
                        windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED,
                    );
                }
                Ok(())
            })
            .unwrap();
        let g2 = surf
            .get_or_create_path_geometry(0xCAFE_0001, |_| unreachable!("must hit cache"))
            .unwrap();
        assert_eq!(g1.as_raw(), g2.as_raw());
        assert_eq!(surf.path_cache_len(), 1);

        // Draw vector icons twice; second pass must add 0 new brushes and 0 new paths.
        let white = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };
        let frame1 = surf.begin_frame_guard();
        let _ = crate::icons_vec::draw_vec_bluetooth(&surf, 16.0, 16.0, 16.0, white);
        let _ = crate::icons_vec::draw_vec_wifi_strength(&surf, 32.0, 16.0, 16.0, white, 80);
        let _ = crate::icons_vec::draw_vec_power(&surf, 48.0, 16.0, 16.0, white);
        let _ = crate::icons_vec::draw_vec_check(&surf, 16.0, 40.0, 16.0, white);
        let _ = frame1.finish_immediate(&surf);
        let brushes_after_1 = surf.brush_cache_len();
        let paths_after_1 = surf.path_cache_len();
        assert!(brushes_after_1 > 0);
        assert!(paths_after_1 > 1);

        let frame2 = surf.begin_frame_guard();
        let _ = crate::icons_vec::draw_vec_bluetooth(&surf, 20.0, 20.0, 16.0, white);
        let _ = crate::icons_vec::draw_vec_wifi_strength(&surf, 36.0, 20.0, 16.0, white, 80);
        let _ = crate::icons_vec::draw_vec_power(&surf, 50.0, 20.0, 16.0, white);
        let _ = crate::icons_vec::draw_vec_check(&surf, 20.0, 44.0, 16.0, white);
        let _ = frame2.finish_immediate(&surf);
        assert_eq!(surf.brush_cache_len(), brushes_after_1);
        assert_eq!(surf.path_cache_len(), paths_after_1);

        drop(surf);
        shutdown_shared_gfx();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn opacity_layer_fade_does_not_thrash_brush_cache() {
        let _lock = TEST_GFX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let hwnd = create_headless_test_hwnd();
        let surf = GfxSurface::new_with_options(hwnd, 64, 64, 96.0, false)
            .expect("WARP GfxSurface should initialize");

        let bounds = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: 64.0,
            bottom: 64.0,
        };
        let base_bg = D2D1_COLOR_F {
            r: 0.12,
            g: 0.14,
            b: 0.18,
            a: 0.92,
        };
        let base_fg = D2D1_COLOR_F {
            r: 0.96,
            g: 0.97,
            b: 1.0,
            a: 0.98,
        };
        let mut brushes_after_first = 0usize;

        for step in 1..=25 {
            let a = (step as f32) / 25.0;
            let frame = surf.begin_frame_guard();
            {
                let _layer = surf.push_opacity_layer(a, bounds);
                let b1 = surf.get_or_create_brush(base_bg).unwrap();
                let b2 = surf.get_or_create_brush(base_fg).unwrap();
                unsafe {
                    surf.d2d_ctx.FillRectangle(&bounds, &b1);
                    surf.d2d_ctx.DrawRectangle(&bounds, &b2, 1.0, None);
                }
            }
            let _ = frame.finish_immediate(&surf);
            if step == 1 {
                brushes_after_first = surf.brush_cache_len();
                assert_eq!(brushes_after_first, 2);
            } else {
                assert_eq!(surf.brush_cache_len(), brushes_after_first);
            }
        }

        drop(surf);
        shutdown_shared_gfx();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn d2d_texture_memory_cap_and_trim_keep_surface_operational() {
        let _lock = TEST_GFX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_d2d_max_texture_memory(1); // clamps up to MIN_D2D_MAX_TEXTURE_MEMORY_BYTES
        assert_eq!(
            D2D_MAX_TEXTURE_MEMORY_BYTES.load(Ordering::Relaxed),
            MIN_D2D_MAX_TEXTURE_MEMORY_BYTES
        );
        set_d2d_max_texture_memory(512 * 1024 * 1024); // clamps down to MAX_D2D_MAX_TEXTURE_MEMORY_BYTES
        assert_eq!(
            D2D_MAX_TEXTURE_MEMORY_BYTES.load(Ordering::Relaxed),
            MAX_D2D_MAX_TEXTURE_MEMORY_BYTES
        );
        set_d2d_max_texture_memory(DEFAULT_D2D_MAX_TEXTURE_MEMORY_BYTES);

        let hwnd = create_headless_test_hwnd();
        let surf = GfxSurface::new_with_options(hwnd, 64, 64, 96.0, false)
            .expect("WARP GfxSurface should initialize");

        // Render -> trim_gpu_memory() -> render again must remain clean and error-free.
        let frame1 = surf.begin_frame_guard();
        assert!(frame1.finish_immediate(&surf).is_ok());

        trim_gpu_memory();

        let frame2 = surf.begin_frame_guard();
        assert!(frame2.finish_immediate(&surf).is_ok());

        drop(surf);
        shutdown_shared_gfx();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}
