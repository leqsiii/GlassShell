use crate::toast::{
    current_routing_snapshot, emit_system_status, StatusEventKind, StatusNoticePayload,
};
use glass_core::UiLang;
use glass_win_shell::{
    enumerate_app_windows, find_windows_on_all_desktops, is_hwnd_eligible_for_placement,
    is_shell_system_window_class, place_visible_window_verified, query_visible_window_rect,
    LocalDateTime,
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, SetWindowPos, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_TOPMOST,
};

const CF_UNICODETEXT_ID: u32 = 13;

/// Decodes a UTF-16 byte buffer strictly bounded by `bytes.len()` (e.g. from `GlobalSize`),
/// stopping at the first NUL code unit and ignoring any trailing odd byte.
pub fn decode_bounded_utf16_bytes(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity((bytes.len() / 2).min(4096));
    for pair in bytes.as_chunks::<2>().0 {
        let ch = u16::from_ne_bytes([pair[0], pair[1]]);
        if ch == 0 {
            break;
        }
        units.push(ch);
    }
    String::from_utf16_lossy(&units)
}

/// Copies a UTF-16 plain text string cleanly to the Windows Clipboard.
pub fn copy_text_to_clipboard(text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let byte_len = wide.len() * 2;
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) {
            let ptr = GlobalLock(hmem);
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, byte_len);
                let _ = GlobalUnlock(hmem);
                let set_ok = SetClipboardData(CF_UNICODETEXT_ID, HANDLE(hmem.0)).is_ok();
                if !set_ok {
                    let _ = GlobalFree(hmem);
                }
                set_ok
            } else {
                let _ = GlobalFree(hmem);
                false
            }
        } else {
            false
        };
        let _ = CloseClipboard();
        ok
    }
}

/// Reads plain UTF-16 text from the Windows Clipboard (bounded strictly by `GlobalSize`).
pub fn read_text_from_clipboard() -> Option<String> {
    unsafe {
        OpenClipboard(HWND::default()).ok()?;
        let result = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT_ID).ok()?;
            let hglobal = HGLOBAL(handle.0);
            let byte_size = GlobalSize(hglobal);
            if byte_size < 2 {
                return None;
            }
            let bounded_bytes = byte_size.min(2_000_000);
            let ptr = GlobalLock(hglobal) as *const u8;
            if ptr.is_null() {
                return None;
            }
            // SAFETY: `GlobalLock` succeeded and `bounded_bytes <= GlobalSize(hglobal)`.
            let raw = std::slice::from_raw_parts(ptr, bounded_bytes);
            let s = decode_bounded_utf16_bytes(raw);
            let _ = GlobalUnlock(hglobal);
            Some(s)
        })();
        let _ = CloseClipboard();
        result
    }
}

/// 1. Always On Top (`Win + Ctrl + T`): pins/unpins the currently active window above all others.
pub fn toggle_always_on_top(dark_mode: bool, lang: UiLang) {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == std::process::id() {
            return;
        }

        let ex = GetWindowLongPtrW(fg, GWL_EXSTYLE) as u32;
        let is_top = (ex & WS_EX_TOPMOST.0) != 0;
        let target = if is_top { HWND_NOTOPMOST } else { HWND_TOPMOST };
        if SetWindowPos(
            fg,
            target,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        )
        .is_ok()
        {
            let (_, _, _, rtl, _, mut theme) = current_routing_snapshot();
            theme.dark_mode = dark_mode;
            let _ = emit_system_status(StatusNoticePayload {
                kind: StatusEventKind::WindowAction,
                title: if is_top {
                    lang.t("pt.aot_unpinned")
                } else {
                    lang.t("pt.aot_pinned")
                },
                subtitle: "",
                dwell_ms: 1_900,
                theme: &theme,
                rtl,
                suppressed: false,
            });
        }
    }
}

/// Returns `true` while GlassShell's Keep Awake execution state is active.
pub fn is_awake_enabled() -> bool {
    glass_win_shell::is_awake_enabled()
}

