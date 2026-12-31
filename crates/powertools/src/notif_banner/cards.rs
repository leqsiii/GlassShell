//! How the cards are drawn.

use super::*;

pub(super) fn draw_frosted_banner_shell(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    pal: &FloatingCardPalette,
    tokens: &DesignTokens,
    hover_t: f32,
) {
    let h = rect.bottom - rect.top;
    let r = radius.clamp(0.0, (h * 0.5).max(0.0));
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: r,
        radiusY: r,
    };
    let ctx = &surface.d2d_ctx;
    // SAFETY: Active D2D draw session inside `begin_frame_guard`.
    unsafe {
        if !tokens.effects.high_contrast {
            let sh_mult = if tokens.dark { 0.65 } else { 0.40 };
            let sh_a = (tokens.effects.shadow_opacity * sh_mult).clamp(0.0, 0.36);
            let reach = glass_gfx::theme::ShadowReach {
                side: 0.5,
                top: 1.4,
                bottom: 3.0,
            };
            glass_gfx::theme::draw_ambient_shadow(surface, rect, r, reach, sh_a, tokens);
        }
        if let Ok(fb) = surface.get_or_create_brush(pal.fill) {
            ctx.FillRoundedRectangle(&rr, &fb);
        }
        if hover_t > 0.01 && !tokens.effects.high_contrast {
            if let Ok(hb) = surface.get_or_create_brush(color_with_alpha(pal.hover_sheen, hover_t))
            {
                ctx.FillRoundedRectangle(&rr, &hb);
            }
        }
    }
    draw_specular_rim(surface, rect, r, tokens, 1.0);
    if hover_t > 0.01 {
        let border_col = if tokens.effects.high_contrast {
            pal.hover_border
        } else {
            color_with_alpha(pal.hover_border, hover_t)
        };
        if let Ok(bb) = surface.get_or_create_brush(border_col) {
            // SAFETY: Active D2D draw session inside `begin_frame_guard`.
            unsafe {
                ctx.DrawRoundedRectangle(&rr, &bb, 1.15, None);
            }
        }
    }
}

pub(crate) fn draw_status_kind_icon(
    surface: &GfxSurface,
    kind: StatusEventKind,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    title_hint: &str,
    level_muted: bool,
) {
    match kind {
        StatusEventKind::Bluetooth => {
            let l = title_hint.to_ascii_lowercase();
            if glass_win_shell::dongle_mice()
                .iter()
                .any(|m| m.name == title_hint)
            {
                let _ = draw_vec_mouse(surface, cx, cy, size, color);
            } else if (l.contains("airpods") && !l.contains("max")) || l.contains("buds") {
                let _ = draw_vec_earbuds(surface, cx, cy, size, color);
            } else if l.contains("airpods")
                || l.contains("headphone")
                || l.contains("earbud")
                || l.contains("headset")
                || l.contains("wh-")
                || l.contains("wf-")
            {
                let _ = draw_vec_headphones(surface, cx, cy, size, color);
            } else {
                let _ = draw_vec_bluetooth(surface, cx, cy, size, color);
            }
        }
        StatusEventKind::Power => {
            let l = title_hint.to_ascii_lowercase();
            if l.contains("energy")
                || l.contains("saver")
                || l.contains("енерго")
                || l.contains("энерго")
            {
                let _ = draw_vec_leaf(surface, cx, cy, size, color);
            } else {
                let _ = draw_vec_bolt(surface, cx, cy, size, color);
            }
        }
        StatusEventKind::Volume => {
            let l = title_hint.to_ascii_lowercase();
            let muted = level_muted
                || l.contains("mute")
                || l.split_whitespace().any(|word| word == "0%")
                || l.contains("вимкн")
                || l.contains("без звук")
                || l.contains("выкл");
            let _ = draw_vec_speaker(surface, cx, cy, size, color, muted);
        }
        StatusEventKind::Brightness => {
            let _ = draw_vec_sun(surface, cx, cy, size, color);
        }
        StatusEventKind::CapsLock | StatusEventKind::Layout => {
            let _ = draw_vec_keyboard(surface, cx, cy, size, color);
        }
        StatusEventKind::Network => {
            let _ = draw_vec_wifi(surface, cx, cy, size, color);
        }
        StatusEventKind::Timer => {
            let _ = draw_vec_timer(surface, cx, cy, size, color);
        }
        StatusEventKind::Clipboard => {
            let _ = draw_vec_copy(surface, cx, cy, size, color);
        }
        StatusEventKind::WindowAction | StatusEventKind::System => {
            let _ = draw_vec_glass_emblem(surface, cx, cy, size, color);
        }
    }
}

