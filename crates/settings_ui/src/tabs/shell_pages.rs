//! Pages for the parts of the shell: Displays, Dock, Windows taskbar, Top Bar and Glass Island.

use super::minis::*;
use super::*;

const SCREEN_MAP_H: f32 = 136.0;

/// The screens as Windows arranges them, each with the bar, Dock and Island it will show.
fn group_screen_map(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    monitors: &[MonitorDescriptor],
) {
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + SCREEN_MAP_H,
    };
    grp.divider_if_needed(p, *y);
    *y += SCREEN_MAP_H;
    if !p.is_visible(row) || monitors.is_empty() {
        return;
    }
    let min_x = monitors.iter().map(|m| m.rect.left).min().unwrap_or(0);
    let min_y = monitors.iter().map(|m| m.rect.top).min().unwrap_or(0);
    let max_x = monitors.iter().map(|m| m.rect.right).max().unwrap_or(1);
    let max_y = monitors.iter().map(|m| m.rect.bottom).max().unwrap_or(1);
    let pad = p.tokens.metrics.card_padding;
    let (span_x, span_y) = ((max_x - min_x).max(1) as f32, (max_y - min_y).max(1) as f32);
    let scale = ((row.right - row.left - 2.0 * pad) / span_x).min((SCREEN_MAP_H - 24.0) / span_y);
    let x0 = (row.left + row.right - span_x * scale) * 0.5;
    let y0 = (row.top + row.bottom - span_y * scale) * 0.5;
    let cfg = &p.st.config;
    let count = monitors.len();
    let tb = &cfg.topbar;
    let xs: Vec<i32> = monitors.iter().map(|m| m.rect.left).collect();
    let split = (tb.monitor_mode == TopBarMonitorMode::Split && count > 1)
        .then(|| topbar_split_screens(&xs, tb.split_left, tb.split_right));
    let bar_screen = resolve_topbar_primary_index(tb.monitor_mode, tb.monitor_index, count);
    let dock_screen =
        resolve_dock_monitor_index(cfg.dock.monitor_mode, cfg.dock.monitor_index, count);
    let follow = cfg.dock.monitor_mode == DockMonitorMode::Follow;
    let isl = &tb.glass_island;
    for (i, m) in monitors.iter().enumerate() {
        let tile = D2D_RECT_F {
            left: x0 + (m.rect.left - min_x) as f32 * scale + 2.0,
            top: y0 + (m.rect.top - min_y) as f32 * scale + 2.0,
            right: x0 + (m.rect.right - min_x) as f32 * scale - 2.0,
            bottom: y0 + (m.rect.bottom - min_y) as f32 * scale - 2.0,
        };
        preview_wallpaper(p, tile, p.tokens.radii.sm);
        let cx = (tile.left + tile.right) * 0.5;
        let w = tile.right - tile.left;
        let has_bar = match (split, tb.monitor_mode) {
            (Some((l, r)), _) => !topbar_zone_mask(tb.split_center, i, l, r).is_empty(),
            (None, TopBarMonitorMode::All) => true,
            _ => i == bar_screen,
        };
        let block = |left: f32, top: f32, right: f32, bottom: f32, a: f32| {
            let r = D2D_RECT_F {
                left,
                top,
                right,
                bottom,
            };
            fill_round(p, r, (bottom - top) * 0.5, color_with_alpha(WHITE, a));
        };
        if tb.enabled && has_bar {
            block(
                tile.left + 5.0,
                tile.top + 5.0,
                tile.right - 5.0,
                tile.top + 11.0,
                0.80,
            );
        }
        if cfg.dock.enabled && (follow || i == dock_screen) {
            // A Dock that follows the pointer is on one screen at a time.
            let a = if follow { 0.50 } else { 0.80 };
            block(
                cx - w * 0.2,
                tile.bottom - 14.0,
                cx + w * 0.2,
                tile.bottom - 5.0,
                a,
            );
        }
        let island_here = match isl.screen {
            IslandScreen::All => true,
            IslandScreen::Main => m.is_primary,
            IslandScreen::Screen(n) => usize::from(n) == i,
        };
        if tb.glass_island_enabled && island_here {
            let (top, bottom) = if isl.mode == GlassIslandMode::StandaloneBottom {
                (tile.bottom - 26.0, tile.bottom - 18.0)
            } else {
                (tile.top + 4.0, tile.top + 13.0)
            };
            let r = D2D_RECT_F {
                left: cx - w * 0.09,
                top,
                right: cx + w * 0.09,
                bottom,
            };
            fill_round(p, r, 4.5, BLACK);
        }
        preview_text(
            p,
            &(i + 1).to_string(),
            p.tokens.typography.title,
            FontWeight::Bold,
            TextAlign::Center,
            tile,
            WHITE,
        );
    }
}

