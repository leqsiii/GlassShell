//! Reads the files of an OLE drag or a `WM_DROPFILES` message (`CF_HDROP`).

use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{ReleaseStgMedium, CF_HDROP};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

/// Extracts all file/folder/shortcut paths from a Win32 `HDROP` handle.
pub fn extract_paths_from_hdrop(hdrop: HDROP) -> Vec<String> {
    let mut paths = Vec::new();
    if hdrop.0.is_null() {
        return paths;
    }
    // SAFETY: Caller verified `hdrop` is a non-null locked `TYMED_HGLOBAL` `DROPFILES` handle.
    unsafe {
        let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, None);
            if len == 0 {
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

pub fn data_object_has_hdrop(data: &IDataObject) -> bool {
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

/// The dragged paths, or nothing when the drag carries no files.
pub fn extract_paths_from_data_object(data: &IDataObject) -> Vec<String> {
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