/// 2. Awake: prevents system sleep and monitor turn-off with 0% CPU via `SetThreadExecutionState`.
pub fn set_awake_enabled(enabled: bool) {
    glass_win_shell::set_awake_enabled(enabled);
}

pub(crate) fn is_shell_system_class(hwnd: HWND) -> bool {
    // SAFETY: Stack-allocated UTF-16 buffer passed to `GetClassNameW`.
    unsafe {
        let mut buf = [0u16; 128];
        let n = GetClassNameW(hwnd, &mut buf);
        if n <= 0 {
            return false;
        }
        let cls = String::from_utf16_lossy(&buf[..n as usize]);
        is_shell_system_window_class(&cls)
    }
}

/// Deterministic cyclic selection across sorted window handles so repeated `Alt+\`` presses
/// cycle through ALL open windows (`A -> B -> C -> A`) rather than ping-ponging in Z-order.
pub(crate) fn select_next_window_hwnd(sorted_hwnds: &[isize], active_hwnd: isize) -> Option<isize> {
    if sorted_hwnds.len() <= 1 {
        return None;
    }
    let cur_idx = sorted_hwnds
        .iter()
        .position(|&h| h == active_hwnd)
        .unwrap_or(0);
    Some(sorted_hwnds[(cur_idx + 1) % sorted_hwnds.len()])
}

