use crate::window_tools::is_shell_system_class;
use glass_gfx::HookThread;
use glass_win_shell::is_hwnd_eligible_for_placement;
use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetAncestor, GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId,
    IsWindow, IsZoomed, SetWindowPos, SetWindowsHookExW, ShowWindowAsync, UnhookWindowsHookEx,
    WindowFromPoint, GA_ROOT, HHOOK, MSLLHOOKSTRUCT, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE, WH_MOUSE_LL, WINDOWPLACEMENT, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN,
};

struct DragSession {
    hwnd: HWND,
    pid: u32,
    tid: u32,
    start_cursor: POINT,
    start_win_pos: (i32, i32),
    pending_unmaximize: bool,
    max_width: i32,
    restored_width: i32,
    last_event: Instant,
    alt_released: Option<Instant>,
}

thread_local! {
    static GRAB_HOOK: RefCell<Option<HookThread>> = const { RefCell::new(None) };
    static DRAG: RefCell<Option<DragSession>> = const { RefCell::new(None) };
}

/// Fast, non-blocking fullscreen geometry check safe to invoke inside `WH_MOUSE_LL`
/// (avoids synchronous `SHQueryUserNotificationState` Shell32 RPC and handles secondary monitors).
unsafe fn is_window_covering_monitor(root: HWND, win_rect: &RECT) -> bool {
    let hmon = MonitorFromWindow(root, MONITOR_DEFAULTTONEAREST);
    if hmon.is_invalid() {
        return false;
    }
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
        return false;
    }
    let mr = mi.rcMonitor;
    win_rect.left <= mr.left
        && win_rect.top <= mr.top
        && win_rect.right >= mr.right
        && win_rect.bottom >= mr.bottom
}

