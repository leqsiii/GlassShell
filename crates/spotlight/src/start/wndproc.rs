//! Window procedure.

use super::*;

pub(super) fn point_of(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 & 0xFFFF) as i16 as i32,
        ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    )
}

pub(super) unsafe extern "system" fn start_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        start_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub(super) unsafe fn start_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if glass_gfx::is_user_input(msg)
        && START.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
    match msg {
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            with_state(|st| {
                if st.surface.recover_from_device_loss(hwnd, "start") {
                    st.applied_pose = None;
                    st.icons.clear();
                    st.request_icons();
                    st.refresh();
                }
            });
        }
        WM_APP_SPOT_ICON_READY => {
            with_state(|st| {
                st.drain_icons();
                st.refresh();
            });
        }
        WM_APP_START_DATA => {
            with_state(|st| {
                st.drain_inbox();
                st.refresh();
            });
        }
        WM_APP_START_APPS => {
            let (rev, apps) = get_cached_installed_apps_with_rev();
            with_state(|st| {
                if rev != st.apps_rev || apps.len() != st.apps.len() {
                    st.apps_rev = rev;
                    st.apps = apps;
                    st.rebuild();
                    st.refresh();
                }
            });
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(wparam.0 as u32).filter(|c| !c.is_control()) {
                with_state(|st| {
                    if let Some(rn) = st.rename_page.as_mut() {
                        insert_char_at(
                            &mut rn.buffer,
                            &mut rn.cursor,
                            c,
                            MAX_START_MENU_PAGE_NAME_CHARS,
                        );
                        st.refresh();
                        return;
                    }
                    if let Some(rn) = st.rename_group.as_mut() {
                        insert_char_at(
                            &mut rn.buffer,
                            &mut rn.cursor,
                            c,
                            MAX_START_MENU_GROUP_NAME_CHARS,
                        );
                        st.refresh();
                        return;
                    }
                    if insert_char_at(&mut st.query, &mut st.query_cursor, c, 128) {
                        st.search_focused = true;
                        st.query_changed();
                        st.refresh();
                    }
                });
            }
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_APPS.0 => {
            let at = with_state(|st| {
                st.focus_visible = true;
                let r = st.mirror(st.entry_rect(st.selected)?);
                let k = st.dpi / 96.0;
                Some((
                    st.selected,
                    ((r.left + r.right) * 0.5 * k) as i32,
                    ((r.top + r.bottom) * 0.5 * k) as i32,
                ))
            })
            .flatten();
            if let Some((index, x, y)) = at {
                context_menu(hwnd, index, x, y);
            }
        }
        // The panel was placed for the old layout of the screens.
        WM_DISPLAYCHANGE => {
            with_state(|st| {
                st.request_close();
                st.refresh();
            });
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            with_state(|st| {
                if st.rename_page.is_some() {
                    if let Some(rn) = st.rename_page.as_mut() {
                        match vk {
                            v if v == VK_RETURN.0 => {}
                            v if v == VK_ESCAPE.0 => {}
                            v if v == VK_BACK.0 => {
                                backspace_at(&mut rn.buffer, &mut rn.cursor);
                            }
                            v if v == VK_DELETE.0 => {
                                delete_at(&mut rn.buffer, &mut rn.cursor);
                            }
                            v if v == VK_LEFT.0 => cursor_left(&mut rn.cursor),
                            v if v == VK_RIGHT.0 => cursor_right(&rn.buffer, &mut rn.cursor),
                            v if v == VK_HOME.0 => cursor_home(&mut rn.cursor),
                            v if v == VK_END.0 => cursor_end(&rn.buffer, &mut rn.cursor),
                            _ => {}
                        }
                    }
                    match vk {
                        v if v == VK_RETURN.0 => st.commit_page_rename(),
                        v if v == VK_ESCAPE.0 => st.rename_page = None,
                        _ => {}
                    }
                    st.refresh();
                    return;
                }
                if st.rename_group.is_some() {
                    if let Some(rn) = st.rename_group.as_mut() {
                        match vk {
                            v if v == VK_RETURN.0 => {}
                            v if v == VK_ESCAPE.0 => {}
                            v if v == VK_BACK.0 => {
                                backspace_at(&mut rn.buffer, &mut rn.cursor);
                            }
                            v if v == VK_DELETE.0 => {
                                delete_at(&mut rn.buffer, &mut rn.cursor);
                            }
                            v if v == VK_LEFT.0 => cursor_left(&mut rn.cursor),
                            v if v == VK_RIGHT.0 => cursor_right(&rn.buffer, &mut rn.cursor),
                            v if v == VK_HOME.0 => cursor_home(&mut rn.cursor),
                            v if v == VK_END.0 => cursor_end(&rn.buffer, &mut rn.cursor),
                            _ => {}
                        }
                    }
                    match vk {
                        v if v == VK_RETURN.0 => st.commit_rename(),
                        v if v == VK_ESCAPE.0 => st.rename_group = None,
                        _ => {}
                    }
                    st.refresh();
                    return;
                }
                let moves_focus = [
                    VK_TAB.0,
                    VK_ESCAPE.0,
                    VK_UP.0,
                    VK_DOWN.0,
                    VK_LEFT.0,
                    VK_RIGHT.0,
                ];
                if moves_focus.contains(&vk) {
                    st.by_pointer = false;
                }
                if vk == VK_TAB.0 {
                    st.search_focused = false;
                    st.side_focus = match st.side_focus {
                        Some(_) => None,
                        None => Some(0),
                    };
                } else if let Some(focus) = st
                    .side_focus
                    .filter(|_| [VK_UP.0, VK_DOWN.0, VK_RETURN.0, VK_ESCAPE.0].contains(&vk))
                {
                    let last = st.links().len() - 1;
                    match vk {
                        v if v == VK_UP.0 => st.side_focus = Some(focus.saturating_sub(1)),
                        v if v == VK_DOWN.0 => st.side_focus = Some((focus + 1).min(last)),
                        v if v == VK_RETURN.0 => st.activate_link(focus),
                        _ => st.side_focus = None,
                    }
                } else if vk == VK_ESCAPE.0 {
                    if !st.query.is_empty() {
                        st.query.clear();
                        st.query_cursor = 0;
                        st.query_changed();
                    } else if st.view == View::AllApps {
                        st.set_view(View::Home);
                        st.rebuild();
                    } else {
                        st.request_close();
                    }
                } else if vk == VK_BACK.0 {
                    if (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 {
                        st.query.clear();
                        st.query_cursor = 0;
                    } else {
                        backspace_at(&mut st.query, &mut st.query_cursor);
                    }
                    st.search_focused = true;
                    st.query_changed();
                } else if vk == VK_DELETE.0 {
                    if delete_at(&mut st.query, &mut st.query_cursor) {
                        st.search_focused = true;
                        st.query_changed();
                    }
                } else if !st.query.is_empty()
                    && [VK_LEFT.0, VK_RIGHT.0, VK_HOME.0, VK_END.0].contains(&vk)
                {
                    match vk {
                        v if v == VK_LEFT.0 => cursor_left(&mut st.query_cursor),
                        v if v == VK_RIGHT.0 => cursor_right(&st.query, &mut st.query_cursor),
                        v if v == VK_HOME.0 => cursor_home(&mut st.query_cursor),
                        _ => cursor_end(&st.query, &mut st.query_cursor),
                    }
                    clamp_cursor(&st.query, &mut st.query_cursor);
                } else if [VK_UP.0, VK_DOWN.0, VK_LEFT.0, VK_RIGHT.0].contains(&vk) {
                    st.move_selection(vk);
                } else if vk == VK_RETURN.0 && lparam.0 & (1 << 30) == 0 {
                    let down = |key: u16| (GetKeyState(key as i32) as u16 & 0x8000) != 0;
                    let admin = down(VK_CONTROL.0)
                        && down(VK_SHIFT.0)
                        && matches!(st.entries.get(st.selected), Some((_, Entry::App(_))));
                    st.activate(
                        st.selected,
                        if admin { Action::Admin } else { Action::Open },
                    );
                }
                st.pill_at_once = true;
                st.refresh();
            });
        }
        WM_MOUSEMOVE => {
            let (x_px, y_px) = point_of(lparam);
            let out = with_state(|st| {
                let (x, y) = (x_px as f32 * 96.0 / st.dpi, y_px as f32 * 96.0 / st.dpi);
                let out = st.take_drag_out(x, y);
                if out.is_some() {
                    // Now: the frame loop stands still during the drag.
                    st.render();
                }
                out
            })
            .flatten();
            if let Some(path) = out {
                // Outside the borrow: the drag runs its own message loop.
                let _ = ReleaseCapture();
                if let Err(e) = glass_gfx::run_os_modal(|| start_app_drag(hwnd, &path)) {
                    log_msg(
                        LogLevel::Warn,
                        "start",
                        &format!("An app was not dragged out: {e}"),
                    );
                }
                return LRESULT(0);
            }
            with_state(|st| {
                if !st.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = unsafe { TrackMouseEvent(&mut tme) };
                    st.tracking_mouse = true;
                }
                if st.resize_drag.is_some() {
                    st.kick();
                    return;
                }
                let x = x_px as f32 * 96.0 / st.dpi;
                let y = y_px as f32 * 96.0 / st.dpi;
                let was_tab_zone = st
                    .pointer
                    .is_some_and(|(px, py)| st.pointer_in_tab_rows(px, py));
                st.pointer = Some((x, y));
                if st.pointer_in_tab_rows(x, y) != was_tab_zone {
                    st.refresh();
                }
                if st.scrollbar_drag.is_some() {
                    st.scrollbar_drag_to(y);
                    st.hover = Some(Target::Scrollbar);
                    st.refresh();
                    return;
                }
                if st.drag.is_some() {
                    st.drag_update(x, y);
                    st.refresh();
                    return;
                }
                let cursor = resize_edge_at(st.width, st.height, x, y, st.size_locked)
                    .map(edge_cursor)
                    .unwrap_or(IDC_ARROW);
                unsafe {
                    if let Ok(cur) = LoadCursorW(None, cursor) {
                        let _ = SetCursor(cur);
                    }
                }
                let target = st.target_at(x_px, y_px);
                if target != st.hover {
                    st.hover = target;
                    st.by_pointer = true;
                    // In the results the selection moves by click or arrows only, so the action
                    // pane doesn't change under a passing pointer.
                    match target {
                        Some(Target::Entry(i)) if st.view != View::Search => {
                            st.selected = i;
                            st.side_focus = None;
                            st.focus_visible = true;
                        }
                        Some(Target::Link(i)) => st.side_focus = Some(i),
                        _ => {
                            st.side_focus = None;
                            st.focus_visible = false;
                        }
                    }
                    st.refresh_highlight();
                }
            });
        }
        WM_MOUSEWHEEL => {
            let notches = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            with_state(|st| {
                let mut over_pager = false;
                if st.pager_visible() {
                    let mut pt = POINT::default();
                    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                        let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
                        let y = pt.y as f32 * 96.0 / st.dpi;
                        over_pager = y >= st.footer_top() - PAGER_BAND && y <= st.footer_top();
                    }
                }
                if over_pager {
                    st.switch_page(if notches > 0.0 { -1 } else { 1 });
                } else {
                    let step = if st.view == View::Home {
                        RECENT_ROW_H * 1.5
                    } else {
                        ROW_H * 2.0
                    };
                    st.scroll_by(-notches * step);
                }
                st.refresh();
            });
        }
        WM_LBUTTONDOWN => {
            let (x_px, y_px) = point_of(lparam);
            with_state(|st| {
                let x = x_px as f32 * 96.0 / st.dpi;
                let y = y_px as f32 * 96.0 / st.dpi;
                let target = st.target_at(x_px, y_px);
                st.search_focused = click_keeps_search_focus(target);
                let renaming_tab_index = st.renaming_tab_index();
                let renaming_tab = renaming_tab_index.map(Target::Tab);
                if st.rename_group.is_some() && target != renaming_tab {
                    st.commit_rename();
                }
                if st.rename_page.is_some() && target != Some(Target::PageTitle) {
                    st.commit_page_rename();
                }
                if target == Some(Target::SearchField) {
                    st.side_focus = None;
                    st.set_query_cursor_from_x(x);
                    st.refresh();
                    return;
                }
                if target == Some(Target::PageTitle) && st.rename_page.is_some() {
                    st.set_page_title_cursor_from_x(x);
                    st.refresh();
                    return;
                }
                if let Some(index) = renaming_tab_index {
                    if target == Some(Target::Tab(index)) && st.rename_group.is_some() {
                        st.set_tab_cursor_from_x(index, x);
                        st.refresh();
                        return;
                    }
                }
                if st.view == View::Home {
                    if let Some(edge) = resize_edge_at(st.width, st.height, x, y, st.size_locked) {
                        if st.begin_resize(hwnd, edge) {
                            return;
                        }
                    }
                }
                if st.target_at(x_px, y_px) == Some(Target::Scrollbar) && st.begin_scrollbar_drag(y)
                {
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                    st.hover = Some(Target::Scrollbar);
                    st.kick();
                    st.refresh();
                    return;
                }
                st.pressed = target;
                st.press.set_target(st.tokens.motion.press_scale);
                if st.view == View::Home {
                    let start_drag = match target {
                        Some(Target::Entry(i)) => match st.entries.get(i).cloned() {
                            Some((Section::Pinned, Entry::App(a))) => {
                                Some(DragState::App(DragApp {
                                    launch_path: a.launch_path,
                                    name: a.name,
                                    source: AppSource::Pinned,
                                    source_page: st.prefs.active_page().id.clone(),
                                    source_group: None,
                                    start_x: x,
                                    start_y: y,
                                    x,
                                    y,
                                    active: false,
                                    drop_slot: None,
                                    page_hover: None,
                                }))
                            }
                            _ => None,
                        },
                        Some(Target::TabApp(g, ai)) => {
                            let source_page = st.prefs.active_page().id.clone();
                            let source_group =
                                st.prefs.active_page().groups.get(g).map(|gr| gr.id.clone());
                            st.prefs
                                .active_page()
                                .groups
                                .get(g)
                                .and_then(|gr| gr.apps.get(ai))
                                .cloned()
                                .map(|a| {
                                    DragState::App(DragApp {
                                        launch_path: a.launch_path,
                                        name: a.name,
                                        source: AppSource::Tab(g, ai),
                                        source_page,
                                        source_group,
                                        start_x: x,
                                        start_y: y,
                                        x,
                                        y,
                                        active: false,
                                        drop_slot: None,
                                        page_hover: None,
                                    })
                                })
                        }
                        Some(Target::TabBlockGrip) => Some(DragState::TabBlock(DragBlock {
                            grab_offset: (y + st.scroll) - st.widget_strip_top(),
                            start_y: y,
                            y,
                            active: false,
                            slot: st.effective_widget_slot(),
                        })),
                        Some(Target::Tab(idx)) => {
                            let page = st.prefs.active_page();
                            let group = page.groups.get(idx).cloned();
                            let name = group
                                .as_ref()
                                .map(|g| st.group_name(idx, &g.name))
                                .unwrap_or_default();
                            group.map(|g| {
                                DragState::Tab(DragTab {
                                    group_id: g.id,
                                    name,
                                    start_x: x,
                                    start_y: y,
                                    x,
                                    y,
                                    active: false,
                                    insert_slot: idx,
                                })
                            })
                        }
                        _ => None,
                    };
                    if let Some(drag) = start_drag {
                        st.drag = Some(drag);
                        unsafe {
                            let _ = SetCapture(hwnd);
                        }
                    }
                }
                if let (None, Some(Target::Entry(i))) = (&st.drag, target) {
                    if let Some((_, Entry::App(a))) = st.entries.get(i) {
                        st.drag_out = Some((a.launch_path.clone(), x, y));
                    }
                }
                st.refresh();
            });
        }
        WM_LBUTTONUP => {
            let (x_px, y_px) = point_of(lparam);
            let power = with_state(|st| {
                let moved = st.drag_out.take().is_some_and(|(_, x0, y0)| {
                    let (x, y) = (x_px as f32 * 96.0 / st.dpi, y_px as f32 * 96.0 / st.dpi);
                    (x - x0).hypot(y - y0) >= DRAG_THRESHOLD
                });
                if moved {
                    // A flick too short for a drag is not a click on what lies under it now.
                    st.press.set_target(1.0);
                    st.refresh();
                    return false;
                }
                if st.resize_drag.is_some() {
                    st.finish_resize();
                    st.refresh();
                    return false;
                }
                if st.scrollbar_drag.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    st.refresh();
                    return false;
                }
                let x = x_px as f32 * 96.0 / st.dpi;
                let y = y_px as f32 * 96.0 / st.dpi;
                if let Some(drag) = st.drag.take() {
                    let active = match &drag {
                        DragState::App(d) => d.active,
                        DragState::Tab(t) => t.active,
                        DragState::TabBlock(b) => b.active,
                    };
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    if active {
                        st.finish_drag_drop(drag, x, y);
                        st.refresh();
                        return false;
                    }
                }
                st.press.set_target(1.0);
                let target = st.target_at(x_px, y_px);
                if target != Some(Target::PageTitle) {
                    st.last_title_click = None;
                }
                match target {
                    Some(Target::Scrollbar) => {}
                    Some(Target::Entry(i)) => {
                        st.selected = i;
                        st.activate(i, Action::Open);
                    }
                    Some(Target::Button(action)) => st.activate(st.selected, action),
                    Some(Target::Clear) => {
                        st.query.clear();
                        st.query_cursor = 0;
                        st.query_changed();
                    }
                    Some(Target::SearchField) => {}
                    Some(Target::ViewToggle) => {
                        st.set_view(if st.view == View::AllApps {
                            View::Home
                        } else {
                            View::AllApps
                        });
                        st.rebuild();
                    }
                    Some(Target::Link(i)) => st.activate_link(i),
                    Some(Target::Account) => st.activate_account(),
                    Some(Target::Power) => return true,
                    Some(Target::Tab(i)) => st.select_tab(i),
                    Some(Target::TabAdd) => st.add_tab_group(),
                    Some(Target::TabApp(g, a)) => st.activate_tab_app(g, a),
                    Some(Target::PagePrev) => st.switch_page(-1),
                    Some(Target::PageNext) => st.switch_page(1),
                    Some(Target::PageDot(i)) => {
                        let cur = st.prefs.active_page_index();
                        let dir = if i > cur {
                            1
                        } else if i < cur {
                            -1
                        } else {
                            0
                        };
                        st.set_page_index(i, dir);
                    }
                    Some(Target::PageTitle) if st.rename_page.is_none() => {
                        let now = Instant::now();
                        let double = st
                            .last_title_click
                            .is_some_and(|t| now.duration_since(t).as_millis() <= 450);
                        st.last_title_click = if double { None } else { Some(now) };
                        if double {
                            st.begin_rename_page();
                        }
                    }
                    _ => {}
                }
                st.refresh();
                false
            });
            if power == Some(true) {
                power_menu(hwnd, x_px, y_px);
            }
        }
        WM_CAPTURECHANGED => {
            with_state(|st| {
                st.drag = None;
                st.resize_drag = None;
                st.scrollbar_drag = None;
            });
        }
        WM_RBUTTONUP => {
            let (x_px, y_px) = point_of(lparam);
            let hit = with_state(|st| {
                st.commit_rename();
                st.commit_page_rename();
                let target = st.target_at(x_px, y_px);
                if let Some(Target::Entry(i)) = target {
                    st.selected = i;
                    st.focus_visible = true;
                    st.refresh();
                }
                (target, st.view == View::Home, st.pinned_menu_at(x_px, y_px))
            });
            let Some((target, is_home, over_pinned)) = hit else {
                return LRESULT(0);
            };
            match target {
                Some(Target::Entry(i)) => context_menu(hwnd, i, x_px, y_px),
                Some(Target::Link(i)) => link_menu(hwnd, i, x_px, y_px),
                Some(Target::Power) => power_menu(hwnd, x_px, y_px),
                Some(Target::Tab(i)) => tab_menu(hwnd, x_px, y_px, i),
                Some(Target::TabApp(g, ai)) => tab_app_menu(hwnd, x_px, y_px, g, ai),
                None if is_home && over_pinned => home_menu(hwnd, x_px, y_px),
                _ => {}
            }
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            with_state(|st| {
                if state != WA_INACTIVE {
                    st.activated = true;
                } else if st.activated && !IN_POPUP.get() && st.opened_at.elapsed().as_millis() > 50
                {
                    st.request_close();
                }
            });
        }
        WM_MOUSELEAVE => {
            with_state(|st| {
                st.tracking_mouse = false;
                st.pointer = None;
                if st.hover == Some(Target::Scrollbar) {
                    st.hover = None;
                }
                st.refresh();
            });
        }
        // The panel is transient: reopening at the new scale is cheaper than relaying out.
        WM_DPICHANGED => {
            with_state(|st| st.request_close());
        }
        WM_CLOSE => {
            with_state(|st| st.request_close());
        }
        WM_DESTROY => {
            with_state(|st| st.closed = true);
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    LRESULT(0)
}
