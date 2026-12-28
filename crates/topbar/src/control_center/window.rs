//! Window procedure and opening of the panel.

use super::*;

pub(super) unsafe extern "system" fn cc_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        cc_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub(super) unsafe fn cc_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if glass_gfx::is_user_input(msg)
        && CC_STATE.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
    match msg {
        windows::Win32::UI::WindowsAndMessaging::WM_MOUSEACTIVATE
            if glass_gfx::is_quiet_popup(hwnd) =>
        {
            LRESULT(windows::Win32::UI::WindowsAndMessaging::MA_NOACTIVATE as isize)
        }
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            CC_STATE.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "control_center") {
                            st.rebuild_custom_app_icons();
                            st.rebuild_media_bitmaps();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_NIGHT_LIGHT_ID => {
            CC_STATE.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.sync_night_light();
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_CC_ASYNC_READY => {
            let fresh = CC_PENDING_SNAP.lock().ok().and_then(|mut g| g.take());
            if let Some(snap) = fresh {
                if let Ok(mut g) = CC_CACHED_SNAP.lock() {
                    let mut cached = snap.clone();
                    for m in &mut cached.media_sessions {
                        m.thumbnail = None;
                    }
                    *g = Some(cached);
                }
                let es_outcome = CC_PENDING_ES_OUTCOME.lock().ok().and_then(|mut g| g.take());
                let mut toast_args: Option<(String, SemanticBadgeTone, ThemeConfig, bool)> = None;
                CC_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if let Some(out) = es_outcome {
                                let key_and_tone = match out {
                                    EnergySaverToggleOutcome::Enabled => {
                                        st.snap.energy_saver = true;
                                        Some(("es.enabled", SemanticBadgeTone::Success))
                                    }
                                    EnergySaverToggleOutcome::Disabled => {
                                        st.snap.energy_saver = false;
                                        Some(("es.disabled", SemanticBadgeTone::Amber))
                                    }
                                    EnergySaverToggleOutcome::AcOnlyUnsupported => {
                                        Some(("es.ac_unsupported", SemanticBadgeTone::Amber))
                                    }
                                    EnergySaverToggleOutcome::Failed => None,
                                };
                                if let Some((k, tone)) = key_and_tone {
                                    toast_args = Some((
                                        st.lang.t(k).to_string(),
                                        tone,
                                        st.theme_cfg.clone(),
                                        st.lang.is_rtl(),
                                    ));
                                }
                            }
                            let keep_nl = st.wrote_night_light_recently();
                            let prev_nl_en = st.snap.night_light_enabled;
                            let prev_nl_s = st.snap.night_light_strength;
                            let prev_nl_k = st.snap.night_light_kelvin;
                            let prev_b_state = st.snap.brightness_state;
                            let keep_b = st.drag_target == CcDragTarget::Brightness;
                            let prev_media_src = st
                                .snap
                                .media_sessions
                                .get(st.media_idx)
                                .map(|s| s.info.source_app.clone());
                            st.snap = snap;
                            if let Some(src) = prev_media_src {
                                if let Some(idx) = st
                                    .snap
                                    .media_sessions
                                    .iter()
                                    .position(|s| s.info.source_app == src)
                                {
                                    st.media_idx = idx;
                                }
                            }
                            if keep_nl {
                                st.snap.night_light_enabled = prev_nl_en;
                                st.snap.night_light_strength = prev_nl_s;
                                st.snap.night_light_kelvin = prev_nl_k;
                            }
                            if keep_b {
                                st.snap.brightness_state = prev_b_state;
                            }
                            if let Some(EnergySaverToggleOutcome::Enabled) = es_outcome {
                                st.snap.energy_saver = true;
                            } else if let Some(EnergySaverToggleOutcome::Disabled) = es_outcome {
                                st.snap.energy_saver = false;
                            }
                            st.rebuild_media_bitmaps();
                            st.sync_layout_size();
                            st.mark_animating();
                            st.render();
                        }
                    }
                });
                if let Some((msg, tone, theme, rtl)) = toast_args {
                    let _ = emit_system_status_with_tone(
                        StatusNoticePayload {
                            kind: StatusEventKind::Power,
                            title: &msg,
                            subtitle: "",
                            dwell_ms: 2_400,
                            theme: &theme,
                            rtl,
                            suppressed: is_focus_dnd_active(),
                        },
                        Some(tone),
                    );
                }
            }
            LRESULT(0)
        }
        WM_APP_CC_BRIGHTNESS_READY => {
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.drag_target != CcDragTarget::Brightness {
                            st.snap.brightness_state = get_ddc_brightness_state();
                            st.mark_animating();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let _ = SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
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
                        st.cursor_dip = (x, y);
                        match st.drag_target {
                            CcDragTarget::Brightness => st.set_brightness_from_x(x),
                            CcDragTarget::Volume => st.set_volume_from_x(x),
                            CcDragTarget::NightLightStrength => {
                                st.set_night_light_strength_from_x(x, false)
                            }
                            CcDragTarget::CustomizeTile(drag_idx) => {
                                let layout = st.compute_layout();
                                let mut target_idx = None;
                                for row in &layout.customize_rows {
                                    if let CcCustomizeRowKind::Tile { idx, .. } = row.kind {
                                        if y >= row.row_rect.top && y <= row.row_rect.bottom {
                                            target_idx = Some(idx);
                                            break;
                                        }
                                    }
                                }
                                if let Some(t_idx) = target_idx {
                                    if t_idx != drag_idx {
                                        let order = st.cc_cfg.normalized_tile_order();
                                        if let Some(id) = order.get(drag_idx).cloned() {
                                            let delta = t_idx as isize - drag_idx as isize;
                                            let step = if delta > 0 { 1 } else { -1 };
                                            for _ in 0..delta.unsigned_abs() {
                                                st.cc_cfg.move_tile(&id, step);
                                            }
                                            st.drag_target = CcDragTarget::CustomizeTile(t_idx);
                                            st.render();
                                        }
                                    }
                                }
                            }
                            CcDragTarget::None => {
                                let next = st.hit_test(x, y);
                                let glint = st.surface.move_pointer(Some((x, y)));
                                if next != st.hovered_target || glint || st.kb_mode {
                                    st.hovered_target = next;
                                    st.kb_mode = false;
                                    st.render();
                                }
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        let glint = st.surface.move_pointer(None);
                        if st.hovered_target.is_some() || st.pressed_target.is_some() || glint {
                            st.hovered_target = None;
                            st.pressed_target = None;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                CC_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dpi = new_dpi;
                            st.x_px = r.left;
                            st.target_y_px = r.top;
                            st.w_px = (st.width * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (st.height * new_dpi / 96.0).round().max(1.0) as i32;
                            st.last_pos_y_px = r.top;
                            st.last_pos_h_px = st.h_px;
                            st.sync_window_and_backdrop(
                                st.target_y_px,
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
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        match st.hit_test(x, y) {
                            Some(CcHitTarget::BrightSlider)
                                if matches!(
                                    st.snap.brightness_state,
                                    BrightnessState::Supported(_)
                                ) =>
                            {
                                st.drag_target = CcDragTarget::Brightness;
                                let _ = SetCapture(hwnd);
                                st.set_brightness_from_x(x);
                            }
                            Some(CcHitTarget::VolumeSlider) => {
                                st.drag_target = CcDragTarget::Volume;
                                let _ = SetCapture(hwnd);
                                st.set_volume_from_x(x);
                            }
                            Some(CcHitTarget::NlStrengthSlider) => {
                                st.drag_target = CcDragTarget::NightLightStrength;
                                let _ = SetCapture(hwnd);
                                st.set_night_light_strength_from_x(x, false);
                            }
                            Some(CcHitTarget::CustomizeGrip(idx)) => {
                                st.drag_target = CcDragTarget::CustomizeTile(idx);
                                let _ = SetCapture(hwnd);
                                st.render();
                            }
                            other => {
                                st.pressed_target = other;
                                if other.is_some() {
                                    let _ = SetCapture(hwnd);
                                }
                                st.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut need_pick_app = false;
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let prev_pressed = st.pressed_target.take();
                        if st.drag_target != CcDragTarget::None {
                            let was_nl = st.drag_target == CcDragTarget::NightLightStrength;
                            st.drag_target = CcDragTarget::None;
                            let _ = ReleaseCapture();
                            if was_nl {
                                let x = x_px as f32 * 96.0 / st.dpi;
                                st.set_night_light_strength_from_x(x, true);
                            }
                        } else {
                            if prev_pressed.is_some() {
                                let _ = ReleaseCapture();
                            }
                            let x = x_px as f32 * 96.0 / st.dpi;
                            let y = y_px as f32 * 96.0 / st.dpi;
                            let hit_now = st.hit_test(x, y);
                            st.hovered_target = hit_now;
                            if prev_pressed.is_some() && hit_now == prev_pressed {
                                st.handle_click(x, y, false);
                                if st.pending_pick_app {
                                    st.pending_pick_app = false;
                                    need_pick_app = true;
                                }
                            }
                            if prev_pressed.is_some() && !st.closing {
                                st.render();
                            }
                        }
                    }
                }
            });
            if need_pick_app {
                run_pick_custom_app_dialog(hwnd);
            }
            drain_pending_theme_live();
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        st.handle_click(x, y, true);
                    }
                }
            });
            drain_pending_theme_live();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let raw_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let items = glass_gfx::wheel_notches(hwnd.0 as isize, raw_delta);
            let level = glass_gfx::wheel_slider_notches(hwnd.0 as isize, raw_delta);
            if items == 0 && level == 0 {
                return LRESULT(0);
            }
            let pt_x = (lparam.0 & 0xFFFF) as i16 as i32;
            let pt_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = windows::Win32::Foundation::POINT { x: pt_x, y: pt_y };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = pt.x as f32 * 96.0 / st.dpi;
                        let y = pt.y as f32 * 96.0 / st.dpi;
                        let layout = st.compute_layout();
                        let dir = level as f32;
                        if st.view == CcView::Customize
                            && y >= layout.panel_top
                            && y <= layout.footer_divider_y
                        {
                            if items == 0 {
                                return;
                            }
                            let max_scroll = layout
                                .customize_total_items
                                .saturating_sub(layout.customize_visible_items);
                            let next = if items > 0 {
                                st.customize_scroll.saturating_sub(1)
                            } else {
                                (st.customize_scroll + 1).min(max_scroll)
                            };
                            if next != st.customize_scroll {
                                st.customize_scroll = next;
                                st.render();
                            }
                            return;
                        }
                        if st.view == CcView::NightLight {
                            if let Some(&(_, nl_r)) = layout
                                .subpage_rows
                                .iter()
                                .find(|(t, _)| *t == CcHitTarget::NlStrengthSlider)
                            {
                                if rect_contains(nl_r, x, y) {
                                    if level == 0 {
                                        return;
                                    }
                                    let next =
                                        (st.snap.night_light_strength + dir * 0.05).clamp(0.0, 1.0);
                                    st.apply_night_light_strength(next, true);
                                    return;
                                }
                            }
                        }
                        if layout.sliders_visible && rect_contains(layout.bright_slider_rect, x, y)
                        {
                            if level == 0 {
                                return;
                            }
                            if let BrightnessState::Supported(v) = st.snap.brightness_state {
                                let next = (v + dir * 0.05).clamp(0.0, 1.0);
                                if crossed_slider_detent(v, next) {
                                    trigger_haptic(HapticCue::SliderDetent);
                                }
                                st.snap.brightness_state = BrightnessState::Supported(next);
                                set_ddc_brightness(next);
                                st.mark_animating();
                                st.render();
                            }
                        } else if layout.sliders_visible
                            && rect_contains(layout.vol_slider_rect, x, y)
                        {
                            if level == 0 {
                                return;
                            }
                            let prev = st.snap.volume;
                            let next = (prev + dir * 0.04).clamp(0.0, 1.0);
                            if crossed_slider_detent(prev, next) {
                                trigger_haptic(HapticCue::SliderDetent);
                            }
                            st.snap.volume = next;
                            if next > 0.005 && st.snap.muted {
                                st.snap.muted = false;
                                toggle_master_mute();
                            }
                            set_master_volume(next);
                            st.mark_animating();
                            st.render();
                        } else if let Some(ga) = layout.grid_area {
                            if rect_contains(ga, x, y) && st.view == CcView::Main {
                                if items == 0 {
                                    return;
                                }
                                let p_count = page_count_for_hw(&st.cc_cfg, st.hw_flags());
                                if p_count > 1 && glass_gfx::wheel_page_ready() {
                                    let next_p = if items > 0 {
                                        st.page.saturating_sub(1)
                                    } else {
                                        (st.page + 1).min(p_count - 1)
                                    };
                                    if st.page != next_p {
                                        st.page = next_p;
                                        st.page_spring.config = glass_gfx::morph_spring(true);
                                        st.page_spring.set_target(next_p as f32);
                                        st.mark_animating();
                                        st.render();
                                    }
                                }
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.drag_target = CcDragTarget::None;
                        st.pressed_target = None;
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let shift_held = glass_gfx::is_key_down(VK_SHIFT.0);
            let mut need_pick_app = false;
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if vk == VK_ESCAPE.0 || (vk == VK_BACK.0 && st.view != CcView::Main) {
                            let (next_view, should_close) = handle_escape_step(st.view);
                            if next_view != st.view {
                                st.view = next_view;
                                st.hovered_target = None;
                                st.view_spring.config = glass_gfx::morph_spring(false);
                                st.view_spring.set_target(0.0);
                                st.sync_layout_size();
                                st.mark_animating();
                                st.render();
                            } else if should_close && vk == VK_ESCAPE.0 {
                                st.request_close();
                            }
                        } else if vk == VK_DOWN.0
                            || vk == VK_RIGHT.0
                            || (vk == VK_TAB.0 && !shift_held)
                        {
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
                        } else if vk == VK_UP.0 || vk == VK_LEFT.0 || (vk == VK_TAB.0 && shift_held)
                        {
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
                        } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                            let rects = st.focusable_rects();
                            if let Some(idx) = st.kb_focus_idx {
                                if let Some(&(_, fr)) = rects.get(idx) {
                                    st.kb_mode = true;
                                    st.handle_click(
                                        (fr.left + fr.right) * 0.5,
                                        (fr.top + fr.bottom) * 0.5,
                                        false,
                                    );
                                    if st.pending_pick_app {
                                        st.pending_pick_app = false;
                                        need_pick_app = true;
                                    }
                                }
                            }
                        }
                    }
                }
            });
            if need_pick_app {
                run_pick_custom_app_dialog(hwnd);
            }
            drain_pending_theme_live();
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            CC_STATE.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if state != WA_INACTIVE {
                            st.activated = true;
                        } else if !st.in_file_dialog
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
            CC_STATE.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.drag_target = CcDragTarget::None;
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Shows the flagship Windows 11-inspired glass Control Center below the TopBar with live
/// SMTC media controls, split Wi-Fi/Bluetooth tiles, Studio effects, Airplane mode, inline
/// Accessibility subview, Energy saver, Brightness/Volume sliders + Mixer shortcut, Battery & Settings.
pub fn show_control_center(
    anchor_right_px: i32,
    bar_bottom_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> ControlCenterOutcome {
    show_control_center_ex(anchor_right_px, bar_bottom_px, 0, lang, theme)
}

/// Shows the Control Center anchored below the TopBar starting on `initial_page` (0 or 1),
/// returning the chosen action, final page index, and whether Keep Awake was toggled.
pub fn show_control_center_ex(
    anchor_right_px: i32,
    bar_bottom_px: i32,
    initial_page: usize,
    lang: UiLang,
    theme: &ThemeConfig,
) -> ControlCenterOutcome {
    show_control_center_live(
        anchor_right_px,
        bar_bottom_px,
        initial_page,
        lang,
        theme,
        None,
    )
}

pub(super) fn run_pick_custom_app_dialog(hwnd: HWND) {
    let title = CC_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|st| st.lang))
            .unwrap_or(UiLang::En)
            .t("cc.add_app_exe")
            .trim_end_matches(['.', '…'])
            .to_string()
    });
    let picked = pick_executable_path(hwnd, &title);
    CC_STATE.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.in_file_dialog = false;
                if let Some(path) = picked {
                    let name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("App")
                        .to_string();
                    let path_str = path.to_string_lossy().to_string();
                    if st.cc_cfg.add_custom_app(name, path_str, String::new()) {
                        st.rebuild_custom_app_icons();
                        st.sync_layout_size();
                        st.mark_animating();
                    }
                }
                st.render();
            }
        }
    });
    force_foreground_window(hwnd);
}

