//! Motion blur of the mouse pointer: fading copies of its picture along the way it just came.
//!
//! The real pointer is never hidden, moved or delayed. Windows draws it as always and the copies
//! are only painted behind it, so aiming does not change.
//!
//! While the mouse rests the thread sleeps in `GetMessageW`. The first raw input report wakes it;
//! then the reports are turned off and the position is read once per refresh, so a mouse with
//! 8000 reports a second costs the same as one with 125. Windows keeps the reports back while a
//! program of the administrator is in front; only then a timer looks for the movement.

use crate::win_key_hook::is_foreground_elevated_other_process;
use glass_core::logging::log_msg;
use glass_core::{AnimationConfig, LogLevel};
use glass_gfx::{monitor_from_point, wait_for_vblank_or_fallback, MonitorBounds};
use glass_win_shell::is_monitor_in_fullscreen_game;
use std::collections::VecDeque;
use std::sync::{mpsc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{w, Result};
use windows::Win32::Foundation::{
    COLORREF, E_FAIL, HANDLE, HWND, LPARAM, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetObjectW,
    SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Input::{
    RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_INPUTSINK, RIDEV_REMOVE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CopyImage, CreateWindowExW, DestroyCursor, DestroyWindow, DispatchMessageW, DrawIconEx,
    GetCursorInfo, GetCursorPos, GetForegroundWindow, GetIconInfo, GetMessageW, GetSystemMetrics,
    KillTimer, MsgWaitForMultipleObjects, PeekMessageW, PostThreadMessageW, SetTimer, SetWindowPos,
    ShowWindow, UpdateLayeredWindowIndirect, CURSORINFO, CURSOR_SHOWING, DI_NORMAL,
    EVENT_SYSTEM_FOREGROUND, HCURSOR, HICON, HWND_TOPMOST, ICONINFO, IMAGE_CURSOR,
    LR_COPYFROMRESOURCE, MSG, PM_NOREMOVE, PM_REMOVE, QS_POSTMESSAGE, SM_CXCURSOR, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, ULW_ALPHA,
    UPDATELAYEREDWINDOWINFO, WINEVENT_OUTOFCONTEXT, WM_APP, WM_INPUT, WM_QUIT, WM_TIMER,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Upper limit of the copies in one frame; it bounds the work of a very fast flick.
const MAX_COPIES: usize = 240;
/// Wanted distance between two copies in pixels. With more, single pointers can be told apart.
const COPY_GAP_PX: f32 = 1.0;
/// The blur never reaches further back than this, which also bounds the canvas.
const MAX_REACH_DIP: f32 = 480.0;
/// Faster than a hand can move: a program placed the pointer somewhere else.
const JUMP_DIP_PER_S: f32 = 40_000.0;
/// The frames go on for this long after the last movement.
const REST: Duration = Duration::from_millis(120);
/// How often a fullscreen game under the pointer is looked for while the mouse moves.
const GAME_CHECK: Duration = Duration::from_millis(500);
/// How often a movement is looked for while a program of the administrator is in front.
const ADMIN_POLL_MS: u32 = 50;
/// Tells the thread that another window came to the front.
const WM_APP_FOREGROUND: u32 = WM_APP + 1;
/// The canvas grows in these steps, so that it is not made anew every frame.
const CANVAS_STEP: i32 = 64;

#[derive(Clone, Copy, Default)]
struct Settings {
    length: Duration,
    strength: f32,
    min_cm_per_s: f32,
    in_fullscreen: bool,
}

static SETTINGS: Mutex<Settings> = Mutex::new(Settings {
    length: Duration::ZERO,
    strength: 0.0,
    min_cm_per_s: 0.0,
    in_fullscreen: false,
});
static THREAD: Mutex<Option<(u32, JoinHandle<()>)>> = Mutex::new(None);

/// Starts, changes or stops the blur; off means no thread, window or raw input.
pub fn sync_cursor_blur(anim: &AnimationConfig, os_reduced_motion: bool) {
    if !anim.cursor_blur || !anim.effective_enabled(os_reduced_motion) {
        stop_cursor_blur();
        return;
    }
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Settings {
        length: Duration::from_millis(anim.cursor_blur_length_ms.into()),
        strength: anim.cursor_blur_strength_pct as f32 / 100.0,
        min_cm_per_s: anim.cursor_blur_min_speed as f32,
        in_fullscreen: anim.cursor_blur_fullscreen,
    };
    let mut thread = THREAD.lock().unwrap_or_else(|e| e.into_inner());
    if thread.as_ref().is_some_and(|(_, join)| !join.is_finished()) {
        return;
    }
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("glass-cursor-blur".into())
        .spawn(move || {
            let mut msg = MSG::default();
            // SAFETY: creates the message queue of this thread, so `WM_QUIT` cannot be lost.
            let tid = unsafe {
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                GetCurrentThreadId()
            };
            if tx.send(tid).is_ok() {
                if let Err(e) = run() {
                    warn(&format!("stopped: {e}"));
                }
            }
        });
    match spawned {
        Ok(join) => *thread = rx.recv().ok().map(|tid| (tid, join)),
        Err(e) => warn(&format!("no thread: {e}")),
    }
}

pub fn stop_cursor_blur() {
    let taken = THREAD.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some((tid, join)) = taken else { return };
    // SAFETY: `join` is still held, so the thread id was not given to another thread.
    let posted = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
    if let (Err(e), false) = (posted, join.is_finished()) {
        // Without the message the thread may never end: leave it rather than hang the UI.
        warn(&format!("WM_QUIT failed: {e}"));
        return;
    }
    if join.join().is_err() {
        log_msg(LogLevel::Error, "cursor_blur", "the thread panicked");
    }
}

fn warn(text: &str) {
    log_msg(LogLevel::Warn, "cursor_blur", text);
}

// ── The way of the pointer ──────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Sample {
    at: Instant,
    x: f32,
    y: f32,
}

/// One faded picture of the pointer; `x` and `y` are where its hotspot was.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ghost {
    x: f32,
    y: f32,
    alpha: u32,
}

/// Where the pointer was at `t`: a smooth curve through the samples, so a fast circle has no
/// corners. It stays inside each step, so the blur never runs ahead of a pointer that stopped.
fn position_at(samples: &VecDeque<Sample>, t: Instant) -> Option<(f32, f32)> {
    let next = samples.partition_point(|s| s.at <= t);
    let last = samples.len().checked_sub(1)?;
    if next == 0 || next > last {
        let s = samples[next.min(last)];
        return Some((s.x, s.y));
    }
    let (a, b) = (samples[next - 1], samples[next]);
    let (before, after) = (
        samples[next.saturating_sub(2)],
        samples[(next + 1).min(last)],
    );
    let u = (t - a.at).as_secs_f32() / (b.at - a.at).as_secs_f32();
    // Catmull-Rom.
    let curve = |p0: f32, p1: f32, p2: f32, p3: f32| {
        let v = p1
            + 0.5
                * u
                * (p2 - p0
                    + u * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + u * (3.0 * (p1 - p2) + p3 - p0)));
        v.clamp(p1.min(p2), p1.max(p2))
    };
    Some((
        curve(before.x, a.x, b.x, after.x),
        curve(before.y, a.y, b.y, after.y),
    ))
}

