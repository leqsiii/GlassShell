//! Left clicks on the Top Bar.

use super::*;

pub(super) struct ClickTarget {
    pub(super) kind: HitZoneKind,
    pub(super) opens_popup: bool,
    pub(super) popover_id: Option<PopoverId>,
    pub(super) anchor_x_px: i32,
    pub(super) anchor_y_px: i32,
    pub(super) right_px: i32,
    pub(super) theme: ThemeConfig,
    pub(super) lang: UiLang,
    pub(super) media: Option<MediaTrackInfo>,
    pub(super) visualizer_in_player: bool,
    pub(super) lyrics: glass_core::LyricsPrefs,
    pub(super) lyrics_in_player: bool,
    pub(super) visualizer_beat_border: bool,
    pub(super) beat_rim_intensity: f32,
    pub(super) visualizer_palette: glass_core::VisualizerPalette,
    pub(super) visualizer_duo: Option<[[u8; 3]; 2]>,
    pub(super) mic_usage: MicrophoneUsageState,
    pub(super) tray_icons: Vec<TrayAppIcon>,
    pub(super) last_fg_hwnd: isize,
    pub(super) awake_now: bool,
    pub(super) app_name: String,
    pub(super) exe_stem: String,
}

/// The bar itself was double clicked, not the island that hangs from it.
pub(super) fn double_click_is_on_the_bar(lparam: LPARAM) -> bool {
    let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
    let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    TOPBAR.with(|c| {
        c.try_borrow().ok().is_some_and(|g| {
            g.as_ref().is_some_and(|st| {
                let x_dip = x_px as f32 * 96.0 / st.dpi;
                let y_dip = y_px as f32 * 96.0 / st.dpi;
                y_dip <= st.height_dip
                    && !(st.notch_mode_active()
                        && st.notch.point_in_notch(x_dip, y_dip, st.height_dip))
            })
        })
    })
}

