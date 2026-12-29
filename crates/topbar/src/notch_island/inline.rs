//! Layout and cards of the resting Island.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct InlineIslandSlotWidths {
    pub mic: f32,
    pub cam: f32,
    pub media: f32,
    pub timer: f32,
    pub transfer: f32,
    pub layout_badge: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct InlineIslandLayout {
    pub pill_rect: D2D_RECT_F,
    pub pill_w: f32,
    pub pill_h: f32,
    pub has_indicators: bool,
    pub mic: Option<D2D_RECT_F>,
    pub cam: Option<D2D_RECT_F>,
    pub media: Option<D2D_RECT_F>,
    pub timer: Option<D2D_RECT_F>,
    pub transfer: Option<D2D_RECT_F>,
    pub layout_badge: Option<D2D_RECT_F>,
    pub content_left: f32,
    pub content_right: f32,
}

/// Computes symmetric capsule width for the inline Top Bar Island trigger.
pub(crate) fn compute_inline_capsule_width(bar_h_dip: f32, slots: InlineIslandSlotWidths) -> f32 {
    let s = (bar_h_dip / 28.0).clamp(0.82, 1.35);
    let pad_x = 6.0 * s;
    let gap = 4.0 * s;
    let ws = [
        slots.mic,
        slots.cam,
        slots.media,
        slots.timer,
        slots.transfer,
        slots.layout_badge,
    ];
    let mut count = 0usize;
    let mut sum = 0.0_f32;
    for w in ws {
        if w > 0.01 {
            sum += w;
            count += 1;
        }
    }
    if count == 0 {
        28.0 * s
    } else {
        let group_w = sum + gap * (count.saturating_sub(1) as f32);
        (group_w + pad_x * 2.0).max(32.0 * s)
    }
}

/// Lays out all active inline Top Bar Island slots strictly symmetrically inside the outer capsule
/// (`|left_pad - right_pad| <= 0.5 DIP`, `|top_pad - bottom_pad| <= 0.5 DIP`, honoring `rtl`).
pub(crate) fn layout_inline_island_slots(
    anchor_x: f32,
    avail_w: f32,
    bar_h_dip: f32,
    rtl: bool,
    slots: InlineIslandSlotWidths,
) -> InlineIslandLayout {
    let s = (bar_h_dip / 28.0).clamp(0.82, 1.35);
    let pad_x = 6.0 * s;
    let gap = 4.0 * s;
    let raw_ws = [
        slots.mic,
        slots.cam,
        slots.media,
        slots.timer,
        slots.transfer,
        slots.layout_badge,
    ];
    let mut count = 0usize;
    let mut sum = 0.0_f32;
    for w in raw_ws {
        if w > 0.01 {
            sum += w;
            count += 1;
        }
    }
    let has_indicators = count > 0;
    let need_w = compute_inline_capsule_width(bar_h_dip, slots);
    let pill_w = need_w.min(avail_w.max(0.0));
    let pill_h = if has_indicators {
        (18.0 * s).min((bar_h_dip - 4.0).max(12.0))
    } else {
        (14.0 * s).min((bar_h_dip - 6.0).max(10.0))
    };
    let cy = bar_h_dip * 0.5;
    let (left, right) = if rtl {
        (anchor_x - pill_w, anchor_x)
    } else {
        (anchor_x, anchor_x + pill_w)
    };
    let pill_rect = D2D_RECT_F {
        left,
        top: cy - pill_h * 0.5,
        right,
        bottom: cy + pill_h * 0.5,
    };
    if !has_indicators {
        let mid = (left + right) * 0.5;
        return InlineIslandLayout {
            pill_rect,
            pill_w,
            pill_h,
            has_indicators: false,
            mic: None,
            cam: None,
            media: None,
            timer: None,
            transfer: None,
            layout_badge: None,
            content_left: mid,
            content_right: mid,
        };
    }
    let inner_max = (pill_w - pad_x * 2.0).max(0.0);
    let raw_group = sum + gap * (count.saturating_sub(1) as f32);
    let shrink = if raw_group > inner_max && raw_group > 0.01 {
        inner_max / raw_group
    } else {
        1.0
    };
    let eff_gap = gap * shrink;
    let eff_ws = raw_ws.map(|w| if w > 0.01 { w * shrink } else { 0.0 });
    let eff_sum: f32 = eff_ws.iter().sum();
    let group_w = eff_sum + eff_gap * (count.saturating_sub(1) as f32);
    let content_left = left + (pill_w - group_w) * 0.5;
    let content_right = content_left + group_w;
    let heights = [
        6.0 * s,
        6.0 * s,
        12.0 * s,
        (pill_h - 2.0).max(10.0),
        10.0 * s,
        13.6 * s,
    ];
    let mut rects: [Option<D2D_RECT_F>; 6] = [None; 6];
    let mut cursor = if rtl { content_right } else { content_left };
    for i in 0..6 {
        let w = eff_ws[i];
        if w <= 0.01 {
            continue;
        }
        let sh = heights[i].min(pill_h - 2.0).max(4.0);
        let (sl, sr) = if rtl {
            (cursor - w, cursor)
        } else {
            (cursor, cursor + w)
        };
        rects[i] = Some(D2D_RECT_F {
            left: sl,
            top: cy - sh * 0.5,
            right: sr,
            bottom: cy + sh * 0.5,
        });
        cursor = if rtl { sl - eff_gap } else { sr + eff_gap };
    }
    InlineIslandLayout {
        pill_rect,
        pill_w,
        pill_h,
        has_indicators: true,
        mic: rects[0],
        cam: rects[1],
        media: rects[2],
        timer: rects[3],
        transfer: rects[4],
        layout_badge: rects[5],
        content_left,
        content_right,
    }
}

