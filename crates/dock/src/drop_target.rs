use glass_win_shell::file_drop::{
    data_object_has_hdrop, extract_paths_from_data_object, shell_items_from_data_object,
};
use windows::core::{implement, Result};
use windows::Win32::Foundation::{E_FAIL, POINTL};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;

/// What a drag would do on the Dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragContent {
    /// Text, a browser tab: it only brings windows to the front.
    Other,
    /// Files: an app icon opens them, a gap between the icons takes them as a pin.
    Files,
    /// Apps and shortcuts: pinned wherever they land.
    Apps,
}

/// Something to pin rather than to open in the app under it.
pub(crate) fn is_app_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.starts_with("shell:appsfolder\\")
        || [".exe", ".lnk", ".url"].iter().any(|e| lower.ends_with(e))
}

fn drag_content(data: &IDataObject) -> DragContent {
    // The first item that is no app settles it.
    let items = shell_items_from_data_object(data, is_app_path);
    if !items.is_empty() && items.iter().all(|p| is_app_path(p)) {
        DragContent::Apps
    } else if !items.is_empty() || data_object_has_hdrop(data) {
        DragContent::Files
    } else {
        DragContent::Other
    }
}

/// Of the effects the source allows. The Start menu allows only a link. Never a move: the source
/// would delete its file.
fn drop_effect(allowed: DROPEFFECT, accepts: bool) -> DROPEFFECT {
    [DROPEFFECT_COPY, DROPEFFECT_LINK]
        .into_iter()
        .find(|e| accepts && allowed.contains(*e))
        .unwrap_or(DROPEFFECT_NONE)
}

pub trait DropCallbacks: 'static {
    fn on_drag_enter(&self, screen_x: i32, screen_y: i32, content: DragContent);
    fn on_drag_over(&self, screen_x: i32, screen_y: i32, content: DragContent);
    fn on_drag_leave(&self);
    fn on_drop(&self, screen_x: i32, screen_y: i32, paths: Vec<String>);
}

#[implement(IDropTarget)]
pub struct DockDropTarget {
    callbacks: Box<dyn DropCallbacks>,
    content: std::cell::Cell<DragContent>,
}

impl DockDropTarget {
    #[allow(clippy::new_ret_no_self)]
    pub fn new<C: DropCallbacks>(callbacks: C) -> IDropTarget {
        Self {
            callbacks: Box::new(callbacks),
            content: std::cell::Cell::new(DragContent::Other),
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
            let content = pdataobj.map_or(DragContent::Other, drag_content);
            self.content.set(content);
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = drop_effect(*pdweffect, content != DragContent::Other);
                }
            }
            // Always notify the Dock even for non-file OLE drags (URLs, text, images, browser tabs)
            // so hovering over any running app icon automatically brings that window to the foreground!
            self.callbacks.on_drag_enter(pt.x, pt.y, content);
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
            let content = self.content.get();
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = drop_effect(*pdweffect, content != DragContent::Other);
                }
            }
            self.callbacks.on_drag_over(pt.x, pt.y, content);
            Ok(())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }

    fn DragLeave(&self) -> Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.content.set(DragContent::Other);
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
            self.content.set(DragContent::Other);
            let mut paths = pdataobj
                .map(extract_paths_from_data_object)
                .unwrap_or_default();
            if paths.is_empty() {
                paths = pdataobj
                    .map(|data| shell_items_from_data_object(data, |_| true))
                    .unwrap_or_default();
            }
            let mut ok = !paths.is_empty();
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = drop_effect(*pdweffect, ok);
                    ok = *pdweffect != DROPEFFECT_NONE;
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

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::DROPEFFECT_MOVE;

    #[test]
    fn a_drop_takes_an_effect_the_source_allows_and_never_moves() {
        let all = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        assert_eq!(drop_effect(all, true), DROPEFFECT_COPY);
        assert_eq!(drop_effect(DROPEFFECT_LINK, true), DROPEFFECT_LINK);
        assert_eq!(drop_effect(DROPEFFECT_MOVE, true), DROPEFFECT_NONE);
        assert_eq!(drop_effect(all, false), DROPEFFECT_NONE);
    }
}