/// Which screen shows what. The only place for it: Dock, Top Bar and Island link here by search.
pub(super) fn render_displays(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let lang = p.lang;
    let monitors = enumerate_monitors();
    let count = monitors.len();
    let tb = p.st.config.topbar.clone();
    let dock = p.st.config.dock.clone();
    let sm = p.st.config.start_menu.clone();
    let th = toggle_row_h(p.tokens);
    p.note_setting_y("general.displays", *y);
    if count < 2 {
        // No choice of a screen here, so search leads to the row that says why.
        for id in [
            "topbar.monitor",
            "dock.monitor",
            "start_menu.monitor",
            "general.dock_follow",
            "island.screen",
        ] {
            p.note_setting_y(id, *y);
        }
        let mut grp = InsetGroup::begin(p, *y, SCREEN_MAP_H + th);
        group_screen_map(&mut grp, p, y, &monitors);
        let (title, desc) = (lang.t("disp.title"), lang.t("disp.one"));
        group_action_row(&mut grp, p, y, title, desc, None, controls);
        grp.end(p, y);
        return;
    }
    let split = tb.monitor_mode == TopBarMonitorMode::Split;
    let rows =
        3.0 + if split { 3.0 } else { 0.0 } + if tb.glass_island_enabled { 1.0 } else { 0.0 };
    let screen = |i: usize| format!("{} {}", lang.t("monitor.display_n"), i + 1);
    let screens = || (0..count.min(8)).map(screen).collect::<Vec<_>>();

    let mut grp = InsetGroup::begin(p, *y, SCREEN_MAP_H + th * rows);
    group_screen_map(&mut grp, p, y, &monitors);

    let names = screens();
    let mut items: Vec<(&str, bool, ControlAction)> = [
        ("monitor.primary", TopBarMonitorMode::Primary),
        ("monitor.all", TopBarMonitorMode::All),
        ("disp.split", TopBarMonitorMode::Split),
    ]
    .into_iter()
    .map(|(key, mode)| {
        let action = ControlAction::SetTopBarMonitor(mode, 0);
        (lang.t(key), tb.monitor_mode == mode, action)
    })
    .collect();
    items.extend(names.iter().enumerate().map(|(i, name)| {
        let mode = TopBarMonitorMode::Specific;
        let on = tb.monitor_mode == mode && tb.monitor_index == i;
        (name.as_str(), on, ControlAction::SetTopBarMonitor(mode, i))
    }));
    let title = SettingsTab::TopBar.label(lang);
    group_choice_row(
        &mut grp,
        p,
        y,
        Some("topbar.monitor"),
        title,
        &items,
        controls,
    );

    if split {
        for (key, chosen, action) in [
            (
                "disp.left_part",
                tb.split_left,
                ControlAction::SetSplitLeft as fn(Option<usize>) -> ControlAction,
            ),
            (
                "disp.right_part",
                tb.split_right,
                ControlAction::SetSplitRight,
            ),
        ] {
            let mut items = vec![(lang.t("disp.auto"), chosen.is_none(), action(None))];
            items.extend(
                names
                    .iter()
                    .enumerate()
                    .map(|(i, name)| (name.as_str(), chosen == Some(i), action(Some(i)))),
            );
            group_choice_row(&mut grp, p, y, None, lang.t(key), &items, controls);
        }
        let items = [
            ("disp.left", SplitCenter::Left),
            ("disp.seam", SplitCenter::Seam),
            ("disp.right", SplitCenter::Right),
            ("monitor.all", SplitCenter::All),
        ]
        .map(|(key, place)| {
            let action = ControlAction::SetSplitCenter(place);
            (lang.t(key), tb.split_center == place, action)
        });
        group_choice_row(
            &mut grp,
            p,
            y,
            None,
            lang.t("disp.middle"),
            &items,
            controls,
        );
    }

    let mut items: Vec<(&str, bool, ControlAction)> = [
        ("monitor.primary", DockMonitorMode::Primary),
        ("island.screen_cursor", DockMonitorMode::Follow),
    ]
    .into_iter()
    .map(|(key, mode)| {
        let action = ControlAction::SetDockMonitor(mode, 0);
        (lang.t(key), dock.monitor_mode == mode, action)
    })
    .collect();
    items.extend(names.iter().enumerate().map(|(i, name)| {
        let mode = DockMonitorMode::Specific;
        let on = dock.monitor_mode == mode && dock.monitor_index == i;
        (name.as_str(), on, ControlAction::SetDockMonitor(mode, i))
    }));
    p.note_setting_y("general.dock_follow", *y);
    let title = SettingsTab::Dock.label(lang);
    group_choice_row(
        &mut grp,
        p,
        y,
        Some("dock.monitor"),
        title,
        &items,
        controls,
    );

    let mut items: Vec<(&str, bool, ControlAction)> = [
        ("monitor.primary", DockMonitorMode::Primary),
        ("island.screen_cursor", DockMonitorMode::Follow),
    ]
    .into_iter()
    .map(|(key, mode)| {
        let action = ControlAction::SetStartMenuMonitor(mode, 0);
        (lang.t(key), sm.monitor_mode == mode, action)
    })
    .collect();
    items.extend(names.iter().enumerate().map(|(i, name)| {
        let mode = DockMonitorMode::Specific;
        let on = sm.monitor_mode == mode && sm.monitor_index == i;
        (
            name.as_str(),
            on,
            ControlAction::SetStartMenuMonitor(mode, i),
        )
    }));
    let title = SettingsTab::StartMenu.label(lang);
    group_choice_row(
        &mut grp,
        p,
        y,
        Some("start_menu.monitor"),
        title,
        &items,
        controls,
    );

    if tb.glass_island_enabled {
        let isl = &tb.glass_island;
        let all = if isl.mode == GlassIslandMode::TopBarNotch {
            "island.screen_all"
        } else {
            "island.screen_cursor"
        };
        let mut items: Vec<(&str, bool, ControlAction)> = [
            (all, IslandScreen::All),
            ("monitor.primary", IslandScreen::Main),
        ]
        .into_iter()
        .map(|(key, s)| {
            (
                lang.t(key),
                isl.screen == s,
                ControlAction::SetIslandScreen(s),
            )
        })
        .collect();
        items.extend(names.iter().enumerate().map(|(i, name)| {
            let s = IslandScreen::Screen(i as u8);
            (
                name.as_str(),
                isl.screen == s,
                ControlAction::SetIslandScreen(s),
            )
        }));
        let title = SettingsTab::Island.label(lang);
        group_choice_row(
            &mut grp,
            p,
            y,
            Some("island.screen"),
            title,
            &items,
            controls,
        );
    } else {
        p.note_setting_y("island.screen", *y);
    }
    grp.end(p, y);
}

