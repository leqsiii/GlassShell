#![allow(non_snake_case)]

use glass_core::config::LogLevel;
use glass_core::logging::log_once;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::Mutex;
use windows::core::{
    implement, interface, IUnknown, IUnknown_Vtbl, Interface, Result, GUID, HRESULT, HSTRING,
    PCWSTR,
};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{
    IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl,
};
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::{BOOL, E_FAIL, E_INVALIDARG, HWND};
use windows::Win32::Graphics::Direct2D::Common::D2D1_BORDER_MODE_HARD;
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1ColorMatrix, CLSID_D2D1GaussianBlur, D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWINDOWATTRIBUTE,
};
use windows::Win32::System::WinRT::Composition::{ICompositorDesktopInterop, ICompositorInterop};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBackdropBrush, CompositionEffectBrush, CompositionEffectFactory,
    CompositionEffectSourceParameter, CompositionGeometricClip,
    CompositionRoundedRectangleGeometry, CompositionStretch, CompositionSurfaceBrush, Compositor,
    ContainerVisual, ICompositionSurface, SpriteVisual,
};

const GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT: u32 = 1;
/// `D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED` (not exported by `windows 0.58`).
const COLORMATRIX_ALPHA_PREMULTIPLIED: u32 = 1;

#[interface("2FC57384-A068-44D7-A331-30982FCF7177")]
unsafe trait IGraphicsEffectD2D1Interop: IUnknown {
    fn GetEffectId(&self, id: *mut GUID) -> HRESULT;
    fn GetNamedPropertyMapping(&self, name: PCWSTR, index: *mut u32, mapping: *mut u32) -> HRESULT;
    fn GetPropertyCount(&self, count: *mut u32) -> HRESULT;
    fn GetProperty(&self, index: u32, value: *mut *mut c_void) -> HRESULT;
    fn GetSource(&self, index: u32, source: *mut *mut c_void) -> HRESULT;
    fn GetSourceCount(&self, count: *mut u32) -> HRESULT;
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct GaussianBlurEffect {
    name: Mutex<HSTRING>,
    blur_amount: f32,
    source: CompositionEffectSourceParameter,
}

impl GaussianBlurEffect {
    fn new(blur_amount: f32) -> Result<Self> {
        let source = CompositionEffectSourceParameter::Create(&HSTRING::from("backdrop"))?;
        Ok(Self {
            name: Mutex::new(HSTRING::from("GlassBlur")),
            blur_amount: if blur_amount.is_finite() {
                blur_amount.clamp(0.0, 100.0)
            } else {
                0.0
            },
            source,
        })
    }
}

impl IGraphicsEffectSource_Impl for GaussianBlurEffect_Impl {}

impl IGraphicsEffect_Impl for GaussianBlurEffect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let guard = self.name.lock().unwrap_or_else(|e| e.into_inner());
            Ok(guard.clone())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }

    fn SetName(&self, name: &HSTRING) -> Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut guard = self.name.lock().unwrap_or_else(|e| e.into_inner());
            *guard = name.clone();
            Ok(())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }
}

#[allow(non_snake_case)]
impl IGraphicsEffectD2D1Interop_Impl for GaussianBlurEffect_Impl {
    unsafe fn GetEffectId(&self, id: *mut GUID) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if id.is_null() {
                return E_INVALIDARG;
            }
            *id = CLSID_D2D1GaussianBlur;
            HRESULT(0)
        }))
        .unwrap_or(E_FAIL)
    }

    unsafe fn GetNamedPropertyMapping(
        &self,
        name: PCWSTR,
        index: *mut u32,
        mapping: *mut u32,
    ) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if name.is_null() || index.is_null() || mapping.is_null() {
                return E_INVALIDARG;
            }
            let Ok(name_str) = name.to_string() else {
                return E_INVALIDARG;
            };
            match name_str.as_str() {
                "BlurAmount" => {
                    *index = 0;
                    *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
                    HRESULT(0)
                }
                "Optimization" => {
                    *index = 1;
                    *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
                    HRESULT(0)
                }
                "BorderMode" => {
                    *index = 2;
                    *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
                    HRESULT(0)
                }
                _ => E_INVALIDARG,
            }
        }))
        .unwrap_or(E_FAIL)
    }

    unsafe fn GetPropertyCount(&self, count: *mut u32) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if count.is_null() {
                return E_INVALIDARG;
            }
            *count = 3;
            HRESULT(0)
        }))
        .unwrap_or(E_FAIL)
    }

    unsafe fn GetProperty(&self, index: u32, value: *mut *mut c_void) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if value.is_null() {
                return E_INVALIDARG;
            }
            *value = std::ptr::null_mut();
            let prop_res: Result<windows::core::IInspectable> = match index {
                0 => PropertyValue::CreateSingle(self.blur_amount),
                1 => PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32),
                2 => PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD.0 as u32),
                _ => return E_INVALIDARG,
            };
            match prop_res.and_then(|insp| insp.cast::<IPropertyValue>()) {
                Ok(pv) => {
                    *value = pv.into_raw();
                    HRESULT(0)
                }
                Err(e) => e.code(),
            }
        }))
        .unwrap_or(E_FAIL)
    }

    unsafe fn GetSource(&self, index: u32, source: *mut *mut c_void) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if source.is_null() {
                return E_INVALIDARG;
            }
            *source = std::ptr::null_mut();
            if index != 0 {
                return E_INVALIDARG;
            }
            match self.source.cast::<IGraphicsEffectSource>() {
                Ok(src) => {
                    *source = src.into_raw();
                    HRESULT(0)
                }
                Err(e) => e.code(),
            }
        }))
        .unwrap_or(E_FAIL)
    }

    unsafe fn GetSourceCount(&self, count: *mut u32) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if count.is_null() {
                return E_INVALIDARG;
            }
            *count = 1;
            HRESULT(0)
        }))
        .unwrap_or(E_FAIL)
    }
}

fn vibrance_for(dark: bool) -> f32 {
    if dark {
        1.0
    } else {
        glass_core::design::LIGHT_VIBRANCE
    }
}

