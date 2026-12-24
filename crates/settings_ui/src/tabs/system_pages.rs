//! General, Performance, Battery, PowerTools, Notifications and the top of Privacy & Data.

use super::minis::*;
use super::*;

pub(super) fn render_general(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let lang = p.lang;
    let t = |key: &'static str| lang.t(key);
    let th = toggle_row_h(p.tokens);
    let cfg = &p.st.config;

    render_language(p, controls, y);

    section_heading(p, y, t("set.sec_startup"));
    let mut g = InsetGroup::begin(p, *y, th * 3.0);
    group_toggle_row(
        &mut g,
        p,
        y,
        "general.autostart",
        t("common.autostart"),
        "",
        p.st.autostart_enabled,
        ControlAction::ToggleAutostart,
        controls,
    );
    group_toggle_row(
        &mut g,
        p,
        y,
        "general.confirm_destructive",
        t("set.confirm_destructive"),
        "",
        cfg.general.confirm_destructive_actions,
        ControlAction::ToggleConfirmDestructive,
        controls,
    );
    group_toggle_row(
        &mut g,
        p,
        y,
        "general.layout_assist",
        t("set.layout_assist"),
        t("set.layout_assist_desc"),
        cfg.general.layout_switch_assist,
        ControlAction::ToggleLayoutSwitchAssist,
        controls,
    );
    g.end(p, y);

    section_heading(p, y, t("set.sec_launch"));
    // The entry would stay in the registry after Windows removes the package.
    let desktop_menu = !p.st.store_package;
    if !desktop_menu {
        p.note_setting_y("general.desktop_context_menu", *y);
    }
    let mut g = InsetGroup::begin(p, *y, th * if desktop_menu { 4.0 } else { 3.0 });
    let target = cfg
        .general
        .win_key_opens_menu
        .then_some(cfg.general.win_key_target);
    let items = [
        ("Windows", None),
        (t("start.title"), Some(WinKeyTarget::Start)),
        ("Launchpad", Some(WinKeyTarget::Launchpad)),
        (t("start.opt_menu"), Some(WinKeyTarget::Menu)),
    ]
    .map(|(label, w)| (label, target == w, ControlAction::SetWinKeyTarget(w)));
    let title = t("start.win_key");
    group_choice_row(
        &mut g,
        p,
        y,
        Some("general.win_key_menu"),
        title,
        &items,
        controls,
    );
    for (id, title, desc, on, action) in [
        (
            "general.spotlight",
            "set.spotlight_title",
            "set.spotlight_desc",
            cfg.general.spotlight_enabled,
            ControlAction::ToggleSpotlight,
        ),
        (
            "general.launchpad",
            "set.launchpad_title",
            "set.launchpad_desc",
            cfg.general.launchpad_enabled,
            ControlAction::ToggleLaunchpad,
        ),
        (
            "general.desktop_context_menu",
            "set.desktop_ctx_title",
            "set.desktop_ctx_desc",
            p.st.desktop_context_menu_enabled,
            ControlAction::ToggleDesktopContextMenu,
        ),
    ]
    .into_iter()
    .take(if desktop_menu { 3 } else { 2 })
    {
        group_toggle_row(
            &mut g,
            p,
            y,
            id,
            lang.t(title),
            lang.t(desc),
            on,
            action,
            controls,
        );
    }
    g.end(p, y);

    section_heading(p, y, t("set.widgets_section"));
    let on = cfg.widgets.enabled;
    let mut g = InsetGroup::begin(p, *y, th * if on { 2.0 } else { 1.0 });
    group_toggle_row(
        &mut g,
        p,
        y,
        "general.widgets_enabled",
        t("set.widgets_enable"),
        "",
        on,
        ControlAction::ToggleWidgetsEnabled,
        controls,
    );
    if on {
        let open = (t("common.open_verb"), ControlAction::OpenWidgetGallery);
        group_action_row(&mut g, p, y, t("wp.sec_gallery"), "", Some(open), controls);
    }
    g.end(p, y);

    render_requirements(p, controls, y);

    p.note_setting_y("general.reset_defaults", *y);
    button_row(
        p,
        y,
        &[
            (
                t("setup.rerun"),
                ControlAction::RunFirstRunSetup,
                ButtonVariant::Secondary,
            ),
            (
                t("common.reset_defaults"),
                ControlAction::ResetDefaults,
                ButtonVariant::Danger,
            ),
        ],
        controls,
    );
}

