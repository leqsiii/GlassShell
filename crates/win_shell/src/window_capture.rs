use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, COLORONCOLOR,
    DIB_RGB_COLORS, HALFTONE, SRCCOPY,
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

/// Captures a crisp downscaled snapshot of a non-minimized window for minimized-dock thumbnails.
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

        let mut rect = RECT::default();
        let got_ext = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok();
        if !got_ext && GetWindowRect(hwnd, &mut rect).is_err() {
            return None;
        }
        let src_w = (rect.right - rect.left).max(1) as u32;
        let src_h = (rect.bottom - rect.top).max(1) as u32;
        if src_w < 32 || src_h < 32 {
            return None;
        }

        let scale = (max_width as f32 / src_w as f32)
            .min(max_height as f32 / src_h as f32)
            .min(1.0);
        let dst_w = ((src_w as f32 * scale).round() as u32).max(16);
        let dst_h = ((src_h as f32 * scale).round() as u32).max(16);

        // Ultra-fast 1ms capture path when the window is currently foreground on screen:
        // avoids 50..120ms synchronous PrintWindow stalls in Chrome/Electron/VS Code!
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
                        SetStretchBltMode(dst_dc, COLORONCOLOR);
                        let ok = StretchBlt(
                            dst_dc,
                            0,
                            0,
                            dst_w as i32,
                            dst_h as i32,
                            screen_dc,
                            rect.left,
                            rect.top,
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
                            let mut any_non_black = false;
                            for px in bgra.as_chunks_mut::<4>().0 {
                                if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                                    any_non_black = true;
                                }
                                px[3] = 255;
                            }
                            if any_non_black {
                                return Some(WindowSnapshot {
                                    width: dst_w,
                                    height: dst_h,
                                    bgra,
                                    window_rect: (rect.left, rect.top, rect.right, rect.bottom),
                                });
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

        // 1. Capture full window into an offscreen DC via PrintWindow(PW_RENDERFULLCONTENT)
        let src_dc = CreateCompatibleDC(None);
        if src_dc.0.is_null() {
            return None;
        }

        let src_bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: src_w as i32,
                biHeight: -(src_h as i32),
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

        // 2. High-quality halftone downscale into destination DIB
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
            0,
            0,
            src_w as i32,
            src_h as i32,
            SRCCOPY,
        );

        let byte_len = (dst_w * dst_h * 4) as usize;
        let mut bgra = vec![0u8; byte_len];
        std::ptr::copy_nonoverlapping(dst_bits as *const u8, bgra.as_mut_ptr(), byte_len);

        SelectObject(dst_dc, old_dst);
        let _ = DeleteObject(dst_bm);
        let _ = DeleteDC(dst_dc);
        SelectObject(src_dc, old_src);
        let _ = DeleteObject(src_bm);
        let _ = DeleteDC(src_dc);

        // Force opaque alpha for captured window contents (PrintWindow leaves alpha 0 on GDI windows)
        let mut any_non_black = false;
        for px in bgra.as_chunks_mut::<4>().0 {
            if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                any_non_black = true;
            }
            px[3] = 255;
        }

        if !any_non_black {
            return None;
        }

        Some(WindowSnapshot {
            width: dst_w,
            height: dst_h,
            bgra,
            window_rect: (rect.left, rect.top, rect.right, rect.bottom),
        })
    }
}
