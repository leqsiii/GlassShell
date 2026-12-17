use crate::toast::show_hud_toast;
use glass_core::UiLang;
use glass_win_shell::{enumerate_app_windows, LocalDateTime};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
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
    GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId,
    IsIconic, IsZoomed, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_RESTORE, WS_EX_TOPMOST,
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
        if SetWindowPos(fg, target, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE).is_ok() {
            show_hud_toast(
                if is_top {
                    lang.t("pt.aot_unpinned")
                } else {
                    lang.t("pt.aot_pinned")
                },
                dark_mode,
            );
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
    unsafe {
        let mut buf = [0u16; 128];
        let n = GetClassNameW(hwnd, &mut buf);
        if n <= 0 {
            return false;
        }
        let cls = String::from_utf16_lossy(&buf[..n as usize]);
        matches!(
            cls.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
                | "ApplicationManager_ImmersiveShellWindow"
                | "ForegroundStaging"
        )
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
        show_hud_toast(lang.t("pt.hopper_single"), dark_mode);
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
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        glass_gfx::force_foreground_window(hwnd);
    }
    let short: String = next.title.chars().take(28).collect();
    show_hud_toast(&format!("Window Hopper: {short}"), dark_mode);
}

/// 4. Plain Text Paste (`Win + Ctrl + Alt + V`): strips all rich formatting from clipboard and pastes plain text.
pub fn paste_plain_text(dark_mode: bool, lang: UiLang) {
    let Some(plain) = read_text_from_clipboard() else {
        show_hud_toast(lang.t("pt.plain_paste_empty"), dark_mode);
        return;
    };
    if plain.is_empty() {
        show_hud_toast(lang.t("pt.plain_paste_empty"), dark_mode);
        return;
    }
    if !copy_text_to_clipboard(&plain) {
        return;
    }
    show_hud_toast(lang.t("pt.plain_paste_done"), dark_mode);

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

/// 5. FancyZones / Quick Window Snap zones (respecting TopBar WorkArea).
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

pub fn snap_active_window(zone: SnapZone, dark_mode: bool, lang: UiLang) {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || is_shell_system_class(fg) {
            return;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == std::process::id() {
            return;
        }

        let wa = glass_gfx::monitor_from_window(fg).work_rect;

        if IsIconic(fg).as_bool() || IsZoomed(fg).as_bool() {
            let _ = ShowWindow(fg, SW_RESTORE);
        }
        let target = zone.compute_rect((wa.left, wa.top, wa.right, wa.bottom));

        let mut wr = RECT::default();
        let mut er = RECT::default();
        let (x, y, w, h) = if GetWindowRect(fg, &mut wr).is_ok()
            && DwmGetWindowAttribute(
                fg,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut er as *mut _ as *mut _,
                std::mem::size_of::<RECT>() as u32,
            )
            .is_ok()
        {
            compensate_dwm_frame_rect(
                target,
                (wr.left, wr.top, wr.right, wr.bottom),
                (er.left, er.top, er.right, er.bottom),
            )
        } else {
            target
        };

        if SetWindowPos(
            fg,
            HWND::default(),
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_SHOWWINDOW,
        )
        .is_ok()
        {
            show_hud_toast(zone.label(lang), dark_mode);
        }
    }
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
}
