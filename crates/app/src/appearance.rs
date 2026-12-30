//! Theme and wallpaper changes while the shell runs.

use super::*;

pub(super) fn show_next_wallpaper(cfg: &AppConfig, session_hwnd: HWND) {
    let mut wallpaper = cfg.wallpaper.clone();
    // The picture of a change that is still running is not in the config yet.
    if let Some((Some(path), _)) = PENDING_WALLPAPER_APPLIED
        .lock()
        .ok()
        .and_then(|g| g.clone())
    {
        wallpaper.active_wallpaper = path;
    }
    let cands = glass_win_shell::list_slideshow_candidates(&wallpaper);
    let seed = WALLPAPER_APPLY_SEED.fetch_add(1, Ordering::Relaxed);
    if let Some(next) = glass_win_shell::SlideshowScheduler::pick_next(
        &cands,
        &wallpaper.active_wallpaper,
        wallpaper.slideshow_shuffle,
        seed,
    ) {
        spawn_bg_wallpaper_apply(
            next,
            wallpaper.fit,
            wallpaper.dim_pct,
            wallpaper.blur_pct,
            wallpaper.auto_accent_from_wallpaper,
            session_hwnd.0 as isize,
        );
    }
}

pub(super) fn toggled_wallpaper_blur(cfg: &AppConfig) -> u8 {
    if cfg.wallpaper.blur_pct > 0 {
        0
    } else {
        45
    }
}

/// Puts the current picture on the desktop again with the dim and blur of `cfg`.
pub(super) fn reapply_wallpaper_effects(cfg: &AppConfig, session_hwnd: HWND) {
    let mut path = cfg.wallpaper.active_wallpaper.trim().to_string();
    if path.is_empty() {
        path = glass_win_shell::get_current_windows_wallpaper()
            .wallpaper_path
            .trim()
            .to_string();
    }
    if !path.is_empty() {
        spawn_bg_wallpaper_apply(
            std::path::PathBuf::from(path),
            cfg.wallpaper.fit,
            cfg.wallpaper.dim_pct,
            cfg.wallpaper.blur_pct,
            false,
            session_hwnd.0 as isize,
        );
    }
}

pub(super) fn backdrop_settled_notice(session_hwnd: HWND) -> glass_gfx::theme_fade::FadeNotify {
    glass_gfx::theme_fade::FadeNotify {
        hwnd: session_hwnd.0 as isize,
        message: WM_APP_BACKDROP_SETTLED,
    }
}

pub(super) fn follow_wallpaper_change(session_hwnd: HWND) {
    glass_gfx::wallpaper_follow::follow(
        monitors_without_fullscreen_app(),
        backdrop_settled_notice(session_hwnd),
    );
}

/// Starts the cross-fade between themes. Monitors with a fullscreen app are left alone: a still
/// picture must not freeze a film or a game.
pub(super) fn cover_screen_for_theme_change() -> bool {
    glass_gfx::theme_fade::begin(
        monitors_without_fullscreen_app(),
        backdrop_settled_notice(session_hwnd_from_guard()),
    )
}

thread_local! {
    /// Dark or light: what the Dock, the widgets and the wallpaper show now. `None` until the
    /// first change; the config is right then.
    static THEME_ON_SCREEN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    static THEME_BEHIND_POPUP: RefCell<Option<Box<AppConfig>>> = const { RefCell::new(None) };
}

/// Notes the theme that goes on screen. `true` if it is another one than before.
pub(super) fn theme_flips_on_screen(dark: bool, config_was_dark: bool) -> bool {
    THEME_ON_SCREEN
        .replace(Some(dark))
        .unwrap_or(config_was_dark)
        != dark
}

/// A theme picked in an open popup. The command queue waits until the popup closes, so everything
/// behind it is repainted from the message loop of the popup. The queued command then finds the
/// theme on screen already and does the rest.
pub(super) fn show_theme_behind_popup(cfg: &AppConfig) {
    if glass_gfx::active_modal_hwnd() == 0 {
        return;
    }
    THEME_BEHIND_POPUP.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut() {
            *slot = Some(Box::new(cfg.clone()));
        }
    });
    // Posted: the bar that calls this is still borrowed.
    // SAFETY: posts to a window of this thread.
    let posted = unsafe {
        PostMessageW(
            session_hwnd_from_guard(),
            WM_APP_THEME_BEHIND_POPUP,
            WPARAM(0),
            LPARAM(0),
        )
    };
    if let Err(e) = posted {
        log_msg(LogLevel::Warn, "theme", &format!("behind the popup: {e}"));
        glass_gfx::theme_fade::release();
    }
}

