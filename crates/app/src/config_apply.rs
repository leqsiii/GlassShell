//! Pushes a changed config to every part of the shell.

use super::*;

/// The Dock, the TopBar and the widgets each keep a copy of the whole config and send that whole
/// copy back when the user changes something in them. So every change goes to all of them, also a
/// change that one of them does not show: a stale copy undoes it (a pin lost from the Dock).
pub(super) fn sync_config_copies(
    cfg: &AppConfig,
    dock: &DockController,
    topbar: &Option<TopBarController>,
    widgets: &Option<WidgetsController>,
) {
    note_shared_config(cfg);
    dock.apply_config(cfg.clone());
    if let Some(tb) = topbar {
        tb.apply_config(cfg.clone());
    }
    if let Some(w) = widgets {
        w.apply_config(cfg.clone());
    }
}

pub(super) fn apply_shell_config_diff(
    current: &mut AppConfig,
    next: AppConfig,
    diff: &ConfigChangeSet,
    powertools: &mut PowerToolsManager,
    dock: &DockController,
    topbar: &Option<TopBarController>,
    standalone_island: &mut Option<StandaloneIslandController>,
    widgets: &Option<WidgetsController>,
    notif_bridge: &mut Option<NotificationBridgeService>,
    session_hwnd: HWND,
    power_paused: bool,
) {
    if !diff.any() {
        return;
    }
    let prev_awake = current.powertools.awake;
    let prev_dark = current.theme.dark_mode;
    *current = next;
    let mut light_switch_changed_theme = false;

    if diff.privacy {
        set_log_level(if current.privacy.diagnostic_mode {
            LogLevel::Debug
        } else {
            current.privacy.log_level
        });
    }
    if diff.performance {
        sync_performance_runtime(current);
    }
    if diff.animations {
        sync_motion(&current.animations, is_os_reduced_motion_enabled());
    }
    if diff.general || diff.animations {
        glass_win_shell::set_haptics_enabled(
            current.general.haptics_enabled && !is_os_reduced_motion_enabled(),
        );
    }
    if diff.general {
        set_win_key_menu_enabled(current.general.win_key_opens_menu, session_hwnd.0 as isize);
        sync_spotlight_hotkey(current.general.spotlight_enabled, session_hwnd);
    }
    if diff.notifications {
        sync_volume_hotkeys(current.notifications.enabled, session_hwnd);
    }
    if diff.topbar {
        set_win_p_enabled(current.topbar.enabled, session_hwnd.0 as isize);
    }
    if diff.powertools {
        powertools.apply_config(current.powertools.clone());
        sync_light_switch_timer(session_hwnd_from_guard(), current.powertools.light_switch);
        let lang = detect_os_lang(&current.general.language);
        if current.powertools.awake != prev_awake && current.notifications.enabled {
            let msg = if current.powertools.awake {
                lang.t("pt.awake_on")
            } else {
                lang.t("pt.awake_off")
            };
            let eff_theme = effective_theme_for(current);
            let _ = emit_system_status(StatusNoticePayload {
                kind: StatusEventKind::Power,
                title: msg,
                subtitle: "",
                dwell_ms: 2_200,
                theme: &eff_theme,
                rtl: lang.is_rtl(),
                suppressed: false,
            });
        }
        if current.powertools.light_switch
            && current.theme.resolved_mode() == glass_core::ThemeMode::Schedule
        {
            if let Some(desired_dark) = powertools.check_light_switch(current.theme.dark_mode) {
                if current.apply_light_switch_if_scheduled(desired_dark) {
                    let _ = current.save();
                    light_switch_changed_theme = true;
                }
            }
        }
    }
    sync_live_powertools_state(current);
    let theme_flips = theme_flips_on_screen(current.theme.dark_mode, prev_dark);
    if theme_flips && !power_paused {
        cover_screen_for_theme_change();
    }
    // The new wallpaper arrives later and lets the picture go then.
    let mut wallpaper_pending = false;
    sync_config_copies(current, dock, topbar, widgets);
    sync_standalone_island(standalone_island, current, power_paused);
    if diff.wallpaper || theme_flips || light_switch_changed_theme {
        sync_wallpaper_slideshow_timer(session_hwnd, current);
        if diff.wallpaper {
            glass_win_shell::clear_top_color_cache();
            if let Some(ref tb) = topbar {
                tb.refresh_adaptive_color();
            }
        }
        // Dynamic Day / Night wallpaper pair switching (event-driven, zero polling).
        if theme_flips || light_switch_changed_theme {
            wallpaper_pending = apply_day_night_wallpaper(current, session_hwnd);
        }
    }
    if theme_flips && !wallpaper_pending {
        glass_gfx::theme_fade::release();
    }
    let lang = detect_os_lang(&current.general.language);
    let island_active =
        glass_island_effective_active(current, topbar.is_some(), standalone_island.is_some());
    let eff_theme = effective_theme_for(current);
    set_notification_routing_config(
        current.notifications.enabled,
        current.notifications.show_windows_banners,
        current.notifications.banner_position,
        &eff_theme,
        lang.is_rtl(),
        lang,
    );
    if diff.notifications || diff.topbar || diff.affects_glass_island() {
        sync_notification_bridge(current, notif_bridge, session_hwnd, island_active);
    }
    if diff.theme
        || diff.notifications
        || diff.general
        || diff.battery
        || diff.performance
        || diff.powertools
        || light_switch_changed_theme
    {
        update_notification_banner_style(
            current.notifications.banner_position,
            &eff_theme,
            lang.is_rtl(),
        );
        sync_spaces_snap_config(&glass_core::SpacesStore::load(), &eff_theme, lang);
    }
    if diff.dock || diff.topbar || diff.affects_glass_island() {
        set_glass_island_top_clearance(
            if current.topbar.enabled && !current.topbar.reserve_work_area {
                current.topbar.height
            } else {
                0.0
            },
        );
        set_glass_island_dock_clearance(dock.current_bottom_clearance_dip());
    }
    if diff.affects_glass_island()
        || diff.notifications
        || diff.theme
        || diff.general
        || diff.battery
        || diff.performance
        || light_switch_changed_theme
    {
        apply_glass_island_config(
            island_active,
            &eff_theme,
            lang.is_rtl(),
            current.topbar.clock_24h,
        );
        set_layout_change_callback(Some(Box::new(|| {
            push_cmd(ShellCommand::RefreshTopBarStatus);
            wake_main_loop();
        })));
        apply_layout_indicator_config(LayoutIndicatorConfig {
            flash_enabled: current.notifications.layout_flash_enabled,
            switch_assist: current.general.layout_switch_assist,
            show_over_fullscreen: current.notifications.layout_always_on_top,
            hide_fullscreen: current.notifications.layout_hide_fullscreen,
            glass_island_enabled: island_active && current.topbar.glass_island.show_layout_flash,
            banner_position: current.notifications.banner_position,
            theme: eff_theme,
            rtl: lang.is_rtl(),
        });
    }
}
