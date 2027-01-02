//! Native Windows OLE Drag-OUT (`DoDragDrop`) and `CF_HDROP` clipboard file transfer.
//!
//! Uses official Shell `IDataObject` construction (`SHParseDisplayName` ->
//! `SHCreateShellItemArrayFromIDLists` -> `BHID_DataObject`) so dragged shelf items behave
//! identically to files dragged from Windows Explorer across Explorer, Telegram, Discord,
//! Chrome, VS Code, Photoshop, and every native Windows application.

use std::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use windows::core::{implement, Result, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    GlobalFree, BOOL, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, E_FAIL,
    HANDLE, HGLOBAL, HWND, POINT, S_OK,
};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY,
    DROPEFFECT_LINK, DROPEFFECT_MOVE,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName,
    DROPFILES,
};

const MAX_SHELF_DRAG_FILES: usize = 32;

struct PidlGuard(*mut ITEMIDLIST);
impl Drop for PidlGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Allocated by `SHParseDisplayName` and exclusively owned by this guard.
            unsafe {
                ILFree(Some(self.0));
            }
        }
    }
}

#[implement(IDropSource)]
struct NativeDropSource;

impl IDropSource_Impl for NativeDropSource_Impl {
    fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> HRESULT {
        catch_unwind(AssertUnwindSafe(|| {
            if fescapepressed.as_bool() {
                DRAGDROP_S_CANCEL
            } else if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
                DRAGDROP_S_DROP
            } else {
                S_OK
            }
        }))
        .unwrap_or(E_FAIL)
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Builds a packed Win32 `DROPFILES` + double-NUL-terminated UTF-16 byte buffer suitable
/// for `CF_HDROP` clipboard transfer.
pub fn build_dropfiles_buffer(paths: &[String]) -> Option<Vec<u8>> {
    let valid: Vec<&str> = paths
        .iter()
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty() && !s.contains('\0'))
        .take(MAX_SHELF_DRAG_FILES)
        .collect();
    if valid.is_empty() {
        return None;
    }
    let header_len = size_of::<DROPFILES>();
    let mut wide_units: Vec<u16> = Vec::new();
    for p in valid {
        wide_units.extend(p.encode_utf16());
        wide_units.push(0);
    }
    wide_units.push(0); // double-NUL terminator
    let payload_len = wide_units.len().checked_mul(2)?;
    let total_len = header_len.checked_add(payload_len)?;

    let mut out = vec![0u8; total_len];
    let hdr = DROPFILES {
        pFiles: header_len as u32,
        pt: POINT { x: 0, y: 0 },
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    // SAFETY: `out` has length `>= size_of::<DROPFILES>()` and `write_unaligned` handles alignment.
    unsafe {
        std::ptr::write_unaligned(out.as_mut_ptr() as *mut DROPFILES, hdr);
    }
    let dst = &mut out[header_len..];
    for (i, unit) in wide_units.iter().enumerate() {
        let off = i * 2;
        dst[off..off + 2].copy_from_slice(&unit.to_le_bytes());
    }
    Some(out)
}

/// Starts a native Windows OLE file drag operation (`DoDragDrop`) from the STA UI thread.
/// **Caller invariant**: do NOT hold any `RefCell` borrows when calling this function because
/// `DoDragDrop` pumps the modal OLE message loop until drop or Escape cancel.
pub fn start_native_file_drag(paths: &[String]) -> bool {
    let existing: Vec<String> = paths
        .iter()
        .filter(|p| Path::new(p).exists())
        .take(MAX_SHELF_DRAG_FILES)
        .cloned()
        .collect();
    if existing.is_empty() {
        return false;
    }
    let Some(data_obj) = data_object_for(&existing) else {
        return false;
    };
    let source: IDropSource = NativeDropSource.into();
    let mut effect = DROPEFFECT(0);
    // SAFETY: live COM objects and a stack out value; the UI thread is an OLE apartment.
    let hr = unsafe {
        DoDragDrop(
            &data_obj,
            &source,
            DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK,
            &mut effect,
        )
    };
    hr == DRAGDROP_S_DROP || hr == S_OK
}

/// Drags an installed app out of `hwnd` under its own icon: a file or `shell:AppsFolder\<id>`.
/// Never as a move, which would take the shortcut out of the Start menu folder.
/// The same caller invariant as [`start_native_file_drag`].
pub fn start_app_drag(hwnd: HWND, launch_path: &str) -> Result<()> {
    let data_obj = data_object_for(&[launch_path.to_string()])
        .ok_or_else(|| windows::core::Error::new(E_FAIL, "the app has no shell item"))?;
    // SAFETY: a live data object; without a source of ours the shell brings its own.
    unsafe { SHDoDragDrop(hwnd, &data_obj, None, DROPEFFECT_COPY | DROPEFFECT_LINK) }.map(|_| ())
}

fn data_object_for(paths: &[String]) -> Option<IDataObject> {
    // SAFETY: every id list is owned by its guard until the array has copied it.
    unsafe {
        let mut owned_pidls: Vec<PidlGuard> = Vec::with_capacity(paths.len());
        let mut raw_pidls: Vec<*const ITEMIDLIST> = Vec::with_capacity(paths.len());
        for p in paths {
            let wide: Vec<u16> = p.encode_utf16().chain(std::iter::once(0)).collect();
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            let mut sfgao = 0u32;
            if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, Some(&mut sfgao))
                .is_ok()
                && !pidl.is_null()
            {
                raw_pidls.push(pidl as *const ITEMIDLIST);
                owned_pidls.push(PidlGuard(pidl));
            }
        }
        if raw_pidls.is_empty() {
            return None;
        }
        let items = SHCreateShellItemArrayFromIDLists(&raw_pidls).ok()?;
        items.BindToHandler(None, &BHID_DataObject).ok()
    }
}

