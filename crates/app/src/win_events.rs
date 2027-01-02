//! WinEvent hook: which window changes wake the shell.

use super::*;

pub(super) unsafe extern "system" fn win_event_callback(
    hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    event_thread: u32,
    event_time: u32,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        let queued = queued_cmd_count();
        win_event_callback_inner(
            hook,
            event,
            hwnd,
            id_object,
            id_child,
            event_thread,
            event_time,
        );
        // Out-of-context hooks run inside `GetMessageW` without making it return, so a queued
        // command would wait for some unrelated message and the shell would show the old window.
        if queued_cmd_count() > queued {
            wake_main_loop();
        }
    }));
}

/// The command queue waits until Settings closes; the Dock and the bars must not.
pub(super) fn queue_waits_for_settings() -> bool {
    IN_SETTINGS_MODAL.load(Ordering::Acquire) && !BG_POWER_PAUSED.load(Ordering::Acquire)
}

pub(super) unsafe fn win_event_callback_inner(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    match event {
        EVENT_SYSTEM_FOREGROUND => {
            glass_win_shell::windows_tracker::note_foreground(hwnd.0 as isize)
        }
        EVENT_SYSTEM_MINIMIZESTART => {
            glass_win_shell::windows_tracker::note_minimized(hwnd.0 as isize);
        }
        _ => {}
    }
    if matches!(
        event,
        EVENT_OBJECT_CREATE
            | EVENT_OBJECT_DESTROY
            | EVENT_OBJECT_SHOW
            | EVENT_OBJECT_HIDE
            | EVENT_OBJECT_CLOAKED
            | EVENT_OBJECT_UNCLOAKED
            | EVENT_OBJECT_LOCATIONCHANGE
            | EVENT_OBJECT_NAMECHANGE
    ) {
        if id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd.0.is_null() {
            return;
        }
        if event == EVENT_OBJECT_NAMECHANGE {
            if hwnd != GetForegroundWindow() || !NAMECHANGE_THROTTLE.allow(now_millis()) {
                return;
            }
            CMD_QUEUE.with(|q| {
                if let Ok(mut q) = q.try_borrow_mut() {
                    if !matches!(q.back(), Some(ShellCommand::RefreshTopBarAdaptive))
                        && q.len() < 64
                    {
                        q.push_back(ShellCommand::RefreshTopBarAdaptive);
                    }
                }
            });
            return;
        }
        if matches!(
            event,
            EVENT_OBJECT_SHOW | EVENT_OBJECT_CREATE | EVENT_OBJECT_LOCATIONCHANGE
        ) && is_taskbar_hidden()
            && is_real_explorer_taskbar_hwnd(hwnd)
        {
            enforce_taskbar_hidden_for_hwnd(hwnd);
            return;
        }
        if IN_FULLSCREEN_GAME.load(Ordering::Relaxed) {
            if event == EVENT_OBJECT_DESTROY
                || (matches!(
                    event,
                    EVENT_OBJECT_LOCATIONCHANGE | EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED
                ) && hwnd == GetForegroundWindow())
            {
                // Allow foreground game exit / resize / hide / destroy events (including Force Quit
                // after a modal dialog took foreground) through immediately.
            } else {
                DEFERRED_GAME_REFRESH.store(true, Ordering::Relaxed);
                return;
            }
        }
        if event == EVENT_OBJECT_DESTROY && is_center_window_enabled() {
            CMD_QUEUE.with(|q| {
                if let Ok(mut q) = q.try_borrow_mut() {
                    if q.len() < 64 {
                        q.push_back(ShellCommand::ForgetCenteredWindow(hwnd.0 as isize));
                    }
                }
            });
        }
        if matches!(event, EVENT_OBJECT_CREATE | EVENT_OBJECT_DESTROY)
            && !OBJ_LIFECYCLE_THROTTLE.allow(now_millis())
        {
            return;
        }
        if matches!(
            event,
            EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED | EVENT_OBJECT_UNCLOAKED
        ) {
            if matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED)
                && is_center_window_enabled()
            {
                CMD_QUEUE.with(|q| {
                    if let Ok(mut q) = q.try_borrow_mut() {
                        if q.len() < 64 {
                            q.push_back(ShellCommand::AutoCenterCandidate(hwnd.0 as isize));
                        }
                    }
                });
            }
            if matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED)
                && (NOTIF_BRIDGE_ACTIVE.load(Ordering::Relaxed)
                    || glass_win_shell::is_self_triggered_power_toast_active())
            {
                let mut cls_buf = [0u16; 64];
                let n = GetClassNameW(hwnd, &mut cls_buf);
                if n == 26
                    && String::from_utf16_lossy(&cls_buf[..n as usize])
                        == "Windows.UI.Core.CoreWindow"
                {
                    CMD_QUEUE.with(|q| {
                        if let Ok(mut q) = q.try_borrow_mut() {
                            if q.len() < 64 {
                                q.push_back(ShellCommand::InspectToastHwnd(hwnd.0 as isize));
                            }
                        }
                    });
                }
            }
            if TRANSFERS_MONITOR_ACTIVE.load(Ordering::Relaxed)
                && matches!(
                    event,
                    EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_UNCLOAKED
                )
            {
                let mut cls_buf = [0u16; 64];
                let n = GetClassNameW(hwnd, &mut cls_buf);
                if n == 21
                    && String::from_utf16_lossy(&cls_buf[..n as usize]) == "OperationStatusWindow"
                {
                    CMD_QUEUE.with(|q| {
                        if let Ok(mut q) = q.try_borrow_mut() {
                            if !matches!(q.back(), Some(ShellCommand::WakeTransferMonitor))
                                && q.len() < 64
                            {
                                q.push_back(ShellCommand::WakeTransferMonitor);
                            }
                        }
                    });
                }
            }
            let now = now_millis();
            let prev = LAST_LOC_EVENT_MS.load(Ordering::Relaxed);
            if now.saturating_sub(prev) < 35 {
                return;
            }
            LAST_LOC_EVENT_MS.store(now, Ordering::Relaxed);
            CMD_QUEUE.with(|q| {
                if let Ok(mut q) = q.try_borrow_mut() {
                    if !matches!(
                        q.back(),
                        Some(ShellCommand::CheckWindowBounds | ShellCommand::RefreshWindows)
                    ) {
                        q.push_back(ShellCommand::CheckWindowBounds);
                    }
                }
            });
            return;
        }
        if event == EVENT_OBJECT_LOCATIONCHANGE {
            // Reused Win11 `ShellExperienceHost` `CoreWindow` toasts slide in via LOCATIONCHANGE
            // without taking foreground focus (`WS_EX_NOACTIVATE`).
            if (NOTIF_BRIDGE_ACTIVE.load(Ordering::Relaxed)
                || glass_win_shell::is_self_triggered_power_toast_active())
                && TOAST_LOC_THROTTLE.allow(now_millis())
            {
                let mut cls_buf = [0u16; 64];
                let n = GetClassNameW(hwnd, &mut cls_buf);
                if n == 26
                    && String::from_utf16_lossy(&cls_buf[..n as usize])
                        == "Windows.UI.Core.CoreWindow"
                {
                    CMD_QUEUE.with(|q| {
                        if let Ok(mut q) = q.try_borrow_mut() {
                            if q.len() < 64 {
                                q.push_back(ShellCommand::InspectToastHwnd(hwnd.0 as isize));
                            }
                        }
                    });
                }
            }
            if hwnd != GetForegroundWindow() {
                return;
            }
            // A browser goes fullscreen without a new foreground window. Before the throttle: the
            // last event of a resize counts.
            if queue_waits_for_settings() {
                sync_topbar_fullscreen_global();
            }
            let now = now_millis();
            let prev = LAST_LOC_EVENT_MS.load(Ordering::Relaxed);
            if now.saturating_sub(prev) < 35 {
                return;
            }
            LAST_LOC_EVENT_MS.store(now, Ordering::Relaxed);
            CMD_QUEUE.with(|q| {
                if let Ok(mut q) = q.try_borrow_mut() {
                    if !matches!(
                        q.back(),
                        Some(ShellCommand::CheckWindowBounds | ShellCommand::RefreshWindows)
                    ) {
                        q.push_back(ShellCommand::CheckWindowBounds);
                    }
                }
            });
            return;
        }
    }

    if event == EVENT_SYSTEM_MOVESIZESTART {
        if id_object == OBJID_WINDOW.0 && id_child == 0 && !hwnd.0.is_null() {
            CMD_QUEUE.with(|q| {
                if let Ok(mut q) = q.try_borrow_mut() {
                    q.push_back(ShellCommand::WindowDragStart(hwnd.0 as isize));
                }
            });
        }
        return;
    }

    if event == EVENT_SYSTEM_FOREGROUND && glass_win_shell::is_own_window(hwnd.0 as isize) {
        // Settings in front of a fullscreen window brings the bars back. Our other windows change
        // nothing: a menu or the switcher must not raise the bars over a game.
        if queue_waits_for_settings() && glass_gfx::top_modal_stays_open() {
            sync_topbar_fullscreen_global();
        }
        return;
    }

    if event == EVENT_SYSTEM_FOREGROUND {
        FOREGROUND_CHANGED_FLAG.store(true, Ordering::Release);
    }

    CMD_QUEUE.with(|q| {
        if let Ok(mut q) = q.try_borrow_mut() {
            if event == EVENT_SYSTEM_MINIMIZESTART && !hwnd.0.is_null() {
                q.push_back(ShellCommand::ExternalMinimizeStart(hwnd.0 as isize));
            }
            if event == EVENT_SYSTEM_MOVESIZEEND && !hwnd.0.is_null() {
                q.push_back(ShellCommand::WindowDragEnd(hwnd.0 as isize));
            }
            if !q.iter().any(|c| matches!(c, ShellCommand::RefreshWindows)) {
                q.push_back(ShellCommand::RefreshWindows);
            }
        }
    });
    if queue_waits_for_settings() {
        glass_win_shell::notify_window_list_changed();
        if event == EVENT_SYSTEM_FOREGROUND {
            sync_topbar_fullscreen_global();
        }
    }
}
