//! Dialogs opened from a widget.

use super::*;

pub(super) fn execute_deferred_modal(modal: DeferredModal) {
    match modal {
        DeferredModal::None => {}
        DeferredModal::FocusMediaApp { source, title } => {
            if !focus_media_source_window(&source, &title) {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "widgets",
                    "No window found for the media player",
                );
            }
        }
        DeferredModal::OpenBatterySettings => {
            open_battery_settings();
        }
        DeferredModal::OpenNotificationCenter => {
            open_windows_notification_center();
        }
        DeferredModal::EnterEditMode => {
            enter_desktop_edit_mode(None);
        }
        DeferredModal::NoteEditor { widget_id } => {
            let snapshot = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let host = g.as_ref()?;
                    let inst = host.widget_instance(widget_id)?;
                    let mut eff_theme = host.config.theme.clone();
                    eff_theme.blur_enabled = host.tokens.effects.blur_enabled;
                    let (notes, current) = inst.note_book();
                    Some((notes, current, host.lang, eff_theme))
                })
            });
            if let Some((notes, current, lang, theme)) = snapshot {
                if let Some((notes, current)) = show_note_editor(notes, current, lang, &theme) {
                    WIDGETS_HOST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(host) = g.as_mut() {
                                if let Some(inst) = host.widget_instance_mut(widget_id) {
                                    inst.set_note_book(notes, current);
                                }
                                host.emit_config_changed(false);
                                if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                    host.render_widget_by_hwnd(raw);
                                }
                            }
                        }
                    });
                }
            }
        }
        DeferredModal::TimerCustomInput { widget_id } => {
            let snapshot = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let host = g.as_ref()?;
                    let inst = host.widget_instance(widget_id)?;
                    let cur_secs = host
                        .find_hwnd_by_id(widget_id)
                        .and_then(|raw| {
                            host.live
                                .get(&raw)
                                .map(|lw| lw.clock_state.timer_total_secs)
                        })
                        .unwrap_or(inst.timer_preset_secs);
                    let mut eff_theme = host.config.theme.clone();
                    eff_theme.blur_enabled = host.tokens.effects.blur_enabled;
                    Some((cur_secs, host.lang, eff_theme))
                })
            });
            if let Some((cur_secs, lang, theme)) = snapshot {
                if let Some(out) = show_custom_timer_dialog(cur_secs, lang, &theme) {
                    WIDGETS_HOST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(host) = g.as_mut() {
                                if let Some(inst) = host.widget_instance_mut(widget_id) {
                                    inst.timer_preset_secs = out.secs;
                                    inst.clock_mode = ClockWidgetMode::Timer;
                                }
                                if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                    if let Some(lw) = host.live.get_mut(&raw) {
                                        lw.clock_state.set_timer_custom(out.secs, out.auto_start);
                                    }
                                    host.sync_timers();
                                    host.emit_timer_snapshot();
                                    host.render_widget_by_hwnd(raw);
                                }
                                host.emit_config_changed(false);
                            }
                        }
                    });
                }
            }
        }
        DeferredModal::WidgetSettings { widget_id } => {
            let snapshot = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let host = g.as_ref()?;
                    let inst = host.widget_instance(widget_id)?.clone();
                    let mut eff_theme = host.config.theme.clone();
                    eff_theme.blur_enabled = host.tokens.effects.blur_enabled;
                    Some((
                        inst,
                        host.config.topbar.weather.clone(),
                        host.lang,
                        eff_theme,
                    ))
                })
            });
            let Some((inst, weather_cfg, lang, theme)) = snapshot else {
                return;
            };
            let mut on_live = |live_inst: &WidgetInstance| {
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(host) = g.as_mut() {
                            let old_preset = host
                                .widget_instance(widget_id)
                                .map(|w| w.timer_preset_secs)
                                .unwrap_or(live_inst.timer_preset_secs);
                            let size_changed = host
                                .widget_instance(widget_id)
                                .map(|w| w.size != live_inst.size)
                                .unwrap_or(false);
                            if let Some(slot) = host.widget_instance_mut(widget_id) {
                                let (x_dip, y_dip) = (slot.x_dip, slot.y_dip);
                                *slot = WidgetInstance {
                                    x_dip,
                                    y_dip,
                                    ..live_inst.clone()
                                };
                            }
                            if old_preset != live_inst.timer_preset_secs {
                                if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                    if let Some(lw) = host.live.get_mut(&raw) {
                                        lw.clock_state
                                            .set_timer_preset(live_inst.timer_preset_secs);
                                    }
                                }
                            }
                            if size_changed {
                                host.settle_widget(widget_id);
                                if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                    host.start_glide(raw);
                                }
                                host.reconcile_windows();
                            } else if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                host.sync_timers();
                                host.render_widget_by_hwnd(raw);
                            }
                        }
                    }
                });
            };
            let Some(outcome) = show_widget_settings_modal_live(
                &inst,
                &weather_cfg,
                lang,
                &theme,
                Some(&mut on_live),
            ) else {
                return;
            };
            let next_modal = WIDGETS_HOST.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else {
                    return DeferredModal::None;
                };
                let Some(host) = g.as_mut() else {
                    return DeferredModal::None;
                };
                let mut config_dirty = false;
                let mut weather_dirty = false;
                if let Some(added_city) = outcome.added_city {
                    let select_primary = host.config.topbar.weather.city_name.trim().is_empty();
                    host.config
                        .topbar
                        .weather
                        .add_or_select_city(added_city, select_primary);
                    config_dirty = true;
                    weather_dirty = true;
                }
                if outcome.follow_up == WidgetSettingsFollowUp::RemoveWidget {
                    host.config.widgets.remove_widget(widget_id);
                    host.reconcile_windows();
                    host.emit_timer_snapshot();
                    host.emit_config_changed(weather_dirty);
                    return DeferredModal::None;
                }
                if outcome.changed {
                    let new_preset = outcome.instance.timer_preset_secs;
                    let is_weather = outcome.instance.kind == WidgetKind::Weather
                        || (outcome.instance.kind == WidgetKind::Stack
                            && outcome.instance.stack_items.contains(&WidgetKind::Weather));
                    let old_preset = host
                        .widget_instance(widget_id)
                        .map(|w| w.timer_preset_secs)
                        .unwrap_or(new_preset);
                    if let Some(slot) = host.widget_instance_mut(widget_id) {
                        let (x_dip, y_dip) = (slot.x_dip, slot.y_dip);
                        *slot = WidgetInstance {
                            x_dip,
                            y_dip,
                            ..outcome.instance
                        };
                    }
                    if old_preset != new_preset {
                        if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                            if let Some(lw) = host.live.get_mut(&raw) {
                                lw.clock_state.set_timer_preset(new_preset);
                            }
                        }
                    }
                    host.config.widgets.validate_and_clamp();
                    host.reconcile_windows();
                    host.emit_timer_snapshot();
                    if is_weather {
                        host.trigger_weather_fetch(false);
                    }
                    config_dirty = true;
                }
                if config_dirty {
                    host.emit_config_changed(weather_dirty);
                }
                match outcome.follow_up {
                    WidgetSettingsFollowUp::EditNote => DeferredModal::NoteEditor { widget_id },
                    WidgetSettingsFollowUp::PickPhoto => DeferredModal::PhotoPicker { widget_id },
                    WidgetSettingsFollowUp::None | WidgetSettingsFollowUp::RemoveWidget => {
                        DeferredModal::None
                    }
                }
            });
            execute_deferred_modal(next_modal);
        }
        DeferredModal::PhotoPicker { widget_id } => {
            let title = WIDGETS_HOST.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|h| h.lang))
                    .unwrap_or(UiLang::En)
                    .t("widgets.photos_pick")
                    .trim_end_matches(['.', '…'])
                    .to_string()
            });
            // Pass HWND::default() instead of the HWND_BOTTOM desktop widget so the native
            // Windows file dialog always opens cleanly in the foreground.
            if let Some(path) = pick_image_path(HWND::default(), &title) {
                let path_str = path.to_string_lossy().to_string();
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(host) = g.as_mut() {
                            if let Some(inst) = host.widget_instance_mut(widget_id) {
                                inst.photo_path = path_str.clone();
                            }
                            if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                if let Some(lw) = host.live.get_mut(&raw) {
                                    lw.load_photo_if_needed(&path_str);
                                }
                                host.render_widget_by_hwnd(raw);
                            }
                            host.emit_config_changed(false);
                        }
                    }
                });
            }
        }
        DeferredModal::PinPickWindow {
            widget_id,
            screen_x,
            screen_y,
        } => {
            let meta = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let h = g.as_ref()?;
                    let mut eff_theme = h.config.theme.clone();
                    eff_theme.blur_enabled = h.tokens.effects.blur_enabled;
                    Some((h.lang, eff_theme))
                })
            });
            let Some((lang, theme)) = meta else {
                return;
            };
            let wins = enumerate_app_windows();
            let mut entries = Vec::with_capacity(wins.len().min(24));
            let picked_wins: Vec<_> = wins.into_iter().take(24).collect();
            for (i, win) in picked_wins.iter().enumerate() {
                let title = if win.title.trim().is_empty() {
                    std::path::Path::new(&win.exe_path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("App")
                        .to_string()
                } else {
                    let mut s: String = win.title.chars().take(46).collect();
                    if win.title.chars().count() > 46 {
                        s.push('…');
                    }
                    s
                };
                entries.push(PopoverEntry::Item {
                    id: CMD_PIN_WIN_BASE + i,
                    label: title,
                    danger: false,
                });
            }
            if entries.is_empty() {
                return;
            }
            let Some(cmd) = show_glass_popover_themed_rtl(
                screen_x,
                screen_y,
                PopoverAnchor::BelowTopBar,
                &theme,
                lang.is_rtl(),
                entries,
            ) else {
                return;
            };
            if cmd >= CMD_PIN_WIN_BASE {
                if let Some(chosen) = picked_wins.get(cmd - CMD_PIN_WIN_BASE) {
                    let exe_path = chosen.exe_path.clone();
                    let title_hint = chosen.title.chars().take(40).collect::<String>();
                    WIDGETS_HOST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(host) = g.as_mut() {
                                if let Some(inst) = host.widget_instance_mut(widget_id) {
                                    inst.pinned_exe_path = exe_path;
                                    inst.pinned_title_hint = title_hint;
                                }
                                host.reconcile_windows();
                                host.emit_config_changed(false);
                            }
                        }
                    });
                }
            }
        }
        DeferredModal::ContextMenu {
            widget_id,
            screen_x,
            screen_y,
        } => {
            let menu_info = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let host = g.as_ref()?;
                    let inst = host.widget_instance(widget_id)?.clone();
                    let mut eff_theme = host.config.theme.clone();
                    eff_theme.blur_enabled = host.tokens.effects.blur_enabled;
                    Some((inst, host.lang, eff_theme))
                })
            });
            let Some((inst, lang, theme)) = menu_info else {
                return;
            };
            // Short on purpose: everything else lives on the widget itself or in its settings.
            let item =
                |id: usize, label: String, danger: bool| PopoverEntry::Item { id, label, danger };
            let choice =
                |id: usize, on: bool, text: &str| PopoverEntry::action(id, text, None, on, false);
            let mut entries = vec![item(
                CMD_WIDGET_SETTINGS,
                lang.t("widgets.settings_title").to_string(),
                false,
            )];
            match inst.active_stack_kind() {
                WidgetKind::Photos if !inst.photo_path.trim().is_empty() => {
                    entries.push(item(
                        CMD_PHOTO_NEXT,
                        lang.t("widgets.photos_next").to_string(),
                        false,
                    ));
                }
                WidgetKind::PinnedWindow => {
                    entries.push(item(
                        CMD_PIN_PICK,
                        lang.t("widgets.pick_window").to_string(),
                        false,
                    ));
                    entries.push(choice(
                        CMD_PIN_TOPMOST,
                        inst.pinned_topmost,
                        lang.t("widgets.pin_topmost"),
                    ));
                }
                _ => {}
            }
            let sizes = inst.kind.supported_sizes();
            if sizes.len() > 1 {
                entries.push(PopoverEntry::Separator);
                for (i, &sz) in sizes.iter().enumerate() {
                    entries.push(choice(
                        CMD_SIZE_BASE + i,
                        inst.size == sz,
                        widget_size_label(sz, lang),
                    ));
                }
            }
            entries.push(PopoverEntry::Separator);
            entries.push(item(
                CMD_EDIT_LAYOUT,
                lang.t("widgets.edit_desktop").to_string(),
                false,
            ));
            entries.push(PopoverEntry::Separator);
            entries.push(item(
                CMD_REMOVE_WIDGET,
                lang.t("widgets.remove").to_string(),
                true,
            ));

            let Some(cmd) = show_glass_popover_themed_rtl(
                screen_x,
                screen_y,
                PopoverAnchor::BelowTopBar,
                &theme,
                lang.is_rtl(),
                entries,
            ) else {
                return;
            };

            let follow_up = WIDGETS_HOST.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else {
                    return DeferredModal::None;
                };
                let Some(host) = g.as_mut() else {
                    return DeferredModal::None;
                };
                if (CMD_SIZE_BASE..CMD_SIZE_BASE + 16).contains(&cmd) {
                    let size_idx = cmd - CMD_SIZE_BASE;
                    let size = host
                        .widget_instance(widget_id)
                        .and_then(|w| w.kind.supported_sizes().get(size_idx).copied());
                    if let Some(size) = size {
                        host.set_widget_size(widget_id, size);
                    }
                    return DeferredModal::None;
                }
                match cmd {
                    CMD_WIDGET_SETTINGS => DeferredModal::WidgetSettings { widget_id },
                    CMD_PHOTO_NEXT => {
                        if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                            if let Some(lw) = host.live.get_mut(&raw) {
                                if lw.cycle_photo(1) {
                                    host.render_widget_by_hwnd(raw);
                                }
                            }
                        }
                        DeferredModal::None
                    }
                    CMD_PIN_PICK => DeferredModal::PinPickWindow {
                        widget_id,
                        screen_x,
                        screen_y,
                    },
                    CMD_PIN_TOPMOST => {
                        if let Some(w) = host.widget_instance_mut(widget_id) {
                            w.pinned_topmost = !w.pinned_topmost;
                        }
                        host.reconcile_windows();
                        host.emit_config_changed(false);
                        DeferredModal::None
                    }
                    CMD_EDIT_LAYOUT => DeferredModal::EnterEditMode,
                    CMD_REMOVE_WIDGET => {
                        host.config.widgets.remove_widget(widget_id);
                        host.reconcile_windows();
                        host.emit_timer_snapshot();
                        host.emit_config_changed(false);
                        DeferredModal::None
                    }
                    _ => DeferredModal::None,
                }
            });
            execute_deferred_modal(follow_up);
        }
    }
}

