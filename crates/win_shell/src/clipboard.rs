//! DPAPI-encrypted local Clipboard History with strict Windows privacy-format enforcement.
//!
//! - Always honors `ExcludeClipboardContentFromMonitorProcessing` and
//!   `CanIncludeInClipboardHistory == 0` so password managers never get recorded.
//! - Encrypts `Data/clipboard.dat` and image blobs under `Data/clips/<hex32>.bin` via
//!   `CryptProtectData` / `CryptUnprotectData` (`CurrentUser`, `CRYPTPROTECT_UI_FORBIDDEN`)
//!   with RAII `LocalFree` and `write_volatile` zeroization of temporary plaintext buffers.
//! - Bounds every clipboard read by `GlobalSize`, checks image pixel/byte math against hard
//!   limits (`<= 8 MP`, `<= 30` images, `<= 200,000` chars), and holds `0` threads/hooks when OFF.

use glass_core::json::{parse_json, to_json_string_pretty, JsonValue};
use glass_core::logging::log_msg;
use glass_core::{paths, LogLevel};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{compiler_fence, AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GlobalFree, LocalFree, HANDLE, HGLOBAL, HLOCAL, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, IsWindow,
    PostMessageW, PostQuitMessage, RegisterClassExW, TranslateMessage, HMENU, HWND_MESSAGE, MSG,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WNDCLASSEXW,
};

const WM_CLIPBOARDUPDATE_ID: u32 = 0x031D;
const CF_DIB_ID: u32 = 8;
const CF_UNICODETEXT_ID: u32 = 13;

/// Hard privacy & resource safety limits.
pub const MAX_CLIP_TEXT_CHARS: usize = 200_000;
pub const MAX_CLIP_TEXT_BYTES: usize = 512 * 1024;
pub const MAX_CLIP_UNPINNED_ENTRIES: usize = 120;
pub const MAX_CLIP_PINNED_ENTRIES: usize = 20;
pub const MAX_CLIP_PINNED_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_CLIP_IMAGES: usize = 30;
pub const MAX_CLIP_IMAGE_PIXELS: u64 = 8_000_000;
pub const MAX_CLIP_IMAGE_BYTES: usize = 32 * 1024 * 1024;

/// Windows documented clipboard privacy exclusion format names.
pub const EXCLUDE_CLIPBOARD_FORMAT: &str = "ExcludeClipboardContentFromMonitorProcessing";
pub const CAN_INCLUDE_HISTORY_FORMAT: &str = "CanIncludeInClipboardHistory";

/// Securely overwrites a temporary plaintext slice before deallocation.
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid mutable reference to an initialized byte inside `buf`.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Owned plaintext buffer that wipes its bytes with `write_volatile` on drop.
pub struct ZeroizingBytes(Vec<u8>);

impl ZeroizingBytes {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for ZeroizingBytes {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.0);
    }
}

struct LocalFreeGuard(*mut u8);

impl Drop for LocalFreeGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Pointer came directly from `CryptProtectData`/`CryptUnprotectData` `pbData`
            // allocated via `LocalAlloc`, and is freed exactly once here.
            unsafe {
                let _ = LocalFree(HLOCAL(self.0 as *mut _));
            }
            self.0 = std::ptr::null_mut();
        }
    }
}

struct GlobalLockGuard {
    hglobal: HGLOBAL,
    ptr: *const u8,
}

impl GlobalLockGuard {
    unsafe fn lock(hglobal: HGLOBAL) -> Option<Self> {
        let ptr = GlobalLock(hglobal) as *const u8;
        if ptr.is_null() {
            None
        } else {
            Some(Self { hglobal, ptr })
        }
    }
}

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        // SAFETY: `GlobalLock` succeeded in constructor; pair with exactly one `GlobalUnlock`.
        unsafe {
            let _ = GlobalUnlock(self.hglobal);
        }
    }
}

struct ClipboardSession;

impl ClipboardSession {
    fn open_with_retry(owner: HWND) -> Option<Self> {
        for _ in 0..20 {
            // SAFETY: `OpenClipboard` accepts `HWND::default()` or a valid message window.
            if unsafe { OpenClipboard(owner) }.is_ok() {
                return Some(Self);
            }
            thread::sleep(Duration::from_millis(12));
        }
        None
    }
}