pub(super) fn render_dock(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let lang = p.lang;
    let t = |key: &'static str| lang.t(key);
    let th = toggle_row_h(p.tokens);
    let dock = &cfg.dock;

    let mut g = InsetGroup::begin(p, *y, th);
    group_toggle_row(
        &mut g,
        p,
        y,
        "dock.enable",
        t("dock_cfg.enable"),
        "",
        dock.enabled,
        ControlAction::ToggleDockEnabled,
        controls,
    );
    g.end(p, y);

    if !dock.enabled {
        render_windows_taskbar_section(p, controls, y);
    }

    section_heading(p, y, t("tab.appearance"));
    let sizes = [
        (
            "dock.icon_size",
            "dock_cfg.icon_size",
            SliderKind::DockIconSize,
        ),
        (
            "dock.max_icon_size",
            "dock_cfg.magnification",
            SliderKind::DockMaxIconSize,
        ),
        (
            "dock.mag_range",
            "dock_cfg.mag_radius",
            SliderKind::DockMagnifyRange,
        ),
        (
            "dock.spacing",
            "dock_cfg.spacing",
            SliderKind::DockIconSpacing,
        ),
    ];
    let mut g = InsetGroup::begin(p, *y, th * (sizes.len() as f32 + 1.0));
    for (id, title, kind) in sizes {
        group_slider_row(&mut g, p, y, id, lang.t(title), "", kind, cfg, bat, sliders);
    }
    group_segmented_row(
        &mut g,
        p,
        y,
        Some("dock.glint"),
        Some(t("dock.glint_title")),
        &[
            (
                t("common.off"),
                dock.cursor_glint == DockGlintStyle::Off,
                ControlAction::SetDockGlint(DockGlintStyle::Off),
            ),
            (
                t("dock.glint_halo"),
                dock.cursor_glint == DockGlintStyle::Halo,
                ControlAction::SetDockGlint(DockGlintStyle::Halo),
            ),
            (
                t("dock.glint_fade"),
                dock.cursor_glint == DockGlintStyle::Fade,
                ControlAction::SetDockGlint(DockGlintStyle::Fade),
            ),
        ],
        controls,
    );
    g.end(p, y);

    section_heading(p, y, t("settings.dock_visibility"));
    let vis = DockVisibility::from_config(dock);
    let hides = vis != DockVisibility::AlwaysShow;
    let rows = if hides { 6.0 } else { 2.0 };
    let mut g = InsetGroup::begin(p, *y, tiles_row_h() + th * rows);
    let items = [
        (t("dock.vis_always"), DockVisibility::AlwaysShow),
        (t("dock.vis_maximized"), DockVisibility::HideOverMaximized),
        (t("dock.vis_auto"), DockVisibility::AutoHide),
    ]
    .map(|(label, v)| (label, vis == v, ControlAction::SetDockVisibility(v)));
    group_tiles_row(
        &mut g,
        p,
        y,
        "dock.auto_hide",
        &items,
        controls,
        dock_visibility_tile,
    );
    if hides {
        group_toggle_row(
            &mut g,
            p,
            y,
            "dock.always_desktop",
            t("dock_cfg.show_desktop"),
            "",
            dock.always_show_on_desktop,
            ControlAction::ToggleAlwaysOnDesktop,
            controls,
        );
        group_slider_row(
            &mut g,
            p,
            y,
            "dock.reveal_width",
            t("dock_cfg.reveal_width"),
            t("dock_cfg.reveal_width_desc"),
            SliderKind::DockRevealWidth,
            cfg,
            bat,
            sliders,
        );
        for (id, title, kind) in [
            (
                "dock.reveal_delay",
                "dock_cfg.reveal_delay",
                SliderKind::DockRevealDelay,
            ),
            (
                "dock.auto_hide_delay",
                "dock_cfg.hide_delay",
                SliderKind::DockAutoHideDelay,
            ),
            (
                "dock.slide_speed",
                "dock_cfg.slide_speed",
                SliderKind::DockSlideSpeed,
            ),
        ] {
            group_slider_row(&mut g, p, y, id, lang.t(title), "", kind, cfg, bat, sliders);
        }
    } else {
        for id in [
            "dock.always_desktop",
            "dock.reveal_width",
            "dock.reveal_delay",
            "dock.auto_hide_delay",
            "dock.slide_speed",
        ] {
            p.note_setting_y(id, *y);
        }
        group_toggle_row(
            &mut g,
            p,
            y,
            "dock.reserve_work_area",
            t("dock_cfg.reserve_work_area"),
            t("dock_cfg.reserve_work_area_desc"),
            dock.reserve_work_area,
            ControlAction::ToggleDockReserveWorkArea,
            controls,
        );
    }
    if hides {
        p.note_setting_y("dock.reserve_work_area", *y);
    }
    group_toggle_row(
        &mut g,
        p,
        y,
        "dock.auto_hide_fs",
        t("dock_cfg.hide_fullscreen"),
        "",
        dock.auto_hide_fullscreen,
        ControlAction::ToggleAutoHideFs,
        controls,
    );
    g.end(p, y);

    section_heading(p, y, t("set.sec_dock_items"));
    let rows = [
        (
            "dock.start_btn",
            "dock_cfg.start_btn",
            "",
            dock.show_start_button,
            ControlAction::ToggleStartBtn,
        ),
        (
            "dock.launchpad_btn",
            "dock_cfg.launchpad_btn",
            "",
            dock.show_launchpad_button,
            ControlAction::ToggleLaunchpadBtn,
        ),
        (
            "dock.search_btn",
            "dock_cfg.search_btn",
            "",
            dock.show_search_button,
            ControlAction::ToggleDockSearchButton,
        ),
        (
            "dock.cal_minimized",
            "dock_cfg.cal_minimized",
            "dock_cfg.cal_minimized_desc",
            dock.show_minimized_windows,
            ControlAction::ToggleCalendarAndMin,
        ),
    ];
    let mut g = InsetGroup::begin(p, *y, th * rows.len() as f32);
    for (id, title, desc, on, action) in rows {
        let desc = if desc.is_empty() { "" } else { lang.t(desc) };
        group_toggle_row(&mut g, p, y, id, lang.t(title), desc, on, action, controls);
    }
    g.end(p, y);

    if dock.enabled {
        render_windows_taskbar_section(p, controls, y);
    }
}