/// Compensates a target visible rect `(x, y, w, h)` for invisible Windows 10/11 DWM resize borders
/// (`win_rect` vs `ext_rect` from `DWMWA_EXTENDED_FRAME_BOUNDS`) so snapped windows sit flush.
#[cfg(test)]
pub(crate) fn compensate_dwm_frame_rect(
    target: (i32, i32, i32, i32),
    win_rect: (i32, i32, i32, i32),
    ext_rect: (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    let pad_l = (ext_rect.0 - win_rect.0).clamp(0, 24);
    let pad_t = (ext_rect.1 - win_rect.1).clamp(0, 24);
    let pad_r = (win_rect.2 - ext_rect.2).clamp(0, 24);
    let pad_b = (win_rect.3 - ext_rect.3).clamp(0, 24);
    (
        target.0 - pad_l,
        target.1 - pad_t,
        target.2 + pad_l + pad_r,
        target.3 + pad_t + pad_b,
    )
}

/// 3. Window Hopper (`Alt + \``): cycles through open windows belonging ONLY to the active app (macOS style).
pub fn cycle_same_app_windows(dark_mode: bool, lang: UiLang) {
    let wins = enumerate_app_windows();
    let fg_raw = unsafe { GetForegroundWindow().0 as isize };
    let active = wins
        .iter()
        .find(|w| w.is_active)
        .or_else(|| wins.iter().find(|w| w.hwnd == fg_raw));
    let Some(active) = active else {
        return;
    };

    let mut same_app: Vec<_> = if !active.exe_path.is_empty() {
        wins.iter()
            .filter(|w| w.exe_path.eq_ignore_ascii_case(&active.exe_path))
            .collect()
    } else if !active.exe_name.is_empty() {
        wins.iter()
            .filter(|w| w.exe_name.eq_ignore_ascii_case(&active.exe_name))
            .collect()
    } else {
        Vec::new()
    };

    if same_app.len() <= 1 {
        let (_, _, _, rtl, _, mut theme) = current_routing_snapshot();
        theme.dark_mode = dark_mode;
        let _ = emit_system_status(StatusNoticePayload {
            kind: StatusEventKind::WindowAction,
            title: lang.t("pt.hopper_single"),
            subtitle: "",
            dwell_ms: 1_900,
            theme: &theme,
            rtl,
            suppressed: false,
        });
        return;
    }

    // Sort deterministically by HWND so 3+ windows cycle cleanly instead of Z-order ping-ponging.
    same_app.sort_by_key(|w| w.hwnd);
    let hwnds: Vec<isize> = same_app.iter().map(|w| w.hwnd).collect();
    let Some(next_hwnd) = select_next_window_hwnd(&hwnds, active.hwnd) else {
        return;
    };
    let Some(next) = same_app.iter().find(|w| w.hwnd == next_hwnd) else {
        return;
    };

    unsafe {
        let hwnd = HWND(next.hwnd as *mut _);
        if IsIconic(hwnd).as_bool() {
            glass_win_shell::window_control::restore_window(hwnd);
        }
        glass_gfx::force_foreground_window(hwnd);
    }
    let short: String = next.title.chars().take(28).collect();
    let (_, _, _, rtl, _, mut theme) = current_routing_snapshot();
    theme.dark_mode = dark_mode;
    let _ = emit_system_status(StatusNoticePayload {
        kind: StatusEventKind::WindowAction,
        title: "Window Hopper",
        subtitle: &short,
        dwell_ms: 1_900,
        theme: &theme,
        rtl,
        suppressed: false,
    });
}

/// 4. Plain Text Paste (`Win + Ctrl + Alt + V`): strips all rich formatting from clipboard and pastes plain text.
pub fn paste_plain_text(dark_mode: bool, lang: UiLang) {
    let (_, _, _, rtl, _, mut theme) = current_routing_snapshot();
    theme.dark_mode = dark_mode;
    let Some(plain) = read_text_from_clipboard() else {
        let _ = emit_system_status(StatusNoticePayload {
            kind: StatusEventKind::Clipboard,
            title: lang.t("pt.plain_paste_empty"),
            subtitle: "",
            dwell_ms: 1_900,
            theme: &theme,
            rtl,
            suppressed: false,
        });
        return;
    };
    if plain.is_empty() {
        let _ = emit_system_status(StatusNoticePayload {
            kind: StatusEventKind::Clipboard,
            title: lang.t("pt.plain_paste_empty"),
            subtitle: "",
            dwell_ms: 1_900,
            theme: &theme,
            rtl,
            suppressed: false,
        });
        return;
    }
    if !copy_text_to_clipboard(&plain) {
        return;
    }
    let _ = emit_system_status(StatusNoticePayload {
        kind: StatusEventKind::Clipboard,
        title: lang.t("pt.plain_paste_done"),
        subtitle: "",
        dwell_ms: 1_900,
        theme: &theme,
        rtl,
        suppressed: false,
    });

    // Wait briefly off the UI thread for the user to release physical Win/Alt/V keys from the
    // Win+Ctrl+Alt+V chord so the target app receives a clean Ctrl+V (never Win+Alt+Ctrl+V).
    static PASTE_IN_FLIGHT: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    if PASTE_IN_FLIGHT.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    if std::thread::Builder::new()
        .name("glass-plain-paste".into())
        .spawn(|| {
            struct PasteGuard;
            impl Drop for PasteGuard {
                fn drop(&mut self) {
                    PASTE_IN_FLIGHT.store(false, std::sync::atomic::Ordering::SeqCst);
                }
            }
            let _guard = PasteGuard;
            let key_up = |vk: VIRTUAL_KEY| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        dwFlags: KEYEVENTF_KEYUP,
                        ..Default::default()
                    },
                },
            };
            let key_down = |vk: VIRTUAL_KEY| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        ..Default::default()
                    },
                },
            };
            let is_down =
                |vk: VIRTUAL_KEY| unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 };

            for _ in 0..30 {
                if !is_down(VK_LWIN)
                    && !is_down(VK_RWIN)
                    && !is_down(VK_LMENU)
                    && !is_down(VK_RMENU)
                    && !is_down(VK_V)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }

            let mask_vk = VIRTUAL_KEY(0xE8);
            let release_inputs = [
                key_down(mask_vk),
                key_up(mask_vk),
                key_up(VK_LWIN),
                key_up(VK_RWIN),
                key_up(VK_LMENU),
                key_up(VK_RMENU),
                key_up(VK_MENU),
                key_up(VK_LSHIFT),
                key_up(VK_RSHIFT),
                key_up(VK_SHIFT),
                key_up(VK_LCONTROL),
                key_up(VK_RCONTROL),
                key_up(VK_CONTROL),
            ];
            let paste_inputs = [
                key_down(VK_CONTROL),
                key_down(VK_V),
                key_up(VK_V),
                key_up(VK_CONTROL),
            ];
            unsafe {
                let _ = SendInput(&release_inputs, std::mem::size_of::<INPUT>() as i32);
                std::thread::sleep(std::time::Duration::from_millis(20));
                let _ = SendInput(&paste_inputs, std::mem::size_of::<INPUT>() as i32);
            }
        })
        .is_err()
    {
        PASTE_IN_FLIGHT.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// 5. Window Snap Zones (respecting TopBar WorkArea).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapZone {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    CenterFocus,
    LeftThird,
    CenterThird,
    RightThird,
}

