//! Window procedure and context menu.

use super::*;
use crate::tray_tooltip::{hide_tray_tooltip, show_tray_tooltip_themed};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ClientToScreen;

pub(super) fn open_context_menu(anchor_x: i32, anchor_y: i32) {
    let menu_meta = ISLAND_STATE.with(|c| {
        let g = c.try_borrow().ok()?;
        let st = g.as_ref()?;
        Some((
            StandaloneState::live_theme(&st.config),
            glass_win_shell::detect_os_lang(&st.config.general.language),
            st.island_cfg.mode,
            st.config.topbar.enabled,
            st.is_bottom(),
        ))
    });
    let Some((theme, lang, mode, topbar_enabled, is_bottom)) = menu_meta else {
        return;
    };
    let move_lbl = if mode == GlassIslandMode::StandaloneBottom {
        lang.t("island.mode_standalone_top").to_string()
    } else {
        lang.t("island.mode_standalone_bottom").to_string()
    };
    let toggle_tb_lbl = if topbar_enabled {
        lang.t("tb_cfg.disable_topbar").to_string()
    } else {
        lang.t("tb_cfg.enable_topbar").to_string()
    };
    let entries = vec![
        PopoverEntry::Item {
            id: CTX_SETTINGS,
            label: lang.t("island.sec_title").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: CTX_TOGGLE_EDGE,
            label: move_lbl,
            danger: false,
        },
        PopoverEntry::Item {
            id: CTX_ATTACH_TOPBAR,
            label: lang.t("island.mode_notch").into(),
            danger: false,
        },
        PopoverEntry::Separator,
        PopoverEntry::Item {
            id: CTX_TOGGLE_TOPBAR,
            label: toggle_tb_lbl,
            danger: false,
        },
        PopoverEntry::Item {
            id: CTX_SYSTEM_MENU,
            label: "GlassShell".into(),
            danger: false,
        },
    ];
    let anchor = if is_bottom {
        PopoverAnchor::AboveDock
    } else {
        PopoverAnchor::BelowTopBar
    };
    let picked =
        show_glass_popover_themed_rtl(anchor_x, anchor_y, anchor, &theme, lang.is_rtl(), entries);
    match picked {
        Some(CTX_SETTINGS) => emit_action(StandaloneIslandAction::OpenSettings),
        Some(CTX_TOGGLE_EDGE) => {
            let next = if mode == GlassIslandMode::StandaloneBottom {
                GlassIslandMode::StandaloneTop
            } else {
                GlassIslandMode::StandaloneBottom
            };
            emit_action(StandaloneIslandAction::SwitchIslandMode(next));
        }
        Some(CTX_ATTACH_TOPBAR) => {
            emit_action(StandaloneIslandAction::SwitchIslandMode(
                GlassIslandMode::TopBarNotch,
            ));
        }
        Some(CTX_TOGGLE_TOPBAR) => emit_action(StandaloneIslandAction::ToggleTopBar),
        Some(CTX_SYSTEM_MENU) => emit_action(StandaloneIslandAction::OpenSystemMenu),
        _ => {}
    }
}