unsafe extern "system" fn mouse_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if code >= 0 && lparam.0 != 0 {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let msg = wparam.0 as u32;

            match msg {
                WM_LBUTTONDOWN => {
                    // A new press means the release was never seen (it went to an elevated
                    // window): the old drag is over.
                    DRAG.with(|d| {
                        if let Ok(mut g) = d.try_borrow_mut() {
                            *g = None;
                        }
                    });
                    // Only engage when Alt is held (fullscreen check runs below on `root` without Shell32 RPC)
                    if (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 {
                        let under = WindowFromPoint(info.pt);
                        if !under.0.is_null() {
                            let root = GetAncestor(under, GA_ROOT);
                            // Our own windows first: asking them for more would wait for the
                            // UI thread, which may be waiting for this one to end.
                            let mut owner = 0u32;
                            GetWindowThreadProcessId(root, Some(&mut owner));
                            if !root.0.is_null()
                                && owner != std::process::id()
                                && !is_shell_system_class(root)
                                && is_hwnd_eligible_for_placement(root, true)
                            {
                                let mut pid = 0u32;
                                let tid = GetWindowThreadProcessId(root, Some(&mut pid));
                                if pid != 0 && tid != 0 && pid != std::process::id() {
                                    let mut r = RECT::default();
                                    if GetWindowRect(root, &mut r).is_ok()
                                        && !is_window_covering_monitor(root, &r)
                                    {
                                        let zoomed = IsZoomed(root).as_bool();
                                        let mut restored_w = (r.right - r.left).max(320);
                                        if zoomed {
                                            let mut wp = WINDOWPLACEMENT {
                                                length: std::mem::size_of::<WINDOWPLACEMENT>()
                                                    as u32,
                                                ..Default::default()
                                            };
                                            if GetWindowPlacement(root, &mut wp).is_ok() {
                                                let rw = wp.rcNormalPosition.right
                                                    - wp.rcNormalPosition.left;
                                                if rw >= 200 {
                                                    restored_w = rw;
                                                }
                                            }
                                        }
                                        DRAG.with(|d| {
                                            if let Ok(mut guard) = d.try_borrow_mut() {
                                                *guard = Some(DragSession {
                                                    hwnd: root,
                                                    pid,
                                                    tid,
                                                    start_cursor: info.pt,
                                                    start_win_pos: (r.left, r.top),
                                                    pending_unmaximize: zoomed,
                                                    max_width: (r.right - r.left).max(1),
                                                    restored_width: restored_w,
                                                    last_event: Instant::now(),
                                                    alt_released: None,
                                                });
                                            }
                                        });
                                        // Swallow the Alt+Click so it doesn't click buttons inside the app
                                        return LRESULT(1);
                                    }
                                }
                            }
                        }
                    }
                }
                WM_MOUSEMOVE => {
                    let move_req = DRAG.with(|d| {
                        let Ok(mut guard) = d.try_borrow_mut() else {
                            return None;
                        };
                        let sess = guard.as_mut()?;
                        // Note: We swallowed WM_LBUTTONDOWN with LRESULT(1), so Windows does NOT
                        // set VK_LBUTTON in GetAsyncKeyState. Rely on WM_LBUTTONUP (or window
                        // closing / stale timeout after releasing Alt) instead of VK_LBUTTON.
                        let alt_down = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                        sess.alt_released = if alt_down {
                            None
                        } else {
                            sess.alt_released.or_else(|| Some(Instant::now()))
                        };
                        // shortcut: a drag that goes on without Alt ends after 5 s, so a lost
                        // button release cannot keep a window on the pointer.
                        let stale = !alt_down
                            && (sess.last_event.elapsed().as_millis() > 1_500
                                || sess
                                    .alt_released
                                    .is_some_and(|at| at.elapsed().as_secs() >= 5));
                        let mut cur_pid = 0u32;
                        let cur_tid = GetWindowThreadProcessId(sess.hwnd, Some(&mut cur_pid));
                        let identity_ok = cur_pid == sess.pid && cur_tid == sess.tid;
                        if stale || !IsWindow(sess.hwnd).as_bool() || !identity_ok {
                            *guard = None;
                            return None;
                        }
                        sess.last_event = Instant::now();
                        let dx = info.pt.x - sess.start_cursor.x;
                        let dy = info.pt.y - sess.start_cursor.y;

                        if sess.pending_unmaximize {
                            if dx.abs() < 6 && dy.abs() < 6 {
                                return None;
                            }
                            sess.pending_unmaximize = false;
                            // Anchor restored window proportionally under the cursor along X and near top along Y.
                            let rel_x = ((info.pt.x - sess.start_win_pos.0) as f32
                                / sess.max_width as f32)
                                .clamp(0.1, 0.9);
                            let nx =
                                info.pt.x - (sess.restored_width as f32 * rel_x).round() as i32;
                            let ny = (info.pt.y - 24).max(sess.start_win_pos.1);
                            sess.start_cursor = info.pt;
                            sess.start_win_pos = (nx, ny);
                            return Some((sess.hwnd, nx, ny, true));
                        }

                        Some((
                            sess.hwnd,
                            sess.start_win_pos.0 + dx,
                            sess.start_win_pos.1 + dy,
                            false,
                        ))
                    });
                    if let Some((target_hwnd, nx, ny, restore_first)) = move_req {
                        // Never block WH_MOUSE_LL synchronously on cross-process windows.
                        if restore_first {
                            let _ = ShowWindowAsync(target_hwnd, SW_RESTORE);
                        }
                        let _ = SetWindowPos(
                            target_hwnd,
                            HWND::default(),
                            nx,
                            ny,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                        );
                    }
                }
                WM_LBUTTONUP | WM_RBUTTONDOWN => {
                    let was_dragging =
                        DRAG.with(|d| d.try_borrow_mut().ok().and_then(|mut g| g.take()).is_some());
                    if was_dragging && msg == WM_LBUTTONUP {
                        return LRESULT(1);
                    }
                }
                _ => {}
            }
        }
        CallNextHookEx(HHOOK::default(), code, wparam, lparam)
    }))
    .unwrap_or_else(|_| CallNextHookEx(HHOOK::default(), code, wparam, lparam))
}

/// Enables or completely uninstalls the Alt+Left-Drag Grab & Move hook (0% overhead when OFF).
pub fn set_grab_move_enabled(enabled: bool) {
    GRAB_HOOK.with(|cell| {
        let Ok(mut hook) = cell.try_borrow_mut() else {
            return;
        };
        if enabled && hook.is_none() {
            // Its own thread: a busy UI thread must not delay every mouse move of the system.
            // The drag state lives there too and ends with the thread.
            *hook = HookThread::spawn(
                "glass-grab-move",
                Duration::from_secs(2),
                // SAFETY: the callback uses this thread's state and thread-safe Win32 calls,
                // and the thread that installs it pumps messages right after.
                || unsafe {
                    let hinst: windows::Win32::Foundation::HINSTANCE =
                        GetModuleHandleW(None).map(Into::into).unwrap_or_default();
                    SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_ll_proc), hinst, 0)
                },
                |installed| {
                    // SAFETY: installed by this thread and removed once.
                    if let Err(e) = unsafe { UnhookWindowsHookEx(installed) } {
                        glass_core::logging::log_msg(
                            glass_core::LogLevel::Warn,
                            "grab_move",
                            &format!("Mouse hook was not removed: {e}"),
                        );
                    }
                },
            );
        } else if !enabled {
            if let Some(thread) = hook.take() {
                thread.stop();
            }
        }
    });
}