pub(super) fn handle_topbar_click_safe(x_px: i32) {
    let target = TOPBAR.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return None;
        };
        let st = guard.as_mut()?;
        let x_dip = x_px as f32 * 96.0 / st.dpi;
        let idx = st
            .zones
            .iter()
            .position(|z| x_dip >= z.left && x_dip <= z.right)?;
        let zone_bounds = (st.zones[idx].left, st.zones[idx].right);
        let zone_kind = st.zones[idx].kind.clone();
        // Smooth inline expand/collapse when clicking the tray arrow
        if matches!(zone_kind, HitZoneKind::TrayOverflow) {
            let overflow_count = st
                .telemetry
                .tray_icons
                .iter()
                .filter(|it| !it.is_promoted && !it.is_hidden)
                .count();
            if overflow_count > 0 {
                hide_tray_tooltip();
                st.toggle_tray_expanded();
                return None;
            }
        }
        let anchor_bounds = if matches!(zone_kind, HitZoneKind::MediaPopup) {
            let mut ml = zone_bounds.0;
            let mut mr = zone_bounds.1;
            for z in &st.zones {
                if z.kind.is_media_capsule_zone() {
                    ml = ml.min(z.left);
                    mr = mr.max(z.right);
                }
            }
            (ml, mr)
        } else {
            zone_bounds
        };
        let anchor_x_px =
            st.monitor_rect.left + dip_to_px((anchor_bounds.0 + anchor_bounds.1) * 0.5, st.dpi);
        let anchor_y_px =
            st.monitor_rect.top + dip_to_px(st.height_dip + TOPBAR_POPOVER_GAP_DIP, st.dpi);
        let right_px = st.monitor_rect.right - dip_to_px(12.0, st.dpi);
        let tag = popup_zone_tag(&zone_kind);
        let popover_id = zone_to_popover_id(&zone_kind);
        let now_ms = now_epoch_ms();
        // 140 ms Trigger Toggle Guard: clicking the owning Top Bar icon closes its popover cleanly
        // and never immediately reopens on `WM_LBUTTONUP`.
        let guard_hit = popover_id
            .map(|pid| st.popover_mgr.should_suppress_reopen(pid, now_ms))
            .unwrap_or(false)
            || (tag.is_some()
                && tag == st.last_popup_zone_tag
                && was_recently_dismissed_outside(TRIGGER_TOGGLE_GUARD_MS));
        if guard_hit {
            st.last_popup_zone_tag = None;
            return None;
        }
        st.last_popup_zone_tag = tag;
        let opens_popup = popover_id.is_some();
        let mut preempted_l3 = false;
        if opens_popup {
            // Always tuck Glass Island away before opening any TopBar flyout so popups never
            // overlap an open notch.
            if st.notch.is_open_or_pending() {
                st.notch.collapse_to_resting();
                st.notch.ext_h.snap(0.0);
                st.notch.width.snap(220.0);
                st.notch.content_alpha.snap(0.0);
                st.sync_notch_geometry();
            }
            if let Some(pid) = popover_id {
                preempted_l3 = st.popover_mgr.begin_open_exclusive(pid).is_some();
            }
            st.active_zone_kind = Some(zone_kind.clone());
            st.active_zone_rect = if zone_kind.uses_inline_capsule_state() {
                None
            } else {
                Some(zone_bounds)
            };
            st.hovered_zone_bounds = None;
            st.hovered_zone_kind = None;
            st.pressed_zone_bounds = None;
            st.pressed_zone_kind = None;
            st.pressed_origin_bounds = None;
            st.pressed_armed = false;
            st.hover_left.snap(zone_bounds.0);
            st.hover_right.snap(zone_bounds.1);
            st.hover_alpha.snap(0.0);
            st.render();
        }
        Some((
            ClickTarget {
                kind: zone_kind,
                opens_popup,
                popover_id,
                anchor_x_px,
                anchor_y_px,
                right_px,
                theme: st.effective_theme(),
                lang: st.lang,
                media: st.telemetry.media.clone(),
                visualizer_in_player: st.config.media.visualizer_in_player,
                lyrics: st.config.media.lyrics(),
                lyrics_in_player: st.config.media.lyrics_in_player,
                visualizer_beat_border: st.config.media.visualizer_beat_border,
                beat_rim_intensity: st.config.media.beat_rim_intensity.multiplier(),
                visualizer_palette: st.config.media.visualizer_palette,
                visualizer_duo: st.config.media.visualizer_duo,
                mic_usage: st.telemetry.mic_usage.clone(),
                tray_icons: st.telemetry.tray_icons.clone(),
                last_fg_hwnd: st.last_fg_hwnd,
                awake_now: st.config.powertools.awake,
                app_name: st.telemetry.app_name.clone(),
                exe_stem: st.telemetry.exe_stem.clone(),
            },
            preempted_l3,
        ))
    });

    if let Some((ct, preempted_l3)) = target {
        if preempted_l3 {
            let _ = dismiss_active_modal();
        }
        if ct.opens_popup {
            hide_tray_tooltip();
        }
        dispatch_topbar_click_target(ct);
    }
}