/// Length of the way since `from`, in pixels.
fn distance_since(samples: &VecDeque<Sample>, from: Instant) -> f32 {
    let Some(mut prev) = position_at(samples, from) else {
        return 0.0;
    };
    let mut sum = 0.0;
    for s in samples.iter().filter(|s| s.at > from) {
        sum += (s.x - prev.0).hypot(s.y - prev.1);
        prev = (s.x, s.y);
    }
    sum
}

/// The copies to paint now, from the oldest to the newest. Empty while the mouse is slow.
fn ghosts(
    samples: &VecDeque<Sample>,
    now: Instant,
    set: Settings,
    scale: f32,
    shape_px: f32,
    out: &mut Vec<Ghost>,
) {
    out.clear();
    let Some(start) = now.checked_sub(set.length) else {
        return;
    };
    let mut way = distance_since(samples, start);
    let seconds = set.length.as_secs_f32();
    if way < 1.0 || seconds <= 0.0 {
        return;
    }
    // The blur comes in softly between the chosen speed and one and a half of it.
    let min_px_per_s = set.min_cm_per_s * scale * 96.0 / 2.54;
    let ramp = ((way / seconds - min_px_per_s) / (min_px_per_s * 0.5).max(1.0)).clamp(0.0, 1.0);
    if ramp <= 0.0 {
        return;
    }
    let mut reach = set.length;
    let max_way = MAX_REACH_DIP * scale;
    if way > max_way {
        reach = reach.mul_f32(max_way / way);
        way = max_way;
    }
    let count = ((way / COPY_GAP_PX).ceil() as usize).clamp(2, MAX_COPIES);
    // Copies lie on top of each other. Each one gets only its share, so that together they
    // are as strong as the user chose, at any speed and refresh rate.
    let overlap = (shape_px * 0.5 * count as f32 / way).clamp(1.0, count as f32);
    for i in (1..=count).rev() {
        let back = i as f32 / (count + 1) as f32;
        let Some((x, y)) = position_at(samples, now - reach.mul_f32(back)) else {
            return;
        };
        let wanted = (set.strength * ramp * (1.0 - back)).clamp(0.0, 0.98);
        let alpha = ((1.0 - (1.0 - wanted).powf(1.0 / overlap)) * 255.0).round() as u32;
        out.push(Ghost { x, y, alpha });
    }
}

