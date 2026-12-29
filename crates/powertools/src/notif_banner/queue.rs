//! Card pool, waiting cards and expiry.

use super::*;

pub(super) fn release_pool_slot(pool: &mut [PooledCardSlot], idx_opt: &mut Option<usize>) {
    if let Some(idx) = idx_opt.take() {
        if let Some(slot) = pool.get_mut(idx) {
            slot.layer.hide();
            slot.in_use = false;
        }
    }
}

pub(super) fn acquire_or_resize_pool_slot(
    hwnd: HWND,
    pool: &mut Vec<PooledCardSlot>,
    existing_idx: Option<usize>,
    w_px: u32,
    h_px: u32,
    dpi: f32,
    blur_sigma: f32,
) -> Option<usize> {
    let w = w_px.max(16);
    let h = h_px.max(16);
    let sigma = if blur_sigma.is_finite() && blur_sigma > 0.5 {
        blur_sigma
    } else {
        36.0
    };

    if let Some(idx) = existing_idx {
        if let Some(slot) = pool.get_mut(idx) {
            if slot.surface.is_device_lost() {
                let (surface, layer) =
                    GfxSurface::new_for_card_layer(hwnd, w, h, dpi, sigma).ok()?;
                slot.surface = surface;
                slot.layer = layer;
                slot.w_px = w;
                slot.h_px = h;
                slot.dpi = dpi;
                slot.in_use = true;
                return Some(idx);
            }
            if slot.w_px != w || slot.h_px != h || (slot.dpi - dpi).abs() > 0.5 {
                if slot.surface.resize(w, h, dpi).is_err() {
                    let (surface, layer) =
                        GfxSurface::new_for_card_layer(hwnd, w, h, dpi, sigma).ok()?;
                    slot.surface = surface;
                    slot.layer = layer;
                }
                slot.w_px = w;
                slot.h_px = h;
                slot.dpi = dpi;
            }
            slot.in_use = true;
            return Some(idx);
        }
    }

    // Reuse a free warm slot from the bounded pool (`<= MAX_CARD_POOL`).
    if let Some(free_idx) = pool.iter().position(|s| !s.in_use) {
        let slot = &mut pool[free_idx];
        let needs_recreate = slot.surface.is_device_lost()
            || ((slot.w_px != w || slot.h_px != h || (slot.dpi - dpi).abs() > 0.5)
                && slot.surface.resize(w, h, dpi).is_err());
        if needs_recreate {
            let (surface, layer) = GfxSurface::new_for_card_layer(hwnd, w, h, dpi, sigma).ok()?;
            slot.surface = surface;
            slot.layer = layer;
        }
        slot.w_px = w;
        slot.h_px = h;
        slot.dpi = dpi;
        slot.in_use = true;
        return Some(free_idx);
    }

    if pool.len() >= MAX_CARD_POOL {
        return None;
    }
    let (surface, layer) = GfxSurface::new_for_card_layer(hwnd, w, h, dpi, sigma).ok()?;
    pool.push(PooledCardSlot {
        surface,
        layer,
        w_px: w,
        h_px: h,
        dpi,
        in_use: true,
    });
    Some(pool.len() - 1)
}

/// Computes the maximum number of simultaneously visible app notification cards for the
/// current banner position. Centered positions (`TopCenter`/`BottomCenter`) stay tighter so
/// banners never form a tall wall covering active content in the middle of the screen.
pub(super) fn max_visible_app_banners(
    position: NotificationBannerPosition,
    has_active_status_or_offer: bool,
) -> usize {
    match position {
        NotificationBannerPosition::TopCenter | NotificationBannerPosition::BottomCenter => {
            if has_active_status_or_offer {
                1
            } else {
                2
            }
        }
        NotificationBannerPosition::TopRight
        | NotificationBannerPosition::BottomRight
        | NotificationBannerPosition::BottomLeft => MAX_VISIBLE_BANNERS,
    }
}

/// Returns `true` when an app/OS banner describes AC/battery/power-mode transitions that are
/// superseded by GlassShell's own authoritative `StatusEventKind::Power` pill.
pub(super) fn is_power_state_app_banner(
    category: NotificationCategory,
    title: &str,
    body: &str,
) -> bool {
    if !matches!(
        category,
        NotificationCategory::SystemUtility | NotificationCategory::General
    ) {
        return false;
    }
    let combined = format!("{} {}", title, body).to_ascii_lowercase();
    [
        "battery power",
        "on battery",
        "ac plugged",
        "plugged in",
        "charging",
        "power mode",
        "system mode",
        "живлення",
        "батаре",
        "питан",
    ]
    .iter()
    .any(|kw| combined.contains(kw))
}