/// Row-major D2D 5x4 matrix (row = input channel) scaling saturation around Rec. 709 luma.
fn saturation_matrix(s: f32) -> [f32; 20] {
    let (r, g, b) = (0.2126 * (1.0 - s), 0.7152 * (1.0 - s), 0.0722 * (1.0 - s));
    #[rustfmt::skip]
    let m = [
        r + s, r,     r,     0.0,
        g,     g + s, g,     0.0,
        b,     b,     b + s, 0.0,
        0.0,   0.0,   0.0,   1.0,
        0.0,   0.0,   0.0,   0.0,
    ];
    m
}

/// Vibrance stage: saturates the output of the blur it wraps.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct SaturateEffect {
    name: Mutex<HSTRING>,
    saturation: f32,
    source: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for SaturateEffect_Impl {}

impl IGraphicsEffect_Impl for SaturateEffect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let guard = self.name.lock().unwrap_or_else(|e| e.into_inner());
            Ok(guard.clone())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }

    fn SetName(&self, name: &HSTRING) -> Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut guard = self.name.lock().unwrap_or_else(|e| e.into_inner());
            *guard = name.clone();
            Ok(())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }
}

#[allow(non_snake_case)]
impl IGraphicsEffectD2D1Interop_Impl for SaturateEffect_Impl {
    unsafe fn GetEffectId(&self, id: *mut GUID) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if id.is_null() {
                return E_INVALIDARG;
            }
            *id = CLSID_D2D1ColorMatrix;
            HRESULT(0)
        }))
        .unwrap_or(E_FAIL)
    }

    unsafe fn GetNamedPropertyMapping(
        &self,
        name: PCWSTR,
        index: *mut u32,
        mapping: *mut u32,
    ) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if name.is_null() || index.is_null() || mapping.is_null() {
                return E_INVALIDARG;
            }
            let Ok(name_str) = name.to_string() else {
                return E_INVALIDARG;
            };
            *index = match name_str.as_str() {
                "ColorMatrix" => 0,
                "AlphaMode" => 1,
                "ClampOutput" => 2,
                _ => return E_INVALIDARG,
            };
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
            HRESULT(0)
        }))
        .unwrap_or(E_FAIL)
    }

    unsafe fn GetPropertyCount(&self, count: *mut u32) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if count.is_null() {
                return E_INVALIDARG;
            }
            *count = 3;
            HRESULT(0)
        }))
        .unwrap_or(E_FAIL)
    }

    unsafe fn GetProperty(&self, index: u32, value: *mut *mut c_void) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if value.is_null() {
                return E_INVALIDARG;
            }
            *value = std::ptr::null_mut();
            let prop_res: Result<windows::core::IInspectable> = match index {
                0 => PropertyValue::CreateSingleArray(&saturation_matrix(self.saturation)),
                1 => PropertyValue::CreateUInt32(COLORMATRIX_ALPHA_PREMULTIPLIED),
                2 => PropertyValue::CreateBoolean(true),
                _ => return E_INVALIDARG,
            };
            match prop_res.and_then(|insp| insp.cast::<IPropertyValue>()) {
                Ok(pv) => {
                    *value = pv.into_raw();
                    HRESULT(0)
                }
                Err(e) => e.code(),
            }
        }))
        .unwrap_or(E_FAIL)
    }

    unsafe fn GetSource(&self, index: u32, source: *mut *mut c_void) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if source.is_null() {
                return E_INVALIDARG;
            }
            *source = std::ptr::null_mut();
            if index != 0 {
                return E_INVALIDARG;
            }
            *source = self.source.clone().into_raw();
            HRESULT(0)
        }))
        .unwrap_or(E_FAIL)
    }

    unsafe fn GetSourceCount(&self, count: *mut u32) -> HRESULT {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if count.is_null() {
                return E_INVALIDARG;
            }
            *count = 1;
            HRESULT(0)
        }))
        .unwrap_or(E_FAIL)
    }
}

struct HostVisualEntry {
    target: DesktopWindowTarget,
    root: ContainerVisual,
    host_backdrop_enabled: bool,
    owners: usize,
}

struct CompRuntime {
    _dq_controller: Option<DispatcherQueueController>,
    compositor: Compositor,
    /// Keyed by (blur sigma, saturation), both in tenths / hundredths.
    effect_factories: HashMap<(u32, u32), CompositionEffectFactory>,
    hwnd_hosts: HashMap<isize, HostVisualEntry>,
}

thread_local! {
    // `ManuallyDrop`: see `SHARED_GFX`; `shutdown_composition_blur` is the only teardown.
    static COMP_RUNTIME: ManuallyDrop<RefCell<Option<CompRuntime>>> =
        const { ManuallyDrop::new(RefCell::new(None)) };
}

/// Logs a failed call that changes what the user sees (once per distinct message).
fn note<T>(what: &str, res: Result<T>) {
    if let Err(e) = res {
        log_once(LogLevel::Warn, "blur", &format!("{what} failed: {e}"));
    }
}

fn ensure_comp_runtime_locked(slot: &mut Option<CompRuntime>) -> Result<&mut CompRuntime> {
    if slot.is_none() {
        let dq_controller = unsafe {
            let opts = DispatcherQueueOptions {
                dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            };
            // On Windows 10/11 a thread may already have a DispatcherQueue; fall back cleanly.
            CreateDispatcherQueueController(opts).ok()
        };
        let compositor = Compositor::new()?;
        *slot = Some(CompRuntime {
            _dq_controller: dq_controller,
            compositor,
            effect_factories: HashMap::new(),
            hwnd_hosts: HashMap::new(),
        });
    }
    slot.as_mut()
        .ok_or_else(|| windows::core::Error::from(E_FAIL))
}

fn enable_dwm_host_backdrop(hwnd: HWND) -> Result<()> {
    const DWMWA_USE_HOSTBACKDROPBRUSH: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(17);
    let enable_host_backdrop = BOOL(1);
    // SAFETY: `hwnd` is a valid caller-owned window handle; `MARGINS` and `BOOL` are valid stack values.
    unsafe {
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        note(
            "enable_dwm_host_backdrop: DwmExtendFrameIntoClientArea",
            DwmExtendFrameIntoClientArea(hwnd, &margins),
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            &enable_host_backdrop as *const _ as *const _,
            std::mem::size_of::<BOOL>() as u32,
        )?;
    }
    Ok(())
}