pub(super) fn repaint_theme_behind_popup(session_hwnd: HWND) {
    let next =
        THEME_BEHIND_POPUP.with(|slot| slot.try_borrow_mut().ok().and_then(|mut s| s.take()));
    let Some(cfg) = next else {
        return;
    };
    let was_dark = LIVE_PT_STATE.with(|c| {
        c.try_borrow()
            .map_or(cfg.theme.dark_mode, |g| g.1.dark_mode)
    });
    if !theme_flips_on_screen(cfg.theme.dark_mode, was_dark) {
        glass_gfx::theme_fade::release();
        return;
    }
    sync_live_powertools_state(&cfg);
    apply_dock_config_global((*cfg).clone());
    apply_standalone_island_config_global((*cfg).clone());
    apply_widgets_config_global((*cfg).clone());
    if !apply_day_night_wallpaper(&cfg, session_hwnd) {
        glass_gfx::theme_fade::release();
    }
}

/// Starts the wallpaper of the current theme when a day and night pair is set. The new picture
/// arrives later and lets the cover dissolve then.
pub(super) fn apply_day_night_wallpaper(cfg: &AppConfig, session_hwnd: HWND) -> bool {
    if cfg.wallpaper.mode != glass_core::WallpaperMode::Picture {
        return false;
    }
    let Some(target) = cfg.wallpaper.resolve_day_night_path(cfg.theme.dark_mode) else {
        return false;
    };
    spawn_bg_wallpaper_apply(
        std::path::PathBuf::from(target),
        cfg.wallpaper.fit,
        cfg.wallpaper.dim_pct,
        cfg.wallpaper.blur_pct,
        cfg.wallpaper.auto_accent_from_wallpaper,
        session_hwnd.0 as isize,
    );
    true
}

/// The desktop picture is changing: glass, bars and widgets follow it.
pub(super) fn desktop_picture_changed(session_hwnd: HWND) {
    follow_wallpaper_change(session_hwnd);
    refresh_topbar_wallpaper_global(false);
    refresh_widgets_wallpaper_global();
    glass_gfx::theme_fade::release();
}

/// A fade is over. What was read during it can be out of date: colours sampled from the screen, and
/// the wallpaper file, which Windows names late.
pub(super) fn backdrop_settled() {
    glass_win_shell::clear_top_color_cache();
    refresh_topbar_wallpaper_global(true);
    refresh_widgets_wallpaper_global();
}

/// The picture was changed in Windows, and the accent has not followed yet.
pub(super) static PICTURE_SET_IN_WINDOWS: AtomicBool = AtomicBool::new(false);

/// The picture was changed outside the shell: a broadcast or the registry watcher says so. Most
/// changes come through both, the later one is an echo.
pub(super) fn picture_changed_in_windows(session_hwnd: HWND) {
    let own = OWN_PICTURE_CHANGE_MS.load(Ordering::Relaxed);
    if is_echo_of_own_picture_change(now_millis(), own) {
        return;
    }
    OWN_PICTURE_CHANGE_MS.store(now_millis(), Ordering::Relaxed);
    if !glass_win_shell::wallpaper::just_set_a_picture() {
        PICTURE_SET_IN_WINDOWS.store(true, Ordering::Relaxed);
    }
    // Posted: a broadcast can arrive while a surface is busy, and the change would be lost for it.
    // SAFETY: posting has no memory preconditions; a dead window only fails.
    let posted = unsafe {
        PostMessageW(
            session_hwnd,
            WM_APP_WALLPAPER_CHANGING,
            WPARAM(0),
            LPARAM(0),
        )
    };
    if let Err(e) = posted {
        log_msg(LogLevel::Warn, "wallpaper", &format!("not followed: {e}"));
    }
}

