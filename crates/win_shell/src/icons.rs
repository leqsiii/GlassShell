use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDIBits, GetObjectW,
    SelectObject, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FileAttributeTagInfo, GetDriveTypeW, GetFileInformationByHandleEx,
    GetFinalPathNameByHandleW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE,
    FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_NAME_NORMALIZED,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GETFINALPATHNAMEBYHANDLE_FLAGS, OPEN_EXISTING, VOLUME_NAME_DOS,
};
use windows::Win32::System::SystemServices::{
    IO_REPARSE_TAG_APPEXECLINK, IO_REPARSE_TAG_CLOUD, IO_REPARSE_TAG_CLOUD_MASK,
    IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK, IO_REPARSE_TAG_WOF,
};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    ExtractIconExW, IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW,
    SHGetImageList, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SYSICONINDEX, SHIL_EXTRALARGE,
    SHIL_JUMBO, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, DrawIconEx, GetClassLongPtrW, GetIconInfo, SendMessageTimeoutW, DI_NORMAL,
    GCLP_HICON, HICON, ICONINFO, ICON_BIG, ICON_SMALL2, SMTO_ABORTIFHUNG, WM_GETICON,
};

struct DcGuard(HDC);
impl Drop for DcGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct BitmapGuard(HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }
}

struct FileHandleGuard(HANDLE);
impl Drop for FileHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            // SAFETY: `self.0` is an owned file handle returned by `CreateFileW` and closed once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

const CLOUD_DEHYDRATED_ATTR_MASK: u32 = FILE_ATTRIBUTE_OFFLINE.0
    | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReparsePolicy {
    AllowDirect,
    AllowIfLocalScoopTarget,
    Block,
}

