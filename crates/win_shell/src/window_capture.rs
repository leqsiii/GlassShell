use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE,
    SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, IsIconic};

const PW_RENDERFULLCONTENT: u32 = 0x0000_0002;

#[derive(Debug, Clone)]
pub struct WindowSnapshot {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA8 pixels suitable for Direct2D bitmaps.
    pub bgra: Vec<u8>,
    pub window_rect: (i32, i32, i32, i32),
}

/// Returns `true` when the interior 10% inset region of `snap` is essentially blank / solid-black
/// (`mean_luma < 3.0 && variance < 1.0`), catching Win11 Explorer/WinUI 3 `PrintWindow` black frames.
pub fn is_snapshot_blank_or_solid_black(snap: &WindowSnapshot) -> bool {
    let w = snap.width as usize;
    let h = snap.height as usize;
    if w < 4 || h < 4 {
        return true;
    }
    let Some(expected) = w.checked_mul(h).and_then(|px| px.checked_mul(4)) else {
        return true;
    };
    if snap.bgra.len() < expected {
        return true;
    }
    let x0 = (w / 10).min(w.saturating_sub(1));
    let x1 = (w - x0).max(x0 + 1);
    let y0 = (h / 10).min(h.saturating_sub(1));
    let y1 = (h - y0).max(y0 + 1);

    let step_x = ((x1 - x0) / 32).max(1);
    let step_y = ((y1 - y0) / 32).max(1);

    let mut count = 0u64;
    let mut sum = 0.0_f64;
    let mut sum_sq = 0.0_f64;

    let mut y = y0;
    while y < y1 {
        let row_off = y * w * 4;
        let mut x = x0;
        while x < x1 {
            let i = row_off + x * 4;
            let b = snap.bgra[i] as f64;
            let g = snap.bgra[i + 1] as f64;
            let r = snap.bgra[i + 2] as f64;
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            sum += luma;
            sum_sq += luma * luma;
            count += 1;
            x += step_x;
        }
        y += step_y;
    }
    if count == 0 {
        return true;
    }
    let mean = sum / count as f64;
    let var = (sum_sq / count as f64 - mean * mean).max(0.0);
    mean < 3.0 && var < 1.0
}