/// Whether a fade step is worth a call into the compositor. The ends of a fade always are.
fn opacity_needs_update(applied: f32, next: f32, threshold: f32) -> bool {
    let at_end = next <= 0.0 || next >= 1.0;
    applied != next && (at_end || (applied - next).abs() >= threshold)
}

fn blur_sigma_cache_key(blur_sigma: f32) -> u32 {
    let clamped = if blur_sigma.is_finite() {
        blur_sigma.clamp(0.0, 100.0)
    } else {
        0.0
    };
    (clamped * 10.0).round() as u32
}

fn acquire_compositor_and_factory(
    blur_sigma: f32,
    saturation: f32,
) -> Result<(Compositor, CompositionEffectFactory)> {
    let clamped_sigma = if blur_sigma.is_finite() {
        blur_sigma.clamp(0.0, 100.0)
    } else {
        0.0
    };
    let saturation = if saturation.is_finite() {
        saturation.clamp(0.0, 3.0)
    } else {
        1.0
    };
    let key = (
        blur_sigma_cache_key(clamped_sigma),
        (saturation * 100.0).round() as u32,
    );
    COMP_RUNTIME.with(|cell| {
        let mut slot = cell
            .try_borrow_mut()
            .map_err(|_| windows::core::Error::from(E_FAIL))?;
        let rt = ensure_comp_runtime_locked(&mut slot)?;
        if let Some(factory) = rt.effect_factories.get(&key) {
            return Ok((rt.compositor.clone(), factory.clone()));
        }
        let effect_impl = GaussianBlurEffect::new(clamped_sigma)?;
        let mut effect: IGraphicsEffect = effect_impl.into();
        if key.1 != 100 {
            effect = SaturateEffect {
                name: Mutex::new(HSTRING::from("GlassVibrance")),
                saturation,
                source: effect.cast()?,
            }
            .into();
        }
        let factory = rt.compositor.CreateEffectFactory(&effect)?;
        rt.effect_factories.insert(key, factory.clone());
        Ok((rt.compositor.clone(), factory))
    })
}

fn acquire_hwnd_host(hwnd: HWND, host_backdrop: bool) -> Result<(Compositor, ContainerVisual)> {
    let key = hwnd.0 as isize;
    if key == 0 {
        return Err(windows::core::Error::from(E_INVALIDARG));
    }
    COMP_RUNTIME.with(|cell| {
        let mut slot = cell
            .try_borrow_mut()
            .map_err(|_| windows::core::Error::from(E_FAIL))?;
        let rt = ensure_comp_runtime_locked(&mut slot)?;
        if let Some(entry) = rt.hwnd_hosts.get_mut(&key) {
            if host_backdrop && !entry.host_backdrop_enabled {
                enable_dwm_host_backdrop(hwnd)?;
                entry.host_backdrop_enabled = true;
            }
            entry.owners = entry.owners.saturating_add(1);
            return Ok((rt.compositor.clone(), entry.root.clone()));
        }
        if host_backdrop {
            enable_dwm_host_backdrop(hwnd)?;
        }
        let interop: ICompositorDesktopInterop = rt.compositor.cast()?;
        // SAFETY: `hwnd` is a valid top-level UI-thread window with `WS_EX_NOREDIRECTIONBITMAP`.
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, false)? };
        let root = rt.compositor.CreateContainerVisual()?;
        note(
            "acquire_hwnd_host: root.SetRelativeSizeAdjustment",
            root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 }),
        );
        target.SetRoot(&root)?;
        let root_clone = root.clone();
        rt.hwnd_hosts.insert(
            key,
            HostVisualEntry {
                target,
                root,
                host_backdrop_enabled: host_backdrop,
                owners: 1,
            },
        );
        Ok((rt.compositor.clone(), root_clone))
    })
}

fn release_hwnd_host(hwnd: HWND) {
    let key = hwnd.0 as isize;
    COMP_RUNTIME.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut() {
            if let Some(rt) = slot.as_mut() {
                let remove = match rt.hwnd_hosts.get_mut(&key) {
                    Some(entry) => {
                        entry.owners = entry.owners.saturating_sub(1);
                        entry.owners == 0
                    }
                    None => false,
                };
                if remove {
                    if let Some(entry) = rt.hwnd_hosts.remove(&key) {
                        let _ = entry.target.SetRoot(None);
                        let _ = entry.root.Close();
                        let _ = entry.target.Close();
                    }
                }
            }
        }
    });
}

/// Hosts a DXGI composition swapchain inside the same `Windows.UI.Composition` `ContainerVisual`
/// as [`RoundedBlurBackdrop`] so Windows 11 `HostBackdropBrush` never collides with a second
/// `IDCompositionTarget` on the same `HWND`.
pub(crate) struct WinRtSwapChainVisual {
    hwnd: HWND,
    root: ContainerVisual,
    visual: SpriteVisual,
    surface_brush: CompositionSurfaceBrush,
    comp_surface: RefCell<ICompositionSurface>,
}