impl SnapZone {
    pub fn compute_rect(self, work: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
        let (wl, wt, wr, wb) = work;
        let ww = (wr - wl).max(100);
        let wh = (wb - wt).max(100);
        let gap = 6;
        match self {
            Self::LeftHalf => (wl + gap, wt + gap, ww / 2 - gap * 2, wh - gap * 2),
            Self::RightHalf => (wl + ww / 2 + gap, wt + gap, ww / 2 - gap * 2, wh - gap * 2),
            Self::TopHalf => (wl + gap, wt + gap, ww - gap * 2, wh / 2 - gap * 2),
            Self::BottomHalf => (wl + gap, wt + wh / 2 + gap, ww - gap * 2, wh / 2 - gap * 2),
            Self::CenterFocus => {
                let cw = (ww as f32 * 0.72).round() as i32;
                let ch = (wh as f32 * 0.84).round() as i32;
                (wl + (ww - cw) / 2, wt + (wh - ch) / 2, cw, ch)
            }
            Self::LeftThird => (wl + gap, wt + gap, ww / 3 - gap * 2, wh - gap * 2),
            Self::CenterThird => (wl + ww / 3 + gap, wt + gap, ww / 3 - gap * 2, wh - gap * 2),
            Self::RightThird => (
                wl + (ww * 2) / 3 + gap,
                wt + gap,
                ww / 3 - gap * 2,
                wh - gap * 2,
            ),
        }
    }

    pub fn label(self, lang: UiLang) -> &'static str {
        match self {
            Self::LeftHalf => lang.t("pt.zone_left_half"),
            Self::RightHalf => lang.t("pt.zone_right_half"),
            Self::TopHalf => lang.t("pt.zone_top_half"),
            Self::BottomHalf => lang.t("pt.zone_bottom_half"),
            Self::CenterFocus => lang.t("pt.zone_center"),
            Self::LeftThird => lang.t("pt.zone_left_third"),
            Self::CenterThird => lang.t("pt.zone_center_third"),
            Self::RightThird => lang.t("pt.zone_right_third"),
        }
    }
}

static SNAP_GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn snap_active_window(zone: SnapZone, dark_mode: bool, lang: UiLang) {
    // SAFETY: Read-only Win32 queries on the current foreground window on the UI thread;
    // actual cross-process probe + SetWindowPos + confirmation runs on a worker thread.
    let (fg_raw, target) = unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || is_shell_system_class(fg) || !is_hwnd_eligible_for_placement(fg, true)
        {
            return;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return;
        }
        let wa = glass_gfx::monitor_from_window(fg).work_rect;
        let target = zone.compute_rect((wa.left, wa.top, wa.right, wa.bottom));
        (fg.0 as isize, target)
    };

    glass_win_shell::trigger_haptic(glass_win_shell::HapticCue::Snap);
    let (_, _, _, rtl, _, mut theme) = current_routing_snapshot();
    theme.dark_mode = dark_mode;
    let _ = emit_system_status(StatusNoticePayload {
        kind: StatusEventKind::WindowAction,
        title: zone.label(lang),
        subtitle: "",
        dwell_ms: 1_750,
        theme: &theme,
        rtl,
        suppressed: false,
    });
    let my_gen = SNAP_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let _ = std::thread::Builder::new()
        .name("glass-snap-window".into())
        .spawn(move || {
            let _ = place_visible_window_verified(fg_raw, target, || {
                SNAP_GENERATION.load(Ordering::Acquire) != my_gen
            });
        });
}

