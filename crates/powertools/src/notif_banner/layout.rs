//! Where the cards stand on the screen.

use super::*;

/// Pure anchor resolver mirroring horizontal corners cleanly in RTL for ALL 5 banner positions.
pub fn compute_banner_anchor(
    position: NotificationBannerPosition,
    rtl: bool,
    work: RECT,
    margin_px: i32,
    extra_top_px: i32,
    dock_offset_px: i32,
) -> (i32, i32, PopupAlignX, PopupAlignY) {
    let top_y = work.top + margin_px + extra_top_px;
    let bot_y = work.bottom - margin_px - dock_offset_px;
    match position {
        NotificationBannerPosition::TopRight => {
            if rtl {
                (
                    work.left + margin_px,
                    top_y,
                    PopupAlignX::AlignLeftToAnchor,
                    PopupAlignY::BelowAnchor,
                )
            } else {
                (
                    work.right - margin_px,
                    top_y,
                    PopupAlignX::AlignRightToAnchor,
                    PopupAlignY::BelowAnchor,
                )
            }
        }
        NotificationBannerPosition::TopCenter => (
            (work.left + work.right) / 2,
            top_y,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        ),
        NotificationBannerPosition::BottomRight => {
            if rtl {
                (
                    work.left + margin_px,
                    bot_y,
                    PopupAlignX::AlignLeftToAnchor,
                    PopupAlignY::AboveAnchor,
                )
            } else {
                (
                    work.right - margin_px,
                    bot_y,
                    PopupAlignX::AlignRightToAnchor,
                    PopupAlignY::AboveAnchor,
                )
            }
        }
        NotificationBannerPosition::BottomLeft => {
            if rtl {
                (
                    work.right - margin_px,
                    bot_y,
                    PopupAlignX::AlignRightToAnchor,
                    PopupAlignY::AboveAnchor,
                )
            } else {
                (
                    work.left + margin_px,
                    bot_y,
                    PopupAlignX::AlignLeftToAnchor,
                    PopupAlignY::AboveAnchor,
                )
            }
        }
        NotificationBannerPosition::BottomCenter => (
            (work.left + work.right) / 2,
            bot_y,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::AboveAnchor,
        ),
    }
}