pub(crate) fn safe_layout_badge_width(s: f32, layout_t: f32, avail_w: f32) -> Option<f32> {
    if !s.is_finite() || s <= 0.0 || !layout_t.is_finite() || layout_t <= 0.04 {
        return None;
    }
    if !avail_w.is_finite() || avail_w < 8.0 * s {
        return None;
    }
    let min_w = (10.0 * s).min(avail_w);
    let bw = (30.0 * s * layout_t).clamp(min_w, avail_w);
    if bw >= 14.0 * s {
        Some(bw)
    } else {
        None
    }
}

pub(crate) unsafe fn draw_layout_inline_badge(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    code: &str,
    alpha: f32,
    accent: D2D1_COLOR_F,
    ts: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.03 || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let Some(clean) = sanitize_layout_tag(code) else {
        return;
    };
    // Single-shell design: draw crisp centered tag text directly inside the host capsule
    // without nesting a second filled rounded pill inside it.
    draw_text_solid(
        surface,
        &clean,
        (glass_core::T_CAPTION * ts).clamp(8.8, 12.5),
        FontWeight::Bold,
        TextAlign::Center,
        false,
        rect,
        color_with_alpha(accent, a),
    );
}

/// Connected devices as icon and charge pairs.
pub(crate) fn connected_chips(
    devices: &[IslandBluetoothCard],
) -> Vec<(glass_core::DeviceGlyph, Option<u8>)> {
    devices
        .iter()
        .filter(|d| d.connected)
        .map(|d| (d.glyph, d.battery_pct))
        .collect()
}

/// Size of a status toast: taller when it carries a preview line.
pub(crate) fn toast_size(toast: &IslandToast) -> (f32, f32) {
    if toast.subtitle.is_empty() {
        (272.0, 40.0)
    } else {
        (320.0, 52.0)
    }
}