impl WinRtSwapChainVisual {
    /// Shows another swap chain, together with its size.
    pub(crate) fn set_swap_chain(
        &self,
        swap_chain: &windows::core::IUnknown,
        width: u32,
        height: u32,
    ) -> Result<()> {
        let interop: ICompositorInterop = self.visual.Compositor()?.cast()?;
        // SAFETY: `swap_chain` is a live swap chain made with `CreateSwapChainForComposition`.
        let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(swap_chain)? };
        self.surface_brush.SetSurface(&surface)?;
        self.set_size(width, height);
        self.comp_surface.replace(surface);
        Ok(())
    }

    pub(crate) fn attach(
        hwnd: HWND,
        swap_chain: &windows::core::IUnknown,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let (compositor, root) = acquire_hwnd_host(hwnd, false)?;
        Self::attach_to_container(hwnd, compositor, root, swap_chain, width, height)
    }

    pub(crate) fn attach_to_container(
        hwnd: HWND,
        compositor: Compositor,
        parent: ContainerVisual,
        swap_chain: &windows::core::IUnknown,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let res: Result<Self> = (|| {
            let interop: ICompositorInterop = compositor.cast()?;
            // SAFETY: `swap_chain` is a valid `IDXGISwapChain1` created with `CreateSwapChainForComposition`.
            let comp_surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(swap_chain)? };
            let surface_brush = compositor.CreateSurfaceBrushWithSurface(&comp_surface)?;
            note(
                "attach_to_container: surface_brush.SetStretch",
                surface_brush.SetStretch(CompositionStretch::Fill),
            );
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetBrush(&surface_brush)?;
            visual.SetSize(Vector2 {
                X: width.max(1) as f32,
                Y: height.max(1) as f32,
            })?;
            parent.Children()?.InsertAtTop(&visual)?;
            Ok(Self {
                hwnd,
                root: parent,
                visual,
                surface_brush,
                comp_surface: RefCell::new(comp_surface),
            })
        })();
        if res.is_err() {
            release_hwnd_host(hwnd);
        }
        res
    }

    pub(crate) fn set_size(&self, width: u32, height: u32) {
        note(
            "set_size: visual.SetSize",
            self.visual.SetSize(Vector2 {
                X: width.max(1) as f32,
                Y: height.max(1) as f32,
            }),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn set_transform_and_opacity(
        &self,
        scale_x: f32,
        scale_y: f32,
        center_x_px: f32,
        center_y_px: f32,
        offset_x_px: f32,
        offset_y_px: f32,
        opacity: f32,
    ) -> Result<()> {
        self.visual.SetCenterPoint(Vector3 {
            X: center_x_px,
            Y: center_y_px,
            Z: 0.0,
        })?;
        self.visual.SetScale(Vector3 {
            X: scale_x,
            Y: scale_y,
            Z: 1.0,
        })?;
        self.visual.SetOffset(Vector3 {
            X: offset_x_px,
            Y: offset_y_px,
            Z: 0.0,
        })?;
        self.visual.SetOpacity(opacity)?;
        Ok(())
    }

    pub(crate) fn reset_transform_and_opacity(&self) {
        note(
            "reset_transform_and_opacity: visual.SetCenterPoint",
            self.visual.SetCenterPoint(Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            }),
        );
        note(
            "reset_transform_and_opacity: visual.SetScale",
            self.visual.SetScale(Vector3 {
                X: 1.0,
                Y: 1.0,
                Z: 1.0,
            }),
        );
        note(
            "reset_transform_and_opacity: visual.SetOffset",
            self.visual.SetOffset(Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            }),
        );
        note(
            "reset_transform_and_opacity: visual.SetOpacity",
            self.visual.SetOpacity(1.0),
        );
    }
}

impl Drop for WinRtSwapChainVisual {
    fn drop(&mut self) {
        if let Ok(children) = self.root.Children() {
            let _ = children.Remove(&self.visual);
        }
        let _ = self.visual.SetBrush(None);
        let _ = self.surface_brush.SetSurface(None);
        let _ = self.surface_brush.Close();
        let _ = self.visual.Close();
        release_hwnd_host(self.hwnd);
    }
}

/// Atomic per-card DirectComposition visual group hosting a card's Gaussian blur visual strictly
/// behind its DXGI swapchain content visual inside one shared `ContainerVisual`.
///
/// Animating `set_transform_and_opacity` moves, scales, and fades both the backdrop blur and the
/// painted content atomically in the exact same compositor commit with zero relative frame lag.
pub struct CompositionCardLayer {
    hwnd: HWND,
    host_root: ContainerVisual,
    container: ContainerVisual,
    blur_visual: SpriteVisual,
    blur_geom: CompositionRoundedRectangleGeometry,
    blur_clip: CompositionGeometricClip,
    blur_brush: CompositionEffectBrush,
    blur_sigma: f32,
    saturation: f32,
    host_backdrop: CompositionBackdropBrush,
    w_px: f32,
    h_px: f32,
    blur_inset_x_px: f32,
    blur_inset_y_px: f32,
    blur_w_px: f32,
    blur_h_px: f32,
    r_px: f32,
    blur_enabled: bool,
    visible: bool,
    last_x: f32,
    last_y: f32,
    last_scale: f32,
    last_opacity: f32,
    has_state: bool,
}

