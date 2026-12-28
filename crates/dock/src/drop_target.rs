use glass_win_shell::file_drop::{data_object_has_hdrop, extract_paths_from_data_object};
use windows::core::{implement, Result};
use windows::Win32::Foundation::{E_FAIL, POINTL};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;

pub trait DropCallbacks: 'static {
    fn on_drag_enter(&self, screen_x: i32, screen_y: i32);
    fn on_drag_over(&self, screen_x: i32, screen_y: i32);
    fn on_drag_leave(&self);
    fn on_drop(&self, screen_x: i32, screen_y: i32, paths: Vec<String>);
}

#[implement(IDropTarget)]
pub struct DockDropTarget {
    callbacks: Box<dyn DropCallbacks>,
    accepting: std::cell::Cell<bool>,
}

impl DockDropTarget {
    #[allow(clippy::new_ret_no_self)]
    pub fn new<C: DropCallbacks>(callbacks: C) -> IDropTarget {
        Self {
            callbacks: Box::new(callbacks),
            accepting: std::cell::Cell::new(false),
        }
        .into()
    }
}

// `windows::Win32::System::Ole::IDropTarget_Impl` defines these COM trait methods as safe `fn`
// taking `*mut DROPEFFECT`, so dereferencing the non-null out-pointer requires allowing this lint.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
impl IDropTarget_Impl for DockDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let has_files = pdataobj.map(data_object_has_hdrop).unwrap_or(false);
            self.accepting.set(has_files);
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = if has_files {
                        DROPEFFECT_COPY
                    } else {
                        DROPEFFECT_NONE
                    };
                }
            }
            // Always notify the Dock even for non-file OLE drags (URLs, text, images, browser tabs)
            // so hovering over any running app icon automatically brings that window to the foreground!
            self.callbacks.on_drag_enter(pt.x, pt.y);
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
            let has_files = self.accepting.get();
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = if has_files {
                        DROPEFFECT_COPY
                    } else {
                        DROPEFFECT_NONE
                    };
                }
            }
            self.callbacks.on_drag_over(pt.x, pt.y);
            Ok(())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }

    fn DragLeave(&self) -> Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.accepting.set(false);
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
            self.accepting.set(false);
            let paths = pdataobj
                .map(extract_paths_from_data_object)
                .unwrap_or_default();
            let ok = !paths.is_empty();
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
                }
            }
            if ok {
                self.callbacks.on_drop(pt.x, pt.y, paths);
            } else {
                self.callbacks.on_drag_leave();
            }
            Ok(())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }
}
