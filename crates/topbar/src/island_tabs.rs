//! Tabs that look and work the same in the TopBar notch and the standalone Glass Island.

use crate::island_common::{draw_text_solid, fmt_mmss, IslandPaint};
use crate::notch_island::{
    connected_chips, draw_dashed_drop_zone, draw_flat_transfer_strip, draw_quick_action_glyph,
    draw_shelf_file_badge, mic_action_button_label_key, NotchHitAction,
};
use glass_gfx::{
    color_with_alpha, draw_device_chips, draw_device_glyph, draw_inset_row_divider,
    draw_specular_rim, draw_vec_battery_glyph, draw_vec_close_x, draw_vec_media_next,
    draw_vec_media_pause, draw_vec_media_play, draw_vec_media_prev, draw_vec_mic, draw_vec_mic_off,
    draw_vec_repeat, draw_vec_reset_ccw, draw_vec_shuffle, draw_vec_timer, ControlLight,
    FontWeight, IconBitmap, TextAlign,
};
use glass_powertools::{
    IslandBluetoothCard, IslandShelfItem, IslandTimerSnapshot, IslandTransferSnapshot,
};
use glass_win_shell::{
    format_media_duration, format_transfer_bytes, MediaRepeatMode, MediaTrackInfo,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT,
};

/// What both tabs read from the Island that shows them.
pub(crate) struct TabState<'a> {
    pub(crate) light: &'a dyn Fn(NotchHitAction) -> ControlLight,
    pub(crate) hover_action: Option<NotchHitAction>,
    pub(crate) bt_devices: &'a [IslandBluetoothCard],
    /// `None` also when transfers are turned off.
    pub(crate) transfer: Option<&'a IslandTransferSnapshot>,
    pub(crate) transfer_progress: f32,
}

