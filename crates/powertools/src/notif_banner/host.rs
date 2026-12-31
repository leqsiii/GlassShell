//! The window that carries the cards.

use super::*;

/// Paints only dirty Win11 per-card pooled surfaces and updates ALL active `CompositionCardLayer`
/// transforms/opacities atomically (zero D2D redraws on pure slide/reflow/drag/exit frames!).
pub(super) fn sync_win11_card_layers(st: &mut BannerHost) -> bool {
    let scale = (st.dpi / 96.0).max(1.0);
    let pal = floating_card_palette(&st.tokens);
    let blur_on = st.tokens.effects.blur_enabled && !st.tokens.effects.high_contrast;
    let ch = card_h_dip(&st.tokens);
    let mut any_visible_ready = false;

    // 1. Pinned Action Offer (Layer 1)
    if let Some(ref mut offer) = st.pinned_offer {
        let surf_w_dip = BANNER_W_DIP + CARD_SURF_PAD_DIP * 2.0;
        let surf_h_dip = offer.height_dip + CARD_SURF_PAD_DIP * 2.0;
        let surf_w_px = (surf_w_dip * scale).round().max(16.0) as u32;
        let surf_h_px = (surf_h_dip * scale).round().max(16.0) as u32;
        if offer.dirty || offer.pool_idx.is_none() || !offer.painted_ready {
            if let Some(pidx) = acquire_or_resize_pool_slot(
                st.hwnd,
                &mut st.card_pool,
                offer.pool_idx,
                surf_w_px,
                surf_h_px,
                st.dpi,
                pal.blur_dip,
            ) {
                offer.pool_idx = Some(pidx);
                let slot = &mut st.card_pool[pidx];
                let local_r = D2D_RECT_F {
                    left: CARD_SURF_PAD_DIP,
                    top: CARD_SURF_PAD_DIP,
                    right: CARD_SURF_PAD_DIP + BANNER_W_DIP,
                    bottom: CARD_SURF_PAD_DIP + offer.height_dip,
                };
                let frame = slot.surface.begin_frame_guard();
                unsafe {
                    slot.surface
                        .d2d_ctx
                        .SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                draw_offer_card_into(&slot.surface, local_r, offer, &pal, &st.tokens, st.rtl);
                match frame.finish_immediate(&slot.surface) {
                    Ok(()) => {
                        offer.painted_ready = true;
                        offer.dirty = false;
                        offer.motion.mark_prepared_entering();
                        let pad_px = (CARD_SURF_PAD_DIP * scale).round();
                        slot.layer.set_dark(st.tokens.dark);
                        slot.layer.set_card_geometry_with_inset(
                            surf_w_px as f32,
                            surf_h_px as f32,
                            pad_px,
                            pad_px,
                            (BANNER_W_DIP * scale).round(),
                            (offer.height_dip * scale).round(),
                            (pal.card_radius * scale).round(),
                            blur_on,
                        );
                    }
                    Err(e) => {
                        let _ = slot.surface.recover_after_error(st.hwnd, e.code().0);
                        slot.layer.hide();
                        offer.painted_ready = false;
                    }
                }
            }
        }
        if offer.painted_ready {
            if let Some(pidx) = offer.pool_idx {
                let op = offer.motion.effective_opacity(BANNER_W_DIP);
                let sc = offer.motion.effective_scale();
                let (dx, dy) = offer.motion.offset_dip(st.dpi);
                let top = offer.motion.slot_y_dip(st.dpi) + dy;
                let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, dx, st.dpi);
                st.card_pool[pidx].layer.set_transform_and_opacity(
                    (left - CARD_SURF_PAD_DIP) * scale,
                    (top - CARD_SURF_PAD_DIP) * scale,
                    sc,
                    op,
                    true,
                );
                any_visible_ready = true;
            }
        }
    }

    // 2. Replaceable Single Status Pill (Layer 2)
    if let Some(ref mut status) = st.status_slot {
        let w = status
            .width_s
            .value
            .clamp(COMPACT_STATUS_MIN_W_DIP, BANNER_W_DIP);
        let surf_w_dip = w + CARD_SURF_PAD_DIP * 2.0;
        let surf_h_dip = status.height_dip + CARD_SURF_PAD_DIP * 2.0;
        let surf_w_px = (surf_w_dip * scale).round().max(16.0) as u32;
        let surf_h_px = (surf_h_dip * scale).round().max(16.0) as u32;
        let animating_content = !status.width_s.is_settled()
            || (status.has_level_bar && !status.level_s.is_settled())
            || !status.motion.content_fade.is_settled();
        if status.dirty || animating_content || status.pool_idx.is_none() || !status.painted_ready {
            if let Some(pidx) = acquire_or_resize_pool_slot(
                st.hwnd,
                &mut st.card_pool,
                status.pool_idx,
                surf_w_px,
                surf_h_px,
                st.dpi,
                pal.blur_dip,
            ) {
                status.pool_idx = Some(pidx);
                let slot = &mut st.card_pool[pidx];
                let local_r = D2D_RECT_F {
                    left: CARD_SURF_PAD_DIP,
                    top: CARD_SURF_PAD_DIP,
                    right: CARD_SURF_PAD_DIP + w,
                    bottom: CARD_SURF_PAD_DIP + status.height_dip,
                };
                let is_hov = st.hovered_target == Some(CardTarget::Status);
                let frame = slot.surface.begin_frame_guard();
                unsafe {
                    slot.surface
                        .d2d_ctx
                        .SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                draw_status_card_into(
                    &slot.surface,
                    local_r,
                    status,
                    &pal,
                    &st.tokens,
                    st.rtl,
                    is_hov,
                );
                match frame.finish_immediate(&slot.surface) {
                    Ok(()) => {
                        status.painted_ready = true;
                        status.dirty = false;
                        status.motion.mark_prepared_entering();
                        let is_layout = status.kind == StatusEventKind::Layout
                            && status.subtitle.is_empty()
                            && !status.has_level_bar;
                        let rad_s = if is_layout {
                            status.height_dip * 0.5
                        } else {
                            pal.compact_radius.min(status.height_dip * 0.5)
                        };
                        let pad_px = (CARD_SURF_PAD_DIP * scale).round();
                        slot.layer.set_dark(st.tokens.dark);
                        slot.layer.set_card_geometry_with_inset(
                            surf_w_px as f32,
                            surf_h_px as f32,
                            pad_px,
                            pad_px,
                            (w * scale).round(),
                            (status.height_dip * scale).round(),
                            (rad_s * scale).round(),
                            blur_on,
                        );
                    }
                    Err(e) => {
                        let _ = slot.surface.recover_after_error(st.hwnd, e.code().0);
                        slot.layer.hide();
                        status.painted_ready = false;
                    }
                }
            }
        }
        if status.painted_ready {
            if let Some(pidx) = status.pool_idx {
                let op = status.motion.effective_opacity(w);
                let sc = status.motion.effective_scale();
                let (dx, dy) = status.motion.offset_dip(st.dpi);
                let top = status.motion.slot_y_dip(st.dpi) + dy;
                let (left, _) = align_card_x(w, st.position, st.rtl, dx, st.dpi);
                st.card_pool[pidx].layer.set_transform_and_opacity(
                    (left - CARD_SURF_PAD_DIP) * scale,
                    (top - CARD_SURF_PAD_DIP) * scale,
                    sc,
                    op,
                    true,
                );
                any_visible_ready = true;
            }
        }
    }

    // 3. Bounded App & OS Notification Stack (Layer 3)
    let hovered_target = st.hovered_target;
    let hover_close_app = st.hover_close_app_idx;
    let surf_w_dip = BANNER_W_DIP + CARD_SURF_PAD_DIP * 2.0;
    let surf_h_dip = ch + CARD_SURF_PAD_DIP * 2.0;
    let surf_w_px = (surf_w_dip * scale).round().max(16.0) as u32;
    let surf_h_px = (surf_h_dip * scale).round().max(16.0) as u32;
    for (i, item) in st.items.iter_mut().enumerate() {
        if item.dirty || item.pool_idx.is_none() || !item.painted_ready {
            if let Some(pidx) = acquire_or_resize_pool_slot(
                st.hwnd,
                &mut st.card_pool,
                item.pool_idx,
                surf_w_px,
                surf_h_px,
                st.dpi,
                pal.blur_dip,
            ) {
                item.pool_idx = Some(pidx);
                let slot = &mut st.card_pool[pidx];
                let local_r = D2D_RECT_F {
                    left: CARD_SURF_PAD_DIP,
                    top: CARD_SURF_PAD_DIP,
                    right: CARD_SURF_PAD_DIP + BANNER_W_DIP,
                    bottom: CARD_SURF_PAD_DIP + ch,
                };
                let is_hov =
                    hovered_target == Some(CardTarget::App(i)) || hover_close_app == Some(i);
                let frame = slot.surface.begin_frame_guard();
                unsafe {
                    slot.surface
                        .d2d_ctx
                        .SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                draw_app_card_into(
                    &slot.surface,
                    local_r,
                    item,
                    &pal,
                    &st.tokens,
                    st.rtl,
                    st.lang,
                    is_hov,
                    hover_close_app == Some(i),
                );
                match frame.finish_immediate(&slot.surface) {
                    Ok(()) => {
                        item.painted_ready = true;
                        item.dirty = false;
                        item.motion.mark_prepared_entering();
                        let pad_px = (CARD_SURF_PAD_DIP * scale).round();
                        slot.layer.set_dark(st.tokens.dark);
                        slot.layer.set_card_geometry_with_inset(
                            surf_w_px as f32,
                            surf_h_px as f32,
                            pad_px,
                            pad_px,
                            (BANNER_W_DIP * scale).round(),
                            (ch * scale).round(),
                            (pal.card_radius * scale).round(),
                            blur_on,
                        );
                    }
                    Err(e) => {
                        let _ = slot.surface.recover_after_error(st.hwnd, e.code().0);
                        slot.layer.hide();
                        item.painted_ready = false;
                    }
                }
            }
        }
        if item.painted_ready {
            if let Some(pidx) = item.pool_idx {
                let op = item.motion.effective_opacity(BANNER_W_DIP);
                let sc = item.motion.effective_scale();
                let (dx, dy) = item.motion.offset_dip(st.dpi);
                let top = item.motion.slot_y_dip(st.dpi) + dy;
                let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, dx, st.dpi);
                st.card_pool[pidx].layer.set_transform_and_opacity(
                    (left - CARD_SURF_PAD_DIP) * scale,
                    (top - CARD_SURF_PAD_DIP) * scale,
                    sc,
                    op,
                    true,
                );
                any_visible_ready = true;
            }
        }
    }

    any_visible_ready
}

/// Updates the host window's hit-test `HRGN` strictly on discrete layout settles (add, remove, or
/// animation settle), NEVER inside the per-frame spring step loop.
pub(super) fn sync_settled_hit_region(st: &mut BannerHost) {
    let scale = (st.dpi / 96.0).max(1.0);
    let pal = floating_card_palette(&st.tokens);
    let ch = card_h_dip(&st.tokens);
    // The blur behind the cards keeps to them; the window leaves room for a card that pulses.
    let mut keys: Vec<(i32, i32, i32, i32, i32)> = Vec::with_capacity(MAX_CARD_POOL);
    let mut window_keys = Vec::with_capacity(MAX_CARD_POOL);

    let mut push_rect = |r: D2D_RECT_F, rad_dip: f32| {
        let r_px = (rad_dip * scale).round().max(1.0) as i32;
        let key = |grow_x: f32, grow_y: f32| {
            glass_gfx::compute_aa_window_rgn_rect(
                ((r.left - 2.0 - grow_x) * scale).round() as i32,
                ((r.top - 2.0 - grow_y) * scale).round() as i32,
                ((r.right + 2.0 + grow_x) * scale).round() as i32,
                ((r.bottom + 2.0 + grow_y) * scale).round() as i32,
                r_px,
                4,
            )
        };
        keys.push(key(0.0, 0.0));
        let half_growth = glass_gfx::motion::CARD_PULSE_MAX_DELTA * 0.5;
        window_keys.push(key(
            (r.right - r.left) * half_growth,
            (r.bottom - r.top) * half_growth,
        ));
    };

    if let Some(ref o) = st.pinned_offer {
        if o.motion.state != CardLifecycleState::Exiting {
            let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, 0.0, st.dpi);
            push_rect(
                card_rect_at(o.motion.slot_y.target, BANNER_W_DIP, o.height_dip, left),
                pal.card_radius,
            );
        }
    }
    if let Some(ref s) = st.status_slot {
        if s.motion.state != CardLifecycleState::Exiting {
            // While the strip changes its width, the wider end.
            let w = s
                .width_s
                .target
                .max(s.width_s.value)
                .clamp(COMPACT_STATUS_MIN_W_DIP, BANNER_W_DIP);
            let (left, _) = align_card_x(w, st.position, st.rtl, 0.0, st.dpi);
            let rad_s = pal.compact_radius.min(s.height_dip * 0.5);
            push_rect(
                card_rect_at(s.motion.slot_y.target, w, s.height_dip, left),
                rad_s,
            );
        }
    }
    for it in &st.items {
        if it.motion.state != CardLifecycleState::Exiting {
            let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, 0.0, st.dpi);
            push_rect(
                card_rect_at(it.motion.slot_y.target, BANNER_W_DIP, ch, left),
                pal.card_radius,
            );
        }
    }

    if keys == st.last_rgn_key {
        return;
    }

    let build_rgn = |ks: &[(i32, i32, i32, i32, i32)]| -> Option<HRGN> {
        if ks.is_empty() {
            return None;
        }
        // SAFETY: Builds GDI `HRGN` union; intermediate regions are deleted immediately.
        unsafe {
            let mut acc: Option<HRGN> = None;
            for &(cl, ct, cr_x, cb, rad2) in ks {
                let cr = CreateRoundRectRgn(cl, ct, cr_x, cb, rad2, rad2);
                if cr.is_invalid() {
                    continue;
                }
                if let Some(existing) = acc {
                    let _ = CombineRgn(existing, existing, cr, RGN_OR);
                    let _ = DeleteObject(cr);
                } else {
                    acc = Some(cr);
                }
            }
            acc
        }
    };

    if let Some(rgn) = build_rgn(&window_keys) {
        // SAFETY: `SetWindowRgn` assumes ownership on non-zero return; delete on 0.
        unsafe {
            if SetWindowRgn(st.hwnd, rgn, false) == 0 {
                let _ = DeleteObject(rgn);
            }
        }
    }

    let blur_enabled = st.tokens.effects.blur_enabled && !st.tokens.effects.high_contrast;
    let want_companion = !st.use_win11_card_layers && blur_enabled && !keys.is_empty();
    if want_companion {
        if let Some(ref mut bd) = st.backdrop {
            bd.set_blur_enabled(true, st.tokens.dark);
            if let Some(rgn) = build_rgn(&keys) {
                unsafe {
                    if let Ok(hdwp) = BeginDeferWindowPos(2) {
                        if let Ok(hdwp) = DeferWindowPos(
                            hdwp,
                            st.hwnd,
                            HWND_TOPMOST,
                            st.last_x_px,
                            st.last_y_px,
                            st.last_w_px,
                            st.last_h_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ) {
                            if let Ok(hdwp) = DeferWindowPos(
                                hdwp,
                                bd.hwnd,
                                st.hwnd,
                                st.last_x_px,
                                st.last_y_px,
                                st.last_w_px,
                                st.last_h_px,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            ) {
                                let _ = EndDeferWindowPos(hdwp);
                            }
                        }
                    }
                    if SetWindowRgn(bd.hwnd, rgn, true) == 0 {
                        let _ = DeleteObject(rgn);
                    }
                }
            }
        }
    } else if let Some(ref mut bd) = st.backdrop {
        bd.set_blur_enabled(false, st.tokens.dark);
        bd.hide();
    }

    st.last_rgn_key = keys;
}