pub(super) fn open_widget_gallery_modal() {
    let snap = WIDGETS_HOST.with(|c| {
        c.try_borrow().ok().and_then(|g| {
            let host = g.as_ref()?;
            let mut eff_theme = host.config.theme.clone();
            eff_theme.blur_enabled = host.tokens.effects.blur_enabled;
            Some((
                host.config.widgets.clone(),
                host.lang,
                eff_theme,
                host.config.general.confirm_destructive_actions,
            ))
        })
    });
    let Some((cur_widgets, lang, theme, confirm_destructive)) = snap else {
        return;
    };
    let outcome = show_widget_gallery_ex(&cur_widgets, lang, &theme, confirm_destructive);
    let has_changes = !outcome.added.is_empty() || outcome.updated_config.is_some();
    if has_changes {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    if let Some(updated) = outcome.updated_config {
                        host.config.widgets = updated;
                    }
                    let mon = glass_gfx::monitor_from_cursor();
                    let mon_idx = monitor_index_for_bounds(&mon);
                    let scale = 96.0 / mon.dpi.max(96.0);
                    let work_w_dip =
                        ((mon.work_rect.right - mon.work_rect.left) as f32 * scale).max(640.0);
                    let work_h_dip =
                        ((mon.work_rect.bottom - mon.work_rect.top) as f32 * scale).max(480.0);
                    for (kind, size) in outcome.added {
                        if host
                            .config
                            .widgets
                            .check_can_add_on_monitor(kind, size, mon_idx, work_w_dip, work_h_dip)
                            != WidgetCapacityStatus::Allowed
                        {
                            continue;
                        }
                        host.config.widgets.enabled = true;
                        let new_id = host.config.widgets.add_widget_on_monitor(
                            kind,
                            size,
                            mon_idx,
                            20.0,
                            20.0,
                            work_w_dip - 20.0,
                            work_h_dip - 20.0,
                        );
                        if let Some(inst) = host.widget_instance_mut(new_id) {
                            inst.calendar_sunday_first =
                                glass_win_shell::region_first_weekday() == 6;
                        }
                        if let Some((dx, dy)) = outcome.drop_pos_px {
                            let (dw, dh) = size.dimensions_dip();
                            let x_dip = ((dx - mon.work_rect.left) as f32 * scale - dw * 0.5)
                                .clamp(0.0, (work_w_dip - dw).max(0.0));
                            let y_dip = ((dy - mon.work_rect.top) as f32 * scale - dh * 0.5)
                                .clamp(0.0, (work_h_dip - dh).max(0.0));
                            if let Some(inst) = host.widget_instance_mut(new_id) {
                                inst.x_dip = x_dip;
                                inst.y_dip = y_dip;
                            }
                            host.settle_widget(new_id);
                        }
                    }
                    host.config.widgets.validate_and_clamp();
                    host.reconcile_windows();
                    host.emit_timer_snapshot();
                    host.emit_config_changed(false);
                }
            }
        });
    }
    if outcome.enter_edit_mode {
        let mon = glass_gfx::monitor_from_cursor();
        let dock_top = query_live_dock_rect_px(mon.rect).map(|r| r.top);
        enter_desktop_edit_mode(dock_top);
    }
}
