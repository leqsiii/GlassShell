//! Draws every vector icon into BMP files, one per display scale, to compare strokes, sizes and
//! pixel alignment by eye:
//! `cargo run -p glass_gfx --example icon_sheet -- <folder> [size in DIP]`.
//!
//! One row of cells in the order of `ICONS`; the names go to `icons.txt` in the same folder.

use glass_gfx::icons_vec::*;
use glass_gfx::GfxSurface;
use std::path::Path;
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

type Draw = fn(&GfxSurface, f32, f32, f32, D2D1_COLOR_F) -> Result<()>;

const PER_ROW: usize = 12;
const CELL: f32 = 32.0;

macro_rules! icons {
    ($($name:literal => $draw:expr),+ $(,)?) => { &[$(($name, $draw as Draw)),+] };
}

const ICONS: &[(&str, Draw)] = icons![
    "search" => draw_vec_search,
    "wifi" => draw_vec_wifi,
    "wifi 40%" => |s, x, y, z, c| draw_vec_wifi_strength(s, x, y, z, c, 40),
    "bluetooth" => draw_vec_bluetooth,
    "bluetooth off" => |s, x, y, z, c| draw_vec_bluetooth_ex(s, x, y, z, c, false),
    "hotspot" => draw_vec_hotspot,
    "moon" => draw_vec_moon,
    "theme" => draw_vec_theme,
    "mirror" => draw_vec_mirror,
    "speaker" => |s, x, y, z, c| draw_vec_speaker(s, x, y, z, c, false),
    "speaker muted" => |s, x, y, z, c| draw_vec_speaker(s, x, y, z, c, true),
    "leaf" => draw_vec_leaf,
    "balance" => draw_vec_balance,
    "bolt" => draw_vec_bolt,
    "coffee" => draw_vec_coffee,
    "lock" => draw_vec_lock,
    "mic" => |s, x, y, z, c| draw_vec_mic(s, x, y, z, c, false),
    "mic muted" => |s, x, y, z, c| draw_vec_mic(s, x, y, z, c, true),
    "plug" => draw_vec_plug,
    "display" => draw_vec_display,
    "control center" => draw_vec_control_center,
    "glass emblem" => draw_vec_glass_emblem,
    "projection 0" => |s, x, y, z, c| draw_vec_projection_mode(s, x, y, z, c, 0),
    "projection 1" => |s, x, y, z, c| draw_vec_projection_mode(s, x, y, z, c, 1),
    "projection 2" => |s, x, y, z, c| draw_vec_projection_mode(s, x, y, z, c, 2),
    "projection 3" => |s, x, y, z, c| draw_vec_projection_mode(s, x, y, z, c, 3),
    "refresh" => |s, x, y, z, c| draw_vec_refresh(s, x, y, z, c, 0.0),
    "music note" => draw_vec_music_note,
    "sun" => draw_vec_sun,
    "output device" => draw_vec_output_device,
    "spinner" => |s, x, y, z, c| draw_vec_spinner_ring(s, x, y, z, c, 0.0),
    "chevron right" => draw_vec_chevron_right,
    "chevron left" => draw_vec_chevron_left,
    "airplane" => draw_vec_airplane,
    "accessibility" => draw_vec_accessibility,
    "camera sparkles" => draw_vec_camera_sparkles,
    "mixer" => draw_vec_mixer_sliders,
    "gear" => draw_vec_gear,
    "battery" => draw_vec_battery_glyph,
    "dock" => draw_vec_dock_glyph,
    "ethernet" => draw_vec_ethernet,
    "power" => draw_vec_power,
    "restart" => draw_vec_restart_arrow,
    "sign out" => draw_vec_sign_out,
    "check" => draw_vec_check,
    "play" => draw_vec_media_play,
    "pause" => draw_vec_media_pause,
    "previous" => draw_vec_media_prev,
    "next" => draw_vec_media_next,
    "headphones" => draw_vec_headphones,
    "transfer" => draw_vec_transfer_arrow,
    "shelf" => draw_vec_shelf_tray,
    "widgets" => draw_vec_widgets_grid,
    "copy" => draw_vec_copy,
    "bell" => draw_vec_bell,
    "close" => draw_vec_close_x,
    "shuffle" => draw_vec_shuffle,
    "repeat" => draw_vec_repeat,
    "timer" => draw_vec_timer,
    "reset" => draw_vec_reset_ccw,
    "document" => |s, x, y, z, c| draw_vec_file_doc(s, x, y, z, c, false),
    "archive" => |s, x, y, z, c| draw_vec_file_doc(s, x, y, z, c, true),
    "image" => draw_vec_file_image,
    "mouse" => draw_vec_mouse,
    "keyboard" => draw_vec_keyboard,
    "gamepad" => draw_vec_gamepad,
    "home" => draw_vec_home,
    "lyrics" => draw_vec_lyrics,
    "swap" => draw_vec_swap,
    "phone" => draw_vec_phone,
    "earbud" => |s, x, y, z, c| draw_vec_earbud(s, x, y, z, c, true),
    "earbuds" => draw_vec_earbuds,
    "earbuds case" => draw_vec_pods_case,
    "plus" => draw_vec_plus,
    "minus" => draw_vec_minus,
    "pencil" => draw_vec_pencil,
    "drag grip" => draw_vec_drag_grip,
];