/// "Accent from wallpaper" for a picture set in Windows. Call when the change is over: Windows names
/// the new file late.
pub(super) fn follow_windows_wallpaper_accent(
    wallpaper: &glass_core::WallpaperConfig,
    session_hwnd: HWND,
) {
    if !PICTURE_SET_IN_WINDOWS.swap(false, Ordering::Relaxed)
        || !wallpaper.auto_accent_from_wallpaper
    {
        return;
    }
    let notify_hwnd = session_hwnd.0 as isize;
    let spawned = std::thread::Builder::new()
        .name("glass-wp-accent".into())
        .spawn(move || {
            let Some(rgb) = glass_win_shell::wallpaper::accent_of_windows_wallpaper() else {
                return;
            };
            if let Ok(mut pending) = PENDING_WALLPAPER_APPLIED.lock() {
                // A picture of ours that came meanwhile brings its own accent.
                pending.get_or_insert((None, Some(rgb)));
            }
            // SAFETY: posting has no memory preconditions; a dead window only fails.
            let posted = unsafe {
                PostMessageW(
                    HWND(notify_hwnd as *mut _),
                    WM_APP_WALLPAPER_APPLIED,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
            if let Err(e) = posted {
                log_msg(LogLevel::Warn, "wallpaper", &format!("accent lost: {e}"));
            }
        });
    if let Err(e) = spawned {
        log_msg(LogLevel::Warn, "wallpaper", &format!("no thread: {e}"));
    }
}

/// The accent of a picture set in Windows goes into the open Settings at once: the command queue
/// waits until they close.
pub(super) fn put_accent_into_open_settings() {
    if glass_settings_ui::open_settings_config().is_none() {
        return;
    }
    let accent = PENDING_WALLPAPER_APPLIED
        .lock()
        .ok()
        .and_then(|mut pending| pending.take_if(|(path, _)| path.is_none()))
        .and_then(|(_, accent)| accent);
    if let Some(rgb) = accent {
        glass_settings_ui::change_open_settings_config(move |cfg| {
            glass_settings_ui::set_accent(&mut cfg.theme, rgb);
        });
    }
}

/// Milliseconds of the last picture change that we started and already followed.
pub(super) static OWN_PICTURE_CHANGE_MS: AtomicU64 = AtomicU64::new(0);

pub(super) fn is_echo_of_own_picture_change(now_ms: u64, own_ms: u64) -> bool {
    own_ms != 0 && now_ms.saturating_sub(own_ms) < glass_gfx::WALLPAPER_FOLLOW_MS as u64
}

pub(super) fn spawn_bg_wallpaper_apply(
    src: std::path::PathBuf,
    fit: glass_core::WallpaperFit,
    dim_pct: u8,
    blur_pct: u8,
    auto_accent: bool,
    notify_hwnd: isize,
) {
    let _ = std::thread::Builder::new()
        .name("glass-wp-bg".into())
        .spawn(move || {
            let Ok(eff_path) =
                glass_win_shell::prepare_wallpaper_for_apply(&src, dim_pct, blur_pct)
            else {
                return;
            };
            // The surfaces change together with the picture, not after it.
            glass_win_shell::wallpaper::expect_wallpaper(&eff_path);
            let changing = unsafe {
                windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    HWND(notify_hwnd as *mut _),
                    WM_APP_WALLPAPER_CHANGING,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
            if let Err(e) = changing {
                log_msg(
                    LogLevel::Warn,
                    "wallpaper",
                    &format!("cannot tell the shell: {e}"),
                );
            }
            if glass_win_shell::apply_wallpaper_picture(&eff_path, None, fit).is_ok() {
                let accent = if auto_accent {
                    glass_win_shell::extract_accent_from_wallpaper_file(&src).map(|(rgb, _)| rgb)
                } else {
                    None
                };
                if let Ok(mut g) = PENDING_WALLPAPER_APPLIED.lock() {
                    *g = Some((Some(src.to_string_lossy().to_string()), accent));
                }
                if notify_hwnd != 0 {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                            HWND(notify_hwnd as *mut _),
                            WM_APP_WALLPAPER_APPLIED,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
        });
}