pub(super) fn render_start_menu(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let sm = &p.st.config.start_menu;
    let lang = p.lang;
    let th = toggle_row_h(p.tokens);
    section_heading(p, y, lang.t("tab.start_menu"));
    let mut g = InsetGroup::begin(p, *y, th * 3.0);
    group_toggle_row(
        &mut g,
        p,
        y,
        "start_menu.show_recent",
        lang.t("set.start_menu_show_recent_title"),
        lang.t("set.start_menu_show_recent_desc"),
        sm.show_recent,
        ControlAction::ToggleStartMenuRecent,
        controls,
    );
    group_toggle_row(
        &mut g,
        p,
        y,
        "start_menu.always_show_dock",
        lang.t("set.start_menu_dock_open_title"),
        lang.t("set.start_menu_dock_open_desc"),
        sm.always_show_dock,
        ControlAction::ToggleStartMenuDock,
        controls,
    );
    group_toggle_row(
        &mut g,
        p,
        y,
        "start_menu.size_locked",
        lang.t("set.start_menu_size_lock_title"),
        lang.t("set.start_menu_size_lock_desc"),
        sm.size_locked,
        ControlAction::ToggleStartMenuSizeLock,
        controls,
    );
    g.end(p, y);
}

/// The Windows taskbar. While the Dock hides it, its own settings have nothing to change.
fn render_windows_taskbar_section(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let wt = p.st.win_taskbar;
    let caps = glass_win_shell::WindowsTaskbarCapabilities::for_build(wt.os_build);
    let lang = p.lang;
    let t = |key: &'static str| lang.t(key);
    let th = toggle_row_h(p.tokens);
    let dock = &p.st.config.dock;
    let can_hide = dock.enabled;
    let hidden = can_hide && dock.hide_windows_taskbar;
    let part = |on: bool| if on { 1.0 } else { 0.0 };
    // The Store package can only auto-hide the Windows taskbar; the rest is set in Windows.
    let store = p.st.store_package;
    let rows = part(can_hide)
        + if hidden {
            0.0
        } else if store {
            1.0
        } else {
            4.0 + part(caps.supports_alignment)
                + part(caps.supports_widgets)
                + part(caps.supports_small_icons)
        };

    section_heading(p, y, t("win_tb.section"));
    let mut g = InsetGroup::begin(p, *y, th * rows);
    if can_hide {
        group_toggle_row(
            &mut g,
            p,
            y,
            "dock.hide_taskbar",
            t("dock.hide_taskbar"),
            "",
            dock.hide_windows_taskbar,
            ControlAction::ToggleHideTaskbar,
            controls,
        );
    } else {
        p.note_setting_y("dock.hide_taskbar", *y);
    }
    if hidden {
        for id in [
            "win_tb.auto_hide",
            "win_tb.alignment",
            "win_tb.search",
            "win_tb.task_view",
            "win_tb.widgets",
            "win_tb.small_icons",
            "win_tb.badges",
        ] {
            p.note_setting_y(id, *y - th);
        }
        g.end(p, y);
        return;
    }
    group_toggle_row(
        &mut g,
        p,
        y,
        "win_tb.auto_hide",
        t("win_tb.auto_hide"),
        "",
        wt.auto_hide,
        ControlAction::ToggleWinTaskbarAutoHide,
        controls,
    );
    let open_native = (
        t("win_tb.open_native"),
        ControlAction::OpenWindowsTaskbarSettings,
        ButtonVariant::Secondary,
    );
    if store {
        for id in [
            "win_tb.alignment",
            "win_tb.search",
            "win_tb.task_view",
            "win_tb.widgets",
            "win_tb.small_icons",
            "win_tb.badges",
        ] {
            p.note_setting_y(id, *y - th);
        }
        g.end(p, y);
        button_row(p, y, &[open_native], controls);
        return;
    }
    if caps.supports_alignment {
        let items =
            [("win_tb.align_left", false), ("win_tb.align_center", true)].map(|(key, c)| {
                let action = ControlAction::SetWinTaskbarAlignment(c);
                (lang.t(key), wt.alignment_center == c, action)
            });
        let title = t("win_tb.alignment");
        group_choice_row(
            &mut g,
            p,
            y,
            Some("win_tb.alignment"),
            title,
            &items,
            controls,
        );
    }
    let items = [
        "win_tb.search_hide",
        "win_tb.search_icon",
        "win_tb.search_box",
    ];
    let mut mode = 0;
    let items = items.map(|key| {
        let item = (
            lang.t(key),
            wt.search_mode.min(2) == mode,
            ControlAction::SetWinTaskbarSearchMode(mode),
        );
        mode += 1;
        item
    });
    let title = t("win_tb.search");
    group_choice_row(&mut g, p, y, Some("win_tb.search"), title, &items, controls);
    let rows = [
        (
            true,
            "win_tb.task_view",
            wt.show_task_view,
            ControlAction::ToggleWinTaskbarTaskView,
        ),
        (
            caps.supports_widgets,
            "win_tb.widgets",
            wt.show_widgets,
            ControlAction::ToggleWinTaskbarWidgets,
        ),
        (
            caps.supports_small_icons,
            "win_tb.small_icons",
            wt.small_icons,
            ControlAction::ToggleWinTaskbarSmallIcons,
        ),
        (
            true,
            "win_tb.badges",
            wt.show_badges,
            ControlAction::ToggleWinTaskbarBadges,
        ),
    ];
    for (supported, id, on, action) in rows {
        if supported {
            group_toggle_row(&mut g, p, y, id, lang.t(id), "", on, action, controls);
        }
    }
    g.end(p, y);
    button_row(p, y, &[open_native], controls);
}