// ── Pixels (premultiplied BGRA) ─────────────────────────────────────────────

/// Multiplies all four channels by `a` / 255.
fn fade(px: u32, a: u32) -> u32 {
    const M: u32 = 0x00ff_00ff;
    let rb = (px & M) * a + 0x0080_0080;
    let ag = ((px >> 8) & M) * a + 0x0080_0080;
    (((rb + ((rb >> 8) & M)) >> 8) & M) | ((ag + ((ag >> 8) & M)) & !M)
}

/// The pixel of a pointer that looks like `on_black` over black and `on_white` over white.
fn pixel_from_backdrops(on_black: u32, on_white: u32) -> u32 {
    let green = |px: u32| ((px >> 8) & 0xff) as i32;
    let see_through = green(on_white) - green(on_black);
    if see_through < 0 {
        // Inverts what is under it (the text beam): grey is seen on light and on dark.
        return 0xff80_8080;
    }
    ((255 - see_through as u32) << 24) | (on_black & 0x00ff_ffff)
}

/// A 32-bit picture that GDI can draw into and this thread can write to.
struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Dib {
    fn new(w: i32, h: i32) -> Result<Self> {
        let info = BITMAPINFO {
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
        // SAFETY: `info` describes the bitmap and `bits` receives its memory; the DC is freed
        // here on failure and by `Drop` otherwise.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(E_FAIL.into());
            }
            let mut bits = std::ptr::null_mut();
            match CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) if !bits.is_null() => Ok(Self {
                    dc,
                    bitmap,
                    old: SelectObject(dc, bitmap),
                    bits: bits.cast(),
                    w,
                    h,
                }),
                other => {
                    if let Ok(bitmap) = other {
                        let _ = DeleteObject(bitmap);
                    }
                    let _ = DeleteDC(dc);
                    Err(E_FAIL.into())
                }
            }
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: the section holds `w * h` 32-bit pixels, is zeroed by Windows, lives as long
        // as `self`, and `&mut self` makes this the only access from this thread.
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: both objects were made in `new` and are freed once, the bitmap deselected.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// The picture of a pointer without its empty edges.
struct Shape {
    cursor: HCURSOR,
    dpi: u32,
    w: i32,
    h: i32,
    /// From the hotspot to the top left corner of `pixels`.
    offset: (i32, i32),
    pixels: Vec<u32>,
}

