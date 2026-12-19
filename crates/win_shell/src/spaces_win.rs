//! Win32 capture & restore helpers for the lightweight Spaces app-grid layout manager.

use crate::com_guard::ComApartmentGuard;
use crate::{
    enumerate_app_windows, enumerate_monitors, is_protected_system_process, launch_app,
    MonitorDescriptor,
};
use glass_core::{SpaceProfile, SpaceWindowSlot, MAX_SLOTS_PER_SPACE};
use std::collections::HashSet;
use std::path::{Component, Path};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetWindowRect, IsIconic, IsWindow, IsZoomed, SetWindowPos, ShowWindowAsync,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_RESTORE,
};

static RESTORE_GENERATION: AtomicU64 = AtomicU64::new(0);

fn exe_file_name_lower(exe_path: &str) -> String {
    exe_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

fn is_explorer_exe(exe_path: &str) -> bool {
    exe_file_name_lower(exe_path) == "explorer.exe"
}

fn window_class_name(hwnd: HWND) -> String {
    // SAFETY: Stack-allocated UTF-16 buffer passed to `GetClassNameW`.
    unsafe {
        let mut buf = [0u16; 128];
        let len = GetClassNameW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

fn is_capturable_window(exe_path: &str, hwnd: HWND) -> bool {
    let fname = exe_file_name_lower(exe_path);
    if fname.is_empty() || fname == "applicationframehost.exe" {
        return false;
    }
    if fname == "explorer.exe" {
        // Allow real File Explorer folder windows (`CabinetWClass`) while excluding shell/desktop chrome.
        return window_class_name(hwnd) == "CabinetWClass";
    }
    !is_protected_system_process(exe_path)
}

fn is_safe_launchable_exe(exe_path: &str) -> bool {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() || trimmed.len() > 1024 || trimmed.chars().any(|c| c.is_control()) {
        return false;
    }
    let path = Path::new(trimmed);
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    let fname = exe_file_name_lower(trimmed);
    if !fname.ends_with(".exe") || fname == "applicationframehost.exe" {
        return false;
    }
    if is_protected_system_process(trimmed) && !is_explorer_exe(trimmed) {
        return false;
    }
    path.is_file()
}

/// Returns `(visible_frame_rect, (left_inset, top_inset, right_inset, bottom_inset))`
/// compensating for Windows 10/11 invisible DWM resize-border drop shadows so tiled
/// windows snap flush edge-to-edge without 14px double-shadow gaps.
fn visible_frame_and_insets(hwnd: HWND) -> Option<(RECT, (i32, i32, i32, i32))> {
    // SAFETY: `IsWindow`, `GetWindowRect`, and `DwmGetWindowAttribute` with exact `RECT` size.
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let mut win_rect = RECT::default();
        if GetWindowRect(hwnd, &mut win_rect).is_err() {
            return None;
        }
        let mut ext_rect = RECT::default();
        let dwm_ok = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut ext_rect as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok();
        if dwm_ok && ext_rect.right > ext_rect.left && ext_rect.bottom > ext_rect.top {
            let li = (ext_rect.left - win_rect.left).clamp(0, 40);
            let ti = (ext_rect.top - win_rect.top).clamp(0, 40);
            let ri = (win_rect.right - ext_rect.right).clamp(0, 40);
            let bi = (win_rect.bottom - ext_rect.bottom).clamp(0, 40);
            Some((ext_rect, (li, ti, ri, bi)))
        } else {
            Some((win_rect, (0, 0, 0, 0)))
        }
    }
}

fn pick_monitor_index_for_hwnd(monitors: &[MonitorDescriptor], hwnd: HWND, rect: RECT) -> usize {
    // SAFETY: `MonitorFromWindow` + `GetMonitorInfoW` on stack-initialized `MONITORINFO`.
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if !hmon.is_invalid() {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                if let Some(idx) = monitors.iter().position(|m| {
                    m.rect.left == mi.rcMonitor.left
                        && m.rect.top == mi.rcMonitor.top
                        && m.rect.right == mi.rcMonitor.right
                        && m.rect.bottom == mi.rcMonitor.bottom
                }) {
                    return idx;
                }
            }
        }
    }
    let cx = (rect.left + rect.right) / 2;
    let cy = (rect.top + rect.bottom) / 2;
    monitors
        .iter()
        .position(|m| {
            cx >= m.rect.left && cx < m.rect.right && cy >= m.rect.top && cy < m.rect.bottom
        })
        .unwrap_or(0)
}

fn slot_to_screen_rect(mon: &MonitorDescriptor, slot: &SpaceWindowSlot) -> (i32, i32, i32, i32) {
    let work = mon.work_rect;
    let ww = (work.right - work.left).max(1) as f32;
    let wh = (work.bottom - work.top).max(1) as f32;
    let x = work.left + (slot.x * ww).round() as i32;
    let y = work.top + (slot.y * wh).round() as i32;
    let w = (slot.w * ww).round().max(120.0) as i32;
    let h = (slot.h * wh).round().max(100.0) as i32;
    (x, y, w, h)
}

fn apply_tiled_window_rect(hwnd_val: isize, mon: &MonitorDescriptor, slot: &SpaceWindowSlot) {
    let hwnd = HWND(hwnd_val as *mut _);
    // SAFETY: Checks `IsWindow`, un-maximizes/un-minimizes asynchronously via `ShowWindowAsync`,
    // then repositions with `SWP_ASYNCWINDOWPOS` and DWM shadow-border compensation.
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            std::thread::sleep(Duration::from_millis(35));
        }
        let (x, y, w, h) = slot_to_screen_rect(mon, slot);
        let (li, ti, ri, bi) = visible_frame_and_insets(hwnd)
            .map(|(_, insets)| insets)
            .unwrap_or((0, 0, 0, 0));
        let _ = SetWindowPos(
            hwnd,
            None,
            x - li,
            y - ti,
            w + li + ri,
            h + ti + bi,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS,
        );
    }
}