pub(super) fn render_topbar(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    module_row_rects: &mut Vec<(usize, D2D_RECT_F)>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let tb = &cfg.topbar;
    let bat = &p.st.battery;
    let lang = p.lang;
    let t = |key: &'static str| lang.t(key);
    let th = toggle_row_h(p.tokens);

    let mut g = InsetGroup::begin(p, *y, th);
    group_toggle_row(
        &mut g,
        p,
        y,
        "topbar.enable",
        t("tb_cfg.enable"),
        "",
        tb.enabled,
        ControlAction::ToggleTopBar,
        controls,
    );
    g.end(p, y);

    section_heading(p, y, t("settings.topbar_style"));
    let style = TopBarStyle::from_config(tb);
    let adaptive = style != TopBarStyle::Glass;
    let light_can_show =
        cfg.animations.enabled && cfg.theme.chromatic_edge != glass_core::ChromaticEdgeMode::Off;
    let usable_key = current_usable_width_key(cfg);
    let usable_enabled = tb
        .usable_widths
        .get(&usable_key)
        .is_some_and(|entry| entry.enabled);
    let rows = 4.0
        + f32::from(u8::from(adaptive))
        + f32::from(u8::from(light_can_show))
        + 1.0
        + f32::from(u8::from(usable_enabled));
    let mut g = InsetGroup::begin(p, *y, tiles_row_h() + th * rows);
    let items = [
        (t("tb.style_glass"), TopBarStyle::Glass),
        (t("tb.style_adaptive"), TopBarStyle::AdaptiveGlass),
        (t("tb.style_solid"), TopBarStyle::SolidSeamless),
    ]
    .map(|(label, s)| (label, style == s, ControlAction::SetTopBarStyle(s)));
    group_tiles_row(
        &mut g,
        p,
        y,
        "topbar.adaptive_color",
        &items,
        controls,
        topbar_style_tile,
    );
    if adaptive {
        group_toggle_row(
            &mut g,
            p,
            y,
            "topbar.adaptive_preserve_bright_dark",
            t("tb_cfg.adaptive_preserve_bright_dark"),
            t("tb_cfg.adaptive_preserve_bright_dark_desc"),
            tb.adaptive_preserve_bright_dark,
            ControlAction::ToggleAdaptivePreserveBrightDark,
            controls,
        );
    } else {
        p.note_setting_y("topbar.adaptive_preserve_bright_dark", *y);
    }
    let kind = SliderKind::TopBarHeight;
    group_slider_row(
        &mut g,
        p,
        y,
        "topbar.height",
        t("tb_cfg.height"),
        "",
        kind,
        cfg,
        bat,
        sliders,
    );
    if light_can_show {
        group_toggle_row(
            &mut g,
            p,
            y,
            "topbar.cursor_light",
            t("tb_cfg.cursor_light"),
            t("tb_cfg.cursor_light_desc"),
            tb.cursor_light,
            ControlAction::ToggleCursorLight,
            controls,
        );
    } else {
        p.note_setting_y("topbar.cursor_light", *y);
    }
    group_toggle_row(
        &mut g,
        p,
        y,
        "topbar.reserve_workarea",
        t("tb_cfg.reserve_workarea"),
        t("tb_cfg.reserve_workarea_desc"),
        tb.reserve_work_area,
        ControlAction::ToggleReserveWorkArea,
        controls,
    );
    group_toggle_row(
        &mut g,
        p,
        y,
        "topbar.global_menu",
        t("tb_cfg.global_menu"),
        t("tb_cfg.global_menu_desc"),
        tb.show_global_menu,
        ControlAction::ToggleGlobalMenu,
        controls,
    );
    group_toggle_row(
        &mut g,
        p,
        y,
        "topbar.corner_strip",
        t("tb_cfg.corner_strip"),
        t("tb_cfg.corner_strip_desc"),
        tb.show_desktop_strip,
        ControlAction::ToggleDesktopStrip,
        controls,
    );
    group_toggle_row(
        &mut g,
        p,
        y,
        "topbar.usable_width",
        t("tb_cfg.usable_width"),
        t("tb_cfg.usable_width_desc"),
        usable_enabled,
        ControlAction::ToggleTopBarUsableWidth,
        controls,
    );
    if usable_enabled {
        // The value belongs to this resolution only, and slider rows show no description.
        let title = format!(
            "{} · {}",
            t("tb_cfg.usable_width_value"),
            usable_key.replace('x', "×")
        );
        group_usable_width_row(
            &mut g,
            p,
            y,
            "topbar.usable_width_value",
            &title,
            cfg,
            bat,
            sliders,
            controls,
        );
    }
    g.end(p, y);

    section_heading(p, y, t("set.sec_clock_weather"));
    let weather = tb.weather.enabled;
    let rows = if weather { 6.0 } else { 5.0 } + f32::from(u8::from(tb.clock_show_date));
    let mut g = InsetGroup::begin(p, *y, th * rows);
    for (id, title, on, action) in [
        (
            "topbar.clock_date",
            "clock.show_date",
            tb.clock_show_date,
            ControlAction::ToggleClockShowDate,
        ),
        (
            "topbar.clock_seconds",
            "clock.seconds",
            tb.clock_show_seconds,
            ControlAction::ToggleClockSeconds,
        ),
        (
            "topbar.clock_24h",
            "clock.24h",
            tb.clock_24h,
            ControlAction::ToggleClock24h,
        ),
        (
            "topbar.clock_centered",
            "tb_cfg.center_clock",
            tb.clock_centered,
            ControlAction::ToggleClockCentered,
        ),
        (
            "topbar.weather_enabled",
            "tb_cfg.weather_title",
            weather,
            ControlAction::ToggleWeatherWidget,
        ),
    ] {
        group_toggle_row(&mut g, p, y, id, lang.t(title), "", on, action, controls);
        if id == "topbar.clock_date" {
            if on {
                // Each choice is named by what the bar shows for it.
                let now = glass_win_shell::LocalDateTime::now();
                let styles = [
                    ClockDateStyle::Full,
                    ClockDateStyle::DayMonth,
                    ClockDateStyle::Weekday,
                    ClockDateStyle::Numeric,
                ];
                let samples = styles.map(|style| {
                    let text = now.format_topbar_configured(lang, true, false, Some(style));
                    // The sample is the date alone, without the time behind it.
                    text.rsplit_once(' ')
                        .map_or(text.clone(), |(date, _)| date.to_string())
                });
                let items: Vec<_> = styles
                    .iter()
                    .zip(&samples)
                    .map(|(&style, sample)| {
                        (
                            sample.as_str(),
                            tb.clock_date_style == style,
                            ControlAction::SetClockDateStyle(style),
                        )
                    })
                    .collect();
                group_choice_row(
                    &mut g,
                    p,
                    y,
                    Some("topbar.clock_date_style"),
                    t("clock.date_format"),
                    &items,
                    controls,
                );
            } else {
                p.note_setting_y("topbar.clock_date_style", *y);
            }
        }
    }
    if weather {
        // One switch in the config, two units on screen.
        let f = tb.weather.use_fahrenheit;
        let flip = ControlAction::ToggleWeatherFahrenheit;
        let same = ControlAction::Nothing;
        let items = [
            ("\u{00B0}C", !f, if f { flip.clone() } else { same.clone() }),
            ("\u{00B0}F", f, if f { same } else { flip }),
        ];
        let title = t("tb_cfg.weather_unit");
        group_choice_row(
            &mut g,
            p,
            y,
            Some("topbar.weather_fahrenheit"),
            title,
            &items,
            controls,
        );
    } else {
        p.note_setting_y("topbar.weather_fahrenheit", *y);
    }
    g.end(p, y);

    if bat.present {
        section_heading(p, y, t(TopBarModuleId::Battery.i18n_key()));
        let mut g = InsetGroup::begin(p, *y, th * if tb.show_battery { 3.0 } else { 1.0 });
        group_toggle_row(
            &mut g,
            p,
            y,
            "bat.show_topbar",
            t("bat.show_topbar"),
            "",
            tb.show_battery,
            ControlAction::ToggleShowBattery,
            controls,
        );
        if tb.show_battery {
            let mode = cfg.battery.effective_display_mode();
            let items = [
                ("bat.mode_both", BatteryDisplayMode::IconAndPercent),
                ("bat.mode_icon", BatteryDisplayMode::IconOnly),
                ("bat.mode_pct", BatteryDisplayMode::PercentOnly),
            ]
            .map(|(key, m)| (lang.t(key), mode == m, ControlAction::SetBatDisplayMode(m)));
            let title = t("bat.display_mode");
            group_choice_row(
                &mut g,
                p,
                y,
                Some("bat.display_mode"),
                title,
                &items,
                controls,
            );
            group_toggle_row(
                &mut g,
                p,
                y,
                "bat.colorize",
                t("bat.colorize"),
                t("bat.colorize_desc"),
                cfg.battery.colorize_icon,
                ControlAction::ToggleBatColorize,
                controls,
            );
        }
        g.end(p, y);
    }

    p.note_setting_y("topbar.modules", *y);
    p.note_setting_y("media.standalone_viz", *y);
    section_heading(p, y, t("topbar.modules_title"));
    render_modules(p, controls, module_row_rects, y);
    button_row(
        p,
        y,
        &[
            (
                t("topbar.customize"),
                ControlAction::EnterTopBarEditMode,
                ButtonVariant::Secondary,
            ),
            (
                t("topbar.restore_default"),
                ControlAction::ResetTopBarModulesDefault,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );
}

/// The bar's modules: drag to reorder, click the small bar to move, pick when each is shown.
fn render_modules(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    module_row_rects: &mut Vec<(usize, D2D_RECT_F)>,
    y: &mut f32,
) {
    let lang = p.lang;
    let h = module_row_h(p.tokens);
    let modes = [
        (lang.t("topbar.mode_show"), ModuleVisibility::Show),
        (
            lang.t("topbar.mode_contextual"),
            ModuleVisibility::Contextual,
        ),
        (lang.t("topbar.mode_hidden"), ModuleVisibility::Hidden),
    ];
    let list_w = modes
        .iter()
        .map(|(label, _)| measure_label_w(p, label) + 46.0)
        .fold(110.0, f32::max);
    let mut grp = InsetGroup::begin(p, *y, h * p.st.topbar_modules.modules.len() as f32);
    for (idx, entry) in p.st.topbar_modules.modules.iter().enumerate() {
        let row = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + h,
        };
        *y += h;
        grp.divider_if_needed(p, row.top);
        if !p.is_visible(row) {
            continue;
        }
        module_row_rects.push((idx, row));
        let dragged = p.st.dragging_module.is_some_and(|(di, _)| di == idx);
        let selected = p.st.selected_module_idx == Some(idx);
        grp.draw_row_highlight(p, row, p.is_hovered(row), selected || dragged, false);
        // Leading to trailing: grip, name, place, visibility.
        let span = |from: f32, to: f32, inset: f32| {
            let (left, right) = if p.rtl {
                (row.right - to, row.right - from)
            } else {
                (row.left + from, row.left + to)
            };
            D2D_RECT_F {
                left,
                top: row.top + inset,
                right,
                bottom: row.bottom - inset,
            }
        };
        let w = row.right - row.left;
        let list = span(w - 10.0 - list_w, w - 10.0, 5.0);
        let zone = span(w - list_w - 58.0, w - list_w - 18.0, 4.0);
        let name = span(30.0, w - list_w - 64.0, 0.0);
        let grip = span(8.0, 26.0, 0.0);
        let shown = entry.mode != ModuleVisibility::Hidden;
        // A missing grip changes nothing: the whole name drags the row.
        let _ = glass_gfx::draw_vec_drag_grip(
            &p.st.surface,
            (grip.left + grip.right) * 0.5,
            (grip.top + grip.bottom) * 0.5,
            14.0,
            p.tokens.text_secondary,
        );
        let title = TopBarModuleId::from_str(&entry.id)
            .map_or(entry.id.as_str(), |id| lang.t(id.i18n_key()));
        draw_text_line(
            p.st,
            title,
            p.tokens.typography.body,
            FontWeight::Medium,
            TextAlign::Leading,
            p.rtl,
            name,
            if shown {
                p.tokens.text
            } else {
                p.tokens.text_secondary
            },
        );
        draw_zone_glyph(p, zone, entry.zone, p.is_hovered(zone));
        if p.is_ctrl_focused(controls.len()) {
            draw_focus_ring(&p.st.surface, zone, p.tokens.radii.sm, p.tokens, 1.0);
        }
        controls.push(HitControl {
            rect: p.clip(zone),
            action: ControlAction::CycleTopBarModuleZone(idx),
            focusable: true,
        });
        if p.is_ctrl_focused(controls.len()) {
            draw_focus_ring(&p.st.surface, name, p.tokens.radii.sm, p.tokens, 1.0);
        }
        controls.push(HitControl {
            rect: p.clip(D2D_RECT_F {
                left: name.left.min(grip.left),
                right: name.right.max(grip.right),
                ..name
            }),
            action: ControlAction::SelectTopBarModule(idx),
            focusable: true,
        });
        let items: Vec<(String, bool, ControlAction)> = modes
            .iter()
            .map(|(label, m)| {
                let action = ControlAction::SetTopBarModuleMode(idx, *m);
                (label.to_string(), entry.mode == *m, action)
            })
            .collect();
        let value = items.iter().find(|i| i.1).map_or("", |i| i.0.as_str());
        draw_dropdown(
            &p.st.surface,
            list,
            value,
            false,
            ControlState {
                hovered: p.is_hovered(list),
                pressed: p.is_pressed(list),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            if shown { 1.0 } else { 0.7 },
            p.rtl,
        );
        controls.push(HitControl {
            rect: p.clip(list),
            action: ControlAction::OpenChoices {
                anchor: list,
                items,
            },
            focusable: true,
        });
    }
    grp.end(p, y);

    let (Some((_, cur_y)), Some((_, first))) = (p.st.dragging_module, module_row_rects.first())
    else {
        return;
    };
    let mut line_y = first.top;
    for (_, r) in module_row_rects.iter() {
        if cur_y > (r.top + r.bottom) * 0.5 {
            line_y = r.bottom;
        }
    }
    if line_y >= p.view_top && line_y <= p.view_bottom {
        let line = D2D_RECT_F {
            left: p.cx0 + 8.0,
            top: line_y - 1.0,
            right: p.cx1 - 8.0,
            bottom: line_y + 1.0,
        };
        fill_round(p, line, 1.0, p.tokens.accent);
    }
}

pub(super) fn render_island(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let lang = p.lang;
    let t = |key: &'static str| lang.t(key);
    let th = toggle_row_h(p.tokens);
    let isl = &cfg.topbar.glass_island;
    let on = cfg.topbar.glass_island_enabled;

    let mut g = InsetGroup::begin(p, *y, th);
    group_toggle_row(
        &mut g,
        p,
        y,
        "island.enable",
        t("island.enable"),
        "",
        on,
        ControlAction::ToggleGlassIsland,
        controls,
    );
    g.end(p, y);
    if !on {
        for id in [
            "island.mode",
            "island.click_only",
            "island.offset_y",
            "island.scale",
            "island.show_media",
            "island.show_notifs",
            "island.show_layout",
            "island.show_timers",
            "island.show_privacy",
            "island.show_transfers",
            "island.show_devices",
            "island.show_shelf",
        ] {
            p.note_setting_y(id, *y);
        }
        return;
    }

    section_heading(p, y, t("island.mode"));
    let floating = isl.mode != GlassIslandMode::TopBarNotch;
    let rows = if floating { 3.0 } else { 1.0 };
    let mut g = InsetGroup::begin(p, *y, tiles_row_h() + th * rows);
    let items = [
        (t("island.mode_notch"), GlassIslandMode::TopBarNotch),
        (
            t("island.mode_standalone_top"),
            GlassIslandMode::StandaloneTop,
        ),
        (
            t("island.mode_standalone_bottom"),
            GlassIslandMode::StandaloneBottom,
        ),
    ]
    .map(|(label, m)| (label, isl.mode == m, ControlAction::SetGlassIslandMode(m)));
    group_tiles_row(
        &mut g,
        p,
        y,
        "island.mode",
        &items,
        controls,
        island_mode_tile,
    );
    for (id, title, kind) in [
        (
            "island.offset_y",
            "island.offset_y",
            SliderKind::IslandStandaloneOffsetY,
        ),
        (
            "island.scale",
            "island.scale",
            SliderKind::IslandStandaloneScale,
        ),
    ] {
        if floating {
            group_slider_row(&mut g, p, y, id, lang.t(title), "", kind, cfg, bat, sliders);
        } else {
            p.note_setting_y(id, *y);
        }
    }
    group_toggle_row(
        &mut g,
        p,
        y,
        "island.click_only",
        t("island.click_only"),
        "",
        isl.click_only_expand,
        ControlAction::ToggleIslandClickOnlyExpand,
        controls,
    );
    g.end(p, y);

    section_heading(p, y, t("island.sec_content"));
    let rows = [
        (
            "island.show_media",
            isl.show_media,
            ControlAction::ToggleIslandShowMedia,
        ),
        (
            "island.show_timers",
            isl.show_timers,
            ControlAction::ToggleIslandShowTimers,
        ),
        (
            "island.show_transfers",
            isl.show_transfers,
            ControlAction::ToggleIslandShowTransfers,
        ),
        (
            "island.show_notifs",
            isl.show_notifications,
            ControlAction::ToggleIslandShowNotifications,
        ),
        (
            "island.show_devices",
            isl.show_devices,
            ControlAction::ToggleIslandShowDevices,
        ),
        (
            "island.show_shelf",
            isl.show_shelf,
            ControlAction::ToggleIslandShowShelf,
        ),
        (
            "island.show_layout",
            isl.show_layout_flash,
            ControlAction::ToggleIslandShowLayoutFlash,
        ),
        (
            "island.show_privacy",
            isl.show_camera_mic,
            ControlAction::ToggleIslandShowCameraMic,
        ),
    ];
    let mut g = InsetGroup::begin(p, *y, th * rows.len() as f32);
    for (id, on, action) in rows {
        let desc = match id {
            "island.show_shelf" => lang.t("island.show_shelf_desc"),
            "island.show_layout" => lang.t("island.show_layout_desc"),
            _ => "",
        };
        group_toggle_row(&mut g, p, y, id, lang.t(id), desc, on, action, controls);
    }
    g.end(p, y);
}