pub(super) fn rects_overlap(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

pub(super) fn avoid_banner_obstacles(
    mut y_px: i32,
    x_px: i32,
    w_px: i32,
    h_px: i32,
    work: RECT,
    margin_px: i32,
    is_bottom: bool,
    obstacles: &[RECT],
) -> i32 {
    let gap = margin_px.clamp(6, 16);
    for _ in 0..3 {
        let mine = RECT {
            left: x_px,
            top: y_px,
            right: x_px + w_px,
            bottom: y_px + h_px,
        };
        let mut shifted = false;
        for obs in obstacles {
            if rects_overlap(mine, *obs) {
                let next_y = if is_bottom {
                    obs.top - gap - h_px
                } else {
                    obs.bottom + gap
                };
                let clamped = next_y.clamp(
                    work.top + margin_px,
                    (work.bottom - margin_px - h_px).max(work.top + margin_px),
                );
                if clamped != y_px {
                    y_px = clamped;
                    shifted = true;
                }
            }
        }
        if !shifted {
            break;
        }
    }
    y_px
}

/// Computes canonical per-card `top_dip` slot coordinates inside the fixed host canvas:
/// - `TopRight` / `TopCenter`: stack top-down starting at `SHADOW_PAD_TOP`.
/// - `BottomRight` / `BottomLeft` / `BottomCenter`: stack bottom-up anchored at `canvas_h_dip - SHADOW_PAD_BOT`
///   so cards hug the bottom edge (or dock clearance) instead of floating near screen center.
pub fn compute_slot_tops_dip(
    position: NotificationBannerPosition,
    canvas_h_dip: f32,
    heights_dip: &[f32],
) -> Vec<f32> {
    let mut out = Vec::with_capacity(heights_dip.len());
    if is_bottom_position(position) {
        let mut bottom_edge = (canvas_h_dip - SHADOW_PAD_BOT).max(SHADOW_PAD_TOP);
        for &h in heights_dip {
            let top = (bottom_edge - h).max(SHADOW_PAD_TOP);
            out.push(top);
            bottom_edge = (top - BANNER_GAP_DIP).max(SHADOW_PAD_TOP);
        }
    } else {
        let mut y = SHADOW_PAD_TOP;
        for &h in heights_dip {
            out.push(y);
            y += h + BANNER_GAP_DIP;
        }
    }
    out
}

/// Computes the initial spawn `slot_y_dip` for a newly added card given the height of
/// higher-priority live cards already occupying slots ahead of it.
pub(super) fn initial_slot_y_dip(
    position: NotificationBannerPosition,
    canvas_h_dip: f32,
    preceding_h_dip: f32,
    card_h_dip: f32,
) -> f32 {
    if is_bottom_position(position) {
        (canvas_h_dip - SHADOW_PAD_BOT - preceding_h_dip - card_h_dip).max(SHADOW_PAD_TOP)
    } else {
        SHADOW_PAD_TOP + preceding_h_dip
    }
}

/// Computes the occupied vertical stack height in DIPs across all non-exiting cards.
pub(super) fn occupied_stack_height_dip(st: &BannerHost) -> f32 {
    let ch = card_h_dip(&st.tokens);
    let mut total = 0.0_f32;
    let mut count = 0usize;
    let mut add = |h: f32| {
        if count > 0 {
            total += BANNER_GAP_DIP;
        }
        total += h;
        count += 1;
    };
    if let Some(ref o) = st.pinned_offer {
        if o.motion.state != CardLifecycleState::Exiting {
            add(o.height_dip);
        }
    }
    if let Some(ref s) = st.status_slot {
        if s.motion.state != CardLifecycleState::Exiting {
            add(s.height_dip);
        }
    }
    let mut live_app = 0usize;
    for it in &st.items {
        if it.motion.state != CardLifecycleState::Exiting && live_app < MAX_VISIBLE_BANNERS {
            add(ch);
            live_app += 1;
        }
    }
    total.max(STATUS_LAYOUT_H_DIP)
}

/// Recomputes smooth vertical slot targets for all live cards (top-down for `Top*`,
/// bottom-up for `Bottom*`) and arms the 150 ms reflow click-arm grace when a slot moves.
pub(super) fn reflow_slot_targets_ex(st: &mut BannerHost, now: Instant, snap_immediately: bool) {
    let reduced = !st.tokens.motion.enabled || snap_immediately;
    let ch = card_h_dip(&st.tokens);
    let mut heights = Vec::with_capacity(MAX_CARD_POOL);
    let has_offer = st
        .pinned_offer
        .as_ref()
        .is_some_and(|o| o.motion.state != CardLifecycleState::Exiting);
    if has_offer {
        if let Some(ref o) = st.pinned_offer {
            heights.push(o.height_dip);
        }
    }
    let has_status = st
        .status_slot
        .as_ref()
        .is_some_and(|s| s.motion.state != CardLifecycleState::Exiting);
    if has_status {
        if let Some(ref s) = st.status_slot {
            heights.push(s.height_dip);
        }
    }
    let mut live_app_indices = Vec::with_capacity(MAX_VISIBLE_BANNERS);
    for (i, it) in st.items.iter().enumerate() {
        if it.motion.state != CardLifecycleState::Exiting
            && live_app_indices.len() < MAX_VISIBLE_BANNERS
        {
            heights.push(ch);
            live_app_indices.push(i);
        }
    }
    let slots = compute_slot_tops_dip(st.position, st.h_dip, &heights);
    let mut cursor = 0usize;

    if has_offer {
        if let Some(ref mut offer) = st.pinned_offer {
            if let Some(&y) = slots.get(cursor) {
                if offer.motion.set_slot_y(y, reduced) {
                    offer.click_armed_at = offer.click_armed_at.max(now + CLICK_ARM_GRACE);
                }
            }
            cursor += 1;
        }
    }

    if has_status {
        if let Some(ref mut status) = st.status_slot {
            if let Some(&y) = slots.get(cursor) {
                if status.motion.set_slot_y(y, reduced) {
                    status.click_armed_at = status.click_armed_at.max(now + CLICK_ARM_GRACE);
                }
            }
            cursor += 1;
        }
    }

    for idx in live_app_indices {
        if let Some(it) = st.items.get_mut(idx) {
            if let Some(&y) = slots.get(cursor) {
                if it.motion.set_slot_y(y, reduced) {
                    it.click_armed_at = it.click_armed_at.max(now + CLICK_ARM_GRACE);
                }
            }
            cursor += 1;
        }
    }
}

pub(super) fn reflow_slot_targets(st: &mut BannerHost, now: Instant) {
    reflow_slot_targets_ex(st, now, false);
}