/// Captures currently visible, non-minimized app windows as normalized monitor-work-area slots
/// using their visible DWM extended frame bounds.
pub fn capture_current_space(id: u64, name: String) -> SpaceProfile {
    let monitors = enumerate_monitors();
    let windows = enumerate_app_windows();
    let mut slots = Vec::new();

    for win in windows {
        if slots.len() >= MAX_SLOTS_PER_SPACE {
            break;
        }
        if win.is_minimized || win.exe_path.trim().is_empty() {
            continue;
        }
        let hwnd = HWND(win.hwnd as *mut _);
        if !is_capturable_window(&win.exe_path, hwnd) {
            continue;
        }
        let Some((rect, _)) = visible_frame_and_insets(hwnd) else {
            continue;
        };
        let rw = rect.right - rect.left;
        let rh = rect.bottom - rect.top;
        if rw < 120 || rh < 80 {
            continue;
        }
        let monitor_index = pick_monitor_index_for_hwnd(&monitors, hwnd, rect);
        let Some(mon) = monitors.get(monitor_index).or_else(|| monitors.first()) else {
            break;
        };
        let work = mon.work_rect;
        let ww = (work.right - work.left).max(1) as f32;
        let wh = (work.bottom - work.top).max(1) as f32;

        let mut slot = SpaceWindowSlot {
            exe_path: win.exe_path,
            title_hint: win.title.chars().take(40).collect(),
            monitor_index,
            x: (rect.left - work.left) as f32 / ww,
            y: (rect.top - work.top) as f32 / wh,
            w: rw as f32 / ww,
            h: rh as f32 / wh,
        };
        slot.clamp_normalized();
        slots.push(slot);
    }

    SpaceProfile { id, name, slots }
}

/// Restores a Space layout on a detached worker thread (never blocks the UI thread).
/// Single-flight guarded so rapid Space switches cleanly supersede any in-progress restore.
pub fn restore_space_layout_async(space: SpaceProfile) {
    if space.slots.is_empty() {
        return;
    }
    let my_gen = RESTORE_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let _ = std::thread::Builder::new()
        .name("glass-spaces-restore".into())
        .spawn(move || {
            let _com = ComApartmentGuard::ensure_sta();
            let monitors = enumerate_monitors();
            if monitors.is_empty() {
                return;
            }
            let live = enumerate_app_windows();
            let mut used_hwnds: HashSet<isize> = HashSet::new();
            let mut pending_launch: Vec<(usize, SpaceWindowSlot, HashSet<isize>)> = Vec::new();

            for (idx, mut slot) in space.slots.into_iter().enumerate() {
                if RESTORE_GENERATION.load(Ordering::Acquire) != my_gen {
                    return;
                }
                slot.clamp_normalized();
                let trimmed_exe = slot.exe_path.trim();
                if trimmed_exe.is_empty()
                    || (is_protected_system_process(trimmed_exe) && !is_explorer_exe(trimmed_exe))
                {
                    continue;
                }
                let exe_l = trimmed_exe.to_ascii_lowercase();
                let title_l = slot.title_hint.to_ascii_lowercase();
                let matched = live
                    .iter()
                    .find(|w| {
                        !used_hwnds.contains(&w.hwnd)
                            && w.exe_path.to_ascii_lowercase() == exe_l
                            && !title_l.is_empty()
                            && w.title.to_ascii_lowercase().contains(&title_l)
                    })
                    .or_else(|| {
                        live.iter().find(|w| {
                            !used_hwnds.contains(&w.hwnd)
                                && w.exe_path.to_ascii_lowercase() == exe_l
                        })
                    });

                if let Some(win) = matched {
                    used_hwnds.insert(win.hwnd);
                    let mon = monitors.get(slot.monitor_index).unwrap_or(&monitors[0]);
                    apply_tiled_window_rect(win.hwnd, mon, &slot);
                } else if is_safe_launchable_exe(trimmed_exe) {
                    let before: HashSet<isize> = live
                        .iter()
                        .filter(|w| w.exe_path.to_ascii_lowercase() == exe_l)
                        .map(|w| w.hwnd)
                        .collect();
                    launch_app(trimmed_exe, "");
                    pending_launch.push((idx, slot, before));
                }
            }

            if !pending_launch.is_empty() {
                let deadline = Instant::now() + Duration::from_millis(2_400);
                while !pending_launch.is_empty() && Instant::now() < deadline {
                    if RESTORE_GENERATION.load(Ordering::Acquire) != my_gen {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(180));
                    if RESTORE_GENERATION.load(Ordering::Acquire) != my_gen {
                        return;
                    }
                    let refreshed = enumerate_app_windows();
                    pending_launch.retain(|(_, slot, before)| {
                        let exe_l = slot.exe_path.trim().to_ascii_lowercase();
                        if let Some(win) = refreshed.iter().find(|w| {
                            !before.contains(&w.hwnd)
                                && !used_hwnds.contains(&w.hwnd)
                                && w.exe_path.to_ascii_lowercase() == exe_l
                        }) {
                            used_hwnds.insert(win.hwnd);
                            let mon = monitors.get(slot.monitor_index).unwrap_or(&monitors[0]);
                            apply_tiled_window_rect(win.hwnd, mon, slot);
                            false
                        } else {
                            true
                        }
                    });
                }
            }
        });
}