pub(super) fn dispatch_topbar_click_target(target: ClickTarget) {
    let ClickTarget {
        kind,
        opens_popup,
        popover_id,
        anchor_x_px,
        anchor_y_px,
        right_px,
        theme,
        lang,
        media,
        visualizer_in_player,
        lyrics,
        lyrics_in_player,
        visualizer_beat_border,
        beat_rim_intensity,
        visualizer_palette,
        visualizer_duo,
        mic_usage,
        tray_icons,
        last_fg_hwnd,
        awake_now,
        app_name,
        exe_stem,
    } = target;
    let _active_guard = ActiveZoneGuard {
        clear_rect: opens_popup,
        popover_id,
    };
    if opens_popup {
        hide_tray_tooltip();
    }

    match kind {
        HitZoneKind::SystemLogo => {
            open_system_logo_menu_at(anchor_x_px, anchor_y_px, true);
        }
        HitZoneKind::ActiveApp => {
            let effective_fg = if last_fg_hwnd != 0 {
                last_fg_hwnd
            } else {
                get_external_foreground_hwnd()
            };
            let mut entries = vec![
                PopoverEntry::Item {
                    id: APP_MINIMIZE,
                    label: format!("{} {app_name}", lang.t("tb.minimize_verb")),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: APP_MAXIMIZE,
                    label: lang.t("tb.zoom_max").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: APP_HIDE_TRAY,
                    label: lang.t("dock.hide_to_tray").into(),
                    danger: false,
                },
            ];
            if matches!(exe_stem.as_str(), "explorer" | "desktop" | "") {
                entries.push(PopoverEntry::Separator);
                entries.push(PopoverEntry::Item {
                    id: APP_EMPTY_TRASH,
                    label: lang.t("tb.empty_trash").into(),
                    danger: true,
                });
            }
            if effective_fg != 0 && !matches!(exe_stem.as_str(), "explorer" | "desktop" | "") {
                entries.push(PopoverEntry::Separator);
                entries.push(PopoverEntry::Item {
                    id: APP_CLOSE,
                    label: format!("{} {app_name}", lang.t("tb.quit_verb")),
                    danger: true,
                });
            }
            if let Some(cmd) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                &theme,
                lang.is_rtl(),
                entries,
            ) {
                match cmd {
                    APP_MINIMIZE => minimize_target_window(effective_fg),
                    APP_MAXIMIZE => toggle_window_maximize_state(effective_fg),
                    APP_HIDE_TRAY => {
                        let _ = hide_window_to_tray(effective_fg);
                    }
                    APP_EMPTY_TRASH => {
                        let _ = empty_recycle_bin();
                    }
                    APP_CLOSE => close_window(effective_fg),
                    _ => {}
                }
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.refresh_telemetry(true, false);
                            (st.callback)(TopBarAction::WindowsChanged);
                        }
                    }
                });
            }
        }
        HitZoneKind::GlobalMenu { hwnd, index } => {
            TOPBAR.with(|c| {
                if let Ok(guard) = c.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        st.global_menu.invoke_item(hwnd, index);
                    }
                }
            });
        }
        HitZoneKind::PresetMenu(cmd) => {
            let effective_fg = if last_fg_hwnd != 0 {
                last_fg_hwnd
            } else {
                get_external_foreground_hwnd()
            };
            let media_src = media.as_ref().map(|m| m.source_app.as_str()).unwrap_or("");
            if execute_preset_menu(
                cmd,
                &exe_stem,
                anchor_x_px,
                anchor_y_px,
                effective_fg,
                media_src,
                lang,
                &theme,
            ) {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.refresh_telemetry(true, false);
                            (st.callback)(TopBarAction::WindowsChanged);
                        }
                    }
                });
            }
        }
        HitZoneKind::MediaPopup => {
            hide_media_banner();
            let outcome = show_media_flyout_with_palette(
                anchor_x_px,
                anchor_y_px,
                media,
                lang,
                &theme,
                visualizer_in_player,
                visualizer_beat_border,
                beat_rim_intensity,
                visualizer_palette,
                visualizer_duo,
                lyrics,
                lyrics_in_player,
            );
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let FlyoutOutcome::LyricsInPlayer(on) = outcome {
                            st.config.media.lyrics_in_player = on;
                            if let Err(e) = st.config.save() {
                                glass_core::logging::log_msg(
                                    glass_core::LogLevel::Warn,
                                    "topbar",
                                    &format!("lyrics page choice was not saved: {e}"),
                                );
                            }
                            let config = st.config.clone();
                            (st.callback)(TopBarAction::ConfigChanged(config));
                        }
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::MediaPrev => {
            if let Some(m) = media.as_ref().filter(|m| m.prev_enabled) {
                control_media_session_async(&m.source_app, MediaControlCmd::Previous);
            }
        }
        HitZoneKind::MediaPlayPause => {
            if let Some(m) = media.as_ref().filter(|m| m.play_pause_enabled) {
                control_media_session_async(&m.source_app, MediaControlCmd::TogglePlayPause);
            }
        }
        HitZoneKind::MediaNext => {
            if let Some(m) = media.as_ref().filter(|m| m.next_enabled) {
                control_media_session_async(&m.source_app, MediaControlCmd::Next);
            }
        }
        HitZoneKind::TrayOverflow => {
            hide_tray_tooltip();
            let overflow_icons: Vec<TrayAppIcon> = tray_icons
                .into_iter()
                .filter(|it| !it.is_promoted && !it.is_hidden)
                .collect();
            let dispatcher = Box::new(
                |key: TrayIconKey, ev: TrayMouseEvent, sx: i32, sy: i32, rect: [i32; 4]| {
                    TOPBAR.with(|c| {
                        if let Ok(guard) = c.try_borrow() {
                            if let Some(st) = guard.as_ref() {
                                if rect != [0, 0, 0, 0] {
                                    st.tray_mirror.set_single_icon_rect(key, rect);
                                }
                                st.tray_mirror.dispatch_mouse_event(key, ev, sx, sy);
                            }
                        }
                    });
                },
            );
            let outcome = show_tray_flyout(
                anchor_x_px,
                anchor_y_px,
                overflow_icons,
                lang,
                &theme,
                dispatcher,
            );
            match outcome {
                FlyoutOutcome::TrayRightClick {
                    key,
                    screen_x,
                    screen_y,
                    icon_rect,
                } => {
                    TOPBAR.with(|c| {
                        if let Ok(guard) = c.try_borrow() {
                            if let Some(st) = guard.as_ref() {
                                st.tray_mirror.dispatch_right_click_sequence(
                                    key, screen_x, screen_y, icon_rect,
                                );
                            }
                        }
                    });
                }
                FlyoutOutcome::PinTrayIcon { key } => {
                    set_topbar_tray_pin_state(key, true);
                }
                FlyoutOutcome::HiddenShelfChanged => {
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.refresh_telemetry(true, false);
                                (st.callback)(TopBarAction::WindowsChanged);
                            }
                        }
                    });
                }
                _ => {}
            }
        }
        HitZoneKind::TrayIcon { key, .. } => {
            hide_tray_tooltip();
            let (sx, sy) = current_cursor_screen_pos(anchor_x_px, anchor_y_px);
            TOPBAR.with(|c| {
                if let Ok(guard) = c.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        st.tray_mirror
                            .dispatch_mouse_event(key, TrayMouseEvent::LeftUp, sx, sy);
                    }
                }
            });
        }
        HitZoneKind::Microphone => {
            let _ = show_microphone_flyout(anchor_x_px, anchor_y_px, mic_usage, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::KeepAwake => {
            let status_lbl = if awake_now {
                format!("●  {}", lang.t("awake.active"))
            } else {
                lang.t("mod.keep_awake").to_string()
            };
            let entries = vec![
                PopoverEntry::Item {
                    id: 0,
                    label: status_lbl,
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: 1,
                    label: if awake_now {
                        lang.t("awake.disable").into()
                    } else {
                        lang.t("awake.enable").into()
                    },
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                &theme,
                lang.is_rtl(),
                entries,
            ) {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            match cmd {
                                1 => {
                                    st.config.powertools.awake = !st.config.powertools.awake;
                                    let _ = st.config.save();
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    (st.callback)(TopBarAction::ConfigChanged(cfg));
                                }
                                2 => st.edit_modules(),
                                _ => {}
                            }
                        }
                    }
                });
            }
        }
        HitZoneKind::Bluetooth => {
            let _ = show_bluetooth_flyout(anchor_x_px, anchor_y_px, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::Wifi => {
            let _ = show_wifi_flyout(anchor_x_px, anchor_y_px, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::Display => {
            let _ = show_display_flyout(anchor_x_px, anchor_y_px, lang, &theme);
        }
        HitZoneKind::Battery => {
            let outcome = show_battery_flyout(anchor_x_px, anchor_y_px, awake_now, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        match outcome {
                            FlyoutOutcome::ToggleAwake => {
                                st.config.powertools.awake = !st.config.powertools.awake;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                            FlyoutOutcome::OpenBatterySettings => {
                                (st.callback)(TopBarAction::OpenBatterySettings);
                            }
                            _ => {}
                        }
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::Volume => {
            let _ = show_sound_flyout(anchor_x_px, anchor_y_px, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::KeyboardLayout => {
            let _ = show_layout_flyout(anchor_x_px, anchor_y_px, last_fg_hwnd, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::Search => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        (st.callback)(TopBarAction::OpenSpotlight);
                    }
                }
            });
        }
        HitZoneKind::ControlCenter => {
            let mut cc_page = 0usize;
            let mut awake_cur = awake_now || is_awake_enabled();
            let mut theme_cur = theme.clone();
            loop {
                let on_theme_live: Box<dyn FnMut(bool)> = Box::new(apply_dark_mode_live);
                let mut cc_cfg_cur = TOPBAR
                    .with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().map(|s| s.config.control_center.clone()))
                    })
                    .unwrap_or_default();
                let outcome = show_control_center_with_config(
                    right_px,
                    anchor_y_px,
                    cc_page,
                    lang,
                    &theme_cur,
                    &cc_cfg_cur,
                    Some(on_theme_live),
                );
                cc_page = outcome.last_page;
                if let Some(updated_cc) = outcome.control_center_changed {
                    cc_cfg_cur = updated_cc.clone();
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.control_center = updated_cc;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                        }
                    });
                }
                let _ = &cc_cfg_cur;
                if let Some(next_dark) = outcome.theme_changed {
                    theme_cur.dark_mode = next_dark;
                    theme_cur.mode = Some(if next_dark {
                        glass_core::ThemeMode::Dark
                    } else {
                        glass_core::ThemeMode::Light
                    });
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.apply_explicit_dark_mode(next_dark);
                            }
                        }
                    });
                }
                if let Some(next_awake) = outcome.awake_changed {
                    awake_cur = next_awake;
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.powertools.awake = next_awake;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                        }
                    });
                }
                match outcome.action {
                    ControlCenterAction::OpenWifi => {
                        if matches!(
                            show_wifi_flyout_ex(anchor_x_px, anchor_y_px, lang, &theme_cur, true),
                            FlyoutOutcome::BackToControlCenter
                        ) {
                            continue;
                        }
                    }
                    ControlCenterAction::OpenBluetooth => {
                        if matches!(
                            show_bluetooth_flyout_ex(
                                anchor_x_px,
                                anchor_y_px,
                                lang,
                                &theme_cur,
                                true
                            ),
                            FlyoutOutcome::BackToControlCenter
                        ) {
                            continue;
                        }
                    }
                    ControlCenterAction::OpenSound => {
                        if matches!(
                            show_sound_flyout_ex(anchor_x_px, anchor_y_px, lang, &theme_cur, true),
                            FlyoutOutcome::BackToControlCenter
                        ) {
                            continue;
                        }
                    }
                    ControlCenterAction::OpenBattery => {
                        match show_battery_flyout_ex(
                            anchor_x_px,
                            anchor_y_px,
                            awake_cur,
                            lang,
                            &theme_cur,
                            true,
                        ) {
                            FlyoutOutcome::BackToControlCenter => continue,
                            FlyoutOutcome::ToggleAwake => {
                                let next = !awake_cur;
                                TOPBAR.with(|c| {
                                    if let Ok(mut guard) = c.try_borrow_mut() {
                                        if let Some(st) = guard.as_mut() {
                                            st.config.powertools.awake = next;
                                            let _ = st.config.save();
                                            let cfg = st.config.clone();
                                            (st.callback)(TopBarAction::ConfigChanged(cfg));
                                        }
                                    }
                                });
                            }
                            FlyoutOutcome::OpenBatterySettings => {
                                TOPBAR.with(|c| {
                                    if let Ok(mut guard) = c.try_borrow_mut() {
                                        if let Some(st) = guard.as_mut() {
                                            (st.callback)(TopBarAction::OpenBatterySettings);
                                        }
                                    }
                                });
                            }
                            _ => {}
                        }
                    }
                    ControlCenterAction::OpenProjection => {
                        if matches!(
                            show_projection_flyout_ex(
                                anchor_x_px,
                                anchor_y_px,
                                lang,
                                &theme_cur,
                                true
                            ),
                            FlyoutOutcome::BackToControlCenter
                        ) {
                            continue;
                        }
                    }
                    ControlCenterAction::OpenDisplay => {
                        if matches!(
                            show_display_flyout_ex(
                                anchor_x_px,
                                anchor_y_px,
                                lang,
                                &theme_cur,
                                true
                            ),
                            FlyoutOutcome::BackToControlCenter
                        ) {
                            continue;
                        }
                    }
                    ControlCenterAction::ToggleTheme => {
                        TOPBAR.with(|c| {
                            if let Ok(mut guard) = c.try_borrow_mut() {
                                if let Some(st) = guard.as_mut() {
                                    (st.callback)(TopBarAction::ToggleTheme);
                                }
                            }
                        });
                    }
                    ControlCenterAction::OpenSettings => {
                        TOPBAR.with(|c| {
                            if let Ok(mut guard) = c.try_borrow_mut() {
                                if let Some(st) = guard.as_mut() {
                                    (st.callback)(TopBarAction::OpenSettings);
                                }
                            }
                        });
                    }
                    ControlCenterAction::OpenPowerMenu => {
                        show_power_menu(None, None, lang, &theme_cur);
                    }
                    ControlCenterAction::OpenWidgetGallery => {
                        TOPBAR.with(|c| {
                            if let Ok(mut guard) = c.try_borrow_mut() {
                                if let Some(st) = guard.as_mut() {
                                    (st.callback)(TopBarAction::OpenWidgetGallery);
                                }
                            }
                        });
                    }
                    ControlCenterAction::None => {}
                }
                break;
            }
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::Clock => {
            if show_calendar_flyout(anchor_x_px, anchor_y_px, lang, &theme)
                == FlyoutOutcome::OpenNotificationSettings
            {
                TOPBAR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            (st.callback)(TopBarAction::OpenNotificationsSettings);
                        }
                    }
                });
            }
        }
        HitZoneKind::Weather => {
            let cur_weather = TOPBAR.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.config.topbar.weather.clone()))
            });
            if let Some(wcfg) = cur_weather {
                if let Some(updated_w) =
                    show_weather_flyout(anchor_x_px, anchor_y_px, &wcfg, lang, &theme)
                {
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.topbar.weather = updated_w;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                st.render();
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                        }
                    });
                } else {
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        HitZoneKind::ShowDesktopCorner => {
            let _ = force_toggle_show_desktop();
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                        (st.callback)(TopBarAction::WindowsChanged);
                    }
                }
            });
        }
    }
}