/// Pointer size from the accessibility settings of Windows; 32 is the normal one.
fn cursor_base_size() -> i32 {
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `value` and `size` describe one DWORD; the names are static strings.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\Cursors"),
            w!("CursorBaseSize"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    // The value is missing until the user changes the size for the first time.
    if read.is_ok() {
        (value as i32).clamp(32, 256)
    } else {
        32
    }
}

struct IconParts(ICONINFO);

impl IconParts {
    fn of(cursor: HCURSOR) -> Result<Self> {
        let mut info = ICONINFO::default();
        // SAFETY: `info` is a valid out pointer; its bitmaps are freed by `Drop`.
        unsafe { GetIconInfo(HICON(cursor.0), &mut info)? };
        Ok(Self(info))
    }

    fn size(&self) -> (i32, i32) {
        let colored = !self.0.hbmColor.is_invalid();
        let source = if colored {
            self.0.hbmColor
        } else {
            self.0.hbmMask
        };
        let mut bm = BITMAP::default();
        // SAFETY: `bm` has the size that is passed.
        unsafe {
            GetObjectW(
                source,
                std::mem::size_of::<BITMAP>() as i32,
                Some((&mut bm as *mut BITMAP).cast()),
            )
        };
        // Without color the bitmap holds two masks, one above the other.
        (
            bm.bmWidth,
            if colored {
                bm.bmHeight
            } else {
                bm.bmHeight / 2
            },
        )
    }
}

impl Drop for IconParts {
    fn drop(&mut self) {
        for bitmap in [self.0.hbmColor, self.0.hbmMask] {
            if !bitmap.is_invalid() {
                // SAFETY: `GetIconInfo` gave these copies to us.
                let _ = unsafe { DeleteObject(bitmap) };
            }
        }
    }
}

struct OwnedCursor(HCURSOR);

impl Drop for OwnedCursor {
    fn drop(&mut self) {
        // SAFETY: made by `CopyImage` and freed once.
        let _ = unsafe { DestroyCursor(self.0) };
    }
}

impl Shape {
    fn capture(cursor: HCURSOR, dpi: u32) -> Result<Self> {
        let (native_w, native_h) = IconParts::of(cursor)?.size();
        // Windows enlarges the usual pointers by DPI and by the size the user chose, but gives
        // out the small picture. A pointer with a size of its own is taken as it is.
        let base = cursor_base_size();
        // SAFETY: plain metric queries.
        let (system, at_dpi) = unsafe {
            (
                GetSystemMetrics(SM_CXCURSOR),
                GetSystemMetricsForDpi(SM_CXCURSOR, dpi),
            )
        };
        let (w, h) = if native_w == system || native_w == base {
            let side = at_dpi * base / 32;
            (side, side)
        } else {
            (native_w, native_h)
        };
        if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
            return Err(E_FAIL.into());
        }
        // SAFETY: copies a live cursor; a handle that is gone gives an error.
        let copy = OwnedCursor(HCURSOR(
            unsafe { CopyImage(HANDLE(cursor.0), IMAGE_CURSOR, w, h, LR_COPYFROMRESOURCE)? }.0,
        ));
        let parts = IconParts::of(copy.0)?;

        let draw_on = |backdrop: u32| -> Result<Dib> {
            let mut dib = Dib::new(w, h)?;
            dib.pixels().fill(backdrop);
            // SAFETY: draws a live cursor into our own DC; the flush ends the drawing before
            // the pixels are read.
            unsafe {
                DrawIconEx(dib.dc, 0, 0, HICON(copy.0 .0), w, h, 0, None, DI_NORMAL)?;
                let _ = GdiFlush();
            }
            Ok(dib)
        };
        let (mut black, mut white) = (draw_on(0)?, draw_on(0x00ff_ffff)?);
        let full: Vec<u32> = black
            .pixels()
            .iter()
            .zip(white.pixels().iter())
            .map(|(b, w)| pixel_from_backdrops(*b, *w))
            .collect();
        let (x0, y0, cut_w, cut_h, pixels) = trim(&full, w);
        Ok(Self {
            cursor,
            dpi,
            w: cut_w,
            h: cut_h,
            offset: (x0 - parts.0.xHotspot as i32, y0 - parts.0.yHotspot as i32),
            pixels,
        })
    }
}