/// Bluetooth device, timer or battery, microphone and the running transfer.
///
/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_devices_tab(
    paint: &IslandPaint,
    body_r: D2D_RECT_F,
    state: &TabState,
    timer: Option<&IslandTimerSnapshot>,
    battery: Option<(u8, bool)>,
    mic_muted: bool,
    hits: &mut Vec<(D2D_RECT_F, NotchHitAction)>,
) {
    let IslandPaint {
        glass_hover,
        glass_idle,
        fg_secondary,
        fg_primary,
        ts,
        rtl,
        lang,
        surface,
        tokens,
        ..
    } = *paint;
    let ctx = &paint.surface.d2d_ctx;
    let row_h = 44.0;
    let draw_row_badge = |cx_b: f32, cy_b: f32, tint_fill: Option<D2D1_COLOR_F>| {
        let bg = tint_fill.unwrap_or(if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.08,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.07,
            }
        });
        let rim = if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.12,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.11,
            }
        };
        if let Ok(bb) = surface.get_or_create_brush(bg) {
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx_b, y: cy_b },
                    radiusX: 12.0,
                    radiusY: 12.0,
                },
                &bb,
            );
        }
        if let Ok(rb) = surface.get_or_create_brush(rim) {
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx_b, y: cy_b },
                    radiusX: 12.0,
                    radiusY: 12.0,
                },
                &rb,
                1.0,
                None,
            );
        }
    };
    let mut y = body_r.top;
    let ix = if rtl {
        body_r.right - 12.0
    } else {
        body_r.left + 12.0
    };
    let (tl, tr) = if rtl {
        (body_r.left + 64.0, body_r.right - 34.0)
    } else {
        (body_r.left + 34.0, body_r.right - 64.0)
    };
    draw_inset_row_divider(surface, body_r.left, body_r.right, y, tokens, 1.0);
    let r1 = D2D_RECT_F {
        left: body_r.left,
        top: y,
        right: body_r.right,
        bottom: (y + row_h).min(body_r.bottom),
    };
    let cy1 = (r1.top + r1.bottom) * 0.5;
    let bt_opt = state.bt_devices.iter().find(|d| d.connected);
    draw_row_badge(ix, cy1, None);
    let _ = draw_device_glyph(
        surface,
        ix,
        cy1,
        12.5,
        if bt_opt.map(|b| b.connected).unwrap_or(false) {
            fg_primary
        } else {
            fg_secondary
        },
        glass_core::DeviceGlyph::Other,
    );
    let (bt_txt, bt_pct, bt_col) = if let Some(bt) = bt_opt {
        let status = if bt.connected {
            lang.t("island.bt_connected")
        } else {
            lang.t("island.bt_disconnected")
        };
        let c_p = if bt.battery_pct.unwrap_or(100) <= 20 {
            tokens.danger
        } else if bt.connected {
            tokens.success
        } else {
            fg_secondary
        };
        match bt.pods.filter(|_| bt.connected) {
            Some(p) => (
                format!("{} · {}", bt.name, p.summary(lang.t("bt.case"))),
                None,
                c_p,
            ),
            None => (format!("{} · {status}", bt.name), bt.battery_pct, c_p),
        }
    } else {
        (lang.t("island.bt_none").to_string(), None, fg_secondary)
    };
    let many = connected_chips(state.bt_devices);
    if many.len() > 1 {
        let chips = D2D_RECT_F {
            left: if rtl { r1.left } else { tl },
            right: if rtl { tr } else { r1.right },
            ..r1
        };
        draw_device_chips(surface, chips, &many, tokens, fg_primary, ts, rtl);
    } else {
        draw_text_solid(
            surface,
            &bt_txt,
            (glass_core::T_SECONDARY * ts).min(13.5),
            FontWeight::Medium,
            TextAlign::Leading,
            rtl,
            D2D_RECT_F {
                left: tl,
                right: tr,
                ..r1
            },
            fg_primary,
        );
        if let Some(p) = bt_pct {
            surface.draw_tabular_line(
                &format!("{p}%"),
                (glass_core::T_SECONDARY * ts).min(13.5),
                FontWeight::SemiBold,
                if rtl {
                    TextAlign::Leading
                } else {
                    TextAlign::Trailing
                },
                false,
                D2D_RECT_F {
                    left: if rtl { r1.left } else { tr + 4.0 },
                    right: if rtl { tl - 4.0 } else { r1.right },
                    ..r1
                },
                bt_col,
            );
        }
    }
    y = r1.bottom;
    draw_inset_row_divider(surface, body_r.left, body_r.right, y, tokens, 1.0);
    let r2 = D2D_RECT_F {
        left: body_r.left,
        top: y,
        right: body_r.right,
        bottom: (y + row_h).min(body_r.bottom),
    };
    let cy2 = (r2.top + r2.bottom) * 0.5;
    if let Some(t) = timer {
        let tint = if t.finished {
            Some(color_with_alpha(tokens.danger, 0.22))
        } else {
            Some(color_with_alpha(tokens.warning, 0.18))
        };
        draw_row_badge(ix, cy2, tint);
        let _ = draw_vec_timer(
            surface,
            ix,
            cy2,
            12.5,
            if t.finished {
                tokens.danger
            } else {
                tokens.warning
            },
        );
        let lbl = lang.t(t.label_key());
        surface.draw_tabular_line(
            &format!("{lbl} · {}", fmt_mmss(t.display_secs)),
            (glass_core::T_SECONDARY * ts).min(13.5),
            FontWeight::Medium,
            TextAlign::Leading,
            rtl,
            D2D_RECT_F {
                left: if rtl { r2.left + 64.0 } else { tl },
                right: if rtl {
                    tr
                } else {
                    (r2.right - 64.0).max(tl + 20.0)
                },
                ..r2
            },
            fg_primary,
        );
        let btn_sz = 24.0;
        let btn_gap = 6.0;
        let by = cy2 - btn_sz * 0.5;
        let (toggle_r, reset_r) = if rtl {
            (
                D2D_RECT_F {
                    left: r2.left + btn_sz + btn_gap,
                    top: by,
                    right: r2.left + btn_sz * 2.0 + btn_gap,
                    bottom: by + btn_sz,
                },
                D2D_RECT_F {
                    left: r2.left,
                    top: by,
                    right: r2.left + btn_sz,
                    bottom: by + btn_sz,
                },
            )
        } else {
            (
                D2D_RECT_F {
                    left: r2.right - btn_sz * 2.0 - btn_gap,
                    top: by,
                    right: r2.right - btn_sz - btn_gap,
                    bottom: by + btn_sz,
                },
                D2D_RECT_F {
                    left: r2.right - btn_sz,
                    top: by,
                    right: r2.right,
                    bottom: by + btn_sz,
                },
            )
        };
        for (br, act) in [
            (toggle_r, NotchHitAction::TimerTogglePause),
            (reset_r, NotchHitAction::TimerReset),
        ] {
            let light = (state.light)(act);
            let drawn = light.draw_fill(
                surface,
                br,
                btn_sz * 0.5,
                glass_idle,
                glass_hover,
                tokens,
                1.0,
            );
            glass_gfx::draw_frost_edge(
                surface,
                drawn,
                (drawn.bottom - drawn.top) * 0.5,
                tokens,
                1.0,
            );
            light.draw_glint(surface, drawn, btn_sz * 0.5, tokens, 1.0);
            let ic = if state.hover_action == Some(act) {
                fg_primary
            } else {
                fg_secondary
            };
            let cx_b = (br.left + br.right) * 0.5;
            if act == NotchHitAction::TimerTogglePause {
                if t.running {
                    let _ = draw_vec_media_pause(surface, cx_b, cy2, 9.5, ic);
                } else {
                    let _ = draw_vec_media_play(surface, cx_b + 0.6, cy2, 9.5, ic);
                }
            } else {
                let _ = draw_vec_reset_ccw(surface, cx_b, cy2, 10.5, ic);
            }
            hits.push((br, act));
        }
    } else {
        let (pct, plugged_in) = battery.unwrap_or((100, true));
        let col = if pct <= 20 {
            tokens.danger
        } else {
            tokens.success
        };
        draw_row_badge(ix, cy2, None);
        let _ = draw_vec_battery_glyph(surface, ix, cy2, 12.5, col);
        draw_text_solid(
            surface,
            lang.t(if plugged_in {
                "island.charging"
            } else {
                "island.on_battery"
            }),
            (glass_core::T_SECONDARY * ts).min(13.5),
            FontWeight::Medium,
            TextAlign::Leading,
            rtl,
            D2D_RECT_F {
                left: tl,
                right: tr,
                ..r2
            },
            fg_primary,
        );
        surface.draw_tabular_line(
            &format!("{pct}%"),
            (glass_core::T_SECONDARY * ts).min(13.5),
            FontWeight::SemiBold,
            if rtl {
                TextAlign::Leading
            } else {
                TextAlign::Trailing
            },
            false,
            D2D_RECT_F {
                left: if rtl { r2.left } else { tr + 4.0 },
                right: if rtl { tl - 4.0 } else { r2.right },
                ..r2
            },
            col,
        );
    }
    y = r2.bottom;
    draw_inset_row_divider(surface, body_r.left, body_r.right, y, tokens, 1.0);
    let r3 = D2D_RECT_F {
        left: body_r.left,
        top: y,
        right: body_r.right,
        bottom: (y + row_h).min(body_r.bottom),
    };
    let cy3 = (r3.top + r3.bottom) * 0.5;
    draw_row_badge(
        ix,
        cy3,
        if mic_muted {
            Some(color_with_alpha(tokens.danger, 0.22))
        } else {
            None
        },
    );
    if mic_muted {
        let _ = draw_vec_mic_off(surface, ix, cy3, 12.5, tokens.danger);
    } else {
        let _ = draw_vec_mic(surface, ix, cy3, 12.5, fg_primary, false);
    }
    let mic_lbl = format!(
        "{} · {}",
        lang.t("tb.microphone_label"),
        if mic_muted {
            lang.t("island.mic_muted")
        } else {
            lang.t("island.mic_live")
        }
    );
    let pill_lbl = lang.t(mic_action_button_label_key(mic_muted));
    let pill_w = surface
        .create_font_ex(
            (glass_core::T_CAPTION * ts).min(11.4),
            FontWeight::Medium,
            TextAlign::Center,
            false,
        )
        .ok()
        .map(|f| (surface.measure_text_width(pill_lbl, &f) + 20.0).clamp(52.0, 92.0))
        .unwrap_or(62.0);
    let mic_pill_r = if rtl {
        D2D_RECT_F {
            left: r3.left,
            top: cy3 - 11.0,
            right: r3.left + pill_w,
            bottom: cy3 + 11.0,
        }
    } else {
        D2D_RECT_F {
            left: r3.right - pill_w,
            top: cy3 - 11.0,
            right: r3.right,
            bottom: cy3 + 11.0,
        }
    };
    let (mtl, mtr) = if rtl {
        (mic_pill_r.right + 8.0, r3.right - 34.0)
    } else {
        (r3.left + 34.0, mic_pill_r.left - 8.0)
    };
    draw_text_solid(
        surface,
        &mic_lbl,
        (glass_core::T_SECONDARY * ts).min(13.5),
        FontWeight::Medium,
        TextAlign::Leading,
        rtl,
        D2D_RECT_F {
            left: mtl,
            right: mtr,
            ..r3
        },
        if mic_muted { tokens.danger } else { fg_primary },
    );
    let mic_light = (state.light)(NotchHitAction::ToggleMicMute);
    let (mic_idle, mic_lit) = if mic_muted {
        let danger = color_with_alpha(tokens.danger, 0.25);
        (danger, danger)
    } else {
        (glass_idle, glass_hover)
    };
    let mic_drawn = mic_light.draw_fill(surface, mic_pill_r, 11.0, mic_idle, mic_lit, tokens, 1.0);
    let mb = if mic_muted {
        color_with_alpha(tokens.danger, 0.45)
    } else if tokens.dark {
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
            a: 0.12,
        }
    };
    if let Ok(rb) = surface.get_or_create_brush(mb) {
        let shape = D2D1_ROUNDED_RECT {
            rect: mic_drawn,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        ctx.DrawRoundedRectangle(&shape, &rb, 1.0, None);
    }
    mic_light.draw_glint(surface, mic_drawn, 11.0, tokens, 1.0);
    draw_text_solid(
        surface,
        pill_lbl,
        (glass_core::T_CAPTION * ts).min(12.5),
        FontWeight::Medium,
        TextAlign::Center,
        rtl,
        mic_pill_r,
        if mic_muted { tokens.danger } else { fg_primary },
    );
    hits.push((mic_pill_r, NotchHitAction::ToggleMicMute));
    y = r3.bottom;
    {
        if state.transfer.is_some() && body_r.bottom > y + 26.0 {
            draw_inset_row_divider(surface, body_r.left, body_r.right, y, tokens, 1.0);
            let row = D2D_RECT_F {
                top: y + 4.0,
                ..body_r
            };
            draw_transfer_row(paint, row, state, hits);
        }
    }
}