/// Places one or more existing file/folder paths onto the Windows clipboard as native `CF_HDROP`
/// so `Ctrl+V` pastes them directly into Explorer, Telegram, Discord, etc.
pub fn copy_files_to_clipboard_hdrop(paths: &[String]) -> bool {
    let existing: Vec<String> = paths
        .iter()
        .filter(|p| Path::new(p).exists())
        .take(MAX_SHELF_DRAG_FILES)
        .cloned()
        .collect();
    let Some(bytes) = build_dropfiles_buffer(&existing) else {
        return false;
    };
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        struct ClipGuard;
        impl Drop for ClipGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseClipboard();
                }
            }
        }
        let _clip = ClipGuard;
        if EmptyClipboard().is_err() {
            return false;
        }
        let Ok(hmem): Result<HGLOBAL> = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else {
            return false;
        };
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        let _ = GlobalUnlock(hmem);
        if SetClipboardData(CF_HDROP.0 as u32, HANDLE(hmem.0)).is_err() {
            let _ = GlobalFree(hmem);
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropfiles_buffer_encodes_header_and_double_nul_utf16() {
        let paths = vec![
            r"C:\Temp\alpha.txt".to_string(),
            r"C:\Temp\файл.png".to_string(),
        ];
        let buf = build_dropfiles_buffer(&paths).expect("valid buffer");
        let hdr_len = size_of::<DROPFILES>();
        assert!(buf.len() > hdr_len + 4);
        let hdr = unsafe { std::ptr::read_unaligned(buf.as_ptr() as *const DROPFILES) };
        let p_files = hdr.pFiles as usize;
        let f_wide = hdr.fWide.0;
        assert_eq!(p_files, hdr_len);
        assert_eq!(f_wide, 1);

        let units: Vec<u16> = buf[hdr_len..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        assert_eq!(units[units.len() - 2..], [0, 0]);
        let decoded = String::from_utf16_lossy(&units[..units.len() - 2]);
        let parts: Vec<&str> = decoded.split('\0').collect();
        assert_eq!(parts, vec![r"C:\Temp\alpha.txt", r"C:\Temp\файл.png"]);
    }

    #[test]
    fn dropfiles_buffer_rejects_empty_and_nul_only_paths() {
        assert!(build_dropfiles_buffer(&[]).is_none());
        assert!(build_dropfiles_buffer(&["".into(), "a\0b".into()]).is_none());
    }
}