/// Transitions the banner host to `Cooldown` after all cards exit: hides the HWND and all card
/// visuals, disarms `FrameClock` (0% idle CPU), clears sensitive payload strings, keeps the small
/// surface pool (`<= 5`) warm for ~12 s, and schedules a single one-shot release timer.
pub(super) fn hide_to_cooldown(st: &mut BannerHost) {
    // SAFETY: `st.hwnd` is an owned UI-thread HWND.
    unsafe {
        let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
        if st.capture.is_some() {
            let _ = ReleaseCapture();
        }
        let _ = ShowWindow(st.hwnd, SW_HIDE);
        let _ = SetTimer(st.hwnd, TIMER_BANNER_COOLDOWN, BANNER_COOLDOWN_MS, None);
    }
    st.window_shown = false;
    st.host_state = CardLifecycleState::Cooldown;
    st.frame_clock.disarm();
    st.capture = None;
    for slot in &mut st.card_pool {
        slot.layer.hide();
        slot.in_use = false;
    }
    if let Some(ref mut bd) = st.backdrop {
        bd.hide();
    }
    st.stack_hovered = false;
    st.hovered_target = None;
    st.hover_close_app_idx = None;
    st.tracking_mouse = false;
    st.locked_monitor = None;
    st.last_rgn_key.clear();
    crate::layout_indicator::report_banner_obstacle(BannerObstacleSource::NotificationBanner, None);
}

