//! One reading of the screen under a window about to open, for adaptive glass density.
//!
//! No timers and no re-reading: a popover asks once, before it is shown.

use glass_core::config::LogLevel;
use glass_core::logging::log_msg;
use glass_core::{wcag_relative_luminance, BackdropLuma};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE,
    HBITMAP, HDC, SRCCOPY,
};

/// Zones are judged separately, so a panel lying half on white and half on black is caught.
const COLUMNS: usize = 4;
const ROWS: usize = 3;
const ZONE_PX: usize = 8;
const WIDTH: usize = COLUMNS * ZONE_PX;
const HEIGHT: usize = ROWS * ZONE_PX;

/// Worst zone's 25th and 75th luminance percentiles of a `WIDTH x HEIGHT` BGRA thumbnail.
fn judge(pixels: &[u32]) -> Option<BackdropLuma> {
    if pixels.len() != WIDTH * HEIGHT {
        return None;
    }
    let mut result = BackdropLuma {
        dark: 1.0,
        bright: 0.0,
    };
    let mut zone = [0.0_f32; ZONE_PX * ZONE_PX];
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            for (i, value) in zone.iter_mut().enumerate() {
                let x = column * ZONE_PX + i % ZONE_PX;
                let y = row * ZONE_PX + i / ZONE_PX;
                let [b, g, r, _] = pixels[y * WIDTH + x].to_le_bytes();
                *value = wcag_relative_luminance([
                    f32::from(r) / 255.0,
                    f32::from(g) / 255.0,
                    f32::from(b) / 255.0,
                    1.0,
                ]);
            }
            zone.sort_by(f32::total_cmp);
            result.dark = result.dark.min(zone[zone.len() / 4]);
            result.bright = result.bright.max(zone[zone.len() * 3 / 4]);
        }
    }
    Some(result)
}

struct ScreenDc(HDC);
impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: releases the screen DC obtained by `GetDC`.
        unsafe { ReleaseDC(None, self.0) };
    }
}

struct MemoryDc(HDC);
impl Drop for MemoryDc {
    fn drop(&mut self) {
        // SAFETY: deletes the DC this wrapper created.
        if !unsafe { DeleteDC(self.0) }.as_bool() {
            log_msg(LogLevel::Debug, "backdrop", "DeleteDC failed");
        }
    }
}

struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: the bitmap is deselected before this wrapper is dropped.
        if !unsafe { DeleteObject(self.0) }.as_bool() {
            log_msg(LogLevel::Debug, "backdrop", "DeleteObject failed");
        }
    }
}

fn thumbnail(x: i32, y: i32, width: i32, height: i32) -> Option<Vec<u32>> {
    // SAFETY: every handle is owned by a guard; `bits` points at `WIDTH * HEIGHT` 32-bit pixels
    // of the DIB section, which outlives the copy.
    unsafe {
        let screen = ScreenDc(GetDC(None));
        if screen.0.is_invalid() {
            return None;
        }
        let memory = MemoryDc(CreateCompatibleDC(screen.0));
        if memory.0.is_invalid() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: WIDTH as i32,
                biHeight: -(HEIGHT as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap =
            Bitmap(CreateDIBSection(memory.0, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?);
        if bits.is_null() {
            return None;
        }
        let previous = SelectObject(memory.0, bitmap.0);
        SetStretchBltMode(memory.0, HALFTONE);
        let copied = StretchBlt(
            memory.0,
            0,
            0,
            WIDTH as i32,
            HEIGHT as i32,
            screen.0,
            x,
            y,
            width,
            height,
            SRCCOPY,
        )
        .as_bool();
        let pixels =
            copied.then(|| std::slice::from_raw_parts(bits.cast::<u32>(), WIDTH * HEIGHT).to_vec());
        SelectObject(memory.0, previous);
        pixels
    }
}

/// Same judgement for a region of an image already in memory (BGRA), given as fractions of it.
/// Used for surfaces that stay on screen, which cannot sample what they cover.
pub fn judge_region(
    bgra: &[u8],
    width: u32,
    height: u32,
    region: [f32; 4],
) -> Option<BackdropLuma> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || bgra.len() < w * h * 4 {
        return None;
    }
    let [left, top, right, bottom] = region.map(|v| v.clamp(0.0, 1.0));
    let at = |from: f32, to: f32, i: usize, n: usize, size: usize| {
        let f = from + (to - from).max(0.0) * (i as f32 + 0.5) / n as f32;
        ((f * size as f32) as usize).min(size - 1)
    };
    let mut pixels = vec![0_u32; WIDTH * HEIGHT];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let o = (at(top, bottom, y, HEIGHT, h) * w + at(left, right, x, WIDTH, w)) * 4;
            pixels[y * WIDTH + x] =
                u32::from_le_bytes([bgra[o], bgra[o + 1], bgra[o + 2], bgra[o + 3]]);
        }
    }
    judge(&pixels)
}

/// `None` (and the role's own density) when the screen cannot be read, e.g. on the secure desktop.
pub fn sample_screen(x: i32, y: i32, width: i32, height: i32) -> Option<BackdropLuma> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let reading = thumbnail(x, y, width, height).and_then(|pixels| judge(&pixels));
    if reading.is_none() {
        log_msg(
            LogLevel::Debug,
            "backdrop",
            "screen could not be read; using the role density",
        );
    }
    reading
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_dark_and_one_light_zone_are_both_reported() {
        let mut pixels = vec![0x00FF_FFFF_u32; WIDTH * HEIGHT];
        let white = judge(&pixels).unwrap();
        assert!(white.dark > 0.99 && white.bright > 0.99);
        // Only the top-left zone turns black: a mean would hide it.
        for y in 0..ZONE_PX {
            for x in 0..ZONE_PX {
                pixels[y * WIDTH + x] = 0;
            }
        }
        let mixed = judge(&pixels).unwrap();
        assert_eq!(mixed.dark, 0.0);
        assert!(mixed.bright > 0.99);
        assert_eq!(judge(&pixels[1..]), None);
    }
}
