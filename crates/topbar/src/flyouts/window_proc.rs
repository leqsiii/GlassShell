//! The window procedure of every flyout.

use super::*;

pub(super) unsafe extern "system" fn flyout_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        flyout_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub(super) unsafe fn flyout_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if glass_gfx::is_user_input(msg)
        && FLYOUT.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
    match msg {
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "flyout") {
                            st.media_thumbs.clear();
                            st.tray_bitmaps.clear();
                            *st.app_icons.get_mut() =
                                BoundedLruCache::new(APP_ICON_CACHE_MAX, 0, None);
                            st.ensure_app_icons_loaded();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut use_ibeam = false;
                FLYOUT.with(|c| {
                    if let Ok(guard) = c.try_borrow() {
                        if let Some(st) = guard.as_ref() {
                            if let FlyoutKind::Wifi {
                                ref status,
                                ref password_target,
                                ref error_msg,
                                ..
                            } = st.kind
                            {
                                if password_target.is_some() {
                                    let mut pt = POINT::default();
                                    if windows::Win32::UI::WindowsAndMessaging::GetCursorPos(
                                        &mut pt,
                                    )
                                    .is_ok()
                                    {
                                        let _ = windows::Win32::Graphics::Gdi::ScreenToClient(
                                            hwnd, &mut pt,
                                        );
                                        let x = pt.x as f32 * 96.0 / st.dpi;
                                        let y = pt.y as f32 * 96.0 / st.dpi;
                                        let wl = compute_wifi_layout_ex(
                                            status,
                                            true,
                                            error_msg.is_some(),
                                        );
                                        if let Some(py) = wl.pwd_box_y {
                                            if x >= 18.0
                                                && x <= st.width - 48.0
                                                && y >= py + 24.0
                                                && y <= py + 58.0
                                            {
                                                use_ibeam = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
                let cur = LoadCursorW(None, if use_ibeam { IDC_IBEAM } else { IDC_ARROW })
                    .unwrap_or_default();
                let _ = SetCursor(cur);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut capture = false;
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let has_master_slider = match &st.kind {
                            FlyoutKind::Sound { .. } | FlyoutKind::Microphone { .. } => true,
                            FlyoutKind::Display {
                                ddc_available,
                                displays,
                                ..
                            } => *ddc_available && displays.len() < 2,
                            _ => false,
                        };
                        let mut display_drag_started = false;
                        if let FlyoutKind::Display {
                            ref displays,
                            hdr_supported,
                            ..
                        } = st.kind
                        {
                            let dl = compute_display_layout_ex(
                                hdr_supported,
                                displays.len(),
                                warmth_slider_shown(),
                            );
                            if displays.len() >= 2 {
                                for di in 0..displays.len().min(4) {
                                    let sy = dl.sliders_start_y + di as f32 * dl.slider_step_y;
                                    let sr = D2D_RECT_F {
                                        left: 16.0,
                                        top: sy + 13.0,
                                        right: st.width - 16.0,
                                        bottom: sy + 43.0,
                                    };
                                    if rect_hit(sr, x, y) {
                                        st.drag_target = DragTarget::DisplaySlider(di);
                                        capture = true;
                                        display_drag_started = true;
                                        st.update_slider(x);
                                        break;
                                    }
                                }
                            }
                            if !display_drag_started {
                                if let Some(wy) = dl.warmth_y {
                                    let wr = display_warmth_slider_rect(st.width, wy);
                                    if x >= wr.left - 6.0
                                        && x <= wr.right + 6.0
                                        && y >= wy
                                        && y <= wy + 28.0
                                    {
                                        st.drag_target = DragTarget::DisplayNightLightWarmth;
                                        capture = true;
                                        display_drag_started = true;
                                        st.update_slider(x);
                                    }
                                }
                            }
                        }
                        if display_drag_started {
                            // handled above
                        } else if has_master_slider && rect_hit(st.slider_rect(), x, y) {
                            st.drag_target = DragTarget::MasterSlider;
                            capture = true;
                            st.update_slider(x);
                        } else if st
                            .media_seek_bar_rect()
                            .map(|r| rect_hit(r, x, y))
                            .unwrap_or(false)
                        {
                            st.drag_target = DragTarget::MediaSeek;
                            capture = true;
                            st.update_slider(x);
                        } else if st
                            .media_volume_bar_rect()
                            .map(|r| rect_hit(r, x, y))
                            .unwrap_or(false)
                        {
                            st.drag_target = DragTarget::MediaVolume;
                            capture = true;
                            st.update_slider(x);
                        } else if let Some(sl) = st.sound_layout() {
                            if let FlyoutKind::Sound {
                                ref app_sessions,
                                ref devices,
                                app_scroll,
                                routing_supported,
                                ..
                            } = st.kind
                            {
                                let rtl = st.lang.is_rtl();
                                let mut hit_route_pill = false;
                                if !SOUND_APPS_COLLAPSED.load(Ordering::Relaxed)
                                    && routing_supported
                                    && devices.len() > 1
                                {
                                    for slot in 0..sl.visible_apps {
                                        let idx = app_scroll + slot;
                                        if idx >= app_sessions.len() {
                                            break;
                                        }
                                        if sl.has_sys_first && slot == 0 && app_scroll == 0 {
                                            continue;
                                        }
                                        if should_show_app_route_pill(
                                            &app_sessions[idx],
                                            devices.len(),
                                            routing_supported,
                                        ) && rect_hit(
                                            app_route_pill_rect(st.width, &sl, slot, rtl),
                                            x,
                                            y,
                                        ) {
                                            st.pressed_route_slot = Some(slot);
                                            hit_route_pill = true;
                                            st.render();
                                            break;
                                        }
                                    }
                                }
                                if !hit_route_pill {
                                    for slot in 0..sl.visible_apps {
                                        let idx = app_scroll + slot;
                                        if idx >= app_sessions.len() {
                                            break;
                                        }
                                        let (_, sr) = st.app_row_rects(&sl, slot);
                                        let hit_sr = D2D_RECT_F {
                                            left: sr.left - 4.0,
                                            top: sr.top - 5.0,
                                            right: sr.right + 4.0,
                                            bottom: sr.bottom + 5.0,
                                        };
                                        if rect_hit(hit_sr, x, y) {
                                            st.drag_target = DragTarget::AppSlider(idx);
                                            capture = true;
                                            st.update_slider(x);
                                            break;
                                        }
                                    }
                                }
                            }
                        } else {
                            let tray_down = if let FlyoutKind::SystemTray {
                                ref icons,
                                cols,
                                ref mut drag_icon,
                                ..
                            } = st.kind
                            {
                                if let Some(idx) = hit_test_tray_grid(x, y, cols, icons.len()) {
                                    *drag_icon = Some((idx, x, y));
                                    Some((icons[idx].key, cols, idx))
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            if let Some((key, cols, idx)) = tray_down {
                                let rect = st.tray_cell_screen_rect(cols, idx);
                                hide_tray_tooltip();
                                let sx = st.win_x_px + x_px;
                                let sy = st.win_y_px + y_px;
                                if let Some(ref mut disp) = st.tray_dispatcher {
                                    disp(key, TrayMouseEvent::LeftDown, sx, sy, rect);
                                }
                                capture = true;
                            } else if let FlyoutKind::Media {
                                ref sessions,
                                selected,
                                viz_enabled,
                                lyrics_on,
                                ..
                            } = st.kind
                            {
                                let viz_off = media_viz_offset(viz_enabled, lyrics_on);
                                let top_off = if sessions.len() > 1 { 34.0 } else { 0.0 };
                                let art_top = 16.0 + top_off;
                                let mt = media_transport_layout(st.width, art_top, viz_off);
                                let sel_idx = selected.min(sessions.len().saturating_sub(1));
                                let (shuffle_sup, repeat_sup) = sessions
                                    .get(sel_idx)
                                    .map(|s| (s.info.shuffle_supported, s.info.repeat_supported))
                                    .unwrap_or((false, false));
                                if let Some(hit_btn) = mt.hit_test(x, y, shuffle_sup, repeat_sup) {
                                    st.pressed_media_btn = Some(hit_btn as u8);
                                    st.render();
                                }
                            }
                        }
                    }
                }
            });
            if capture {
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let hit = if let FlyoutKind::SystemTray {
                            ref icons, cols, ..
                        } = st.kind
                        {
                            hit_test_tray_grid(x, y, cols, icons.len())
                                .map(|idx| (icons[idx].key, cols, idx))
                        } else {
                            None
                        };
                        if let Some((key, cols, idx)) = hit {
                            let rect = st.tray_cell_screen_rect(cols, idx);
                            hide_tray_tooltip();
                            let sx = st.win_x_px + x_px;
                            let sy = st.win_y_px + y_px;
                            if let Some(ref mut disp) = st.tray_dispatcher {
                                disp(key, TrayMouseEvent::LeftDoubleClick, sx, sy, rect);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MBUTTONDOWN | WM_MBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let ev = if msg == WM_MBUTTONDOWN {
                TrayMouseEvent::MiddleDown
            } else {
                TrayMouseEvent::MiddleUp
            };
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let hit = if let FlyoutKind::SystemTray {
                            ref icons, cols, ..
                        } = st.kind
                        {
                            hit_test_tray_grid(x, y, cols, icons.len())
                                .map(|idx| (icons[idx].key, cols, idx))
                        } else {
                            None
                        };
                        if let Some((key, cols, idx)) = hit {
                            let rect = st.tray_cell_screen_rect(cols, idx);
                            hide_tray_tooltip();
                            let sx = st.win_x_px + x_px;
                            let sy = st.win_y_px + y_px;
                            if let Some(ref mut disp) = st.tray_dispatcher {
                                disp(key, ev, sx, sy, rect);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        st.end_tray_hover();
                        let mut dirty = st.surface.move_pointer(None);
                        dirty |= st.hover_row.take().is_some();
                        if st.hover_route_slot.take().is_some() {
                            hide_tray_tooltip();
                            dirty = true;
                        }
                        if st.pressed_route_slot.take().is_some()
                            || st.pressed_media_btn.take().is_some()
                        {
                            dirty = true;
                        }
                        match &mut st.kind {
                            FlyoutKind::Media { hovered_btn, .. } => {
                                st.player_lyrics.borrow_mut().hovered = None;
                                if hovered_btn.take().is_some() {
                                    dirty = true;
                                }
                            }
                            FlyoutKind::SystemTray {
                                hovered,
                                hovered_hidden,
                                ..
                            } => {
                                if hovered.take().is_some() || hovered_hidden.take().is_some() {
                                    hide_tray_tooltip();
                                    dirty = true;
                                }
                            }
                            _ => {}
                        }
                        if dirty {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dpi = new_dpi;
                            st.win_x_px = r.left;
                            st.target_y_px = r.top;
                            st.win_y_px = r.top;
                            st.last_applied_y_px = r.top;
                            st.w_px = (st.width * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (st.height * new_dpi / 96.0).round().max(1.0) as i32;
                            st.sync_window_and_backdrop(
                                st.win_y_px,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                                true,
                            );
                            let _ = st.surface.resize(st.w_px as u32, st.h_px as u32, new_dpi);
                            *st.cached_fonts.get_mut() = None;
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if !st.tracking_mouse {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            st.tracking_mouse = true;
                        }
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        st.surface.set_pointer(Some((x, y)));
                        if st.drag_target != DragTarget::None {
                            st.update_slider(x);
                        } else if st.show_back
                            && matches!(
                                st.kind,
                                FlyoutKind::Sound { .. }
                                    | FlyoutKind::Wifi { .. }
                                    | FlyoutKind::Bluetooth { .. }
                                    | FlyoutKind::Battery { .. }
                                    | FlyoutKind::Projection { .. }
                                    | FlyoutKind::Display { .. }
                            )
                            && rect_hit(st.back_btn_rect(), x, y)
                        {
                            if st.hover_row != Some(998) {
                                st.hover_row = Some(998);
                                st.render();
                            }
                        } else if matches!(
                            st.kind,
                            FlyoutKind::Sound { .. }
                                | FlyoutKind::Wifi { .. }
                                | FlyoutKind::Bluetooth { .. }
                                | FlyoutKind::Battery { .. }
                                | FlyoutKind::Projection { .. }
                                | FlyoutKind::Display { .. }
                        ) && rect_hit(st.header_gear_rect(), x, y)
                        {
                            if st.hover_row != Some(997) {
                                st.hover_row = Some(997);
                                st.render();
                            }
                        } else if matches!(
                            st.kind,
                            FlyoutKind::Battery { ref details, .. } if details.present
                        ) && rect_hit(st.bat_health_btn_rect(), x, y)
                        {
                            if st.hover_row != Some(996) {
                                st.hover_row = Some(996);
                                st.render();
                            }
                        } else if let Some(sl) = st.sound_layout() {
                            if let FlyoutKind::Sound {
                                ref spatial_options,
                                ref devices,
                                ref input_devices,
                                ref app_sessions,
                                app_scroll,
                                routing_supported,
                                ..
                            } = st.kind
                            {
                                let rtl = st.lang.is_rtl();
                                let mut next_route_slot = None;
                                if !SOUND_APPS_COLLAPSED.load(Ordering::Relaxed)
                                    && routing_supported
                                    && devices.len() > 1
                                {
                                    for slot in 0..sl.visible_apps {
                                        let idx = app_scroll + slot;
                                        if idx >= app_sessions.len() {
                                            break;
                                        }
                                        if sl.has_sys_first && slot == 0 && app_scroll == 0 {
                                            continue;
                                        }
                                        if should_show_app_route_pill(
                                            &app_sessions[idx],
                                            devices.len(),
                                            routing_supported,
                                        ) && rect_hit(
                                            app_route_pill_rect(st.width, &sl, slot, rtl),
                                            x,
                                            y,
                                        ) {
                                            next_route_slot = Some(slot);
                                            break;
                                        }
                                    }
                                }
                                let next_row = if sl.has_spatial
                                    && !SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed)
                                    && y >= sl.spatial_start_y
                                    && y < sl.spatial_end_y
                                {
                                    let idx = ((y - sl.spatial_start_y) / 30.0) as usize;
                                    (idx < spatial_options.len().min(sl.visible_spatial))
                                        .then_some(idx)
                                } else if y >= sl.devices_start_y && y < sl.devices_end_y {
                                    let idx = ((y - sl.devices_start_y) / 32.0) as usize;
                                    (idx < devices.len().min(4)).then_some(100 + idx)
                                } else if y >= sl.input_start_y && y < sl.input_end_y {
                                    let idx = ((y - sl.input_start_y) / 32.0) as usize;
                                    (idx < input_devices.len().min(4)).then_some(200 + idx)
                                } else {
                                    None
                                };
                                if next_row != st.hover_row
                                    || next_route_slot != st.hover_route_slot
                                {
                                    let route_changed = next_route_slot != st.hover_route_slot;
                                    let route_tip = if route_changed {
                                        next_route_slot.and_then(|slot| {
                                            let sess = app_sessions.get(app_scroll + slot)?;
                                            let full_label = match sess
                                                .routed_device_id
                                                .as_deref()
                                                .filter(|id| !id.is_empty())
                                                .and_then(|id| {
                                                    devices
                                                        .iter()
                                                        .find(|d| d.id.eq_ignore_ascii_case(id))
                                                }) {
                                                Some(dev) => dev.name.clone(),
                                                None => {
                                                    let sys_def = st.lang.t("sound.system_default");
                                                    match devices
                                                        .iter()
                                                        .find(|d| d.is_default)
                                                        .or_else(|| devices.first())
                                                    {
                                                        Some(def_dev) => {
                                                            format!("{sys_def} — {}", def_dev.name)
                                                        }
                                                        None => sys_def.to_string(),
                                                    }
                                                }
                                            };
                                            let pill_r =
                                                app_route_pill_rect(st.width, &sl, slot, rtl);
                                            let cx_px = st.win_x_px
                                                + (((pill_r.left + pill_r.right) * 0.5) * st.dpi
                                                    / 96.0)
                                                    .round()
                                                    as i32;
                                            let by_px = st.win_y_px
                                                + ((pill_r.bottom + 4.0) * st.dpi / 96.0).round()
                                                    as i32;
                                            Some((cx_px, by_px, full_label, st.theme.clone()))
                                        })
                                    } else {
                                        None
                                    };
                                    st.hover_row = next_row;
                                    st.hover_route_slot = next_route_slot;
                                    st.render();
                                    if route_changed {
                                        if let Some((cx_px, by_px, full_label, theme_cfg)) =
                                            route_tip
                                        {
                                            show_flyout_tooltip_themed(
                                                cx_px,
                                                by_px,
                                                &full_label,
                                                &theme_cfg,
                                            );
                                        } else {
                                            hide_tray_tooltip();
                                        }
                                    }
                                }
                            }
                        } else if let FlyoutKind::KeyboardLayout { ref layouts, .. } = st.kind {
                            let count = layouts.len().min(6);
                            let list_end = 12.0 + count as f32 * 32.0;
                            let act_start = list_end + 12.0;
                            let next = if y >= 12.0 && y < list_end {
                                let idx = ((y - 12.0) / 32.0) as usize;
                                (idx < count).then_some(idx)
                            } else if y >= act_start && y < act_start + 30.0 {
                                Some(100)
                            } else if y >= act_start + 30.0 && y < act_start + 64.0 {
                                Some(101)
                            } else if y >= act_start + 64.0 {
                                Some(102)
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Bluetooth {
                            available,
                            radio_on,
                            dev_scroll,
                            ref devices,
                            ..
                        } = st.kind
                        {
                            let gear = st.header_gear_rect();
                            let next = if available
                                && radio_on
                                && (11.0..=37.0).contains(&y)
                                && x >= gear.left - 83.0
                                && x < gear.left - 55.0
                            {
                                Some(995)
                            } else if !available || !radio_on {
                                (y >= 52.0 && y < st.height - 6.0).then_some(0)
                            } else if !devices.is_empty() {
                                let start = dev_scroll.min(devices.len().saturating_sub(1));
                                bt_visible_device_row_rects(st.width, devices, dev_scroll)
                                    .into_iter()
                                    .find(|(_, r)| rect_hit(*r, x, y))
                                    .map(|(idx, _)| idx.saturating_sub(start))
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Calendar {
                            view_year,
                            view_month,
                            ref notifications,
                            ref expanded_app,
                            notif_scroll,
                            ..
                        } = st.kind
                        {
                            let rtl = st.lang.is_rtl();
                            let sep = cal_sep_y(view_year, view_month);
                            let hdr_top = sep + 10.0;
                            let has_notifs = !notifications.is_empty();
                            let (dnd_r, clear_r) = if rtl {
                                let cr = D2D_RECT_F {
                                    left: 14.0,
                                    top: hdr_top + 1.0,
                                    right: 106.0,
                                    bottom: hdr_top + 23.0,
                                };
                                let dr = D2D_RECT_F {
                                    left: 112.0,
                                    top: hdr_top,
                                    right: 136.0,
                                    bottom: hdr_top + 24.0,
                                };
                                (dr, cr)
                            } else {
                                let cr = D2D_RECT_F {
                                    left: st.width - 106.0,
                                    top: hdr_top + 1.0,
                                    right: st.width - 14.0,
                                    bottom: hdr_top + 23.0,
                                };
                                let dr = D2D_RECT_F {
                                    left: st.width - 136.0,
                                    top: hdr_top,
                                    right: st.width - 112.0,
                                    bottom: hdr_top + 24.0,
                                };
                                (dr, cr)
                            };
                            let mut next = None;
                            if rect_hit(dnd_r, x, y) {
                                next = Some(198);
                            } else if rect_hit(clear_r, x, y) {
                                next = Some(199);
                            } else if !has_notifs && y >= st.height - 46.0 {
                                next = Some(200);
                            } else if (8.0..=44.0).contains(&y) {
                                let (today_btn, prev_r, next_r) = if rtl {
                                    (
                                        D2D_RECT_F {
                                            left: 72.0,
                                            top: 12.0,
                                            right: 124.0,
                                            bottom: 40.0,
                                        },
                                        D2D_RECT_F {
                                            left: 40.0,
                                            top: 12.0,
                                            right: 68.0,
                                            bottom: 40.0,
                                        },
                                        D2D_RECT_F {
                                            left: 12.0,
                                            top: 12.0,
                                            right: 38.0,
                                            bottom: 40.0,
                                        },
                                    )
                                } else {
                                    (
                                        D2D_RECT_F {
                                            left: st.width - 124.0,
                                            top: 12.0,
                                            right: st.width - 70.0,
                                            bottom: 40.0,
                                        },
                                        D2D_RECT_F {
                                            left: st.width - 68.0,
                                            top: 12.0,
                                            right: st.width - 40.0,
                                            bottom: 40.0,
                                        },
                                        D2D_RECT_F {
                                            left: st.width - 38.0,
                                            top: 12.0,
                                            right: st.width - 12.0,
                                            bottom: 40.0,
                                        },
                                    )
                                };
                                if rect_hit(today_btn, x, y) {
                                    next = Some(102);
                                } else if rect_hit(prev_r, x, y) {
                                    next = Some(100);
                                } else if rect_hit(next_r, x, y) {
                                    next = Some(101);
                                }
                            } else if y >= CAL_GRID_TOP_DIP
                                && y < sep
                                && x >= 14.0
                                && x <= st.width - 14.0
                            {
                                let cell_w = (st.width - 28.0) / 7.0;
                                let raw_col = ((x - 14.0) / cell_w) as u32;
                                let col = if rtl {
                                    6u32.saturating_sub(raw_col.min(6))
                                } else {
                                    raw_col.min(6)
                                };
                                let row = ((y - CAL_GRID_TOP_DIP) / CAL_CELL_H_DIP) as u32;
                                let (first_col, days) = region_month_layout(view_year, view_month);
                                let idx = row * 7 + col;
                                if idx >= first_col && idx < first_col + days {
                                    next = Some((idx - first_col + 1) as usize);
                                }
                            } else if has_notifs && y >= sep + 42.0 {
                                let groups = group_notifications_by_app(notifications);
                                let mut gy = sep + 42.0;
                                for (drawn, (gi, g)) in
                                    groups.iter().enumerate().skip(notif_scroll).enumerate()
                                {
                                    if drawn >= CAL_MAX_VISIBLE_GROUPS {
                                        break;
                                    }
                                    let is_exp = expanded_app
                                        .as_deref()
                                        .map(|n| n.eq_ignore_ascii_case(&g.app_name))
                                        .unwrap_or(false);
                                    let card_count = if is_exp && g.items.len() > 1 {
                                        g.items.len().min(3)
                                    } else {
                                        1
                                    };
                                    for ci in 0..card_count {
                                        let card_r = D2D_RECT_F {
                                            left: 14.0,
                                            top: gy,
                                            right: st.width - 14.0,
                                            bottom: gy + CAL_NOTIF_CARD_H_DIP,
                                        };
                                        if rect_hit(card_r, x, y) {
                                            let cx = if rtl {
                                                card_r.left + 18.0
                                            } else {
                                                card_r.right - 18.0
                                            };
                                            let cy = card_r.top + 18.0;
                                            next = if (x - cx).powi(2) + (y - cy).powi(2)
                                                <= 13.0_f32.powi(2)
                                            {
                                                Some(600 + gi * 10 + ci)
                                            } else {
                                                Some(300 + gi * 10 + ci)
                                            };
                                            break;
                                        }
                                        gy += CAL_NOTIF_CARD_H_DIP + if is_exp { 6.0 } else { 0.0 };
                                    }
                                    if next.is_some() {
                                        break;
                                    }
                                    if !is_exp {
                                        gy += if g.items.len() > 1 {
                                            CAL_NOTIF_PEEK_DIP
                                        } else {
                                            0.0
                                        } + CAL_NOTIF_GAP_DIP;
                                    } else {
                                        gy += 4.0;
                                    }
                                }
                            }
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Wifi {
                            ref status,
                            net_scroll,
                            ref password_target,
                            ref error_msg,
                            ..
                        } = st.kind
                        {
                            let wl = compute_wifi_layout_ex(
                                status,
                                password_target.is_some(),
                                error_msg.is_some(),
                            );
                            let other_nets = wifi_other_networks(status);
                            let other_len = other_nets.len();
                            let next = if let Some(wy) = wl.wifi_conn_y.filter(|&wy| {
                                status.connected && y >= wy && y <= wy + WIFI_LINK_ROW_H
                            }) {
                                let disc_r = wifi_disconnect_pill_rect(st.width, wy);
                                let forg_r = wifi_forget_pill_rect(st.width, wy);
                                if rect_hit(disc_r, x, y) {
                                    Some(905)
                                } else if rect_hit(forg_r, x, y) {
                                    Some(904)
                                } else {
                                    Some(901)
                                }
                            } else if wl.show_other_section
                                && status.radio_on
                                && !status.location_restricted
                                && x >= st.width - 42.0
                                && y >= wl.other_hdr_y - 4.0
                                && y <= wl.other_hdr_y + 24.0
                            {
                                Some(902)
                            } else if wl.show_other_section
                                && status.radio_on
                                && status.location_restricted
                                && rect_hit(wifi_location_cta_rect(st.width, wl.location_y), x, y)
                            {
                                Some(906)
                            } else if wl.show_other_section
                                && status.radio_on
                                && !status.location_restricted
                                && other_nets.is_empty()
                                && y >= wl.other_list_y
                                && y <= wl.other_list_y + 34.0
                            {
                                Some(903)
                            } else if wl.show_other_section
                                && status.radio_on
                                && y >= wl.other_list_y
                                && y < st.height - 4.0
                            {
                                let slot = ((y - wl.other_list_y) / 34.0) as usize;
                                (slot < wl.visible_other && net_scroll + slot < other_len)
                                    .then_some(slot)
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Display {
                            ref displays,
                            hdr_supported,
                            ..
                        } = st.kind
                        {
                            let dl = compute_display_layout_ex(
                                hdr_supported,
                                displays.len(),
                                warmth_slider_shown(),
                            );
                            let next = if dl
                                .link_all_y
                                .map(|ly| rect_hit(display_link_all_rect(st.width, ly), x, y))
                                .unwrap_or(false)
                            {
                                Some(30)
                            } else if y >= dl.rows_start_y && y < dl.rows_start_y + 34.0 {
                                Some(0)
                            } else if y >= dl.rows_start_y + 34.0 && y < dl.rows_start_y + 68.0 {
                                Some(1)
                            } else if dl.hdr_y.map(|hy| y >= hy && y < hy + 34.0).unwrap_or(false) {
                                Some(2)
                            } else if y >= dl.proj_y && y <= dl.proj_y + 34.0 {
                                let btn_w = 34.0_f32;
                                let btn_gap = 6.0_f32;
                                let start_px = st.width - 16.0 - (4.0 * btn_w + 3.0 * btn_gap);
                                let mut hit = None;
                                for idx in 0..4usize {
                                    let bl = start_px + idx as f32 * (btn_w + btn_gap);
                                    if x >= bl && x <= bl + btn_w {
                                        hit = Some(20 + idx);
                                        break;
                                    }
                                }
                                hit
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Media {
                            ref sessions,
                            selected,
                            ref mut hovered_btn,
                            viz_enabled,
                            lyrics_on,
                            lyrics,
                            ..
                        } = st.kind
                        {
                            let viz_off = media_viz_offset(viz_enabled, lyrics_on);
                            let top_off = if sessions.len() > 1 { 34.0 } else { 0.0 };
                            let art_top = 16.0 + top_off;
                            let bar_y = art_top + 68.0 + viz_off;
                            let mt = media_transport_layout(st.width, art_top, viz_off);
                            let vol_cy = art_top + 158.0 + viz_off;
                            let sel_idx = selected.min(sessions.len().saturating_sub(1));
                            let (shuffle_sup, repeat_sup) = sessions
                                .get(sel_idx)
                                .map(|s| (s.info.shuffle_supported, s.info.repeat_supported))
                                .unwrap_or((false, false));
                            let can_seek = sessions
                                .get(sel_idx)
                                .map(|s| {
                                    !s.info.is_live
                                        && s.info.seek_enabled
                                        && s.info.duration_secs > 0
                                })
                                .unwrap_or(false);
                            let mut words = st.player_lyrics.borrow_mut();
                            let line = words.line_at(x, y).filter(|_| lyrics_on);
                            let line_changed = std::mem::replace(&mut words.hovered, line) != line;
                            drop(words);
                            let next = if sessions.len() > 1 && (8.0..=36.0).contains(&y) {
                                let need_nav = sessions.len() > 3;
                                let vis_count = sessions.len().min(3);
                                let left_x = if need_nav { 38.0_f32 } else { 12.0_f32 };
                                let right_x = if need_nav {
                                    st.width - 74.0
                                } else {
                                    st.width - 12.0
                                };
                                let avail_w = (right_x - left_x).max(60.0);
                                let track_pad = 2.5_f32;
                                let seg_gap = 3.0_f32;
                                let inner_w = (avail_w - track_pad * 2.0).max(48.0);
                                let chip_w =
                                    (inner_w - (vis_count - 1) as f32 * seg_gap) / vis_count as f32;
                                let mut hit_seg = None;
                                for slot in 0..vis_count {
                                    let cx0 = left_x + track_pad + slot as f32 * (chip_w + seg_gap);
                                    if x >= cx0 && x <= cx0 + chip_w {
                                        hit_seg = Some(20 + slot as u8);
                                        break;
                                    }
                                }
                                hit_seg
                            } else if let Some(hit_btn) = mt.hit_test(x, y, shuffle_sup, repeat_sup)
                            {
                                Some(hit_btn as u8)
                            } else if lyrics.enabled
                                && media_lyrics_button_hit(st.width, art_top, x, y)
                            {
                                Some(11)
                            } else if line.is_some() {
                                Some(12)
                            } else if y >= art_top
                                && y <= art_top + 20.0
                                && x >= 86.0
                                && x <= st.width - 16.0
                            {
                                Some(4)
                            } else if can_seek
                                && y >= bar_y - 10.0
                                && y <= bar_y + 10.0
                                && x >= 56.0
                                && x <= st.width - 56.0
                            {
                                Some(5)
                            } else if (y - vol_cy).abs() <= 14.0 && (14.0..=42.0).contains(&x) {
                                Some(9)
                            } else if (y - vol_cy).abs() <= 13.0
                                && x >= 46.0
                                && x <= st.width - 50.0
                            {
                                Some(10)
                            } else {
                                None
                            };
                            if next != *hovered_btn || line_changed {
                                *hovered_btn = next;
                                st.render();
                            }
                        } else if let FlyoutKind::SystemTray {
                            ref icons,
                            ref hidden_apps,
                            cols,
                            ref mut hovered_hidden,
                            ref mut hovered,
                            drag_icon,
                        } = st.kind
                        {
                            // Windows 11-style drag upward out of Overflow onto the TopBar to pin!
                            if let Some((d_idx, _dx, dy)) = drag_icon {
                                if y < -6.0 && (dy - y) > 12.0 {
                                    if let Some(item) = icons.get(d_idx) {
                                        hide_tray_tooltip();
                                        st.outcome = FlyoutOutcome::PinTrayIcon { key: item.key };
                                        st.closed = true;
                                        return;
                                    }
                                }
                            }
                            let next = hit_test_tray_grid(x, y, cols, icons.len());
                            let next_h = if !hidden_apps.is_empty() {
                                let hs = tray_grid_bottom_y(cols, icons.len()) + 32.0;
                                let he = hs + hidden_apps.len().min(HIDDEN_ROWS_MAX) as f32 * 34.0;
                                if y >= hs && y < he && x >= 8.0 && x <= st.width - 8.0 {
                                    Some(((y - hs) / 34.0) as usize)
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            let key_at = |i: Option<usize>| Some(icons.get(i?)?.key);
                            let (key_before, key_now) = (key_at(*hovered), key_at(next));
                            if next != *hovered || next_h != *hovered_hidden {
                                *hovered = next;
                                *hovered_hidden = next_h;
                                let tip_info = next.and_then(|idx| {
                                    let it = icons.get(idx).filter(|it| !it.draws_own_tip())?;
                                    let txt = if !it.tooltip.trim().is_empty() {
                                        it.tooltip.clone()
                                    } else {
                                        it.name.clone()
                                    };
                                    let cell = tray_cell_rect(cols, idx);
                                    let cx_px = st.win_x_px
                                        + (((cell.left + cell.right) * 0.5) * st.dpi / 96.0).round()
                                            as i32;
                                    let by_px = st.win_y_px
                                        + ((st.height + 6.0) * st.dpi / 96.0).round() as i32;
                                    Some((cx_px, by_px, txt, st.theme.clone()))
                                });
                                st.render();
                                if let Some((cx_px, by_px, txt, theme_cfg)) = tip_info {
                                    show_flyout_tooltip_themed(cx_px, by_px, &txt, &theme_cfg);
                                } else {
                                    hide_tray_tooltip();
                                }
                            }
                            st.tell_tray_hover(key_before, key_now, x_px, y_px);
                        } else if let FlyoutKind::Battery {
                            ref details,
                            ref plans,
                            ..
                        } = st.kind
                        {
                            let bl = compute_battery_layout(details.present, plans.len());
                            let next = if y >= bl.plans_start_y && y < bl.plans_end_y {
                                if bl.segmented_plans {
                                    battery_segmented_plan_hit(
                                        st.width,
                                        bl.plans_start_y,
                                        bl.visible_plans,
                                        x,
                                        y,
                                    )
                                } else {
                                    Some(((y - bl.plans_start_y) / bl.plan_row_h) as usize)
                                }
                            } else if bl
                                .saver_y
                                .map(|sy| y >= sy && y < sy + 34.0)
                                .unwrap_or(false)
                            {
                                Some(10)
                            } else if y >= bl.awake_y && y < bl.awake_y + 34.0 {
                                Some(11)
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Microphone { ref devices, .. } = st.kind {
                            let next = if y >= st.height - 40.0 {
                                Some(999)
                            } else if y >= 126.0 && y < st.height - 42.0 && !devices.is_empty() {
                                let idx = ((y - 126.0) / 34.0) as usize;
                                (idx < devices.len().min(4)).then_some(idx)
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if matches!(st.kind, FlyoutKind::Projection { .. }) {
                            let next = if (48.0..204.0).contains(&y) {
                                let idx = ((y - 48.0) / 38.0) as usize;
                                (idx < 4).then_some(idx)
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        }
                    }
                }
            });
            // The branches above paint when the hovered control changes; the glint moves between that.
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if !st.closed && st.surface.glint_is_behind() {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let raw_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let items = glass_gfx::wheel_notches(hwnd.0 as isize, raw_delta);
            let level = glass_gfx::wheel_slider_notches(hwnd.0 as isize, raw_delta);
            if items == 0 && level == 0 {
                return LRESULT(0);
            }
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        // Scrolled away, the field would take keys nobody can see.
                        if items != 0 && st.bt_rename.take().is_some() {
                            st.render();
                        }
                        if st.wheel_is_over_lyrics(lparam) {
                            let animate = st.tokens.motion.enabled;
                            let moves = st
                                .player_lyrics
                                .borrow_mut()
                                .browse
                                .scroll_notches(items, animate);
                            if moves {
                                st.mark_animating();
                            }
                            return;
                        }
                        match &mut st.kind {
                            FlyoutKind::Sound {
                                volume,
                                muted,
                                app_sessions,
                                app_scroll,
                                ..
                            } => {
                                if app_sessions.len() > MAX_VISIBLE_AUDIO_APPS {
                                    if items == 0 {
                                        return;
                                    }
                                    let max_off = app_sessions.len() - MAX_VISIBLE_AUDIO_APPS;
                                    let next = if items > 0 {
                                        app_scroll.saturating_sub(1)
                                    } else {
                                        (*app_scroll + 1).min(max_off)
                                    };
                                    if next != *app_scroll {
                                        *app_scroll = next;
                                        st.render();
                                    }
                                } else {
                                    if level == 0 {
                                        return;
                                    }
                                    let step = level as f32 * 0.04;
                                    *volume = (*volume + step).clamp(0.0, 1.0);
                                    *muted = false;
                                    set_master_volume(*volume);
                                    st.render();
                                }
                            }
                            FlyoutKind::Media {
                                sessions,
                                selected,
                                source_scroll,
                                hovered_btn,
                                live_pos_secs,
                                last_tick,
                                vol_level,
                                vol_muted,
                                vol_app_key,
                                vol_app_label,
                                ..
                            } => {
                                let over_volume = matches!(*hovered_btn, Some(9) | Some(10));
                                if over_volume || sessions.len() <= 1 {
                                    if vol_app_key.is_none() {
                                        let sel = (*selected).min(sessions.len().saturating_sub(1));
                                        if let Some(s) = sessions.get(sel) {
                                            let (vl, vm, vk, vlbl) = resolve_media_volume_state(
                                                &s.info.source_app,
                                                &s.info.title,
                                                s.info.is_playing,
                                            );
                                            if vk.is_some() {
                                                *vol_level = vl;
                                                *vol_muted = vm;
                                                *vol_app_key = vk;
                                                *vol_app_label = vlbl;
                                            }
                                        }
                                    }
                                    if let Some(ref key) = vol_app_key {
                                        if level == 0 {
                                            return;
                                        }
                                        let step = level as f32 * 0.04;
                                        let next_v = (*vol_level + step).clamp(0.0, 1.0);
                                        *vol_level = next_v;
                                        if next_v > 0.001 {
                                            *vol_muted = false;
                                        }
                                        set_app_audio_volume(key, next_v);
                                        if next_v > 0.001 {
                                            set_app_audio_mute(key, false);
                                        }
                                    }
                                    st.render();
                                } else {
                                    if items == 0 {
                                        return;
                                    }
                                    let next = if items > 0 {
                                        selected.saturating_sub(1)
                                    } else {
                                        (*selected + 1).min(sessions.len() - 1)
                                    };
                                    if next != *selected {
                                        *selected = next;
                                        if *selected < *source_scroll {
                                            *source_scroll = *selected;
                                        } else if *selected >= *source_scroll + 3 {
                                            *source_scroll = (*selected - 2)
                                                .min(sessions.len().saturating_sub(3));
                                        }
                                        if let Some(s) = sessions.get(*selected) {
                                            *live_pos_secs =
                                                s.info.position_ms_now() as f32 / 1000.0;
                                            let (vl, vm, vk, vlbl) = resolve_media_volume_state(
                                                &s.info.source_app,
                                                &s.info.title,
                                                s.info.is_playing,
                                            );
                                            *vol_level = vl;
                                            *vol_muted = vm;
                                            *vol_app_key = vk;
                                            *vol_app_label = vlbl;
                                        }
                                        *last_tick = Instant::now();
                                        st.render();
                                    }
                                }
                            }
                            FlyoutKind::Wifi {
                                status, net_scroll, ..
                            } => {
                                if items == 0 {
                                    return;
                                }
                                let other_len = wifi_other_networks(status).len();
                                let vis = if status.location_restricted { 3 } else { 5 };
                                if other_len > vis {
                                    let max_off = other_len - vis;
                                    let next = if items > 0 {
                                        net_scroll.saturating_sub(1)
                                    } else {
                                        (*net_scroll + 1).min(max_off)
                                    };
                                    if next != *net_scroll {
                                        *net_scroll = next;
                                        st.render();
                                    }
                                }
                            }
                            FlyoutKind::Bluetooth {
                                devices,
                                dev_scroll,
                                ..
                            } => {
                                if items == 0 {
                                    return;
                                }
                                if devices.len() > 6 {
                                    let max_off = devices.len() - 6;
                                    let next = if items > 0 {
                                        dev_scroll.saturating_sub(1)
                                    } else {
                                        (*dev_scroll + 1).min(max_off)
                                    };
                                    if next != *dev_scroll {
                                        *dev_scroll = next;
                                        st.render();
                                    }
                                }
                            }
                            FlyoutKind::Microphone { volume, muted, .. } => {
                                if level == 0 {
                                    return;
                                }
                                let step = level as f32 * 0.05;
                                *volume = (*volume + step).clamp(0.0, 1.0);
                                *muted = false;
                                set_master_mic_volume(*volume);
                                st.render();
                            }
                            FlyoutKind::Calendar {
                                view_year,
                                view_month,
                                ref notifications,
                                ref expanded_app,
                                notif_scroll,
                                ..
                            } => {
                                if items == 0 {
                                    return;
                                }
                                let gcount = group_notifications_by_app(notifications).len();
                                if gcount > CAL_MAX_VISIBLE_GROUPS {
                                    let max_off = gcount - CAL_MAX_VISIBLE_GROUPS;
                                    let next = if items > 0 {
                                        notif_scroll.saturating_sub(1)
                                    } else {
                                        (*notif_scroll + 1).min(max_off)
                                    };
                                    if next != *notif_scroll {
                                        *notif_scroll = next;
                                        let h = cal_total_height(
                                            *view_year,
                                            *view_month,
                                            notifications,
                                            expanded_app.as_deref(),
                                            *notif_scroll,
                                        );
                                        st.resize_height_dip(h);
                                        st.render();
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut release_cap = false;
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.drag_target != DragTarget::None {
                            let finished = st.drag_target;
                            st.drag_target = DragTarget::None;
                            release_cap = true;
                            if finished == DragTarget::MediaSeek {
                                if let FlyoutKind::Media {
                                    ref mut sessions,
                                    selected,
                                    ref mut scrub_frac,
                                    ref mut live_pos_secs,
                                    ref mut last_tick,
                                    ..
                                } = st.kind
                                {
                                    if let Some(sf) = scrub_frac.take() {
                                        let sel = selected.min(sessions.len().saturating_sub(1));
                                        if let Some(s) = sessions.get_mut(sel) {
                                            if s.info.duration_secs > 0 {
                                                let target_secs = (sf * s.info.duration_secs as f32)
                                                    .round()
                                                    as u32;
                                                s.info.position_secs = target_secs;
                                                s.info.position_sample = Some((
                                                    target_secs.saturating_mul(1000),
                                                    Instant::now(),
                                                ));
                                                *live_pos_secs = target_secs as f32;
                                                *last_tick = Instant::now();
                                                seek_media_session(&s.info.source_app, target_secs);
                                            }
                                        }
                                    }
                                }
                                st.render();
                            }
                            return;
                        }
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let tray_up = if let FlyoutKind::SystemTray {
                            ref icons,
                            cols,
                            ref mut drag_icon,
                            ..
                        } = st.kind
                        {
                            let had_drag = drag_icon.take().is_some();
                            if had_drag {
                                release_cap = true;
                            }
                            hit_test_tray_grid(x, y, cols, icons.len())
                                .map(|idx| (icons[idx].key, cols, idx))
                        } else {
                            None
                        };
                        if let Some((key, cols, idx)) = tray_up {
                            let rect = st.tray_cell_screen_rect(cols, idx);
                            hide_tray_tooltip();
                            let sx = st.win_x_px + x_px;
                            let sy = st.win_y_px + y_px;
                            if let Some(ref mut disp) = st.tray_dispatcher {
                                disp(key, TrayMouseEvent::LeftUp, sx, sy, rect);
                            }
                            return;
                        }
                        if st.pressed_route_slot.take().is_some()
                            || st.pressed_media_btn.take().is_some()
                        {
                            st.render();
                        }
                        st.handle_click(x, y);
                    }
                }
            });
            if release_cap {
                let _ = ReleaseCapture();
            }
            run_pending_app_route_popover();
            apply_pending_theme();
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let shift_held = glass_gfx::is_key_down(VK_SHIFT.0);
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        if st.begin_bt_rename(x, y) {
                            return;
                        }
                        let hit = if let FlyoutKind::SystemTray {
                            ref icons, cols, ..
                        } = st.kind
                        {
                            hit_test_tray_grid(x, y, cols, icons.len())
                                .map(|idx| (icons[idx].key, cols, idx))
                        } else {
                            None
                        };
                        if let Some((key, cols, idx)) = hit {
                            hide_tray_tooltip();
                            if shift_held {
                                st.outcome = FlyoutOutcome::PinTrayIcon { key };
                            } else {
                                let icon_rect = st.tray_cell_screen_rect(cols, idx);
                                st.outcome = FlyoutOutcome::TrayRightClick {
                                    key,
                                    screen_x: st.win_x_px + x_px,
                                    screen_y: st.win_y_px + y_px,
                                    icon_rect,
                                };
                            }
                            st.closed = true;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_MEDIA_LYRIC_ID {
                let _ = KillTimer(hwnd, TIMER_MEDIA_LYRIC_ID);
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.render();
                            // The lines move back to the music.
                            if st.player_lyrics.borrow().browse.is_returning() {
                                st.mark_animating();
                            }
                        }
                    }
                });
            } else if wparam.0 == TIMER_MEDIA_LIVE_ID {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.sync_media_viz_runtime();
                            let motion_on = st.tokens.motion.enabled;
                            if let FlyoutKind::Media {
                                ref sessions,
                                selected,
                                scrub_frac,
                                ref mut live_pos_secs,
                                ref mut last_tick,
                                ref mut poll_elapsed_secs,
                                viz_enabled,
                                ref mut viz_bars,
                                ref mut viz_phase,
                                ref mut viz_pulse,
                                ..
                            } = st.kind
                            {
                                let now = Instant::now();
                                let dt = (now - *last_tick).as_secs_f32().clamp(0.0, 2.0);
                                *last_tick = now;
                                *poll_elapsed_secs += dt;

                                let mut need_redraw = false;
                                let sel = selected.min(sessions.len().saturating_sub(1));
                                let sel_playing = sessions
                                    .get(sel)
                                    .map(|s| s.info.is_playing && s.info.has_track())
                                    .unwrap_or(false);
                                if scrub_frac.is_none() {
                                    if let Some(s) = sessions.get(sel) {
                                        if s.info.is_playing && s.info.duration_secs > 0 {
                                            let prev_sec = live_pos_secs.round() as u32;
                                            *live_pos_secs = (*live_pos_secs + dt)
                                                .min(s.info.duration_secs as f32);
                                            if live_pos_secs.round() as u32 != prev_sec {
                                                need_redraw = true;
                                            }
                                        }
                                    }
                                }
                                if viz_enabled {
                                    let dt_v = dt.clamp(0.004, 0.12);
                                    if sel_playing && motion_on {
                                        let vf = audio_viz_frame();
                                        *viz_phase = vf.phase;
                                        if (vf.beat_pulse - *viz_pulse).abs() >= 0.012 {
                                            need_redraw = true;
                                        }
                                        *viz_pulse = vf.beat_pulse;
                                        let targets = sample_viz_bars::<MEDIA_VIZ_BAR_COUNT>(&vf);
                                        for (bar, &target) in
                                            viz_bars.iter_mut().zip(targets.iter())
                                        {
                                            if (target - *bar).abs() >= 0.012 {
                                                need_redraw = true;
                                            }
                                            *bar = target;
                                        }
                                    } else {
                                        let k = 1.0 - (-dt_v * 18.0).exp();
                                        for bar in viz_bars.iter_mut() {
                                            let target = 0.14;
                                            if (*bar - target).abs() >= 0.015 {
                                                *bar += (target - *bar) * k;
                                                need_redraw = true;
                                            } else {
                                                *bar = target;
                                            }
                                        }
                                        *viz_pulse = 0.0;
                                    }
                                }
                                if *poll_elapsed_secs >= 1.25 && scrub_frac.is_none() {
                                    *poll_elapsed_secs = 0.0;
                                    spawn_media_flyout_poll(hwnd);
                                }
                                if need_redraw {
                                    st.render();
                                }
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_MEDIA_POLL_DONE => {
            let fresh = PENDING_MEDIA_POLL.lock().ok().and_then(|mut g| g.take());
            if let Some(fresh_sessions) = fresh {
                if let Ok(mut g) = MEDIA_CACHED_SNAP.lock() {
                    *g = Some(fresh_sessions.clone());
                }
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let mut rebuild_thumbs = false;
                            let mut resize_target_h: Option<f32> = None;
                            if let FlyoutKind::Media {
                                ref mut sessions,
                                ref mut selected,
                                ref mut source_scroll,
                                scrub_frac,
                                ref mut live_pos_secs,
                                ref mut last_tick,
                                ref mut vol_level,
                                ref mut vol_muted,
                                ref mut vol_app_key,
                                ref mut vol_app_label,
                                viz_enabled,
                                lyrics_on,
                                ..
                            } = st.kind
                            {
                                if scrub_frac.is_none() {
                                    let was_multi = sessions.len() > 1;
                                    let prev_source = sessions
                                        .get(*selected)
                                        .map(|s| s.info.source_app.clone())
                                        .unwrap_or_default();
                                    let prev_sig: Vec<(String, String, bool)> = sessions
                                        .iter()
                                        .map(|s| {
                                            (
                                                s.info.source_app.clone(),
                                                s.info.title.clone(),
                                                s.thumbnail.is_some(),
                                            )
                                        })
                                        .collect();
                                    let next_sig: Vec<(String, String, bool)> = fresh_sessions
                                        .iter()
                                        .map(|s| {
                                            (
                                                s.info.source_app.clone(),
                                                s.info.title.clone(),
                                                s.thumbnail.is_some(),
                                            )
                                        })
                                        .collect();
                                    rebuild_thumbs = prev_sig != next_sig;

                                    *sessions = fresh_sessions;
                                    let now_multi = sessions.len() > 1;
                                    if now_multi != was_multi {
                                        resize_target_h = Some(media_flyout_height_dip(
                                            now_multi,
                                            viz_enabled,
                                            lyrics_on,
                                        ));
                                    }
                                    if !prev_source.is_empty() {
                                        if let Some(idx) = sessions.iter().position(|s| {
                                            s.info.source_app.eq_ignore_ascii_case(&prev_source)
                                        }) {
                                            *selected = idx;
                                        }
                                    }
                                    if *selected >= sessions.len() {
                                        *selected = 0;
                                    }
                                    let max_sc = sessions.len().saturating_sub(3);
                                    if *source_scroll > max_sc {
                                        *source_scroll = max_sc;
                                    }
                                    if let Some(cur) = sessions.get(*selected) {
                                        *live_pos_secs = cur.info.position_ms_now() as f32 / 1000.0;
                                        if vol_app_key.is_none() || rebuild_thumbs {
                                            let (vl, vm, vk, vlbl) = resolve_media_volume_state(
                                                &cur.info.source_app,
                                                &cur.info.title,
                                                cur.info.is_playing,
                                            );
                                            if vk.is_some() || rebuild_thumbs {
                                                *vol_level = vl;
                                                *vol_muted = vm;
                                                *vol_app_key = vk;
                                                *vol_app_label = vlbl;
                                            }
                                        }
                                    }
                                    *last_tick = Instant::now();
                                }
                            }
                            if let Some(th) = resize_target_h {
                                st.resize_height_dip(th);
                            }
                            if rebuild_thumbs {
                                st.media_thumbs.clear();
                                let accessible_title = match &st.kind {
                                    FlyoutKind::Sound { .. } => w!("GlassShell Sound"),
                                    FlyoutKind::Media { .. } => w!("GlassShell Media Player"),
                                    FlyoutKind::Wifi { .. } => w!("GlassShell Wi-Fi"),
                                    FlyoutKind::Bluetooth { .. } => w!("GlassShell Bluetooth"),
                                    FlyoutKind::Microphone { .. } => w!("GlassShell Microphone"),
                                    FlyoutKind::Display { .. } => w!("GlassShell Display"),
                                    FlyoutKind::Battery { .. } => w!("GlassShell Battery"),
                                    FlyoutKind::KeyboardLayout { .. } => {
                                        w!("GlassShell Keyboard Layout")
                                    }
                                    FlyoutKind::Calendar { .. } => w!("GlassShell Calendar"),
                                    FlyoutKind::Projection { .. } => w!("GlassShell Projection"),
                                    FlyoutKind::SystemTray { .. } => w!("GlassShell System Tray"),
                                };
                                let _ = SetWindowTextW(hwnd, accessible_title);
                                st.ensure_app_icons_loaded();
                            }
                            st.sync_media_viz_runtime();
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_FLYOUT_ASYNC_READY => {
            let updates: Vec<(u64, FlyoutAsyncUpdate)> = PENDING_ASYNC_UPDATES
                .lock()
                .map(|mut q| std::mem::take(&mut *q))
                .unwrap_or_default();
            if !updates.is_empty() {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let active_gen = st.session_gen;
                            for (gen, upd) in updates {
                                if gen != active_gen {
                                    continue;
                                }
                                match upd {
                                    FlyoutAsyncUpdate::Sound {
                                        open_settings,
                                        snap,
                                    } => {
                                        if open_settings {
                                            WinXAction::SoundSettings.execute();
                                            st.closed = true;
                                            return;
                                        }
                                        if let Some(snap) = snap {
                                            let mut next_h: Option<f32> = None;
                                            if let FlyoutKind::Sound {
                                                ref mut volume,
                                                ref mut muted,
                                                ref mut devices,
                                                ref mut input_devices,
                                                ref mut spatial_options,
                                                ref mut app_sessions,
                                                ref mut app_scroll,
                                                ref mut routing_supported,
                                                ref mut loading,
                                            } = st.kind
                                            {
                                                *volume = snap.volume;
                                                *muted = snap.muted;
                                                *devices = snap.devices;
                                                *input_devices = snap.input_devices;
                                                *spatial_options = snap.spatial_options;
                                                *app_sessions = snap.app_sessions;
                                                *routing_supported = snap.routing_supported;
                                                *loading = false;
                                                let max_off = app_sessions
                                                    .len()
                                                    .saturating_sub(MAX_VISIBLE_AUDIO_APPS);
                                                if *app_scroll > max_off {
                                                    *app_scroll = max_off;
                                                }
                                                let has_sys = app_sessions
                                                    .first()
                                                    .map(|s| s.is_system_sounds)
                                                    .unwrap_or(false);
                                                let sl = compute_sound_layout_ex(
                                                    st.width,
                                                    app_sessions.len(),
                                                    has_sys,
                                                    spatial_options.len(),
                                                    devices.len(),
                                                    input_devices.len(),
                                                    SOUND_APPS_COLLAPSED.load(Ordering::Relaxed),
                                                    SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed),
                                                );
                                                if (sl.total_h - st.height).abs() > 1.0 {
                                                    next_h = Some(sl.total_h);
                                                }
                                            }
                                            let accessible_title = match &st.kind {
                                                FlyoutKind::Sound { .. } => w!("GlassShell Sound"),
                                                FlyoutKind::Media { .. } => {
                                                    w!("GlassShell Media Player")
                                                }
                                                FlyoutKind::Wifi { .. } => w!("GlassShell Wi-Fi"),
                                                FlyoutKind::Bluetooth { .. } => {
                                                    w!("GlassShell Bluetooth")
                                                }
                                                FlyoutKind::Microphone { .. } => {
                                                    w!("GlassShell Microphone")
                                                }
                                                FlyoutKind::Display { .. } => {
                                                    w!("GlassShell Display")
                                                }
                                                FlyoutKind::Battery { .. } => {
                                                    w!("GlassShell Battery")
                                                }
                                                FlyoutKind::KeyboardLayout { .. } => {
                                                    w!("GlassShell Keyboard Layout")
                                                }
                                                FlyoutKind::Calendar { .. } => {
                                                    w!("GlassShell Calendar")
                                                }
                                                FlyoutKind::Projection { .. } => {
                                                    w!("GlassShell Projection")
                                                }
                                                FlyoutKind::SystemTray { .. } => {
                                                    w!("GlassShell System Tray")
                                                }
                                            };
                                            let _ = SetWindowTextW(hwnd, accessible_title);
                                            st.ensure_app_icons_loaded();
                                            if let Some(th) = next_h {
                                                st.resize_height_dip(th);
                                            }
                                        }
                                    }
                                    FlyoutAsyncUpdate::WifiQuick { status: fresh } => {
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Wifi {
                                            ref mut status,
                                            ref mut scanning,
                                            ref mut loading,
                                            ref password_target,
                                            ref error_msg,
                                            ..
                                        } = st.kind
                                        {
                                            let loc_denied = fresh.location_restricted;
                                            *status = fresh;
                                            *loading = false;
                                            if loc_denied {
                                                *scanning = false;
                                            }
                                            let wl = compute_wifi_layout_ex(
                                                status,
                                                password_target.is_some(),
                                                error_msg.is_some(),
                                            );
                                            if (wl.total_h - st.height).abs() > 1.0 {
                                                next_h = Some(wl.total_h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                        if st.tokens.motion.enabled {
                                            st.animating = true;
                                        }
                                    }
                                    FlyoutAsyncUpdate::Wifi {
                                        open_settings,
                                        status: fresh,
                                    } => {
                                        if open_settings {
                                            WinXAction::WifiSettings.execute();
                                            st.closed = true;
                                            return;
                                        }
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Wifi {
                                            ref mut status,
                                            ref mut net_scroll,
                                            ref mut status_note,
                                            ref mut scanning,
                                            ref mut loading,
                                            ref password_target,
                                            ref error_msg,
                                            ..
                                        } = st.kind
                                        {
                                            *status = fresh;
                                            let max_off =
                                                wifi_other_networks(status).len().saturating_sub(5);
                                            if *net_scroll > max_off {
                                                *net_scroll = max_off;
                                            }
                                            status_note.clear();
                                            *scanning = false;
                                            *loading = false;
                                            let wl = compute_wifi_layout_ex(
                                                status,
                                                password_target.is_some(),
                                                error_msg.is_some(),
                                            );
                                            if (wl.total_h - st.height).abs() > 1.0 {
                                                next_h = Some(wl.total_h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                        if st.tokens.motion.enabled {
                                            st.animating = true;
                                        }
                                    }
                                    FlyoutAsyncUpdate::WifiConnectResult { err, status: fresh } => {
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Wifi {
                                            ref mut status,
                                            ref mut net_scroll,
                                            ref mut status_note,
                                            ref mut scanning,
                                            ref mut loading,
                                            ref mut password_target,
                                            ref mut password_buf,
                                            ref mut connecting_ssid,
                                            ref mut error_msg,
                                            ..
                                        } = st.kind
                                        {
                                            *status = fresh;
                                            let max_off =
                                                wifi_other_networks(status).len().saturating_sub(5);
                                            if *net_scroll > max_off {
                                                *net_scroll = max_off;
                                            }
                                            status_note.clear();
                                            *scanning = false;
                                            *loading = false;
                                            *connecting_ssid = None;
                                            match err {
                                                None => {
                                                    *password_target = None;
                                                    zeroize_string(password_buf);
                                                    *error_msg = None;
                                                    let connected_ssid = status.ssid.clone();
                                                    let suppressed = is_focus_dnd_active()
                                                        || is_monitor_in_fullscreen_game(
                                                            glass_gfx::monitor_from_cursor().rect,
                                                        );
                                                    if !suppressed
                                                        && status.connected
                                                        && !connected_ssid.trim().is_empty()
                                                        && should_emit_wifi_connect_notice(
                                                            &connected_ssid,
                                                        )
                                                    {
                                                        let msg = format!(
                                                            "{} {}",
                                                            st.lang.t("wifi.connected_to"),
                                                            connected_ssid
                                                        );
                                                        emit_shell_notice(
                                                            StatusEventKind::Network,
                                                            &msg,
                                                            &st.theme,
                                                            st.lang.is_rtl(),
                                                        );
                                                    }
                                                }
                                                Some(WifiConnectError::AuthFailed) => {
                                                    *error_msg = Some(
                                                        st.lang.t("wifi.auth_failed").to_string(),
                                                    );
                                                }
                                                Some(_) => {
                                                    *error_msg = Some(
                                                        st.lang
                                                            .t("wifi.connect_failed")
                                                            .to_string(),
                                                    );
                                                }
                                            }
                                            let wl = compute_wifi_layout_ex(
                                                status,
                                                password_target.is_some(),
                                                error_msg.is_some(),
                                            );
                                            if (wl.total_h - st.height).abs() > 1.0 {
                                                next_h = Some(wl.total_h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                    }
                                    FlyoutAsyncUpdate::Bluetooth {
                                        available: avail,
                                        radio_on: on,
                                        devices: devs,
                                        scan_done,
                                    } => {
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Bluetooth {
                                            ref mut available,
                                            ref mut radio_on,
                                            ref mut toggling,
                                            ref mut loading,
                                            ref mut scanning,
                                            ref mut dev_scroll,
                                            ref mut devices,
                                            ref mut busy_addr,
                                            ..
                                        } = st.kind
                                        {
                                            *available = avail;
                                            *radio_on = on;
                                            *toggling = false;
                                            *loading = false;
                                            *scanning = !scan_done && avail && on;
                                            *devices = devs;
                                            // A scan can answer while a device is still connecting: its row keeps the spinner.
                                            if !devices
                                                .iter()
                                                .any(|d| Some(d.address) == *busy_addr)
                                            {
                                                *busy_addr = None;
                                            }
                                            let max_off = devices.len().saturating_sub(6);
                                            if *dev_scroll > max_off {
                                                *dev_scroll = max_off;
                                            }
                                            let th = compute_bt_height_sections(
                                                *available, *radio_on, *loading, devices,
                                            );
                                            if (th - st.height).abs() > 1.0 {
                                                next_h = Some(th);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                        if st.tokens.motion.enabled {
                                            st.animating = true;
                                        }
                                    }
                                    FlyoutAsyncUpdate::BtConnectResult { ok, devices: devs } => {
                                        let mut open_settings_fallback = false;
                                        let mut next_h: Option<f32> = None;
                                        let mut bt_notices: Vec<(
                                            String,
                                            Option<u8>,
                                            Option<glass_core::PodsBattery>,
                                            glass_core::DeviceGlyph,
                                            bool,
                                            bool,
                                        )> = Vec::new();
                                        if let FlyoutKind::Bluetooth {
                                            available,
                                            radio_on,
                                            loading,
                                            ref mut devices,
                                            ref mut busy_addr,
                                            ref mut status_note,
                                            ..
                                        } = st.kind
                                        {
                                            if ok {
                                                for d in &devs {
                                                    let conn_now =
                                                        d.state == BtConnectionState::Connected;
                                                    let was_conn = devices
                                                        .iter()
                                                        .find(|o| o.address == d.address)
                                                        .map(|o| {
                                                            o.state == BtConnectionState::Connected
                                                        })
                                                        .unwrap_or(false);
                                                    if conn_now != was_conn {
                                                        bt_notices.push((
                                                            d.display_name(),
                                                            d.battery_pct,
                                                            d.pods,
                                                            d.glyph(),
                                                            conn_now,
                                                            matches!(
                                                                d.device_type,
                                                                BtDeviceType::Audio
                                                                    | BtDeviceType::Headphones
                                                                    | BtDeviceType::Speaker
                                                            ),
                                                        ));
                                                    }
                                                }
                                            }
                                            *busy_addr = None;
                                            *devices = devs;
                                            let th = compute_bt_height_sections(
                                                available, radio_on, loading, devices,
                                            );
                                            if (th - st.height).abs() > 1.0 {
                                                next_h = Some(th);
                                            }
                                            if !ok {
                                                *status_note =
                                                    st.lang.t("bt.connect_failed").to_string();
                                                open_settings_fallback = true;
                                            } else {
                                                status_note.clear();
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                        let suppressed = is_focus_dnd_active()
                                            || is_monitor_in_fullscreen_game(
                                                glass_gfx::monitor_from_cursor().rect,
                                            );
                                        for (name, battery_pct, pods, glyph, connected, is_audio) in
                                            bt_notices
                                        {
                                            let status_lbl = if connected {
                                                st.lang.t("bt.connected")
                                            } else {
                                                st.lang.t("bt.disconnected")
                                            };
                                            let _ = emit_bluetooth_status(
                                                IslandBluetoothCard {
                                                    name,
                                                    battery_pct,
                                                    pods,
                                                    glyph,
                                                    connected,
                                                    is_audio,
                                                },
                                                status_lbl,
                                                &st.theme,
                                                st.lang.is_rtl(),
                                                suppressed,
                                            );
                                        }
                                        if open_settings_fallback {
                                            WinXAction::BluetoothSettings.execute();
                                        }
                                    }
                                    FlyoutAsyncUpdate::Battery {
                                        details: det,
                                        plans: pl,
                                        health_pct: hp,
                                        energy_saver: es,
                                    } => {
                                        let mut next_h: Option<f32> = None;
                                        let mut es_outcome = None;
                                        if let FlyoutKind::Battery {
                                            ref mut details,
                                            ref mut plans,
                                            ref mut health_pct,
                                            ref mut energy_saver,
                                            ref mut loading,
                                            ..
                                        } = st.kind
                                        {
                                            *details = det;
                                            *plans = pl;
                                            if hp.is_some() {
                                                *health_pct = hp;
                                            }
                                            *energy_saver = es;
                                            *loading = false;
                                            es_outcome = PENDING_BAT_ES_OUTCOME
                                                .lock()
                                                .ok()
                                                .and_then(|mut g| g.take());
                                            let bl = compute_battery_layout(
                                                details.present,
                                                plans.len(),
                                            );
                                            if (bl.total_h - st.height).abs() > 1.0 {
                                                next_h = Some(bl.total_h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                        if let Some(out) = es_outcome {
                                            let key_and_tone = match out {
                                                EnergySaverToggleOutcome::Enabled => {
                                                    Some(("es.enabled", SemanticBadgeTone::Success))
                                                }
                                                EnergySaverToggleOutcome::Disabled => {
                                                    Some(("es.disabled", SemanticBadgeTone::Amber))
                                                }
                                                EnergySaverToggleOutcome::AcOnlyUnsupported => {
                                                    Some((
                                                        "es.ac_unsupported",
                                                        SemanticBadgeTone::Amber,
                                                    ))
                                                }
                                                EnergySaverToggleOutcome::Failed => None,
                                            };
                                            if let Some((k, tone)) = key_and_tone {
                                                emit_shell_notice_with_tone(
                                                    StatusEventKind::Power,
                                                    st.lang.t(k),
                                                    Some(tone),
                                                    &st.theme,
                                                    st.lang.is_rtl(),
                                                );
                                            }
                                        }
                                    }
                                    FlyoutAsyncUpdate::Microphone {
                                        open_settings,
                                        volume: v,
                                        muted: m,
                                        devices: devs,
                                    } => {
                                        if open_settings {
                                            WinXAction::SoundSettings.execute();
                                            st.closed = true;
                                            return;
                                        }
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Microphone {
                                            ref mut volume,
                                            ref mut muted,
                                            ref mut devices,
                                            ref mut loading,
                                            ..
                                        } = st.kind
                                        {
                                            *volume = v;
                                            *muted = m;
                                            *devices = devs;
                                            *loading = false;
                                            let vis = devices.len().clamp(1, 4) as f32;
                                            let h = 176.0 + vis * 34.0;
                                            if (h - st.height).abs() > 1.0 {
                                                next_h = Some(h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                    }
                                    FlyoutAsyncUpdate::Display(snap) => {
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Display {
                                            ref mut brightness,
                                            ref mut ddc_available,
                                            ref mut ddc_loading,
                                            ref mut displays,
                                            ref mut night_light,
                                            ref mut night_light_strength,
                                            ref mut night_light_kelvin,
                                            last_nl_write,
                                            ref mut hdr_supported,
                                            ref mut hdr_enabled,
                                            ref mut mode_info,
                                            ref mut topology,
                                            ..
                                        } = st.kind
                                        {
                                            if !matches!(
                                                st.drag_target,
                                                DragTarget::MasterSlider
                                                    | DragTarget::DisplaySlider(_)
                                            ) {
                                                *brightness = snap.brightness;
                                                *displays = snap.displays;
                                            }
                                            *ddc_available = snap.ddc_available;
                                            *ddc_loading = matches!(
                                                get_ddc_brightness_state(),
                                                BrightnessState::Probing
                                            );
                                            if last_nl_write.elapsed()
                                                >= std::time::Duration::from_millis(1800)
                                                && st.drag_target
                                                    != DragTarget::DisplayNightLightWarmth
                                            {
                                                *night_light = snap.night_light;
                                                *night_light_strength = snap.night_light_strength;
                                                *night_light_kelvin = snap.night_light_kelvin;
                                            }
                                            *hdr_supported = snap.hdr_supported;
                                            *hdr_enabled = snap.hdr_enabled;
                                            *mode_info = snap.mode_info;
                                            *topology = snap.topology;
                                            let dl = compute_display_layout_ex(
                                                *hdr_supported,
                                                displays.len(),
                                                warmth_slider_shown(),
                                            );
                                            if (dl.total_h - st.height).abs() > 1.0 {
                                                next_h = Some(dl.total_h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                    }
                                }
                            }
                            st.drop_hidden_bt_rename();
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_DISPLAY_PROBE_DONE => {
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let mut next_h: Option<f32> = None;
                        if let FlyoutKind::Display {
                            ref mut brightness,
                            ref mut ddc_available,
                            ref mut ddc_loading,
                            ref mut displays,
                            hdr_supported,
                            ..
                        } = st.kind
                        {
                            if !matches!(
                                st.drag_target,
                                DragTarget::MasterSlider | DragTarget::DisplaySlider(_)
                            ) {
                                *displays = list_display_brightness_infos();
                                if let BrightnessState::Supported(v) = get_ddc_brightness_state() {
                                    *brightness = v;
                                    *ddc_available = true;
                                } else {
                                    *ddc_available = !displays.is_empty();
                                }
                                *ddc_loading =
                                    matches!(get_ddc_brightness_state(), BrightnessState::Probing);
                                let dl = compute_display_layout_ex(
                                    hdr_supported,
                                    displays.len(),
                                    warmth_slider_shown(),
                                );
                                if (dl.total_h - st.height).abs() > 1.0 {
                                    next_h = Some(dl.total_h);
                                }
                            }
                        }
                        if let Some(th) = next_h {
                            st.resize_height_dip(th);
                        }
                        st.render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.drag_target = DragTarget::None;
                    }
                }
            });
            LRESULT(0)
        }
        // A click must not take the active app out of focus.
        windows::Win32::UI::WindowsAndMessaging::WM_MOUSEACTIVATE
            if glass_gfx::is_quiet_popup(hwnd) =>
        {
            LRESULT(windows::Win32::UI::WindowsAndMessaging::MA_NOACTIVATE as isize)
        }
        glass_gfx::WM_APP_POPUP_TEXT_FOCUS => {
            glass_gfx::take_text_focus(hwnd);
            LRESULT(0)
        }
        // A forwarded key was already taken as text by `WM_KEYDOWN`.
        WM_CHAR if glass_gfx::popup_keys_are_forwarded(hwnd) => LRESULT(0),
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                type_password_char(ch);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if let Some(ch) = glass_gfx::quiet_popup_char(hwnd, vk) {
                if type_password_char(ch) {
                    return LRESULT(0);
                }
            }
            let shift_held = glass_gfx::is_key_down(VK_SHIFT.0);
            let ctrl_held = glass_gfx::is_key_down(VK_CONTROL.0);
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if rename_key(st, vk, ctrl_held) {
                            return;
                        }
                        let active_gen = st.session_gen;
                        let pwd_handled = match &mut st.kind {
                            FlyoutKind::Wifi {
                                status,
                                password_target,
                                password_buf,
                                connecting_ssid,
                                error_msg,
                                scanning,
                                spin_angle,
                                ..
                            } if password_target.is_some() => {
                                if ctrl_held && vk == VK_V.0 {
                                    if let Some(clip) = read_text_from_clipboard(63) {
                                        let mut changed = false;
                                        for ch in clip.chars() {
                                            if ch.is_control() {
                                                continue;
                                            }
                                            if password_buf.chars().count() >= 63 {
                                                break;
                                            }
                                            password_buf.push(ch);
                                            changed = true;
                                        }
                                        if changed {
                                            *error_msg = None;
                                            st.render();
                                        }
                                    }
                                    true
                                } else if vk == VK_BACK.0 {
                                    password_buf.pop();
                                    *error_msg = None;
                                    st.render();
                                    true
                                } else if vk == VK_ESCAPE.0 {
                                    *password_target = None;
                                    zeroize_string(password_buf);
                                    *error_msg = None;
                                    let wl = compute_wifi_layout_ex(status, false, false);
                                    st.resize_height_dip(wl.total_h);
                                    st.render();
                                    true
                                } else if vk == VK_RETURN.0
                                    && !password_buf.is_empty()
                                    && connecting_ssid.is_none()
                                {
                                    if let Some((target_ssid, target_sec)) = password_target.clone()
                                    {
                                        let mut pass = std::mem::take(password_buf);
                                        *connecting_ssid =
                                            Some(st.lang.t("wifi.connecting").to_string());
                                        *error_msg = None;
                                        *scanning = true;
                                        *spin_angle = 0.0;
                                        st.animating = true;
                                        let hwnd_raw = st.hwnd.0 as isize;
                                        st.render();
                                        std::thread::spawn(move || {
                                            let res = connect_wifi_with_password(
                                                &target_ssid,
                                                &mut pass,
                                                &target_sec,
                                            );
                                            zeroize_string(&mut pass);
                                            let fresh = get_wifi_status();
                                            if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                                                *g = Some(fresh.clone());
                                            }
                                            push_async_update_gen(
                                                hwnd_raw,
                                                active_gen,
                                                FlyoutAsyncUpdate::WifiConnectResult {
                                                    err: res.err(),
                                                    status: fresh,
                                                },
                                            );
                                        });
                                    }
                                    true
                                } else {
                                    false
                                }
                            }
                            _ => false,
                        };
                        if pwd_handled {
                            return;
                        }
                        if vk == VK_ESCAPE.0 {
                            st.request_close();
                        } else if vk == VK_BACK.0
                            && st.show_back
                            && matches!(
                                st.kind,
                                FlyoutKind::Sound { .. }
                                    | FlyoutKind::Wifi { .. }
                                    | FlyoutKind::Bluetooth { .. }
                                    | FlyoutKind::Battery { .. }
                                    | FlyoutKind::Projection { .. }
                                    | FlyoutKind::Display { .. }
                            )
                        {
                            st.outcome = FlyoutOutcome::BackToControlCenter;
                            st.request_close();
                        } else if vk == VK_DOWN.0 || (vk == VK_TAB.0 && !shift_held) {
                            let rects = st.focusable_rects();
                            if !rects.is_empty() {
                                let next = match st.kb_focus_idx {
                                    Some(i) => (i + 1) % rects.len(),
                                    None => 0,
                                };
                                st.kb_focus_idx = Some(next);
                                st.kb_mode = true;
                                st.render();
                            }
                        } else if vk == VK_UP.0 || (vk == VK_TAB.0 && shift_held) {
                            let rects = st.focusable_rects();
                            if !rects.is_empty() {
                                let next = match st.kb_focus_idx {
                                    Some(i) => (i + rects.len() - 1) % rects.len(),
                                    None => rects.len() - 1,
                                };
                                st.kb_focus_idx = Some(next);
                                st.kb_mode = true;
                                st.render();
                            }
                        } else if vk == VK_LEFT.0 || vk == VK_RIGHT.0 {
                            let dir = if vk == VK_RIGHT.0 { 1.0 } else { -1.0 };
                            match &mut st.kind {
                                FlyoutKind::Sound { volume, muted, .. } => {
                                    *volume = (*volume + dir * 0.05).clamp(0.0, 1.0);
                                    *muted = false;
                                    set_master_volume(*volume);
                                    st.kb_mode = true;
                                    st.render();
                                }
                                FlyoutKind::Microphone { volume, muted, .. } => {
                                    *volume = (*volume + dir * 0.05).clamp(0.0, 1.0);
                                    *muted = false;
                                    set_master_mic_volume(*volume);
                                    st.kb_mode = true;
                                    st.render();
                                }
                                FlyoutKind::Display {
                                    brightness,
                                    ddc_available,
                                    ..
                                } if *ddc_available => {
                                    *brightness = (*brightness + dir * 0.05).clamp(0.0, 1.0);
                                    set_ddc_brightness(*brightness);
                                    st.kb_mode = true;
                                    st.render();
                                }
                                FlyoutKind::Media {
                                    sessions,
                                    selected,
                                    live_pos_secs,
                                    ..
                                } => {
                                    let sel = (*selected).min(sessions.len().saturating_sub(1));
                                    if let Some(s) = sessions.get_mut(sel) {
                                        if s.info.duration_secs > 0 {
                                            let next_pos = ((*live_pos_secs + dir * 5.0).round()
                                                as i32)
                                                .clamp(0, s.info.duration_secs as i32)
                                                as u32;
                                            *live_pos_secs = next_pos as f32;
                                            s.info.position_secs = next_pos;
                                            s.info.position_sample = Some((
                                                next_pos.saturating_mul(1000),
                                                Instant::now(),
                                            ));
                                            seek_media_session(&s.info.source_app, next_pos);
                                            st.kb_mode = true;
                                            st.render();
                                        }
                                    }
                                }
                                _ => {
                                    let rects = st.focusable_rects();
                                    if !rects.is_empty() {
                                        let delta =
                                            if vk == VK_RIGHT.0 { 1 } else { rects.len() - 1 };
                                        let next = st
                                            .kb_focus_idx
                                            .map(|i| (i + delta) % rects.len())
                                            .unwrap_or(0);
                                        st.kb_focus_idx = Some(next);
                                        st.kb_mode = true;
                                        st.render();
                                    }
                                }
                            }
                        } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                            let rects = st.focusable_rects();
                            if let Some(idx) = st.kb_focus_idx {
                                if let Some(fr) = rects.get(idx).copied() {
                                    st.kb_mode = true;
                                    st.handle_click(
                                        (fr.left + fr.right) * 0.5,
                                        (fr.top + fr.bottom) * 0.5,
                                    );
                                }
                            } else if !rects.is_empty() {
                                st.kb_focus_idx = Some(0);
                                st.kb_mode = true;
                                st.render();
                            }
                        }
                    }
                }
            });
            run_pending_app_route_popover();
            apply_pending_theme();
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if state != WA_INACTIVE {
                            st.activated = true;
                        } else if !st.sub_popover_open
                            && st.activated
                            && st.opened_at.elapsed().as_millis() > 150
                        {
                            st.request_close();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.end_tray_hover();
                        st.drag_target = DragTarget::None;
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