/// The running transfer; a click shows its file or its window.
///
/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
pub(crate) unsafe fn draw_transfer_row(
    paint: &IslandPaint,
    rect: D2D_RECT_F,
    state: &TabState,
    hits: &mut Vec<(D2D_RECT_F, NotchHitAction)>,
) {
    let Some(tr) = state.transfer else {
        return;
    };
    let IslandPaint {
        surface,
        tokens,
        glass_hover,
        ..
    } = *paint;
    if tr.can_open() {
        let row = D2D_RECT_F {
            left: rect.left - 6.0,
            top: rect.top,
            right: rect.right + 6.0,
            bottom: rect.bottom.min(rect.top + 36.0),
        };
        let light = (state.light)(NotchHitAction::OpenTransfer);
        let radius = tokens.radii.control;
        let clear = color_with_alpha(glass_hover, 0.0);
        let drawn = light.draw_fill(surface, row, radius, clear, glass_hover, tokens, 1.0);
        light.draw_glint(surface, drawn, radius, tokens, 1.0);
        hits.push((row, NotchHitAction::OpenTransfer));
    }
    draw_flat_transfer_strip(
        surface,
        rect,
        tr,
        state.transfer_progress,
        paint.lang,
        tokens,
        paint.fg_primary,
        paint.fg_secondary,
        paint.accent,
        paint.rtl,
        paint.ts,
    );
}

