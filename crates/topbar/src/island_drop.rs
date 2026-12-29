//! Native OLE `IDropTarget` implementation for Glass Island (both Standalone and TopBar Notch)
//! accepting `CF_HDROP` file/folder drops onto the Shelf without DLL injection or elevated rights.

use glass_win_shell::file_drop::{data_object_has_hdrop, extract_paths_from_data_object};
use std::cell::Cell;
use windows::core::{implement, Result};
use windows::Win32::Foundation::{E_FAIL, POINTL};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;

/// More files than this in one drop are left out.
const MAX_SHELF_DROP: usize = 64;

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
            let mut paths = pdataobj
                .map(extract_paths_from_data_object)
                .unwrap_or_default();
            paths.truncate(MAX_SHELF_DROP);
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