/// Icon at the leading edge, then the title, with the preview line under it when there is one.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_inline_toast(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    toast: &IslandToast,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    let mid = (rect.top + rect.bottom) * 0.5;
    let ix = if rtl {
        rect.right - 20.0
    } else {
        rect.left + 20.0
    };
    draw_status_icon(surface, toast.kind, (ix, mid), 16.5, accent, &toast.title);
    let two_lines = !toast.subtitle.is_empty();
    // One line stays centred on the pill, so the icon's room is kept on both sides.
    let (left, right, align) = if !two_lines {
        (rect.left + 36.0, rect.right - 36.0, TextAlign::Center)
    } else if rtl {
        (rect.left + 14.0, rect.right - 38.0, TextAlign::Leading)
    } else {
        (rect.left + 38.0, rect.right - 14.0, TextAlign::Leading)
    };
    let row = |top: f32, bottom: f32| D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    };
    draw_text_solid(
        surface,
        &toast.title,
        (glass_core::T_SECONDARY * ts).min(13.5),
        FontWeight::SemiBold,
        align,
        rtl,
        if two_lines {
            row(rect.top + 4.0, mid + 1.0)
        } else {
            row(rect.top, rect.bottom)
        },
        fg_primary,
    );
    if two_lines {
        draw_text_solid(
            surface,
            &toast.subtitle,
            (glass_core::T_CAPTION * ts).min(12.5),
            FontWeight::Medium,
            align,
            rtl,
            row(mid, rect.bottom - 4.0),
            fg_secondary,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_inline_bt_card(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    card: &IslandBluetoothCard,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    // Single outer Liquid Glass toast shell — never draw a nested filled card inside the pill.
    let tint = if card.connected { accent } else { fg_secondary };
    let ix = if rtl {
        rect.right - 18.0
    } else {
        rect.left + 18.0
    };
    let pods = card.pods.filter(|_| card.connected);
    let mid = (rect.top + rect.bottom) * 0.5;
    let _ = draw_device_glyph(surface, ix, mid, 16.5, tint, card.glyph);
    let badge_w = match &pods {
        Some(p) => pods_gauges_width(p) + 6.0,
        None if card.battery_pct.is_some() => 42.0,
        None => 0.0,
    };
    let (tl, tr) = if rtl {
        (rect.left + badge_w + 8.0, rect.right - 34.0)
    } else {
        (rect.left + 34.0, rect.right - badge_w - 8.0)
    };
    draw_text_solid(
        surface,
        &card.name,
        (glass_core::T_SECONDARY * ts).min(13.5),
        FontWeight::SemiBold,
        TextAlign::Leading,
        rtl,
        D2D_RECT_F {
            left: tl,
            top: rect.top + 3.0,
            right: tr,
            bottom: (rect.top + rect.bottom) * 0.5 + 1.0,
        },
        fg_primary,
    );
    draw_text_solid(
        surface,
        if card.connected {
            lang.t("island.bt_connected")
        } else {
            lang.t("island.bt_disconnected")
        },
        (glass_core::T_CAPTION * ts).min(12.5),
        FontWeight::Medium,
        TextAlign::Leading,
        rtl,
        D2D_RECT_F {
            left: tl,
            top: (rect.top + rect.bottom) * 0.5 - 1.0,
            right: tr,
            bottom: rect.bottom - 3.0,
        },
        if card.connected {
            tokens.success
        } else {
            fg_secondary
        },
    );
    if let Some(p) = &pods {
        let left = if rtl {
            rect.left + 4.0
        } else {
            rect.right - pods_gauges_width(p) - 4.0
        };
        draw_pods_gauges(surface, left, mid, p, tokens, fg_primary, ts);
    } else if let Some(pct) = card.battery_pct {
        let cy = (rect.top + rect.bottom) * 0.5;
        let rcx = if rtl {
            rect.left + 20.0
        } else {
            rect.right - 20.0
        };
        let track_col = if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.14,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.14,
            }
        };
        let ring_col = if pct <= 20 {
            tokens.danger
        } else if card.connected {
            tokens.success
        } else {
            accent
        };
        let _ = draw_vec_progress_ring(
            surface,
            rcx,
            cy,
            10.0,
            (pct as f32 / 100.0).clamp(0.0, 1.0),
            2.2,
            track_col,
            ring_col,
        );
        surface.draw_tabular_line(
            &format!("{pct}%"),
            (7.4 * ts).clamp(6.8, 8.8),
            FontWeight::SemiBold,
            TextAlign::Center,
            false,
            D2D_RECT_F {
                left: rcx - 12.0,
                top: cy - 6.0,
                right: rcx + 12.0,
                bottom: cy + 6.0,
            },
            fg_primary,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_inline_power_card(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    card: &IslandPowerCard,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    let col = if card.charging || card.ac_online {
        tokens.success
    } else if card.battery_pct <= 20 {
        tokens.danger
    } else {
        accent
    };
    let ix = if rtl {
        rect.right - 18.0
    } else {
        rect.left + 18.0
    };
    if card.charging || card.ac_online {
        let _ = draw_vec_bolt(surface, ix, (rect.top + rect.bottom) * 0.5, 16.0, col);
    } else {
        let _ = draw_vec_battery_glyph(surface, ix, (rect.top + rect.bottom) * 0.5, 17.0, col);
    }
    let lbl = if card.charging || card.ac_online {
        lang.t("island.charging")
    } else {
        lang.t("island.on_battery")
    };
    let (tl, tr) = if rtl {
        (rect.left + 44.0, rect.right - 34.0)
    } else {
        (rect.left + 34.0, rect.right - 44.0)
    };
    draw_text_solid(
        surface,
        lbl,
        (glass_core::T_SECONDARY * ts).min(13.5),
        FontWeight::SemiBold,
        TextAlign::Leading,
        rtl,
        D2D_RECT_F {
            left: tl,
            top: rect.top,
            right: tr,
            bottom: rect.bottom,
        },
        fg_primary,
    );
    surface.draw_tabular_line(
        &format!("{}%", card.battery_pct),
        (glass_core::T_SECONDARY * ts).min(13.5),
        FontWeight::Bold,
        if rtl {
            TextAlign::Leading
        } else {
            TextAlign::Trailing
        },
        rtl,
        D2D_RECT_F {
            left: if rtl { rect.left + 8.0 } else { tr },
            top: rect.top,
            right: if rtl { tl } else { rect.right - 8.0 },
            bottom: rect.bottom,
        },
        if card.ac_online || card.battery_pct > 20 {
            col
        } else {
            fg_secondary
        },
    );
}

/// Draws a compact volume or brightness level bar with icon and tabular percentage
/// using shared GlassShell design tokens (matched to Control Center and Glass Banners).
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_inline_level_card(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    card: &IslandLevelCard,
    animated_level: f32,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    let ctx = &surface.d2d_ctx;
    let pal = floating_card_palette(tokens);
    let cy = (rect.top + rect.bottom) * 0.5;
    let icon_col = if card.muted {
        tokens.danger
    } else if card.is_brightness {
        tokens.warning
    } else {
        accent
    };
    let ix = if rtl {
        rect.right - 14.0
    } else {
        rect.left + 14.0
    };
    if card.is_brightness {
        let _ = draw_vec_sun(surface, ix, cy, 16.0, icon_col);
    } else {
        let _ = draw_vec_speaker(surface, ix, cy, 16.0, icon_col, card.muted);
    }
    let pct_w = 42.0_f32;
    let (bar_l, bar_r, pct_l, pct_r) = if rtl {
        (
            rect.left + pct_w + 8.0,
            rect.right - 30.0,
            rect.left + 2.0,
            rect.left + pct_w,
        )
    } else {
        (
            rect.left + 30.0,
            rect.right - pct_w - 8.0,
            rect.right - pct_w,
            rect.right - 2.0,
        )
    };
    let bar_h = 6.0_f32;
    let bar_rect = D2D_RECT_F {
        left: bar_l,
        top: cy - bar_h * 0.5,
        right: bar_r.max(bar_l + 24.0),
        bottom: cy + bar_h * 0.5,
    };
    let rr = D2D1_ROUNDED_RECT {
        rect: bar_rect,
        radiusX: bar_h * 0.5,
        radiusY: bar_h * 0.5,
    };
    if let Ok(tb) = surface.get_or_create_brush(pal.track_bg) {
        ctx.FillRoundedRectangle(&rr, &tb);
    }
    let frac = if card.muted {
        0.0
    } else {
        animated_level.clamp(0.0, 1.0)
    };
    if frac > 0.005 {
        let fill_w = ((bar_rect.right - bar_rect.left) * frac).max(bar_h);
        let fill_rect = if rtl {
            D2D_RECT_F {
                left: (bar_rect.right - fill_w).max(bar_rect.left),
                ..bar_rect
            }
        } else {
            D2D_RECT_F {
                right: (bar_rect.left + fill_w).min(bar_rect.right),
                ..bar_rect
            }
        };
        if let Ok(fb) = surface.get_or_create_brush(icon_col) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: fill_rect,
                    radiusX: bar_h * 0.5,
                    radiusY: bar_h * 0.5,
                },
                &fb,
            );
        }
    }
    let val_txt = if card.muted && !card.label.trim().is_empty() {
        card.label.clone()
    } else {
        format!("{}%", (card.level.clamp(0.0, 1.0) * 100.0).round() as u8)
    };
    surface.draw_tabular_line(
        &val_txt,
        (glass_core::T_SECONDARY * ts).min(13.5),
        FontWeight::SemiBold,
        if rtl {
            TextAlign::Leading
        } else {
            TextAlign::Trailing
        },
        rtl,
        D2D_RECT_F {
            left: pct_l,
            top: rect.top,
            right: pct_r,
            bottom: rect.bottom,
        },
        if card.muted { icon_col } else { fg_primary },
    );
}