/// Files kept for later, the drop zone and the running transfer.
///
/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
pub(crate) unsafe fn draw_shelf_tab<'a>(
    paint: &IslandPaint,
    body_r: D2D_RECT_F,
    state: &TabState,
    items: &[IslandShelfItem],
    drag_hover: bool,
    icon: &dyn Fn(&str) -> Option<&'a IconBitmap>,
    hits: &mut Vec<(D2D_RECT_F, NotchHitAction)>,
) {
    let IslandPaint {
        glass_hover,
        glass_idle,
        accent,
        fg_secondary,
        fg_primary,
        ts,
        rtl,
        lang,
        surface,
        tokens,
        ..
    } = *paint;
    let ctx = &paint.surface.d2d_ctx;
    let has_tr = state.transfer.is_some();
    let tr_reserve = if has_tr { 48.0 } else { 0.0 };
    let drop_h = 36.0;
    let work_bot = (body_r.bottom - tr_reserve).max(body_r.top + drop_h);
    let mut y = body_r.top;
    let row_h = 38.0;
    let gap = 6.0;
    let avail_rows = (work_bot - drop_h - gap - y).max(0.0);
    let max_rows = if items.is_empty() {
        0
    } else {
        (((avail_rows + gap) / (row_h + gap)).floor() as usize).clamp(1, 3)
    };
    for (idx, item) in items.iter().take(max_rows).enumerate() {
        let ry = y + idx as f32 * (row_h + gap);
        let rr_box = D2D_RECT_F {
            left: body_r.left,
            top: ry,
            right: body_r.right,
            bottom: ry + row_h,
        };
        let item_act = NotchHitAction::ShelfItem(idx);
        let copy_act = NotchHitAction::ShelfCopyItem(idx);
        let rm_act = NotchHitAction::ShelfRemove(idx);
        let row_light = (state.light)(item_act);
        let row_r =
            row_light.draw_fill(surface, rr_box, 12.0, glass_idle, glass_hover, tokens, 1.0);
        let rr = D2D1_ROUNDED_RECT {
            rect: row_r,
            radiusX: 12.0,
            radiusY: 12.0,
        };
        let bcol = if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.10,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.10,
            }
        };
        if let Ok(rb) = surface.get_or_create_brush(bcol) {
            ctx.DrawRoundedRectangle(&rr, &rb, 1.0, None);
        }
        row_light.draw_glint(surface, rr.rect, 12.0, tokens, 1.0);
        let cy_row = ry + row_h * 0.5;
        let badge_r = if rtl {
            D2D_RECT_F {
                left: rr_box.right - 34.0,
                top: cy_row - 12.0,
                right: rr_box.right - 10.0,
                bottom: cy_row + 12.0,
            }
        } else {
            D2D_RECT_F {
                left: rr_box.left + 10.0,
                top: cy_row - 12.0,
                right: rr_box.left + 34.0,
                bottom: cy_row + 12.0,
            }
        };
        if let Some(bmp) = icon(&item.path) {
            let ic_r = D2D_RECT_F {
                left: badge_r.left + 3.0,
                top: badge_r.top + 3.0,
                right: badge_r.right - 3.0,
                bottom: badge_r.bottom - 3.0,
            };
            ctx.DrawBitmap(
                &bmp.bitmap,
                Some(&ic_r),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        } else {
            draw_shelf_file_badge(
                surface,
                badge_r,
                &item.name,
                item.is_dir,
                tokens,
                fg_primary,
            );
        }
        let rm_r = if rtl {
            D2D_RECT_F {
                left: rr_box.left + 8.0,
                top: cy_row - 10.0,
                right: rr_box.left + 28.0,
                bottom: cy_row + 10.0,
            }
        } else {
            D2D_RECT_F {
                left: rr_box.right - 28.0,
                top: cy_row - 10.0,
                right: rr_box.right - 8.0,
                bottom: cy_row + 10.0,
            }
        };
        let copy_lbl = lang.t("island.shelf_copy");
        let copy_w = surface
            .create_font_ex(
                (glass_core::T_CAPTION * ts).min(11.2),
                FontWeight::Medium,
                TextAlign::Center,
                false,
            )
            .ok()
            .map(|f| (surface.measure_text_width(copy_lbl, &f) + 16.0).clamp(40.0, 68.0))
            .unwrap_or(44.0);
        let copy_r = if rtl {
            D2D_RECT_F {
                left: rm_r.right + 6.0,
                top: cy_row - 10.0,
                right: rm_r.right + 6.0 + copy_w,
                bottom: cy_row + 10.0,
            }
        } else {
            D2D_RECT_F {
                left: rm_r.left - 6.0 - copy_w,
                top: cy_row - 10.0,
                right: rm_r.left - 6.0,
                bottom: cy_row + 10.0,
            }
        };
        let (tx_l, tx_r) = if rtl {
            (copy_r.right + 8.0, badge_r.left - 8.0)
        } else {
            (badge_r.right + 8.0, copy_r.left - 8.0)
        };
        let sz_str = if !item.is_dir && item.size_bytes > 0 {
            format!(" · {}", format_transfer_bytes(item.size_bytes))
        } else {
            String::new()
        };
        if !sz_str.is_empty() && tx_r - tx_l > 96.0 {
            let sz_w = surface
                .create_font_ex(
                    (glass_core::T_CAPTION * ts).min(12.0),
                    FontWeight::Regular,
                    TextAlign::Trailing,
                    false,
                )
                .ok()
                .map(|f| (surface.measure_text_width(&sz_str, &f) + 6.0).clamp(44.0, 82.0))
                .unwrap_or(56.0);
            let (nl, nr, sl, sr) = if rtl {
                (tx_l + sz_w, tx_r, tx_l, tx_l + sz_w)
            } else {
                (tx_l, tx_r - sz_w, tx_r - sz_w, tx_r)
            };
            draw_text_solid(
                surface,
                &item.name,
                (glass_core::T_SECONDARY * ts).min(13.5),
                FontWeight::Medium,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    left: nl,
                    top: ry,
                    right: nr.max(nl + 20.0),
                    bottom: ry + row_h,
                },
                fg_primary,
            );
            surface.draw_tabular_line(
                &sz_str,
                (glass_core::T_CAPTION * ts).min(12.5),
                FontWeight::Regular,
                if rtl {
                    TextAlign::Leading
                } else {
                    TextAlign::Trailing
                },
                false,
                D2D_RECT_F {
                    left: sl,
                    top: ry,
                    right: sr,
                    bottom: ry + row_h,
                },
                fg_secondary,
            );
        } else {
            draw_text_solid(
                surface,
                &item.name,
                (glass_core::T_SECONDARY * ts).min(13.5),
                FontWeight::Medium,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    left: tx_l,
                    top: ry,
                    right: tx_r.max(tx_l + 20.0),
                    bottom: ry + row_h,
                },
                fg_primary,
            );
        }
        let copy_light = (state.light)(copy_act);
        let cbg = if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.10,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.08,
            }
        };
        let drawn = copy_light.draw_fill(
            surface,
            copy_r,
            tokens.radii.control,
            cbg,
            glass_hover,
            tokens,
            1.0,
        );
        copy_light.draw_glint(surface, drawn, tokens.radii.control, tokens, 1.0);
        draw_text_solid(
            surface,
            copy_lbl,
            (glass_core::T_CAPTION * ts).min(12.5),
            FontWeight::Medium,
            TextAlign::Center,
            rtl,
            copy_r,
            fg_primary,
        );
        let rm_light = (state.light)(rm_act);
        let rbg = if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.08,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.07,
            }
        };
        let drawn = rm_light.draw_fill(
            surface,
            rm_r,
            (rm_r.bottom - rm_r.top) * 0.5,
            rbg,
            color_with_alpha(tokens.danger, 0.22),
            tokens,
            1.0,
        );
        rm_light.draw_glint(surface, drawn, (rm_r.bottom - rm_r.top) * 0.5, tokens, 1.0);
        let _ = draw_vec_close_x(
            surface,
            (rm_r.left + rm_r.right) * 0.5,
            cy_row,
            9.5,
            if state.hover_action == Some(rm_act) {
                tokens.danger
            } else {
                fg_secondary
            },
        );
        glass_gfx::draw_frost_edge(surface, rr.rect, rr.radiusX, tokens, 1.0);
        hits.push((rr_box, item_act));
        hits.push((copy_r, copy_act));
        hits.push((rm_r, rm_act));
    }
    if max_rows > 0 {
        y += max_rows as f32 * (row_h + gap);
    }
    let drop_r = D2D_RECT_F {
        left: body_r.left,
        top: y,
        right: body_r.right,
        bottom: (if max_rows == 0 {
            (work_bot - 6.0).max(y + drop_h)
        } else {
            y + drop_h
        })
        .min(work_bot),
    };
    if drop_r.bottom > drop_r.top + 18.0 {
        draw_dashed_drop_zone(
            surface,
            drop_r,
            lang.t("island.shelf_drop_hint"),
            drag_hover,
            tokens,
            fg_secondary,
            accent,
            rtl,
            ts,
        );
    }
    if has_tr {
        let div_y = work_bot + 4.0;
        draw_inset_row_divider(surface, body_r.left, body_r.right, div_y, tokens, 1.0);
        let row = D2D_RECT_F {
            top: div_y + 4.0,
            ..body_r
        };
        draw_transfer_row(paint, row, state, hits);
    }
}