pub(super) struct WeatherFetchTracker {
    pub(super) in_flight: bool,
    pub(super) last_failed: Option<(String, Instant)>,
}

pub(super) static WEATHER_FETCH_TRACKER: std::sync::Mutex<WeatherFetchTracker> =
    std::sync::Mutex::new(WeatherFetchTracker {
        in_flight: false,
        last_failed: None,
    });

fn weather_cache_key(lat: f64, lon: f64, use_fahrenheit: bool) -> String {
    format!("{:.3},{:.3}:{}", lat, lon, u8::from(use_fahrenheit))
}

pub(super) fn is_weather_recently_failed(lat: f64, lon: f64, use_fahrenheit: bool) -> bool {
    let key = weather_cache_key(lat, lon, use_fahrenheit);
    WEATHER_FETCH_TRACKER
        .lock()
        .ok()
        .and_then(|g| {
            g.last_failed
                .as_ref()
                .map(|(k, at)| *k == key && at.elapsed() < std::time::Duration::from_secs(15))
        })
        .unwrap_or(false)
}

pub(super) fn trigger_topbar_weather_refresh(
    bar_hwnd_raw: isize,
    lat: f64,
    lon: f64,
    use_fahrenheit: bool,
) {
    let key = weather_cache_key(lat, lon, use_fahrenheit);
    {
        let Ok(mut tracker) = WEATHER_FETCH_TRACKER.lock() else {
            return;
        };
        if tracker.in_flight {
            return;
        }
        if let Some((ref failed_key, failed_at)) = tracker.last_failed {
            if *failed_key == key && failed_at.elapsed() < std::time::Duration::from_secs(15) {
                return;
            }
        }
        tracker.in_flight = true;
    }
    std::thread::spawn(move || {
        struct WeatherFetchGuard {
            key: Option<String>,
            ok: bool,
        }
        impl Drop for WeatherFetchGuard {
            fn drop(&mut self) {
                if let Ok(mut tracker) = WEATHER_FETCH_TRACKER.lock() {
                    tracker.in_flight = false;
                    if self.ok {
                        tracker.last_failed = None;
                    } else if let Some(k) = self.key.take() {
                        tracker.last_failed = Some((k, Instant::now()));
                    }
                }
            }
        }
        let mut guard = WeatherFetchGuard {
            key: Some(key),
            ok: false,
        };
        if let Ok(snap) = glass_win_shell::fetch_weather_forecast(lat, lon, use_fahrenheit) {
            glass_win_shell::store_cached_weather(lat, lon, snap);
            guard.ok = true;
        }
        drop(guard);
        if bar_hwnd_raw != 0 {
            unsafe {
                let h = HWND(bar_hwnd_raw as *mut _);
                if windows::Win32::UI::WindowsAndMessaging::IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_WEATHER_READY, WPARAM(0), LPARAM(0));
                }
            }
        }
    });
}