/// Releases all pooled GPU surfaces/backdrops after the 12-second idle cooldown expires and trims
/// GPU memory ONCE so idle RAM settles back near ~50 MB.
pub(super) fn release_cooldown_pool(st: &mut BannerHost) {
    // SAFETY: `st.hwnd` is an owned UI-thread HWND.
    unsafe {
        let _ = KillTimer(st.hwnd, TIMER_BANNER_COOLDOWN);
    }
    let had_gpu = !st.card_pool.is_empty() || st.fallback_surface.is_some();
    st.card_pool.clear();
    st.fallback_surface = None;
    st.host_state = CardLifecycleState::Released;
    if had_gpu {
        glass_gfx::trim_gpu_memory();
    }
}

/// Computes the fixed host HWND origin `(x_px, y_px)` and card anchor column `card_x_px`
/// for any of the 5 `NotificationBannerPosition` presets so visible cards always sit tightly
/// near their screen edge (never pushed down toward screen center).
#[allow(clippy::too_many_arguments)]
pub fn compute_host_window_origin_px(
    position: NotificationBannerPosition,
    rtl: bool,
    work: RECT,
    mon_rect: RECT,
    scale: f32,
    h_px: i32,
    occupied_h_px: i32,
    topbar_clearance_dip: f32,
    dock_clearance_dip: f32,
    obstacles: &[RECT],
) -> (i32, i32, i32, i32) {
    let m_px = (BANNER_MARGIN_DIP * scale).round() as i32;
    let gutter_px = (SWIPE_PAD_X_DIP * scale).round() as i32;
    let shadow_top_px = (SHADOW_PAD_TOP * scale).round() as i32;
    let shadow_bot_px = (SHADOW_PAD_BOT * scale).round() as i32;
    let card_w_px = (BANNER_W_DIP * scale).round() as i32;
    let is_bottom = is_bottom_position(position);

    // If Top Bar does not reserve work area, clear its height cleanly.
    let topbar_extra_px = if work.top <= mon_rect.top + 2 {
        (topbar_clearance_dip.max(0.0) * scale).round() as i32
    } else {
        0
    };
    let top_gap_px = match position {
        NotificationBannerPosition::TopCenter => (TOP_CENTER_GAP_DIP * scale).round() as i32,
        NotificationBannerPosition::TopRight => (TOP_RIGHT_GAP_DIP * scale).round() as i32,
        _ => m_px,
    };
    // Only `BottomCenter` sits directly above the centered Dock; corner placements sit cleanly in
    // their bottom corner just above the work-area edge (matching Windows notifications).
    let dock_offset_px = if position == NotificationBannerPosition::BottomCenter {
        (dock_clearance_dip.max(0.0) * scale).round() as i32
    } else {
        0
    };

    let (raw_x, raw_y, align_x, align_y) =
        compute_banner_anchor(position, rtl, work, m_px, topbar_extra_px, dock_offset_px);
    let (card_x_px, _, _, clamped_h_px) =
        clamp_popup_rect_in_work_area(raw_x, raw_y, card_w_px, h_px, work, m_px, align_x, align_y);

    // Compensate for transparent shadow padding so the visible card edge sits exactly at
    // `top_gap_px` below Top Bar (for `Top*`) or `m_px` above bottom/dock (for `Bottom*`).
    let min_host_y = work.top + topbar_extra_px;
    let max_host_y = (work.bottom - clamped_h_px).max(min_host_y);
    let base_y_px = if is_bottom {
        (raw_y + shadow_bot_px - clamped_h_px).clamp(min_host_y, max_host_y)
    } else {
        (work.top + topbar_extra_px + top_gap_px - shadow_top_px).clamp(min_host_y, max_host_y)
    };

    // Dodge active obstacles using ONLY the actual occupied card band (never the empty portion
    // of the fixed 496 DIP animation canvas).
    let band_h_px = occupied_h_px.clamp((STATUS_LAYOUT_H_DIP * scale).round() as i32, clamped_h_px);
    let y_px = if is_bottom {
        let band_top = base_y_px + clamped_h_px - shadow_bot_px - band_h_px;
        let dodged_top = avoid_banner_obstacles(
            band_top, card_x_px, card_w_px, band_h_px, work, m_px, true, obstacles,
        );
        let delta = dodged_top - band_top;
        (base_y_px + delta).clamp(min_host_y, max_host_y)
    } else {
        let band_top = base_y_px + shadow_top_px;
        let dodged_top = avoid_banner_obstacles(
            band_top, card_x_px, card_w_px, band_h_px, work, m_px, false, obstacles,
        );
        let delta = dodged_top - band_top;
        (base_y_px + delta).clamp(min_host_y, max_host_y)
    };

    (card_x_px - gutter_px, y_px, card_x_px, clamped_h_px)
}

