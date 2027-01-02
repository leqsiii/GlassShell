//! Notification bridge and the standalone Island.

use super::*;

/// The one rule for both halves of a bridged toast: whether GlassShell will draw its own banner.
/// The native popup may be hidden only when this is `true`, or the notification is never seen.
pub(super) fn will_show_app_banner(
    cfg: &glass_core::NotificationConfig,
    dnd: bool,
    banner_monitor_fullscreen: bool,
    foreground_fullscreen: bool,
) -> bool {
    cfg.enabled
        && cfg.show_windows_banners
        && !dnd
        // The banner host hides itself over a fullscreen game whatever `game_silence` says.
        && !banner_monitor_fullscreen
        && !(cfg.game_silence && foreground_fullscreen)
}

pub(super) fn sync_notification_bridge(
    cfg: &AppConfig,
    notif_bridge: &mut Option<NotificationBridgeService>,
    session_hwnd: HWND,
    _island_active: bool,
) {
    let want_bridge = cfg.notifications.enabled && cfg.notifications.windows_bridge_enabled;
    if want_bridge && notif_bridge.is_none() {
        *notif_bridge = NotificationBridgeService::start_if_available(
            session_hwnd.0 as isize,
            WM_APP_NOTIF_BRIDGE_UPDATE,
        );
    } else if !want_bridge {
        *notif_bridge = None;
        clear_app_notification_banners();
    }
    NOTIF_BRIDGE_ACTIVE.store(notif_bridge.is_some(), Ordering::Release);
    set_win_n_enabled(notif_bridge.is_some(), session_hwnd.0 as isize);
    // Channel 2 (App & OS notifications) ALWAYS routes to the top-right Glass Banner stack
    // when enabled, so native toast suppression follows `show_windows_banners` cleanly.
    if let Some(ref bridge) = notif_bridge {
        bridge.set_suppress_native(cfg.notifications.show_windows_banners);
    }
    if !cfg.notifications.enabled {
        destroy_notification_banners();
    } else if !cfg.notifications.show_windows_banners {
        clear_app_notification_banners();
    }
}

pub(super) fn glass_island_effective_active(
    cfg: &AppConfig,
    topbar_present: bool,
    standalone_present: bool,
) -> bool {
    cfg.topbar.glass_island_enabled
        && match cfg.topbar.glass_island.mode {
            GlassIslandMode::TopBarNotch => cfg.topbar.enabled && topbar_present,
            GlassIslandMode::StandaloneTop | GlassIslandMode::StandaloneBottom => {
                standalone_present
            }
        }
}

pub(super) fn create_standalone_island(cfg: &AppConfig) -> Option<StandaloneIslandController> {
    StandaloneIslandController::create(
        cfg.clone(),
        Box::new(|act| match act {
            StandaloneIslandAction::OpenSettings => push_cmd(ShellCommand::OpenSettings),
            StandaloneIslandAction::OpenSpotlight => {
                push_cmd(ShellCommand::OpenSpotlight { by_key: false })
            }
            StandaloneIslandAction::OpenControlCenter => {
                push_cmd(ShellCommand::OpenControlCenter { page: 0 })
            }
            StandaloneIslandAction::SetDarkMode(dark) => {
                let mut cfg = held_config(ConfigHolder::Island);
                cfg.apply_explicit_dark_mode(dark);
                show_theme_behind_popup(&cfg);
                config_changed(ConfigHolder::Island, cfg);
            }
            StandaloneIslandAction::OpenWidgets => push_cmd(ShellCommand::OpenWidgetGallery),
            StandaloneIslandAction::OpenSystemMenu => push_cmd(ShellCommand::ToggleSystemLogoMenu),
            StandaloneIslandAction::OpenCalendar => push_cmd(ShellCommand::OpenCalendarFlyout),
            StandaloneIslandAction::SwitchIslandMode(mode) => {
                push_cmd(ShellCommand::SwitchIslandMode(mode))
            }
            StandaloneIslandAction::ToggleTopBar => push_cmd(ShellCommand::ToggleTopBarEnabled),
            StandaloneIslandAction::NotificationClick(id) => {
                if let Some(n) = glass_win_shell::latest_notifications_snapshot()
                    .into_iter()
                    .find(|n| n.id == id)
                {
                    let _ = open_notification_target(
                        &n.app_name,
                        &n.aumid,
                        &n.title,
                        &n.body,
                        n.launch_arg.as_deref(),
                        open_notification_panel,
                    );
                } else {
                    open_notification_panel();
                }
            }
        }),
    )
    .map_err(|e| log_create_error("Island", &e))
    .ok()
}

/// A part of the shell that cannot be created is left out, and the log says which one and why.
pub(super) fn log_create_error(part: &str, error: &dyn std::fmt::Debug) {
    log_msg(
        LogLevel::Error,
        "startup",
        &format!("{part} was not created: {error:?}"),
    );
}

pub(super) fn sync_standalone_island(
    slot: &mut Option<StandaloneIslandController>,
    cfg: &AppConfig,
    power_paused: bool,
) {
    let want_standalone = cfg.topbar.glass_island_enabled
        && cfg.topbar.glass_island.mode != GlassIslandMode::TopBarNotch;
    if want_standalone {
        if let Some(ref isl) = slot {
            isl.apply_config(cfg.clone());
            isl.set_suspended(power_paused);
        } else {
            let created = create_standalone_island(cfg);
            if let Some(ref isl) = created {
                isl.set_suspended(power_paused);
            }
            *slot = created;
        }
    } else {
        *slot = None;
    }
    set_glass_island_config_snapshot(cfg.topbar.glass_island.clone());
    set_glass_island_standalone_active(slot.is_some());
}
