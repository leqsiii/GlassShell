//! Synthetic keystrokes and focusing the window that should receive them.

use super::*;

/// Returns `false` when Windows did not take the whole chord.
pub(super) fn send_key_chord(mod_key: VIRTUAL_KEY, key: VIRTUAL_KEY) -> bool {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: mod_key,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: mod_key,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    // SAFETY: `inputs` is a valid array of keyboard events.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

/// How long a closing GlassShell popup may keep the foreground before we take it back.
pub(super) const PANEL_FOCUS_TIMEOUT: Duration = Duration::from_millis(900);

/// The foreground must stay on the user's window this long: a closing popup can still move it.
pub(super) const PANEL_FOCUS_SETTLE: Duration = Duration::from_millis(90);

pub(super) const PANEL_POLL: Duration = Duration::from_millis(15);

/// Emoji and clipboard panels belong to the focused window and close as soon as it loses focus.
/// The command comes from our own popup, so the shortcut is sent from a short-lived thread, once
/// that popup is gone, focus is back in the user's app and no key or mouse button is held.
pub(super) fn open_input_panel(key: VIRTUAL_KEY) {
    static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
    spawn_single_flight(&IN_FLIGHT, "glass-input-panel", move || {
        let started = Instant::now();
        let mut settled_since: Option<Instant> = None;
        while started.elapsed() < PANEL_FOCUS_TIMEOUT {
            if foreground_is_ours() {
                settled_since = None;
                if started.elapsed() >= PANEL_FOCUS_SETTLE {
                    if let Some(app) = topmost_app_window() {
                        focus_target_root(app);
                    }
                }
            } else if modifier_or_button_down() {
                settled_since = None;
            } else if settled_since.get_or_insert_with(Instant::now).elapsed() >= PANEL_FOCUS_SETTLE
            {
                break;
            }
            std::thread::sleep(PANEL_POLL);
        }
        if !send_key_chord(VK_LWIN, key) {
            glass_core::logging::log_msg(
                glass_core::config::LogLevel::Warn,
                "input-panel",
                &format!("Win+{:#04x} was not accepted by Windows", key.0),
            );
        }
    });
}

/// `true` when no window, or one of our own, has the foreground.
pub(super) fn foreground_is_ours() -> bool {
    // SAFETY: plain queries; a window that dies in between only yields pid 0.
    unsafe {
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        pid == 0 || pid == std::process::id()
    }
}

pub(super) fn modifier_or_button_down() -> bool {
    [
        VK_LWIN, VK_RWIN, VK_CONTROL, VK_SHIFT, VK_MENU, VK_LBUTTON, VK_RBUTTON,
    ]
    .iter()
    // SAFETY: reads the asynchronous key state only.
    .any(|vk| unsafe { GetAsyncKeyState(vk.0 as i32) } < 0)
}

/// The highest visible, titled, non-tool window of another process.
pub(super) fn topmost_app_window() -> Option<isize> {
    // SAFETY: walks the z-order with validated handles; the step limit bounds the loop if the
    // order changes underneath.
    unsafe {
        let mut hwnd = GetTopWindow(None).ok()?;
        for _ in 0..4096 {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let mut cloaked = 0u32;
            let cloak_known = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&mut cloaked as *mut u32).cast(),
                std::mem::size_of::<u32>() as u32,
            )
            .is_ok();
            if pid != std::process::id()
                && IsWindowVisible(hwnd).as_bool()
                && !IsIconic(hwnd).as_bool()
                && ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0
                && !(cloak_known && cloaked != 0)
                && GetWindowTextLengthW(hwnd) > 0
            {
                return Some(hwnd.0 as isize);
            }
            hwnd = GetWindow(hwnd, GW_HWNDNEXT).ok()?;
        }
        None
    }
}

pub(super) fn send_win_ctrl_vk(vk: u16) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub(super) fn send_single_vk(vk: VIRTUAL_KEY) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub(super) fn focus_target_root(target_hwnd: isize) {
    if target_hwnd == 0 {
        return;
    }
    unsafe {
        let h = HWND(target_hwnd as *mut _);
        if IsWindow(h).as_bool() {
            let root = GetAncestor(h, GA_ROOT);
            let target = if !root.0.is_null() && IsWindow(root).as_bool() {
                root
            } else {
                h
            };
            if IsIconic(target).as_bool() {
                crate::window_control::restore_window(target);
            }
            let cur_fg = GetForegroundWindow();
            let cur_tid = GetCurrentThreadId();
            let fg_tid = if !cur_fg.0.is_null() {
                GetWindowThreadProcessId(cur_fg, None)
            } else {
                0
            };
            let target_tid = GetWindowThreadProcessId(target, None);
            let attach_fg = fg_tid != 0
                && fg_tid != cur_tid
                && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
            let attach_tgt = target_tid != 0
                && target_tid != cur_tid
                && target_tid != fg_tid
                && AttachThreadInput(cur_tid, target_tid, true).as_bool();
            let _ = BringWindowToTop(target);
            crate::window_control::bring_to_front(target);
            if attach_tgt {
                let _ = AttachThreadInput(cur_tid, target_tid, false);
            }
            if attach_fg {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
            std::thread::sleep(std::time::Duration::from_millis(45));
        }
    }
}

/// Focuses `target_hwnd` (returning from any TopBar popover using `AttachThreadInput`),
/// waits briefly for focus transfer, and sends a clean scan-coded keyboard chord so TopBar
/// menu actions reliably reach any Electron, Chromium, Explorer, or Win32 window.
pub fn focus_and_send_shortcut(target_hwnd: isize, ctrl: bool, shift: bool, alt: bool, vk: u16) {
    focus_target_root(target_hwnd);
    let mut seq: Vec<INPUT> = Vec::with_capacity(8);
    let push_key = |v: &mut Vec<INPUT>, key: VIRTUAL_KEY, up: bool| {
        let scan = unsafe { MapVirtualKeyW(key.0 as u32, MAPVK_VK_TO_VSC) as u16 };
        v.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    wScan: scan,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        Default::default()
                    },
                    ..Default::default()
                },
            },
        });
    };
    if ctrl {
        push_key(&mut seq, VK_CONTROL, false);
    }
    if shift {
        push_key(&mut seq, VK_SHIFT, false);
    }
    if alt {
        push_key(&mut seq, VK_MENU, false);
    }
    push_key(&mut seq, VIRTUAL_KEY(vk), false);
    push_key(&mut seq, VIRTUAL_KEY(vk), true);
    if alt {
        push_key(&mut seq, VK_MENU, true);
    }
    if shift {
        push_key(&mut seq, VK_SHIFT, true);
    }
    if ctrl {
        push_key(&mut seq, VK_CONTROL, true);
    }
    unsafe {
        let _ = SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Sends `Ctrl + <vk>` to the currently focused window (used by adaptive TopBar menus).
pub fn send_ctrl_vk(vk: u16) {
    send_key_chord(VK_CONTROL, VIRTUAL_KEY(vk));
}

/// Sends `Ctrl + Shift + <vk>` to the currently focused window.
pub fn send_ctrl_shift_vk(vk: u16) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_SHIFT,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_SHIFT,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}