pub(super) fn ensure_fixed_host_window_bounds(st: &mut BannerHost, force_reposition: bool) {
    let mon = *st.locked_monitor.get_or_insert_with(monitor_from_cursor);
    let dpi = mon.dpi.max(96.0);
    st.dpi = dpi;
    let scale = dpi / 96.0;
    let w_dip = BANNER_W_DIP + SWIPE_PAD_X_DIP * 2.0;
    let max_work_h_dip =
        ((mon.work_height() as f32 / scale) - 24.0).clamp(160.0, MAX_STACK_CANVAS_H_DIP);
    st.w_dip = w_dip;
    st.h_dip = max_work_h_dip;

    let w_px = (st.w_dip * scale).round().max(16.0) as i32;
    let h_px = (st.h_dip * scale).round().max(16.0) as i32;
    let occupied_h_px = (occupied_stack_height_dip(st) * scale).round().max(40.0) as i32;
    let obstacles = current_obstacles_excluding(BannerObstacleSource::NotificationBanner);
    let (x_px, y_px, card_x_px, h_px) = compute_host_window_origin_px(
        st.position,
        st.rtl,
        mon.work_rect,
        mon.rect,
        scale,
        h_px,
        occupied_h_px,
        crate::glass_island::glass_island_top_clearance(),
        crate::glass_island::glass_island_dock_clearance(),
        &obstacles,
    );
    let card_w_px = (BANNER_W_DIP * scale).round() as i32;
    let shadow_top_px = (SHADOW_PAD_TOP * scale).round() as i32;
    let shadow_bot_px = (SHADOW_PAD_BOT * scale).round() as i32;
    let geom_changed = force_reposition
        || x_px != st.last_x_px
        || y_px != st.last_y_px
        || w_px != st.last_w_px
        || h_px != st.last_h_px;
    if geom_changed {
        st.last_x_px = x_px;
        st.last_y_px = y_px;
        st.last_w_px = w_px;
        st.last_h_px = h_px;
        if !st.use_win11_card_layers {
            if let Some(ref mut s) = st.fallback_surface {
                if s.resize(w_px as u32, h_px as u32, dpi).is_err() {
                    st.fallback_surface = None;
                }
            }
        }
        // SAFETY: Standard Win32 positioning on owned `WS_EX_NOACTIVATE` UI-thread popup HWND.
        // Do NOT pass `SWP_SHOWWINDOW` before Frame 0 paints (`ShowWindow` reveals after commit).
        unsafe {
            let ex = GetWindowLongPtrW(st.hwnd, GWL_EXSTYLE);
            if (ex & WS_EX_TRANSPARENT.0 as isize) != 0 {
                let _ =
                    SetWindowLongPtrW(st.hwnd, GWL_EXSTYLE, ex & !(WS_EX_TRANSPARENT.0 as isize));
                let _ = SetWindowPos(
                    st.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            let swp_flags = if st.window_shown {
                SWP_NOACTIVATE | SWP_SHOWWINDOW
            } else {
                SWP_NOACTIVATE
            };
            let _ = SetWindowPos(st.hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, swp_flags);
        }
    }
    let (obs_top, obs_bot) = if is_bottom_position(st.position) {
        let bot = y_px + h_px - shadow_bot_px;
        (bot - occupied_h_px, bot)
    } else {
        let top = y_px + shadow_top_px;
        (top, top + occupied_h_px)
    };
    if !st.window_shown {
        st.backdrop_luma = glass_gfx::backdrop_luma::sample_screen(
            card_x_px,
            obs_top,
            card_w_px,
            obs_bot - obs_top,
        );
    }
    crate::layout_indicator::report_banner_obstacle(
        BannerObstacleSource::NotificationBanner,
        Some(RECT {
            left: card_x_px,
            top: obs_top,
            right: card_x_px + card_w_px,
            bottom: obs_bot,
        }),
    );
}

pub(super) fn layout_and_show(st: &mut BannerHost, force_reposition: bool) {
    if !has_any_card(st) || st.fullscreen_hidden || st.session_locked {
        hide_to_cooldown(st);
        return;
    }
    // Cancel any active idle cooldown timer immediately when cards become active.
    unsafe {
        let _ = KillTimer(st.hwnd, TIMER_BANNER_COOLDOWN);
    }
    st.host_state = CardLifecycleState::Visible;

    // Ensure `st.h_dip` matches the target monitor BEFORE computing bottom-up/top-down slots!
    let snap_slots = force_reposition || !st.window_shown;
    if !st.window_shown || force_reposition {
        ensure_fixed_host_window_bounds(st, force_reposition);
    }
    let now = Instant::now();
    reflow_slot_targets_ex(st, now, snap_slots);

    // Hard blank-card invariant: paint & Present cleanly BEFORE revealing the HWND or layers!
    st.tokens = DesignTokens::over_backdrop(&st.theme, st.backdrop_luma);
    let painted_ok = if st.use_win11_card_layers {
        sync_win11_card_layers(st)
    } else {
        render_win10_fallback(st)
    };
    if !painted_ok {
        // Abort cleanly without ever revealing an unpainted/blank dark card.
        if !st.window_shown {
            hide_to_cooldown(st);
        }
        return;
    }
    if !st.window_shown {
        // SAFETY: `SW_SHOWNOACTIVATE` guarantees transient overlays never steal window focus.
        unsafe {
            let _ = ShowWindow(st.hwnd, SW_SHOWNOACTIVATE);
        }
        st.window_shown = true;
    }
    sync_settled_hit_region(st);
    schedule_next_expiry_timer(st);
}

/// Room for the value of a level strip: any percent, or `text` ("Muted") if that is longer.
pub(super) fn level_value_width_dip(
    surface: &GfxSurface,
    tokens: &DesignTokens,
    text: &str,
) -> Option<f32> {
    let font = surface
        .create_font_ex(
            tokens.typography.numeric,
            FontWeight::SemiBold,
            TextAlign::Trailing,
            false,
        )
        .ok()?;
    let widest = surface
        .measure_text_width("100%", &font)
        .max(surface.measure_text_width(text.trim(), &font));
    // Tabular digits can be a little wider than the measured ones.
    Some((widest.ceil() + 2.0).min(LEVEL_VALUE_MAX_W_DIP * tokens.text_scale.clamp(0.85, 1.25)))
}

pub(super) fn measure_status_text_dip(
    st: &BannerHost,
    title: &str,
    subtitle: &str,
    has_level_bar: bool,
) -> Option<f32> {
    let surface = if st.use_win11_card_layers {
        st.card_pool.first().map(|s| &s.surface)
    } else {
        st.fallback_surface.as_ref()
    }?;
    if has_level_bar {
        return level_value_width_dip(surface, &st.tokens, title);
    }
    let tf = surface
        .create_font_ex(
            st.tokens.typography.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            st.rtl,
        )
        .ok()?;
    let tw = surface.measure_text_width(title.trim(), &tf);
    let sw = if !subtitle.trim().is_empty() {
        surface
            .create_font_ex(
                st.tokens.typography.secondary,
                FontWeight::Regular,
                TextAlign::Leading,
                st.rtl,
            )
            .ok()
            .map(|bf| surface.measure_text_width(subtitle.trim(), &bf))
            .unwrap_or(0.0)
    } else {
        0.0
    };
    Some(tw.max(sw))
}

pub(super) fn ensure_host_created(
    slot: &mut Option<BannerHost>,
    position: NotificationBannerPosition,
    tokens: DesignTokens,
    rtl: bool,
    lang: UiLang,
) -> Option<&mut BannerHost> {
    if slot.is_none() {
        // SAFETY: Registers window class once and creates top-level `WS_EX_NOACTIVATE` popup HWND.
        unsafe {
            let hinstance = GetModuleHandleW(None).ok()?;
            BANNER_REG.with(|r| {
                if !r.get() {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(banner_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellNotifBanner"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        r.set(true);
                    }
                }
            });
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("GlassShellNotifBanner"),
                w!(""),
                WS_POPUP,
                0,
                0,
                100,
                60,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )
            .ok()?;
            let use_win11 = os_backdrop_tier() == OsBackdropTier::Win11RoundedBlur;
            let backdrop = if use_win11 {
                None
            } else {
                GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled)
            };
            *slot = Some(BannerHost {
                backdrop_luma: None,
                theme: ThemeConfig::default(),
                hwnd,
                use_win11_card_layers: use_win11,
                card_pool: Vec::with_capacity(MAX_CARD_POOL),
                backdrop,
                fallback_surface: None,
                locked_monitor: None,
                dpi: 96.0,
                w_dip: BANNER_W_DIP + SWIPE_PAD_X_DIP * 2.0,
                h_dip: MAX_STACK_CANVAS_H_DIP,
                last_x_px: 0,
                last_y_px: 0,
                last_w_px: 0,
                last_h_px: 0,
                last_rgn_key: Vec::new(),
                next_generation: 0,
                host_state: CardLifecycleState::Hidden,
                pinned_offer: None,
                status_slot: None,
                items: VecDeque::new(),
                pending_queue: VecDeque::new(),
                position,
                tokens,
                rtl,
                lang,
                fullscreen_hidden: false,
                session_locked: false,
                stack_hovered: false,
                hovered_target: None,
                hover_close_app_idx: None,
                capture: None,
                tracking_mouse: false,
                window_shown: false,
                frame_clock: FrameClock::new(),
            });
        }
    }
    slot.as_mut()
}