pub(super) fn draw_close_pill(
    surface: &GfxSurface,
    card: D2D_RECT_F,
    rtl: bool,
    hover_close: bool,
    tokens: &DesignTokens,
) {
    let cr = close_rect(card, rtl);
    let cx = (cr.left + cr.right) * 0.5;
    let cy = (cr.top + cr.bottom) * 0.5;
    let close_fill = if hover_close {
        tokens.control_pressed
    } else {
        tokens.surface_hover
    };
    // SAFETY: Active D2D draw session inside `begin_frame_guard`.
    unsafe {
        if let Ok(hb) = surface.get_or_create_brush(close_fill) {
            surface.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: tokens.radii.control,
                    radiusY: tokens.radii.control,
                },
                &hb,
            );
        }
        if let Ok(rb) = surface.get_or_create_brush(tokens.border) {
            surface.d2d_ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: tokens.radii.control,
                    radiusY: tokens.radii.control,
                },
                &rb,
                0.9,
                None,
            );
        }
    }
    let x_col = color_with_alpha(
        if hover_close {
            tokens.text
        } else {
            tokens.text_secondary
        },
        0.96,
    );
    let _ = draw_vec_close_x(surface, cx, cy, 10.0, x_col);
}

pub(super) fn draw_offer_card_into(
    surface: &GfxSurface,
    r: D2D_RECT_F,
    offer: &ActionOfferItem,
    pal: &FloatingCardPalette,
    t: &DesignTokens,
    rtl: bool,
) {
    let pad_x = t.space.md + 2.0;
    let ctx = &surface.d2d_ctx;
    draw_frosted_banner_shell(
        surface,
        r,
        pal.card_radius,
        pal,
        t,
        offer.motion.hover_t.value,
    );

    let badge_sz = 34.0;
    let badge_x = if rtl {
        r.right - pad_x - badge_sz
    } else {
        r.left + pad_x
    };
    let badge_y = r.top + 14.0;
    let badge_r = D2D_RECT_F {
        left: badge_x,
        top: badge_y,
        right: badge_x + badge_sz,
        bottom: badge_y + badge_sz,
    };
    let (badge_bg, badge_ink) = semantic_icon_badge_colors(SemanticBadgeTone::Accent, t);
    // SAFETY: Active D2D draw session inside `begin_frame_guard`.
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(badge_bg) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: badge_r,
                    radiusX: pal.badge_radius_card,
                    radiusY: pal.badge_radius_card,
                },
                &bb,
            );
        }
    }
    let _ = draw_vec_glass_emblem(
        surface,
        badge_x + badge_sz * 0.5,
        badge_y + badge_sz * 0.5,
        18.0,
        badge_ink,
    );

    let text_left = if rtl {
        r.left + pad_x + 26.0
    } else {
        badge_x + badge_sz + t.space.md
    };
    let text_right = if rtl {
        badge_x - t.space.md
    } else {
        r.right - pad_x - 26.0
    };
    if let (Ok(tf), Ok(tb)) = (
        surface.create_font_ex(
            t.typography.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            rtl,
        ),
        surface.get_or_create_brush(pal.title_ink),
    ) {
        let tr = D2D_RECT_F {
            left: text_left,
            top: r.top + 13.0,
            right: text_right.max(text_left + 12.0),
            bottom: r.top + 33.0,
        };
        surface.draw_text_wrapped_ellipsis(&offer.title, &tf, tr, &tb);
    }
    if !offer.subtitle.is_empty() {
        if let (Ok(bf), Ok(sb)) = (
            surface.create_font_ex(
                t.typography.secondary,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
            ),
            surface.get_or_create_brush(pal.secondary_ink),
        ) {
            let sr = D2D_RECT_F {
                left: text_left,
                top: r.top + 34.0,
                right: text_right.max(text_left + 12.0),
                bottom: r.top + 56.0,
            };
            surface.draw_text_wrapped_ellipsis(&offer.subtitle, &bf, sr, &sb);
        }
    }

    let has_later = !offer.later_label.is_empty();
    let (btn_r, later_r, _) = offer_button_rects(r, has_later, rtl, t);
    if has_later {
        draw_button(
            surface,
            later_r,
            &offer.later_label,
            ButtonVariant::Secondary,
            ControlState {
                hovered: offer.hover_later,
                pressed: offer.pressed_later,
                ..ControlState::default()
            },
            t,
            1.0,
            rtl,
        );
    }
    draw_button(
        surface,
        btn_r,
        &offer.action_label,
        ButtonVariant::Primary,
        ControlState {
            hovered: offer.hover_btn,
            pressed: offer.pressed_btn,
            ..ControlState::default()
        },
        t,
        1.0,
        rtl,
    );
    draw_close_pill(surface, r, rtl, offer.hover_close, t);
}