/// What Windows must have switched on. A row is a switch when we can change it ourselves.
fn render_requirements(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let lang = p.lang;
    let state = system_state();
    let store = p.st.store_package;
    section_heading(p, y, lang.t("req.title"));
    p.note_setting_y("general.requirements", *y);
    let mut g = InsetGroup::begin(p, *y, toggle_row_h(p.tokens) * 4.0);
    for (id, title, desc, on, action) in [
        (
            "general.win_transparency",
            "req.transparency",
            "req.transparency_desc",
            state.transparency,
            ControlAction::ToggleSystemTransparency,
        ),
        (
            "general.win_animations",
            "req.animations",
            "req.animations_desc",
            state.animations,
            ControlAction::ToggleSystemAnimations,
        ),
    ] {
        if store && matches!(action, ControlAction::ToggleSystemTransparency) {
            continue;
        }
        group_toggle_row(
            &mut g,
            p,
            y,
            id,
            lang.t(title),
            lang.t(desc),
            on,
            action,
            controls,
        );
    }
    // The Store package cannot write the transparency switch, so it only leads there.
    if store {
        p.note_setting_y("general.win_transparency", *y);
    }
    let transparency = store.then_some((
        state.transparency,
        "req.transparency",
        "req.transparency_desc",
        "ms-settings:personalization-colors",
    ));
    // These two are changed by Windows itself: one needs its own rights, the other erases
    // history when switched off.
    let in_windows = [
        (
            state.search_service,
            "req.search",
            "req.search_desc",
            "services.msc",
        ),
        (
            state.recent_history,
            "req.recent",
            "req.recent_desc",
            "ms-settings:personalization-start",
        ),
    ];
    for (ok, title, desc, page) in transparency.into_iter().chain(in_windows) {
        let open = lang.t("common.open_verb");
        let label = if ok {
            format!("\u{2713} {open}")
        } else {
            open.to_string()
        };
        let action = Some((label.as_str(), ControlAction::OpenSystemPage(page)));
        group_action_row(&mut g, p, y, lang.t(title), lang.t(desc), action, controls);
    }
    g.end(p, y);
}

pub(super) fn render_performance(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let lang = p.lang;
    let t = |key: &'static str| lang.t(key);
    let cfg = &p.st.config;
    let th = toggle_row_h(p.tokens);
    let profile = cfg.performance.profile;
    let summary = match profile {
        PerformanceProfile::LowResource => t("perf.low_summary"),
        PerformanceProfile::Balanced => t("perf.balanced_summary"),
        PerformanceProfile::HighQuality => t("perf.high_summary"),
    };
    let mut g = InsetGroup::begin(p, *y, tiles_row_h() + info_row_h(p.tokens));
    let items = [
        (t("perf.low"), PerformanceProfile::LowResource),
        (t("perf.balanced"), PerformanceProfile::Balanced),
        (t("perf.high"), PerformanceProfile::HighQuality),
    ]
    .map(|(label, v)| (label, profile == v, ControlAction::SetPerfProfile(v)));
    group_tiles_row(&mut g, p, y, "perf.profile", &items, controls, profile_tile);
    group_info_row(&mut g, p, y, None, summary, "", false);
    g.end(p, y);

    section_heading(p, y, t("set.sec_hardware"));
    let hw = &p.st.hardware;
    let mut g = InsetGroup::begin(p, *y, th * 2.0 + info_row_h(p.tokens));
    group_toggle_row(
        &mut g,
        p,
        y,
        "perf.gpu",
        t("perf.gpu_title"),
        t("perf.gpu_desc"),
        cfg.performance.hardware_acceleration,
        ControlAction::ToggleHardwareAccel,
        controls,
    );
    let (kind, bat) = (SliderKind::CacheLimitMb, &p.st.battery);
    group_slider_row(
        &mut g,
        p,
        y,
        "perf.cache_limit",
        t("perf.cache_limit"),
        "",
        kind,
        cfg,
        bat,
        sliders,
    );
    let gpu = if hw.is_software_warp_only {
        format!("{} · WARP", hw.gpu_name)
    } else {
        hw.gpu_name.clone()
    };
    let ram = format!(
        "{:.0} / {:.0} GB RAM · {} CPU",
        hw.avail_ram_mb as f32 / 1024.0,
        hw.total_ram_mb as f32 / 1024.0,
        hw.logical_cores
    );
    group_info_row(&mut g, p, y, None, &gpu, &ram, false);
    g.end(p, y);
}