pub(super) unsafe extern "system" fn standalone_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if glass_gfx::quits_on_close(msg) {
            return LRESULT(0);
        }
        standalone_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub(super) unsafe fn standalone_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let shell_suspended = ISLAND_STATE.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|st| st.shell_suspended))
            .unwrap_or(false)
    });
    if shell_suspended {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let inside = ISLAND_STATE.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| {
                        let st = g.as_ref()?;
                        if !st.visible {
                            return Some(false);
                        }
                        let lx = (sx - st.win_x) as f32 * 96.0 / st.eff_dpi;
                        let ly = (sy - st.win_y) as f32 * 96.0 / st.eff_dpi;
                        let p = st.live_pill_rect_dip();
                        let top_hit = if !st.is_bottom() && st.retract_s.value <= 0.04 {
                            (0.0..=TOP_EDGE_ZONE_DIP).contains(&ly)
                        } else {
                            ly >= p.top && ly <= p.bottom
                        };
                        Some(lx >= p.left && lx <= p.right && top_hit)
                    })
                    .unwrap_or(false)
            });
            LRESULT(if inside {
                HTCLIENT as isize
            } else {
                HTTRANSPARENT as isize
            })
        }
        WM_APP_ISLAND_EVENT => {
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.drain_events();
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let raw_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let notches = glass_gfx::wheel_notches(hwnd.0 as isize, raw_delta);
            if notches != 0 {
                ISLAND_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.scroll_list(notches);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_ISLAND_ART_READY => {
            if let Some((key, thumb)) = PENDING_ART.lock().ok().and_then(|mut g| g.take()) {
                ISLAND_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.visible && st.art_key == key {
                                st.art_accent = thumb.as_ref().and_then(|(aw, ah, px)| {
                                    crate::media_banner::extract_cover_accent_bgra(*aw, *ah, px)
                                });
                                let cover = thumb.as_ref().and_then(|(aw, ah, px)| {
                                    st.surface.as_ref()?.create_icon_bitmap(*aw, *ah, px).ok()
                                });
                                if cover.is_some() {
                                    st.art_retry_after = None;
                                }
                                if cover.is_some() || st.art_bitmap.is_some() {
                                    st.swap.set_cover(&mut st.art_bitmap, cover);
                                }
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_ISLAND_SHELF_ICON => {
            let batch: Vec<PendingShelfIcon> = PENDING_SHELF_ICONS
                .lock()
                .ok()
                .map(|mut q| q.drain(..).collect())
                .unwrap_or_default();
            if !batch.is_empty() {
                ISLAND_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let mut any = false;
                            for (path, icon_opt) in batch {
                                st.shelf_icons_pending.remove(&path);
                                if let Some((w, h, pixels)) = icon_opt {
                                    if st.visible
                                        && st.shelf_items.iter().any(|i| i.path == path)
                                        && st.shelf_icons.len() < MAX_SHELF_ICONS
                                    {
                                        if let Some(bmp) = st
                                            .surface
                                            .as_ref()
                                            .and_then(|s| s.create_icon_bitmap(w, h, &pixels).ok())
                                        {
                                            st.shelf_icons.insert(path, bmp);
                                            any = true;
                                        }
                                    }
                                }
                            }
                            if any && !st.animating {
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_ISLAND_OUTSIDE_CLICK => {
            let sx = wparam.0 as i32;
            let sy = lparam.0 as i32;
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if matches!(st.view, IslandView::Expanded) {
                            let lx = (sx - st.win_x) as f32 * 96.0 / st.eff_dpi;
                            let ly = (sy - st.win_y) as f32 * 96.0 / st.eff_dpi;
                            let p = st.live_pill_rect_dip();
                            if !(lx >= p.left && lx <= p.right && ly >= p.top && ly <= p.bottom) {
                                st.view = IslandView::Resting;
                                st.retarget();
                                st.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                ISLAND_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if matches!(st.view, IslandView::Expanded) {
                                st.view = IslandView::Resting;
                                st.retarget();
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_TIMER => {
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        match wparam.0 {
                            TIMER_DEADLINE_ID => {
                                st.check_deadlines();
                                if st.visible {
                                    st.render();
                                }
                                st.sync_timers();
                            }
                            TIMER_EQ_ID => {
                                if st.step_eq(0.036) {
                                    st.render();
                                }
                            }
                            TIMER_LYRIC_ID => {
                                let _ = KillTimer(st.hwnd, TIMER_LYRIC_ID);
                                if st.visible {
                                    st.render();
                                }
                            }
                            TIMER_MIXER_ID => {
                                if st.mixer_open() {
                                    island_mixer::refresh();
                                }
                                // Disarms itself once the list is gone.
                                st.sync_timers();
                            }
                            TIMER_CLOCK_ID => {
                                st.clock_timer_armed = false;
                                st.battery = get_battery_info();
                                st.update_retraction(false);
                                if st.visible {
                                    st.render();
                                }
                                st.sync_timers();
                            }
                            TIMER_DWELL_ID => {
                                st.dwell_timer_armed = false;
                                let _ = KillTimer(st.hwnd, TIMER_DWELL_ID);
                                if st.tracking_mouse {
                                    st.update_retraction(true);
                                    if st.visible {
                                        st.render();
                                    }
                                }
                                st.sync_timers();
                            }
                            _ => {}
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut tip = None;
            let start_drag_paths = ISLAND_STATE.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else {
                    return None;
                };
                let st = g.as_mut()?;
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
                let x = x_px as f32 * 96.0 / st.eff_dpi;
                let y = y_px as f32 * 96.0 / st.eff_dpi;
                if st.mixer.dragging() {
                    if st.mixer.drag_to(x) {
                        st.request_repaint();
                    }
                    return None;
                }
                if let Some((ox, oy, _)) = st.drag_out_origin {
                    if (x - ox).hypot(y - oy) >= 6.0 {
                        let paths = st.drag_out_origin.take().map(|t| t.2);
                        st.pressed_action = None;
                        st.scale_s.set_target(1.0);
                        return paths;
                    }
                }
                let p = st.live_pill_rect_dip();
                let in_wake_strip = !st.is_bottom()
                    && st.retract_s.value <= 0.15
                    && x >= p.left
                    && x <= p.right
                    && (0.0..=TOP_EDGE_ZONE_DIP + 2.0).contains(&y);
                if in_wake_strip {
                    st.update_retraction(true);
                    st.sync_timers();
                    return None;
                }
                let inside = x >= p.left && x <= p.right && y >= p.top && y <= p.bottom;
                let hov_changed = st.set_hovered(inside);
                let next_act = if inside { st.hit_test(x, y) } else { None };
                let act_changed = next_act != st.hover_action;
                st.hover_action = next_act;
                let glint_moved = st
                    .surface
                    .as_ref()
                    .is_some_and(|s| s.move_pointer(inside.then_some((x, y))));
                if hov_changed || act_changed || glint_moved {
                    st.request_repaint();
                }
                let expanded = matches!(st.view, IslandView::Expanded);
                tip = glyph_tip(
                    // While the tabs glide, the one under the pointer is about to move away.
                    next_act.filter(|_| expanded && st.tab_indicator_s.is_settled()),
                    &st.hit_rects,
                    st.active_tab,
                    glass_win_shell::detect_os_lang(&st.config.general.language),
                )
                .map(|(r, text)| {
                    let px = |dip: f32| (dip * st.eff_dpi / 96.0).round() as i32;
                    let at = POINT {
                        x: px((r.left + r.right) * 0.5),
                        y: px(r.bottom + 6.0),
                    };
                    (at, text, StandaloneState::live_theme(&st.config))
                });
                None
            });
            if let Some((mut at, text, theme)) = tip {
                if ClientToScreen(hwnd, &mut at).as_bool() {
                    show_tray_tooltip_themed(at.x, at.y, text, &theme);
                }
            } else {
                hide_tray_tooltip();
            }
            // Execute modal OLE DoDragDrop strictly OUTSIDE `ISLAND_STATE` RefCell borrow!
            if let Some(paths) = start_drag_paths {
                let _ = start_native_file_drag(&paths);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            hide_tray_tooltip();
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.tracking_mouse = false;
                        let glint_moved = st.surface.as_ref().is_some_and(|s| s.move_pointer(None));
                        if st.set_hovered(false) || glint_moved {
                            st.request_repaint();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            hide_tray_tooltip();
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut slider_pressed = false;
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let x = x_px as f32 * 96.0 / st.eff_dpi;
                        let y = y_px as f32 * 96.0 / st.eff_dpi;
                        let act = st.hit_test(x, y);
                        if let Some(NotchHitAction::Mixer(hit)) = act {
                            if st.mixer.press(hit, x) {
                                slider_pressed = true;
                                st.render();
                                return;
                            }
                        }
                        st.drag_out_origin = act
                            .and_then(|a| st.shelf_paths_at(a))
                            .map(|paths| (x, y, paths));
                        if act != st.pressed_action {
                            st.pressed_action = act;
                            st.scale_s.set_target(0.97);
                            if !st.animating {
                                st.render();
                            }
                        }
                    }
                }
            });
            // Outside the borrow: capture changes send messages back to this window.
            if slider_pressed {
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.mixer.release();
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            // The end of a slider drag is not a click on whatever lies under the pointer.
            let released = ISLAND_STATE.with(|c| {
                c.try_borrow_mut()
                    .ok()
                    .and_then(|mut g| g.as_mut().map(|st| st.mixer.release()))
                    .unwrap_or(false)
            });
            if released {
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            let outcome = ISLAND_STATE.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else {
                    return IslandHitOutcome::None;
                };
                let Some(st) = g.as_mut() else {
                    return IslandHitOutcome::None;
                };
                st.drag_out_origin = None;
                st.pressed_action = None;
                st.scale_s.set_target(1.0);
                let x = x_px as f32 * 96.0 / st.eff_dpi;
                let y = y_px as f32 * 96.0 / st.eff_dpi;
                let Some(act) = st.hit_test(x, y) else {
                    return IslandHitOutcome::None;
                };
                let out = st.execute_hit(act);
                if !st.animating {
                    st.render();
                }
                out
            });
            // Execute side effects strictly outside `ISLAND_STATE` RefCell borrow!
            match outcome {
                IslandHitOutcome::Action(act) => emit_action(act),
                IslandHitOutcome::NotificationClick(nid) => {
                    emit_action(StandaloneIslandAction::NotificationClick(nid));
                }
                IslandHitOutcome::ToggleMicMute => {
                    let _ = toggle_master_mic_mute_returning();
                    ISLAND_STATE.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                if st.visible && !st.animating {
                                    st.render();
                                }
                            }
                        }
                    });
                }
                IslandHitOutcome::CopyShelf(paths) => {
                    let _ = copy_files_to_clipboard_hdrop(&paths);
                }
                IslandHitOutcome::OpenTransfer => glass_win_shell::open_native_transfer(),
                IslandHitOutcome::None => {}
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.visible {
                            st.update_window_geometry();
                            st.render();
                            st.report_obstacle();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let pt = ISLAND_STATE.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|st| (st.win_x + x_px, st.win_y + y_px)))
            });
            if let Some((ax, ay)) = pt {
                open_context_menu(ax, ay);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
