//! Volume and Spotlight hotkeys, and the volume card.

use super::*;

/// Holds Alt+Space only while Spotlight is enabled, so other apps can use it otherwise.
pub(super) fn sync_spotlight_hotkey(enabled: bool, session_hwnd: HWND) {
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    if enabled == REGISTERED.load(Ordering::Relaxed) {
        return;
    }
    let result = unsafe {
        if enabled {
            RegisterHotKey(
                session_hwnd,
                HOTKEY_SPOTLIGHT_ID,
                MOD_ALT | MOD_NOREPEAT,
                VK_SPACE.0 as u32,
            )
        } else {
            UnregisterHotKey(session_hwnd, HOTKEY_SPOTLIGHT_ID)
        }
    };
    match result {
        Ok(()) => REGISTERED.store(enabled, Ordering::Relaxed),
        Err(e) => log_msg(
            LogLevel::Warn,
            "hotkey",
            &format!("Alt+Space for Spotlight (enable={enabled}) failed: {e}"),
        ),
    }
}

/// Holds the volume keys while our volume card is on. Windows then does not see them and does not
/// put its own volume window next to the card. With the notifications off, or after a crash, the
/// keys belong to Windows again: nothing has to be restored.
pub(super) fn sync_volume_hotkeys(enabled: bool, session_hwnd: HWND) {
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    if session_hwnd.0.is_null() || enabled == REGISTERED.swap(enabled, Ordering::Relaxed) {
        return;
    }
    for (id, vk, key, _) in VOLUME_HOTKEYS {
        // A held key repeats, but mute must not flip back and forth.
        let modifiers = if key == VolumeKey::Mute {
            MOD_NOREPEAT
        } else {
            HOT_KEY_MODIFIERS(0)
        };
        // SAFETY: a hotkey of this thread's own window.
        let result = unsafe {
            if enabled {
                RegisterHotKey(session_hwnd, id, modifiers, u32::from(vk))
            } else {
                UnregisterHotKey(session_hwnd, id)
            }
        };
        if let Err(e) = result {
            log_msg(
                LogLevel::Warn,
                "hotkey",
                &format!("Volume key {vk:#x} (enable={enabled}): {e}. Windows shows its own card"),
            );
        }
    }
}

/// `true` if the key was ours. The card is shown right here: an open popup or Settings holds the
/// command queue.
pub(super) fn handle_volume_hotkey(id: i32, session_hwnd: HWND) -> bool {
    let Some((_, _, key, command)) = VOLUME_HOTKEYS.into_iter().find(|hk| hk.0 == id) else {
        return false;
    };
    let changed = (!volume_card_is_suppressed())
        .then(|| press_volume_key(key))
        .flatten();
    if let Some((pct, muted)) = changed {
        let state = LIVE_PT_STATE.with(|cell| cell.try_borrow().ok().map(|g| (g.1.clone(), g.2)));
        if let Some((theme, lang)) = state {
            show_volume_card(pct, muted, &theme, lang, false);
        }
        push_cmd(ShellCommand::RefreshTopBarStatus);
        wake_main_loop();
    } else {
        // No card from us (a game, Do Not Disturb, no device): Windows does it with its own.
        // SAFETY: the default handling of a command sent to this window.
        unsafe {
            DefWindowProcW(
                session_hwnd,
                WM_APPCOMMAND,
                WPARAM(session_hwnd.0 as usize),
                LPARAM((command << 16) as isize),
            );
        }
    }
    true
}

pub(super) fn volume_card_is_suppressed() -> bool {
    BG_POWER_PAUSED.load(Ordering::Acquire)
        || is_focus_dnd_active()
        || is_monitor_in_fullscreen_game(glass_gfx::monitor_from_cursor().rect)
}

pub(super) fn show_volume_card(
    pct: u8,
    muted: bool,
    theme: &ThemeConfig,
    lang: UiLang,
    suppressed: bool,
) {
    let label = if muted {
        lang.t("sound.muted").to_string()
    } else {
        format!("{pct}%")
    };
    let _ = emit_level_status(
        false,
        (f32::from(pct) / 100.0).clamp(0.0, 1.0),
        muted,
        &label,
        theme,
        lang.is_rtl(),
        suppressed,
    );
}