/// Rejects empty, NUL-containing, UNC (`\\server\...`, `//server/...`), Win32 device
/// (`\\.\`, `\\?\`, `//./`, `//?/`), NT object (`\??\`), and non-drive-rooted paths
/// before touching the filesystem.
pub fn is_blocked_icon_path_lexical(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || path.contains('\0') {
        return true;
    }
    if trimmed.starts_with(r"\\")
        || trimmed.starts_with("//")
        || trimmed.starts_with(r"\??\")
        || trimmed.starts_with("/??/")
        || trimmed.starts_with(r"\\.\")
        || trimmed.starts_with(r"\\?\")
    {
        return true;
    }
    extract_drive_letter(trimmed).is_none()
}

/// Extracts the uppercase ASCII drive letter from a rooted drive path (`C:\...` or `C:/...`).
fn extract_drive_letter(path: &str) -> Option<u8> {
    let bytes = path.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        Some(bytes[0].to_ascii_uppercase())
    } else {
        None
    }
}

fn is_local_drive_letter(drive: u8) -> bool {
    let root: [u16; 4] = [drive as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: `root` is a NUL-terminated UTF-16 drive root string (`X:\`).
    let kind = unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) };
    matches!(
        kind,
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM | DRIVE_RAMDISK
    )
}

/// A rooted path on a drive of this PC, so touching it cannot wait for a server.
pub(crate) fn is_on_local_drive(path: &str) -> bool {
    !is_blocked_icon_path_lexical(path)
        && extract_drive_letter(path.trim()).is_some_and(is_local_drive_letter)
}

fn is_cloud_reparse_tag(tag: u32) -> bool {
    (tag & !IO_REPARSE_TAG_CLOUD_MASK) == IO_REPARSE_TAG_CLOUD
}

/// Returns true when `path` sits inside a known Scoop app/shim directory (`\scoop\apps\...`,
/// `\scoop\shims\...`, or `%SCOOP%`/`%SCOOP_GLOBAL%` equivalent).
fn is_scoop_alias_path(path: &str) -> bool {
    let norm = path.trim().replace('/', "\\").to_ascii_lowercase();
    if norm.contains(r"\scoop\apps\") || norm.contains(r"\scoop\shims\") {
        return true;
    }
    for var in ["SCOOP", "SCOOP_GLOBAL"] {
        if let Ok(root) = std::env::var(var) {
            let root_norm = root
                .trim()
                .trim_end_matches(['\\', '/'])
                .replace('/', "\\")
                .to_ascii_lowercase();
            if !root_norm.is_empty()
                && (norm.starts_with(&format!(r"{root_norm}\apps\"))
                    || norm.starts_with(&format!(r"{root_norm}\shims\")))
            {
                return true;
            }
        }
    }
    false
}

/// Classifies a filesystem reparse point by its kernel reparse tag, attributes, and path:
/// - `IO_REPARSE_TAG_APPEXECLINK`: WindowsApps / MSIX App Execution Aliases (local only) -> Allow
/// - `IO_REPARSE_TAG_WOF`: CompactOS / Windows Overlay Filter compressed local files -> Allow
/// - `IO_REPARSE_TAG_CLOUD*`: OneDrive / Cloud Files -> Allow for directories and locally hydrated
///   files; Block dehydrated cloud-only placeholders so icon extraction never triggers downloads.
/// - `IO_REPARSE_TAG_MOUNT_POINT` / `IO_REPARSE_TAG_SYMLINK`: Allow ONLY for Scoop local aliases
///   whose raw reparse target is verified non-UNC and on a local drive; Block all unknown links.
/// - Any other reparse tag (DFS, NFS, unknown filters): Block.
fn classify_reparse_point(path: &str, attrs: u32, reparse_tag: u32) -> ReparsePolicy {
    if reparse_tag == IO_REPARSE_TAG_APPEXECLINK || reparse_tag == IO_REPARSE_TAG_WOF {
        return ReparsePolicy::AllowDirect;
    }
    if is_cloud_reparse_tag(reparse_tag) {
        let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
        let is_dehydrated = (attrs & CLOUD_DEHYDRATED_ATTR_MASK) != 0;
        return if is_dir || !is_dehydrated {
            ReparsePolicy::AllowDirect
        } else {
            ReparsePolicy::Block
        };
    }
    if (reparse_tag == IO_REPARSE_TAG_MOUNT_POINT || reparse_tag == IO_REPARSE_TAG_SYMLINK)
        && is_scoop_alias_path(path)
    {
        return ReparsePolicy::AllowIfLocalScoopTarget;
    }
    ReparsePolicy::Block
}

/// Validates a raw reparse target string (from `FSCTL_GET_REPARSE_POINT` / `fs::read_link`)
/// without traversing it. Rejects UNC, `\??\UNC\`, `\\?\UNC\`, device paths, and remote drives.
fn is_safe_local_reparse_target_with<F>(target: &str, mut is_local_drive: F) -> bool
where
    F: FnMut(u8) -> bool,
{
    let trimmed = target.trim();
    if trimmed.is_empty() || target.contains('\0') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with(r"\\?\unc\")
        || lower.starts_with(r"\??\unc\")
        || lower.starts_with("//?/unc/")
        || lower.starts_with("/??/unc/")
        || lower.starts_with(r"\\.\")
        || lower.starts_with("//./")
    {
        return false;
    }
    // Strip a single extended/NT local-drive prefix (`\\?\C:\...` or `\??\C:\...`) when present.
    let candidate = if let Some(rest) = trimmed
        .strip_prefix(r"\\?\")
        .or_else(|| trimmed.strip_prefix(r"\??\"))
    {
        if extract_drive_letter(rest).is_none() {
            return false;
        }
        rest
    } else {
        trimmed
    };

    if candidate.starts_with(r"\\") || candidate.starts_with("//") {
        return false;
    }
    if let Some(drive) = extract_drive_letter(candidate) {
        return is_local_drive(drive);
    }
    // Relative non-rooted symlink target (e.g. `..\1.2.3\app.exe`) stays on the already-verified
    // local drive as long as it contains no drive/stream colon and no leading slash.
    !candidate.starts_with('\\') && !candidate.starts_with('/') && !candidate.contains(':')
}

/// Checks that a `GetFinalPathNameByHandleW` result (`VOLUME_NAME_DOS`) is a non-UNC local drive path.
fn is_safe_final_dos_path_with<F>(final_path: &str, mut is_local_drive: F) -> bool
where
    F: FnMut(u8) -> bool,
{
    if final_path.is_empty() || final_path.contains('\0') {
        return false;
    }
    let lower = final_path.to_ascii_lowercase();
    if lower.starts_with(r"\\?\unc\") || lower.starts_with(r"\\.\") {
        return false;
    }
    let stripped = final_path.strip_prefix(r"\\?\").unwrap_or(final_path);
    if stripped.starts_with(r"\\") || stripped.starts_with("//") {
        return false;
    }
    match extract_drive_letter(stripped) {
        Some(drive) => is_local_drive(drive),
        None => false,
    }
}

fn verify_final_handle_path(handle: HANDLE) -> bool {
    let flags = GETFINALPATHNAMEBYHANDLE_FLAGS(VOLUME_NAME_DOS.0 | FILE_NAME_NORMALIZED.0);
    let mut buf = vec![0u16; 512];
    // SAFETY: `handle` is an open file handle and `buf` is a writable UTF-16 slice.
    let len = unsafe { GetFinalPathNameByHandleW(handle, &mut buf, flags) };
    if len == 0 {
        return false;
    }
    if (len as usize) >= buf.len() {
        buf.resize((len as usize) + 1, 0);
        // SAFETY: `handle` is still open and `buf` was resized to accommodate the required length.
        let len2 = unsafe { GetFinalPathNameByHandleW(handle, &mut buf, flags) };
        if len2 == 0 || (len2 as usize) >= buf.len() {
            return false;
        }
        let s = String::from_utf16_lossy(&buf[..len2 as usize]);
        return is_safe_final_dos_path_with(&s, is_local_drive_letter);
    }
    let s = String::from_utf16_lossy(&buf[..len as usize]);
    is_safe_final_dos_path_with(&s, is_local_drive_letter)
}

/// Lexically normalizes a rooted local drive path (`C:\a\b\..\c` -> `(b'C', ["a", "c"])`),
/// rejecting components with `:` (NTFS alternate data streams).
fn normalize_local_drive_components(path: &str) -> Option<(u8, Vec<String>)> {
    let trimmed = path.trim();
    let drive = extract_drive_letter(trimmed)?;
    let rest = &trimmed[3..];
    let mut parts: Vec<String> = Vec::new();
    for raw in rest.split(['\\', '/']) {
        if raw.is_empty() || raw == "." {
            continue;
        }
        if raw == ".." {
            let _ = parts.pop();
            continue;
        }
        if raw.contains(':') {
            return None;
        }
        parts.push(raw.to_string());
    }
    Some((drive, parts))
}

fn inspect_component_reparse_safe(component_path: &str, is_leaf: bool) -> bool {
    let wide = to_wide(component_path);
    // SAFETY: `wide` is NUL-terminated and lives across `CreateFileW`; the returned handle is
    // immediately wrapped in `FileHandleGuard` so it is closed on every exit path. Opening with
    // `FILE_FLAG_OPEN_REPARSE_POINT` inspects the entry itself without traversing reparse targets.
    let handle = unsafe {
        match CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        ) {
            Ok(h) => h,
            Err(_) => return false,
        }
    };
    if handle.is_invalid() || handle.0.is_null() {
        return false;
    }
    let guard = FileHandleGuard(handle);
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: `guard.0` is an open handle with `FILE_READ_ATTRIBUTES`, and `info` is a valid
    // stack `FILE_ATTRIBUTE_TAG_INFO` whose exact byte size is passed to `GetFileInformationByHandleEx`.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            guard.0,
            FileAttributeTagInfo,
            &mut info as *mut FILE_ATTRIBUTE_TAG_INFO as *mut core::ffi::c_void,
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
        .is_ok()
    };
    if !ok {
        return false;
    }

    if (info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 {
        match classify_reparse_point(component_path, info.FileAttributes, info.ReparseTag) {
            ReparsePolicy::AllowDirect => {}
            ReparsePolicy::AllowIfLocalScoopTarget => {
                // `std::fs::read_link` opens with `FILE_FLAG_OPEN_REPARSE_POINT` and reads
                // `FSCTL_GET_REPARSE_POINT` without traversing network targets.
                let Ok(target) = std::fs::read_link(component_path) else {
                    return false;
                };
                let target_str = target.to_string_lossy();
                if !is_safe_local_reparse_target_with(&target_str, is_local_drive_letter) {
                    return false;
                }
            }
            ReparsePolicy::Block => return false,
        }
    }

    if is_leaf {
        verify_final_handle_path(guard.0)
    } else {
        true
    }
}

/// Verifies with RAII `CreateFileW` handles (`FILE_FLAG_OPEN_REPARSE_POINT`) and
/// `FileAttributeTagInfo` that `path` and its ancestor chain stay on a local non-network drive
/// before passing `path` to Shell icon extractors.
///
/// Allows legitimate local WindowsApps App Execution Aliases (`IO_REPARSE_TAG_APPEXECLINK`),
/// CompactOS files (`IO_REPARSE_TAG_WOF`), locally hydrated OneDrive items (`IO_REPARSE_TAG_CLOUD*`),
/// and verified local Scoop aliases (`\scoop\apps\...`, `\scoop\shims\...`), while strictly
/// blocking UNC paths, mapped network drives, device/NT paths, dehydrated cloud placeholders,
/// and unknown symlinks/junctions.
fn is_safe_local_icon_path(path: &str) -> bool {
    if is_blocked_icon_path_lexical(path) {
        return false;
    }
    let Some((drive, parts)) = normalize_local_drive_components(path) else {
        return false;
    };
    if !is_local_drive_letter(drive) {
        return false;
    }

    let mut current = format!("{}:\\", drive as char);
    if parts.is_empty() {
        return true;
    }
    let last_idx = parts.len() - 1;
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            current.push('\\');
        }
        current.push_str(part);
        if !inspect_component_reparse_safe(&current, idx == last_idx) {
            return false;
        }
    }
    true
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Downscales a premultiplied BGRA8 buffer so `max(width, height) <= max_dim`, preserving aspect ratio.
/// Returns the input buffer untouched (zero allocation) if it is already within `max_dim`.
pub fn downscale_premul_bgra(
    src: Vec<u8>,
    src_w: u32,
    src_h: u32,
    max_dim: u32,
) -> (u32, u32, Vec<u8>) {
    let needed = (src_w as usize)
        .checked_mul(src_h as usize)
        .and_then(|px| px.checked_mul(4));
    if max_dim == 0
        || src_w == 0
        || src_h == 0
        || (src_w <= max_dim && src_h <= max_dim)
        || needed.map(|n| src.len() < n).unwrap_or(true)
    {
        return (src_w, src_h, src);
    }

    let (dst_w, dst_h) = if src_w >= src_h {
        let h = ((src_h as u64 * max_dim as u64 + src_w as u64 / 2) / src_w as u64).max(1) as u32;
        (max_dim, h)
    } else {
        let w = ((src_w as u64 * max_dim as u64 + src_h as u64 / 2) / src_h as u64).max(1) as u32;
        (w, max_dim)
    };

    let scale_x = src_w as f32 / dst_w as f32;
    let scale_y = src_h as f32 / dst_h as f32;
    let mut dst = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];

    for dy in 0..dst_h {
        let sy0 = dy as f32 * scale_y;
        let sy1 = ((dy + 1) as f32 * scale_y).min(src_h as f32);
        let y_start = (sy0.floor() as u32).min(src_h - 1);
        let y_end = ((sy1.ceil() as u32).max(y_start + 1)).min(src_h);

        for dx in 0..dst_w {
            let sx0 = dx as f32 * scale_x;
            let sx1 = ((dx + 1) as f32 * scale_x).min(src_w as f32);
            let x_start = (sx0.floor() as u32).min(src_w - 1);
            let x_end = ((sx1.ceil() as u32).max(x_start + 1)).min(src_w);

            let mut acc_b = 0.0_f32;
            let mut acc_g = 0.0_f32;
            let mut acc_r = 0.0_f32;
            let mut acc_a = 0.0_f32;
            let mut total_w = 0.0_f32;

            for sy in y_start..y_end {
                let wy = (sy as f32 + 1.0).min(sy1) - (sy as f32).max(sy0);
                if wy <= 0.0 {
                    continue;
                }
                let row_off = (sy * src_w) as usize;
                for sx in x_start..x_end {
                    let wx = (sx as f32 + 1.0).min(sx1) - (sx as f32).max(sx0);
                    if wx <= 0.0 {
                        continue;
                    }
                    let w = wx * wy;
                    let idx = (row_off + sx as usize) * 4;
                    acc_b += src[idx] as f32 * w;
                    acc_g += src[idx + 1] as f32 * w;
                    acc_r += src[idx + 2] as f32 * w;
                    acc_a += src[idx + 3] as f32 * w;
                    total_w += w;
                }
            }

            let out = ((dy * dst_w + dx) * 4) as usize;
            if total_w > 0.0 {
                let inv = 1.0 / total_w;
                dst[out] = (acc_b * inv).round().clamp(0.0, 255.0) as u8;
                dst[out + 1] = (acc_g * inv).round().clamp(0.0, 255.0) as u8;
                dst[out + 2] = (acc_r * inv).round().clamp(0.0, 255.0) as u8;
                dst[out + 3] = (acc_a * inv).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    (dst_w, dst_h, dst)
}

/// Detects Windows `SHIL_JUMBO` / `IShellItemImageFactory` placeholder frames where a small
/// legacy/UWP icon (`32x32`..`96x96`) was placed inside an otherwise empty `256x256` canvas
/// surrounded by a thin 1-2px rectangular border box.
fn is_jumbo_boxed_placeholder(src: &[u8], w: u32, h: u32) -> bool {
    if w < 96 || h < 96 || src.len() < (w as usize).saturating_mul(h as usize).saturating_mul(4) {
        return false;
    }
    let wu = w as usize;
    let hu = h as usize;
    let band = (w.min(h) as usize / 32).clamp(3, 6);

    // 1. Check for frame pixels along the far bottom and far right outer 3px edges.
    let mut br_border_px = 0usize;
    for y in (hu / 3)..hu {
        for x in wu.saturating_sub(3)..wu {
            if src[(y * wu + x) * 4 + 3] > 8 {
                br_border_px += 1;
            }
        }
    }
    for y in hu.saturating_sub(3)..hu {
        for x in (wu / 3)..wu {
            if src[(y * wu + x) * 4 + 3] > 8 {
                br_border_px += 1;
            }
        }
    }
    if br_border_px < wu.min(hu) / 4 {
        return false;
    }

    // 2. Check the moat strip just inside the bottom and right border (`band .. band + 12`):
    // in a boxed placeholder this region is almost completely transparent.
    let moat_hi_x = wu.saturating_sub(band);
    let moat_lo_x = moat_hi_x.saturating_sub(12).max(band);
    let moat_hi_y = hu.saturating_sub(band);
    let moat_lo_y = moat_hi_y.saturating_sub(12).max(band);

    let mut moat_total = 0usize;
    let mut moat_opaque = 0usize;
    for y in band..moat_hi_y {
        for x in moat_lo_x..moat_hi_x {
            moat_total += 1;
            if src[(y * wu + x) * 4 + 3] > 14 {
                moat_opaque += 1;
            }
        }
    }
    for y in moat_lo_y..moat_hi_y {
        for x in band..moat_lo_x {
            moat_total += 1;
            if src[(y * wu + x) * 4 + 3] > 14 {
                moat_opaque += 1;
            }
        }
    }
    if moat_total == 0 || moat_opaque * 100 > moat_total * 3 {
        return false;
    }

    // 3. Measure interior visible bounding box (`band .. w - band`).
    let mut min_x = wu;
    let mut min_y = hu;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut interior_visible = 0usize;
    for y in band..(hu - band) {
        for x in band..(wu - band) {
            if src[(y * wu + x) * 4 + 3] > 16 {
                interior_visible += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if interior_visible == 0 {
        return true;
    }
    let bw = max_x.saturating_sub(min_x) + 1;
    let bh = max_y.saturating_sub(min_y) + 1;
    let interior_area = (wu - band * 2) * (hu - band * 2);
    bw <= wu * 72 / 100 && bh <= hu * 72 / 100 && interior_visible * 100 <= interior_area * 46
}

/// Normalizes an extracted premultiplied BGRA8 icon by:
/// 1. Stripping any disconnected `SHIL_JUMBO` / Shell outer placeholder border box.
/// 2. Cropping and re-centering undersized glyphs (excess transparent margins) to the margin of
///    `ICON_MARGIN` so icons never appear tiny inside an empty square.
/// 3. Area-averaging downscaling to `max_dim`.
pub fn normalize_extracted_icon_bgra(
    mut src: Vec<u8>,
    src_w: u32,
    src_h: u32,
    max_dim: u32,
) -> (u32, u32, Vec<u8>) {
    let wu = src_w as usize;
    let hu = src_h as usize;
    let min_dim = wu.min(hu);
    if min_dim < 32 || src.len() < wu.saturating_mul(hu).saturating_mul(4) {
        return downscale_premul_bgra(src, src_w, src_h, max_dim);
    }

    // Step 1: Strip outer placeholder border frame if present.
    if is_jumbo_boxed_placeholder(&src, src_w, src_h) {
        let band = (min_dim / 32).clamp(3, 6);
        let mut ix0 = wu;
        let mut iy0 = hu;
        let mut ix1 = 0usize;
        let mut iy1 = 0usize;
        for y in band..(hu - band) {
            for x in band..(wu - band) {
                if src[(y * wu + x) * 4 + 3] > 16 {
                    ix0 = ix0.min(x);
                    iy0 = iy0.min(y);
                    ix1 = ix1.max(x);
                    iy1 = iy1.max(y);
                }
            }
        }
        let clear_px = |buf: &mut [u8], x: usize, y: usize| {
            let idx = (y * wu + x) * 4;
            buf[idx..idx + 4].fill(0);
        };
        // Always erase bottom & right placeholder border bands.
        for y in 0..hu {
            for x in (wu - band)..wu {
                clear_px(&mut src, x, y);
            }
        }
        for y in (hu - band)..hu {
            for x in 0..wu {
                clear_px(&mut src, x, y);
            }
        }
        // Erase top & left placeholder border bands outside the interior icon extent
        // (and across the whole edge when the inner icon doesn't touch the top-left corner).
        let touch_left = ix0 <= band + 1;
        let touch_top = iy0 <= band + 1;
        for y in 0..hu {
            if !touch_left || y > iy1.saturating_add(3) {
                for x in 0..band {
                    clear_px(&mut src, x, y);
                }
            } else {
                // Even if top-left blitted, erase faint translucent 1px grey frame line on x=0 if alpha < 150
                let idx = (y * wu) * 4;
                if src[idx + 3] < 150 {
                    src[idx..idx + 4].fill(0);
                }
            }
        }
        for x in 0..wu {
            if !touch_top || x > ix1.saturating_add(3) {
                for y in 0..band {
                    clear_px(&mut src, x, y);
                }
            } else {
                let idx = x * 4;
                if src[idx + 3] < 150 {
                    src[idx..idx + 4].fill(0);
                }
            }
        }
    }

    // Step 2: Measure visible alpha bounding box and re-center/crop if surrounded by excessive empty canvas.
    let mut bx0 = wu;
    let mut by0 = hu;
    let mut bx1 = 0usize;
    let mut by1 = 0usize;
    for y in 0..hu {
        for x in 0..wu {
            if src[(y * wu + x) * 4 + 3] > 12 {
                bx0 = bx0.min(x);
                by0 = by0.min(y);
                bx1 = bx1.max(x);
                by1 = by1.max(y);
            }
        }
    }

    if bx0 <= bx1 && by0 <= by1 {
        let bw = bx1 - bx0 + 1;
        let bh = by1 - by0 + 1;
        let bbox_span = bw.max(bh);
        // Only crop when the glyph is genuinely substantial (>= 1/6th of canvas, avoiding tiny noise specks)
        // yet clearly smaller than the fill all icons get (tile padding, stripped SHIL_JUMBO canvas).
        if bbox_span >= (min_dim / 6).max(14) && bbox_span < (min_dim * 88 / 100) {
            // The same margin as the Dock/Launchpad squircles.
            let fill = 1.0 - 2.0 * glass_core::design::ICON_MARGIN;
            let desired_canvas = ((bbox_span as f32 / fill).round() as usize)
                .max(bbox_span + 4)
                .min(min_dim);
            let mut out = vec![0u8; desired_canvas * desired_canvas * 4];
            let dst_x0 = (desired_canvas - bw) / 2;
            let dst_y0 = (desired_canvas - bh) / 2;
            for ry in 0..bh {
                let s_off = ((by0 + ry) * wu + bx0) * 4;
                let d_off = ((dst_y0 + ry) * desired_canvas + dst_x0) * 4;
                let row_bytes = bw * 4;
                out[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
            }
            return downscale_premul_bgra(
                out,
                desired_canvas as u32,
                desired_canvas as u32,
                max_dim,
            );
        }
    }

    downscale_premul_bgra(src, src_w, src_h, max_dim)
}

/// Converts a Win32 HICON into a crisp premultiplied BGRA8 buffer suitable for Direct2D.
fn hicon_to_premul_bgra(hicon: HICON, size: u32) -> Option<(u32, u32, Vec<u8>)> {
    if hicon.0.is_null() {
        return None;
    }

    let max_dim = size.clamp(16, 256);
    unsafe {
        // Read native HICON bitmap directly when available so high-res 256px icons are
        // downsampled cleanly with our area-averaging filter instead of GDI nearest-neighbor.
        let mut info = ICONINFO::default();
        if GetIconInfo(hicon, &mut info).is_ok() {
            let native = if !info.hbmColor.0.is_null() {
                extract_icon_from_color_and_mask(info.hbmColor, info.hbmMask)
            } else {
                None
            };
            if !info.hbmColor.0.is_null() {
                let _ = DeleteObject(info.hbmColor);
            }
            if !info.hbmMask.0.is_null() {
                let _ = DeleteObject(info.hbmMask);
            }
            if let Some((w, h, data)) = native {
                return Some(normalize_extracted_icon_bgra(data, w, h, max_dim));
            }
        }

        let hdc_guard = DcGuard(CreateCompatibleDC(None));
        if hdc_guard.0 .0.is_null() {
            return None;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbm_raw) = CreateDIBSection(hdc_guard.0, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            return None;
        };
        let hbm_guard = BitmapGuard(hbm_raw);
        if hbm_guard.0 .0.is_null() || bits.is_null() {
            return None;
        }

        let old = SelectObject(hdc_guard.0, hbm_guard.0);
        let pixel_count = (size * size) as usize;
        let byte_len = pixel_count * 4;
        std::ptr::write_bytes(bits as *mut u8, 0, byte_len);

        let _ = DrawIconEx(
            hdc_guard.0,
            0,
            0,
            hicon,
            size as i32,
            size as i32,
            0,
            None,
            DI_NORMAL,
        );

        let mut data = vec![0u8; byte_len];
        std::ptr::copy_nonoverlapping(bits as *const u8, data.as_mut_ptr(), byte_len);

        SelectObject(hdc_guard.0, old);
        drop(hbm_guard);
        drop(hdc_guard);

        // Check if icon has any alpha or non-zero RGB (legacy 24-bit icons)
        let mut has_alpha = false;
        let mut has_color = false;
        for chunk in data.as_chunks::<4>().0 {
            if chunk[3] != 0 {
                has_alpha = true;
            }
            if chunk[0] != 0 || chunk[1] != 0 || chunk[2] != 0 {
                has_color = true;
            }
        }

        if !has_color && !has_alpha {
            return None;
        }

        // Premultiply RGB by alpha for Direct2D (D2D1_ALPHA_MODE_PREMULTIPLIED)
        for chunk in data.as_chunks_mut::<4>().0 {
            if !has_alpha {
                if chunk[0] != 0 || chunk[1] != 0 || chunk[2] != 0 {
                    chunk[3] = 255;
                }
            } else {
                let a = chunk[3] as u32;
                chunk[0] = ((chunk[0] as u32 * a + 127) / 255) as u8;
                chunk[1] = ((chunk[1] as u32 * a + 127) / 255) as u8;
                chunk[2] = ((chunk[2] as u32 * a + 127) / 255) as u8;
            }
        }

        Some(normalize_extracted_icon_bgra(data, size, size, max_dim))
    }
}

/// Converts an HBITMAP (e.g. from `IShellItemImageFactory`) into premultiplied BGRA8,
/// reading actual `BITMAP` dimensions via `GetObjectW` so `GetDIBits` never overruns buffers.
fn hbitmap_to_premul_bgra(hbm: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    if hbm.0.is_null() {
        return None;
    }
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(
            hbm,
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }
        let w = bm.bmWidth;
        let h = bm.bmHeight.abs();
        if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
            return None;
        }
        let w_u = w as u32;
        let h_u = h as u32;

        let hdc_guard = DcGuard(CreateCompatibleDC(None));
        if hdc_guard.0 .0.is_null() {
            return None;
        }
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut data = vec![0u8; (w_u * h_u * 4) as usize];
        let lines = GetDIBits(
            hdc_guard.0,
            hbm,
            0,
            h_u,
            Some(data.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        drop(hdc_guard);
        if lines == 0 {
            return None;
        }
        let mut has_alpha = false;
        let mut has_color = false;
        for chunk in data.as_chunks::<4>().0 {
            if chunk[3] != 0 {
                has_alpha = true;
            }
            if chunk[0] != 0 || chunk[1] != 0 || chunk[2] != 0 {
                has_color = true;
            }
        }
        if !has_alpha && !has_color {
            return None;
        }
        for chunk in data.as_chunks_mut::<4>().0 {
            if !has_alpha {
                if chunk[0] != 0 || chunk[1] != 0 || chunk[2] != 0 {
                    chunk[3] = 255;
                }
            } else {
                let a = chunk[3] as u32;
                chunk[0] = ((chunk[0] as u32 * a + 127) / 255) as u8;
                chunk[1] = ((chunk[1] as u32 * a + 127) / 255) as u8;
                chunk[2] = ((chunk[2] as u32 * a + 127) / 255) as u8;
            }
        }
        Some((w_u, h_u, data))
    }
}

/// Extracts premultiplied BGRA8 pixels directly from a live Win32 `HICON` (e.g., from a
/// system tray `NOTIFYICONDATA`), without destroying the caller-owned `HICON`.
/// Preserves exact 32-bit ARGB alpha, anti-aliased edges, AND legacy 24-bit+mask pure-black pixels.
pub fn extract_icon_from_hicon(
    hicon_raw: isize,
    fallback_size: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    if hicon_raw == 0 {
        return None;
    }
    let max_dim = fallback_size.clamp(16, 256);
    let hicon = HICON(hicon_raw as *mut _);
    unsafe {
        let mut info = ICONINFO::default();
        if GetIconInfo(hicon, &mut info).is_ok() {
            let result = if !info.hbmColor.0.is_null() {
                extract_icon_from_color_and_mask(info.hbmColor, info.hbmMask)
            } else {
                None
            };
            if !info.hbmColor.0.is_null() {
                let _ = DeleteObject(info.hbmColor);
            }
            if !info.hbmMask.0.is_null() {
                let _ = DeleteObject(info.hbmMask);
            }
            if let Some((w, h, data)) = result {
                return Some(downscale_premul_bgra(data, w, h, max_dim));
            }
        }
    }
    hicon_to_premul_bgra(hicon, max_dim)
}

unsafe fn extract_icon_from_color_and_mask(
    hbm_color: HBITMAP,
    hbm_mask: HBITMAP,
) -> Option<(u32, u32, Vec<u8>)> {
    let mut bm = BITMAP::default();
    if GetObjectW(
        hbm_color,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut _ as *mut _),
    ) == 0
    {
        return None;
    }
    let w = bm.bmWidth;
    let h = bm.bmHeight.abs();
    if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
        return None;
    }
    let w_u = w as u32;
    let h_u = h as u32;
    let byte_len = (w_u * h_u * 4) as usize;

    let hdc_guard = DcGuard(CreateCompatibleDC(None));
    if hdc_guard.0 .0.is_null() {
        return None;
    }
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut color_data = vec![0u8; byte_len];
    let lines = GetDIBits(
        hdc_guard.0,
        hbm_color,
        0,
        h_u,
        Some(color_data.as_mut_ptr() as *mut _),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    if lines == 0 {
        return None;
    }

    let has_alpha = color_data.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    if has_alpha {
        for px in color_data.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
        }
        return Some((w_u, h_u, color_data));
    }

    // Legacy 24-bit color + AND mask icon: read mask bitmap to preserve pure-black opaque pixels!
    if !hbm_mask.0.is_null() {
        let mut mask_bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut mask_data = vec![0u8; byte_len];
        let mask_lines = GetDIBits(
            hdc_guard.0,
            hbm_mask,
            0,
            h_u,
            Some(mask_data.as_mut_ptr() as *mut _),
            &mut mask_bmi,
            DIB_RGB_COLORS,
        );
        drop(hdc_guard);
        if mask_lines > 0 {
            let mut any_visible = false;
            for (cpx, mpx) in color_data
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(mask_data.as_chunks::<4>().0.iter())
            {
                // In AND mask, white (0xFF) = transparent, black (0x00) = opaque
                if mpx[0] == 0 {
                    cpx[3] = 255;
                    any_visible = true;
                } else {
                    cpx[0] = 0;
                    cpx[1] = 0;
                    cpx[2] = 0;
                    cpx[3] = 0;
                }
            }
            if any_visible {
                return Some((w_u, h_u, color_data));
            }
        }
        return None;
    }

    None
}

/// Parses `IconFile=` and optional `IconIndex=` from a Windows `.url` Internet Shortcut file.
fn parse_url_icon_location(url_path: &str) -> Option<(String, i32)> {
    let text = std::fs::read_to_string(url_path).ok()?;
    let mut icon_file = None;
    let mut icon_index = 0i32;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"');
            if key.eq_ignore_ascii_case("IconFile") && !val.is_empty() {
                icon_file = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("IconIndex") {
                if let Ok(idx) = val.parse::<i32>() {
                    icon_index = idx;
                }
            }
        }
    }
    icon_file.map(|f| (f, icon_index))
}

fn extract_icon_by_index(
    file_path: &str,
    icon_index: i32,
    target_size: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    if !is_safe_local_icon_path(file_path) {
        return None;
    }
    if icon_index == 0 {
        if let Some(res) = extract_icon_from_path(file_path, target_size) {
            return Some(res);
        }
    }
    let wide = to_wide(file_path);
    unsafe {
        let mut large_icon = HICON::default();
        let extracted = ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            icon_index,
            Some(&mut large_icon),
            None,
            1,
        );
        if extracted > 0 && !large_icon.0.is_null() {
            let result = hicon_to_premul_bgra(large_icon, target_size);
            let _ = DestroyIcon(large_icon);
            return result;
        }
    }
    None
}

/// Extracts a high-resolution (Jumbo 256px) icon for an executable, shortcut, or UWP `shell:AppsFolder\` path.
pub fn extract_icon_from_path(path: &str, target_size: u32) -> Option<(u32, u32, Vec<u8>)> {
    if path.is_empty() {
        return None;
    }

    // Ensure STA COM is initialized on the calling thread (e.g. Launchpad background worker)
    // so IShellItemImageFactory / SHGetFileInfoW / SHGetImageList succeed reliably.
    let _com = crate::com_guard::ComApartmentGuard::ensure_sta();

    let wide = to_wide(path);
    unsafe {
        // 0. UWP / AppsFolder items via IShellItemImageFactory (renders crisp Store/PWA app logos,
        // normalized to strip excess UWP tile padding and placeholder border boxes)
        let bounded_size = target_size.clamp(16, 256);
        if path.starts_with("shell:") {
            if let Ok(factory) = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(
                PCWSTR(wide.as_ptr()),
                None,
            ) {
                let req_size = if bounded_size >= 64 {
                    256
                } else {
                    bounded_size
                };
                let sz = SIZE {
                    cx: req_size as i32,
                    cy: req_size as i32,
                };
                for flags in [
                    SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY,
                    SIIGBF_RESIZETOFIT | SIIGBF_ICONONLY,
                    SIIGBF_BIGGERSIZEOK,
                ] {
                    if let Ok(hbm) = factory.GetImage(sz, flags) {
                        let res = hbitmap_to_premul_bgra(hbm).map(|(w, h, data)| {
                            normalize_extracted_icon_bgra(data, w, h, bounded_size)
                        });
                        let _ = DeleteObject(hbm);
                        if res.is_some() {
                            return res;
                        }
                    }
                }
            }
            return None;
        }

        // Skip raw URI schemes like steam:// or https:// (use icon_path fallback in extract_icon_for_app).
        if path.contains("://") {
            return None;
        }

        // Reject UNC, device paths, and reparse points before invoking Shell/COM icon extractors.
        if !is_safe_local_icon_path(path) {
            return None;
        }

        // 1. Try Windows Shell Jumbo ImageList (256x256), rejecting fake boxed 48px placeholders!
        let mut sfi = SHFILEINFOW::default();
        let ret = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        );

        if ret != 0 {
            if let Ok(image_list) = SHGetImageList::<IImageList>(SHIL_JUMBO as i32) {
                if let Ok(hicon) = image_list.GetIcon(sfi.iIcon, ILD_TRANSPARENT.0) {
                    let mut info = ICONINFO::default();
                    let is_boxed = if GetIconInfo(hicon, &mut info).is_ok() {
                        let boxed = if !info.hbmColor.0.is_null() {
                            extract_icon_from_color_and_mask(info.hbmColor, info.hbmMask)
                                .map(|(w, h, px)| is_jumbo_boxed_placeholder(&px, w, h))
                                .unwrap_or(false)
                        } else {
                            false
                        };
                        if !info.hbmColor.0.is_null() {
                            let _ = DeleteObject(info.hbmColor);
                        }
                        if !info.hbmMask.0.is_null() {
                            let _ = DeleteObject(info.hbmMask);
                        }
                        boxed
                    } else {
                        false
                    };
                    let result = if is_boxed {
                        None
                    } else {
                        hicon_to_premul_bgra(hicon, bounded_size)
                    };
                    let _ = DestroyIcon(hicon);
                    if result.is_some() {
                        return result;
                    }
                }
            }
        }

        // 1b. Try IShellItemImageFactory for .lnk / .exe / .appref-ms / .url (high-res native Shell icon),
        // skipping if it also returns a fake 256px boxed placeholder.
        if let Ok(factory) =
            SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(PCWSTR(wide.as_ptr()), None)
        {
            let req_size = if bounded_size >= 64 {
                256
            } else {
                bounded_size
            };
            let sz = SIZE {
                cx: req_size as i32,
                cy: req_size as i32,
            };
            if let Ok(hbm) = factory.GetImage(sz, SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY) {
                let raw = hbitmap_to_premul_bgra(hbm);
                let _ = DeleteObject(hbm);
                if let Some((w, h, data)) = raw {
                    if !is_jumbo_boxed_placeholder(&data, w, h) {
                        return Some(normalize_extracted_icon_bgra(data, w, h, bounded_size));
                    }
                }
            }
        }

        // 1c. Clean unboxed SHIL_EXTRALARGE (48x48) icon from Shell ImageList (never has the 256px grey frame!)
        if ret != 0 {
            if let Ok(image_list) = SHGetImageList::<IImageList>(SHIL_EXTRALARGE as i32) {
                if let Ok(hicon) = image_list.GetIcon(sfi.iIcon, ILD_TRANSPARENT.0) {
                    let result = hicon_to_premul_bgra(hicon, bounded_size);
                    let _ = DestroyIcon(hicon);
                    if result.is_some() {
                        return result;
                    }
                }
            }
        }

        // 2. Fallback to direct SHGetFileInfoW(SHGFI_ICON | SHGFI_LARGEICON)
        let mut sfi_icon = SHFILEINFOW::default();
        if SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi_icon),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        ) != 0
            && !sfi_icon.hIcon.0.is_null()
        {
            let result = hicon_to_premul_bgra(sfi_icon.hIcon, target_size);
            let _ = DestroyIcon(sfi_icon.hIcon);
            if result.is_some() {
                return result;
            }
        }

        // 3. Fallback to ExtractIconExW
        let mut large_icon = HICON::default();
        let extracted = ExtractIconExW(PCWSTR(wide.as_ptr()), 0, Some(&mut large_icon), None, 1);
        if extracted > 0 && !large_icon.0.is_null() {
            let result = hicon_to_premul_bgra(large_icon, target_size);
            let _ = DestroyIcon(large_icon);
            if result.is_some() {
                return result;
            }
        }
    }

    // 3. Fallback for .url shortcuts with explicit IconFile=
    if path.to_ascii_lowercase().ends_with(".url") {
        if let Some((icon_file, icon_idx)) = parse_url_icon_location(path) {
            if is_safe_local_icon_path(&icon_file) {
                return extract_icon_by_index(&icon_file, icon_idx, target_size);
            }
        }
    }

    None
}

/// Extracts an icon for an installed app, trying `launch_path` first and falling back to an explicit `icon_path`.
pub fn extract_icon_for_app(
    launch_path: &str,
    icon_path: Option<&str>,
    target_size: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    if !launch_path.contains("://") {
        if let Some(res) = extract_icon_from_path(launch_path, target_size) {
            return Some(res);
        }
    }
    if let Some(ic) = icon_path {
        let trimmed = ic.trim().trim_matches('"');
        if !trimmed.is_empty() {
            if let Some((file_part, idx_part)) = trimmed.rsplit_once(',') {
                if let Ok(idx) = idx_part.trim().parse::<i32>() {
                    let clean_file = file_part.trim().trim_matches('"');
                    if let Some(res) = extract_icon_by_index(clean_file, idx, target_size) {
                        return Some(res);
                    }
                }
            }
            if let Some(res) = extract_icon_from_path(trimmed, target_size) {
                return Some(res);
            }
        }
    }
    None
}

/// Extracts icon from a live window handle (falls back to exe path).
/// For packaged/UWP windows (such as Windows Settings hosted inside `ApplicationFrameHost.exe`),
/// resolves the child `AppUserModelId` and extracts the authentic `shell:AppsFolder\<AUMID>` icon
/// before falling back to `WM_GETICON` — avoiding generic white-box frame icons.
pub fn extract_icon_from_hwnd(
    hwnd_val: isize,
    exe_path: &str,
    target_size: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let hwnd = HWND(hwnd_val as *mut _);
    // 1. Explicit window `RelaunchIconResource` or `AppUserModelId` lookup (authentic high-res
    // icons for UWP/Store apps, browser PWAs, Electron apps, and custom launchers).
    if !hwnd.0.is_null() {
        if let Some(relaunch_icon) = crate::windows_tracker::query_window_relaunch_icon(hwnd) {
            if let Some(icon) = extract_icon_for_app("", Some(&relaunch_icon), target_size) {
                return Some(icon);
            }
        }
        if let Some(aumid) = crate::windows_tracker::query_window_aumid(hwnd) {
            if let Some(icon) =
                extract_icon_from_path(&format!("shell:AppsFolder\\{aumid}"), target_size)
            {
                return Some(icon);
            }
        }
    }

    let exe_lower = exe_path.replace('/', "\\").to_ascii_lowercase();
    let is_uwp_or_frame_host = exe_lower.ends_with("applicationframehost.exe")
        || exe_lower.contains(r"\windowsapps\")
        || exe_lower.contains(r"\windows\systemapps\")
        || exe_lower.contains(r"\windows\immersivecontrolpanel\");

    // 2. For normal Win32 apps, prefer HiDPI Jumbo icon from exe path first for 1440p/4K clarity.
    if !is_uwp_or_frame_host {
        if let Some(icon) = extract_icon_from_path(exe_path, target_size) {
            return Some(icon);
        }
    }

    if !hwnd.0.is_null() {
        unsafe {
            let mut hicon_raw: usize = 0;
            let _ = SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                WPARAM(ICON_BIG as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                100,
                Some(&mut hicon_raw),
            );
            if hicon_raw == 0 {
                let _ = SendMessageTimeoutW(
                    hwnd,
                    WM_GETICON,
                    WPARAM(ICON_SMALL2 as usize),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    100,
                    Some(&mut hicon_raw),
                );
            }
            if hicon_raw == 0 {
                hicon_raw = GetClassLongPtrW(hwnd, GCLP_HICON);
            }

            if hicon_raw != 0 {
                let hicon = HICON(hicon_raw as *mut _);
                if let Some(bmp) = hicon_to_premul_bgra(hicon, target_size) {
                    return Some(bmp);
                }
            }
        }
    }

    if is_uwp_or_frame_host && !exe_lower.ends_with("applicationframehost.exe") {
        return extract_icon_from_path(exe_path, target_size);
    }

    None
}

/// Extracts the native Windows Recycle Bin icon from imageres.dll.
pub fn extract_recycle_bin_icon(target_size: u32) -> Option<(u32, u32, Vec<u8>)> {
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let dll_path = format!(r"{}\System32\imageres.dll", sys_root.trim_end_matches('\\'));
    if !is_safe_local_icon_path(&dll_path) {
        return None;
    }
    let wide = to_wide(&dll_path);
    unsafe {
        let mut large_icon = HICON::default();
        // imageres.dll index 54 is the standard empty Recycle Bin icon
        let count = ExtractIconExW(PCWSTR(wide.as_ptr()), 54, Some(&mut large_icon), None, 1);
        if count > 0 && !large_icon.0.is_null() {
            let result = hicon_to_premul_bgra(large_icon, target_size);
            let _ = DestroyIcon(large_icon);
            return result;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{
        classify_reparse_point, downscale_premul_bgra, is_blocked_icon_path_lexical,
        is_jumbo_boxed_placeholder, is_safe_final_dos_path_with, is_safe_local_icon_path,
        is_safe_local_reparse_target_with, normalize_extracted_icon_bgra,
        normalize_local_drive_components, ReparsePolicy,
    };
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT,
    };
    use windows::Win32::System::SystemServices::{
        IO_REPARSE_TAG_APPEXECLINK, IO_REPARSE_TAG_CLOUD, IO_REPARSE_TAG_CLOUD_1,
        IO_REPARSE_TAG_CLOUD_F, IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK,
        IO_REPARSE_TAG_WOF,
    };

    #[test]
    fn blocks_unc_device_and_nt_paths_and_allows_local_regular_file() {
        for bad in [
            "",
            "   ",
            "C:\\Windows\\notepad.exe\0.png",
            r"\\server\share\app.exe",
            r"  \\server\share\app.exe",
            "//server/share/app.exe",
            r"\\.\PhysicalDrive0",
            r"\\?\C:\Windows\notepad.exe",
            r"\\?\UNC\server\share\app.exe",
            r"\??\C:\Windows\notepad.exe",
            "notepad.exe",
            r"C:Windows\notepad.exe",
        ] {
            assert!(
                is_blocked_icon_path_lexical(bad),
                "expected blocked lexical icon path: {bad:?}"
            );
            assert!(!is_safe_local_icon_path(bad));
        }

        // ADS (colon in filename component) must be rejected.
        assert!(normalize_local_drive_components(r"C:\Windows\notepad.exe:stream").is_none());

        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        let local_dll = format!(r"{}\System32\imageres.dll", sys_root.trim_end_matches('\\'));
        assert!(!is_blocked_icon_path_lexical(&local_dll));
        assert!(is_safe_local_icon_path(&local_dll));
    }

    #[test]
    fn reparse_policy_allows_windowsapps_wof_hydrated_onedrive_and_scoop_but_blocks_unknown() {
        let rp = FILE_ATTRIBUTE_REPARSE_POINT.0;

        // 1. WindowsApps / MSIX App Execution Alias
        assert_eq!(
            classify_reparse_point(
                r"C:\Users\u\AppData\Local\Microsoft\WindowsApps\wt.exe",
                rp,
                IO_REPARSE_TAG_APPEXECLINK,
            ),
            ReparsePolicy::AllowDirect
        );

        // 2. CompactOS / WOF local file
        assert_eq!(
            classify_reparse_point(r"C:\Windows\System32\imageres.dll", rp, IO_REPARSE_TAG_WOF),
            ReparsePolicy::AllowDirect
        );

        // 3. OneDrive / Cloud Files: hydrated file & directory allowed, dehydrated file blocked
        for tag in [
            IO_REPARSE_TAG_CLOUD,
            IO_REPARSE_TAG_CLOUD_1,
            IO_REPARSE_TAG_CLOUD_F,
        ] {
            assert_eq!(
                classify_reparse_point(r"C:\Users\u\OneDrive\Desktop\App.lnk", rp, tag),
                ReparsePolicy::AllowDirect
            );
            assert_eq!(
                classify_reparse_point(
                    r"C:\Users\u\OneDrive\Desktop",
                    rp | FILE_ATTRIBUTE_DIRECTORY.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0,
                    tag,
                ),
                ReparsePolicy::AllowDirect
            );
            for dehydrated in [
                FILE_ATTRIBUTE_OFFLINE.0,
                FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0,
                FILE_ATTRIBUTE_RECALL_ON_OPEN.0,
            ] {
                assert_eq!(
                    classify_reparse_point(
                        r"C:\Users\u\OneDrive\Desktop\BigApp.exe",
                        rp | dehydrated,
                        tag,
                    ),
                    ReparsePolicy::Block
                );
            }
        }

        // 4. Scoop junctions/symlinks require target check; unknown symlinks/junctions stay blocked
        assert_eq!(
            classify_reparse_point(
                r"C:\Users\u\scoop\apps\vscode\current",
                rp | FILE_ATTRIBUTE_DIRECTORY.0,
                IO_REPARSE_TAG_MOUNT_POINT,
            ),
            ReparsePolicy::AllowIfLocalScoopTarget
        );
        assert_eq!(
            classify_reparse_point(
                r"C:\Users\u\scoop\shims\git.exe",
                rp,
                IO_REPARSE_TAG_SYMLINK,
            ),
            ReparsePolicy::AllowIfLocalScoopTarget
        );
        assert_eq!(
            classify_reparse_point(
                r"C:\Users\u\Desktop\evil_link",
                rp | FILE_ATTRIBUTE_DIRECTORY.0,
                IO_REPARSE_TAG_MOUNT_POINT,
            ),
            ReparsePolicy::Block
        );
        assert_eq!(
            classify_reparse_point(r"C:\Users\u\Desktop\evil.exe", rp, IO_REPARSE_TAG_SYMLINK),
            ReparsePolicy::Block
        );
        // Unknown / DFS / NFS reparse tags blocked
        assert_eq!(
            classify_reparse_point(r"C:\Users\u\Desktop\dfs_link", rp, 0x8000_000A),
            ReparsePolicy::Block
        );
    }

    #[test]
    fn validates_reparse_targets_and_final_dos_paths_strictly() {
        let local_c = |d: u8| d == b'C';

        assert!(is_safe_local_reparse_target_with(
            r"\\?\C:\Users\u\scoop\apps\git\2.45.0",
            local_c
        ));
        assert!(is_safe_local_reparse_target_with(
            r"\??\C:\Users\u\scoop\apps\git\2.45.0",
            local_c
        ));
        assert!(is_safe_local_reparse_target_with(
            r"C:\Users\u\scoop\apps\git\2.45.0",
            local_c
        ));
        assert!(is_safe_local_reparse_target_with(
            r"..\2.45.0\git.exe",
            local_c
        ));

        for bad_target in [
            "",
            r"\\evil\share\app.exe",
            r"\\?\UNC\evil\share\app.exe",
            r"\??\UNC\evil\share\app.exe",
            r"\\.\PhysicalDrive0",
            r"\\?\Volume{00000000-0000-0000-0000-000000000000}\app.exe",
            r"Z:\mapped_remote\app.exe",
            r"\root_escaped",
            "app.exe:ads",
        ] {
            assert!(
                !is_safe_local_reparse_target_with(bad_target, local_c),
                "expected blocked reparse target: {bad_target:?}"
            );
        }

        assert!(is_safe_final_dos_path_with(
            r"\\?\C:\Users\u\scoop\apps\git\2.45.0\git.exe",
            local_c
        ));
        assert!(!is_safe_final_dos_path_with(
            r"\\?\UNC\evil\share\git.exe",
            local_c
        ));
        assert!(!is_safe_final_dos_path_with(
            r"\\?\Z:\remote\git.exe",
            local_c
        ));
    }

    #[test]
    fn allows_real_windowsapps_execution_alias_if_present() {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let dir = std::path::PathBuf::from(local_app_data)
                .join("Microsoft")
                .join("WindowsApps");
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("exe"))
                        .unwrap_or(false)
                    {
                        let s = path.to_string_lossy();
                        assert!(
                            is_safe_local_icon_path(&s),
                            "WindowsApps alias should be allowed: {s}"
                        );
                        break;
                    }
                }
            }
        }
    }

    #[test]
    fn downscale_reduces_oversized_1024_icon_to_budget() {
        let mut src = vec![0u8; 1024 * 1024 * 4];
        for px in src.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[30, 120, 210, 255]);
        }
        let (w, h, dst) = downscale_premul_bgra(src, 1024, 1024, 64);
        assert_eq!((w, h), (64, 64));
        assert_eq!(dst.len(), 64 * 64 * 4);
        assert_eq!(&dst[0..4], &[30, 120, 210, 255]);
    }

    #[test]
    fn downscale_preserves_aspect_ratio_and_noop_within_bounds() {
        let src = vec![99u8; 40 * 20 * 4];
        let (w1, h1, dst1) = downscale_premul_bgra(src.clone(), 40, 20, 64);
        assert_eq!((w1, h1), (40, 20));
        assert_eq!(dst1.len(), src.len());

        let (w2, h2, dst2) = downscale_premul_bgra(src, 40, 20, 20);
        assert_eq!((w2, h2), (20, 10));
        assert_eq!(dst2.len(), 20 * 10 * 4);
    }

    #[test]
    fn downscale_uses_area_averaging_to_avoid_aliasing() {
        let mut src = vec![0u8; 256 * 256 * 4];
        for y in 0..256u32 {
            for x in 0..256u32 {
                let idx = ((y * 256 + x) * 4) as usize;
                let v = if (x + y) % 2 == 0 { 255 } else { 0 };
                src[idx] = v;
                src[idx + 1] = v;
                src[idx + 2] = v;
                src[idx + 3] = 255;
            }
        }
        let (w, h, dst) = downscale_premul_bgra(src, 256, 256, 64);
        assert_eq!((w, h), (64, 64));
        // Area average over 4x4 checkerboard blocks must yield ~128 without moire/aliasing
        for px in dst.as_chunks::<4>().0 {
            assert!(
                (126..=129).contains(&px[0]),
                "unexpected aliased channel: {}",
                px[0]
            );
            assert_eq!(px[3], 255);
        }
    }

    #[test]
    fn detects_and_normalizes_jumbo_top_left_boxed_icon_and_padded_uwp_glyph() {
        // 1. Simulate Windows SHIL_JUMBO 256x256 grey outline box with a 48x48 icon at (2..50, 2..50)
        let mut jumbo = vec![0u8; 256 * 256 * 4];
        for i in 0..256usize {
            for &(x, y) in &[(i, 0), (i, 255), (0, i), (255, i)] {
                let idx = (y * 256 + x) * 4;
                jumbo[idx..idx + 4].copy_from_slice(&[80, 80, 80, 96]);
            }
        }
        for y in 2..50usize {
            for x in 2..50usize {
                let idx = (y * 256 + x) * 4;
                jumbo[idx..idx + 4].copy_from_slice(&[240, 140, 30, 255]);
            }
        }
        assert!(is_jumbo_boxed_placeholder(&jumbo, 256, 256));

        let (nw, nh, norm) = normalize_extracted_icon_bgra(jumbo, 256, 256, 64);
        assert_eq!(nw, nh);
        assert!((50..=64).contains(&nw));
        // Center pixel of normalized icon must now contain the opaque blue-orange app icon, NOT transparent void!
        let mid = ((nh as usize / 2) * nw as usize + (nw as usize / 2)) * 4;
        assert_eq!(norm[mid + 3], 255);
        // Outer corner (0, 0) must be clean transparent padding (grey border stripped!)
        assert_eq!(norm[3], 0);

        // 2. Full-bleed real 256x256 tile icon must NOT be misclassified as a boxed placeholder
        let mut full_tile = vec![0u8; 256 * 256 * 4];
        for y in 16..240usize {
            for x in 16..240usize {
                let idx = (y * 256 + x) * 4;
                full_tile[idx..idx + 4].copy_from_slice(&[40, 180, 90, 255]);
            }
        }
        assert!(!is_jumbo_boxed_placeholder(&full_tile, 256, 256));

        // 3. Undersized centered UWP 96x96 glyph inside 256x256 transparent canvas gets cropped to ~92% fill
        let mut uwp = vec![0u8; 256 * 256 * 4];
        for y in 80..176usize {
            for x in 80..176usize {
                let idx = (y * 256 + x) * 4;
                uwp[idx..idx + 4].copy_from_slice(&[200, 100, 50, 255]);
            }
        }
        let (uw, uh, unorm) = normalize_extracted_icon_bgra(uwp, 256, 256, 64);
        assert_eq!((uw, uh), (64, 64));
        // At ~92% fill on a 64x64 output, pixel (4, 32) is inside the cropped glyph!
        let sample = (32 * 64 + 4) * 4;
        assert!(unorm[sample + 3] > 200);

        // 4. Glyphs that fill a part of the canvas end up as wide as each other.
        let width_of = |side: usize| {
            let mut src = vec![0u8; 256 * 256 * 4];
            let from = (256 - side) / 2;
            for y in from..from + side {
                for x in from..from + side {
                    src[(y * 256 + x) * 4 + 3] = 255;
                }
            }
            let (w, _, out) = normalize_extracted_icon_bgra(src, 256, 256, 64);
            let row = 32 * w as usize;
            (0..w as usize)
                .filter(|x| out[(row + x) * 4 + 3] > 128)
                .count()
        };
        assert!(width_of(150).abs_diff(width_of(200)) <= 1);
        assert!(width_of(200).abs_diff(width_of(230)) <= 2);
    }
}
