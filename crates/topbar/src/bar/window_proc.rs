//! The window procedures of the Top Bar.

use super::*;

pub(super) unsafe extern "system" fn topbar_backdrop_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        glass_gfx::theme_fade::stay_under_picture(msg, lparam);
        if glass_gfx::quits_on_close(msg) {
            return LRESULT(0);
        }
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                paint_transparent_backdrop(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub(super) unsafe extern "system" fn topbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Nothing may unwind into Windows, the repaint of the other monitors' bars included.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        topbar_wnd_proc_routed(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// Picks the bar a message is for. The handler has its own guard, so a panic there still puts
/// the active bar back.
pub(super) unsafe fn topbar_wnd_proc_routed(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    glass_gfx::theme_fade::stay_under_picture(msg, lparam);
    if glass_gfx::quits_on_close(msg) {
        return LRESULT(0);
    }
    let main = hwnd.0 as isize == MAIN_BAR_HWND.load(std::sync::atomic::Ordering::Acquire);
    // Broadcasts and lifetime messages are the main bar's job; it updates the copies.
    let shared = matches!(
        msg,
        WM_DISPLAYCHANGE
            | WM_SETTINGCHANGE
            | WM_DPICHANGED
            | WM_POWERBROADCAST
            | WM_QUERYENDSESSION
            | WM_ENDSESSION
            | WM_CLOSE
            | WM_DESTROY
    );
    if !main && shared {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let previous = match activate_bar(hwnd) {
        Activation::Ready => None,
        Activation::Swapped(previous) => Some(previous),
        Activation::Unknown => return DefWindowProcW(hwnd, msg, wparam, lparam),
    };
    let result = topbar_wnd_proc_guarded(hwnd, msg, wparam, lparam);
    if let Some(previous) = previous {
        activate_bar(previous);
    }
    // News from the shared services reaches the main window only.
    if main
        && matches!(
            msg,
            WM_APP_TOPBAR_ASYNC_UPDATE
                | WM_APP_MEDIA_UPDATE
                | WM_APP_MIC_UPDATE
                | WM_APP_WEATHER_READY
        )
    {
        for_each_bar(|st| {
            if st.extra.is_some() {
                st.refresh_telemetry(false, false);
                st.render();
            }
        });
    }
    result
}

pub(super) unsafe fn topbar_wnd_proc_guarded(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        topbar_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub(super) unsafe fn topbar_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Explorer may be waiting for us right now, see `deferred`.
    if glass_win_shell::deferred::postpone_display_change(hwnd, msg, wparam) {
        return LRESULT(0);
    }
    if bar_shell_suspended(hwnd)
        && !matches!(
            msg,
            WM_DESTROY | WM_QUERYENDSESSION | WM_ENDSESSION | WM_CLOSE
        )
    {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    match msg {
        glass_win_shell::deferred::WM_APP_DISPLAY_CHANGED => {
            topbar_wnd_proc_inner(hwnd, wparam.0 as u32, WPARAM(lparam.0 as usize), LPARAM(0))
        }
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_MOUSEACTIVATE => {
            let is_edit = TOPBAR.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.edit_mode))
                    .unwrap_or(false)
            });
            LRESULT(if is_edit { MA_ACTIVATE } else { MA_NOACTIVATE } as isize)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let use_hand = TOPBAR.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().map(|s| {
                                s.edit_mode && s.edit_hover_target != EditHoverTarget::None
                            })
                        })
                        .unwrap_or(false)
                });
                let cursor_id = if use_hand { IDC_HAND } else { IDC_ARROW };
                let _ = SetCursor(LoadCursorW(None, cursor_id).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.edit_mode {
                                st.exit_edit_mode();
                            } else if st.notch.is_expanded() {
                                st.notch.collapse_to_resting();
                                st.sync_notch_outside_hook();
                                st.mark_animating();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_NOTCH_OUTSIDE_CLICK => {
            let sx = wparam.0 as i32;
            let sy = lparam.0 as i32;
            for_each_bar(|st| {
                if st.notch.is_expanded() {
                    let x_dip = (sx - st.bar_left_px()) as f32 * 96.0 / st.dpi;
                    let y_dip =
                        (sy - st.monitor_rect.top - st.last_slide_px) as f32 * 96.0 / st.dpi;
                    let in_notch = st.notch.point_in_notch(x_dip, y_dip, st.height_dip);
                    let in_trigger = y_dip >= 0.0
                        && y_dip <= st.height_dip
                        && st
                            .notch
                            .point_in_inline_indicators(x_dip, y_dip, st.height_dip);
                    if !in_notch && !in_trigger {
                        st.notch.collapse_to_resting();
                        st.sync_notch_outside_hook();
                        st.mark_animating();
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut tip_update: Option<Option<(i32, i32, String, bool)>> = None;
            let mut hide_tip_now = false;
            let mut tray_under: Option<TrayIconKey> = None;
            let mut notch_drag_paths: Option<Vec<String>> = None;
            TOPBAR.with(|c| {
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
                        let x_dip = x_px as f32 * 96.0 / st.dpi;
                        let y_dip = y_px as f32 * 96.0 / st.dpi;
                        if st.notch.mixer.dragging() {
                            if st.notch.mixer.drag_to(x_dip) {
                                st.mark_animating();
                            }
                            return;
                        }
                        if let Some((ox, oy, _)) = st.notch_drag_origin {
                            if (x_dip - ox).hypot(y_dip - oy) >= 6.0 {
                                notch_drag_paths = st.notch_drag_origin.take().map(|t| t.2);
                                st.notch.pressed_action = None;
                                st.notch_consumed_down = false;
                                return;
                            }
                        }

                        let modal_active = st.popover_mgr.is_open()
                            || st.active_zone_rect.is_some()
                            || own_popup_open();
                        if modal_active {
                            // The frame loop is paused behind a popover: never freeze mid-glow.
                            st.cursor_light.snap(0.0);
                        } else {
                            st.aim_cursor_light((y_dip <= st.height_dip).then_some(x_dip));
                        }

                        // 1b. Integrated Glass Island hover peek & button highlight
                        if st.notch_mode_active() {
                            let in_notch = st.notch.point_in_notch(x_dip, y_dip, st.height_dip);
                            let in_trigger = y_dip <= st.height_dip
                                && st
                                    .notch
                                    .point_in_inline_indicators(x_dip, y_dip, st.height_dip);
                            let over_interactive_module = y_dip <= st.height_dip
                                && st.zones.iter().any(|z| x_dip >= z.left && x_dip <= z.right);
                            let hover_target = !modal_active
                                && (in_notch || (in_trigger && !over_interactive_module));
                            let toggled = st.notch.set_hovered(hover_target);
                            let next_act = if in_notch && hover_target {
                                st.notch.hit_test(x_dip, y_dip)
                            } else {
                                None
                            };
                            let act_changed = next_act != st.notch.hover_action;
                            st.notch.hover_action = next_act;
                            let on_card = in_notch && hover_target;
                            let glint_moved =
                                st.surface.move_pointer(on_card.then_some((x_dip, y_dip)));
                            if toggled && st.notch.hovered {
                                st.trigger_notch_artwork_fetch();
                            }
                            if hover_target {
                                st.hovered_zone_bounds = None;
                                st.hover_alpha.set_target(0.0);
                            }
                            if toggled {
                                if st.notch.click_only_expand
                                    && matches!(
                                        st.notch.view,
                                        crate::notch_island::NotchView::Resting
                                    )
                                {
                                    st.render();
                                } else {
                                    st.mark_animating();
                                }
                            } else if act_changed || glint_moved {
                                // The frame loop paints once per refresh, however fast the mouse is.
                                st.mark_animating();
                            }
                            if hover_target {
                                let tip = crate::notch_island::glyph_tip(
                                    // While the tabs glide, the one under the pointer is about to move away.
                                    next_act.filter(|_| {
                                        st.notch.is_expanded()
                                            && st.notch.tab_indicator_s.is_settled()
                                    }),
                                    &st.notch.hit_rects,
                                    st.notch.active_tab,
                                    st.lang,
                                );
                                tip_update = Some(tip.map(|(r, text)| {
                                    let x = dip_to_px((r.left + r.right) * 0.5, st.dpi);
                                    let y = dip_to_px(r.bottom + 6.0, st.dpi);
                                    (
                                        st.bar_left_px() + x,
                                        st.monitor_rect.top + st.last_slide_px + y,
                                        text.to_string(),
                                        st.config.theme.dark_mode,
                                    )
                                }));
                                return;
                            }
                        }

                        // 1. Visual TopBar Edit Mode hover & drag-and-drop
                        if st.edit_mode {
                            if let Some(ref mut drag) = st.edit_drag {
                                drag.cur_x_dip = x_dip;
                                drag.cur_y_dip = y_dip;
                                if !drag.active
                                    && exceeds_edit_drag_threshold(
                                        x_dip - drag.start_x_dip,
                                        y_dip - drag.start_y_dip,
                                    )
                                {
                                    drag.active = true;
                                }
                                if drag.active {
                                    let dtgt = if y_dip <= st.height_dip + 10.0 || drag.from_shelf {
                                        Some(resolve_edit_drop_target(
                                            x_dip,
                                            &st.edit_zone_rects,
                                            &st.edit_capsules,
                                            drag.id,
                                        ))
                                    } else {
                                        None
                                    };
                                    drag.drop_target = dtgt;
                                    st.update_edit_neighbor_shifts();
                                    st.render();
                                }
                                return;
                            }
                            let hit_rect = |r: D2D_RECT_F| {
                                x_dip >= r.left
                                    && x_dip <= r.right
                                    && y_dip >= r.top
                                    && y_dip <= r.bottom
                            };
                            let next_hov = if st.edit_done_rect.map(hit_rect).unwrap_or(false) {
                                EditHoverTarget::Done
                            } else if st.edit_reset_rect.map(hit_rect).unwrap_or(false) {
                                EditHoverTarget::Reset
                            } else if let Some((id, _, _)) =
                                st.edit_capsules.iter().find(|(_, _, r)| hit_rect(*r))
                            {
                                EditHoverTarget::BarModule(*id)
                            } else if let Some((id, _)) =
                                st.edit_shelf_capsules.iter().find(|(_, r)| hit_rect(*r))
                            {
                                EditHoverTarget::ShelfModule(*id)
                            } else {
                                EditHoverTarget::None
                            };
                            if next_hov != st.edit_hover_target {
                                st.edit_hover_target = next_hov;
                                st.render();
                            }
                            return;
                        }

                        // 2. Smooth Tray Icon Drag (5.5 DIP movement threshold)
                        if let Some(ref mut drag) = st.tray_drag {
                            let dx_dip = (x_px - drag.start_x_px) as f32 * 96.0 / st.dpi;
                            let dy_dip = (y_px - drag.start_y_px) as f32 * 96.0 / st.dpi;
                            drag.cur_x_dip = x_dip;
                            drag.cur_y_dip = y_dip;
                            let just_activated =
                                !drag.active && exceeds_tray_drag_threshold(dx_dip, dy_dip);
                            if just_activated {
                                drag.active = true;
                                hide_tip_now = true;
                            }
                            if drag.active {
                                if just_activated && !st.tray_expanded {
                                    let has_overflow = st
                                        .telemetry
                                        .tray_icons
                                        .iter()
                                        .any(|it| st.is_under_tray_arrow(it));
                                    if has_overflow {
                                        st.tray_expanded = true;
                                        st.tray_expand_spring.set_target(1.0);
                                        if !glass_gfx::global_motion().enabled {
                                            st.tray_expand_spring.snap(1.0);
                                        } else {
                                            st.mark_animating();
                                        }
                                    }
                                }
                                st.render();
                                return;
                            }
                        }

                        let strip_w = desktop_corner_width_dip(st.height_dip);
                        let over_corner =
                            st.config.topbar.show_desktop_strip && x_dip >= st.width_dip - strip_w;
                        let hovered_zone = if over_corner {
                            None
                        } else {
                            st.zones.iter().find(|z| {
                                x_dip >= z.left
                                    && x_dip <= z.right
                                    && !matches!(z.kind, HitZoneKind::ShowDesktopCorner)
                            })
                        };
                        let next_zone = hovered_zone.map(|z| (z.left, z.right));
                        let next_kind = hovered_zone.map(|z| z.kind.clone());
                        tray_under = match &next_kind {
                            Some(HitZoneKind::TrayIcon { key, .. }) if !modal_active => Some(*key),
                            _ => None,
                        };
                        let (next_pressed, next_pressed_kind) =
                            if st.pressed_armed && st.pressed_origin_bounds.is_some() {
                                if next_zone == st.pressed_origin_bounds {
                                    (st.pressed_origin_bounds, next_kind.clone())
                                } else {
                                    (None, None)
                                }
                            } else {
                                (None, None)
                            };
                        let tip_y = st.monitor_rect.top
                            + st.last_slide_px
                            + dip_to_px(st.height_dip + 5.0, st.dpi);
                        let dark = st.config.theme.dark_mode;
                        let lang = st.lang;
                        if let Some(z) = hovered_zone {
                            let cx_px = dip_to_px((z.left + z.right) * 0.5, st.dpi);
                            let screen_cx_px = st.bar_left_px() + cx_px;
                            if modal_active {
                                hide_tip_now = true;
                            } else {
                                match &z.kind {
                                    HitZoneKind::TrayIcon { tooltip, .. } => {
                                        tip_update = Some(Some((
                                            screen_cx_px,
                                            tip_y,
                                            tooltip.clone(),
                                            dark,
                                        )));
                                    }
                                    HitZoneKind::TrayOverflow => {
                                        let lbl = if st.tray_expanded {
                                            lang.t("tray.collapse_hidden")
                                        } else {
                                            lang.t("tray.expand_hidden")
                                        }
                                        .to_string();
                                        tip_update = Some(Some((screen_cx_px, tip_y, lbl, dark)));
                                    }
                                    _ => {
                                        tip_update = Some(None);
                                    }
                                }
                            }
                        } else if modal_active {
                            hide_tip_now = true;
                        } else {
                            tip_update = Some(None);
                        }
                        if modal_active {
                            // While a modal popover/flyout owns the message loop, the main
                            // animation loop is paused: keep the gliding hover pill hidden so
                            // it never freezes mid-flight alongside the active menu pill.
                            let needs_clear = st.hover_desktop_corner
                                || st.hovered_zone_bounds.is_some()
                                || st.hovered_zone_kind.is_some()
                                || st.hover_alpha.value > 0.01
                                || next_pressed != st.pressed_zone_bounds;
                            st.hover_desktop_corner = false;
                            st.hovered_zone_bounds = None;
                            st.hovered_zone_kind = None;
                            st.pressed_zone_bounds = next_pressed;
                            st.pressed_zone_kind = next_pressed_kind;
                            st.hover_alpha.snap(0.0);
                            if needs_clear {
                                st.render();
                            }
                        } else if over_corner != st.hover_desktop_corner
                            || next_zone != st.hovered_zone_bounds
                            || next_pressed != st.pressed_zone_bounds
                        {
                            st.hover_desktop_corner = over_corner;
                            st.hovered_zone_bounds = next_zone;
                            st.hovered_zone_kind = next_kind.clone();
                            st.pressed_zone_bounds = next_pressed;
                            st.pressed_zone_kind = next_pressed_kind;
                            let motion_on = glass_gfx::global_motion().enabled;
                            let inline_hover = next_kind
                                .as_ref()
                                .map(|k| k.uses_inline_capsule_state())
                                .unwrap_or(false);
                            if let Some((nl, nr)) = next_zone.filter(|_| !inline_hover) {
                                let long_jump = (nl - st.hover_left.value).abs() > 220.0;
                                if !motion_on || st.hover_alpha.value < 0.05 || long_jump {
                                    st.hover_left.snap(nl);
                                    st.hover_right.snap(nr);
                                } else {
                                    st.hover_left.set_target(nl);
                                    st.hover_right.set_target(nr);
                                }
                                if motion_on {
                                    st.hover_alpha.set_target(1.0);
                                } else {
                                    st.hover_alpha.snap(1.0);
                                }
                            } else if motion_on {
                                st.hover_alpha.set_target(0.0);
                            } else {
                                st.hover_alpha.snap(0.0);
                            }
                            if motion_on {
                                st.mark_animating();
                            }
                            st.render();
                        }
                    }
                }
            });
            if let Some(paths) = notch_drag_paths {
                let _ = start_native_file_drag(&paths);
                return LRESULT(0);
            }
            TOPBAR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if tray_under.is_some() || st.tray_hover.is_some() {
                            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                            let (sx, sy) =
                                current_cursor_screen_pos((lparam.0 & 0xFFFF) as i16 as i32, y_px);
                            st.hover_tray_icon(tray_under, sx, sy);
                        }
                    }
                }
            });
            if hide_tip_now {
                hide_tray_tooltip();
            } else if let Some(upd) = tip_update {
                if let Some((cx, ty, txt, _dark)) = upd {
                    let theme = TOPBAR
                        .with(|c| {
                            c.try_borrow()
                                .ok()
                                .and_then(|g| g.as_ref().map(|s| s.effective_theme()))
                        })
                        .unwrap_or_default();
                    show_tray_tooltip_themed(cx, ty, &txt, &theme);
                } else {
                    hide_tray_tooltip();
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            hide_tray_tooltip();
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        st.hover_tray_icon(None, 0, 0);
                        st.aim_cursor_light(None);
                        if st.surface.move_pointer(None) {
                            st.mark_animating();
                        }
                        if st.notch_mode_active() && st.notch.set_hovered(false) {
                            if st.notch.click_only_expand
                                && matches!(st.notch.view, crate::notch_island::NotchView::Resting)
                            {
                                st.render();
                            } else {
                                st.mark_animating();
                            }
                        }
                        if st.hover_desktop_corner
                            || st.hovered_zone_bounds.is_some()
                            || st.hovered_zone_kind.is_some()
                            || st.pressed_zone_bounds.is_some()
                            || st.pressed_armed
                        {
                            st.hover_desktop_corner = false;
                            st.hovered_zone_bounds = None;
                            st.hovered_zone_kind = None;
                            st.pressed_zone_bounds = None;
                            st.pressed_zone_kind = None;
                            st.pressed_origin_bounds = None;
                            st.pressed_armed = false;
                            st.hover_alpha.set_target(0.0);
                            st.mark_animating();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let had_drag =
                            st.tray_drag.take().is_some() || st.edit_drag.take().is_some();
                        let had_notch_press =
                            st.notch_consumed_down || st.notch.pressed_action.take().is_some();
                        st.notch_consumed_down = false;
                        st.notch_drag_origin = None;
                        st.notch.mixer.release();
                        if had_drag {
                            st.update_edit_neighbor_shifts();
                        }
                        if st.pressed_zone_bounds.take().is_some() || had_drag || had_notch_press {
                            st.pressed_zone_kind = None;
                            st.pressed_origin_bounds = None;
                            st.pressed_armed = false;
                            st.render();
                        } else {
                            st.pressed_zone_kind = None;
                            st.pressed_origin_bounds = None;
                            st.pressed_armed = false;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK if double_click_is_on_the_bar(lparam) => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            if let Some((key, ay, _, _)) = hit_topbar_tray_icon(x_px) {
                hide_tray_tooltip();
                let (sx, sy) = current_cursor_screen_pos(x_px, ay);
                TOPBAR.with(|c| {
                    if let Ok(guard) = c.try_borrow() {
                        if let Some(st) = guard.as_ref() {
                            st.tray_mirror.dispatch_mouse_event(
                                key,
                                TrayMouseEvent::LeftDoubleClick,
                                sx,
                                sy,
                            );
                            // Windows sends the second release too; this one never arms a press.
                            st.tray_mirror.dispatch_mouse_event(
                                key,
                                TrayMouseEvent::LeftUp,
                                sx,
                                sy,
                            );
                        }
                    }
                });
            }
            LRESULT(0)
        }
        // Anywhere else the second press of a double click is a press like the first: dropped,
        // its release would reach the bar, which looks only at x.
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut need_capture = false;
            let mut handled_edit = false;
            let mut pending_notch_act: Option<(
                NotchActionResult,
                i32,
                i32,
                UiLang,
                ThemeConfig,
                glass_core::ControlCenterConfig,
            )> = None;
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x_dip = x_px as f32 * 96.0 / st.dpi;
                        let y_dip = y_px as f32 * 96.0 / st.dpi;
                        st.notch_consumed_down = false;
                        if st.notch_mode_active() {
                            let in_notch = st.notch.point_in_notch(x_dip, y_dip, st.height_dip);
                            let in_trigger = y_dip <= st.height_dip
                                && st
                                    .notch
                                    .point_in_inline_indicators(x_dip, y_dip, st.height_dip);
                            let over_interactive_module = y_dip <= st.height_dip
                                && st.zones.iter().any(|z| x_dip >= z.left && x_dip <= z.right);
                            if in_notch {
                                st.pressed_armed = false;
                                st.pressed_zone_bounds = None;
                                st.pressed_origin_bounds = None;
                                st.notch_consumed_down = true;
                                need_capture = true;
                                if let Some(act) = st.notch.hit_test(x_dip, y_dip) {
                                    st.notch.pressed_action = Some(act);
                                    if let crate::notch_island::NotchHitAction::Mixer(hit) = act {
                                        st.notch.mixer.press(hit, x_dip);
                                    }
                                    st.notch_drag_origin = st
                                        .notch
                                        .shelf_paths_at(act)
                                        .map(|paths| (x_dip, y_dip, paths));
                                    let media_clone = st.telemetry.media.clone();
                                    let res = st.notch.execute_action(act, media_clone.as_ref());
                                    st.sync_notch_outside_hook();
                                    match res {
                                        NotchActionResult::Redraw | NotchActionResult::None => {
                                            st.trigger_notch_artwork_fetch();
                                            st.sync_notch_deadline_timer();
                                            st.mark_animating();
                                        }
                                        other => {
                                            st.sync_notch_deadline_timer();
                                            st.mark_animating();
                                            let ay = st.monitor_rect.top
                                                + dip_to_px(
                                                    st.height_dip + TOPBAR_POPOVER_GAP_DIP,
                                                    st.dpi,
                                                );
                                            let ar = st.bar_left_px() + st.screen_w_px
                                                - dip_to_px(12.0, st.dpi);
                                            pending_notch_act = Some((
                                                other,
                                                ay,
                                                ar,
                                                st.lang,
                                                st.effective_theme(),
                                                st.config.control_center.clone(),
                                            ));
                                        }
                                    }
                                    handled_edit = true;
                                    return;
                                }
                                st.render();
                                handled_edit = true;
                                return;
                            } else if in_trigger && !over_interactive_module {
                                st.pressed_armed = false;
                                st.pressed_zone_bounds = None;
                                st.pressed_origin_bounds = None;
                                st.notch_consumed_down = true;
                                need_capture = true;
                                st.notch.toggle_expand();
                                st.sync_notch_outside_hook();
                                st.trigger_notch_artwork_fetch();
                                st.sync_notch_deadline_timer();
                                st.mark_animating();
                                handled_edit = true;
                                return;
                            }
                        }
                        if st.edit_mode {
                            handled_edit = true;
                            let hit_rect = |r: D2D_RECT_F| {
                                x_dip >= r.left
                                    && x_dip <= r.right
                                    && y_dip >= r.top
                                    && y_dip <= r.bottom
                            };
                            if st.edit_done_rect.map(hit_rect).unwrap_or(false) {
                                st.exit_edit_mode();
                                return;
                            }
                            if st.edit_reset_rect.map(hit_rect).unwrap_or(false) {
                                st.reset_edit_modules();
                                return;
                            }
                            if let Some((id, _, r)) = st
                                .edit_capsules
                                .iter()
                                .find(|(_, _, r)| hit_rect(*r))
                                .copied()
                            {
                                st.edit_drag = Some(EditModuleDrag {
                                    id,
                                    from_shelf: false,
                                    start_x_dip: x_dip,
                                    start_y_dip: y_dip,
                                    grab_offset_x: (x_dip - r.left)
                                        .clamp(8.0, (r.right - r.left - 8.0).max(8.0)),
                                    capsule_w: r.right - r.left,
                                    cur_x_dip: x_dip,
                                    cur_y_dip: y_dip,
                                    active: false,
                                    drop_target: None,
                                });
                                need_capture = true;
                                return;
                            }
                            if let Some((id, r)) = st
                                .edit_shelf_capsules
                                .iter()
                                .find(|(_, r)| hit_rect(*r))
                                .copied()
                            {
                                st.edit_drag = Some(EditModuleDrag {
                                    id,
                                    from_shelf: true,
                                    start_x_dip: x_dip,
                                    start_y_dip: y_dip,
                                    grab_offset_x: (x_dip - r.left)
                                        .clamp(8.0, (r.right - r.left - 8.0).max(8.0)),
                                    capsule_w: r.right - r.left,
                                    cur_x_dip: x_dip,
                                    cur_y_dip: y_dip,
                                    active: false,
                                    drop_target: None,
                                });
                                need_capture = true;
                                return;
                            }
                            return;
                        }

                        let hit = st
                            .zones
                            .iter()
                            .find(|z| x_dip >= z.left && x_dip <= z.right);
                        let z_bounds = hit.and_then(|z| {
                            if matches!(z.kind, HitZoneKind::ShowDesktopCorner) {
                                None
                            } else {
                                Some((z.left, z.right))
                            }
                        });
                        st.pressed_origin_bounds = hit.map(|z| (z.left, z.right));
                        st.pressed_zone_bounds = z_bounds;
                        st.pressed_zone_kind = if z_bounds.is_some() {
                            hit.map(|z| z.kind.clone())
                        } else {
                            None
                        };
                        st.pressed_armed = hit.is_some();
                        if z_bounds.is_some() {
                            st.render();
                        }
                    }
                }
            });
            if let Some((act, ay, ar, lang, theme, cc_cfg)) = pending_notch_act {
                let _popup_bounds_guard = active_bar_popup_bounds();
                match act {
                    NotchActionResult::ToggleMicMute => {
                        let _ = toggle_master_mic_mute_returning();
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    st.render();
                                }
                            }
                        });
                        return LRESULT(0);
                    }
                    NotchActionResult::CopyShelf(paths) => {
                        let _ = copy_files_to_clipboard_hdrop(&paths);
                        return LRESULT(0);
                    }
                    NotchActionResult::OpenNotification(id_opt) => {
                        let handled = id_opt
                            .map(glass_powertools::fire_glass_island_notification_click)
                            .unwrap_or(false);
                        if !handled {
                            glass_win_shell::open_windows_notification_center();
                        }
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    st.mark_animating();
                                }
                            }
                        });
                        return LRESULT(0);
                    }
                    NotchActionResult::OpenTransfer => {
                        glass_win_shell::open_native_transfer();
                        return LRESULT(0);
                    }
                    NotchActionResult::FocusMediaApp { source_app, title } => {
                        glass_win_shell::focus_media_source_window(&source_app, &title);
                        return LRESULT(0);
                    }
                    NotchActionResult::TimerTogglePause => {
                        glass_powertools::dispatch_glass_island_timer_command(
                            glass_powertools::IslandTimerCommand::TogglePause,
                        );
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    st.mark_animating();
                                }
                            }
                        });
                        return LRESULT(0);
                    }
                    NotchActionResult::TimerReset => {
                        glass_powertools::dispatch_glass_island_timer_command(
                            glass_powertools::IslandTimerCommand::Reset,
                        );
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    st.mark_animating();
                                }
                            }
                        });
                        return LRESULT(0);
                    }
                    _ => {}
                }
                let _ = dismiss_active_modal();
                match act {
                    NotchActionResult::OpenControlCenter => {
                        let _ =
                            show_control_center_with_config(ar, ay, 0, lang, &theme, &cc_cfg, None);
                    }
                    NotchActionResult::OpenSpotlight => {
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    (st.callback)(TopBarAction::OpenSpotlight);
                                }
                            }
                        });
                    }
                    NotchActionResult::OpenWidgets => {
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    (st.callback)(TopBarAction::OpenWidgetGallery);
                                }
                            }
                        });
                    }
                    NotchActionResult::OpenSettings => {
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    (st.callback)(TopBarAction::OpenSettings);
                                }
                            }
                        });
                    }
                    _ => {}
                }
                return LRESULT(0);
            }
            if handled_edit {
                if need_capture {
                    let _ = SetCapture(hwnd);
                }
                return LRESULT(0);
            }
            hide_tray_tooltip();
            if let Some((key, _, _, _)) = hit_topbar_tray_icon(x_px) {
                hide_tray_tooltip();
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let x_dip = x_px as f32 * 96.0 / st.dpi;
                            let y_dip = y_px as f32 * 96.0 / st.dpi;
                            let (originally_promoted, icon_revision) = st
                                .telemetry
                                .tray_icons
                                .iter()
                                .find(|it| it.key == key)
                                .map(|it| (it.is_promoted, it.icon_revision))
                                .unwrap_or((true, 0));
                            // Buffer tray press until either >= 5.5 DIP drag or native click on LBUTTONUP!
                            st.tray_drag = Some(TrayDragState {
                                key,
                                icon_revision,
                                start_x_px: x_px,
                                start_y_px: y_px,
                                cur_x_dip: x_dip,
                                cur_y_dip: y_dip,
                                active: false,
                                originally_promoted,
                            });
                        }
                    }
                });
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let shift_held = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            if !shift_held {
                if let Some((key, ay, _, _)) = hit_topbar_tray_icon(x_px) {
                    hide_tray_tooltip();
                    let (sx, sy) = current_cursor_screen_pos(x_px, ay);
                    TOPBAR.with(|c| {
                        if let Ok(guard) = c.try_borrow() {
                            if let Some(st) = guard.as_ref() {
                                st.tray_mirror.dispatch_mouse_event(
                                    key,
                                    TrayMouseEvent::RightDown,
                                    sx,
                                    sy,
                                );
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_MBUTTONDOWN | WM_MBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let in_notch_area = TOPBAR.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| {
                        let st = g.as_ref()?;
                        if !st.notch_mode_active() {
                            return Some(false);
                        }
                        let x_dip = x_px as f32 * 96.0 / st.dpi;
                        let y_dip = y_px as f32 * 96.0 / st.dpi;
                        Some(
                            y_dip > st.height_dip
                                || st.notch.point_in_notch(x_dip, y_dip, st.height_dip),
                        )
                    })
                    .unwrap_or(false)
            });
            if in_notch_area {
                return LRESULT(0);
            }
            if let Some((key, ay, _, _)) = hit_topbar_tray_icon(x_px) {
                hide_tray_tooltip();
                let (sx, sy) = current_cursor_screen_pos(x_px, ay);
                let ev = if msg == WM_MBUTTONDOWN {
                    TrayMouseEvent::MiddleDown
                } else {
                    TrayMouseEvent::MiddleUp
                };
                TOPBAR.with(|c| {
                    if let Ok(guard) = c.try_borrow() {
                        if let Some(st) = guard.as_ref() {
                            st.tray_mirror.dispatch_mouse_event(key, ev, sx, sy);
                        }
                    }
                });
            } else if msg == WM_MBUTTONUP {
                let pending = TOPBAR.with(|c| {
                    let Ok(mut guard) = c.try_borrow_mut() else {
                        return None;
                    };
                    let st = guard.as_mut()?;
                    let x_dip = x_px as f32 * 96.0 / st.dpi;
                    let kind = st
                        .zones
                        .iter()
                        .find(|z| x_dip >= z.left && x_dip <= z.right)
                        .map(|z| z.kind.clone());
                    let src = st
                        .telemetry
                        .media
                        .as_ref()
                        .map(|m| m.source_app.clone())
                        .unwrap_or_default();
                    Some((kind, st.lang, st.effective_theme(), src))
                });
                if let Some((kind, lang, theme, src)) = pending {
                    match kind {
                        Some(HitZoneKind::Volume) => {
                            toggle_master_mute();
                            let level_info = TOPBAR.with(|c| {
                                let Ok(mut guard) = c.try_borrow_mut() else {
                                    return None;
                                };
                                let st = guard.as_mut()?;
                                st.refresh_telemetry(true, false);
                                Some((
                                    st.telemetry.volume_pct as f32 / 100.0,
                                    st.telemetry.muted,
                                    if st.telemetry.muted {
                                        lang.t("sound.muted").to_string()
                                    } else {
                                        format!("{}%", st.telemetry.volume_pct)
                                    },
                                ))
                            });
                            if let Some((lvl, muted, label)) = level_info {
                                let _ = emit_level_status(
                                    false,
                                    lvl,
                                    muted,
                                    &label,
                                    &theme,
                                    lang.is_rtl(),
                                    false,
                                );
                            }
                        }
                        Some(
                            HitZoneKind::MediaPopup
                            | HitZoneKind::MediaPrev
                            | HitZoneKind::MediaPlayPause
                            | HitZoneKind::MediaNext,
                        ) => {
                            control_media_session_async(&src, MediaControlCmd::TogglePlayPause);
                            TOPBAR.with(|c| {
                                if let Ok(mut guard) = c.try_borrow_mut() {
                                    if let Some(st) = guard.as_mut() {
                                        st.refresh_telemetry(true, false);
                                    }
                                }
                            });
                        }
                        _ => {}
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let raw_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            if scroll_notch_notifications(hwnd, raw_delta) {
                return LRESULT(0);
            }
            let delta = glass_gfx::wheel_slider_notches(hwnd.0 as isize, raw_delta);
            if delta == 0 {
                return LRESULT(0);
            }
            let pending = TOPBAR.with(|c| {
                let Ok(mut guard) = c.try_borrow_mut() else {
                    return None;
                };
                let st = guard.as_mut()?;
                let mut pt = POINT::default();
                let hovered_kind = if unsafe { GetCursorPos(&mut pt).is_ok() } {
                    let x_dip = (pt.x - st.bar_left_px()) as f32 * 96.0 / st.dpi;
                    let y_dip =
                        (pt.y - st.monitor_rect.top - st.last_slide_px) as f32 * 96.0 / st.dpi;
                    if st.notch_mode_active()
                        && (y_dip > st.height_dip
                            || st.notch.point_in_notch(x_dip, y_dip, st.height_dip))
                    {
                        return None;
                    }
                    st.zones
                        .iter()
                        .find(|z| x_dip >= z.left && x_dip <= z.right)
                        .map(|z| z.kind.clone())
                } else {
                    None
                };
                Some((hovered_kind, st.lang, st.effective_theme()))
            });
            if let Some((hovered_kind, lang, theme)) = pending {
                match hovered_kind {
                    Some(HitZoneKind::Display | HitZoneKind::Battery) => {
                        let cur = get_ddc_brightness().unwrap_or(0.65);
                        let step = delta as f32 * 0.05;
                        let next = (cur + step).clamp(0.05, 1.0);
                        set_ddc_brightness(next);
                        let pct = (next * 100.0).round() as i32;
                        let label = format!("{pct}%");
                        let _ = emit_level_status(
                            true,
                            next,
                            false,
                            &label,
                            &theme,
                            lang.is_rtl(),
                            false,
                        );
                    }
                    Some(HitZoneKind::Microphone) => {
                        let (cur_vol, _muted) = get_master_mic_volume().unwrap_or((0.8, false));
                        let step = delta as f32 * 0.05;
                        let next_vol = (cur_vol + step).clamp(0.0, 1.0);
                        set_master_mic_volume(next_vol);
                        let pct = (next_vol * 100.0).round() as i32;
                        let label = format!("{} {pct}%", lang.t("tb.microphone_label"));
                        let _ = emit_system_status(StatusNoticePayload {
                            kind: StatusEventKind::Volume,
                            title: &label,
                            subtitle: "",
                            dwell_ms: 1_650,
                            theme: &theme,
                            rtl: lang.is_rtl(),
                            suppressed: false,
                        });
                        TOPBAR.with(|c| {
                            if let Ok(mut guard) = c.try_borrow_mut() {
                                if let Some(st) = guard.as_mut() {
                                    st.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                    _ => {
                        let (cur_vol, _muted) = get_master_volume().unwrap_or((0.5, false));
                        let step = delta as f32 * 0.02;
                        let next_vol = (cur_vol + step).clamp(0.0, 1.0);
                        set_master_volume(next_vol);
                        let pct = (next_vol * 100.0).round() as i32;
                        let label = format!("{pct}%");
                        let _ = emit_level_status(
                            false,
                            next_vol,
                            false,
                            &label,
                            &theme,
                            lang.is_rtl(),
                            false,
                        );
                        TOPBAR.with(|c| {
                            if let Ok(mut guard) = c.try_borrow_mut() {
                                if let Some(st) = guard.as_mut() {
                                    st.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut release_cap = false;
            let mut handled_edit = false;
            let mut finished_tray_drag: Option<(
                TrayDragState,
                f32,
                f32,
                f32,
                bool,
                UiLang,
                ThemeConfig,
            )> = None;
            let mut canceled_press = false;
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.notch_consumed_down {
                            st.notch_consumed_down = false;
                            st.notch_drag_origin = None;
                            st.notch.mixer.release();
                            release_cap = true;
                            if st.notch.pressed_action.take().is_some() {
                                st.render();
                            }
                            handled_edit = true;
                            return;
                        }
                        if st.edit_mode {
                            handled_edit = true;
                            if let Some(drag) = st.edit_drag.take() {
                                release_cap = true;
                                let y_dip = y_px as f32 * 96.0 / st.dpi;
                                if drag.active {
                                    if !drag.from_shelf && y_dip > st.height_dip + 8.0 {
                                        st.modules_cfg
                                            .set_mode(drag.id.as_str(), ModuleVisibility::Hidden);
                                        st.commit_edit_modules_live();
                                    } else if let Some(dtgt) = drag.drop_target {
                                        if drag.from_shelf {
                                            st.modules_cfg
                                                .set_mode(drag.id.as_str(), ModuleVisibility::Show);
                                        }
                                        st.modules_cfg.move_module_before_or_end(
                                            drag.id.as_str(),
                                            dtgt.zone,
                                            dtgt.before_id.map(|m| m.as_str()),
                                        );
                                        st.commit_edit_modules_live();
                                    }
                                    st.update_edit_neighbor_shifts();
                                    st.render();
                                } else {
                                    // Crisp click without drag toggles/cycles module visibility
                                    let next_mode = if drag.from_shelf {
                                        ModuleVisibility::Show
                                    } else {
                                        st.modules_cfg.mode_of(drag.id).cycle()
                                    };
                                    st.modules_cfg.set_mode(drag.id.as_str(), next_mode);
                                    st.commit_edit_modules_live();
                                    st.render();
                                }
                            }
                            return;
                        }

                        if let Some(drag) = st.tray_drag.take() {
                            release_cap = true;
                            finished_tray_drag = Some((
                                drag,
                                st.height_dip,
                                st.tray_arrow_center_x_dip,
                                st.dpi,
                                st.lang.is_rtl(),
                                st.lang,
                                st.effective_theme(),
                            ));
                        }
                        // A release under the bar is no click on a module.
                        canceled_press |= y_px as f32 * 96.0 / st.dpi > st.height_dip;
                        let had_visual_press = st.pressed_zone_bounds.take().is_some()
                            || st.pressed_zone_kind.take().is_some();
                        let origin = st.pressed_origin_bounds.take();
                        if st.pressed_armed {
                            st.pressed_armed = false;
                            let x_dip = x_px as f32 * 96.0 / st.dpi;
                            if let Some((ol, or)) = origin {
                                if x_dip < ol || x_dip > or {
                                    canceled_press = true;
                                }
                            }
                        }
                        if had_visual_press {
                            st.render();
                        }
                    }
                }
            });
            if release_cap {
                let _ = ReleaseCapture();
            }
            if handled_edit {
                return LRESULT(0);
            }
            if let Some((drag, bar_h_dip, arrow_cx_dip, dpi, rtl, lang, theme)) = finished_tray_drag
            {
                if drag.active {
                    let drop_x = x_px as f32 * 96.0 / dpi;
                    let drop_y = y_px as f32 * 96.0 / dpi;
                    let next_promoted =
                        classify_tray_drop_promoted(drop_x, drop_y, bar_h_dip, arrow_cx_dip, rtl);
                    if next_promoted != drag.originally_promoted {
                        set_topbar_tray_pin_state(drag.key, next_promoted);
                        let msg = if next_promoted {
                            lang.t("tray.always_show")
                        } else {
                            lang.t("tray.hide_under_arrow")
                        };
                        let _ = emit_system_status(StatusNoticePayload {
                            kind: StatusEventKind::System,
                            title: msg,
                            subtitle: "",
                            dwell_ms: 1_900,
                            theme: &theme,
                            rtl: lang.is_rtl(),
                            suppressed: false,
                        });
                    } else {
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.render();
                                }
                            }
                        });
                    }
                } else {
                    // Below 5.5 DIP movement -> 100% native Windows tray left-click!
                    hide_tray_tooltip();
                    let (sx, sy) = current_cursor_screen_pos(x_px, dip_to_px(bar_h_dip + 4.0, dpi));
                    TOPBAR.with(|c| {
                        if let Ok(guard) = c.try_borrow() {
                            if let Some(st) = guard.as_ref() {
                                st.tray_mirror.dispatch_mouse_event(
                                    drag.key,
                                    TrayMouseEvent::LeftDown,
                                    sx,
                                    sy,
                                );
                                st.tray_mirror.dispatch_mouse_event(
                                    drag.key,
                                    TrayMouseEvent::LeftUp,
                                    sx,
                                    sy,
                                );
                            }
                        }
                    });
                }
                return LRESULT(0);
            }
            if canceled_press {
                return LRESULT(0);
            }
            // If an ephemeral popup/flyout is already open, close it once and defer click until guard drops.
            if active_modal_hwnd() != 0 {
                TOPBAR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.pending_deferred_lclick = Some(x_px);
                        }
                    }
                });
                let _ = defer_until_modal_closed(
                    hwnd,
                    WM_APP_DEFERRED_LCLICK,
                    WPARAM(x_px as usize),
                    LPARAM(0),
                );
            } else {
                handle_topbar_click_safe(x_px);
            }
            LRESULT(0)
        }
        WM_APP_DEFERRED_LCLICK => {
            if defer_until_modal_closed(hwnd, WM_APP_DEFERRED_LCLICK, wparam, LPARAM(0)) {
                return LRESULT(0);
            }
            let latest_x = TOPBAR.with(|c| {
                c.try_borrow_mut()
                    .ok()
                    .and_then(|mut g| g.as_mut().and_then(|s| s.pending_deferred_lclick.take()))
            });
            if let Some(x_px) = latest_x {
                handle_topbar_click_safe(x_px);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let handled_edit = TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.notch_mode_active() {
                            let x_dip = x_px as f32 * 96.0 / st.dpi;
                            let y_dip = y_px as f32 * 96.0 / st.dpi;
                            if y_dip > st.height_dip
                                || st.notch.point_in_notch(x_dip, y_dip, st.height_dip)
                            {
                                return true;
                            }
                        }
                        if st.edit_mode {
                            let x_dip = x_px as f32 * 96.0 / st.dpi;
                            let y_dip = y_px as f32 * 96.0 / st.dpi;
                            let hit_rect = |r: D2D_RECT_F| {
                                x_dip >= r.left
                                    && x_dip <= r.right
                                    && y_dip >= r.top
                                    && y_dip <= r.bottom
                            };
                            if let Some((id, _, _)) = st
                                .edit_capsules
                                .iter()
                                .find(|(_, _, r)| hit_rect(*r))
                                .copied()
                            {
                                let next = st.modules_cfg.mode_of(id).cycle();
                                st.modules_cfg.set_mode(id.as_str(), next);
                                st.commit_edit_modules_live();
                                st.render();
                            } else if let Some((id, _)) = st
                                .edit_shelf_capsules
                                .iter()
                                .find(|(_, r)| hit_rect(*r))
                                .copied()
                            {
                                st.modules_cfg.set_mode(id.as_str(), ModuleVisibility::Show);
                                st.commit_edit_modules_live();
                                st.render();
                            }
                            return true;
                        }
                    }
                }
                false
            });
            if handled_edit {
                return LRESULT(0);
            }
            if !defer_until_modal_closed(
                hwnd,
                WM_APP_DEFERRED_RCLICK,
                WPARAM(x_px as usize),
                LPARAM(0),
            ) {
                handle_topbar_rclick_safe(x_px);
            }
            LRESULT(0)
        }
        WM_APP_DEFERRED_RCLICK => {
            if defer_until_modal_closed(hwnd, WM_APP_DEFERRED_RCLICK, wparam, LPARAM(0)) {
                return LRESULT(0);
            }
            handle_topbar_rclick_safe(wparam.0 as i32);
            LRESULT(0)
        }
        WM_APP_MIC_UPDATE => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(false, false);
                    }
                }
            });
            LRESULT(0)
        }
        m if m == glass_powertools::WM_APP_ISLAND_EVENT => {
            deliver_island_events();
            LRESULT(0)
        }
        WM_APP_WEATHER_READY => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_TOPBAR_ASYNC_UPDATE => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(false, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_MEDIA_UPDATE => {
            let track_changed = wparam.0 == 1;
            enum MediaBannerAction {
                Show(MediaTrackInfo, i32, ThemeConfig),
                Sync(MediaTrackInfo),
                Close,
                None,
            }
            let (action, media_for_bus) = TOPBAR.with(|c| {
                let Ok(mut guard) = c.try_borrow_mut() else {
                    return (MediaBannerAction::None, None);
                };
                let Some(st) = guard.as_mut() else {
                    return (MediaBannerAction::None, None);
                };
                let media_now = st.media_svc.current();
                st.refresh_telemetry(false, false);
                if !st.config.topbar.enabled {
                    st.telemetry.media = media_now.clone();
                }
                let media_opt = media_now.clone();
                let notch_on = st.notch_mode_active();
                let standalone_on = st.config.topbar.glass_island_enabled
                    && st.config.topbar.glass_island.mode != GlassIslandMode::TopBarNotch;
                let any_island_on = notch_on || standalone_on;
                let suppress_banner = crate::media_banner::should_suppress_media_banner(
                    any_island_on,
                    st.config.topbar.glass_island.show_media,
                    // The banner opens on the screen of the pointer, which can be another one.
                    st.is_fullscreen_hidden
                        || (st.config.general.auto_hide_fullscreen
                            && is_monitor_fullscreen(glass_gfx::monitor_from_cursor().rect)),
                );
                let playing = media_now.as_ref().is_some_and(|m| m.is_playing);
                let (banner_due, waiting) =
                    crate::media_banner::banner_due(st.banner_waiting, track_changed, playing);
                st.banner_waiting = waiting;
                let banner_act = match media_now {
                    Some(ref track) if track.has_track() => {
                        if !st.is_fullscreen_hidden && st.config.topbar.enabled {
                            if !suppress_banner
                                && banner_due
                                && st.config.notifications.enabled
                                && st.config.notifications.media_toast
                                && st.config.media.show_track_toast
                            {
                                MediaBannerAction::Show(
                                    track.clone(),
                                    st.monitor_rect.top + dip_to_px(st.height_dip + 8.0, st.dpi),
                                    st.effective_theme(),
                                )
                            } else {
                                MediaBannerAction::Sync(track.clone())
                            }
                        } else {
                            MediaBannerAction::None
                        }
                    }
                    _ => MediaBannerAction::Close,
                };
                (st.callback)(TopBarAction::MediaChanged(media_opt.clone()));
                (banner_act, media_opt)
            });
            glass_powertools::glass_island_update_media_info(media_for_bus, track_changed);
            match action {
                MediaBannerAction::Show(track, top_y_px, theme) => {
                    let _popup_bounds_guard = active_bar_popup_bounds();
                    show_media_banner_themed(track, top_y_px, &theme);
                }
                MediaBannerAction::Sync(track) => {
                    update_media_banner_state(&track);
                }
                MediaBannerAction::Close => close_media_banner(),
                MediaBannerAction::None => {}
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, _)) = dpi_from_wm_dpichanged(wparam, lparam) {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let dpi = new_dpi.max(96.0);
                            st.dpi = dpi;
                            st.cached_fonts = None;
                            st.last_notch_win_h_px = 0;
                            let mon = bar_monitor(&st.config.topbar, st.extra);
                            st.monitor_hmonitor = mon.hmonitor;
                            st.monitor_rect = mon.rect;
                            let usable_width = st
                                .config
                                .topbar
                                .usable_width_for_resolution(mon.width(), mon.height());
                            let (bar_offset_px, screen_w) =
                                centered_bar_geometry_px(mon.width(), dpi, usable_width);
                            let bar_left = mon.rect.left + bar_offset_px;
                            let height_px = dip_to_px(st.height_dip, dpi).max(20);
                            let bar_win_h_px =
                                dip_to_px(st.effective_bar_window_height_dip(), dpi).max(20);
                            st.screen_w_px = screen_w;
                            st.width_dip = screen_w as f32 * 96.0 / dpi;
                            dismiss_bar_popups();
                            if st.appbar_guard.is_some() {
                                glass_win_shell::deferred::post_display_change(
                                    hwnd,
                                    WM_DISPLAYCHANGE,
                                    WPARAM(0),
                                );
                            }
                            let _ = st.surface.resize(screen_w as u32, bar_win_h_px as u32, dpi);
                            if st.config.topbar.enabled && !st.bar_window_hidden {
                                let y_px = dip_to_px(st.slide_y.value, dpi);
                                st.last_slide_px = y_px;
                                let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
                                if st.backdrop_visible {
                                    defer_window_pos_pair(
                                        (
                                            st.bar_hwnd,
                                            HWND_TOPMOST,
                                            bar_left,
                                            mon.rect.top + y_px,
                                            screen_w,
                                            bar_win_h_px,
                                            flags,
                                        ),
                                        (
                                            st.backdrop_hwnd,
                                            st.bar_hwnd,
                                            bar_left,
                                            mon.rect.top + y_px,
                                            screen_w,
                                            height_px,
                                            flags,
                                        ),
                                    );
                                } else {
                                    let _ = SetWindowPos(
                                        st.bar_hwnd,
                                        HWND_TOPMOST,
                                        bar_left,
                                        mon.rect.top + y_px,
                                        screen_w,
                                        bar_win_h_px,
                                        flags,
                                    );
                                }
                                st.render();
                            }
                            st.sync_extra_bars(true);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        // Reserving the space again sends one more settings change: without a new
                        // screen size that would never end.
                        st.recompute_display_metrics(msg == WM_DISPLAYCHANGE);
                        if msg == WM_DISPLAYCHANGE || wparam.0 == SPI_SETDESKWALLPAPER.0 as usize {
                            st.resample_wallpaper();
                            st.update_palette_targets(true);
                        }
                        st.resample_adaptive_color();
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_TELEMETRY_ID {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.bar_window_hidden
                                || st.suspended
                                || st.is_fullscreen_hidden
                                || !st.config.topbar.enabled
                            {
                                st.sync_telemetry_timer();
                                return;
                            }
                            st.tick_counter = st.tick_counter.wrapping_add(1);
                            st.refresh_telemetry(false, false);
                            st.sync_telemetry_timer();
                        }
                    }
                });
            } else if wparam.0 == TIMER_ADAPTIVE_DEBOUNCE1_ID
                || wparam.0 == TIMER_ADAPTIVE_DEBOUNCE2_ID
            {
                let _ = KillTimer(hwnd, wparam.0);
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.adaptive_debounce.on_timer_fired(wparam.0);
                            st.refresh_telemetry(false, false);
                        }
                    }
                });
            } else if wparam.0 == TIMER_DRAG_DESKTOP_ID {
                let _ = KillTimer(hwnd, TIMER_DRAG_DESKTOP_ID);
                let resting = with_bar(hwnd, |st| st.drag_on_desktop_corner && !st.suspended);
                // Outside the borrow, and not inside the drag's own call into this window.
                if resting == Some(true) {
                    show_desktop_during_drag();
                    with_bar(hwnd, |st| {
                        st.refresh_telemetry(true, false);
                        (st.callback)(TopBarAction::WindowsChanged);
                    });
                }
            } else if wparam.0 == TIMER_NOTCH_LYRIC_ID {
                let _ = KillTimer(hwnd, TIMER_NOTCH_LYRIC_ID);
                TOPBAR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.render();
                        }
                    }
                });
            } else if wparam.0 == TIMER_NOTCH_MIXER_ID {
                let open = TOPBAR.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|st| st.notch.mixer_open()))
                });
                match open {
                    Some(true) => crate::island_mixer::refresh(),
                    Some(false) => {
                        let _ = KillTimer(hwnd, TIMER_NOTCH_MIXER_ID);
                    }
                    None => {}
                }
            } else if wparam.0 == TIMER_NOTCH_REVERT_ID {
                let _ = KillTimer(hwnd, TIMER_NOTCH_REVERT_ID);
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.notch.check_deadlines() {
                                st.sync_notch_outside_hook();
                                st.mark_animating();
                            } else if !st.animating {
                                st.render();
                            }
                            st.sync_notch_deadline_timer();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            let parsed = parse_energy_saver_broadcast(wparam.0, lparam.0);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let _ = st.refresh_energy_saver_state(parsed);
                    }
                }
            });
            LRESULT(1)
        }
        WM_QUERYENDSESSION | WM_ENDSESSION => {
            LRESULT(handle_end_session_window_msg(msg, wparam.0).unwrap_or(0))
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