/// Seek bar between the elapsed and the full time, or the live mark. Returns the bar when it can be
/// dragged, with the length of the track.
///
/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
pub(crate) unsafe fn draw_seek_row(
    paint: &IslandPaint,
    body_r: D2D_RECT_F,
    bar_y: f32,
    m: &MediaTrackInfo,
    seek_track: D2D1_COLOR_F,
    position: u32,
) -> Option<(D2D_RECT_F, u32)> {
    let IslandPaint {
        surface,
        tokens,
        rtl,
        fg_secondary,
        ..
    } = *paint;
    let text = (glass_core::T_CAPTION * paint.ts).min(12.5);
    let row = D2D_RECT_F {
        top: bar_y - 8.0,
        bottom: bar_y + 8.0,
        ..body_r
    };
    // Room for the longest text that can stand there: `0:00:00`, `0:00` or the live mark.
    let side = match m.duration_secs {
        _ if m.is_live => 76.0,
        3600.. => 54.0,
        _ => 40.0,
    };
    let track = D2D_RECT_F {
        left: body_r.left + if m.is_live && rtl { 0.0 } else { side },
        top: bar_y - 2.0,
        right: body_r.right - if m.is_live && !rtl { 0.0 } else { side },
        bottom: bar_y + 2.0,
    };
    let rounded = |rect: D2D_RECT_F| D2D1_ROUNDED_RECT {
        rect,
        radiusX: 2.0,
        radiusY: 2.0,
    };
    let ctx = &surface.d2d_ctx;
    if let Ok(brush) = surface.get_or_create_brush(seek_track) {
        ctx.FillRoundedRectangle(&rounded(track), &brush);
    }
    if m.is_live {
        let color = if m.is_playing {
            tokens.danger
        } else {
            fg_secondary
        };
        if let Ok(brush) = surface.get_or_create_brush(color) {
            if m.is_playing {
                ctx.FillRoundedRectangle(&rounded(track), &brush);
            }
            let x = if rtl { row.right - 3.5 } else { row.left + 3.5 };
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x, y: bar_y },
                    radiusX: 3.0,
                    radiusY: 3.0,
                },
                &brush,
            );
        }
        let (left, right) = if rtl {
            (row.right - side + 6.0, row.right - 10.0)
        } else {
            (row.left + 10.0, row.left + side - 6.0)
        };
        draw_text_solid(
            surface,
            paint.lang.t("media.live"),
            text,
            FontWeight::SemiBold,
            TextAlign::Leading,
            rtl,
            D2D_RECT_F { left, right, ..row },
            color,
        );
        return None;
    }
    let progress = if m.duration_secs > 0 {
        (position as f32 / m.duration_secs as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if progress > 0.005 {
        if let Ok(brush) = surface.get_or_create_horizontal_gradient(
            paint.viz_start,
            paint.viz_end,
            track.left,
            track.right.max(track.left + 1.0),
        ) {
            let right = track.left + (track.right - track.left) * progress;
            ctx.FillRoundedRectangle(
                &rounded(D2D_RECT_F {
                    right: right.max(track.left + 4.0),
                    ..track
                }),
                &brush,
            );
        }
    }
    let time = |secs: u32, align: TextAlign| {
        surface.draw_tabular_line(
            &format_media_duration(secs),
            text,
            FontWeight::Medium,
            align,
            false,
            row,
            fg_secondary,
        );
    };
    time(position, TextAlign::Leading);
    if m.duration_secs > 0 {
        time(m.duration_secs, TextAlign::Trailing);
    }
    (m.seek_enabled && m.duration_secs > 0).then_some((track, m.duration_secs))
}

/// Previous, play and next, centred on `btn_cy`; `full` adds shuffle, repeat and the disc of play.
///
/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
pub(crate) unsafe fn draw_transport_row(
    paint: &IslandPaint,
    body_r: D2D_RECT_F,
    btn_cy: f32,
    m: &MediaTrackInfo,
    full: bool,
    state: &TabState,
    hits: &mut Vec<(D2D_RECT_F, NotchHitAction)>,
) {
    let IslandPaint {
        surface,
        tokens,
        accent,
        fg_primary,
        fg_secondary,
        glass_hover,
        ..
    } = *paint;
    let mid = (body_r.left + body_r.right) * 0.5;
    let specs: [(f32, f32, f32, NotchHitAction, bool); 5] = [
        (
            mid - 98.0,
            28.0,
            14.0,
            NotchHitAction::ToggleShuffle,
            m.shuffle_supported,
        ),
        (mid - 50.0, 32.0, 16.0, NotchHitAction::Prev, m.prev_enabled),
        (
            mid,
            36.0,
            18.0,
            NotchHitAction::PlayPause,
            m.play_pause_enabled,
        ),
        (mid + 50.0, 32.0, 16.0, NotchHitAction::Next, m.next_enabled),
        (
            mid + 98.0,
            28.0,
            14.0,
            NotchHitAction::CycleRepeat,
            m.repeat_supported,
        ),
    ];
    let shown = if full { &specs[..] } else { &specs[1..4] };
    for &(bx, bw, br_h, act, enabled) in shown {
        let is_play = act == NotchHitAction::PlayPause;
        let hov = enabled && state.hover_action == Some(act);
        let (light, balpha) = if enabled {
            ((state.light)(act), 1.0)
        } else {
            (ControlLight::default(), 0.34)
        };
        let (idle, lit) = if !is_play || !full {
            (color_with_alpha(glass_hover, 0.0), glass_hover)
        } else if tokens.dark {
            let idle = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.16,
            };
            (idle, color_with_alpha(idle, 1.5))
        } else {
            let idle = D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.10,
            };
            (idle, glass_hover)
        };
        let raw = D2D_RECT_F {
            left: bx - br_h,
            top: btn_cy - br_h,
            right: bx + br_h,
            bottom: btn_cy + br_h,
        };
        let br = light.draw_fill(surface, raw, br_h, idle, lit, tokens, balpha);
        if is_play && full {
            draw_specular_rim(
                surface,
                br,
                (br.bottom - br.top) * 0.5,
                tokens,
                0.45 * balpha,
            );
        }
        light.draw_glint(surface, br, br_h, tokens, balpha);
        let is_shuf_on = enabled && act == NotchHitAction::ToggleShuffle && m.is_shuffle;
        let is_rep_on = enabled
            && act == NotchHitAction::CycleRepeat
            && m.repeat_mode != glass_win_shell::MediaRepeatMode::None;
        let fg = if is_shuf_on || is_rep_on {
            accent
        } else if matches!(
            act,
            NotchHitAction::ToggleShuffle | NotchHitAction::CycleRepeat
        ) && !hov
        {
            fg_secondary
        } else {
            fg_primary
        };
        let fga = color_with_alpha(fg, balpha);
        match act {
            NotchHitAction::ToggleShuffle => {
                let _ = draw_vec_shuffle(surface, bx, btn_cy, 13.0, fga);
            }
            NotchHitAction::Prev => {
                let _ = draw_vec_media_prev(surface, bx, btn_cy, 13.0, fga);
            }
            NotchHitAction::PlayPause => {
                if m.is_playing {
                    let _ = draw_vec_media_pause(surface, bx, btn_cy, 13.5, fga);
                } else {
                    let _ = draw_vec_media_play(surface, bx + 0.8, btn_cy, 13.5, fga);
                }
            }
            NotchHitAction::Next => {
                let _ = draw_vec_media_next(surface, bx, btn_cy, 13.0, fga);
            }
            NotchHitAction::CycleRepeat => {
                let _ = draw_vec_repeat(surface, bx, btn_cy, 13.0, fga);
                if m.repeat_mode == MediaRepeatMode::Track {
                    surface.draw_tabular_line(
                        "1",
                        7.5,
                        FontWeight::Bold,
                        TextAlign::Center,
                        false,
                        D2D_RECT_F {
                            left: bx + 3.0,
                            top: btn_cy - 10.0,
                            right: bx + 12.0,
                            bottom: btn_cy - 1.0,
                        },
                        fga,
                    );
                }
            }
            _ => {}
        }
        if enabled {
            hits.push((
                D2D_RECT_F {
                    left: bx - bw * 0.5,
                    top: btn_cy - br_h,
                    right: bx + bw * 0.5,
                    bottom: btn_cy + br_h,
                },
                act,
            ));
        }
    }
}

