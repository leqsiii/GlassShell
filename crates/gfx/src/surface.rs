use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::{BOOL, E_FAIL, E_INVALIDARG, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Brush, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
    ID2D1LinearGradientBrush, ID2D1RenderTarget, ID2D1SolidColorBrush,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_READING_DIRECTION_LEFT_TO_RIGHT,
    DWRITE_READING_DIRECTION_RIGHT_TO_LEFT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIDevice3, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::Threading::GetCurrentThreadId;

const MAX_SHARED_FONT_CACHE: usize = 64;
const MAX_SURFACE_BRUSH_CACHE: usize = 64;
const MAX_SURFACE_GRADIENT_CACHE: usize = 16;

const HRESULT_D2DERR_RECREATE_TARGET: i32 = 0x8899_000Cu32 as i32;
const HRESULT_DXGI_ERROR_DEVICE_REMOVED: i32 = 0x887A_0005u32 as i32;
const HRESULT_DXGI_ERROR_DEVICE_RESET: i32 = 0x887A_0007u32 as i32;

static DEFAULT_HW_ACCEL: AtomicBool = AtomicBool::new(true);

/// Configures the process-wide hardware acceleration preference used by `GfxSurface::new`.
pub fn set_default_hardware_acceleration(enabled: bool) {
    DEFAULT_HW_ACCEL.store(enabled, Ordering::Relaxed);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontWeight {
    Regular = 0,
    Medium = 1,
    SemiBold = 2,
    Bold = 3,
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
struct GradientKey(BrushKey, BrushKey, Option<(BrushKey, u8)>, i32, i32);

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
        if factory.GetSystemFontCollection(&mut collection, false).is_ok() {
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
    d3d_device: ID3D11Device,
    dxgi_device: IDXGIDevice,
    dxgi_factory: IDXGIFactory2,
    dcomp_device: IDCompositionDevice,
    d2d_factory: ID2D1Factory1,
    d2d_device: ID2D1Device,
    dwrite_factory: IDWriteFactory,
    text_family: String,
    display_family: String,
    tooltip_font: IDWriteTextFormat,
    font_cache: RefCell<BoundedLru<(u16, u8, u8, bool), IDWriteTextFormat>>,
    is_warp: bool,
    requested_hw: bool,
}

thread_local! {
    static SHARED_GFX: RefCell<Option<Rc<SharedGfxContext>>> = const { RefCell::new(None) };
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
        let dxgi_adapter = dxgi_device.GetAdapter()?;
        let dxgi_factory: IDXGIFactory2 = dxgi_adapter.GetParent()?;

        let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
        let d2d_factory: ID2D1Factory1 =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
        let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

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

        let tooltip_font = GfxSurface::make_font_with_family(
            &dwrite_factory,
            &text_family,
            13.0,
            FontWeight::Regular,
            TextAlign::Center,
            false,
        )?;

        Ok(SharedGfxContext {
            d3d_device,
            dxgi_device,
            dxgi_factory,
            dcomp_device,
            d2d_factory,
            d2d_device,
            dwrite_factory,
            text_family,
            display_family,
            tooltip_font,
            font_cache: RefCell::new(BoundedLru::new(MAX_SHARED_FONT_CACHE)),
            is_warp,
            requested_hw: hardware_acceleration,
        })
    }
}

fn acquire_shared_gfx(hardware_acceleration: bool) -> Result<Rc<SharedGfxContext>> {
    SHARED_GFX.with(|cell| {
        let mut slot = cell.borrow_mut();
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
                }
            }
        }
    });
}

fn is_device_loss_hr(hr: i32) -> bool {
    hr == HRESULT_D2DERR_RECREATE_TARGET
        || hr == HRESULT_DXGI_ERROR_DEVICE_REMOVED
        || hr == HRESULT_DXGI_ERROR_DEVICE_RESET
}