impl CompositionCardLayer {
    /// Creates an initially hidden atomic card container on `hwnd` and attaches `swap_chain`
    /// strictly on top of the Gaussian blur backdrop inside the same `ContainerVisual`.
    pub(crate) fn create_with_swap_chain(
        hwnd: HWND,
        swap_chain: &windows::core::IUnknown,
        width_px: u32,
        height_px: u32,
        blur_sigma: f32,
    ) -> Result<(Self, WinRtSwapChainVisual)> {
        let (_, factory) = acquire_compositor_and_factory(blur_sigma, 1.0)?;
        // One host reference for this card container + one host reference for the swapchain visual.
        let (compositor, host_root) = acquire_hwnd_host(hwnd, true)?;
        if acquire_hwnd_host(hwnd, true).is_err() {
            release_hwnd_host(hwnd);
            return Err(windows::core::Error::from(E_FAIL));
        }

        let res: Result<(Self, WinRtSwapChainVisual)> = (|| {
            let container = compositor.CreateContainerVisual()?;
            container.SetIsVisible(false)?;
            let w = width_px.max(1) as f32;
            let h = height_px.max(1) as f32;
            container.SetSize(Vector2 { X: w, Y: h })?;
            container.SetCenterPoint(Vector3 {
                X: w * 0.5,
                Y: h * 0.5,
                Z: 0.0,
            })?;

            let blur_brush = factory.CreateBrush()?;
            let host_backdrop = compositor.CreateHostBackdropBrush()?;
            blur_brush.SetSourceParameter(&HSTRING::from("backdrop"), &host_backdrop)?;

            let blur_visual = compositor.CreateSpriteVisual()?;
            blur_visual.SetBrush(&blur_brush)?;
            blur_visual.SetSize(Vector2 { X: w, Y: h })?;
            let blur_geom = compositor.CreateRoundedRectangleGeometry()?;
            blur_geom.SetSize(Vector2 { X: w, Y: h })?;
            let blur_clip = compositor.CreateGeometricClipWithGeometry(&blur_geom)?;
            blur_visual.SetClip(&blur_clip)?;
            blur_visual.SetIsVisible(false)?;

            // Hard z-order invariant: blur backdrop is ALWAYS strictly behind card content.
            container.Children()?.InsertAtBottom(&blur_visual)?;
            let content_vis = WinRtSwapChainVisual::attach_to_container(
                hwnd,
                compositor.clone(),
                container.clone(),
                swap_chain,
                width_px,
                height_px,
            )?;
            host_root.Children()?.InsertAtTop(&container)?;

            Ok((
                Self {
                    hwnd,
                    host_root: host_root.clone(),
                    container,
                    blur_visual,
                    blur_geom,
                    blur_clip,
                    blur_brush,
                    blur_sigma,
                    saturation: 1.0,
                    host_backdrop,
                    w_px: w,
                    h_px: h,
                    blur_inset_x_px: 0.0,
                    blur_inset_y_px: 0.0,
                    blur_w_px: w,
                    blur_h_px: h,
                    r_px: 0.0,
                    blur_enabled: false,
                    visible: false,
                    last_x: 0.0,
                    last_y: 0.0,
                    last_scale: 1.0,
                    last_opacity: 0.0,
                    has_state: false,
                },
                content_vis,
            ))
        })();
        if res.is_err() {
            release_hwnd_host(hwnd);
        }
        res
    }

    /// Card counterpart of [`RoundedBlurBackdrop::set_dark`].
    pub fn set_dark(&mut self, dark: bool) {
        let saturation = vibrance_for(dark);
        if (saturation - self.saturation).abs() < 0.005 {
            return;
        }
        self.saturation = saturation;
        let res = (|| -> Result<()> {
            let (_, factory) = acquire_compositor_and_factory(self.blur_sigma, saturation)?;
            let brush = factory.CreateBrush()?;
            brush.SetSourceParameter(&HSTRING::from("backdrop"), &self.host_backdrop)?;
            self.blur_visual.SetBrush(&brush)?;
            note("card set_dark: old brush Close", self.blur_brush.Close());
            self.blur_brush = brush;
            Ok(())
        })();
        note("card set_dark", res);
    }

    /// Updates card geometry and backdrop blur visibility strictly behind the content visual.
    pub fn set_card_geometry(&mut self, w_px: f32, h_px: f32, radius_px: f32, blur_enabled: bool) {
        self.set_card_geometry_with_inset(
            w_px,
            h_px,
            0.0,
            0.0,
            w_px,
            h_px,
            radius_px,
            blur_enabled,
        );
    }

    /// Updates card container size (`surf_w_px × surf_h_px`, which may include transparent shadow
    /// padding) while positioning and sizing the Gaussian backdrop blur strictly to the visible
    /// card bounds `(inset_x_px, inset_y_px, card_w_px, card_h_px)` so blur never bleeds outside
    /// the card's specular rim.
    #[allow(clippy::too_many_arguments)]
    pub fn set_card_geometry_with_inset(
        &mut self,
        surf_w_px: f32,
        surf_h_px: f32,
        inset_x_px: f32,
        inset_y_px: f32,
        card_w_px: f32,
        card_h_px: f32,
        radius_px: f32,
        blur_enabled: bool,
    ) {
        let w = if surf_w_px.is_finite() {
            surf_w_px.max(1.0)
        } else {
            1.0
        };
        let h = if surf_h_px.is_finite() {
            surf_h_px.max(1.0)
        } else {
            1.0
        };
        let ix = if inset_x_px.is_finite() {
            inset_x_px.max(0.0)
        } else {
            0.0
        };
        let iy = if inset_y_px.is_finite() {
            inset_y_px.max(0.0)
        } else {
            0.0
        };
        let bw = if card_w_px.is_finite() {
            card_w_px.max(1.0)
        } else {
            w
        };
        let bh = if card_h_px.is_finite() {
            card_h_px.max(1.0)
        } else {
            h
        };
        let r = if radius_px.is_finite() {
            radius_px.clamp(0.0, (bw.min(bh) * 0.5).max(0.0))
        } else {
            0.0
        };
        let sz_changed =
            !self.has_state || (w - self.w_px).abs() >= 0.05 || (h - self.h_px).abs() >= 0.05;
        let blur_rect_changed = !self.has_state
            || (ix - self.blur_inset_x_px).abs() >= 0.05
            || (iy - self.blur_inset_y_px).abs() >= 0.05
            || (bw - self.blur_w_px).abs() >= 0.05
            || (bh - self.blur_h_px).abs() >= 0.05;
        let rad_changed = !self.has_state || (r - self.r_px).abs() >= 0.05;
        let blur_changed = !self.has_state || self.blur_enabled != blur_enabled;
        if !sz_changed && !blur_rect_changed && !rad_changed && !blur_changed {
            return;
        }
        self.w_px = w;
        self.h_px = h;
        self.blur_inset_x_px = ix;
        self.blur_inset_y_px = iy;
        self.blur_w_px = bw;
        self.blur_h_px = bh;
        self.r_px = r;
        self.blur_enabled = blur_enabled;
        if sz_changed {
            let sz = Vector2 { X: w, Y: h };
            note(
                "set_card_geometry_with_inset: container.SetSize",
                self.container.SetSize(sz),
            );
            note(
                "set_card_geometry_with_inset: container.SetCenterPoint",
                self.container.SetCenterPoint(Vector3 {
                    X: w * 0.5,
                    Y: h * 0.5,
                    Z: 0.0,
                }),
            );
        }
        if blur_rect_changed {
            let bsz = Vector2 { X: bw, Y: bh };
            note(
                "set_card_geometry_with_inset: blur_visual.SetOffset",
                self.blur_visual.SetOffset(Vector3 {
                    X: ix,
                    Y: iy,
                    Z: 0.0,
                }),
            );
            note(
                "set_card_geometry_with_inset: blur_visual.SetSize",
                self.blur_visual.SetSize(bsz),
            );
            note(
                "set_card_geometry_with_inset: blur_geom.SetSize",
                self.blur_geom.SetSize(bsz),
            );
        }
        if rad_changed {
            note(
                "set_card_geometry_with_inset: blur_geom.SetCornerRadius",
                self.blur_geom.SetCornerRadius(Vector2 { X: r, Y: r }),
            );
        }
        if blur_changed {
            note(
                "set_card_geometry_with_inset: blur_visual.SetIsVisible",
                self.blur_visual.SetIsVisible(self.visible && blur_enabled),
            );
        }
    }

