#![allow(non_snake_case)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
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
    CLSID_D2D1GaussianBlur, D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWINDOWATTRIBUTE,
};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBackdropBrush, CompositionEffectBrush, CompositionEffectFactory,
    CompositionEffectSourceParameter, CompositionGeometricClip,
    CompositionRoundedRectangleGeometry, Compositor, SpriteVisual,
};

const GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT: u32 = 1;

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

struct CompRuntime {
    _dq_controller: Option<DispatcherQueueController>,
    compositor: Compositor,
    effect_factories: HashMap<u32, CompositionEffectFactory>,
}

thread_local! {
    static COMP_RUNTIME: RefCell<Option<CompRuntime>> = const { RefCell::new(None) };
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
) -> Result<(Compositor, CompositionEffectFactory)> {
    let clamped_sigma = if blur_sigma.is_finite() {
        blur_sigma.clamp(0.0, 100.0)
    } else {
        0.0
    };
    let key = blur_sigma_cache_key(clamped_sigma);
    COMP_RUNTIME.with(|cell| {
        let mut slot = cell.borrow_mut();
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
            });
        }
        let rt = slot.as_mut().expect("CompRuntime initialized above");
        if let Some(factory) = rt.effect_factories.get(&key) {
            return Ok((rt.compositor.clone(), factory.clone()));
        }
        let effect_impl = GaussianBlurEffect::new(clamped_sigma)?;
        let effect: IGraphicsEffect = effect_impl.into();
        let factory = rt.compositor.CreateEffectFactory(&effect)?;
        rt.effect_factories.insert(key, factory.clone());
        Ok((rt.compositor.clone(), factory))
    })
}

/// Releases the thread-local WinRT `Compositor`, cached effect factories, and `DispatcherQueueController`
/// before `OleUninitialize`.
pub fn shutdown_composition_blur() {
    COMP_RUNTIME.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut() {
            if let Some(mut rt) = slot.take() {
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
    target: DesktopWindowTarget,
    visual: SpriteVisual,
    geom: CompositionRoundedRectangleGeometry,
    clip: CompositionGeometricClip,
    brush: CompositionEffectBrush,
    host_backdrop: CompositionBackdropBrush,
    visible: bool,
    last_rect: (f32, f32, f32, f32, f32),
}

impl RoundedBlurBackdrop {
    pub fn new(hwnd: HWND, blur_sigma: f32) -> Result<Self> {
        const DWMWA_USE_HOSTBACKDROPBRUSH: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(17);
        let enable_host_backdrop = BOOL(1);
        unsafe {
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                &enable_host_backdrop as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            )?;
        }

        let (compositor, factory) = acquire_compositor_and_factory(blur_sigma)?;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, false)? };

        let brush = factory.CreateBrush()?;
        let host_backdrop = compositor.CreateHostBackdropBrush()?;
        brush.SetSourceParameter(&HSTRING::from("backdrop"), &host_backdrop)?;

        let visual = compositor.CreateSpriteVisual()?;
        visual.SetBrush(&brush)?;
        let geom = compositor.CreateRoundedRectangleGeometry()?;
        let clip = compositor.CreateGeometricClipWithGeometry(&geom)?;
        visual.SetClip(&clip)?;
        visual.SetIsVisible(false)?;
        target.SetRoot(&visual)?;

        Ok(Self {
            target,
            visual,
            geom,
            clip,
            brush,
            host_backdrop,
            visible: false,
            last_rect: (0.0, 0.0, 0.0, 0.0, 0.0),
        })
    }

    pub fn update_pill(&mut self, x_px: f32, y_px: f32, w_px: f32, h_px: f32, radius_px: f32) {
        let w = w_px.max(1.0);
        let h = h_px.max(1.0);
        let r = radius_px.clamp(0.0, (w.min(h) * 0.5).max(0.0));
        let (lx, ly, lw, lh, lr) = self.last_rect;
        if self.visible
            && (x_px - lx).abs() < 0.05
            && (y_px - ly).abs() < 0.05
            && (w - lw).abs() < 0.05
            && (h - lh).abs() < 0.05
            && (r - lr).abs() < 0.05
        {
            return;
        }
        self.last_rect = (x_px, y_px, w, h, r);
        self.visible = true;
        let _ = self.visual.SetOffset(Vector3 {
            X: x_px,
            Y: y_px,
            Z: 0.0,
        });
        let _ = self.visual.SetSize(Vector2 { X: w, Y: h });
        let _ = self.geom.SetSize(Vector2 { X: w, Y: h });
        let _ = self.geom.SetCornerRadius(Vector2 { X: r, Y: r });
        let _ = self.visual.SetIsVisible(true);
    }

    pub fn set_visible(&mut self, visible: bool) {
        if self.visible != visible {
            self.visible = visible;
            let _ = self.visual.SetIsVisible(visible);
        }
    }
}

impl Drop for RoundedBlurBackdrop {
    fn drop(&mut self) {
        let _ = self.visual.SetIsVisible(false);
        let _ = self.visual.SetClip(None);
        let _ = self.visual.SetBrush(None);
        let _ = self.target.SetRoot(None);
        let _ = self.clip.SetGeometry(None);
        let _ = self.brush.Close();
        let _ = self.host_backdrop.Close();
        let _ = self.clip.Close();
        let _ = self.geom.Close();
        let _ = self.visual.Close();
        let _ = self.target.Close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