/// Cuts the empty edges: left, top, width, height and the pixels that stay.
fn trim(full: &[u32], w: i32) -> (i32, i32, i32, i32, Vec<u32>) {
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, -1, -1);
    for (i, px) in full.iter().enumerate() {
        if px >> 24 != 0 {
            let (x, y) = (i as i32 % w, i as i32 / w);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    if x1 < 0 {
        return (0, 0, 0, 0, Vec::new());
    }
    let pixels = full
        .chunks_exact(w as usize)
        .skip(y0 as usize)
        .take((y1 - y0 + 1) as usize)
        .flat_map(|row| &row[x0 as usize..=x1 as usize])
        .copied()
        .collect();
    (x0, y0, x1 - x0 + 1, y1 - y0 + 1, pixels)
}

/// Lays the shape over `dst` at (`x`, `y`), which must leave it inside.
fn blend(dst: &mut [u32], dst_w: i32, shape: &Shape, x: i32, y: i32, alpha: u32) {
    for (row, src) in shape.pixels.chunks_exact(shape.w as usize).enumerate() {
        let start = ((y + row as i32) * dst_w + x) as usize;
        for (d, s) in dst[start..start + src.len()].iter_mut().zip(src) {
            if *s != 0 {
                let s = fade(*s, alpha);
                *d = s + fade(*d, 255 - (s >> 24));
            }
        }
    }
}

// ── The window ──────────────────────────────────────────────────────────────

struct Overlay {
    hwnd: HWND,
    canvas: Option<Dib>,
    /// What the last frame painted, from the top left corner of the canvas.
    painted: SIZE,
    visible: bool,
}

impl Drop for Overlay {
    fn drop(&mut self) {
        // SAFETY: created by this thread and destroyed once.
        if let Err(e) = unsafe { DestroyWindow(self.hwnd) } {
            warn(&format!("DestroyWindow: {e}"));
        }
    }
}

impl Overlay {
    fn new() -> Result<Self> {
        // SAFETY: a plain click-through window owned by this thread.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST,
                w!("Static"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )?
        };
        Ok(Self {
            hwnd,
            canvas: None,
            painted: SIZE::default(),
            visible: false,
        })
    }

    fn hide(&mut self) {
        if self.visible {
            // SAFETY: this thread's own window. The result is the previous state, not an error.
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.visible = false;
        }
    }

    fn paint(&mut self, shape: &Shape, ghosts: &[Ghost]) -> Result<()> {
        let corner = |g: &Ghost| {
            (
                g.x.round() as i32 + shape.offset.0,
                g.y.round() as i32 + shape.offset.1,
            )
        };
        let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for (x, y) in ghosts.iter().map(corner) {
            (left, top) = (left.min(x), top.min(y));
            (right, bottom) = (right.max(x + shape.w), bottom.max(y + shape.h));
        }
        let need = SIZE {
            cx: right - left,
            cy: bottom - top,
        };
        let have = self.canvas.as_ref().map_or((0, 0), |c| (c.w, c.h));
        let grown = need.cx > have.0 || need.cy > have.1;
        if grown {
            let step = |n: i32| (n + CANVAS_STEP - 1) / CANVAS_STEP * CANVAS_STEP;
            self.canvas = Some(Dib::new(
                step(need.cx.max(have.0)),
                step(need.cy.max(have.1)),
            )?);
            self.painted = SIZE::default();
        }
        let Some(canvas) = self.canvas.as_mut() else {
            return Ok(());
        };
        let (width, size) = (
            canvas.w,
            SIZE {
                cx: canvas.w,
                cy: canvas.h,
            },
        );
        let pixels = canvas.pixels();
        for row in pixels
            .chunks_exact_mut(width as usize)
            .take(self.painted.cy as usize)
        {
            row[..self.painted.cx as usize].fill(0);
        }
        for ghost in ghosts {
            let (x, y) = corner(ghost);
            blend(pixels, width, shape, x - left, y - top, ghost.alpha);
        }

        let dirty = RECT {
            left: 0,
            top: 0,
            right: need.cx.max(self.painted.cx),
            bottom: need.cy.max(self.painted.cy),
        };
        let (at, from) = (POINT { x: left, y: top }, POINT::default());
        let mix = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: HDC::default(),
            pptDst: &at,
            psize: &size,
            hdcSrc: canvas.dc,
            pptSrc: &from,
            crKey: COLORREF(0),
            pblend: &mix,
            dwFlags: ULW_ALPHA,
            // A new canvas is sent whole, later frames only where something changed.
            prcDirty: if grown { std::ptr::null() } else { &dirty },
        };
        // SAFETY: every pointer in `info` is to a local that lives through the call.
        unsafe { UpdateLayeredWindowIndirect(self.hwnd, &info).ok()? };
        self.painted = need;
        if !self.visible {
            // Raised each time it appears: other topmost windows may have come since.
            // SAFETY: this thread's own window.
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING | SWP_SHOWWINDOW,
                )?;
            }
            self.visible = true;
        }
        Ok(())
    }
}