/// 7. Center Window: keeps natural size and centers inside the monitor work area.
pub fn compute_centered_window_rect(
    win_rect: (i32, i32, i32, i32),
    work_rect: (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    let (wl, wt, wr, wb) = work_rect;
    let ww = (wr - wl).max(100);
    let wh = (wb - wt).max(100);
    let raw_w = (win_rect.2 - win_rect.0).max(120);
    let raw_h = (win_rect.3 - win_rect.1).max(80);
    let w = raw_w.clamp(120.min(ww), ww);
    let h = raw_h.clamp(80.min(wh), wh);
    let x = wl + (ww - w) / 2;
    let y = wt + (wh - h) / 2;
    (x, y, w, h)
}

fn is_already_centered(
    win_rect: (i32, i32, i32, i32),
    target: (i32, i32, i32, i32),
    tol: i32,
) -> bool {
    let w = win_rect.2 - win_rect.0;
    let h = win_rect.3 - win_rect.1;
    (win_rect.0 - target.0).abs() <= tol
        && (win_rect.1 - target.1).abs() <= tol
        && (w - target.2).abs() <= tol
        && (h - target.3).abs() <= tol
}

fn should_skip_auto_center_size(win_w: i32, win_h: i32, mon_w: i32, mon_h: i32) -> bool {
    if win_w < 240 || win_h < 160 {
        return true;
    }
    win_w >= mon_w - 16 && win_h >= mon_h - 16
}

const MAX_SEEN_CENTERED: usize = 512;
static CENTER_WINDOW_ENABLED: AtomicBool = AtomicBool::new(false);
static CENTER_GENERATION: AtomicU64 = AtomicU64::new(0);
static SEEN_CENTERED: OnceLock<Mutex<VecDeque<(isize, u32)>>> = OnceLock::new();

fn seen_centered() -> &'static Mutex<VecDeque<(isize, u32)>> {
    SEEN_CENTERED.get_or_init(|| Mutex::new(VecDeque::new()))
}

pub fn is_center_window_enabled() -> bool {
    CENTER_WINDOW_ENABLED.load(Ordering::Relaxed)
}

pub fn set_center_window_enabled(enabled: bool) {
    let was = CENTER_WINDOW_ENABLED.swap(enabled, Ordering::AcqRel);
    if !enabled {
        if let Ok(mut q) = seen_centered().lock() {
            q.clear();
        }
        return;
    }
    if !was {
        // Seed currently open windows so turning Center Window on does not jump existing layout.
        // Those of other virtual desktops too: a switch to them looks like a new window.
        let existing = find_windows_on_all_desktops();
        let mut seeded = Vec::with_capacity(existing.len());
        for win in existing {
            let mut pid = 0u32;
            // SAFETY: Read-only Win32 query writing to a stack-allocated `u32`.
            unsafe {
                GetWindowThreadProcessId(HWND(win.hwnd as *mut _), Some(&mut pid));
            }
            if pid != 0 {
                seeded.push((win.hwnd, pid));
            }
        }
        if let Ok(mut q) = seen_centered().lock() {
            q.clear();
            for item in seeded {
                if q.len() >= MAX_SEEN_CENTERED {
                    q.pop_front();
                }
                q.push_back(item);
            }
        }
    }
}

pub fn forget_centered_window(hwnd_val: isize) {
    if hwnd_val == 0 {
        return;
    }
    if let Ok(mut q) = seen_centered().lock() {
        q.retain(|&(h, _)| h != hwnd_val);
    }
}