    /// Atomically updates position, center-anchored scale, opacity, and visibility of BOTH
    /// backdrop blur and painted content in one composition container update.
    pub fn set_transform_and_opacity(
        &mut self,
        offset_x_px: f32,
        offset_y_px: f32,
        scale: f32,
        opacity: f32,
        visible: bool,
    ) {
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
        let sc = if scale.is_finite() {
            scale.clamp(0.5, 1.25)
        } else {
            1.0
        };
        let op = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let eff_vis = visible && op > 0.01;
        let eff_op = if eff_vis { op } else { 0.0 };
        let first_state = !self.has_state;
        let pos_changed =
            first_state || (ox - self.last_x).abs() >= 0.05 || (oy - self.last_y).abs() >= 0.05;
        let sc_changed = first_state || (sc - self.last_scale).abs() >= 0.0004;
        let op_changed = first_state || opacity_needs_update(self.last_opacity, eff_op, 0.003);
        let vis_changed = first_state || self.visible != eff_vis;
        if !pos_changed && !sc_changed && !op_changed && !vis_changed {
            return;
        }
        self.has_state = true;
        // Only what reaches the visual, see `RoundedBlurBackdrop::update_pill_opacity`.
        if pos_changed {
            self.last_x = ox;
            self.last_y = oy;
        }
        if sc_changed {
            self.last_scale = sc;
        }
        if op_changed {
            self.last_opacity = eff_op;
        }
        self.visible = eff_vis;

        if sc_changed || first_state {
            note(
                "set_transform_and_opacity: container.SetCenterPoint",
                self.container.SetCenterPoint(Vector3 {
                    X: self.w_px * 0.5,
                    Y: self.h_px * 0.5,
                    Z: 0.0,
                }),
            );
            note(
                "set_transform_and_opacity: container.SetScale",
                self.container.SetScale(Vector3 {
                    X: sc,
                    Y: sc,
                    Z: 1.0,
                }),
            );
        }
        if pos_changed {
            note(
                "set_transform_and_opacity: container.SetOffset",
                self.container.SetOffset(Vector3 {
                    X: ox,
                    Y: oy,
                    Z: 0.0,
                }),
            );
        }
        if op_changed {
            note(
                "set_transform_and_opacity: container.SetOpacity",
                self.container.SetOpacity(eff_op),
            );
        }
        if vis_changed {
            note(
                "set_transform_and_opacity: container.SetIsVisible",
                self.container.SetIsVisible(eff_vis),
            );
            note(
                "set_transform_and_opacity: blur_visual.SetIsVisible",
                self.blur_visual.SetIsVisible(eff_vis && self.blur_enabled),
            );
        }
    }

    pub fn hide(&mut self) {
        self.set_transform_and_opacity(self.last_x, self.last_y, 1.0, 0.0, false);
    }
}

impl Drop for CompositionCardLayer {
    fn drop(&mut self) {
        let _ = self.container.SetIsVisible(false);
        let _ = self.blur_visual.SetIsVisible(false);
        if let Ok(children) = self.container.Children() {
            let _ = children.Remove(&self.blur_visual);
        }
        if let Ok(root_children) = self.host_root.Children() {
            let _ = root_children.Remove(&self.container);
        }
        let _ = self.blur_visual.SetClip(None);
        let _ = self.blur_visual.SetBrush(None);
        let _ = self.blur_clip.SetGeometry(None);
        let _ = self.blur_brush.Close();
        let _ = self.host_backdrop.Close();
        let _ = self.blur_clip.Close();
        let _ = self.blur_geom.Close();
        let _ = self.blur_visual.Close();
        let _ = self.container.Close();
        release_hwnd_host(self.hwnd);
    }
}

/// Releases the thread-local WinRT `Compositor`, cached effect factories, and `DispatcherQueueController`
/// before `OleUninitialize`.
pub fn shutdown_composition_blur() {
    COMP_RUNTIME.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut() {
            if let Some(mut rt) = slot.take() {
                for (_, entry) in rt.hwnd_hosts.drain() {
                    let _ = entry.target.SetRoot(None);
                    let _ = entry.root.Close();
                    let _ = entry.target.Close();
                }
                for (_, factory) in rt.effect_factories.drain() {
                    let _ = factory.Close();
                }
                let _ = rt.compositor.Close();
            }
        }
    });
}

/// Hardware-composited Windows 11 `Windows.UI.Composition` Gaussian blur backdrop clipped to
/// an arbitrary-radius `CompositionRoundedRectangleGeometry` (`SetClip`).
pub struct RoundedBlurBackdrop {
    hwnd: HWND,
    root: ContainerVisual,
    visual: SpriteVisual,
    geom: CompositionRoundedRectangleGeometry,
    clip: CompositionGeometricClip,
    brush: CompositionEffectBrush,
    blur_sigma: f32,
    saturation: f32,
    host_backdrop: CompositionBackdropBrush,
    visible: bool,
    opacity: f32,
    desired_opacity: f32,
    has_rect: bool,
    last_rect: (f32, f32, f32, f32, f32),
}

/// Window class of `hwnd`, so a log line says which surface asked for blur.
pub(crate) fn window_label(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    // SAFETY: read-only class name query into a stack buffer.
    let len = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd, &mut buf) };
    let len = usize::try_from(len).unwrap_or(0).min(buf.len());
    String::from_utf16_lossy(buf.get(..len).unwrap_or_default())
}