pub(super) fn render_battery(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let lang = p.lang;
    let t = |key: &'static str| lang.t(key);
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let th = toggle_row_h(p.tokens);
    const CHARGE_H: f32 = 26.0;

    let mode_items = [
        (t("bat.power_saver"), PowerMode::PowerSaver),
        (t("perf.balanced"), PowerMode::Balanced),
        (t("tab.performance"), PowerMode::HighPerformance),
    ]
    .map(|(label, m)| (label, bat.power_mode == m, ControlAction::SetPowerMode(m)));

    if !bat.present {
        // A desktop PC has no battery settings.
        let mut g = InsetGroup::begin(p, *y, th * 2.0);
        let title = t("set.sec_power_mode");
        group_choice_row(
            &mut g,
            p,
            y,
            Some("bat.power_mode"),
            title,
            &mode_items,
            controls,
        );
        group_toggle_row(
            &mut g,
            p,
            y,
            "bat.keep_awake",
            t("pt_cfg.awake_title"),
            t("pt_cfg.awake_desc"),
            cfg.powertools.awake,
            ControlAction::TogglePtAwake,
            controls,
        );
        g.end(p, y);
        return;
    }

    let status = if bat.is_charging {
        format!("{}% · {}", bat.percent, t("bat.charging_ac"))
    } else if let Some(secs) = bat.remaining_secs {
        let m = secs / 60;
        format!("{}% · ~{}h {:02}m", bat.percent, m / 60, m % 60)
    } else {
        format!("{}% · {}", bat.percent, t("bat.on_battery"))
    };
    let status_h = 34.0 + CHARGE_H;
    let mut g = InsetGroup::begin(p, *y, status_h + th);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + status_h,
    };
    g.divider_if_needed(p, *y);
    if p.is_visible(row) {
        let pad = p.tokens.metrics.card_padding;
        let line = D2D_RECT_F {
            left: row.left + pad,
            top: row.top + 10.0,
            right: row.right - pad,
            bottom: row.top + 30.0,
        };
        let body = p.tokens.typography.body;
        let lead = TextAlign::Leading;
        draw_text_line(
            p.st,
            &status,
            body,
            FontWeight::SemiBold,
            lead,
            p.rtl,
            line,
            p.tokens.text,
        );
        let bar = D2D_RECT_F {
            top: row.top + 38.0,
            bottom: row.top + 48.0,
            ..line
        };
        draw_charge_bar(p, bar, bat);
    }
    *y += status_h;
    p.note_setting_y("bat.power_mode_seg", *y);
    let title = t("set.sec_power_mode");
    group_choice_row(
        &mut g,
        p,
        y,
        Some("bat.power_mode"),
        title,
        &mode_items,
        controls,
    );
    g.end(p, y);

    section_heading(p, y, t("bat.sec_saver"));
    let mut g = InsetGroup::begin(p, *y, th * 3.0);
    let kind = SliderKind::BatterySaverThreshold;
    group_slider_row(
        &mut g,
        p,
        y,
        "bat.saver_threshold",
        t("bat.saver_threshold"),
        "",
        kind,
        cfg,
        bat,
        sliders,
    );
    group_toggle_row(
        &mut g,
        p,
        y,
        "bat.reduce_blur",
        t("bat.reduce_blur"),
        "",
        cfg.battery.reduce_effects_on_battery_saver,
        ControlAction::ToggleBatReduceEffects,
        controls,
    );
    let kind = SliderKind::LowBatteryAlertPct;
    group_slider_row(
        &mut g,
        p,
        y,
        "bat.low_alert",
        t("bat.low_alert"),
        "",
        kind,
        cfg,
        bat,
        sliders,
    );
    g.end(p, y);

    section_heading(p, y, t("bat.on_battery"));
    let mut g = InsetGroup::begin(p, *y, th * 2.0);
    let kind = SliderKind::BatteryScreenTimeout;
    group_slider_row(
        &mut g,
        p,
        y,
        "bat.screen_off",
        t("bat.screen_off"),
        "",
        kind,
        cfg,
        bat,
        sliders,
    );
    let kind = SliderKind::BatterySleepTimeout;
    group_slider_row(
        &mut g,
        p,
        y,
        "bat.sleep",
        t("bat.sleep"),
        "",
        kind,
        cfg,
        bat,
        sliders,
    );
    g.end(p, y);

    button_row(
        p,
        y,
        &[
            (
                t("bat.health_report"),
                ControlAction::GenerateBatteryReport,
                ButtonVariant::Secondary,
            ),
            (
                t("bat.win_power"),
                ControlAction::OpenWinPowerSettings,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );
}

pub(super) fn render_powertools(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let lang = p.lang;
    let t = |key: &'static str| lang.t(key);
    let pt = &p.st.config.powertools;
    let th = toggle_row_h(p.tokens);
    let alt_tab = format!("{} (Alt+Tab)", t("pt_cfg.alt_tab_title"));

    type Tool<'a> = (&'static str, &'a str, &'static str, bool, ControlAction);
    let windows: [Tool; 7] = [
        (
            "pt.alt_tab",
            &alt_tab,
            "pt_cfg.alt_tab_desc",
            pt.alt_tab_switcher,
            ControlAction::TogglePtAltTab,
        ),
        (
            "pt.fancy_zones",
            t("pt_cfg.fancy_zones_title"),
            "pt_cfg.fancy_zones_desc",
            pt.fancy_zones,
            ControlAction::TogglePtFancyZones,
        ),
        (
            "pt.center_window",
            t("pt_cfg.center_window_title"),
            "pt_cfg.center_window_desc",
            pt.center_window,
            ControlAction::TogglePtCenterWindow,
        ),
        (
            "pt.always_on_top",
            t("pt_cfg.aot_title"),
            "pt_cfg.aot_desc",
            pt.always_on_top,
            ControlAction::TogglePtAlwaysOnTop,
        ),
        (
            "pt.grab_move",
            t("pt_cfg.alt_drag_title"),
            "pt_cfg.alt_drag_desc",
            pt.grab_and_move,
            ControlAction::TogglePtGrabMove,
        ),
        (
            "pt.window_hopper",
            t("pt_cfg.hopper_title"),
            "pt_cfg.hopper_desc",
            pt.window_hopper,
            ControlAction::TogglePtWindowHopper,
        ),
        (
            "pt.quick_look",
            t("pt_cfg.quick_look_title"),
            "pt_cfg.quick_look_desc",
            pt.quick_look,
            ControlAction::TogglePtQuickLook,
        ),
    ];
    let screen: [Tool; 4] = [
        (
            "pt.color_picker",
            t("pt_cfg.color_picker_title"),
            "pt_cfg.color_picker_desc",
            pt.color_picker,
            ControlAction::TogglePtColorPicker,
        ),
        (
            "pt.screen_ruler",
            t("pt_cfg.ruler_title"),
            "pt_cfg.ruler_desc",
            pt.screen_ruler,
            ControlAction::TogglePtScreenRuler,
        ),
        (
            "pt.power_display",
            t("pt_cfg.ddc_title"),
            "pt_cfg.ddc_desc",
            pt.power_display,
            ControlAction::TogglePtPowerDisplay,
        ),
        (
            "pt.awake",
            t("pt_cfg.awake_title"),
            "pt_cfg.awake_desc",
            pt.awake,
            ControlAction::TogglePtAwake,
        ),
    ];
    let clipboard: [Tool; 2] = [
        (
            "pt.clipboard_history",
            t("pt_cfg.clipboard_history_title"),
            "pt_cfg.clipboard_history_desc",
            pt.clipboard_history,
            ControlAction::TogglePtClipboardHistory,
        ),
        (
            "pt.plain_paste",
            t("pt_cfg.plain_paste_title"),
            "pt_cfg.plain_paste_desc",
            pt.plain_text_paste,
            ControlAction::TogglePtPlainPaste,
        ),
    ];
    for (heading, tools) in [
        ("pt_cfg.sec_windows", &windows[..]),
        ("pt_cfg.sec_screen", &screen[..]),
        ("pt_cfg.sec_clipboard", &clipboard[..]),
    ] {
        section_heading(p, y, lang.t(heading));
        let link = heading == "pt_cfg.sec_screen";
        let rows = tools.len() as f32 + if link { 1.0 } else { 0.0 };
        let mut g = InsetGroup::begin(p, *y, th * rows);
        g.lead = LEAD_ROOM;
        for (id, title, desc, on, action) in tools {
            let top = *y;
            group_toggle_row_keycap(
                &mut g,
                p,
                y,
                id,
                title,
                lang.t(desc),
                *on,
                action.clone(),
                controls,
            );
            draw_tool_lead(p, top, id);
        }
        if link {
            // The schedule itself lives in Appearance; this row leads there.
            let top = *y;
            let action = ControlAction::OpenThemeScheduleLink;
            group_link_row(
                &mut g,
                p,
                y,
                "pt.light_switch",
                t("pt_cfg.light_switch_title"),
                t("pt_cfg.light_switch_where"),
                action,
                controls,
            );
            draw_tool_lead(p, top, "pt.light_switch");
        }
        g.end(p, y);
    }

    let pause = if is_clipboard_paused() {
        t("pt_cfg.clip_resume")
    } else {
        t("pt_cfg.clip_pause_5m")
    };
    p.note_setting_y("pt.clear_clipboard", *y);
    let clear = t("spot.cmd_clear_clipboard");
    button_row(
        p,
        y,
        &[
            (
                pause,
                ControlAction::TogglePauseClipboard5m,
                ButtonVariant::Secondary,
            ),
            (
                clear,
                ControlAction::ClearClipboardHistory,
                ButtonVariant::Danger,
            ),
        ],
        controls,
    );
}