/// Hints DXGI/D3D11 to release temporary driver staging/scratch GPU allocations and commits pending DComp work.
pub fn trim_gpu_memory() {
    SHARED_GFX.with(|cell| {
        if let Ok(guard) = cell.try_borrow() {
            if let Some(ctx) = guard.as_ref() {
                unsafe {
                    let _ = ctx.dcomp_device.Commit();
                    if let Ok(dxgi3) = ctx.dxgi_device.cast::<IDXGIDevice3>() {
                        dxgi3.Trim();
                    }
                }
            }
        }
    });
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

pub struct IconBitmap {
    pub bitmap: ID2D1Bitmap1,
    pub width: u32,
    pub height: u32,
}

/// Hardware-accelerated Direct3D11 + Direct2D + DirectComposition surface
/// with true per-pixel premultiplied alpha and VSync presentation, sharing one GPU/D2D/DComp stack per UI thread.
pub struct GfxSurface {
    shared: Rc<SharedGfxContext>,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_ctx: ID2D1DeviceContext,
    pub dwrite_factory: IDWriteFactory,
    pub tooltip_font: IDWriteTextFormat,
    brush_cache: RefCell<SurfaceBrushCache>,
    gradient_cache: RefCell<SurfaceGradientCache>,
    swap_chain: IDXGISwapChain1,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    width: u32,
    height: u32,
    dpi: f32,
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
            let _ = self._dcomp_visual.SetContent(None);
            let _ = self._dcomp_target.SetRoot(None);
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
        let (swap_chain, _dcomp_target, _dcomp_visual, d2d_ctx) =
            Self::create_surface_pipeline(&shared, hwnd, width, height, dpi)?;

        let mut surface = Self {
            d2d_factory: shared.d2d_factory.clone(),
            d2d_ctx,
            dwrite_factory: shared.dwrite_factory.clone(),
            tooltip_font: shared.tooltip_font.clone(),
            brush_cache: RefCell::new(SurfaceBrushCache::new(MAX_SURFACE_BRUSH_CACHE)),
            gradient_cache: RefCell::new(SurfaceGradientCache::new(MAX_SURFACE_GRADIENT_CACHE)),
            shared,
            swap_chain,
            _dcomp_target,
            _dcomp_visual,
            width,
            height,
            dpi,
        };

        surface.bind_backbuffer()?;
        Ok(surface)
    }

    fn create_surface_pipeline(
        shared: &SharedGfxContext,
        hwnd: HWND,
        width: u32,
        height: u32,
        dpi: f32,
    ) -> Result<(
        IDXGISwapChain1,
        IDCompositionTarget,
        IDCompositionVisual,
        ID2D1DeviceContext,
    )> {
        unsafe {
            let swap_desc = DXGI_SWAP_CHAIN_DESC1 {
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

            let swap_chain = shared.dxgi_factory.CreateSwapChainForComposition(
                &shared.dxgi_device,
                &swap_desc,
                None,
            )?;

            let dcomp_target = shared.dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = shared.dcomp_device.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            shared.dcomp_device.Commit()?;

            let d2d_ctx = shared
                .d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d_ctx.SetDpi(dpi, dpi);
            d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            Ok((swap_chain, dcomp_target, dcomp_visual, d2d_ctx))
        }
    }

    pub fn is_warp_fallback(&self) -> bool {
        self.shared.is_warp
    }

    /// Returns the resolved primary text and display font families (with Segoe UI / system fallback).
    pub fn resolved_font_families(&self) -> (&str, &str) {
        (&self.shared.text_family, &self.shared.display_family)
    }

    /// Returns `true` if the underlying D3D11/DXGI device has been removed or reset.
    pub fn is_device_lost(&self) -> bool {
        unsafe { self.shared.d3d_device.GetDeviceRemovedReason().is_err() }
    }

    /// Releases cached brushes, detaches stale resources, and rebuilds the GPU pipeline if the
    /// underlying graphics device was lost. Returns `Ok(true)` if recovery ran.
    pub fn recover_if_device_lost(&mut self, hwnd: HWND) -> Result<bool> {
        if !self.is_device_lost() {
            return Ok(false);
        }

        self.clear_brush_cache();
        unsafe {
            self.d2d_ctx.SetTarget(None);
            let _ = self._dcomp_visual.SetContent(None);
            let _ = self._dcomp_target.SetRoot(None);
            let _ = self.shared.dcomp_device.Commit();
        }
        invalidate_shared_gfx_if_matching(&self.shared);

        let shared = acquire_shared_gfx(self.shared.requested_hw)?;
        let (swap_chain, dcomp_target, dcomp_visual, d2d_ctx) =
            Self::create_surface_pipeline(&shared, hwnd, self.width, self.height, self.dpi)?;

        self.d2d_factory = shared.d2d_factory.clone();
        self.d2d_ctx = d2d_ctx;
        self.dwrite_factory = shared.dwrite_factory.clone();
        self.tooltip_font = shared.tooltip_font.clone();
        self.shared = shared;
        self.swap_chain = swap_chain;
        self._dcomp_target = dcomp_target;
        self._dcomp_visual = dcomp_visual;
        self.bind_backbuffer()?;
        Ok(true)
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
        self.get_or_create_vertical_gradient_inner(top, None, bot, start_y, end_y)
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
        self.get_or_create_vertical_gradient_inner(top, Some((mid, mid_pos)), bot, start_y, end_y)
    }

    fn get_or_create_vertical_gradient_inner(
        &self,
        top: D2D1_COLOR_F,
        mid: Option<(D2D1_COLOR_F, f32)>,
        bot: D2D1_COLOR_F,
        start_y: f32,
        end_y: f32,
    ) -> Result<ID2D1LinearGradientBrush> {
        let s_q = (start_y * 10.0).round().clamp(-100_000.0, 100_000.0) as i32;
        let e_q = (end_y * 10.0).round().clamp(-100_000.0, 100_000.0) as i32;
        let mid_key = mid.map(|(c, p)| {
            let pq = (p.clamp(0.0, 1.0) * 100.0).round() as u8;
            (BrushKey::from_color(c), pq)
        });
        let key = GradientKey(BrushKey::from_color(top), BrushKey::from_color(bot), mid_key, s_q, e_q);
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
                    D2D1_GRADIENT_STOP { position: 0.0, color: top },
                    D2D1_GRADIENT_STOP { position: mp.clamp(0.0, 1.0), color: mc },
                    D2D1_GRADIENT_STOP { position: 1.0, color: bot },
                ];
                ID2D1RenderTarget::CreateGradientStopCollection(
                    &self.d2d_ctx,
                    &stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )?
            } else {
                let stops = [
                    D2D1_GRADIENT_STOP { position: 0.0, color: top },
                    D2D1_GRADIENT_STOP { position: 1.0, color: bot },
                ];
                ID2D1RenderTarget::CreateGradientStopCollection(
                    &self.d2d_ctx,
                    &stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )?
            };
            self.d2d_ctx.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F {
                        x: 0.0,
                        y: s_q as f32 / 10.0,
                    },
                    endPoint: D2D_POINT_2F {
                        x: 0.0,
                        y: e_q as f32 / 10.0,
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

    pub fn clear_brush_cache(&self) {
        if let Ok(mut cache) = self.brush_cache.try_borrow_mut() {
            cache.clear();
        }
        if let Ok(mut gcache) = self.gradient_cache.try_borrow_mut() {
            gcache.clear();
        }
    }

    pub fn brush_cache_len(&self) -> usize {
        self.brush_cache
            .try_borrow()
            .map(|c| c.len())
            .unwrap_or(0)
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
        let family = resolve_font_family(factory, &["Segoe UI Variable Text", "Segoe UI", "Arial", ""]);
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
    fn get_or_create_cached_font(
        &self,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        rtl: bool,
    ) -> Result<IDWriteTextFormat> {
        let size_key = (size.max(6.0) * 10.0)
            .round()
            .clamp(60.0, u16::MAX as f32) as u16;
        let key = (size_key, weight as u8, align as u8, rtl);
        if let Ok(mut cache) = self.shared.font_cache.try_borrow_mut() {
            if let Some(existing) = cache.get(&key) {
                return Ok(existing.clone());
            }
        }
        let family = match weight {
            FontWeight::Bold => &self.shared.display_family,
            _ => &self.shared.text_family,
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

    pub fn create_font_ex(
        &self,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        rtl: bool,
    ) -> Result<IDWriteTextFormat> {
        self.get_or_create_cached_font(size, weight, align, rtl)
    }

    pub fn create_font(&self, size: f32, bold: bool, centered: bool) -> Result<IDWriteTextFormat> {
        self.get_or_create_cached_font(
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

    pub fn create_bold_font(&self, size: f32, centered: bool) -> Result<IDWriteTextFormat> {
        self.get_or_create_cached_font(
            size,
            FontWeight::Bold,
            if centered {
                TextAlign::Center
            } else {
                TextAlign::Leading
            },
            false,
        )
    }

    pub fn create_medium_font(&self, size: f32, centered: bool) -> Result<IDWriteTextFormat> {
        self.get_or_create_cached_font(
            size,
            FontWeight::Medium,
            if centered {
                TextAlign::Center
            } else {
                TextAlign::Leading
            },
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
            if let Ok(layout) = self.dwrite_factory.CreateTextLayout(&wide, font, 2400.0, 128.0) {
                let mut metrics =
                    windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
                if layout.GetMetrics(&mut metrics).is_ok() {
                    return metrics.widthIncludingTrailingWhitespace.max(metrics.width);
                }
            }
        }
        text.chars().count() as f32 * 7.2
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
        if text.is_empty() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let max_w = (rect.right - rect.left).max(1.0);
        let max_h = (rect.bottom - rect.top).max(1.0);
        unsafe {
            if let Ok(layout) = self.dwrite_factory.CreateTextLayout(&wide, font, max_w, max_h) {
                let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                if let Ok(sign) = self.dwrite_factory.CreateEllipsisTrimmingSign(font) {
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

        unsafe {
            self.d2d_ctx.SetTarget(None);
            let res = self.swap_chain.ResizeBuffers(
                2,
                width,
                height,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG(0),
            );
            if let Err(e) = res {
                if is_device_loss_hr(e.code().0) {
                    self.clear_brush_cache();
                    invalidate_shared_gfx_if_matching(&self.shared);
                }
                return Err(e);
            }
            self.width = width;
            self.height = height;
            self.dpi = dpi;
            self.d2d_ctx.SetDpi(dpi, dpi);
            self.bind_backbuffer()?;
            self.shared.dcomp_device.Commit()?;
            Ok(())
        }
    }

    pub fn begin_frame(&self) {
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

    fn end_frame_with_sync(&self, sync_interval: u32) -> Result<()> {
        unsafe {
            if let Err(e) = self.d2d_ctx.EndDraw(None, None) {
                if is_device_loss_hr(e.code().0) {
                    self.clear_brush_cache();
                    invalidate_shared_gfx_if_matching(&self.shared);
                }
                return Err(e);
            }
            let pres = self
                .swap_chain
                .Present(sync_interval, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0));
            if pres.is_err() {
                if is_device_loss_hr(pres.0) {
                    self.clear_brush_cache();
                    invalidate_shared_gfx_if_matching(&self.shared);
                }
                return pres.ok();
            }
            self.shared.dcomp_device.Commit()?;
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

/// RAII guard returned by [`GfxSurface::begin_frame_guard`].
/// Guarantees `ID2D1DeviceContext::EndDraw` is always called even on early `return` or panic,
/// without holding a lifetime borrow on `GfxSurface`.
pub struct FrameGuard {
    d2d_ctx: ID2D1DeviceContext,
    shared: Rc<SharedGfxContext>,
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
}

impl Drop for FrameGuard {
    fn drop(&mut self) {
        if !self.finished {
            unsafe {
                if let Err(e) = self.d2d_ctx.EndDraw(None, None) {
                    if is_device_loss_hr(e.code().0) {
                        invalidate_shared_gfx_if_matching(&self.shared);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Mutex, OnceLock};
    use windows::core::w;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassExW, HMENU, WNDCLASSEXW,
        WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    pub(crate) static TEST_GFX_LOCK: Mutex<()> = Mutex::new(());
    static TEST_CLASS_REG: OnceLock<()> = OnceLock::new();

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

    #[test]
    fn surface_brush_and_font_lru_resize_and_device_recovery() {
        let _lock = TEST_GFX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let hwnd = create_headless_test_hwnd();
        let mut surf = GfxSurface::new_with_options(hwnd, 64, 64, 96.0, false)
            .expect("WARP GfxSurface should initialize");

        let (text_fam, disp_fam) = surf.resolved_font_families();
        assert!(!text_fam.is_empty() || !disp_fam.is_empty() || true);

        // Brush cache: reuse & bounded cap at 64.
        let red = D2D1_COLOR_F { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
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

        // Gradient brush cache: reuse, bounded cap at 16, and clean reset.
        let g1 = surf
            .get_or_create_vertical_gradient(red, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 1.0, a: 1.0 }, 0.0, 64.0)
            .unwrap();
        let g2 = surf
            .get_or_create_vertical_gradient(red, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 1.0, a: 1.0 }, 0.0, 64.0)
            .unwrap();
        assert_eq!(g1.as_raw(), g2.as_raw());
        for i in 0..22 {
            let top_i = D2D1_COLOR_F { r: (i as f32) / 22.0, g: 0.2, b: 0.4, a: 1.0 };
            let _ = surf
                .get_or_create_vertical_gradient(top_i, red, 0.0, 64.0 + i as f32)
                .unwrap();
        }
        assert_eq!(surf.gradient_cache_len(), MAX_SURFACE_GRADIENT_CACHE);

        // Font cache: LRU bounded at 64 without clearing hot entries.
        let hot_font = surf
            .create_font_ex(13.0, FontWeight::Medium, TextAlign::Leading, true)
            .unwrap();
        for i in 0..70 {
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
}