/// Centers the active foreground window inside its monitor's work area while preserving its size.
pub fn center_active_window(dark_mode: bool, lang: UiLang) {
    // SAFETY: Read-only Win32 queries on the foreground window; cross-process placement runs
    // asynchronously on a worker thread.
    let (fg_raw, target, vis_rect) = unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || is_shell_system_class(fg) || !is_hwnd_eligible_for_placement(fg, true)
        {
            return;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return;
        }
        let Some(vis_rect) = query_visible_window_rect(fg, true) else {
            return;
        };
        let wa = glass_gfx::monitor_from_window(fg).work_rect;
        let target = compute_centered_window_rect(vis_rect, (wa.left, wa.top, wa.right, wa.bottom));
        (fg.0 as isize, target, vis_rect)
    };

    glass_win_shell::trigger_haptic(glass_win_shell::HapticCue::Snap);
    let (_, _, _, rtl, _, mut theme) = current_routing_snapshot();
    theme.dark_mode = dark_mode;
    let _ = emit_system_status(StatusNoticePayload {
        kind: StatusEventKind::WindowAction,
        title: lang.t("pt.window_centered"),
        subtitle: "",
        dwell_ms: 1_750,
        theme: &theme,
        rtl,
        suppressed: false,
    });
    if is_already_centered(vis_rect, target, 1) {
        return;
    }
    let my_gen = CENTER_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let _ = std::thread::Builder::new()
        .name("glass-center-window".into())
        .spawn(move || {
            let _ = place_visible_window_verified(fg_raw, target, || {
                CENTER_GENERATION.load(Ordering::Acquire) != my_gen
            });
        });
}

/// Auto-centers a newly shown top-level application window once (never fights user drags).
pub fn maybe_auto_center_window(hwnd: HWND) {
    if !is_center_window_enabled() || hwnd.0.is_null() {
        return;
    }
    let (hwnd_raw, target) = unsafe {
        if !IsWindow(hwnd).as_bool()
            || !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || IsZoomed(hwnd).as_bool()
            || is_shell_system_class(hwnd)
            || !is_hwnd_eligible_for_placement(hwnd, false)
        {
            return;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return;
        }
        let hwnd_raw = hwnd.0 as isize;
        let already_seen = match seen_centered().lock() {
            Ok(mut q) => {
                if q.iter().any(|&(h, p)| h == hwnd_raw && p == pid) {
                    true
                } else {
                    q.retain(|&(h, _)| h != hwnd_raw);
                    if q.len() >= MAX_SEEN_CENTERED {
                        q.pop_front();
                    }
                    q.push_back((hwnd_raw, pid));
                    false
                }
            }
            Err(_) => return,
        };
        if already_seen {
            return;
        }
        let Some(vis_rect) = query_visible_window_rect(hwnd, false) else {
            return;
        };
        let mon = glass_gfx::monitor_from_window(hwnd);
        let mon_w = (mon.rect.right - mon.rect.left).max(100);
        let mon_h = (mon.rect.bottom - mon.rect.top).max(100);
        let win_w = vis_rect.2 - vis_rect.0;
        let win_h = vis_rect.3 - vis_rect.1;
        if should_skip_auto_center_size(win_w, win_h, mon_w, mon_h) {
            return;
        }
        let wa = mon.work_rect;
        let target = compute_centered_window_rect(vis_rect, (wa.left, wa.top, wa.right, wa.bottom));
        if is_already_centered(vis_rect, target, 2) {
            return;
        }
        (hwnd_raw, target)
    };

    let _ = std::thread::Builder::new()
        .name("glass-auto-center".into())
        .spawn(move || {
            let _ = place_visible_window_verified(hwnd_raw, target, || !is_center_window_enabled());
        });
}

/// 6. Light Switch: returns desired `dark_mode` (`true` = dark, `false` = light) for a given hour.
pub fn light_switch_should_be_dark(hour: u8, day_start: u8, night_start: u8) -> bool {
    let d = day_start % 24;
    let n = night_start % 24;
    if d < n {
        hour < d || hour >= n
    } else {
        hour >= n && hour < d
    }
}