// ── The thread ──────────────────────────────────────────────────────────────

/// Asks for a `WM_INPUT` on the next movement of the mouse, or stops asking.
fn listen(hwnd: HWND, on: bool) -> Result<()> {
    let device = RAWINPUTDEVICE {
        // Generic desktop page, mouse.
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if on { hwnd } else { HWND::default() },
    };
    // SAFETY: one valid device and the size of its structure.
    unsafe { RegisterRawInputDevices(&[device], std::mem::size_of::<RAWINPUTDEVICE>() as u32) }
}

/// Handles the waiting messages; `false` when the thread has to end.
fn pump() -> bool {
    let mut msg = MSG::default();
    // SAFETY: the standard loop of a thread that owns a window.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                return false;
            }
            DispatchMessageW(&msg);
        }
    }
    true
}

/// Wakes the thread when another window comes to the front.
struct ForegroundHook(HWINEVENTHOOK);

impl ForegroundHook {
    fn new() -> Self {
        // SAFETY: the callback uses no state; its thread pumps messages and removes the hook.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_invalid() {
            warn("no foreground hook: no blur over programs of the administrator");
        }
        Self(hook)
    }
}

impl Drop for ForegroundHook {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: installed by this thread and removed once.
            let _ = unsafe { UnhookWinEvent(self.0) };
        }
    }
}

unsafe extern "system" fn foreground_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    // Runs inside `GetMessageW`, which does not return for it: the message wakes the loop.
    let _ = std::panic::catch_unwind(|| {
        if let Err(e) = PostThreadMessageW(
            GetCurrentThreadId(),
            WM_APP_FOREGROUND,
            WPARAM(0),
            LPARAM(0),
        ) {
            warn(&format!("foreground message: {e}"));
        }
    });
}

/// Runs the timer only while a program of the administrator is in front.
fn sync_admin_poll(hwnd: HWND, polling: &mut bool) {
    // SAFETY: reads the window in front; the timer belongs to this thread's own window.
    unsafe {
        let wanted = is_foreground_elevated_other_process(GetForegroundWindow());
        if wanted && !*polling {
            *polling = SetTimer(hwnd, 1, ADMIN_POLL_MS, None) != 0;
            if !*polling {
                warn("no timer: no blur over programs of the administrator");
            }
        } else if !wanted && *polling {
            let _ = KillTimer(hwnd, 1);
            *polling = false;
        }
    }
}

fn pointer_position() -> Option<(i32, i32)> {
    let mut at = POINT::default();
    // SAFETY: `at` is a valid out pointer. It fails on the secure desktop.
    unsafe { GetCursorPos(&mut at) }.ok().map(|()| (at.x, at.y))
}

fn run() -> Result<()> {
    let mut overlay = Overlay::new()?;
    let _hook = ForegroundHook::new();
    listen(overlay.hwnd, true)?;
    let mut polling = false;
    sync_admin_poll(overlay.hwnd, &mut polling);
    let mut seen_at = pointer_position();
    let mut msg = MSG::default();
    loop {
        // SAFETY: `msg` is a valid buffer; the wait uses no CPU.
        if unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 <= 0 {
            break;
        }
        // SAFETY: a message this thread just received. `WM_INPUT` needs this to be freed.
        unsafe { DispatchMessageW(&msg) };
        match msg.message {
            WM_INPUT => {}
            WM_TIMER => {
                let at = pointer_position();
                if at == seen_at {
                    continue;
                }
            }
            WM_APP_FOREGROUND => {
                sync_admin_poll(overlay.hwnd, &mut polling);
                continue;
            }
            _ => continue,
        }
        listen(overlay.hwnd, false)?;
        let go_on = follow_pointer(&mut overlay);
        overlay.hide();
        overlay.canvas = None;
        if !go_on {
            return Ok(());
        }
        listen(overlay.hwnd, true)?;
        // The frames took the messages that came meanwhile.
        sync_admin_poll(overlay.hwnd, &mut polling);
        seen_at = pointer_position();
    }
    listen(overlay.hwnd, false)
}