impl RoundedBlurBackdrop {
    /// Every caller's WinRT blur goes through here, so the outcome is logged here.
    pub fn new(hwnd: HWND, blur_sigma: f32) -> Result<Self> {
        let res = Self::create(hwnd, blur_sigma);
        let window = window_label(hwnd);
        match &res {
            Ok(_) => log_once(
                LogLevel::Info,
                "blur",
                &format!("WinRT host backdrop ok: window={window} sigma={blur_sigma}"),
            ),
            Err(e) => log_once(
                LogLevel::Warn,
                "blur",
                &format!("WinRT host backdrop FAILED, caller falls back: window={window} {e}"),
            ),
        };
        res
    }

    fn create(hwnd: HWND, blur_sigma: f32) -> Result<Self> {
        let (_, factory) = acquire_compositor_and_factory(blur_sigma, 1.0)?;
        let (compositor, root) = acquire_hwnd_host(hwnd, true)?;

        let res: Result<Self> = (|| {
            let brush = factory.CreateBrush()?;
            let host_backdrop = compositor.CreateHostBackdropBrush()?;
            brush.SetSourceParameter(&HSTRING::from("backdrop"), &host_backdrop)?;

            let visual = compositor.CreateSpriteVisual()?;
            visual.SetBrush(&brush)?;
            let geom = compositor.CreateRoundedRectangleGeometry()?;
            let clip = compositor.CreateGeometricClipWithGeometry(&geom)?;
            visual.SetClip(&clip)?;
            visual.SetIsVisible(false)?;
            // Keep blur strictly behind any co-hosted GfxSurface swapchain visual on the same HWND.
            root.Children()?.InsertAtBottom(&visual)?;

            Ok(Self {
                hwnd,
                root: root.clone(),
                visual,
                geom,
                clip,
                brush,
                host_backdrop,
                blur_sigma,
                saturation: 1.0,
                visible: false,
                opacity: 1.0,
                desired_opacity: 1.0,
                has_rect: false,
                last_rect: (0.0, 0.0, 0.0, 0.0, 0.0),
            })
        })();
        if res.is_err() {
            release_hwnd_host(hwnd);
        }
        res
    }

    /// Matches the glass to its appearance: light glass gets vibrance, dark stays untouched.
    pub fn set_dark(&mut self, dark: bool) {
        self.set_vibrance(vibrance_for(dark));
    }

    /// [`Self::set_dark`] for windows (Settings, sheets, About): their fill is denser, so the
    /// backdrop is saturated harder, in the dark appearance too.
    pub fn set_window_dark(&mut self, dark: bool) {
        self.set_vibrance(if dark {
            glass_core::design::DARK_WINDOW_VIBRANCE
        } else {
            glass_core::design::LIGHT_WINDOW_VIBRANCE
        });
    }

    /// Rebuilds the blur brush with a new backdrop saturation; no-op when unchanged.
    /// On failure the previous brush stays on screen.
    fn set_vibrance(&mut self, saturation: f32) {
        if (saturation - self.saturation).abs() < 0.005 {
            return;
        }
        // Recorded up front so a failing device is not retried every frame.
        self.saturation = saturation;
        let res = (|| -> Result<()> {
            let (_, factory) = acquire_compositor_and_factory(self.blur_sigma, saturation)?;
            let brush = factory.CreateBrush()?;
            brush.SetSourceParameter(&HSTRING::from("backdrop"), &self.host_backdrop)?;
            self.visual.SetBrush(&brush)?;
            note("set_vibrance: old brush Close", self.brush.Close());
            self.brush = brush;
            Ok(())
        })();
        note("set_vibrance", res);
    }

    pub fn update_pill(&mut self, x_px: f32, y_px: f32, w_px: f32, h_px: f32, radius_px: f32) {
        let op = if self.desired_opacity > 0.02 {
            self.desired_opacity
        } else {
            1.0
        };
        self.desired_opacity = op;
        self.update_pill_opacity(x_px, y_px, w_px, h_px, radius_px, op);
    }

    /// Updates pill bounds and opacity together, strictly hiding the backdrop visual whenever
    /// `opacity <= 0.02` so a blank blurred pill can never linger before text renders or after fade-out.
    pub fn update_pill_opacity(
        &mut self,
        x_px: f32,
        y_px: f32,
        w_px: f32,
        h_px: f32,
        radius_px: f32,
        opacity: f32,
    ) {
        let clamped_op = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let w = w_px.max(1.0);
        let h = h_px.max(1.0);
        let r = radius_px.clamp(0.0, (w.min(h) * 0.5).max(0.0));
        let show = clamped_op > 0.02;
        self.desired_opacity = if show { clamped_op } else { 0.0 };
        let (lx, ly, lw, lh, lr) = self.last_rect;
        let offset_changed =
            !self.has_rect || (x_px - lx).abs() >= 0.05 || (y_px - ly).abs() >= 0.05;
        let size_changed = !self.has_rect || (w - lw).abs() >= 0.05 || (h - lh).abs() >= 0.05;
        let radius_changed = !self.has_rect || (r - lr).abs() >= 0.05;
        let target_op = if show { clamped_op } else { 0.0 };
        let op_changed = !self.has_rect || opacity_needs_update(self.opacity, target_op, 0.005);
        let vis_changed = !self.has_rect || self.visible != show;
        if !offset_changed && !size_changed && !radius_changed && !op_changed && !vis_changed {
            return;
        }
        self.has_rect = true;
        // Remember only what reaches the visual: steps below the threshold (a fade on a 360 Hz
        // screen) would otherwise add up to glass that never becomes fully opaque.
        if op_changed {
            self.opacity = target_op;
        }
        self.last_rect = (
            if offset_changed { x_px } else { lx },
            if offset_changed { y_px } else { ly },
            if size_changed { w } else { lw },
            if size_changed { h } else { lh },
            if radius_changed { r } else { lr },
        );
        self.visible = show;
        if offset_changed {
            note(
                "update_pill_opacity: visual.SetOffset",
                self.visual.SetOffset(Vector3 {
                    X: x_px,
                    Y: y_px,
                    Z: 0.0,
                }),
            );
        }
        if size_changed {
            let sz = Vector2 { X: w, Y: h };
            note(
                "update_pill_opacity: visual.SetSize",
                self.visual.SetSize(sz),
            );
            note("update_pill_opacity: geom.SetSize", self.geom.SetSize(sz));
        }
        if radius_changed {
            note(
                "update_pill_opacity: geom.SetCornerRadius",
                self.geom.SetCornerRadius(Vector2 { X: r, Y: r }),
            );
        }
        if op_changed {
            note(
                "update_pill_opacity: visual.SetOpacity",
                self.visual.SetOpacity(self.opacity),
            );
        }
        if vis_changed {
            note(
                "update_pill_opacity: visual.SetIsVisible",
                self.visual.SetIsVisible(show),
            );
        }
    }

