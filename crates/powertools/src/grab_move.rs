use glass_win_shell::is_foreground_fullscreen;
use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetAncestor, GetWindowRect, GetWindowThreadProcessId, IsWindow, IsZoomed,
    SetWindowPos, SetWindowsHookExW, UnhookWindowsHookEx, WindowFromPoint, GA_ROOT, HHOOK,
    MSLLHOOKSTRUCT, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, WH_MOUSE_LL,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};

struct DragSession {
    hwnd: HWND,
    start_cursor: POINT,
    start_win_pos: (i32, i32),
}

thread_local! {
    static GRAB_HOOK: RefCell<HHOOK> = RefCell::new(HHOOK::default());
    static DRAG: RefCell<Option<DragSession>> = const { RefCell::new(None) };
}

unsafe extern "system" fn mouse_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if code >= 0 && lparam.0 != 0 {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let msg = wparam.0 as u32;

            match msg {
                WM_LBUTTONDOWN => {
                    // Only engage when Alt is held and not inside a fullscreen game
                    if (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0
                        && !is_foreground_fullscreen()
                    {
                        let under = WindowFromPoint(info.pt);
                        if !under.0.is_null() {
                            let root = GetAncestor(under, GA_ROOT);
                            if !root.0.is_null() && !IsZoomed(root).as_bool() {
                                let mut pid = 0u32;
                                GetWindowThreadProcessId(root, Some(&mut pid));
                                if pid != std::process::id() {
                                    let mut r = RECT::default();
                                    if GetWindowRect(root, &mut r).is_ok() {
                                        DRAG.with(|d| {
                                            if let Ok(mut guard) = d.try_borrow_mut() {
                                                *guard = Some(DragSession {
                                                    hwnd: root,
                                                    start_cursor: info.pt,
                                                    start_win_pos: (r.left, r.top),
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
                        let sess = guard.as_ref()?;
                        // Recover cleanly if WM_LBUTTONUP was missed (e.g. elevated window or UAC)
                        // or if the target window was closed mid-drag.
                        let lbutton_down =
                            (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
                        if !lbutton_down || !IsWindow(sess.hwnd).as_bool() {
                            *guard = None;
                            return None;
                        }
                        let dx = info.pt.x - sess.start_cursor.x;
                        let dy = info.pt.y - sess.start_cursor.y;
                        Some((
                            sess.hwnd,
                            sess.start_win_pos.0 + dx,
                            sess.start_win_pos.1 + dy,
                        ))
                    });
                    if let Some((target_hwnd, nx, ny)) = move_req {
                        // Never block WH_MOUSE_LL synchronously on cross-process windows.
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
                WM_LBUTTONUP => {
                    let was_dragging = DRAG.with(|d| {
                        d.try_borrow_mut()
                            .ok()
                            .and_then(|mut g| g.take())
                            .is_some()
                    });
                    if was_dragging {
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
        if enabled && hook.is_invalid() {
            unsafe {
                if let Ok(h) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_ll_proc), None, 0) {
                    *hook = h;
                }
            }
        } else if !enabled && !hook.is_invalid() {
            unsafe {
                let _ = UnhookWindowsHookEx(*hook);
            }
            *hook = HHOOK::default();
            DRAG.with(|d| {
                if let Ok(mut g) = d.try_borrow_mut() {
                    *g = None;
                }
            });
        }
    });
}