/// Leaves the pointer alone for a while; `false` when the thread has to end. Raw input stays off
/// meanwhile, so a moving mouse costs two checks a second.
fn rest(overlay: &mut Overlay) -> bool {
    overlay.hide();
    // SAFETY: waits for the time or for a message, no handles.
    unsafe {
        MsgWaitForMultipleObjects(None, false, GAME_CHECK.as_millis() as u32, QS_POSTMESSAGE)
    };
    pump()
}

/// Draws one frame per refresh until the mouse rests; `false` when the thread has to end.
fn follow_pointer(overlay: &mut Overlay) -> bool {
    // A laptop GPU on battery shows the frames too late, and the trail comes off the pointer.
    if glass_gfx::runs_on_battery() {
        return rest(overlay);
    }
    let set = *SETTINGS.lock().unwrap_or_else(|e| e.into_inner());
    let mut samples: VecDeque<Sample> = VecDeque::new();
    let mut copies = Vec::with_capacity(MAX_COPIES);
    let mut shape: Option<Shape> = None;
    let mut monitor: Option<MonitorBounds> = None;
    let mut last_move = Instant::now();
    let mut game_checked: Option<Instant> = None;
    loop {
        if !pump() {
            return false;
        }
        let mut info = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` has its size set. It fails on the secure desktop: nothing to draw there.
        let shown = unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags == CURSOR_SHOWING;
        let now = Instant::now();
        let at = info.ptScreenPos;
        let mon = match monitor {
            Some(m) if contains(&m.rect, at) => m,
            _ => {
                game_checked = None;
                *monitor.insert(monitor_from_point(at))
            }
        };
        if !set.in_fullscreen && game_checked.is_none_or(|t| now - t >= GAME_CHECK) {
            game_checked = Some(now);
            if is_monitor_in_fullscreen_game(mon.rect) {
                return rest(overlay);
            }
        }

        let scale = mon.dpi / 96.0;
        let (x, y) = (at.x as f32, at.y as f32);
        if shown {
            if let Some(prev) = samples.back().copied() {
                let step = (x - prev.x).hypot(y - prev.y);
                if step > 0.0 {
                    last_move = now;
                }
                let seconds = (now - prev.at).as_secs_f32();
                if step > JUMP_DIP_PER_S * scale * seconds {
                    samples.clear();
                }
            }
            samples.push_back(Sample { at: now, x, y });
            while samples.get(1).is_some_and(|s| now - s.at >= set.length) {
                samples.pop_front();
            }
        } else {
            samples.clear();
        }

        // The size only shares out the strength, so the first frame may guess it.
        let shape_px = shape.as_ref().map_or(16.0 * scale, |s| s.w.min(s.h) as f32);
        ghosts(&samples, now, set, scale, shape_px, &mut copies);
        if copies.is_empty() {
            overlay.hide();
            if now - last_move >= REST {
                return true;
            }
        } else {
            let dpi = mon.dpi as u32;
            if !shape
                .as_ref()
                .is_some_and(|s| s.cursor == info.hCursor && s.dpi == dpi)
            {
                // A program may destroy its pointer at any moment, so a failure is only skipped.
                shape = Shape::capture(info.hCursor, dpi).ok();
            }
            match shape.as_ref().filter(|s| !s.pixels.is_empty()) {
                Some(shape) => {
                    if let Err(e) = overlay.paint(shape, &copies) {
                        warn(&format!("paint: {e}"));
                        overlay.hide();
                        return true;
                    }
                }
                None => overlay.hide(),
            }
        }
        wait_for_vblank_or_fallback();
    }
}

fn contains(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn set(min_cm_per_s: f32) -> Settings {
        Settings {
            length: 40 * MS,
            strength: 0.5,
            min_cm_per_s,
            in_fullscreen: false,
        }
    }

    /// A sample every 4 ms, `step` pixels apart, the last one at the returned time.
    fn straight(step: f32) -> (VecDeque<Sample>, Instant) {
        let start = Instant::now() + Duration::from_secs(1);
        let samples = (0..20u32)
            .map(|i| Sample {
                at: start + i * 4 * MS,
                x: i as f32 * step,
                y: 0.0,
            })
            .collect();
        (samples, start + 19 * 4 * MS)
    }

    #[test]
    fn blur_lies_behind_the_pointer_and_fades_away_from_it() {
        let (samples, now) = straight(20.0);
        let mut out = Vec::new();
        ghosts(&samples, now, set(20.0), 1.0, 16.0, &mut out);
        assert!(out.len() > 2 && out.len() <= MAX_COPIES);
        let head = samples.back().unwrap().x;
        assert!(out.iter().all(|g| g.x < head && g.x >= head - 200.1));
        assert!(out
            .windows(2)
            .all(|p| p[0].x < p[1].x && p[0].alpha <= p[1].alpha));
    }

    #[test]
    fn slow_and_resting_mouse_has_no_blur() {
        let mut out = Vec::new();
        let (slow, now) = straight(0.5);
        ghosts(&slow, now, set(20.0), 1.0, 16.0, &mut out);
        assert!(out.is_empty());
        let (mut rested, now) = straight(20.0);
        let last = *rested.back().unwrap();
        rested.push_back(Sample {
            at: now + 50 * MS,
            ..last
        });
        ghosts(&rested, now + 50 * MS, set(0.0), 1.0, 16.0, &mut out);
        assert!(out.is_empty(), "the blur ends with its length");
        ghosts(&VecDeque::new(), now, set(0.0), 1.0, 16.0, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn a_wild_flick_stays_within_the_limits() {
        let (samples, now) = straight(400.0);
        let mut out = Vec::new();
        ghosts(&samples, now, set(0.0), 1.0, 16.0, &mut out);
        assert_eq!(out.len(), MAX_COPIES);
        let head = samples.back().unwrap().x;
        assert!(out.iter().all(|g| head - g.x <= MAX_REACH_DIP + 1.0));
    }

    #[test]
    fn the_curve_does_not_run_past_a_sudden_stop() {
        let t = Instant::now();
        let samples: VecDeque<_> = [0.0, 100.0, 200.0, 200.0]
            .iter()
            .zip(0u32..)
            .map(|(x, i)| Sample {
                at: t + i * 10 * MS,
                x: *x,
                y: 0.0,
            })
            .collect();
        for i in 0..=30u32 {
            let (x, _) = position_at(&samples, t + i * MS).unwrap();
            assert!((0.0..=200.0).contains(&x), "{x}");
        }
    }

    #[test]
    fn pixels_keep_their_alpha_and_never_overflow() {
        assert_eq!(fade(0xffff_ffff, 255), 0xffff_ffff);
        assert_eq!(fade(0xffff_ffff, 0), 0);
        assert_eq!(fade(0x8040_2010, 255), 0x8040_2010);
        for a in 0..=255 {
            let s = fade(0xffff_ffff, a);
            assert_eq!(s, a * 0x0101_0101);
            assert!(s.checked_add(fade(0xffff_ffff, 255 - a)).is_some());
        }
        assert_eq!(pixel_from_backdrops(0, 0x00ff_ffff), 0, "empty");
        assert_eq!(pixel_from_backdrops(0x0010_2030, 0x0010_2030), 0xff10_2030);
        assert_eq!(
            pixel_from_backdrops(0x00ff_ffff, 0),
            0xff80_8080,
            "inverted"
        );
    }

    #[test]
    fn trim_keeps_only_the_picture() {
        let p = 0xff00_0001;
        let full = [0, 0, 0, 0, 0, p, p, 0, 0, 0, p, 0];
        assert_eq!(trim(&full, 4), (1, 1, 2, 2, vec![p, p, 0, p]));
        assert_eq!(trim(&[0; 4], 2).4, Vec::<u32>::new());
    }

    #[test]
    fn the_system_arrow_can_be_captured_at_every_scale() {
        use windows::Win32::UI::WindowsAndMessaging::{LoadCursorW, IDC_ARROW, IDC_IBEAM};
        for id in [IDC_ARROW, IDC_IBEAM] {
            // SAFETY: shared system cursors, never freed.
            let cursor = unsafe { LoadCursorW(None, id) }.unwrap();
            for dpi in [96, 144, 192] {
                let shape = Shape::capture(cursor, dpi).unwrap();
                assert!(shape.w > 0 && shape.h > 4);
                assert_eq!(shape.pixels.len(), (shape.w * shape.h) as usize);
            }
        }
    }
}