pub(super) fn render_notifications(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let lang = p.lang;
    let t = |key: &'static str| lang.t(key);
    let n = &p.st.config.notifications;
    let th = toggle_row_h(p.tokens);

    let mut g = InsetGroup::begin(p, *y, th * 4.0);
    group_toggle_row(
        &mut g,
        p,
        y,
        "notif.enabled",
        t("notif.enable"),
        "",
        n.enabled,
        ControlAction::ToggleNotifications,
        controls,
    );
    let items: Vec<(&str, bool, ControlAction)> = glass_core::NotificationBannerPosition::ALL
        .iter()
        .map(|&pos| {
            let action = ControlAction::SetNotifBannerPosition(pos);
            (lang.t(pos.i18n_key()), n.banner_position == pos, action)
        })
        .collect();
    let title = t("notif.banner_pos");
    group_choice_row(
        &mut g,
        p,
        y,
        Some("notif.banner_pos"),
        title,
        &items,
        controls,
    );
    group_toggle_row(
        &mut g,
        p,
        y,
        "notif.sounds",
        t("notif.sounds"),
        "",
        n.sounds_enabled,
        ControlAction::ToggleSounds,
        controls,
    );
    group_toggle_row(
        &mut g,
        p,
        y,
        "layout.always_on_top",
        t("layout.always_on_top"),
        t("layout.always_on_top_desc"),
        n.layout_always_on_top,
        ControlAction::ToggleLayoutAlwaysOnTop,
        controls,
    );
    g.end(p, y);

    section_heading(p, y, t("notif.sec_events"));
    let mut g = InsetGroup::begin(p, *y, th * 4.0);
    for (id, title, on, action) in [
        (
            "notif.media",
            "notif.media",
            n.media_toast,
            ControlAction::ToggleMediaToast,
        ),
        (
            "notif.battery",
            "notif.battery",
            n.battery_alerts,
            ControlAction::ToggleBatteryAlerts,
        ),
        (
            "layout.flash_enable",
            "layout.flash_enable",
            n.layout_flash_enabled,
            ControlAction::ToggleLayoutFlash,
        ),
        (
            "notif.updates",
            "notif.updates",
            n.update_notifications,
            ControlAction::ToggleUpdateNotifs,
        ),
    ] {
        group_toggle_row(&mut g, p, y, id, lang.t(title), "", on, action, controls);
    }
    g.end(p, y);

    section_heading(p, y, "Windows");
    let bridge = n.windows_bridge_enabled;
    let status_h = if bridge { info_row_h(p.tokens) } else { 0.0 };
    let mut g = InsetGroup::begin(p, *y, th * 2.0 + status_h);
    group_toggle_row(
        &mut g,
        p,
        y,
        "notif.bridge_enable",
        t("notif.bridge_enable"),
        t("notif.bridge_desc"),
        bridge,
        ControlAction::ToggleWinNotifBridge,
        controls,
    );
    group_toggle_row(
        &mut g,
        p,
        y,
        "notif.bridge_banners",
        t("notif.bridge_banners"),
        "",
        n.show_windows_banners,
        ControlAction::ToggleWinNotifBanners,
        controls,
    );
    if bridge {
        use glass_win_shell::NotificationBridgeStatus as Status;
        let active = |received: usize, last_app: Option<String>| {
            let mut text = format!("{received} {}", t("notif.bridge_received"));
            if let Some(app) = last_app.filter(|app| !app.is_empty()) {
                text.push_str(&format!(" · {}: {app}", t("notif.bridge_last")));
            }
            text
        };
        let label = match glass_win_shell::current_notification_bridge_status() {
            Status::ActivePortable {
                received, last_app, ..
            } => active(received, last_app),
            Status::NeedsAccess => t("notif.needs_access").to_string(),
            Status::Error(e) => e,
            Status::Disabled => active(0, None),
        };
        group_info_row(&mut g, p, y, None, t("notif.bridge_status"), &label, false);
    }
    g.end(p, y);

    button_row(
        p,
        y,
        &[
            (
                t("notif.test_btn"),
                ControlAction::SendTestNotification,
                ButtonVariant::Secondary,
            ),
            (
                t("notif.open_win_settings"),
                ControlAction::OpenWinNotifSettings,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );
}

/// Privacy, where the data lives and the safety net: everything above the list of files.
pub(super) fn render_privacy(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let lang = p.lang;
    let t = |key: &'static str| lang.t(key);
    let th = toggle_row_h(p.tokens);
    let info = info_row_h(p.tokens);
    let paths_info = paths::current_paths();

    let mut g = InsetGroup::begin(p, *y, info * 2.0);
    group_info_row(
        &mut g,
        p,
        y,
        None,
        t("priv.zero_telemetry"),
        t("priv.zero_telemetry_desc"),
        false,
    );
    let id = Some("general.watchdog");
    group_info_row(
        &mut g,
        p,
        y,
        id,
        t("set.watchdog_title"),
        t("set.watchdog_desc"),
        false,
    );
    g.end(p, y);

    section_heading(p, y, t("set.storage_mode"));
    let ro_h = if paths_info.portable_dir_readonly {
        info
    } else {
        0.0
    };
    let mut g = InsetGroup::begin(p, *y, th * 2.0 + ro_h);
    p.note_setting_y("general.portable", *y);
    let dir = paths_info.data_dir.display().to_string();
    let open = t("common.open_verb");
    let action = Some((open, ControlAction::OpenDataDir));
    group_action_row(
        &mut g,
        p,
        y,
        t(paths_info.mode_label_key()),
        &dir,
        action,
        controls,
    );
    if paths_info.portable_dir_readonly {
        let desc = t("set.portable_ro_desc");
        group_info_row(&mut g, p, y, None, t("set.portable_ro_title"), desc, false);
    }
    let dir = paths_info.exe_dir.display().to_string();
    let action = Some((
        open,
        ControlAction::OpenFootprintPath(paths_info.exe_dir.clone()),
    ));
    group_action_row(&mut g, p, y, t("fp.app_folder"), &dir, action, controls);
    g.end(p, y);

    let open = p.st.dev_diag_open;
    let log_level = p.st.config.privacy.log_level;
    let extra = if open { th * 2.0 } else { 0.0 };
    let mut g = InsetGroup::begin(p, *y, th * 2.0 + extra);
    let id = "priv.export_diag";
    p.note_setting_y(id, *y);
    let save = Some((t("common.save"), ControlAction::ExportDiagnostics));
    group_action_row(
        &mut g,
        p,
        y,
        t("priv.export_diag"),
        t("priv.export_diag_desc"),
        save,
        controls,
    );
    let title = t("settings.developer_diagnostics");
    group_disclosure_row(
        &mut g,
        p,
        y,
        title,
        open,
        ControlAction::ToggleDevDiagnostics,
        controls,
    );
    if open {
        let items = [
            ("log.off", LogLevel::Off),
            ("log.error", LogLevel::Error),
            ("log.warn", LogLevel::Warn),
            ("log.info", LogLevel::Info),
            ("log.debug", LogLevel::Debug),
        ]
        .map(|(key, l)| (lang.t(key), log_level == l, ControlAction::SetLogLevel(l)));
        let title = t("priv.log_level");
        group_choice_row(
            &mut g,
            p,
            y,
            Some("priv.log_level"),
            title,
            &items,
            controls,
        );
        group_toggle_row(
            &mut g,
            p,
            y,
            "priv.diag_mode",
            t("priv.diag_mode"),
            t("priv.diag_mode_desc"),
            p.st.config.privacy.diagnostic_mode,
            ControlAction::ToggleDiagnosticMode,
            controls,
        );
    } else {
        p.note_setting_y("priv.log_level", *y - th);
        p.note_setting_y("priv.diag_mode", *y - th);
    }
    g.end(p, y);
}