impl Drop for ClipboardSession {
    fn drop(&mut self) {
        // SAFETY: Paired with successful `OpenClipboard`.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Pure Windows privacy-format evaluator: returns `true` when clipboard content MUST NOT be saved.
///
/// Mirrors Windows Cloud Clipboard & Clipboard History specification:
/// - `ExcludeClipboardContentFromMonitorProcessing` present -> skip
/// - `CanIncludeInClipboardHistory` present with little-endian `DWORD == 0` -> skip
pub fn should_skip_clipboard_for_privacy(
    has_exclude_format: bool,
    can_include_bytes: Option<&[u8]>,
) -> bool {
    if has_exclude_format {
        return true;
    }
    if let Some(bytes) = can_include_bytes {
        if bytes.len() >= 4 {
            let val = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            if val == 0 {
                return true;
            }
        }
    }
    false
}

/// Strict validator for stored clipboard image identifiers (32 ASCII hex digits, no separators).
pub fn is_valid_clip_image_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Validates DIB header dimensions and checks pixel/byte budgets using checked arithmetic.
pub fn validate_dib_dimensions(raw: &[u8]) -> Option<(u32, u32)> {
    if raw.len() < 12 {
        return None;
    }
    let header_size = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
    let (w, h): (u32, u32) = if header_size == 12 {
        // BITMAPCOREHEADER
        let bw = u16::from_le_bytes([raw[4], raw[5]]) as u32;
        let bh = u16::from_le_bytes([raw[6], raw[7]]) as u32;
        (bw, bh)
    } else if header_size >= 40 && raw.len() >= 12 {
        // BITMAPINFOHEADER / BITMAPV4HEADER / BITMAPV5HEADER (height may be negative for top-down)
        let bw_i = i32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
        let bh_i = i32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
        if bw_i <= 0 || bh_i == 0 {
            return None;
        }
        (bw_i as u32, bh_i.unsigned_abs())
    } else {
        return None;
    };
    validate_image_dimensions(w, h)?;
    Some((w, h))
}

/// Validates PNG header dimensions (`IHDR` chunk) before accepting clipboard PNG blobs.
pub fn validate_png_dimensions(raw: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if raw.len() < 24 || &raw[0..8] != PNG_SIG || &raw[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([raw[16], raw[17], raw[18], raw[19]]);
    let h = u32::from_be_bytes([raw[20], raw[21], raw[22], raw[23]]);
    validate_image_dimensions(w, h)?;
    Some((w, h))
}

/// Checked pixel & RGBA buffer size validation (`<= 8 MP`, `w * h * 4 <= 32 MiB`).
pub fn validate_image_dimensions(width: u32, height: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let pixels = (width as u64).checked_mul(height as u64)?;
    if pixels > MAX_CLIP_IMAGE_PIXELS {
        return None;
    }
    let rgba_bytes = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if rgba_bytes > MAX_CLIP_IMAGE_BYTES {
        return None;
    }
    Some((width, height))
}

/// Encrypts `plaintext` for the current Windows user via DPAPI (`CryptProtectData`).
pub fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, u32> {
    if plaintext.len() > MAX_CLIP_IMAGE_BYTES {
        return Err(87); // ERROR_INVALID_PARAMETER
    }
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len() as u32,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `in_blob` points to `plaintext` for the duration of the synchronous call;
    // `out_blob.pbData` is owned by `LocalFreeGuard` immediately upon success.
    unsafe {
        CryptProtectData(
            &in_blob,
            PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| e.code().0 as u32)?;
    }
    let _guard = LocalFreeGuard(out_blob.pbData);
    if out_blob.pbData.is_null() || out_blob.cbData == 0 {
        return Ok(Vec::new());
    }
    // SAFETY: `CryptProtectData` succeeded and allocated `cbData` readable bytes at `pbData`.
    let out =
        unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) }.to_vec();
    Ok(out)
}

/// Decrypts a DPAPI blob (`CryptUnprotectData`), wiping the `LocalAlloc` plaintext buffer
/// before `LocalFree` and returning a [`ZeroizingBytes`] buffer.
pub fn dpapi_unprotect(ciphertext: &[u8]) -> Result<ZeroizingBytes, u32> {
    if ciphertext.is_empty() || ciphertext.len() > MAX_CLIP_IMAGE_BYTES + 4096 {
        return Err(87);
    }
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: ciphertext.len() as u32,
        pbData: ciphertext.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `in_blob` borrows `ciphertext` synchronously; `out_blob.pbData` is zeroized and
    // freed via `LocalFreeGuard` on all paths.
    unsafe {
        CryptUnprotectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| e.code().0 as u32)?;
    }
    let _guard = LocalFreeGuard(out_blob.pbData);
    if out_blob.pbData.is_null() || out_blob.cbData == 0 {
        return Ok(ZeroizingBytes::new(Vec::new()));
    }
    // SAFETY: `CryptUnprotectData` succeeded and allocated `cbData` writable bytes at `pbData`.
    let slice =
        unsafe { std::slice::from_raw_parts_mut(out_blob.pbData, out_blob.cbData as usize) };
    let copy = ZeroizingBytes::new(slice.to_vec());
    zeroize_bytes(slice);
    Ok(copy)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardEntryKind {
    Text(String),
    Image {
        image_id: String,
        width: u32,
        height: u32,
        is_png: bool,
        fingerprint: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub id: u64,
    pub pinned: bool,
    pub timestamp_unix: u64,
    pub kind: ClipboardEntryKind,
}

impl ClipboardEntry {
    pub fn preview_line(&self, max_chars: usize) -> String {
        match &self.kind {
            ClipboardEntryKind::Text(s) => {
                let mut out = String::new();
                let mut prev_ws = false;
                for ch in s.trim().chars() {
                    if ch.is_whitespace() {
                        if !prev_ws {
                            out.push(' ');
                            prev_ws = true;
                        }
                    } else {
                        out.push(ch);
                        prev_ws = false;
                    }
                    if out.chars().count() >= max_chars {
                        out.push('…');
                        break;
                    }
                }
                out
            }
            ClipboardEntryKind::Image { width, height, .. } => format!("{width}×{height}"),
        }
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn make_image_id(seq: u64, fp: u64) -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(seq);
    let hi = ts ^ seq.wrapping_mul(0x9e3779b97f4a7c15);
    let lo = fp ^ (std::process::id() as u64).rotate_left(17);
    format!("{hi:016x}{lo:016x}")
}

/// Pure in-memory + DPAPI-persisted clipboard history store (testable with arbitrary directories).
#[derive(Debug, Clone)]
pub struct ClipboardHistoryStore {
    entries: Vec<ClipboardEntry>,
    next_id: u64,
    data_file: PathBuf,
    images_dir: PathBuf,
    /// The file on disk is unreadable and could not be set aside: do not overwrite it.
    keep_file: bool,
}

const UNREADABLE_PREFIX: &str = "clipboard.unreadable-";

/// Clearing the history must also remove the copies set aside earlier.
fn remove_unreadable_copies(data_file: &Path) -> bool {
    let Some(rd) = data_file.parent().and_then(|dir| fs::read_dir(dir).ok()) else {
        return true;
    };
    let mut ok = true;
    for entry in rd.flatten() {
        let is_copy = entry
            .file_name()
            .to_string_lossy()
            .starts_with(UNREADABLE_PREFIX);
        if is_copy && fs::remove_file(entry.path()).is_err() {
            ok = false;
        }
    }
    ok
}

impl ClipboardHistoryStore {
    pub fn new(data_file: PathBuf, images_dir: PathBuf) -> Self {
        Self {
            entries: Vec::new(),
            next_id: 1,
            data_file,
            images_dir,
            keep_file: false,
        }
    }

    pub fn from_current_paths() -> Self {
        let p = paths::current_paths();
        let mut store = Self::new(p.clipboard_data_path(), p.clipboard_images_dir());
        store.load_from_disk();
        store
    }

    pub fn entries(&self) -> &[ClipboardEntry] {
        &self.entries
    }

    pub fn push_text(&mut self, text: String) -> bool {
        if text.trim().is_empty()
            || text.len() > MAX_CLIP_TEXT_BYTES
            || text.chars().count() > MAX_CLIP_TEXT_CHARS
        {
            return false;
        }
        // Deduplicate by promoting existing matching text to the top (preserving pin status).
        let mut was_pinned = false;
        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| matches!(&e.kind, ClipboardEntryKind::Text(t) if t == &text))
        {
            was_pinned = self.entries[pos].pinned;
            self.entries.remove(pos);
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.entries.insert(
            0,
            ClipboardEntry {
                id,
                pinned: was_pinned,
                timestamp_unix: now_unix_secs(),
                kind: ClipboardEntryKind::Text(text),
            },
        );
        self.enforce_limits();
        true
    }

    pub fn push_image_bytes(
        &mut self,
        raw_bytes: &[u8],
        width: u32,
        height: u32,
        is_png: bool,
    ) -> bool {
        if raw_bytes.is_empty()
            || raw_bytes.len() > MAX_CLIP_IMAGE_BYTES
            || validate_image_dimensions(width, height).is_none()
        {
            return false;
        }
        let fp = fnv1a_64(raw_bytes);
        if let Some(pos) = self.entries.iter().position(|e| {
            matches!(
                &e.kind,
                ClipboardEntryKind::Image {
                    width: w,
                    height: h,
                    fingerprint,
                    ..
                } if *w == width && *h == height && *fingerprint == fp
            )
        }) {
            let mut existing = self.entries.remove(pos);
            existing.timestamp_unix = now_unix_secs();
            self.entries.insert(0, existing);
            return true;
        }

        let image_id = make_image_id(self.next_id, fp);
        if !is_valid_clip_image_id(&image_id) {
            return false;
        }
        let Ok(enc) = dpapi_protect(raw_bytes) else {
            return false;
        };
        if fs::create_dir_all(&self.images_dir).is_err() {
            return false;
        }
        let img_path = self.images_dir.join(format!("{image_id}.bin"));
        if fs::write(&img_path, &enc).is_err() {
            return false;
        }

        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.entries.insert(
            0,
            ClipboardEntry {
                id,
                pinned: false,
                timestamp_unix: now_unix_secs(),
                kind: ClipboardEntryKind::Image {
                    image_id,
                    width,
                    height,
                    is_png,
                    fingerprint: fp,
                },
            },
        );
        self.enforce_limits();
        true
    }

    /// Enforces pinned caps (`MAX_CLIP_PINNED_ENTRIES`, `MAX_CLIP_PINNED_IMAGE_BYTES`) and
    /// unpinned caps (`MAX_CLIP_IMAGES`, `MAX_CLIP_UNPINNED_ENTRIES`), deleting evicted image files.
    pub fn enforce_limits(&mut self) -> Vec<String> {
        let images_dir = self.images_dir.clone();
        self.enforce_limits_with(|image_id| {
            if !is_valid_clip_image_id(image_id) {
                return 0;
            }
            fs::metadata(images_dir.join(format!("{image_id}.bin")))
                .map(|m| m.len())
                .unwrap_or(0)
        })
    }

    fn enforce_limits_with<F>(&mut self, mut blob_size: F) -> Vec<String>
    where
        F: FnMut(&str) -> u64,
    {
        let mut evicted_ids = Vec::new();
        let mut pinned_count = 0usize;
        let mut pinned_image_bytes = 0u64;
        let mut unpinned_images = 0usize;
        let mut unpinned_total = 0usize;

        self.entries.retain(|entry| {
            if entry.pinned {
                pinned_count += 1;
                if pinned_count > MAX_CLIP_PINNED_ENTRIES {
                    if let ClipboardEntryKind::Image { ref image_id, .. } = entry.kind {
                        evicted_ids.push(image_id.clone());
                    }
                    return false;
                }
                if let ClipboardEntryKind::Image { ref image_id, .. } = entry.kind {
                    let sz = blob_size(image_id);
                    if pinned_image_bytes.saturating_add(sz) > MAX_CLIP_PINNED_IMAGE_BYTES {
                        evicted_ids.push(image_id.clone());
                        return false;
                    }
                    pinned_image_bytes = pinned_image_bytes.saturating_add(sz);
                }
                return true;
            }
            if let ClipboardEntryKind::Image { ref image_id, .. } = entry.kind {
                unpinned_images += 1;
                if unpinned_images > MAX_CLIP_IMAGES {
                    evicted_ids.push(image_id.clone());
                    return false;
                }
            }
            unpinned_total += 1;
            if unpinned_total > MAX_CLIP_UNPINNED_ENTRIES {
                if let ClipboardEntryKind::Image { ref image_id, .. } = entry.kind {
                    evicted_ids.push(image_id.clone());
                }
                return false;
            }
            true
        });

        for id in &evicted_ids {
            if is_valid_clip_image_id(id) {
                let _ = fs::remove_file(self.images_dir.join(format!("{id}.bin")));
            }
        }
        evicted_ids
    }

    /// Pins or unpins an entry while enforcing `MAX_CLIP_PINNED_ENTRIES` and
    /// `MAX_CLIP_PINNED_IMAGE_BYTES` without silently dropping existing pins.
    pub fn set_entry_pinned(&mut self, entry_id: u64, pinned: bool) -> Result<(), &'static str> {
        let images_dir = self.images_dir.clone();
        self.set_entry_pinned_with(entry_id, pinned, |image_id| {
            if !is_valid_clip_image_id(image_id) {
                return 0;
            }
            fs::metadata(images_dir.join(format!("{image_id}.bin")))
                .map(|m| m.len())
                .unwrap_or(0)
        })
    }

    fn set_entry_pinned_with<F>(
        &mut self,
        entry_id: u64,
        pinned: bool,
        mut blob_size: F,
    ) -> Result<(), &'static str>
    where
        F: FnMut(&str) -> u64,
    {
        let Some(pos) = self.entries.iter().position(|e| e.id == entry_id) else {
            return Err("entry_not_found");
        };
        if !pinned || self.entries[pos].pinned {
            self.entries[pos].pinned = pinned;
            return Ok(());
        }
        let mut pinned_count = 0usize;
        let mut pinned_image_bytes = 0u64;
        for e in &self.entries {
            if e.pinned {
                pinned_count += 1;
                if let ClipboardEntryKind::Image { ref image_id, .. } = e.kind {
                    pinned_image_bytes = pinned_image_bytes.saturating_add(blob_size(image_id));
                }
            }
        }
        if pinned_count >= MAX_CLIP_PINNED_ENTRIES {
            return Err("pinned_entry_limit_reached");
        }
        if let ClipboardEntryKind::Image { ref image_id, .. } = self.entries[pos].kind {
            let sz = blob_size(image_id);
            if sz > MAX_CLIP_PINNED_IMAGE_BYTES
                || pinned_image_bytes.saturating_add(sz) > MAX_CLIP_PINNED_IMAGE_BYTES
            {
                return Err("pinned_image_bytes_limit_reached");
            }
        }
        self.entries[pos].pinned = true;
        Ok(())
    }

    pub fn load_image_plaintext(&self, image_id: &str) -> Option<ZeroizingBytes> {
        if !is_valid_clip_image_id(image_id) {
            return None;
        }
        let path = self.images_dir.join(format!("{image_id}.bin"));
        let enc = fs::read(&path).ok()?;
        dpapi_unprotect(&enc).ok()
    }

    pub fn to_json_value(&self) -> JsonValue {
        let items: Vec<JsonValue> = self
            .entries
            .iter()
            .map(|e| {
                let mut obj = HashMap::new();
                obj.insert("id".into(), JsonValue::Number(e.id as f64));
                obj.insert("pinned".into(), JsonValue::Bool(e.pinned));
                obj.insert("ts".into(), JsonValue::Number(e.timestamp_unix as f64));
                match &e.kind {
                    ClipboardEntryKind::Text(t) => {
                        obj.insert("kind".into(), JsonValue::String("text".into()));
                        obj.insert("text".into(), JsonValue::String(t.clone()));
                    }
                    ClipboardEntryKind::Image {
                        image_id,
                        width,
                        height,
                        is_png,
                        fingerprint,
                    } => {
                        obj.insert("kind".into(), JsonValue::String("image".into()));
                        obj.insert("image_id".into(), JsonValue::String(image_id.clone()));
                        obj.insert("width".into(), JsonValue::Number(*width as f64));
                        obj.insert("height".into(), JsonValue::Number(*height as f64));
                        obj.insert("is_png".into(), JsonValue::Bool(*is_png));
                        obj.insert(
                            "fingerprint".into(),
                            JsonValue::String(format!("{fingerprint:016x}")),
                        );
                    }
                }
                JsonValue::Object(obj)
            })
            .collect();
        let mut root = HashMap::new();
        root.insert("version".into(), JsonValue::Number(1.0));
        root.insert("items".into(), JsonValue::Array(items));
        JsonValue::Object(root)
    }

    pub fn load_from_json(&mut self, raw_json: &str) -> bool {
        let Ok(val) = parse_json(raw_json) else {
            return false;
        };
        let Some(items) = val.get("items").and_then(|v| v.as_array()) else {
            return false;
        };
        let mut loaded = Vec::with_capacity(items.len().min(MAX_CLIP_UNPINNED_ENTRIES + 32));
        let mut max_id = 0u64;
        for item in items {
            let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
            let pinned = item
                .get("pinned")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let ts = item.get("ts").and_then(|v| v.as_u64()).unwrap_or(0);
            let kind = match item.get("kind").and_then(|v| v.as_str()) {
                Some("text") => {
                    let Some(t) = item.get("text").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    if t.trim().is_empty()
                        || t.len() > MAX_CLIP_TEXT_BYTES
                        || t.chars().count() > MAX_CLIP_TEXT_CHARS
                    {
                        continue;
                    }
                    ClipboardEntryKind::Text(t.to_string())
                }
                Some("image") => {
                    let Some(img_id) = item.get("image_id").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    if !is_valid_clip_image_id(img_id) {
                        continue;
                    }
                    let w = item.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let h = item.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    if validate_image_dimensions(w, h).is_none() {
                        continue;
                    }
                    let is_png = item.get("is_png").and_then(|v| v.as_bool()).unwrap_or(true);
                    let fp = item
                        .get("fingerprint")
                        .and_then(|v| v.as_str())
                        .and_then(|s| u64::from_str_radix(s, 16).ok())
                        .unwrap_or(0);
                    ClipboardEntryKind::Image {
                        image_id: img_id.to_string(),
                        width: w,
                        height: h,
                        is_png,
                        fingerprint: fp,
                    }
                }
                _ => continue,
            };
            max_id = max_id.max(id);
            loaded.push(ClipboardEntry {
                id: if id == 0 { max_id + 1 } else { id },
                pinned,
                timestamp_unix: ts,
                kind,
            });
        }
        self.entries = loaded;
        self.next_id = max_id.saturating_add(1).max(self.entries.len() as u64 + 1);
        self.enforce_limits();
        true
    }

    pub fn save_to_disk(&self) -> bool {
        if self.keep_file {
            return false;
        }
        if let Some(parent) = self.data_file.parent() {
            if fs::create_dir_all(parent).is_err() {
                return false;
            }
        }
        let mut plaintext = to_json_string_pretty(&self.to_json_value()).into_bytes();
        let protected = dpapi_protect(&plaintext);
        zeroize_bytes(&mut plaintext);
        let Ok(enc) = protected else {
            return false;
        };
        let tmp = self.data_file.with_extension("dat.tmp");
        if fs::write(&tmp, &enc).is_err() {
            return false;
        }
        if fs::rename(&tmp, &self.data_file).is_err() {
            let ok = fs::write(&self.data_file, &enc).is_ok();
            let _ = fs::remove_file(&tmp);
            return ok;
        }
        true
    }

    pub fn load_from_disk(&mut self) -> bool {
        match self.try_load_from_disk() {
            Ok(loaded) => loaded,
            Err(e) => {
                self.set_unreadable_file_aside(&e);
                false
            }
        }
    }

    /// `Ok(false)`: there is no history file yet.
    fn try_load_from_disk(&mut self) -> Result<bool, String> {
        let enc = match fs::read(&self.data_file) {
            Ok(enc) => enc,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.to_string()),
        };
        let plain = dpapi_unprotect(&enc).map_err(|e| format!("decryption failed: {e:?}"))?;
        let text = std::str::from_utf8(plain.as_slice()).map_err(|e| e.to_string())?;
        if !self.load_from_json(text) {
            return Err("unexpected format".into());
        }
        self.sweep_orphan_images();
        Ok(true)
    }

    /// The file may only be unreadable here (another Windows account or PC), so the next save must
    /// not overwrite it. If it cannot be renamed, history stays in memory for this run.
    fn set_unreadable_file_aside(&mut self, reason: &str) {
        let aside = self
            .data_file
            .with_file_name(format!("{UNREADABLE_PREFIX}{}.dat", now_unix_secs()));
        let renamed = fs::rename(&self.data_file, &aside);
        self.keep_file = renamed.is_err();
        let outcome = match renamed {
            Ok(()) => format!("kept as {}", aside.display()),
            Err(e) => format!("history will not be saved, renaming failed: {e}"),
        };
        log_msg(
            LogLevel::Warn,
            "clipboard",
            &format!("Clipboard history could not be read ({reason}); {outcome}"),
        );
    }

    pub fn sweep_orphan_images(&self) {
        let Ok(rd) = fs::read_dir(&self.images_dir) else {
            return;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let referenced = self.entries.iter().any(|e| {
                matches!(&e.kind, ClipboardEntryKind::Image { image_id, .. } if image_id.eq_ignore_ascii_case(stem))
            });
            if !referenced {
                let _ = fs::remove_file(&path);
            }
        }
    }

    pub fn clear_all(&mut self) -> bool {
        self.entries.clear();
        let mut ok = true;
        if self.data_file.exists() && fs::remove_file(&self.data_file).is_err() {
            ok = false;
        }
        ok &= remove_unreadable_copies(&self.data_file);
        self.keep_file = false;
        if let Ok(rd) = fs::read_dir(&self.images_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("bin")
                    && fs::remove_file(&p).is_err()
                {
                    ok = false;
                }
            }
        }
        let _ = fs::remove_dir(&self.images_dir);
        ok
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<ClipboardEntry> {
        let ql = query.trim().to_lowercase();
        let mut pinned_out = Vec::new();
        let mut regular_out = Vec::new();
        for entry in &self.entries {
            let matches = if ql.is_empty() {
                true
            } else {
                match &entry.kind {
                    ClipboardEntryKind::Text(t) => t.to_lowercase().contains(&ql),
                    ClipboardEntryKind::Image { width, height, .. } => {
                        let s = format!("image {width}x{height}");
                        s.contains(&ql)
                    }
                }
            };
            if matches {
                if entry.pinned {
                    pinned_out.push(entry.clone());
                } else {
                    regular_out.push(entry.clone());
                }
            }
        }
        pinned_out.extend(regular_out);
        pinned_out.truncate(limit);
        pinned_out
    }
}

fn read_clipboard_bytes_bounded(format: u32, max_bytes: usize) -> Option<Vec<u8>> {
    // SAFETY: Called only while `ClipboardSession` holds `OpenClipboard`. Copies strictly up to
    // `GlobalSize(hglobal).min(max_bytes)` bytes while locked via `GlobalLockGuard`.
    unsafe {
        let handle = GetClipboardData(format).ok()?;
        if handle.0.is_null() {
            return None;
        }
        let hglobal = HGLOBAL(handle.0);
        let size = GlobalSize(hglobal);
        if size == 0 {
            return None;
        }
        let to_copy = size.min(max_bytes);
        let lock = GlobalLockGuard::lock(hglobal)?;
        let slice = std::slice::from_raw_parts(lock.ptr, to_copy);
        Some(slice.to_vec())
    }
}

fn decode_utf16_bounded(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity((bytes.len() / 2).min(4096));
    for &[lo, hi] in bytes.as_chunks::<2>().0 {
        let ch = u16::from_le_bytes([lo, hi]);
        if ch == 0 {
            break;
        }
        units.push(ch);
    }
    String::from_utf16_lossy(&units)
}

fn register_format_id(name: PCWSTR) -> u32 {
    // SAFETY: `name` is a static NUL-terminated UTF-16 string literal (`w!(...)`).
    unsafe { RegisterClipboardFormatW(name) }
}

fn write_hglobal_format(format: u32, bytes: &[u8]) -> bool {
    // SAFETY: Caller holds `OpenClipboard`; on any failure before `SetClipboardData` takes
    // ownership, `hmem` is freed with `GlobalFree`.
    unsafe {
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else {
            return false;
        };
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(hmem);
        if SetClipboardData(format, HANDLE(hmem.0)).is_err() {
            let _ = GlobalFree(hmem);
            return false;
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Global event-driven service (0 threads, 0 hooks when disabled)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListenerLifecycle {
    Starting,
    Running(isize),
    Exited,
}

struct ListenerExitGuard(Arc<ClipboardRuntime>);

impl Drop for ListenerExitGuard {
    fn drop(&mut self) {
        if let Ok(mut st) = self.0.lifecycle.0.lock() {
            *st = ListenerLifecycle::Exited;
            self.0.lifecycle.1.notify_all();
        }
    }
}

struct ClipboardRuntime {
    enabled: AtomicBool,
    paused_until_unix: AtomicU64,
    own_sequence: AtomicU32,
    listener_hwnd: AtomicIsize,
    lifecycle: (Mutex<ListenerLifecycle>, Condvar),
    thread: Mutex<Option<JoinHandle<()>>>,
    store: Mutex<Option<ClipboardHistoryStore>>,
}

static CLIPBOARD_RUNTIME: OnceLock<Arc<ClipboardRuntime>> = OnceLock::new();

fn runtime() -> &'static Arc<ClipboardRuntime> {
    CLIPBOARD_RUNTIME.get_or_init(|| {
        Arc::new(ClipboardRuntime {
            enabled: AtomicBool::new(false),
            paused_until_unix: AtomicU64::new(0),
            own_sequence: AtomicU32::new(0),
            listener_hwnd: AtomicIsize::new(0),
            lifecycle: (Mutex::new(ListenerLifecycle::Exited), Condvar::new()),
            thread: Mutex::new(None),
            store: Mutex::new(None),
        })
    })
}

/// Temporarily pauses clipboard history capture until `until_unix` (runtime-only, zero disk spam).
pub fn set_clipboard_paused_until_unix(until_unix: Option<u64>) {
    runtime()
        .paused_until_unix
        .store(until_unix.unwrap_or(0), Ordering::Release);
}

/// Returns `true` if clipboard history capture is currently paused.
pub fn is_clipboard_paused() -> bool {
    let Some(rt) = CLIPBOARD_RUNTIME.get() else {
        return false;
    };
    let until = rt.paused_until_unix.load(Ordering::Acquire);
    until > 0 && now_unix_secs() < until
}

fn capture_current_clipboard(rt: &ClipboardRuntime, owner_hwnd: HWND) {
    if !rt.enabled.load(Ordering::Acquire) {
        return;
    }
    let pause_until = rt.paused_until_unix.load(Ordering::Acquire);
    if pause_until > 0 && now_unix_secs() < pause_until {
        return;
    }
    // SAFETY: Pure USER32 sequence query.
    let seq_before = unsafe { GetClipboardSequenceNumber() };
    if seq_before != 0 && seq_before == rt.own_sequence.load(Ordering::Acquire) {
        return;
    }

    let exclude_fmt = register_format_id(w!("ExcludeClipboardContentFromMonitorProcessing"));
    let can_inc_fmt = register_format_id(w!("CanIncludeInClipboardHistory"));
    let png_fmt = register_format_id(w!("PNG"));

    enum CapturedPayload {
        Text(String),
        Image {
            bytes: ZeroizingBytes,
            width: u32,
            height: u32,
            is_png: bool,
        },
    }

    let payload = {
        let Some(_sess) = ClipboardSession::open_with_retry(owner_hwnd) else {
            return;
        };
        // SAFETY: Called while clipboard is open.
        let has_exclude =
            exclude_fmt != 0 && unsafe { IsClipboardFormatAvailable(exclude_fmt).is_ok() };
        let can_inc_bytes =
            if can_inc_fmt != 0 && unsafe { IsClipboardFormatAvailable(can_inc_fmt).is_ok() } {
                read_clipboard_bytes_bounded(can_inc_fmt, 16)
            } else {
                None
            };
        if should_skip_clipboard_for_privacy(has_exclude, can_inc_bytes.as_deref()) {
            return;
        }

        // Prefer UTF-16 text when present so spreadsheet cells stay text rather than raster blobs.
        if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT_ID).is_ok() } {
            let mut raw = match read_clipboard_bytes_bounded(CF_UNICODETEXT_ID, MAX_CLIP_TEXT_BYTES)
            {
                Some(b) => b,
                None => return,
            };
            let text = decode_utf16_bounded(&raw);
            zeroize_bytes(&mut raw);
            Some(CapturedPayload::Text(text))
        } else if png_fmt != 0 && unsafe { IsClipboardFormatAvailable(png_fmt).is_ok() } {
            read_clipboard_bytes_bounded(png_fmt, MAX_CLIP_IMAGE_BYTES).and_then(|raw| {
                let zb = ZeroizingBytes::new(raw);
                let (w, h) = validate_png_dimensions(zb.as_slice())?;
                Some(CapturedPayload::Image {
                    bytes: zb,
                    width: w,
                    height: h,
                    is_png: true,
                })
            })
        } else if unsafe { IsClipboardFormatAvailable(CF_DIB_ID).is_ok() } {
            read_clipboard_bytes_bounded(CF_DIB_ID, MAX_CLIP_IMAGE_BYTES).and_then(|raw| {
                let zb = ZeroizingBytes::new(raw);
                let (w, h) = validate_dib_dimensions(zb.as_slice())?;
                Some(CapturedPayload::Image {
                    bytes: zb,
                    width: w,
                    height: h,
                    is_png: false,
                })
            })
        } else {
            None
        }
    };

    // Re-check clipboard sequence number after releasing clipboard lock: if another copy
    // (such as a password manager) arrived mid-read, drop this capture cleanly.
    let seq_after = unsafe { GetClipboardSequenceNumber() };
    if seq_after != seq_before {
        return;
    }

    let Some(payload) = payload else {
        return;
    };
    if let Ok(mut guard) = rt.store.lock() {
        let store = guard.get_or_insert_with(ClipboardHistoryStore::from_current_paths);
        let changed = match payload {
            CapturedPayload::Text(t) => store.push_text(t),
            CapturedPayload::Image {
                bytes,
                width,
                height,
                is_png,
            } => store.push_image_bytes(bytes.as_slice(), width, height, is_png),
        };
        if changed {
            let _ = store.save_to_disk();
        }
    }
}

unsafe extern "system" fn clipboard_listener_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_CLIPBOARDUPDATE_ID => {
                if let Some(rt) = CLIPBOARD_RUNTIME.get() {
                    capture_current_clipboard(rt, hwnd);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = RemoveClipboardFormatListener(hwnd);
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

fn run_listener_thread(rt: Arc<ClipboardRuntime>) {
    let _exit_guard = ListenerExitGuard(Arc::clone(&rt));
    if !rt.enabled.load(Ordering::Acquire) {
        return;
    }
    // SAFETY: Creates a dedicated hidden `HWND_MESSAGE` window on this background thread, registers
    // `AddClipboardFormatListener`, and sleeps in `GetMessageW` (0% idle CPU) until `WM_CLOSE`.
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        let cls = w!("GlassShellClipboardListener");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(clipboard_listener_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: cls,
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);
        if !rt.enabled.load(Ordering::Acquire) {
            return;
        }
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            cls,
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return;
        };
        if AddClipboardFormatListener(hwnd).is_err() {
            let _ = DestroyWindow(hwnd);
            return;
        }
        let cancelled = match rt.lifecycle.0.lock() {
            Ok(mut st) => {
                if !rt.enabled.load(Ordering::SeqCst) {
                    true
                } else {
                    rt.listener_hwnd.store(hwnd.0 as isize, Ordering::SeqCst);
                    *st = ListenerLifecycle::Running(hwnd.0 as isize);
                    rt.lifecycle.1.notify_all();
                    false
                }
            }
            Err(_) => true,
        };
        if cancelled {
            let _ = RemoveClipboardFormatListener(hwnd);
            let _ = DestroyWindow(hwnd);
            return;
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = RemoveClipboardFormatListener(hwnd);
        rt.listener_hwnd.store(0, Ordering::SeqCst);
    }
}

/// Enables or disables the local DPAPI clipboard history listener (`0%` CPU/threads when `false`).
pub fn set_clipboard_history_enabled(enabled: bool) {
    let rt = runtime();
    let prev = rt.enabled.swap(enabled, Ordering::SeqCst);
    if enabled && !prev {
        if let Ok(mut guard) = rt.store.lock() {
            if guard.is_none() {
                *guard = Some(ClipboardHistoryStore::from_current_paths());
            }
        }
        let rt_bg = Arc::clone(rt);
        if let Ok(mut th) = rt.thread.lock() {
            if th.is_none() {
                if let Ok(mut st) = rt.lifecycle.0.lock() {
                    *st = ListenerLifecycle::Starting;
                }
                let spawned = thread::Builder::new()
                    .name("glass-clipboard-listener".into())
                    .spawn(move || run_listener_thread(rt_bg))
                    .ok();
                if spawned.is_none() {
                    if let Ok(mut st) = rt.lifecycle.0.lock() {
                        *st = ListenerLifecycle::Exited;
                        rt.lifecycle.1.notify_all();
                    }
                }
                *th = spawned;
            }
        }
    } else if !enabled && prev {
        let observed = {
            let (lock, cv) = &rt.lifecycle;
            if let Ok(guard) = lock.lock() {
                let res = cv.wait_timeout_while(guard, Duration::from_secs(2), |st| {
                    matches!(*st, ListenerLifecycle::Starting)
                });
                res.map(|(g, _)| *g).unwrap_or(ListenerLifecycle::Starting)
            } else {
                ListenerLifecycle::Exited
            }
        };
        let raw = match observed {
            ListenerLifecycle::Running(h) => {
                let prev_h = rt.listener_hwnd.swap(0, Ordering::SeqCst);
                if h != 0 {
                    h
                } else {
                    prev_h
                }
            }
            _ => rt.listener_hwnd.swap(0, Ordering::SeqCst),
        };
        let mut can_join = matches!(observed, ListenerLifecycle::Exited);
        if raw != 0 {
            // SAFETY: Posting `WM_CLOSE` asynchronously to the listener thread's `HWND_MESSAGE`.
            let posted = unsafe {
                PostMessageW(HWND(raw as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok()
            };
            let alive = unsafe { IsWindow(HWND(raw as *mut _)).as_bool() };
            if posted || !alive {
                can_join = true;
            }
        } else if matches!(observed, ListenerLifecycle::Running(0)) {
            can_join = true;
        }
        if let Ok(mut th) = rt.thread.lock() {
            if let Some(handle) = th.take() {
                if can_join {
                    let _ = handle.join();
                }
            }
        }
    }
}

pub fn is_clipboard_history_enabled() -> bool {
    CLIPBOARD_RUNTIME
        .get()
        .map(|rt| rt.enabled.load(Ordering::Acquire))
        .unwrap_or(false)
}

/// Searches cached clipboard history entries (returns empty without disk I/O when disabled).
pub fn search_clipboard_history(query: &str, limit: usize) -> Vec<ClipboardEntry> {
    if !is_clipboard_history_enabled() {
        return Vec::new();
    }
    let rt = runtime();
    let Ok(mut guard) = rt.store.lock() else {
        return Vec::new();
    };
    let store = guard.get_or_insert_with(ClipboardHistoryStore::from_current_paths);
    store.search(query, limit)
}

/// Pure-Rust decoder for uncompressed `BITMAPINFOHEADER` (`CF_DIB`) 24/32bpp payloads into
/// premultiplied BGRA8 thumbnails capped at `max_dim × max_dim`.
///
/// Validates header size, dimensions (`<= 8 MP`), bit depth, compression (`BI_RGB = 0`),
/// and exact row stride/bounds using checked math before reading any pixel byte.
pub fn decode_dib_thumbnail_bgra(raw: &[u8], max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    if raw.len() < 40 || max_dim == 0 {
        return None;
    }
    let header_size = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
    if header_size < 40 || header_size > raw.len() {
        return None;
    }
    let (src_w, src_h) = validate_dib_dimensions(raw)?;
    let raw_h = i32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
    let top_down = raw_h < 0;
    let bit_count = u16::from_le_bytes([raw[14], raw[15]]);
    let compression = u32::from_le_bytes([raw[16], raw[17], raw[18], raw[19]]);
    let clr_used = u32::from_le_bytes([raw[32], raw[33], raw[34], raw[35]]) as usize;
    // Only uncompressed `BI_RGB` 24bpp and 32bpp are decoded in pure Rust; other formats fall back to WIC.
    if compression != 0 || (bit_count != 24 && bit_count != 32) {
        return None;
    }
    let palette_bytes = clr_used.checked_mul(4)?;
    let pixel_offset = header_size.checked_add(palette_bytes)?;
    if pixel_offset >= raw.len() {
        return None;
    }
    let bpp = (bit_count / 8) as usize;
    let row_bytes = (src_w as usize).checked_mul(bpp)?;
    let row_stride = row_bytes.checked_add(3)? & !3;
    let total_bytes = row_stride.checked_mul(src_h as usize)?;
    if pixel_offset.checked_add(total_bytes)? > raw.len() {
        return None;
    }

    let scale = (max_dim as f32 / src_w.max(src_h) as f32).min(1.0);
    let dst_w = ((src_w as f32 * scale).round() as u32).clamp(1, max_dim);
    let dst_h = ((src_h as f32 * scale).round() as u32).clamp(1, max_dim);
    let out_len = (dst_w as usize)
        .checked_mul(dst_h as usize)?
        .checked_mul(4)?;
    let mut out = vec![0u8; out_len];

    for dy in 0..dst_h {
        let sy0 = ((dy as u64) * (src_h as u64) / (dst_h as u64)) as u32;
        let row_idx = if top_down {
            sy0 as usize
        } else {
            (src_h - 1 - sy0) as usize
        };
        let row_start = pixel_offset + row_idx * row_stride;
        for dx in 0..dst_w {
            let sx0 = ((dx as u64) * (src_w as u64) / (dst_w as u64)) as usize;
            let sp = row_start + sx0 * bpp;
            let b = raw[sp];
            let g = raw[sp + 1];
            let r = raw[sp + 2];
            let a = if bpp == 4 {
                let raw_a = raw[sp + 3];
                if raw_a == 0 {
                    255
                } else {
                    raw_a
                }
            } else {
                255
            };
            let dp = ((dy as usize) * (dst_w as usize) + (dx as usize)) * 4;
            if a == 255 {
                out[dp] = b;
                out[dp + 1] = g;
                out[dp + 2] = r;
                out[dp + 3] = 255;
            } else {
                let af = a as u16;
                out[dp] = ((b as u16 * af + 127) / 255) as u8;
                out[dp + 1] = ((g as u16 * af + 127) / 255) as u8;
                out[dp + 2] = ((r as u16 * af + 127) / 255) as u8;
                out[dp + 3] = a;
            }
        }
    }
    Some((dst_w, dst_h, out))
}

pub(crate) fn decode_wic_thumbnail_bgra(raw: &[u8], max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    if raw.is_empty() || max_dim == 0 || raw.len() > MAX_CLIP_IMAGE_BYTES {
        return None;
    }
    // SAFETY: Caller initializes COM apartment (`ComApartmentGuard`) on background worker thread;
    // `raw` stays valid for the synchronous `SHCreateMemStream` + `CreateDecoderFromStream` decode.
    unsafe {
        let mem_stream = SHCreateMemStream(Some(raw))?;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&mem_stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        validate_image_dimensions(src_w, src_h)?;
        let scale = (max_dim as f32 / src_w.max(src_h) as f32).min(1.0);
        let dst_w = ((src_w as f32 * scale).round() as u32).clamp(1, max_dim);
        let dst_h = ((src_h as f32 * scale).round() as u32).clamp(1, max_dim);
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let stride = dst_w.checked_mul(4)?;
        let out_len = (stride as usize).checked_mul(dst_h as usize)?;
        let mut pixels = vec![0u8; out_len];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut pixels)
            .ok()?;
        Some((dst_w, dst_h, pixels))
    }
}

/// DPAPI-decrypts a stored clipboard image (`Data/clips/<image_id>.bin`) off the UI thread and
/// decodes PNG/JPEG/BMP (WIC) or raw `CF_DIB` 24/32bpp into a premultiplied BGRA8 thumbnail.
pub fn load_clipboard_image_thumbnail_bgra(
    image_id: &str,
    max_dim: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    if !is_valid_clip_image_id(image_id) || max_dim == 0 {
        return None;
    }
    let dir = paths::current_paths().clipboard_images_dir();
    let enc = fs::read(dir.join(format!("{image_id}.bin"))).ok()?;
    let plain = dpapi_unprotect(&enc).ok()?;
    let _com = crate::com_guard::ComApartmentGuard::init_sta().ok();
    if let Some(res) = decode_wic_thumbnail_bgra(plain.as_slice(), max_dim) {
        return Some(res);
    }
    decode_dib_thumbnail_bgra(plain.as_slice(), max_dim)
}

/// Restores a saved clipboard history entry back onto the Windows clipboard without re-recording it.
pub fn restore_clipboard_entry(entry_id: u64) -> bool {
    let rt = runtime();
    let item = {
        let Ok(guard) = rt.store.lock() else {
            return false;
        };
        let Some(ref store) = *guard else {
            return false;
        };
        match store.entries().iter().find(|e| e.id == entry_id) {
            Some(e) => match &e.kind {
                ClipboardEntryKind::Text(t) => Some((None, Some(t.clone()), false)),
                ClipboardEntryKind::Image {
                    image_id, is_png, ..
                } => store
                    .load_image_plaintext(image_id)
                    .map(|b| (Some(b), None, *is_png)),
            },
            None => None,
        }
    };
    let Some((img_bytes, text_opt, is_png)) = item else {
        return false;
    };

    let Some(_sess) = ClipboardSession::open_with_retry(HWND::default()) else {
        return false;
    };
    // SAFETY: Caller holds `OpenClipboard`.
    unsafe {
        let _ = EmptyClipboard();
    }
    let ok = if let Some(text) = text_opt {
        let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let bytes: Vec<u8> = wide.iter().flat_map(|u| u.to_le_bytes()).collect();
        write_hglobal_format(CF_UNICODETEXT_ID, &bytes)
    } else if let Some(img) = img_bytes {
        let fmt = if is_png {
            register_format_id(w!("PNG"))
        } else {
            CF_DIB_ID
        };
        fmt != 0 && write_hglobal_format(fmt, img.as_slice())
    } else {
        false
    };
    if ok {
        // SAFETY: Query sequence number while still holding clipboard so listener skips our own write.
        let seq = unsafe { GetClipboardSequenceNumber() };
        rt.own_sequence.store(seq, Ordering::Release);
    }
    ok
}

/// Permanently removes `Data/clipboard.dat` and all encrypted image blobs under `Data/clips/`.
pub fn clear_clipboard_history() -> bool {
    let rt = runtime();
    if let Ok(mut guard) = rt.store.lock() {
        let store = guard.get_or_insert_with(ClipboardHistoryStore::from_current_paths);
        return store.clear_all();
    }
    // Fallback if lock poisoned: remove owned files directly via resolved paths.
    let p = paths::current_paths();
    let _ = fs::remove_file(p.clipboard_data_path());
    let _ = remove_unreadable_copies(&p.clipboard_data_path());
    if let Ok(rd) = fs::read_dir(p.clipboard_images_dir()) {
        for e in rd.flatten() {
            if e.path().extension().and_then(|s| s.to_str()) == Some("bin") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let _ = fs::remove_dir(p.clipboard_images_dir());
    true
}

/// Pure helper used by Footprint cleanup / tests to check whether `path` is inside owned clip storage.
pub fn is_owned_clipboard_file(path: &Path) -> bool {
    let p = paths::current_paths();
    path == p.clipboard_data_path() || path.starts_with(p.clipboard_images_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ignores_case_in_any_alphabet() {
        let root = std::env::temp_dir().join("glass_clip_search_case");
        let mut store = ClipboardHistoryStore::new(root.join("clipboard.dat"), root.join("clips"));
        assert!(store.push_text("Привет, Їжак".into()));
        assert_eq!(store.search("привет", 10).len(), 1);
        assert_eq!(store.search("ЇЖАК", 10).len(), 1);
        assert!(store.search("пока", 10).is_empty());
    }

    #[test]
    fn unreadable_history_is_kept_until_cleared() {
        let root = std::env::temp_dir().join(format!("glass_clip_bad_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let data = root.join("clipboard.dat");
        fs::write(&data, b"from another PC").unwrap();
        let copies = || {
            fs::read_dir(&root)
                .unwrap()
                .flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with(UNREADABLE_PREFIX)
                })
                .map(|e| fs::read(e.path()).unwrap())
                .collect::<Vec<_>>()
        };

        let mut store = ClipboardHistoryStore::new(data.clone(), root.join("clips"));
        assert!(!store.load_from_disk());
        assert!(store.push_text("new".into()));
        assert!(store.save_to_disk());
        assert_eq!(copies(), [b"from another PC".to_vec()]);

        assert!(store.clear_all());
        assert!(copies().is_empty() && !data.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn privacy_filter_blocks_exclude_format_and_zero_can_include_dword() {
        assert!(should_skip_clipboard_for_privacy(true, None));
        assert!(should_skip_clipboard_for_privacy(
            true,
            Some(&1u32.to_le_bytes())
        ));
        assert!(should_skip_clipboard_for_privacy(
            false,
            Some(&0u32.to_le_bytes())
        ));
        assert!(!should_skip_clipboard_for_privacy(
            false,
            Some(&1u32.to_le_bytes())
        ));
        assert!(!should_skip_clipboard_for_privacy(false, Some(&[0u8, 0u8])));
        assert!(!should_skip_clipboard_for_privacy(false, None));
    }

    #[test]
    fn image_dimension_and_id_validators_enforce_8mp_and_prevent_traversal() {
        assert_eq!(validate_image_dimensions(3840, 2000), Some((3840, 2000)));
        assert_eq!(validate_image_dimensions(3840, 2160), None); // 8.29 MP > 8 MP
        assert_eq!(validate_image_dimensions(0, 100), None);
        assert_eq!(validate_image_dimensions(u32::MAX, 2), None);

        // Valid BITMAPINFOHEADER (40 bytes) with top-down negative height
        let mut dib = vec![0u8; 40];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&640i32.to_le_bytes());
        dib[8..12].copy_from_slice(&(-480i32).to_le_bytes());
        assert_eq!(validate_dib_dimensions(&dib), Some((640, 480)));

        // Oversized DIB rejected before decoding
        dib[4..8].copy_from_slice(&5000i32.to_le_bytes());
        dib[8..12].copy_from_slice(&3000i32.to_le_bytes());
        assert_eq!(validate_dib_dimensions(&dib), None);

        assert!(is_valid_clip_image_id("0123456789abcdef0123456789ABCDEF"));
        assert!(!is_valid_clip_image_id("..\\..\\evil"));
        assert!(!is_valid_clip_image_id("short"));
    }

    #[test]
    fn dpapi_roundtrip_zeroization_and_store_caps_work_cleanly() {
        let mut secret = b"top-secret-glass-clipboard-payload".to_vec();
        let enc = dpapi_protect(&secret).expect("DPAPI protect");
        assert_ne!(enc.as_slice(), secret.as_slice());
        zeroize_bytes(&mut secret);
        assert!(secret.iter().all(|&b| b == 0));

        let dec = dpapi_unprotect(&enc).expect("DPAPI unprotect");
        assert_eq!(dec.as_slice(), b"top-secret-glass-clipboard-payload");

        let root = std::env::temp_dir().join(format!("glass_clip_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let data_file = root.join("clipboard.dat");
        let clips_dir = root.join("clips");

        let mut store = ClipboardHistoryStore::new(data_file.clone(), clips_dir.clone());
        assert!(!store.push_text("   ".into()));
        assert!(!store.push_text("a".repeat(MAX_CLIP_TEXT_CHARS + 1)));
        assert!(store.push_text("hello world".into()));
        assert!(store.push_text("second item".into()));
        assert!(store.push_text("hello world".into())); // dedup promotes to index 0
        assert_eq!(store.entries().len(), 2);
        assert_eq!(
            store.entries()[0].kind,
            ClipboardEntryKind::Text("hello world".into())
        );

        // Enforce <= 30 image cap and verify evicted files are removed from disk
        for i in 0..35u32 {
            let mut bytes = vec![0u8; 64];
            bytes[0..4].copy_from_slice(&i.to_le_bytes());
            assert!(store.push_image_bytes(&bytes, 16, 16, false));
        }
        let img_count = store
            .entries()
            .iter()
            .filter(|e| matches!(e.kind, ClipboardEntryKind::Image { .. }))
            .count();
        assert_eq!(img_count, MAX_CLIP_IMAGES);

        assert!(store.save_to_disk());
        assert!(data_file.exists());
        let raw_on_disk = fs::read(&data_file).expect("read encrypted clipboard.dat");
        assert!(
            !raw_on_disk.windows(11).any(|w| w == b"hello world"),
            "plaintext must never appear in DPAPI-encrypted clipboard.dat"
        );

        let mut reloaded = ClipboardHistoryStore::new(data_file.clone(), clips_dir.clone());
        assert!(reloaded.load_from_disk());
        assert_eq!(reloaded.entries().len(), store.entries().len());
        assert_eq!(reloaded.search("hello", 5).len(), 1);

        assert!(reloaded.clear_all());
        assert!(!data_file.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn pinned_entries_and_pinned_image_bytes_are_strictly_bounded() {
        let root = std::env::temp_dir().join(format!("glass_clip_pin_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut store = ClipboardHistoryStore::new(root.join("clipboard.dat"), root.join("clips"));

        // Cap pinned text entries at MAX_CLIP_PINNED_ENTRIES (20), evicting oldest pinned entries.
        for i in 0..(MAX_CLIP_PINNED_ENTRIES + 5) {
            assert!(store.push_text(format!("pin-{i}")));
            let id = store.entries()[0].id;
            if i < MAX_CLIP_PINNED_ENTRIES {
                assert!(store.set_entry_pinned(id, true).is_ok());
            } else {
                assert_eq!(
                    store.set_entry_pinned(id, true),
                    Err("pinned_entry_limit_reached")
                );
                // Force-mark pinned to test enforce_limits eviction (e.g., tampered clipboard.dat).
                store.entries[0].pinned = true;
            }
        }
        store.enforce_limits();
        let pinned_after_text = store.entries().iter().filter(|e| e.pinned).count();
        assert_eq!(pinned_after_text, MAX_CLIP_PINNED_ENTRIES);
        // Newest pinned entry (`pin-24`) is retained while oldest (`pin-0`) was evicted.
        assert!(store.entries().iter().any(|e| {
            e.pinned && matches!(&e.kind, ClipboardEntryKind::Text(t) if t == "pin-24")
        }));
        assert!(!store
            .entries()
            .iter()
            .any(|e| { matches!(&e.kind, ClipboardEntryKind::Text(t) if t == "pin-0") }));

        // Cap total pinned image bytes at MAX_CLIP_PINNED_IMAGE_BYTES (16 MiB).
        store.entries.clear();
        let mk_img = |id: u64, img_id: &str, pinned: bool| ClipboardEntry {
            id,
            pinned,
            timestamp_unix: 1,
            kind: ClipboardEntryKind::Image {
                image_id: img_id.to_string(),
                width: 64,
                height: 64,
                is_png: true,
                fingerprint: id,
            },
        };
        let id_new = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let id_mid = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let id_old = "cccccccccccccccccccccccccccccccc";
        store.entries.push(mk_img(3, id_new, true));
        store.entries.push(mk_img(2, id_mid, true));
        store.entries.push(mk_img(1, id_old, true));

        let size_fn = |id: &str| match id {
            s if s == id_new => 10 * 1024 * 1024,
            s if s == id_mid => 5 * 1024 * 1024,
            s if s == id_old => 4 * 1024 * 1024,
            _ => 0,
        };
        let evicted = store.enforce_limits_with(size_fn);
        assert_eq!(evicted, vec![id_old.to_string()]);
        assert_eq!(store.entries().len(), 2);

        // Reject pinning an oversized image that would push total pinned bytes past 16 MiB.
        let id_big = "dddddddddddddddddddddddddddddddd";
        store.entries.insert(0, mk_img(4, id_big, false));
        let res = store.set_entry_pinned_with(4, true, |id| match id {
            s if s == id_big => 2 * 1024 * 1024,
            s => size_fn(s),
        });
        assert_eq!(res, Err("pinned_image_bytes_limit_reached"));
        assert!(!store.entries()[0].pinned);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn dib_thumbnail_decoder_handles_24bpp_32bpp_and_rejects_bad_ids() {
        // Reject path traversal, NUL, and malformed IDs before touching disk.
        assert_eq!(load_clipboard_image_thumbnail_bgra("../secret", 32), None);
        assert_eq!(
            load_clipboard_image_thumbnail_bgra("0123\0abcdef0123456789abcdef01234", 32),
            None
        );
        assert_eq!(load_clipboard_image_thumbnail_bgra("not-hex", 32), None);

        // Build a 2x2 24bpp bottom-up BI_RGB DIB (stride = 8 bytes padded from 6).
        let mut dib24 = vec![0u8; 40 + 16];
        dib24[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib24[4..8].copy_from_slice(&2i32.to_le_bytes());
        dib24[8..12].copy_from_slice(&2i32.to_le_bytes());
        dib24[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib24[14..16].copy_from_slice(&24u16.to_le_bytes());
        // Bottom row (y=1): blue, green. Top row (y=0): red, white.
        dib24[40..46].copy_from_slice(&[255, 0, 0, 0, 255, 0]);
        dib24[48..54].copy_from_slice(&[0, 0, 255, 255, 255, 255]);
        let (w, h, px) = decode_dib_thumbnail_bgra(&dib24, 32).expect("24bpp DIB decode");
        assert_eq!((w, h), (2, 2));
        assert_eq!(&px[0..4], &[0, 0, 255, 255]); // top-left red
        assert_eq!(&px[8..12], &[255, 0, 0, 255]); // bottom-left blue

        // Truncated 24bpp DIB must return None safely.
        assert_eq!(decode_dib_thumbnail_bgra(&dib24[..50], 32), None);

        // Build a 2x1 32bpp top-down BI_RGB DIB with half-alpha premultiply check.
        let mut dib32 = vec![0u8; 40 + 8];
        dib32[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib32[4..8].copy_from_slice(&2i32.to_le_bytes());
        dib32[8..12].copy_from_slice(&(-1i32).to_le_bytes());
        dib32[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib32[14..16].copy_from_slice(&32u16.to_le_bytes());
        dib32[40..48].copy_from_slice(&[200, 100, 50, 128, 10, 20, 30, 0]);
        let (w32, h32, px32) = decode_dib_thumbnail_bgra(&dib32, 16).expect("32bpp DIB decode");
        assert_eq!((w32, h32), (2, 1));
        assert_eq!(px32[3], 128);
        assert!(px32[0] < 120); // premultiplied B
        assert_eq!(px32[7], 255); // XRGB alpha == 0 treated as opaque
    }
}