pub fn light_switch_current_dark(day_start: u8, night_start: u8) -> bool {
    let now = LocalDateTime::now();
    light_switch_should_be_dark(now.hour as u8, day_start, night_start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_switch_schedule_handles_day_and_night() {
        assert!(!light_switch_should_be_dark(12, 7, 19));
        assert!(!light_switch_should_be_dark(7, 7, 19));
        assert!(light_switch_should_be_dark(19, 7, 19));
        assert!(light_switch_should_be_dark(3, 7, 19));
    }

    #[test]
    fn fancy_zones_stay_within_work_area() {
        let work = (0, 28, 2560, 1440);
        for z in [
            SnapZone::LeftHalf,
            SnapZone::RightHalf,
            SnapZone::TopHalf,
            SnapZone::BottomHalf,
            SnapZone::CenterFocus,
            SnapZone::LeftThird,
            SnapZone::CenterThird,
            SnapZone::RightThird,
        ] {
            let (x, y, w, h) = z.compute_rect(work);
            assert!(x >= work.0 && y >= work.1);
            assert!(x + w <= work.2 && y + h <= work.3);
            assert!(w > 400 && h > 400);
        }
    }

    #[test]
    fn decode_bounded_utf16_bytes_respects_size_limit_without_nul() {
        // NUL-terminated Unicode string with trailing bytes after NUL
        let mut with_nul = Vec::new();
        for ch in "Привет 👋".encode_utf16().chain(std::iter::once(0u16)) {
            with_nul.extend_from_slice(&ch.to_ne_bytes());
        }
        with_nul.extend_from_slice(&[0x58, 0x00, 0x59, 0x00]);
        assert_eq!(decode_bounded_utf16_bytes(&with_nul), "Привет 👋");

        // Non-NUL-terminated buffer with odd trailing byte (must stop cleanly at slice end)
        let mut no_nul = Vec::new();
        for ch in "Clip".encode_utf16() {
            no_nul.extend_from_slice(&ch.to_ne_bytes());
        }
        no_nul.push(0xFF);
        assert_eq!(decode_bounded_utf16_bytes(&no_nul), "Clip");

        assert_eq!(decode_bounded_utf16_bytes(&[]), "");
        assert_eq!(decode_bounded_utf16_bytes(&[0x41]), "");
    }

    #[test]
    fn window_hopper_cycles_deterministically_through_all_three_windows() {
        let sorted = [100isize, 200, 300];
        assert_eq!(select_next_window_hwnd(&sorted, 100), Some(200));
        assert_eq!(select_next_window_hwnd(&sorted, 200), Some(300));
        assert_eq!(select_next_window_hwnd(&sorted, 300), Some(100));
        assert_eq!(select_next_window_hwnd(&[100], 100), None);
    }

    #[test]
    fn dwm_frame_compensation_removes_invisible_resize_borders() {
        // Typical Win10/11 window has 7px invisible left/right/bottom resize border.
        let win = (93, 100, 907, 707);
        let ext = (100, 100, 900, 700);
        let target = (6, 34, 1268, 1394);
        assert_eq!(
            compensate_dwm_frame_rect(target, win, ext),
            (-1, 34, 1282, 1401)
        );
    }

    #[test]
    fn center_window_preserves_size_clamps_oversized_and_supports_negative_monitors() {
        // Standard window preserved & centered on primary monitor with TopBar inset
        let work = (0, 28, 2560, 1440);
        assert_eq!(
            compute_centered_window_rect((40, 60, 1040, 760), work),
            (780, 384, 1000, 700)
        );
        // Oversized window clamped cleanly to work area bounds
        assert_eq!(
            compute_centered_window_rect((0, 0, 3000, 2000), work),
            (0, 28, 2560, 1412)
        );
        // Negative-origin secondary monitor
        let left_mon = (-1920, 0, 0, 1040);
        assert_eq!(
            compute_centered_window_rect((-1800, 100, -1000, 700), left_mon),
            (-1360, 220, 800, 600)
        );
    }

    #[test]
    fn auto_center_size_filter_skips_splashes_and_fullscreen_games() {
        assert!(should_skip_auto_center_size(120, 120, 1920, 1080));
        assert!(should_skip_auto_center_size(400, 100, 1920, 1080));
        assert!(should_skip_auto_center_size(1920, 1080, 1920, 1080));
        assert!(should_skip_auto_center_size(1910, 1070, 1920, 1080));
        assert!(!should_skip_auto_center_size(1000, 700, 1920, 1080));
        assert!(is_already_centered(
            (781, 385, 1781, 1085),
            (780, 384, 1000, 700),
            2
        ));
        assert!(!is_already_centered(
            (100, 100, 1100, 800),
            (780, 384, 1000, 700),
            2
        ));
    }
}
