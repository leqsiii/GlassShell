//! Native OLE `IDropTarget` implementation for Glass Island (both Standalone and TopBar Notch)
//! accepting `CF_HDROP` file/folder drops onto the Shelf without DLL injection or elevated rights.

use std::cell::Cell;
use windows::core::{implement, Result};
use windows::Win32::Foundation::{E_FAIL, POINTL};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, ReleaseStgMedium, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY,
    DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

/// Extracts all file/folder paths from a Win32 `HDROP` handle (capped to avoid pathological payloads).
fn extract_paths_from_hdrop(hdrop: HDROP) -> Vec<String> {
    let mut paths = Vec::new();
    if hdrop.0.is_null() {
        return paths;
    }
    // SAFETY: Caller verified `hdrop` is a non-null locked `TYMED_HGLOBAL` `DROPFILES` handle.
    unsafe {
        let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None).min(64);
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, None);
            if len == 0 || len > 4096 {
                continue;
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
            if copied > 0 {
                paths.push(String::from_utf16_lossy(&buf[..copied as usize]));
            }
        }
    }
    paths
}

fn data_object_has_hdrop(data: &IDataObject) -> bool {
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: `fmt` is a valid stack `FORMATETC` for `CF_HDROP`.
    unsafe { data.QueryGetData(&fmt).is_ok() }
}

fn extract_paths_from_data_object(data: &IDataObject) -> Vec<String> {
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: Checks `medium.tymed == TYMED_HGLOBAL` before touching `medium.u.hGlobal`,
    // unlocks only when `GlobalLock` succeeded, and always releases the `STGMEDIUM`.
    unsafe {
        let Ok(mut medium) = data.GetData(&fmt) else {
            return Vec::new();
        };
        let paths = if medium.tymed == TYMED_HGLOBAL.0 as u32 {
            let hglobal = medium.u.hGlobal;
            if !hglobal.0.is_null() {
                let ptr = GlobalLock(hglobal);
                if !ptr.is_null() {
                    let res = extract_paths_from_hdrop(HDROP(hglobal.0));
                    let _ = GlobalUnlock(hglobal);
                    res
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        ReleaseStgMedium(&mut medium);
        paths
    }
}

pub trait IslandDropCallbacks: 'static {
    /// Any drag, with files or without, entered or moved over the window.
    fn on_drag_at(&self, _screen_x: i32, _screen_y: i32) {}
    fn on_drag_enter(&self, screen_x: i32, screen_y: i32) -> bool;
    fn on_drag_over(&self, screen_x: i32, screen_y: i32) -> bool;
    fn on_drag_leave(&self);
    fn on_drop(&self, screen_x: i32, screen_y: i32, paths: Vec<String>) -> bool;
}

#[implement(IDropTarget)]
pub struct IslandDropTarget {
    callbacks: Box<dyn IslandDropCallbacks>,
    has_files: Cell<bool>,
}

impl IslandDropTarget {
    #[allow(clippy::new_ret_no_self)]
    pub fn new<C: IslandDropCallbacks>(callbacks: C) -> IDropTarget {
        Self {
            callbacks: Box::new(callbacks),
            has_files: Cell::new(false),
        }
        .into()
    }
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
impl IDropTarget_Impl for IslandDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let has_files = pdataobj.map(data_object_has_hdrop).unwrap_or(false);
            self.has_files.set(has_files);
            self.callbacks.on_drag_at(pt.x, pt.y);
            let accepted = has_files && self.callbacks.on_drag_enter(pt.x, pt.y);
            // SAFETY: OLE guarantees `pdweffect` is valid when non-null.
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = if accepted {
                        DROPEFFECT_COPY
                    } else {
                        DROPEFFECT_NONE
                    };
                }
            }
            Ok(())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.callbacks.on_drag_at(pt.x, pt.y);
            let accepted = self.has_files.get() && self.callbacks.on_drag_over(pt.x, pt.y);
            // SAFETY: OLE guarantees `pdweffect` is valid when non-null.
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = if accepted {
                        DROPEFFECT_COPY
                    } else {
                        DROPEFFECT_NONE
                    };
                }
            }
            Ok(())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }

    fn DragLeave(&self) -> Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.has_files.set(false);
            self.callbacks.on_drag_leave();
            Ok(())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }

    fn Drop(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.has_files.set(false);
            let paths = pdataobj
                .map(extract_paths_from_data_object)
                .unwrap_or_default();
            let accepted = !paths.is_empty() && self.callbacks.on_drop(pt.x, pt.y, paths);
            // SAFETY: OLE guarantees `pdweffect` is valid when non-null.
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = if accepted {
                        DROPEFFECT_COPY
                    } else {
                        DROPEFFECT_NONE
                    };
                }
            }
            if !accepted {
                self.callbacks.on_drag_leave();
            }
            Ok(())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }
}