/// Pure bounded anti-spam enqueue/coalesce logic for Channel 2 App & OS notifications.
///
/// Coalesces same-app alerts in place (suppressing bogus `+N` counters for state-replacement
/// utilities and exact duplicates), bounds visible items to `max_visible`, and caps
/// `pending_queue` to `MAX_PENDING_QUEUE` using drop-oldest flood protection.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_or_coalesce_app_banner_with_limit(
    items: &mut VecDeque<BannerItem>,
    pending_queue: &mut VecDeque<PendingAppBanner>,
    next_generation: &mut u64,
    id: u32,
    app_name: &str,
    aumid: &str,
    launch_arg: Option<&str>,
    category: NotificationCategory,
    title: &str,
    body: &str,
    thumbnail_rgba: Option<(u32, u32, Vec<u8>)>,
    start_y_dip: f32,
    axis: AnchorSlideAxis,
    reduced_motion: bool,
    now: Instant,
    max_visible: usize,
) -> bool {
    let clean_title = title.trim();
    let clean_body = body.trim();
    let clean_app = app_name.trim();
    if !validate_card_payload(clean_title, clean_body, false)
        && !validate_card_payload(clean_app, "", false)
    {
        DROPPED_INVALID_CARDS.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    let dwell = Duration::from_millis(category_dwell_ms(category));
    let clean_aumid = aumid.trim();
    let is_state_replacement = matches!(
        category,
        NotificationCategory::SystemUtility | NotificationCategory::MediaPlayer
    );

    // 1. Coalesce into an already-visible card for the same app/AUMID cleanly in place.
    if let Some(existing) = items.iter_mut().find(|it| {
        it.motion.state != CardLifecycleState::Exiting
            && ((!clean_app.is_empty() && it.app_name.eq_ignore_ascii_case(clean_app))
                || (!clean_aumid.is_empty() && it.aumid.eq_ignore_ascii_case(clean_aumid)))
    }) {
        let exact_dup = existing.title.eq_ignore_ascii_case(clean_title)
            && existing.body.eq_ignore_ascii_case(clean_body);
        *next_generation = next_generation.saturating_add(1).max(1);
        existing.generation = *next_generation;
        existing.id = id;
        existing.aumid = aumid.to_string();
        existing.launch_arg = launch_arg.map(|s| s.to_string());
        existing.title = clean_title.to_string();
        existing.body = clean_body.to_string();
        if let Some(th) = thumbnail_rgba {
            existing.thumbnail_rgba = Some(th);
            existing.thumbnail_bmp = None;
        }
        // Only increment `+N` unread counter for additive alerts (chats/mail/general), never for
        // exact duplicates or state-replacement utilities (e.g. PredatorSense AC/Battery switches).
        if !exact_dup && !is_state_replacement {
            existing.stack_count = existing.stack_count.saturating_add(1);
        }
        existing.remaining = dwell;
        existing.last_tick = now;
        existing.dirty = true;
        existing.motion.trigger_replace_pulse(reduced_motion);
        return true;
    }

    // 2. If visible stack is at capacity (`max_visible`), enqueue into bounded `pending_queue`.
    let cap = max_visible.clamp(1, MAX_VISIBLE_BANNERS);
    let live_visible = items
        .iter()
        .filter(|it| it.motion.state != CardLifecycleState::Exiting)
        .count();
    if live_visible >= cap {
        if let Some(q_existing) = pending_queue.iter_mut().find(|q| {
            (!clean_app.is_empty() && q.app_name.eq_ignore_ascii_case(clean_app))
                || (!clean_aumid.is_empty() && q.aumid.eq_ignore_ascii_case(clean_aumid))
        }) {
            let exact_dup = q_existing.title.eq_ignore_ascii_case(clean_title)
                && q_existing.body.eq_ignore_ascii_case(clean_body);
            q_existing.id = id;
            q_existing.aumid = aumid.to_string();
            q_existing.launch_arg = launch_arg.map(|s| s.to_string());
            q_existing.title = clean_title.to_string();
            q_existing.body = clean_body.to_string();
            if thumbnail_rgba.is_some() {
                q_existing.thumbnail_rgba = thumbnail_rgba;
            }
            if !exact_dup && !is_state_replacement {
                q_existing.stack_count = q_existing.stack_count.saturating_add(1);
            }
            return true;
        }
        while pending_queue.len() >= MAX_PENDING_QUEUE {
            // Drop-oldest flood protection.
            pending_queue.pop_front();
        }
        pending_queue.push_back(PendingAppBanner {
            id,
            app_name: clean_app.to_string(),
            aumid: aumid.to_string(),
            launch_arg: launch_arg.map(|s| s.to_string()),
            category,
            title: clean_title.to_string(),
            body: clean_body.to_string(),
            thumbnail_rgba,
            stack_count: 1,
        });
        return true;
    }

    // 3. Push directly into the visible stack in `Preparing` state until first painted frame succeeds.
    *next_generation = next_generation.saturating_add(1).max(1);
    items.push_front(BannerItem {
        generation: *next_generation,
        id,
        app_name: clean_app.to_string(),
        aumid: aumid.to_string(),
        launch_arg: launch_arg.map(|s| s.to_string()),
        category,
        title: clean_title.to_string(),
        body: clean_body.to_string(),
        thumbnail_rgba,
        thumbnail_bmp: None,
        remaining: dwell,
        last_tick: now,
        click_armed_at: now + CLICK_ARM_GRACE,
        motion: CardMotion::new_preparing(start_y_dip, axis, reduced_motion),
        pool_idx: None,
        painted_ready: false,
        dirty: true,
        stack_count: 1,
    });
    true
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn push_or_coalesce_app_banner(
    items: &mut VecDeque<BannerItem>,
    pending_queue: &mut VecDeque<PendingAppBanner>,
    next_generation: &mut u64,
    id: u32,
    app_name: &str,
    aumid: &str,
    launch_arg: Option<&str>,
    category: NotificationCategory,
    title: &str,
    body: &str,
    thumbnail_rgba: Option<(u32, u32, Vec<u8>)>,
    start_y_dip: f32,
    axis: AnchorSlideAxis,
    reduced_motion: bool,
    now: Instant,
) -> bool {
    push_or_coalesce_app_banner_with_limit(
        items,
        pending_queue,
        next_generation,
        id,
        app_name,
        aumid,
        launch_arg,
        category,
        title,
        body,
        thumbnail_rgba,
        start_y_dip,
        axis,
        reduced_motion,
        now,
        MAX_VISIBLE_BANNERS,
    )
}

pub(super) fn promote_pending_if_space(st: &mut BannerHost, now: Instant) -> bool {
    let reduced = !st.tokens.motion.enabled;
    let axis = anchor_slide_axis(st.position, st.rtl);
    let has_top_card = st
        .pinned_offer
        .as_ref()
        .is_some_and(|o| o.motion.state != CardLifecycleState::Exiting)
        || st
            .status_slot
            .as_ref()
            .is_some_and(|s| s.motion.state != CardLifecycleState::Exiting);
    let cap = max_visible_app_banners(st.position, has_top_card);
    let mut promoted = false;
    while !st.pending_queue.is_empty() {
        let live_visible = st
            .items
            .iter()
            .filter(|it| it.motion.state != CardLifecycleState::Exiting)
            .count();
        if live_visible >= cap {
            break;
        }
        let Some(next) = st.pending_queue.pop_front() else {
            break;
        };
        let dwell = Duration::from_millis(category_dwell_ms(next.category));
        let gen = next_gen(st);
        let mut preceding = 0.0_f32;
        if let Some(ref o) = st.pinned_offer {
            if o.motion.state != CardLifecycleState::Exiting {
                preceding += o.height_dip + BANNER_GAP_DIP;
            }
        }
        if let Some(ref s) = st.status_slot {
            if s.motion.state != CardLifecycleState::Exiting {
                preceding += s.height_dip + BANNER_GAP_DIP;
            }
        }
        let ch = card_h_dip(&st.tokens);
        let start_y = initial_slot_y_dip(st.position, st.h_dip, preceding, ch);
        st.items.push_back(BannerItem {
            generation: gen,
            id: next.id,
            app_name: next.app_name,
            aumid: next.aumid,
            launch_arg: next.launch_arg,
            category: next.category,
            title: next.title,
            body: next.body,
            thumbnail_rgba: next.thumbnail_rgba,
            thumbnail_bmp: None,
            remaining: dwell,
            last_tick: now,
            click_armed_at: now + CLICK_ARM_GRACE,
            motion: CardMotion::new_preparing(start_y, axis, reduced),
            pool_idx: None,
            painted_ready: false,
            dirty: true,
            stack_count: next.stack_count,
        });
        promoted = true;
    }
    promoted
}

pub(super) fn schedule_next_expiry_timer(st: &BannerHost) {
    // SAFETY: `st.hwnd` is an owned UI-thread window.
    unsafe {
        if st.fullscreen_hidden
            || st.session_locked
            || !has_any_card(st)
            || st.stack_hovered
            || st.capture.is_some()
        {
            let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
            return;
        }
        let mut earliest: Option<Duration> = None;
        let mut consider = |rem: Duration| {
            earliest = Some(match earliest {
                Some(cur) => cur.min(rem),
                None => rem,
            });
        };
        if let Some(ref o) = st.pinned_offer {
            if o.motion.state != CardLifecycleState::Exiting {
                consider(o.remaining);
            }
        }
        if let Some(ref s) = st.status_slot {
            if s.motion.state != CardLifecycleState::Exiting {
                consider(s.remaining);
            }
        }
        for it in &st.items {
            if it.motion.state != CardLifecycleState::Exiting {
                consider(it.remaining);
            }
        }
        if let Some(rem) = earliest {
            let ms = (rem.as_millis() as u32).clamp(40, 30_000);
            let _ = SetTimer(st.hwnd, TIMER_BANNER_TICK, ms, None);
        } else {
            let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
        }
    }
}