pub(super) fn current_cursor_screen_pos(fallback_x: i32, fallback_y: i32) -> (i32, i32) {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
        (pt.x, pt.y)
    } else {
        (fallback_x, fallback_y)
    }
}

pub(super) fn set_topbar_tray_pin_state(key: TrayIconKey, promoted: bool) {
    TOPBAR.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                if let Some((stable_id, new_val)) = st.tray_mirror.set_icon_promoted(key, promoted)
                {
                    st.config
                        .topbar
                        .tray_pin_overrides
                        .insert(stable_id, new_val);
                    let _ = st.config.save();
                    let cfg = st.config.clone();
                    st.refresh_telemetry(true, false);
                    (st.callback)(TopBarAction::ConfigChanged(cfg));
                }
            }
        }
    });
}

pub(super) fn hit_topbar_tray_icon(x_px: i32) -> Option<(TrayIconKey, i32, UiLang, ThemeConfig)> {
    TOPBAR.with(|c| {
        let Ok(guard) = c.try_borrow() else {
            return None;
        };
        let st = guard.as_ref()?;
        let x_dip = x_px as f32 * 96.0 / st.dpi;
        let zone = st
            .zones
            .iter()
            .find(|z| x_dip >= z.left && x_dip <= z.right)?;
        if let HitZoneKind::TrayIcon { key, .. } = zone.kind {
            Some((
                key,
                dip_to_px(st.height_dip + TOPBAR_POPOVER_GAP_DIP, st.dpi),
                st.lang,
                st.config.theme.clone(),
            ))
        } else {
            None
        }
    })
}