/// Search, Control Center, Widgets and Settings.
///
/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
pub(crate) unsafe fn draw_quick_actions(
    paint: &IslandPaint,
    body_r: D2D_RECT_F,
    top: f32,
    radius: f32,
    state: &TabState,
    hits: &mut Vec<(D2D_RECT_F, NotchHitAction)>,
) {
    let IslandPaint {
        surface,
        tokens,
        lang,
        rtl,
        ts,
        fg_primary,
        glass_hover,
        ..
    } = *paint;
    let p_top = top.max((body_r.bottom - 46.0).max(body_r.top));
    let p_bot = (p_top + 44.0).min(body_r.bottom);
    if p_bot > p_top + 22.0 {
        let gap = 8.0;
        let mut actions = [
            (lang.t("common.search"), NotchHitAction::OpenSpotlight),
            (
                lang.t("mod.control_center"),
                NotchHitAction::OpenControlCenter,
            ),
            (lang.t("island.quick_widgets"), NotchHitAction::OpenWidgets),
            (lang.t("common.settings"), NotchHitAction::OpenSettings),
        ];
        if rtl {
            actions.reverse();
        }
        // Equal cells, unless a long name needs a part of its neighbours.
        let size = (glass_core::T_CAPTION * ts).min(12.5);
        let font = surface.create_font_ex(size, FontWeight::Medium, TextAlign::Center, rtl);
        let needs = actions.map(|(label, _)| {
            font.as_ref()
                .map_or(0.0, |font| surface.measure_text_width(label, font))
                + gap
        });
        let whole = body_r.right - body_r.left + gap;
        let equal = whole / 4.0;
        let spare = (whole - needs.iter().sum::<f32>()) / 4.0;
        let cells = needs.map(|need| {
            if needs.iter().all(|need| *need <= equal) {
                equal
            } else {
                need + spare
            }
        });
        let mut next = body_r.left;
        for ((label, act), cell) in actions.iter().zip(cells) {
            let hov = state.hover_action == Some(*act);
            let light = (state.light)(*act);
            let base_l = next;
            next += cell;
            let hit_r = D2D_RECT_F {
                left: base_l,
                top: p_top,
                right: base_l + cell - gap,
                bottom: p_bot,
            };
            let cx_b = (hit_r.left + hit_r.right) * 0.5;
            let cy_b = (hit_r.top + hit_r.bottom) * 0.5;
            let br = light.draw_fill(
                surface,
                hit_r,
                radius,
                color_with_alpha(glass_hover, 0.0),
                glass_hover,
                tokens,
                1.0,
            );
            light.draw_glint(surface, br, radius, tokens, 1.0);
            let ic_c = if hov {
                fg_primary
            } else {
                color_with_alpha(fg_primary, 0.85)
            };
            draw_quick_action_glyph(surface, *act, cx_b, cy_b - 7.0, 13.5, ic_c);
            draw_text_solid(
                surface,
                label,
                (glass_core::T_CAPTION * ts).min(12.5),
                if hov {
                    FontWeight::Medium
                } else {
                    FontWeight::Regular
                },
                TextAlign::Center,
                rtl,
                D2D_RECT_F {
                    left: hit_r.left - gap * 0.5,
                    top: cy_b + 2.5,
                    right: hit_r.right + gap * 0.5,
                    bottom: br.bottom - 2.0,
                },
                color_with_alpha(fg_primary, 0.84),
            );
            hits.push((hit_r, *act));
        }
    }
}