/// Shows the Control Center anchored below the TopBar with an optional live theme-change callback
/// so toggling Dark/Light Mode animates smoothly in place without closing the Control Center panel.
pub fn show_control_center_live(
    anchor_right_px: i32,
    bar_bottom_px: i32,
    initial_page: usize,
    lang: UiLang,
    theme: &ThemeConfig,
    on_theme_live: Option<Box<dyn FnMut(bool)>>,
) -> ControlCenterOutcome {
    show_control_center_with_config(
        anchor_right_px,
        bar_bottom_px,
        initial_page,
        lang,
        theme,
        &ControlCenterConfig::default(),
        on_theme_live,
    )
}

/// Shows the customizable Control Center with persisted tile order/visibility and custom `.exe` app tiles.
pub fn show_control_center_with_config(
    anchor_right_px: i32,
    bar_bottom_px: i32,
    initial_page: usize,
    lang: UiLang,
    theme: &ThemeConfig,
    cc_cfg: &ControlCenterConfig,
    on_theme_live: Option<Box<dyn FnMut(bool)>>,
) -> ControlCenterOutcome {
    if CC_OPEN.swap(true, Ordering::SeqCst) {
        return ControlCenterOutcome::default();
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            CC_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return ControlCenterOutcome::default();
        };
        CC_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(cc_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellControlCenter"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellControlCenter"),
            w!(""),
            WS_POPUP,
            0,
            0,
            10,
            10,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return ControlCenterOutcome::default();
        };

        let cached = CC_CACHED_SNAP
            .lock()
            .ok()
            .and_then(|mut g| g.take())
            .unwrap_or_else(collect_cc_snapshot_fast);
        let tokens = DesignTokens::from_theme(theme);
        let mon = monitor_from_point(POINT {
            x: anchor_right_px,
            y: bar_bottom_px,
        });
        let dpi = mon.dpi;
        let width_dip = CC_WIDTH_DIP;

        let mut open_spring = Spring::new(0.0, glass_gfx::popover_spring(true));
        open_spring.set_target(1.0);
        let motion_enabled = tokens.motion.enabled;

        let w_px = (width_dip * dpi / 96.0).round() as i32;
        let margin_px = (crate::bar::TOPBAR_POPOVER_GAP_DIP * dpi / 96.0).round() as i32;
        // `bar_bottom_px` already includes `TOPBAR_POPOVER_GAP_DIP` when launched from TopBar.
        let (x_px, clamped_y_px, w_px, _) = clamp_popup_rect_in_work_area(
            anchor_right_px,
            bar_bottom_px,
            w_px,
            320,
            mon.work_rect,
            margin_px,
            PopupAlignX::AlignRightToAnchor,
            PopupAlignY::BelowAnchor,
        );

        let want_blur = tokens.effects.blur_enabled && !tokens.effects.high_contrast;
        let comp_blur = if want_blur && os_backdrop_tier() == OsBackdropTier::Win11RoundedBlur {
            RoundedBlurBackdrop::new(hwnd, SurfaceRole::FloatingPopover.blur_dip()).ok()
        } else {
            None
        };
        let backdrop = if comp_blur.is_none() {
            GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled)
        } else {
            None
        };
        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, 320, dpi) else {
            drop(comp_blur);
            if let Some(ref bd) = backdrop {
                bd.hide();
            }
            let _ = DestroyWindow(hwnd);
            return ControlCenterOutcome::default();
        };

        let mut normalized_cc_cfg = cc_cfg.clone();
        normalized_cc_cfg.validate_and_clamp();
        let initial_cc_cfg = normalized_cc_cfg.clone();
        let init_hw = CcHardwareFlags {
            battery_present: cached.battery_present,
            bt_available: cached.bt_available,
            wifi_has_adapter: cached.wifi_has_adapter,
        };
        let init_page =
            initial_page.min(page_count_for_hw(&normalized_cc_cfg, init_hw).saturating_sub(1));
        let initial_awake = cached.awake;
        let init_bright = match cached.brightness_state {
            BrightnessState::Supported(v) => v,
            _ => 0.5,
        };
        let init_vol = if cached.muted { 0.0 } else { cached.volume };
        let init_nl_strength = cached.night_light_strength;
        let prev_tokens = tokens;
        let initial_dark_mode = theme.dark_mode;
        let mut st = ControlCenterState {
            hwnd,
            comp_blur,
            backdrop,
            surface,
            switch_anims: RefCell::default(),
            cached_fonts: RefCell::new(None),
            lang,
            theme_cfg: theme.clone(),
            tokens,
            prev_tokens,
            theme_morph: 1.0,
            theme_icon_spin: 0.0,
            initial_dark_mode,
            on_theme_live,
            pending_theme_live: None,
            dpi,
            monitor_work_rect: mon.work_rect,
            anchor_right_px,
            anchor_bottom_px: bar_bottom_px,
            width: width_dip,
            height: 320.0,
            x_px,
            target_y_px: clamped_y_px,
            last_pos_y_px: clamped_y_px,
            last_pos_h_px: 320,
            w_px,
            h_px: 320,
            tracking_mouse: false,
            cursor_dip: (0.0, 0.0),
            view: CcView::Main,
            last_subview: CcView::Main,
            page: init_page,
            cc_cfg: normalized_cc_cfg,
            initial_cc_cfg,
            custom_app_icons: Vec::new(),
            customize_scroll: 0,
            in_file_dialog: false,
            pending_pick_app: false,
            snap: cached,
            media_idx: 0,
            media_art_bitmaps: Vec::new(),
            hovered_target: None,
            hover_fade: RefCell::default(),
            pressed_target: None,
            kb_focus_idx: None,
            kb_mode: false,
            drag_target: CcDragTarget::None,
            open_spring,
            page_spring: Spring::new(init_page as f32, glass_gfx::morph_spring(true)),
            view_spring: Spring::new(0.0, glass_gfx::morph_spring(true)),
            height_spring: Spring::new(320.0, glass_gfx::morph_spring(true)),
            tile_active_anim: [0.0; 12],
            bright_disp: init_bright,
            vol_disp: init_vol,
            nl_strength_disp: init_nl_strength,
            last_nl_write: None,
            initial_awake,
            closing: false,
            animating: true,
            content_dirty: Cell::new(true),
            last_frame: Instant::now(),
            activated: false,
            opened_at: Instant::now(),
            action: ControlCenterAction::None,
            closed: false,
        };
        // The cached snapshot is from the last time the panel was open.
        if let Some(on) = is_night_light_enabled() {
            st.snap.night_light_enabled = on;
        }
        st.init_tile_anims();
        st.rebuild_media_bitmaps();
        st.rebuild_custom_app_icons();
        let initial_layout = st.compute_layout();
        st.height = initial_layout.total_height;
        st.height_spring.snap(initial_layout.total_height);
        let desired_h_px = (st.height * dpi / 96.0).round() as i32;
        let (init_x, init_y, init_w, init_h) = clamp_popup_rect_in_work_area(
            anchor_right_px,
            bar_bottom_px,
            st.w_px,
            desired_h_px.max(10),
            mon.work_rect,
            margin_px,
            PopupAlignX::AlignRightToAnchor,
            PopupAlignY::BelowAnchor,
        );
        st.x_px = init_x;
        st.target_y_px = init_y;
        st.w_px = init_w;
        st.h_px = init_h;
        let _ = st
            .surface
            .resize(st.w_px.max(1) as u32, st.h_px.max(1) as u32, dpi);
        // Read once, while the window is still hidden.
        st.tokens = DesignTokens::sampled(theme, init_x, init_y, st.w_px, st.h_px);
        st.prev_tokens = st.tokens;
        if let Some(ref bd) = st.backdrop {
            bd.set_dark_mode(st.tokens.dark);
        }
        let use_gpu_slide = st.comp_blur.is_some();
        let slide_y0 = if motion_enabled && !use_gpu_slide {
            (-14.0 * dpi / 96.0).round() as i32
        } else {
            0
        };
        st.last_pos_y_px = init_y + slide_y0;
        st.last_pos_h_px = st.h_px;
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            init_x,
            init_y + slide_y0,
            st.w_px,
            st.h_px,
            SWP_NOACTIVATE,
        );
        if use_gpu_slide {
            let t0 = st.open_spring.value.clamp(0.0, 1.0);
            let slide_y_px = (1.0 - t0) * -8.0 * dpi / 96.0;
            let _ = st
                .surface
                .set_visual_transform_and_opacity(1.0, 1.0, 0.0, 0.0, 0.0, slide_y_px, t0);
        }
        st.render();
        CC_STATE.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);

        spawn_async_refresh(hwnd.0 as isize);
        // Ends with the window.
        if SetTimer(hwnd, TIMER_NIGHT_LIGHT_ID, NIGHT_LIGHT_POLL_MS, None) == 0 {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Warn,
                "control_center",
                "Night light is not followed while the panel is open: no timer",
            );
        }
        register_brightness_probe_listener(hwnd.0 as isize, WM_APP_CC_BRIGHTNESS_READY);

        let _ = SetWindowTextW(hwnd, w!("GlassShell Control Center"));
        CC_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(st_ref) = g.as_mut() {
                    st_ref.sync_window_and_backdrop(
                        init_y + slide_y0,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        true,
                    );
                    if st_ref.comp_blur.is_some() {
                        let t0 = st_ref.open_spring.value.clamp(0.0, 1.0);
                        let slide_y_px = (1.0 - t0) * -8.0 * st_ref.dpi / 96.0;
                        let rad_px = (st_ref.shell_radius_dip() * st_ref.dpi / 96.0).round();
                        let pill_h_px = ((st_ref.height * st_ref.dpi / 96.0).round()
                            + slide_y_px.min(0.0))
                        .max(1.0);
                        if let Some(ref mut cb) = st_ref.comp_blur {
                            cb.set_dark(tokens.dark);
                            cb.update_pill_opacity(
                                0.0,
                                slide_y_px.max(0.0),
                                st_ref.w_px.max(1) as f32,
                                pill_h_px,
                                rad_px,
                                t0,
                            );
                        }
                    }
                }
            }
        });
        let _quiet = glass_gfx::present_popup(hwnd);
        CC_STATE.with(|c| {
            if let Some(st) = c.borrow_mut().as_mut() {
                st.last_frame = Instant::now();
            }
        });

        glass_gfx::run_modal_frame_loop(
            || {
                CC_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().map(|s| {
                                (
                                    s.closed,
                                    s.animating
                                        || s.switch_anims.borrow().is_moving()
                                        || s.hover_fade.borrow().is_moving(),
                                )
                            })
                        })
                        .unwrap_or((true, false))
                })
            },
            || {
                CC_STATE.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return (st.animating || st.switch_anims.borrow().is_moving())
                                && !st.closed;
                        }
                    }
                    false
                })
            },
        );

        register_brightness_probe_listener(0, 0);
        let outcome = CC_STATE.with(|c| {
            if let Some(mut s) = c.borrow_mut().take() {
                s.media_art_bitmaps.clear();
                s.custom_app_icons.clear();
                for m in &mut s.snap.media_sessions {
                    m.thumbnail = None;
                }
                let awake_changed = (s.snap.awake != s.initial_awake).then_some(s.snap.awake);
                let theme_changed =
                    (s.theme_cfg.dark_mode != s.initial_dark_mode).then_some(s.theme_cfg.dark_mode);
                let control_center_changed =
                    (s.cc_cfg != s.initial_cc_cfg).then_some(s.cc_cfg.clone());
                let last_page = s.page;
                let action = s.action;
                if let Ok(mut cache) = CC_CACHED_SNAP.lock() {
                    *cache = Some(s.snap);
                }
                ControlCenterOutcome {
                    action,
                    last_page,
                    awake_changed,
                    theme_changed,
                    control_center_changed,
                }
            } else {
                ControlCenterOutcome::default()
            }
        });
        drop(_modal_guard);
        let _ = DestroyWindow(hwnd);
        if let Ok(mut pending) = CC_PENDING_SNAP.lock() {
            *pending = None;
        }
        glass_gfx::trim_gpu_memory();
        outcome
    }
}