unsafe extern "system" fn wnd_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

fn hidden_window() -> Result<HWND> {
    // SAFETY: Registers a class with a valid procedure and creates a window that is never shown.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance.into(),
            lpszClassName: w!("GlassShellIconSheet"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            class.lpszClassName,
            w!(""),
            WS_POPUP,
            0,
            0,
            64,
            64,
            None,
            None,
            instance,
            None,
        )
    }
}

/// The frame just drawn as a 32-bit BMP file.
fn read_frame(surface: &GfxSurface) -> Result<Vec<u8>> {
    let (width, height) = (surface.width_px(), surface.height_px());
    // SAFETY: Copies the target into a bitmap that the CPU may read; the mapped rows are
    // `pitch * height` bytes long and are read before `Unmap`.
    unsafe {
        let ctx = &surface.d2d_ctx;
        let target: ID2D1Bitmap1 = ctx.GetTarget()?.cast()?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: target.GetPixelFormat(),
            dpiX: surface.dpi(),
            dpiY: surface.dpi(),
            bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let copy = ctx.CreateBitmap(D2D_SIZE_U { width, height }, None, 0, &props)?;
        ctx.Flush(None, None)?;
        copy.CopyFromBitmap(None, &target, None)?;
        let map = copy.Map(D2D1_MAP_OPTIONS_READ)?;
        let size = width * height * 4;
        let mut bmp = Vec::with_capacity(54 + size as usize);
        bmp.extend_from_slice(b"BM");
        for value in [54 + size, 0, 54, 40, width, height.wrapping_neg()] {
            bmp.extend_from_slice(&value.to_le_bytes());
        }
        bmp.extend_from_slice(&[1, 0, 32, 0]);
        bmp.extend_from_slice(&[0; 24]);
        for row in 0..height as usize {
            let start = map.bits.add(row * map.pitch as usize);
            bmp.extend_from_slice(std::slice::from_raw_parts(start, width as usize * 4));
        }
        copy.Unmap()?;
        Ok(bmp)
    }
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let folder = args.next().unwrap_or_else(|| "icon-sheet".into());
    let size: f32 = args.next().map_or(Ok(16.0), |s| s.parse())?;
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder)?;

    let rows = ICONS.len().div_ceil(PER_ROW);
    let hwnd = hidden_window()?;
    for percent in [100_u32, 125, 150, 200] {
        let scale = percent as f32 / 100.0;
        let width = (PER_ROW as f32 * CELL * scale).ceil() as u32;
        let height = (rows as f32 * CELL * scale).ceil() as u32;
        let surface = GfxSurface::new(hwnd, width, height, 96.0 * scale)?;
        let frame = surface.begin_frame_guard();
        // SAFETY: Called inside a frame of this surface.
        unsafe {
            let back = D2D1_COLOR_F {
                r: 0.12,
                g: 0.12,
                b: 0.13,
                a: 1.0,
            };
            surface.d2d_ctx.Clear(Some(&back));
        }
        let ink = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };
        for (i, (_, draw)) in ICONS.iter().enumerate() {
            let x = (i % PER_ROW) as f32 * CELL + CELL * 0.5;
            let y = (i / PER_ROW) as f32 * CELL + CELL * 0.5;
            draw(&surface, x, y, size, ink)?;
        }
        std::fs::write(folder.join(format!("{percent}.bmp")), read_frame(&surface)?)?;
        frame.finish_immediate(&surface)?;
    }
    let names: Vec<&str> = ICONS.iter().map(|(name, _)| *name).collect();
    std::fs::write(folder.join("icons.txt"), names.join("\n"))?;
    // SAFETY: Our own window, on the thread that created it.
    unsafe { DestroyWindow(hwnd)? };
    Ok(())
}
