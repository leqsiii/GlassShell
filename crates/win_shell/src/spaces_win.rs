//! Win32 capture & restore helpers for the lightweight Spaces app-grid layout manager.

use crate::{
    enumerate_app_windows, enumerate_monitors, is_protected_system_process, launch_app,
    restore_and_focus_window, MonitorDescriptor,
};
use glass_core::{SpaceProfile, SpaceWindowSlot};
use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsWindow, SetWindowPos, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER,
    SWP_SHOWWINDOW,
};

const MAX_SPACE_SLOTS: usize = 12;

fn pick_monitor_index(monitors: &[MonitorDescriptor], rect: RECT) -> usize {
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

/// Captures currently visible, non-minimized app windows as normalized monitor-work-area slots.
pub fn capture_current_space(id: u64, name: String) -> SpaceProfile {
    let monitors = enumerate_monitors();
    let windows = enumerate_app_windows();
    let mut slots = Vec::new();

    for win in windows {
        if slots.len() >= MAX_SPACE_SLOTS {
            break;
        }
        if win.is_minimized || win.exe_path.trim().is_empty() {
            continue;
        }
        if is_protected_system_process(&win.exe_path) {
            continue;
        }
        let hwnd = HWND(win.hwnd as *mut _);
        let mut rect = RECT::default();
        if !unsafe { IsWindow(hwnd).as_bool() && GetWindowRect(hwnd, &mut rect).is_ok() } {
            continue;
        }
        let rw = rect.right - rect.left;
        let rh = rect.bottom - rect.top;
        if rw < 120 || rh < 80 {
            continue;
        }
        let monitor_index = pick_monitor_index(&monitors, rect);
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
/// Matches existing windows first, launches missing safe executables, and snaps them with
/// `SWP_ASYNCWINDOWPOS` so a busy app can never stall GlassShell.
pub fn restore_space_layout_async(space: SpaceProfile) {
    if space.slots.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let monitors = enumerate_monitors();
        if monitors.is_empty() {
            return;
        }
        let mut used_hwnds: HashSet<isize> = HashSet::new();
        let mut pending_launch: Vec<(usize, SpaceWindowSlot, HashSet<isize>)> = Vec::new();

        for (idx, mut slot) in space.slots.into_iter().enumerate() {
            slot.clamp_normalized();
            if slot.exe_path.trim().is_empty() || is_protected_system_process(&slot.exe_path) {
                continue;
            }
            let exe_l = slot.exe_path.to_ascii_lowercase();
            let title_l = slot.title_hint.to_ascii_lowercase();
            let live = enumerate_app_windows();
            let matched = live
                .iter()
                .find(|w| {
                    !used_hwnds.contains(&w.hwnd)
                        && w.exe_path.to_ascii_lowercase() == exe_l
                        && !title_l.is_empty()
                        && w.title.to_ascii_lowercase().contains(&title_l)
                })
                .or_else(|| {
                    live.iter()
                        .find(|w| !used_hwnds.contains(&w.hwnd) && w.exe_path.to_ascii_lowercase() == exe_l)
                });

            if let Some(win) = matched {
                used_hwnds.insert(win.hwnd);
                let mon = monitors.get(slot.monitor_index).unwrap_or(&monitors[0]);
                let (x, y, w, h) = slot_to_screen_rect(mon, &slot);
                restore_and_focus_window(win.hwnd);
                unsafe {
                    let _ = SetWindowPos(
                        HWND(win.hwnd as *mut _),
                        None,
                        x,
                        y,
                        w,
                        h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS,
                    );
                }
            } else if Path::new(&slot.exe_path).is_file() {
                let before: HashSet<isize> = live
                    .into_iter()
                    .filter(|w| w.exe_path.to_ascii_lowercase() == exe_l)
                    .map(|w| w.hwnd)
                    .collect();
                launch_app(&slot.exe_path, "");
                pending_launch.push((idx, slot, before));
            }
        }

        if !pending_launch.is_empty() {
            let deadline = Instant::now() + Duration::from_millis(2_400);
            while !pending_launch.is_empty() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(180));
                let live = enumerate_app_windows();
                pending_launch.retain(|(_, slot, before)| {
                    let exe_l = slot.exe_path.to_ascii_lowercase();
                    if let Some(win) = live.iter().find(|w| {
                        !before.contains(&w.hwnd)
                            && !used_hwnds.contains(&w.hwnd)
                            && w.exe_path.to_ascii_lowercase() == exe_l
                    }) {
                        used_hwnds.insert(win.hwnd);
                        let mon = monitors.get(slot.monitor_index).unwrap_or(&monitors[0]);
                        let (x, y, w, h) = slot_to_screen_rect(mon, slot);
                        unsafe {
                            let _ = SetWindowPos(
                                HWND(win.hwnd as *mut _),
                                None,
                                x,
                                y,
                                w,
                                h,
                                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS,
                            );
                        }
                        false
                    } else {
                        true
                    }
                });
            }
        }
    });
}