    pub fn set_opacity(&mut self, opacity: f32) {
        let clamped = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let show = clamped > 0.02;
        let eff = if show { clamped } else { 0.0 };
        self.desired_opacity = eff;
        if (self.opacity - eff).abs() <= 0.005 && self.visible == show {
            return;
        }
        self.opacity = eff;
        if !show {
            self.visible = false;
        }
        note(
            "set_opacity: visual.SetOpacity",
            self.visual.SetOpacity(eff),
        );
        note(
            "set_opacity: visual.SetIsVisible",
            self.visual.SetIsVisible(self.visible && show),
        );
    }

    /// Scales the blur around its centre and fades it, in step with a dialog's content.
    pub fn set_presence(&mut self, scale: f32, opacity: f32) {
        let (_, _, w, h, _) = self.last_rect;
        note(
            "set_presence: visual.SetCenterPoint",
            self.visual.SetCenterPoint(Vector3 {
                X: w * 0.5,
                Y: h * 0.5,
                Z: 0.0,
            }),
        );
        note(
            "set_presence: visual.SetScale",
            self.visual.SetScale(Vector3 {
                X: scale,
                Y: scale,
                Z: 1.0,
            }),
        );
        self.set_visible(true);
        self.set_opacity(opacity);
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_visible(&mut self, visible: bool) {
        if !visible {
            self.desired_opacity = 0.0;
        }
        if self.visible != visible {
            self.visible = visible;
            note(
                "set_visible: visual.SetIsVisible",
                self.visual.SetIsVisible(visible && self.opacity > 0.02),
            );
        }
    }
}

impl Drop for RoundedBlurBackdrop {
    fn drop(&mut self) {
        let _ = self.visual.SetIsVisible(false);
        if let Ok(children) = self.root.Children() {
            let _ = children.Remove(&self.visual);
        }
        let _ = self.visual.SetClip(None);
        let _ = self.visual.SetBrush(None);
        let _ = self.clip.SetGeometry(None);
        let _ = self.brush.Close();
        let _ = self.host_backdrop.Close();
        let _ = self.clip.Close();
        let _ = self.geom.Close();
        let _ = self.visual.Close();
        release_hwnd_host(self.hwnd);
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn a_slow_fade_reaches_full_opacity_on_a_fast_display() {
        let mut applied = 0.0;
        for step in 1..=1000 {
            let next = step as f32 / 1000.0;
            if opacity_needs_update(applied, next, 0.005) {
                applied = next;
            }
            assert!((applied - next).abs() < 0.005, "{applied} lags {next}");
        }
        assert_eq!(applied, 1.0);
        assert!(!opacity_needs_update(1.0, 1.0, 0.005));
        assert!(opacity_needs_update(0.004, 0.0, 0.005));
    }

    #[test]
    fn saturation_matrix_keeps_greys_and_is_identity_at_one() {
        let id = saturation_matrix(1.0);
        for (i, v) in id.iter().enumerate() {
            let want = if i < 16 && i % 5 == 0 { 1.0 } else { 0.0 };
            assert!((v - want).abs() < 1e-6, "identity[{i}] = {v}");
        }
        let m = saturation_matrix(1.7);
        for out in 0..3 {
            assert!((m[out] + m[4 + out] + m[8 + out] - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn composition_accepts_the_vibrance_effect_graph() {
        // CreateEffectFactory validates the whole graph; no window is created.
        acquire_compositor_and_factory(28.0, 1.7).unwrap();
        shutdown_composition_blur();
    }

    #[test]
    fn gaussian_blur_effect_reports_valid_d2d_interop_metadata() {
        let fx: IGraphicsEffect = GaussianBlurEffect::new(20.0).unwrap().into();
        let interop: IGraphicsEffectD2D1Interop = fx.cast().unwrap();
        unsafe {
            let mut guid = GUID::zeroed();
            assert_eq!(interop.GetEffectId(&mut guid), HRESULT(0));
            assert_eq!(guid, CLSID_D2D1GaussianBlur);

            let mut prop_count = 0u32;
            assert_eq!(interop.GetPropertyCount(&mut prop_count), HRESULT(0));
            assert_eq!(prop_count, 3);

            let mut src_count = 0u32;
            assert_eq!(interop.GetSourceCount(&mut src_count), HRESULT(0));
            assert_eq!(src_count, 1);

            let mut prop_ptr: *mut c_void = std::ptr::null_mut();
            assert_eq!(interop.GetProperty(0, &mut prop_ptr), HRESULT(0));
            assert!(!prop_ptr.is_null());
            let pv = IPropertyValue::from_raw(prop_ptr);
            assert!((pv.GetSingle().unwrap() - 20.0).abs() < 1e-4);

            let mut src_ptr: *mut c_void = std::ptr::null_mut();
            assert_eq!(interop.GetSource(0, &mut src_ptr), HRESULT(0));
            assert!(!src_ptr.is_null());
            let _src = IGraphicsEffectSource::from_raw(src_ptr);
        }
        assert_eq!(fx.Name().unwrap().to_string(), "GlassBlur");
        fx.SetName(&HSTRING::from("UpdatedBlur")).unwrap();
        assert_eq!(fx.Name().unwrap().to_string(), "UpdatedBlur");
    }
}
