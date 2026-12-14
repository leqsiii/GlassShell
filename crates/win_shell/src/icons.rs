use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDIBits, GetObjectW,
    SelectObject, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    ExtractIconExW, IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW,
    SHGetImageList, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SYSICONINDEX, SHIL_EXTRALARGE,
    SHIL_JUMBO, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, DrawIconEx, GetClassLongPtrW, GetIconInfo, SendMessageTimeoutW, DI_NORMAL,
    GCLP_HICON, HICON, ICONINFO, ICON_BIG, ICON_SMALL2, SMTO_ABORTIFHUNG, WM_GETICON,
};

struct DcGuard(HDC);
impl Drop for DcGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct BitmapGuard(HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }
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
    if max_dim == 0
        || src_w == 0
        || src_h == 0
        || (src_w <= max_dim && src_h <= max_dim)
        || src.len() < (src_w as usize * src_h as usize * 4)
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
                return Some(downscale_premul_bgra(data, w, h, max_dim));
            }
        }

        let hdc_guard = DcGuard(CreateCompatibleDC(None));
        if hdc_guard.0.0.is_null() {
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
        if hbm_guard.0.0.is_null() || bits.is_null() {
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
        for chunk in data.chunks_exact(4) {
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
        for chunk in data.chunks_exact_mut(4) {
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

        Some((size, size, data))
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
        if hdc_guard.0.0.is_null() {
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
        for chunk in data.chunks_exact(4) {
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
        for chunk in data.chunks_exact_mut(4) {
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
pub fn extract_icon_from_hicon(hicon_raw: isize, fallback_size: u32) -> Option<(u32, u32, Vec<u8>)> {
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
    if hdc_guard.0.0.is_null() {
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

    let has_alpha = color_data.chunks_exact(4).any(|px| px[3] != 0);
    if has_alpha {
        for px in color_data.chunks_exact_mut(4) {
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
            for (cpx, mpx) in color_data.chunks_exact_mut(4).zip(mask_data.chunks_exact(4)) {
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

fn extract_icon_by_index(file_path: &str, icon_index: i32, target_size: u32) -> Option<(u32, u32, Vec<u8>)> {
    if file_path.is_empty() {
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
        // 0. UWP / AppsFolder items via IShellItemImageFactory (renders crisp Store/PWA app logos)
        let bounded_size = target_size.clamp(16, 256);
        if path.starts_with("shell:") {
            if let Ok(factory) =
                SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(PCWSTR(wide.as_ptr()), None)
            {
                let req_size = if bounded_size >= 64 { 256 } else { bounded_size };
                let sz = SIZE {
                    cx: req_size as i32,
                    cy: req_size as i32,
                };
                if let Ok(hbm) = factory.GetImage(sz, SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY) {
                    let res = hbitmap_to_premul_bgra(hbm)
                        .map(|(w, h, data)| downscale_premul_bgra(data, w, h, bounded_size));
                    let _ = DeleteObject(hbm);
                    if res.is_some() {
                        return res;
                    }
                }
                if let Ok(hbm) = factory.GetImage(sz, SIIGBF_BIGGERSIZEOK) {
                    let res = hbitmap_to_premul_bgra(hbm)
                        .map(|(w, h, data)| downscale_premul_bgra(data, w, h, bounded_size));
                    let _ = DeleteObject(hbm);
                    if res.is_some() {
                        return res;
                    }
                }
            }
            return None;
        }

        // Skip raw URI schemes like steam:// or https:// (use icon_path fallback in extract_icon_for_app).
        if path.contains("://") {
            return None;
        }

        // 1. Try Windows Shell Jumbo / ExtraLarge ImageList (256x256 / 48x48 HiDPI icons)
        let mut sfi = SHFILEINFOW::default();
        let ret = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        );

        if ret != 0 {
            for shil in [SHIL_JUMBO, SHIL_EXTRALARGE] {
                if let Ok(image_list) = SHGetImageList::<IImageList>(shil as i32) {
                    if let Ok(hicon) = image_list.GetIcon(sfi.iIcon, ILD_TRANSPARENT.0) {
                        let result = hicon_to_premul_bgra(hicon, target_size);
                        let _ = DestroyIcon(hicon);
                        if result.is_some() {
                            return result;
                        }
                    }
                }
            }
        }

        // 1b. Try IShellItemImageFactory for .lnk / .exe / .appref-ms / .url (high-res native Shell thumbnail/icon)
        if let Ok(factory) =
            SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(PCWSTR(wide.as_ptr()), None)
        {
            let req_size = if bounded_size >= 64 { 256 } else { bounded_size };
            let sz = SIZE {
                cx: req_size as i32,
                cy: req_size as i32,
            };
            if let Ok(hbm) = factory.GetImage(sz, SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY) {
                let res = hbitmap_to_premul_bgra(hbm)
                    .map(|(w, h, data)| downscale_premul_bgra(data, w, h, bounded_size));
                let _ = DeleteObject(hbm);
                if res.is_some() {
                    return res;
                }
            }
        }

        // 2. Fallback to direct SHGetFileInfoW(SHGFI_ICON | SHGFI_LARGEICON)
        let mut sfi_icon = SHFILEINFOW::default();
        if SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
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
        let extracted = ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            0,
            Some(&mut large_icon),
            None,
            1,
        );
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
            if std::path::Path::new(&icon_file).exists() {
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
pub fn extract_icon_from_hwnd(
    hwnd_val: isize,
    exe_path: &str,
    target_size: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    // Prefer HiDPI Jumbo icon from exe path first for crisp 256px quality on 1440p/4K screens
    if let Some(icon) = extract_icon_from_path(exe_path, target_size) {
        return Some(icon);
    }

    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        if hwnd.0.is_null() {
            return None;
        }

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
            return hicon_to_premul_bgra(hicon, target_size);
        }
    }

    None
}

/// Extracts the native Windows Recycle Bin icon from imageres.dll.
pub fn extract_recycle_bin_icon(target_size: u32) -> Option<(u32, u32, Vec<u8>)> {
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let dll_path = format!(r"{}\System32\imageres.dll", sys_root.trim_end_matches('\\'));
    let wide = to_wide(&dll_path);
    unsafe {
        let mut large_icon = HICON::default();
        // imageres.dll index 54 is the standard empty Recycle Bin icon
        let count = ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            54,
            Some(&mut large_icon),
            None,
            1,
        );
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
    use super::downscale_premul_bgra;

    #[test]
    fn downscale_reduces_oversized_1024_icon_to_budget() {
        let mut src = vec![0u8; 1024 * 1024 * 4];
        for px in src.chunks_exact_mut(4) {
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
        for px in dst.chunks_exact(4) {
            assert!((126..=129).contains(&px[0]), "unexpected aliased channel: {}", px[0]);
            assert_eq!(px[3], 255);
        }
    }
}
