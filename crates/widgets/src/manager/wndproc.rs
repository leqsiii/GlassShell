//! Window procedures.

use super::*;

pub(super) unsafe extern "system" fn coord_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        coord_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub(super) unsafe fn coord_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_POWERBROADCAST => {
            let parsed = parse_energy_saver_broadcast(wparam.0, lparam.0);
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        let next = parsed.unwrap_or_else(|| {
                            if host.config.battery.reduce_effects_on_battery_saver {
                                is_energy_saver_effective()
                            } else {
                                false
                            }
                        });
                        if next != host.energy_saver_active {
                            host.energy_saver_active = next;
                            host.tokens = build_widget_tokens(&host.config, next);
                            host.flipped_tokens = build_flipped_tokens(&host.config, next);
                            host.reconcile_windows();
                            host.render_all();
                        }
                    }
                }
            });
            LRESULT(1)
        }
        WM_APP_WIDGET_WEATHER_READY => {
            let batch: Vec<(WeatherKey, Option<WeatherSnapshot>)> = PENDING_WEATHER_BATCH
                .lock()
                .ok()
                .map(|mut g| g.drain(..).collect())
                .unwrap_or_default();
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        host.weather_fetching = false;
                        let mut fresh = false;
                        for (k, result) in batch {
                            match result {
                                Some(snap) => {
                                    host.weather_retry.remove(&k);
                                    host.weather_map.insert(k, snap);
                                    fresh = true;
                                }
                                None => {
                                    let failures =
                                        host.weather_retry.get(&k).map_or(1, |&(_, n)| n + 1);
                                    let at = Instant::now() + weather_retry_delay(failures);
                                    host.weather_retry.insert(k, (at, failures));
                                    host.last_weather_fetch.remove(&k);
                                }
                            }
                        }
                        if fresh {
                            host.render_all();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_WIDGETS_MEDIA => {
            let next_media = PENDING_WIDGET_MEDIA.lock().ok().and_then(|mut g| g.take());
            if let Some(item_opt) = next_media {
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(host) = g.as_mut() {
                            let (track, thumb) = match item_opt {
                                Some(item) => (Some(item.info), item.thumbnail),
                                None => (None, None),
                            };
                            host.apply_media_update(track, thumb, true);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let id = wparam.0;
            let mut play_chime = false;
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        if id == TIMER_CALC_COPIED_ID {
                            let _ = KillTimer(hwnd, TIMER_CALC_COPIED_ID);
                            let mut to_redraw = Vec::new();
                            for (&raw, lw) in host.live.iter_mut() {
                                if let Some(ts) = lw.calc_state.copied_at {
                                    if ts.elapsed().as_millis() >= 900 {
                                        lw.calc_state.copied_at = None;
                                        to_redraw.push(raw);
                                    }
                                }
                            }
                            for raw in to_redraw {
                                host.render_widget_by_hwnd(raw);
                            }
                            return;
                        }
                        if id == TIMER_MEDIA_LYRIC_ID {
                            host.stop_lyric_timer();
                            host.refresh_media_cards(true);
                            return;
                        }
                        if id == TIMER_MEDIA_TICK_ID {
                            host.refresh_media_cards(false);
                            return;
                        }
                        if id == TIMER_STACK_SAVE_ID {
                            let _ = KillTimer(hwnd, TIMER_STACK_SAVE_ID);
                            host.emit_config_changed(false);
                            return;
                        }
                        if id == TIMER_MEDIA_REFRESH_ID {
                            let _ = KillTimer(hwnd, TIMER_MEDIA_REFRESH_ID);
                            host.trigger_media_fetch();
                            return;
                        }
                        if id == TIMER_MEDIA_VIZ_ID {
                            host.refresh_media_viz_tick();
                            return;
                        }
                        if id == TIMER_FAST_TICK_ID {
                            // Always tick running timers/stopwatches even if widgets are hidden
                            // (e.g. fullscreen app) or switched to Clock mode.
                            let now_inst = Instant::now();
                            let mut to_redraw = Vec::new();
                            let mut finished_toasts = Vec::new();
                            for (&raw, lw) in host.live.iter_mut() {
                                let is_clock = host
                                    .config
                                    .widgets
                                    .items
                                    .iter()
                                    .find(|w| w.id == lw.id)
                                    .map(|w| {
                                        w.kind == WidgetKind::Clock
                                            || (w.kind == WidgetKind::Stack
                                                && w.stack_items.contains(&WidgetKind::Clock))
                                    })
                                    .unwrap_or(false);
                                if is_clock && lw.clock_state.has_background_activity() {
                                    let (changed, finished) = lw.clock_state.tick(now_inst);
                                    if changed {
                                        to_redraw.push(raw);
                                    }
                                    if finished {
                                        finished_toasts.push(format!(
                                            "{} ({})",
                                            host.lang.t("widgets.timer_finished_toast"),
                                            format_timer_hms(lw.clock_state.timer_total_secs)
                                        ));
                                    }
                                }
                            }
                            if host.is_visible() {
                                for raw in to_redraw {
                                    host.render_widget_by_hwnd(raw);
                                }
                            }
                            if !finished_toasts.is_empty() {
                                play_chime = true;
                                host.persist_clocks();
                                host.sync_timers();
                                for msg in finished_toasts {
                                    (host.callback)(WidgetsAction::TimerFinished(msg));
                                }
                            }
                            // The one-shot period set for a dark screen must follow the deadline.
                            if host.power_paused {
                                host.sync_timers();
                            }
                            host.emit_timer_snapshot_ex(false);
                            return;
                        }
                        if !host.is_visible() {
                            host.sync_timers();
                            return;
                        }
                        if id == TIMER_CLOCK_SEC_ID {
                            host.advance_clock();
                        } else if id == TIMER_DAY_ID {
                            let _ = KillTimer(hwnd, TIMER_DAY_ID);
                            host.day_timer_on = false;
                            host.advance_clock();
                            host.sync_timers();
                        } else if id == TIMER_SLOW_TICK_ID {
                            host.advance_clock();

                            let has_battery_consumer = host.config.widgets.items.iter().any(|w| {
                                let eff = w.active_stack_kind();
                                eff == WidgetKind::Battery
                                    || (eff == WidgetKind::Notifications && w.notif_show_battery)
                            });
                            let bat_changed = if has_battery_consumer {
                                let prev_charging = host.battery.is_charging;
                                let next_bat = query_battery_snapshot();
                                let changed = next_bat.percent != host.battery.percent
                                    || next_bat.is_charging != host.battery.is_charging
                                    || next_bat.battery_saver != host.battery.battery_saver;
                                host.battery = next_bat;
                                if !prev_charging && host.battery.is_charging {
                                    // Smart Stack auto-rotation: surface Battery when charger plugs in!
                                    for inst in &mut host.config.widgets.items {
                                        if inst.kind == WidgetKind::Stack && inst.stack_smart_rotate
                                        {
                                            if let Some(pos) = inst
                                                .stack_items
                                                .iter()
                                                .position(|&k| k == WidgetKind::Battery)
                                            {
                                                inst.stack_index = pos;
                                            }
                                        }
                                    }
                                }
                                changed
                            } else {
                                false
                            };

                            // Advance Photos slideshow widgets when their configured interval elapses
                            let mut to_redraw: Vec<isize> = Vec::new();
                            for (&raw, lw) in host.live.iter_mut() {
                                let interval_mins = host
                                    .config
                                    .widgets
                                    .items
                                    .iter()
                                    .find(|w| {
                                        w.id == lw.id && w.active_stack_kind() == WidgetKind::Photos
                                    })
                                    .map(|w| w.photo_interval_mins)
                                    .unwrap_or(0);
                                if interval_mins > 0
                                    && lw.photo_files.len() > 1
                                    && lw.photo_last_advance.elapsed()
                                        >= Duration::from_secs(interval_mins as u64 * 60)
                                    && lw.cycle_photo(1)
                                {
                                    to_redraw.push(raw);
                                }
                            }

                            if bat_changed {
                                for (&raw, lw) in &host.live {
                                    if to_redraw.contains(&raw) {
                                        continue;
                                    }
                                    let needs_repaint = host
                                        .config
                                        .widgets
                                        .items
                                        .iter()
                                        .find(|w| w.id == lw.id)
                                        .map(|w| match w.active_stack_kind() {
                                            WidgetKind::Battery => true,
                                            WidgetKind::Notifications => w.notif_show_battery,
                                            _ => false,
                                        })
                                        .unwrap_or(false);
                                    if needs_repaint {
                                        to_redraw.push(raw);
                                    }
                                }
                            }
                            for raw in to_redraw {
                                host.render_widget_by_hwnd(raw);
                            }
                            let pin_ids: Vec<(isize, u64)> = host
                                .live
                                .iter()
                                .filter(|(_, lw)| lw.pinned_thumb.is_some())
                                .map(|(&raw, lw)| (raw, lw.id))
                                .collect();
                            let widget_opacity = host.config.widgets.opacity;
                            for (raw, wid) in pin_ids {
                                if let Some(inst) = host
                                    .config
                                    .widgets
                                    .items
                                    .iter()
                                    .find(|w| w.id == wid)
                                    .cloned()
                                {
                                    let rad = inst.size.corner_radius_for(host.tokens.radii.scale);
                                    let dh = host.desktop_host;
                                    let changed = host
                                        .live
                                        .get_mut(&raw)
                                        .map(|lw| {
                                            let prev = lw.pin_status;
                                            lw.sync_pinned_thumb(
                                                &inst,
                                                dh.as_ref(),
                                                rad,
                                                widget_opacity,
                                                true,
                                            );
                                            if prev != lw.pin_status {
                                                lw.sync_backdrop(
                                                    rad,
                                                    host.tokens.effects.blur_enabled,
                                                );
                                                true
                                            } else {
                                                false
                                            }
                                        })
                                        .unwrap_or(false);
                                    if changed {
                                        host.render_widget_by_hwnd(raw);
                                    }
                                }
                            }
                            host.trigger_weather_fetch(false);
                            host.trigger_media_fetch();
                        }
                    }
                }
            });
            if play_chime {
                play_timer_finished_chime();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub(super) unsafe extern "system" fn widget_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if glass_gfx::quits_on_close(msg) {
            return LRESULT(0);
        }
        widget_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub(super) unsafe fn widget_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let raw = hwnd.0 as isize;
    let tb_msg = taskbar_created_msg();
    if (tb_msg != 0 && msg == tb_msg) || msg == WM_DISPLAYCHANGE {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    host.refresh_desktop_host_attachment();
                }
            }
        });
        if msg == WM_DISPLAYCHANGE {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }
    if msg == WM_SETTINGCHANGE && wparam.0 == SPI_SETDESKWALLPAPER.0 as usize {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    // Every widget window gets the broadcast; re-read once.
                    host.refresh_wallpaper();
                }
            }
        });
    }
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_WINDOWPOSCHANGING => {
            // Keep desktop widgets pinned to the bottom desktop z-order unless a PinnedWindow opts into topmost,
            // and block external shell reshuffles (Win11 24H2+ Raised Desktop / Win+D) from applying SWP_HIDEWINDOW.
            if lparam.0 != 0 {
                // SAFETY: `lparam` is a valid non-null `*mut WINDOWPOS` provided by Win32 `WM_WINDOWPOSCHANGING`.
                let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                wp.flags |= SWP_NOACTIVATE;
                if should_strip_external_hide(is_widget_internal_hide_allowed(), wp.flags.0) {
                    wp.flags = SET_WINDOW_POS_FLAGS(wp.flags.0 & !SWP_HIDEWINDOW.0);
                }
                if (wp.flags.0 & SWP_NOZORDER.0) == 0 {
                    // Preserve caller's hwndInsertAfter when re-entrant from our own SetWindowPos.
                    let z_override = WIDGETS_HOST.with(|c| {
                        c.try_borrow().ok().and_then(|g| {
                            let lw = g.as_ref()?.live.get(&raw)?;
                            Some(if lw.topmost {
                                HWND_TOPMOST
                            } else {
                                HWND_BOTTOM
                            })
                        })
                    });
                    if let Some(z) = z_override {
                        wp.hwndInsertAfter = z;
                    }
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let cursor_id = WIDGETS_HOST.with(|c| {
                    let g = c.try_borrow().ok()?;
                    let lw = g.as_ref()?.live.get(&raw)?;
                    if lw.resizing.is_some()
                        || lw.hovered_action == Some(WidgetHitAction::ResizeNext)
                    {
                        Some(IDC_SIZENWSE)
                    } else if lw.dragging {
                        Some(IDC_SIZEALL)
                    } else {
                        None
                    }
                });
                let cursor_id = cursor_id.unwrap_or(IDC_ARROW);
                let _ = SetCursor(LoadCursorW(None, cursor_id).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(host) = g.as_mut() {
                            let inst_opt = host
                                .live
                                .get(&raw)
                                .and_then(|lw| host.widget_instance(lw.id).cloned());
                            let opacity = host.config.widgets.opacity;
                            let blur_en = host.tokens.effects.blur_enabled;
                            let visible = host.is_visible();
                            let dh = host.desktop_host;
                            if let Some(lw) = host.live.get_mut(&raw) {
                                let rad = inst_opt
                                    .as_ref()
                                    .map(|w| w.size.corner_radius_for(host.tokens.radii.scale))
                                    .unwrap_or(22.0);
                                lw.dpi = new_dpi;
                                lw.x_px = r.left;
                                lw.y_px = r.top;
                                lw.w_px = (lw.w_dip * new_dpi / 96.0).round().max(1.0) as i32;
                                lw.h_px = (lw.h_dip * new_dpi / 96.0).round().max(1.0) as i32;
                                let _ = lw.surface.resize(lw.w_px as u32, lw.h_px as u32, new_dpi);
                                if let Some(ref inst) = inst_opt {
                                    if inst.kind == WidgetKind::PinnedWindow {
                                        lw.sync_pinned_thumb(
                                            inst,
                                            dh.as_ref(),
                                            rad,
                                            opacity,
                                            visible,
                                        );
                                    }
                                }
                                if lw.pin_live() {
                                    lw.sync_backdrop(rad, false);
                                } else {
                                    lw.show_window(rad, blur_en);
                                }
                            }
                            host.render_widget_by_hwnd(raw);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut deferred_move: Option<(i32, i32)> = None;
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        let mut need_render = false;
                        if let Some(lw) = host.live.get_mut(&raw) {
                            if !lw.tracking_mouse {
                                let mut tme = TRACKMOUSEEVENT {
                                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    dwHoverTime: 0,
                                };
                                let _ = TrackMouseEvent(&mut tme);
                                lw.tracking_mouse = true;
                            }
                            if !lw.hovered {
                                lw.hovered = true;
                                need_render = true;
                            }
                            if lw.seek_drag.is_some() {
                                let x = x_px as f32 * 96.0 / lw.dpi;
                                let (w, h, id) = (lw.w_dip, lw.h_dip, lw.id);
                                let size = host
                                    .config
                                    .widgets
                                    .items
                                    .iter()
                                    .find(|i| i.id == id)
                                    .map(|i| i.size);
                                if let Some(size) = size {
                                    lw.seek_drag = Some(seek_fraction(size, w, h, x));
                                }
                                host.render_widget_by_hwnd(raw);
                                return;
                            }
                            if lw.resizing.is_some() {
                                let mut cur = POINT::default();
                                let (id, hmon_rect) = (lw.id, (lw.x_px, lw.y_px, lw.w_px, lw.h_px));
                                if GetCursorPos(&mut cur).is_ok() {
                                    let dx = cur.x - lw.drag_start_cursor.x;
                                    let dy = cur.y - lw.drag_start_cursor.y;
                                    lw.drag_moved |= dx.abs() > 3 || dy.abs() > 3;
                                    let kind = host
                                        .config
                                        .widgets
                                        .items
                                        .iter()
                                        .find(|w| w.id == id)
                                        .map(|w| w.kind);
                                    if let (true, Some(kind)) = (lw.drag_moved, kind) {
                                        let k = 96.0 / lw.dpi;
                                        let size = kind.nearest_supported_size(
                                            lw.w_dip + dx as f32 * k,
                                            lw.h_dip + dy as f32 * k,
                                        );
                                        lw.resizing = Some(size);
                                        let mon = monitor_from_point(POINT {
                                            x: hmon_rect.0 + hmon_rect.2 / 2,
                                            y: hmon_rect.1 + hmon_rect.3 / 2,
                                        });
                                        let (w, h) = size.dimensions_dip();
                                        if host.guide_overlay.is_none() {
                                            host.guide_overlay = WidgetGuideOverlay::new();
                                        }
                                        if let Some(ref mut ov) = host.guide_overlay {
                                            ov.render_guides(
                                                mon.work_rect,
                                                mon.dpi,
                                                WidgetRectDip::from_xywh(
                                                    (hmon_rect.0 - mon.work_rect.left) as f32 * k,
                                                    (hmon_rect.1 - mon.work_rect.top) as f32 * k,
                                                    w,
                                                    h,
                                                ),
                                                size.corner_radius_for(host.tokens.radii.scale),
                                                &SnapResult::default(),
                                                host.config.widgets.grid_size_dip,
                                                false,
                                                &host.tokens,
                                            );
                                        }
                                    }
                                }
                            } else if lw.dragging {
                                let mut cur = POINT::default();
                                if GetCursorPos(&mut cur).is_ok() {
                                    let dx = cur.x - lw.drag_start_cursor.x;
                                    let dy = cur.y - lw.drag_start_cursor.y;
                                    if dx.abs() > 3 || dy.abs() > 3 {
                                        lw.drag_moved = true;
                                    }
                                    if lw.drag_moved {
                                        let nx_raw = lw.drag_start_win.x + dx;
                                        let ny_raw = lw.drag_start_win.y + dy;
                                        let center = POINT {
                                            x: nx_raw + lw.w_px / 2,
                                            y: ny_raw + lw.h_px / 2,
                                        };
                                        let mon = monitor_from_point(center);
                                        let scale = (mon.dpi / 96.0).max(0.75);
                                        let work_w_dip = (mon.work_rect.right - mon.work_rect.left)
                                            as f32
                                            / scale;
                                        let work_h_dip = (mon.work_rect.bottom - mon.work_rect.top)
                                            as f32
                                            / scale;
                                        let raw_x_dip =
                                            (nx_raw - mon.work_rect.left) as f32 / scale;
                                        let raw_y_dip = (ny_raw - mon.work_rect.top) as f32 / scale;
                                        let my_id = lw.id;
                                        let w_dip = lw.w_dip;
                                        let h_dip = lw.h_dip;
                                        let others: Vec<WidgetRectDip> = host
                                            .live
                                            .values()
                                            .filter(|o| {
                                                if o.id == my_id {
                                                    return false;
                                                }
                                                let oc = POINT {
                                                    x: o.x_px + o.w_px / 2,
                                                    y: o.y_px + o.h_px / 2,
                                                };
                                                monitor_from_point(oc).hmonitor == mon.hmonitor
                                            })
                                            .map(|o| {
                                                WidgetRectDip::from_xywh(
                                                    (o.x_px - mon.work_rect.left) as f32 / scale,
                                                    (o.y_px - mon.work_rect.top) as f32 / scale,
                                                    o.w_dip,
                                                    o.h_dip,
                                                )
                                            })
                                            .collect();
                                        let snap = compute_smart_snap(
                                            raw_x_dip,
                                            raw_y_dip,
                                            w_dip,
                                            h_dip,
                                            &others,
                                            work_w_dip,
                                            work_h_dip,
                                            host.config.widgets.grid_size_dip,
                                            host.config.widgets.snap_to_grid,
                                        );
                                        let mon_idx = monitor_index_for_bounds(&mon);
                                        let items = &host.config.widgets.items;
                                        let src = items.iter().find(|w| w.id == my_id).cloned();
                                        let (cx, cy) =
                                            (raw_x_dip + w_dip * 0.5, raw_y_dip + h_dip * 0.5);
                                        // Over the middle of a same-size widget: join it in a stack.
                                        let stack_on = src.as_ref().and_then(|src| {
                                            let moved = WidgetInstance {
                                                monitor_index: mon_idx,
                                                ..src.clone()
                                            };
                                            items.iter().find(|t| {
                                                (cx - (t.x_dip + w_dip * 0.5)).abs() < w_dip * 0.3
                                                    && (cy - (t.y_dip + h_dip * 0.5)).abs()
                                                        < h_dip * 0.3
                                                    && can_merge_into_stack(&moved, t)
                                            })
                                        });
                                        let slot = match stack_on {
                                            Some(t) => DropSlot {
                                                x: t.x_dip,
                                                y: t.y_dip,
                                                merge: Some(t.id),
                                            },
                                            None => DropSlot {
                                                x: snap.x_dip,
                                                y: snap.y_dip,
                                                merge: None,
                                            },
                                        };
                                        let rad = src
                                            .map(|w| {
                                                w.size.corner_radius_for(host.tokens.radii.scale)
                                            })
                                            .unwrap_or(glass_core::R_WIDGET);
                                        // The widget itself follows the pointer; the frame shows
                                        // where it will settle.
                                        let (nx, ny) = (nx_raw, ny_raw);
                                        if let Some(lw_m) = host.live.get_mut(&raw) {
                                            lw_m.glide = None;
                                            lw_m.x_px = nx;
                                            lw_m.y_px = ny;
                                            lw_m.drop_slot = Some(slot);
                                        }
                                        if host.guide_overlay.is_none() {
                                            host.guide_overlay = WidgetGuideOverlay::new();
                                        }
                                        if let Some(ref mut ov) = host.guide_overlay {
                                            ov.render_guides(
                                                mon.work_rect,
                                                mon.dpi,
                                                WidgetRectDip::from_xywh(
                                                    slot.x, slot.y, w_dip, h_dip,
                                                ),
                                                rad,
                                                &if slot.merge.is_some() {
                                                    SnapResult::default()
                                                } else {
                                                    snap
                                                },
                                                host.config.widgets.grid_size_dip,
                                                host.config.widgets.snap_to_grid
                                                    && host.config.widgets.show_grid_overlay
                                                    && slot.merge.is_none(),
                                                &host.tokens,
                                            );
                                        }
                                        deferred_move = Some((nx, ny));
                                    }
                                }
                            } else if let Some(inst) = host
                                .config
                                .widgets
                                .items
                                .iter()
                                .find(|w| w.id == lw.id)
                                .cloned()
                            {
                                let x = x_px as f32 * 96.0 / lw.dpi;
                                let y = y_px as f32 * 96.0 / lw.dpi;
                                let next = hit_test_live_widget(
                                    &inst,
                                    lw,
                                    x,
                                    y,
                                    lw.hovered,
                                    host.config.media.lyrics_enabled,
                                );
                                if next != lw.hovered_action {
                                    lw.hovered_action = next;
                                    need_render = true;
                                }
                            }
                        }
                        if need_render {
                            host.render_widget_by_hwnd(raw);
                        }
                    }
                }
            });
            if let Some((nx, ny)) = deferred_move {
                let z_after = WIDGETS_HOST.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref()?.live.get(&raw).map(|lw| lw.z_after()))
                        .unwrap_or(HWND_BOTTOM)
                });
                let _ = SetWindowPos(hwnd, z_after, nx, ny, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(host) = g.as_mut() {
                            if let Some(inst) = host
                                .live
                                .get(&raw)
                                .and_then(|lw| host.widget_instance(lw.id).cloned())
                            {
                                let rad = inst.size.corner_radius_for(host.tokens.radii.scale);
                                let blur_en = host.tokens.effects.blur_enabled;
                                if let Some(lw) = host.live.get_mut(&raw) {
                                    let rad_px = (rad * lw.dpi / 96.0).round() as i32;
                                    if inst.kind == WidgetKind::PinnedWindow {
                                        if let Some(ref mut p) = lw.pinned_thumb {
                                            p.reposition_only(
                                                hwnd, nx, ny, lw.w_px, lw.h_px, rad_px, lw.topmost,
                                            );
                                        }
                                    }
                                    if let WidgetBackdrop::Win10(ref bd) = lw.backdrop {
                                        if !lw.pin_live() {
                                            bd.sync_pair_rounded(
                                                hwnd,
                                                lw.z_after(),
                                                nx,
                                                ny,
                                                lw.w_px,
                                                lw.h_px,
                                                rad_px,
                                                SWP_NOACTIVATE,
                                                blur_en,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        if let Some(lw) = host.live.get_mut(&raw) {
                            lw.tracking_mouse = false;
                            if !lw.dragging && lw.pressed_action.take().is_some() {
                                lw.hovered = false;
                                lw.hovered_action = None;
                                host.render_widget_by_hwnd(raw);
                                return;
                            }
                            if lw.hovered || lw.hovered_action.is_some() {
                                lw.hovered = false;
                                lw.hovered_action = None;
                                host.render_widget_by_hwnd(raw);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut need_capture = false;
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        let locked = host.is_locked();
                        if let Some(lw) = host.live.get_mut(&raw) {
                            let inst = host
                                .config
                                .widgets
                                .items
                                .iter()
                                .find(|w| w.id == lw.id)
                                .cloned();
                            let x = x_px as f32 * 96.0 / lw.dpi;
                            let y = y_px as f32 * 96.0 / lw.dpi;
                            let act = inst.as_ref().and_then(|i| {
                                hit_test_live_widget(
                                    i,
                                    lw,
                                    x,
                                    y,
                                    lw.hovered,
                                    host.config.media.lyrics_enabled,
                                )
                            });
                            // The cover still drags the widget; a click on it is told apart on
                            // release. A bar that cannot seek is part of the card too.
                            let seek = (act == Some(WidgetHitAction::MediaSeek))
                                .then(|| {
                                    let m = host.cached_media.as_ref()?;
                                    let i = inst.as_ref()?;
                                    (m.seek_enabled && m.duration_secs > 0)
                                        .then(|| seek_fraction(i.size, lw.w_dip, lw.h_dip, x))
                                })
                                .flatten();
                            let act = act.filter(|a| {
                                !matches!(
                                    a,
                                    WidgetHitAction::MediaSeek
                                        | WidgetHitAction::MediaOpenApp
                                        | WidgetHitAction::BatteryOpenSettings
                                        | WidgetHitAction::NotificationToggle(_)
                                        | WidgetHitAction::CalendarCell(_)
                                )
                            });
                            if let Some(frac) = seek {
                                lw.seek_drag = Some(frac);
                                lw.pressed_action = None;
                                lw.locked_click_body = false;
                                lw.dragging = false;
                                need_capture = true;
                                host.render_widget_by_hwnd(raw);
                            } else if act == Some(WidgetHitAction::ResizeNext) && !locked {
                                let mut cur = POINT::default();
                                let _ = GetCursorPos(&mut cur);
                                lw.pressed_action = None;
                                lw.locked_click_body = false;
                                lw.resizing = inst.as_ref().map(|i| i.size);
                                lw.drag_moved = false;
                                lw.drag_start_cursor = cur;
                                need_capture = true;
                            } else if act.is_some() {
                                // Do NOT call SetCapture() for button clicks on WS_EX_NOACTIVATE +
                                // HWND_BOTTOM widgets: Windows fires WM_CAPTURECHANGED on non-foreground
                                // windows before WM_LBUTTONUP, which previously swallowed every click.
                                lw.pressed_action = act;
                                lw.locked_click_body = false;
                                lw.dragging = false;
                                need_capture = false;
                                host.render_widget_by_hwnd(raw);
                            } else if !locked {
                                let mut cur = POINT::default();
                                let mut wr = RECT::default();
                                let _ = GetCursorPos(&mut cur);
                                let _ = GetWindowRect(hwnd, &mut wr);
                                lw.pressed_action = None;
                                lw.locked_click_body = false;
                                lw.dragging = true;
                                lw.drag_moved = false;
                                lw.drag_start_cursor = cur;
                                lw.drag_start_win = POINT {
                                    x: wr.left,
                                    y: wr.top,
                                };
                                need_capture = true;
                                host.render_widget_by_hwnd(raw);
                            } else {
                                lw.pressed_action = None;
                                lw.locked_click_body = true;
                                lw.dragging = false;
                            }
                        }
                    }
                }
            });
            if need_capture {
                // Call SetCapture AFTER releasing WIDGETS_HOST borrow (it can synchronously send WM_CAPTURECHANGED).
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            // IMPORTANT: Process drag completion & clicks BEFORE ReleaseCapture(), because
            // ReleaseCapture() synchronously dispatches WM_CAPTURECHANGED.
            let mut was_dragging = false;
            let modal = WIDGETS_HOST.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else {
                    return DeferredModal::None;
                };
                let Some(host) = g.as_mut() else {
                    return DeferredModal::None;
                };
                let mut result = DeferredModal::None;
                if let Some(lw) = host.live.get_mut(&raw) {
                    let widget_id = lw.id;
                    let x = x_px as f32 * 96.0 / lw.dpi;
                    let y = y_px as f32 * 96.0 / lw.dpi;
                    let on_click = host
                        .config
                        .widgets
                        .items
                        .iter()
                        .find(|w| w.id == widget_id)
                        .and_then(|i| {
                            hit_test_live_widget(
                                i,
                                lw,
                                x,
                                y,
                                true,
                                host.config.media.lyrics_enabled,
                            )
                        })
                        .filter(|a| {
                            matches!(
                                a,
                                WidgetHitAction::MediaOpenApp
                                    | WidgetHitAction::BatteryOpenSettings
                                    | WidgetHitAction::NotificationToggle(_)
                                    | WidgetHitAction::CalendarCell(_)
                            )
                        });
                    if let Some(frac) = lw.seek_drag.take() {
                        was_dragging = true;
                        host.commit_seek(frac);
                        host.render_widget_by_hwnd(raw);
                    } else if let Some(size) = lw.resizing.take() {
                        was_dragging = true;
                        let moved = std::mem::take(&mut lw.drag_moved);
                        if let Some(ref mut ov) = host.guide_overlay {
                            ov.hide_and_release();
                        }
                        let current = host.widget_instance(widget_id).map(|w| w.size);
                        if !moved {
                            // A plain click on the corner steps to the next size.
                            result = host.handle_widget_action(raw, WidgetHitAction::ResizeNext);
                        } else if current != Some(size) {
                            host.set_widget_size(widget_id, size);
                        }
                        host.render_widget_by_hwnd(raw);
                    } else if lw.dragging {
                        was_dragging = true;
                        let moved = lw.drag_moved;
                        lw.dragging = false;
                        lw.drag_moved = false;
                        if moved {
                            host.finish_drag(raw);
                        } else if is_edit_toolbar_open() {
                            // A click while editing only selects nothing: contents are at rest.
                        } else if let Some(click) = on_click {
                            result = host.handle_widget_action(raw, click);
                        } else if let Some(inst) = host.widget_instance(widget_id) {
                            match inst.active_stack_kind() {
                                WidgetKind::Notes => {
                                    result = DeferredModal::NoteEditor { widget_id };
                                }
                                WidgetKind::Photos if inst.photo_path.trim().is_empty() => {
                                    result = DeferredModal::PhotoPicker { widget_id };
                                }
                                _ => {}
                            }
                        }
                        host.render_widget_by_hwnd(raw);
                    } else if let Some(pressed) = lw.pressed_action.take() {
                        let x = x_px as f32 * 96.0 / lw.dpi;
                        let y = y_px as f32 * 96.0 / lw.dpi;
                        let hit_now = host
                            .config
                            .widgets
                            .items
                            .iter()
                            .find(|w| w.id == widget_id)
                            .and_then(|i| {
                                hit_test_live_widget(
                                    i,
                                    lw,
                                    x,
                                    y,
                                    true,
                                    host.config.media.lyrics_enabled,
                                )
                            });
                        if hit_now == Some(pressed) {
                            result = host.handle_widget_action(raw, pressed);
                        }
                        host.render_widget_by_hwnd(raw);
                    } else if lw.locked_click_body {
                        lw.locked_click_body = false;
                        if let Some(click) = on_click {
                            result = host.handle_widget_action(raw, click);
                        } else if let Some(inst) = host.widget_instance(widget_id) {
                            match inst.active_stack_kind() {
                                WidgetKind::Notes => {
                                    result = DeferredModal::NoteEditor { widget_id };
                                }
                                WidgetKind::Photos if inst.photo_path.trim().is_empty() => {
                                    result = DeferredModal::PhotoPicker { widget_id };
                                }
                                _ => {}
                            }
                        }
                    }
                }
                result
            });
            if was_dragging {
                let _ = ReleaseCapture();
            }
            execute_deferred_modal(modal);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let mut cur = POINT::default();
            let _ = GetCursorPos(&mut cur);
            let modal = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let host = g.as_ref()?;
                    let lw = host.live.get(&raw)?;
                    Some(DeferredModal::ContextMenu {
                        widget_id: lw.id,
                        screen_x: cur.x,
                        screen_y: cur.y,
                    })
                })
            });
            if let Some(m) = modal {
                execute_deferred_modal(m);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let raw_delta = (wparam.0 >> 16) as i16;
            let delta = glass_gfx::wheel_page(hwnd.0 as isize, raw_delta);
            if delta == 0 {
                return LRESULT(0);
            }
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        let wid = host.live.get(&raw).map(|lw| lw.id);
                        if let Some(wid) = wid {
                            let lyrics = host.config.media.lyrics_enabled;
                            let mut new_kind = None;
                            if let Some(inst) = host.widget_instance_mut(wid) {
                                if inst.turn_page(delta < 0, lyrics) {
                                    new_kind = Some(inst.active_stack_kind());
                                }
                            }
                            if let Some(inst) = host.widget_instance_mut(wid) {
                                if inst.kind == WidgetKind::Clock {
                                    let next = inst.clock_mode.next();
                                    inst.clock_mode = if delta < 0 { next } else { next.next() };
                                    let _ =
                                        SetTimer(host.coord_hwnd, TIMER_STACK_SAVE_ID, 600, None);
                                    host.sync_timers();
                                    host.emit_timer_snapshot();
                                    host.render_widget_by_hwnd(raw);
                                }
                            }
                            let kind = host.widget_instance_mut(wid).map(|inst| inst.kind);
                            let step: i32 = if delta < 0 { 1 } else { -1 };
                            match kind {
                                Some(WidgetKind::Calendar) => {
                                    if let Some(lw) = host.live.get_mut(&raw) {
                                        lw.cal_selected = None;
                                        lw.cal_month_offset =
                                            (lw.cal_month_offset + step).clamp(-120, 120);
                                    }
                                    host.render_widget_by_hwnd(raw);
                                }
                                Some(WidgetKind::Photos) => {
                                    let turned = host
                                        .live
                                        .get_mut(&raw)
                                        .is_some_and(|lw| lw.cycle_photo(step as isize));
                                    if turned {
                                        host.render_widget_by_hwnd(raw);
                                    }
                                }
                                Some(WidgetKind::Notes) => {
                                    if let Some(inst) = host
                                        .widget_instance_mut(wid)
                                        .filter(|inst| !inst.note_others.is_empty())
                                    {
                                        inst.show_next_note();
                                        let _ = SetTimer(
                                            host.coord_hwnd,
                                            TIMER_STACK_SAVE_ID,
                                            600,
                                            None,
                                        );
                                        host.render_widget_by_hwnd(raw);
                                    }
                                }
                                _ => {}
                            }
                            if let Some(k) = new_kind {
                                let _ = SetTimer(host.coord_hwnd, TIMER_STACK_SAVE_ID, 600, None);
                                host.on_stack_cycled(raw, k);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        let Some(lw) = host.live.get_mut(&raw) else {
                            return;
                        };
                        if let Some(frac) = lw.seek_drag.take() {
                            host.commit_seek(frac);
                            host.render_widget_by_hwnd(raw);
                            return;
                        }
                        let resized = lw.resizing.take().is_some();
                        let dragged = std::mem::take(&mut lw.dragging);
                        let moved = std::mem::take(&mut lw.drag_moved);
                        if resized {
                            if let Some(ref mut ov) = host.guide_overlay {
                                ov.hide_and_release();
                            }
                        }
                        if dragged && moved {
                            host.finish_drag(raw);
                        }
                        if resized || dragged {
                            host.render_widget_by_hwnd(raw);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