pub(super) fn draw_status_card_into(
    surface: &GfxSurface,
    r: D2D_RECT_F,
    status: &StatusBannerItem,
    pal: &FloatingCardPalette,
    t: &DesignTokens,
    rtl: bool,
    is_hov: bool,
) {
    let ctx = &surface.d2d_ctx;
    let h = r.bottom - r.top;
    let has_sub = !status.subtitle.is_empty() && !status.has_level_bar;
    let is_layout_pill =
        status.kind == StatusEventKind::Layout && !has_sub && !status.has_level_bar;
    let rad_s = if is_layout_pill {
        h * 0.5
    } else {
        pal.compact_radius.min(h * 0.5)
    };
    draw_frosted_banner_shell(
        surface,
        r,
        rad_s,
        pal,
        t,
        status.motion.hover_t.value * 0.65,
    );

    let badge_sz = if has_sub {
        STATUS_BADGE_TWOLINE_DIP
    } else if is_layout_pill {
        (h - 12.0).clamp(20.0, STATUS_BADGE_LAYOUT_DIP + 4.0)
    } else {
        STATUS_BADGE_COMPACT_DIP
    };
    // Concentric optical inset for sleek layout pill: `(h - badge_sz) * 0.5` matches top/bottom
    // and outer capsule radius (`outer_r - inset == inner_r`), giving textbook Liquid Glass balance.
    let pad_leading = if is_layout_pill {
        ((h - badge_sz) * 0.5).max(5.0)
    } else {
        t.space.md
    };
    let pad_trailing = t.space.md;
    let gap = if is_layout_pill { 7.5 } else { t.space.sm };
    let badge_rad = if has_sub {
        pal.badge_radius_card
    } else if is_layout_pill {
        badge_sz * 0.5
    } else {
        pal.badge_radius_compact
    };
    let badge_x = if rtl {
        r.right - pad_leading - badge_sz
    } else {
        r.left + pad_leading
    };
    let badge_cy = (r.top + r.bottom) * 0.5;
    let badge_y = badge_cy - badge_sz * 0.5;
    let badge_r = D2D_RECT_F {
        left: badge_x,
        top: badge_y,
        right: badge_x + badge_sz,
        bottom: badge_y + badge_sz,
    };
    let (badge_col, glyph_ink) = semantic_icon_badge_colors(status.tone, t);
    let badge_rr = D2D1_ROUNDED_RECT {
        rect: badge_r,
        radiusX: badge_rad,
        radiusY: badge_rad,
    };
    // SAFETY: Active D2D draw session inside `begin_frame_guard`.
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(badge_col) {
            ctx.FillRoundedRectangle(&badge_rr, &bb);
        }
        if matches!(status.tone, SemanticBadgeTone::Neutral) && !t.effects.high_contrast {
            let rim_col = color_with_alpha(t.border, if t.dark { 0.55 } else { 0.45 });
            if let Ok(rb) = surface.get_or_create_brush(rim_col) {
                ctx.DrawRoundedRectangle(&badge_rr, &rb, 0.75, None);
            }
        }
    }
    let icon_sz = if is_layout_pill {
        (badge_sz * 0.60).clamp(12.0, 15.0)
    } else {
        (badge_sz * 0.54).clamp(13.0, 17.5)
    };
    draw_status_kind_icon(
        surface,
        status.kind,
        badge_x + badge_sz * 0.5,
        badge_cy,
        icon_sz,
        glyph_ink,
        &status.title,
        status.level_muted,
    );

    let pad_x = pad_leading;

    if status.has_level_bar {
        let lvl = if status.level_muted {
            0.0
        } else {
            status.level_s.value.clamp(0.0, 1.0)
        };
        let pct = (status.level_s.target.clamp(0.0, 1.0) * 100.0).round() as u8;
        let pct_txt = if status.level_muted {
            if status.title.is_empty() || status.title.ends_with('%') {
                "0%".to_string()
            } else {
                status.title.clone()
            }
        } else {
            format!("{pct}%")
        };

        let track_y = badge_cy - LEVEL_BAR_H_DIP * 0.5;
        // The bar gives way, never the number.
        let value_w =
            super::host::level_value_width_dip(surface, t, &pct_txt).unwrap_or(36.0 * t.text_scale);
        let (bar_left, bar_right, val_rect) = if rtl {
            let br = badge_x - gap;
            let bl = (br - LEVEL_BAR_W_DIP).max(r.left + pad_x + value_w + gap);
            let vr = D2D_RECT_F {
                left: r.left + pad_x,
                top: r.top + 6.0,
                right: (bl - gap).max(r.left + pad_x + 12.0),
                bottom: r.bottom - 6.0,
            };
            (bl, br, vr)
        } else {
            let bl = badge_x + badge_sz + gap;
            let br = (bl + LEVEL_BAR_W_DIP).min(r.right - pad_x - value_w - gap);
            let vr = D2D_RECT_F {
                left: br + gap,
                top: r.top + 6.0,
                right: (r.right - pad_x).max(br + gap + 12.0),
                bottom: r.bottom - 6.0,
            };
            (bl, br, vr)
        };

        let track_r = D2D_RECT_F {
            left: bar_left,
            top: track_y,
            right: bar_right.max(bar_left + 12.0),
            bottom: track_y + LEVEL_BAR_H_DIP,
        };
        let track_rad = LEVEL_BAR_H_DIP * 0.5;
        // SAFETY: Active D2D draw session inside `begin_frame_guard`.
        unsafe {
            if let Ok(tb) = surface.get_or_create_brush(pal.track_bg) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: track_r,
                        radiusX: track_rad,
                        radiusY: track_rad,
                    },
                    &tb,
                );
            }
            let fill_w = (track_r.right - track_r.left) * lvl;
            if fill_w >= 1.5 {
                let fill_r = if rtl {
                    D2D_RECT_F {
                        left: track_r.right - fill_w,
                        top: track_r.top,
                        right: track_r.right,
                        bottom: track_r.bottom,
                    }
                } else {
                    D2D_RECT_F {
                        left: track_r.left,
                        top: track_r.top,
                        right: track_r.left + fill_w,
                        bottom: track_r.bottom,
                    }
                };
                if let Ok(fb) = surface.get_or_create_brush(badge_col) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: fill_r,
                            radiusX: track_rad,
                            radiusY: track_rad,
                        },
                        &fb,
                    );
                }
            }
        }
        surface.draw_tabular_line(
            &pct_txt,
            t.typography.numeric,
            FontWeight::SemiBold,
            if rtl {
                TextAlign::Leading
            } else {
                TextAlign::Trailing
            },
            false,
            val_rect,
            pal.title_ink,
        );
        return;
    }

    let close_pad = if is_hov && (r.right - r.left) >= 132.0 {
        22.0
    } else {
        0.0
    };
    let text_left = if rtl {
        r.left + pad_trailing + close_pad
    } else {
        badge_x + badge_sz + gap
    };
    let text_right = if rtl {
        badge_x - gap
    } else {
        r.right - pad_trailing - close_pad
    };
    let cf = status.motion.content_fade.value.clamp(0.0, 1.0);
    let title_font = surface.create_font_ex(
        t.typography.body,
        FontWeight::SemiBold,
        TextAlign::Leading,
        rtl,
    );
    let body_font = surface.create_font_ex(
        t.typography.secondary,
        FontWeight::Regular,
        TextAlign::Leading,
        rtl,
    );

    if cf < 0.96 {
        if let Some(ref prev_t) = status.prev_title {
            let old_a = (1.0 - cf).clamp(0.0, 1.0);
            if old_a > 0.02 {
                let prev_has_sub = status
                    .prev_subtitle
                    .as_ref()
                    .map(|s| !s.is_empty())
                    .unwrap_or(false);
                if let (Ok(ref tf), Ok(tb)) = (
                    &title_font,
                    surface.get_or_create_brush(color_with_alpha(pal.title_ink, old_a)),
                ) {
                    if prev_has_sub {
                        let tr = D2D_RECT_F {
                            left: text_left,
                            top: (badge_cy - 17.5).max(r.top + 4.0),
                            right: text_right.max(text_left + 10.0),
                            bottom: badge_cy + 1.0,
                        };
                        surface.draw_text_single_line_centered_ellipsis(prev_t, tf, tr, &tb);
                    } else {
                        let tr = D2D_RECT_F {
                            left: text_left,
                            top: r.top,
                            right: text_right.max(text_left + 10.0),
                            bottom: r.bottom,
                        };
                        surface.draw_text_single_line_centered_ellipsis(prev_t, tf, tr, &tb);
                    }
                }
            }
        }
    }

    if let (Ok(ref tf), Ok(tb)) = (
        &title_font,
        surface.get_or_create_brush(color_with_alpha(pal.title_ink, cf)),
    ) {
        if has_sub {
            let tr = D2D_RECT_F {
                left: text_left,
                top: (badge_cy - 17.5).max(r.top + 4.0),
                right: text_right.max(text_left + 10.0),
                bottom: badge_cy + 1.0,
            };
            surface.draw_text_single_line_centered_ellipsis(&status.title, tf, tr, &tb);
        } else {
            let tr = D2D_RECT_F {
                left: text_left,
                top: r.top,
                right: text_right.max(text_left + 10.0),
                bottom: r.bottom,
            };
            surface.draw_text_single_line_centered_ellipsis(&status.title, tf, tr, &tb);
        }
    }
    if has_sub {
        if let (Ok(ref bf), Ok(sb)) = (
            &body_font,
            surface.get_or_create_brush(color_with_alpha(pal.secondary_ink, cf)),
        ) {
            let sr = D2D_RECT_F {
                left: text_left,
                top: badge_cy + 0.5,
                right: text_right.max(text_left + 10.0),
                bottom: (badge_cy + 17.5).min(r.bottom - 4.0),
            };
            surface.draw_text_single_line_centered_ellipsis(&status.subtitle, bf, sr, &sb);
        }
    }
    if is_hov && (r.right - r.left) >= 132.0 {
        draw_close_pill(surface, r, rtl, status.hover_close, t);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_app_card_into(
    surface: &GfxSurface,
    r: D2D_RECT_F,
    item: &mut BannerItem,
    pal: &FloatingCardPalette,
    t: &DesignTokens,
    rtl: bool,
    lang: UiLang,
    is_hov: bool,
    hover_close: bool,
) {
    if item.thumbnail_bmp.is_none() {
        if let Some((w, h, ref rgba)) = item.thumbnail_rgba {
            if let Some(bgra) = rgba_to_bgra_premul(w, h, rgba) {
                item.thumbnail_bmp = surface.create_icon_bitmap(w, h, &bgra).ok();
            }
        }
    }
    let ctx = &surface.d2d_ctx;
    let ts = t.text_scale.clamp(0.92, 1.25);
    let pad_x = t.space.md + 1.0;
    let pad_y = 10.0_f32;

    draw_frosted_banner_shell(
        surface,
        r,
        pal.card_radius,
        pal,
        t,
        item.motion.hover_t.value,
    );

    let badge_sz = BADGE_SIZE_DIP;
    let badge_x = if rtl {
        r.right - pad_x - badge_sz
    } else {
        r.left + pad_x
    };
    let badge_cy = (r.top + r.bottom) * 0.5;
    let badge_y = badge_cy - badge_sz * 0.5;
    let badge_r = D2D_RECT_F {
        left: badge_x,
        top: badge_y,
        right: badge_x + badge_sz,
        bottom: badge_y + badge_sz,
    };
    let badge_rr = D2D1_ROUNDED_RECT {
        rect: badge_r,
        radiusX: pal.badge_radius_card,
        radiusY: pal.badge_radius_card,
    };

    // SAFETY: Active D2D draw session inside `begin_frame_guard`.
    unsafe {
        if let Some(ref bmp) = item.thumbnail_bmp {
            ctx.DrawBitmap(
                &bmp.bitmap,
                Some(&badge_r),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        } else {
            let (badge_col, badge_ink) = app_badge_color(&item.app_name, item.category, t);
            if let Ok(bb) = surface.get_or_create_brush(badge_col) {
                ctx.FillRoundedRectangle(&badge_rr, &bb);
            }
            let initial: String = item
                .app_name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "G".to_string());
            if let (Ok(init_f), Ok(wb)) = (
                surface.create_font_ex(
                    glass_core::T_TITLE,
                    FontWeight::Bold,
                    TextAlign::Center,
                    false,
                ),
                surface.get_or_create_brush(badge_ink),
            ) {
                let iw: Vec<u16> = initial.encode_utf16().collect();
                ctx.DrawText(
                    &iw,
                    &init_f,
                    &badge_r,
                    &wb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }

    let close_pad = if is_hov { 24.0 } else { 0.0 };
    let ts_w = 34.0;
    let extra_pill_w = if item.stack_count > 1 { 28.0 } else { 0.0 };
    let text_gap = 10.0_f32;
    let text_left = if rtl {
        r.left + pad_x + close_pad + ts_w + extra_pill_w + 6.0
    } else {
        badge_x + badge_sz + text_gap
    };
    let text_right = if rtl {
        badge_x - text_gap
    } else {
        r.right - pad_x - close_pad - ts_w - extra_pill_w - 6.0
    };
    let body_line = if item.body.is_empty() {
        item.app_name.as_str()
    } else {
        item.body.as_str()
    };
    let body_left = if rtl {
        r.left + pad_x
    } else {
        badge_x + badge_sz + text_gap
    };
    let body_right = if rtl {
        badge_x - text_gap
    } else {
        r.right - pad_x
    };
    let body_w_avail = (body_right - body_left).max(12.0);
    let body_font = surface.create_font_ex(
        (t.typography.secondary + 0.3).clamp(11.5, 14.5),
        FontWeight::Regular,
        TextAlign::Leading,
        rtl,
    );
    let body_single_line = body_font
        .as_ref()
        .ok()
        .map(|bf| surface.measure_text_width(body_line, bf) <= body_w_avail + 1.0)
        .unwrap_or(false);
    let title_h = (18.5 * ts).round();
    let title_top = if body_single_line {
        (badge_cy - title_h - 0.5).max(r.top + pad_y)
    } else {
        r.top + pad_y
    };
    let title_bot = title_top + title_h;
    let body_top = title_bot + 2.0;
    let heading = if item.title.is_empty() {
        item.app_name.as_str()
    } else {
        item.title.as_str()
    };

    if let (Ok(tf), Ok(tb)) = (
        surface.create_font_ex(
            (t.typography.body + 0.2).clamp(12.8, 16.0),
            FontWeight::SemiBold,
            TextAlign::Leading,
            rtl,
        ),
        surface.get_or_create_brush(pal.title_ink),
    ) {
        surface.draw_text_single_line_centered_ellipsis(
            heading,
            &tf,
            D2D_RECT_F {
                left: text_left,
                top: title_top,
                right: text_right.max(text_left + 12.0),
                bottom: title_bot,
            },
            &tb,
        );
    }

    let ts_rect = if rtl {
        D2D_RECT_F {
            left: r.left + pad_x + close_pad,
            top: title_top,
            right: r.left + pad_x + close_pad + ts_w,
            bottom: title_bot,
        }
    } else {
        D2D_RECT_F {
            left: r.right - pad_x - close_pad - ts_w,
            top: title_top,
            right: r.right - pad_x - close_pad,
            bottom: title_bot,
        }
    };
    surface.draw_tabular_line(
        localized_now_label(lang),
        t.typography.caption,
        FontWeight::Regular,
        if rtl {
            TextAlign::Leading
        } else {
            TextAlign::Trailing
        },
        false,
        ts_rect,
        pal.meta_ink,
    );

    if item.stack_count > 1 {
        let lbl = format!("+{}", item.stack_count - 1);
        let pr = if rtl {
            D2D_RECT_F {
                left: ts_rect.right + 4.0,
                top: title_top + 1.0,
                right: ts_rect.right + 26.0,
                bottom: title_top + 16.5,
            }
        } else {
            D2D_RECT_F {
                left: ts_rect.left - 26.0,
                top: title_top + 1.0,
                right: ts_rect.left - 4.0,
                bottom: title_top + 16.5,
            }
        };
        // SAFETY: Active D2D draw session inside `begin_frame_guard`.
        unsafe {
            if let Ok(pb) = surface.get_or_create_brush(t.pill_glass_bg) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: pr,
                        radiusX: (pr.bottom - pr.top) * 0.5,
                        radiusY: (pr.bottom - pr.top) * 0.5,
                    },
                    &pb,
                );
            }
        }
        surface.draw_tabular_line(
            &lbl,
            t.typography.badge,
            FontWeight::SemiBold,
            TextAlign::Center,
            false,
            pr,
            pal.secondary_ink,
        );
    }

    if let (Ok(ref bf), Ok(sb)) = (&body_font, surface.get_or_create_brush(pal.secondary_ink)) {
        let body_rect = D2D_RECT_F {
            left: body_left,
            top: body_top,
            right: body_right.max(body_left + 12.0),
            bottom: (r.bottom - pad_y + 2.0).max(body_top + 14.0),
        };
        if body_single_line {
            surface.draw_text_single_line_centered_ellipsis(
                body_line,
                bf,
                D2D_RECT_F {
                    bottom: (body_top + (17.5 * ts).round()).min(body_rect.bottom),
                    ..body_rect
                },
                &sb,
            );
        } else {
            surface.draw_text_wrapped_ellipsis(body_line, bf, body_rect, &sb);
        }
    }

    if is_hov {
        draw_close_pill(surface, r, rtl, hover_close, t);
    }
}