/// Captures a crisp downscaled snapshot of a non-minimized window for minimized-dock thumbnails
/// or fallback minimize animation frames (cropped cleanly to `DWMWA_EXTENDED_FRAME_BOUNDS`).
pub fn capture_window_snapshot(
    hwnd_val: isize,
    max_width: u32,
    max_height: u32,
) -> Option<WindowSnapshot> {
    if hwnd_val == 0 {
        return None;
    }

    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        if IsIconic(hwnd).as_bool() {
            return None;
        }

        let mut win_rect = RECT::default();
        if GetWindowRect(hwnd, &mut win_rect).is_err() {
            return None;
        }
        let mut ext_rect = win_rect;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut ext_rect as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        );
        let full_w = (win_rect.right - win_rect.left).max(1);
        let full_h = (win_rect.bottom - win_rect.top).max(1);
        let crop_l = (ext_rect.left - win_rect.left).clamp(0, full_w - 1);
        let crop_t = (ext_rect.top - win_rect.top).clamp(0, full_h - 1);
        let crop_r = (ext_rect.right - win_rect.left).clamp(crop_l + 1, full_w);
        let crop_b = (ext_rect.bottom - win_rect.top).clamp(crop_t + 1, full_h);
        let src_w = (crop_r - crop_l).max(1) as u32;
        let src_h = (crop_b - crop_t).max(1) as u32;
        if src_w < 32 || src_h < 32 {
            return None;
        }

        let scale = (max_width as f32 / src_w as f32)
            .min(max_height as f32 / src_h as f32)
            .min(1.0);
        let dst_w = ((src_w as f32 * scale).round() as u32).max(16);
        let dst_h = ((src_h as f32 * scale).round() as u32).max(16);

        // Fast foreground capture with HALFTONE downscale.
        if GetForegroundWindow() == hwnd {
            let screen_dc = GetDC(HWND::default());
            if !screen_dc.0.is_null() {
                let dst_dc = CreateCompatibleDC(screen_dc);
                if !dst_dc.0.is_null() {
                    let dst_bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: dst_w as i32,
                            biHeight: -(dst_h as i32),
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    let mut dst_bits: *mut std::ffi::c_void = std::ptr::null_mut();
                    if let Ok(dst_bm) =
                        CreateDIBSection(dst_dc, &dst_bmi, DIB_RGB_COLORS, &mut dst_bits, None, 0)
                    {
                        let old_dst = SelectObject(dst_dc, dst_bm);
                        SetStretchBltMode(dst_dc, HALFTONE);
                        let ok = StretchBlt(
                            dst_dc,
                            0,
                            0,
                            dst_w as i32,
                            dst_h as i32,
                            screen_dc,
                            ext_rect.left,
                            ext_rect.top,
                            src_w as i32,
                            src_h as i32,
                            SRCCOPY,
                        )
                        .as_bool();
                        let mut bgra = vec![0u8; (dst_w * dst_h * 4) as usize];
                        if ok && !dst_bits.is_null() {
                            std::ptr::copy_nonoverlapping(
                                dst_bits as *const u8,
                                bgra.as_mut_ptr(),
                                bgra.len(),
                            );
                        }
                        SelectObject(dst_dc, old_dst);
                        let _ = DeleteObject(dst_bm);
                        let _ = DeleteDC(dst_dc);
                        let _ = ReleaseDC(HWND::default(), screen_dc);

                        if ok {
                            for px in bgra.as_chunks_mut::<4>().0 {
                                px[3] = 255;
                            }
                            let snap = WindowSnapshot {
                                width: dst_w,
                                height: dst_h,
                                bgra,
                                window_rect: (
                                    ext_rect.left,
                                    ext_rect.top,
                                    ext_rect.right,
                                    ext_rect.bottom,
                                ),
                            };
                            if !is_snapshot_blank_or_solid_black(&snap) {
                                return Some(snap);
                            }
                        }
                    } else {
                        let _ = DeleteDC(dst_dc);
                        let _ = ReleaseDC(HWND::default(), screen_dc);
                    }
                } else {
                    let _ = ReleaseDC(HWND::default(), screen_dc);
                }
            }
        }

        // 1. Capture full window (`GetWindowRect`) via PrintWindow(PW_RENDERFULLCONTENT)
        let src_dc = CreateCompatibleDC(None);
        if src_dc.0.is_null() {
            return None;
        }

        let src_bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: full_w,
                biHeight: -full_h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut src_bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(src_bm) = CreateDIBSection(src_dc, &src_bmi, DIB_RGB_COLORS, &mut src_bits, None, 0)
        else {
            let _ = DeleteDC(src_dc);
            return None;
        };
        let old_src = SelectObject(src_dc, src_bm);

        let ok = PrintWindow(hwnd, src_dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool()
            || PrintWindow(hwnd, src_dc, PRINT_WINDOW_FLAGS(0)).as_bool();

        if !ok {
            SelectObject(src_dc, old_src);
            let _ = DeleteObject(src_bm);
            let _ = DeleteDC(src_dc);
            return None;
        }

        // 2. High-quality HALFTONE downscale cropping away invisible Win11 shadow/resize borders
        let dst_dc = CreateCompatibleDC(None);
        if dst_dc.0.is_null() {
            SelectObject(src_dc, old_src);
            let _ = DeleteObject(src_bm);
            let _ = DeleteDC(src_dc);
            return None;
        }

        let dst_bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dst_w as i32,
                biHeight: -(dst_h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut dst_bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(dst_bm) = CreateDIBSection(dst_dc, &dst_bmi, DIB_RGB_COLORS, &mut dst_bits, None, 0)
        else {
            let _ = DeleteDC(dst_dc);
            SelectObject(src_dc, old_src);
            let _ = DeleteObject(src_bm);
            let _ = DeleteDC(src_dc);
            return None;
        };
        let old_dst = SelectObject(dst_dc, dst_bm);

        SetStretchBltMode(dst_dc, HALFTONE);
        let _ = StretchBlt(
            dst_dc,
            0,
            0,
            dst_w as i32,
            dst_h as i32,
            src_dc,
            crop_l,
            crop_t,
            src_w as i32,
            src_h as i32,
            SRCCOPY,
        );

        let byte_len = (dst_w * dst_h * 4) as usize;
        let mut bgra = vec![0u8; byte_len];
        if !dst_bits.is_null() {
            std::ptr::copy_nonoverlapping(dst_bits as *const u8, bgra.as_mut_ptr(), byte_len);
        }

        SelectObject(dst_dc, old_dst);
        let _ = DeleteObject(dst_bm);
        let _ = DeleteDC(dst_dc);
        SelectObject(src_dc, old_src);
        let _ = DeleteObject(src_bm);
        let _ = DeleteDC(src_dc);

        // Force opaque alpha for captured window contents (PrintWindow leaves alpha 0 on GDI windows)
        for px in bgra.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }

        let snap = WindowSnapshot {
            width: dst_w,
            height: dst_h,
            bgra,
            window_rect: (ext_rect.left, ext_rect.top, ext_rect.right, ext_rect.bottom),
        };
        if is_snapshot_blank_or_solid_black(&snap) {
            return None;
        }
        Some(snap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_and_solid_black_snapshots_are_rejected() {
        let black = WindowSnapshot {
            width: 64,
            height: 64,
            bgra: vec![0u8; 64 * 64 * 4],
            window_rect: (0, 0, 64, 64),
        };
        assert!(is_snapshot_blank_or_solid_black(&black));

        // Near-black uniform frame (e.g. dark WinUI 3 black buffer with alpha 255)
        let mut near_black = vec![0u8; 64 * 64 * 4];
        for px in near_black.as_chunks_mut::<4>().0 {
            px[0] = 2;
            px[1] = 2;
            px[2] = 2;
            px[3] = 255;
        }
        let nb = WindowSnapshot {
            width: 64,
            height: 64,
            bgra: near_black,
            window_rect: (0, 0, 64, 64),
        };
        assert!(is_snapshot_blank_or_solid_black(&nb));

        // Real window content with light/dark variance is accepted.
        let mut real = vec![0u8; 64 * 64 * 4];
        for (idx, px) in real.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let v = if idx % 2 == 0 { 220u8 } else { 24u8 };
            px[0] = v;
            px[1] = v;
            px[2] = v;
            px[3] = 255;
        }
        let rsnap = WindowSnapshot {
            width: 64,
            height: 64,
            bgra: real,
            window_rect: (0, 0, 64, 64),
        };
        assert!(!is_snapshot_blank_or_solid_black(&rsnap));
    }
}
