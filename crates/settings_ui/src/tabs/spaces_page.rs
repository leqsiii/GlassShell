//! The Spaces page.

use super::*;

pub(super) fn render_spaces(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let _ = p.note_setting_y("spaces.title", *y);

    let active_tpl_id = p.st.spaces_store.active_snap_template().map(|t| t.id);

    // Top action bar: Edit Grid on Desktop + Save Current Layout + (i) How-to-Use toggle
    let bar_h = 34.0;
    let info_sz = 32.0;
    let gap_bar = 8.0;
    let avail_w = (p.cx1 - p.cx0 - info_sz - gap_bar * 2.0).max(200.0);
    let edit_w =
        button_w(p, p.lang.t("spaces.edit_desktop")).max((avail_w * 0.52).clamp(130.0, 232.0));
    let save_w = (avail_w - edit_w).clamp(
        100.0,
        button_w(p, p.lang.t("spaces.save_current")).max(220.0),
    );
    let (edit_r, save_r, info_r) = if p.rtl {
        let er = D2D_RECT_F {
            left: p.cx1 - edit_w,
            top: *y,
            right: p.cx1,
            bottom: *y + bar_h,
        };
        let sr = D2D_RECT_F {
            left: er.left - gap_bar - save_w,
            top: *y,
            right: er.left - gap_bar,
            bottom: *y + bar_h,
        };
        let ir = D2D_RECT_F {
            left: sr.left - gap_bar - info_sz,
            top: *y + 1.0,
            right: sr.left - gap_bar,
            bottom: *y + 1.0 + info_sz,
        };
        (er, sr, ir)
    } else {
        let er = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx0 + edit_w,
            bottom: *y + bar_h,
        };
        let sr = D2D_RECT_F {
            left: er.right + gap_bar,
            top: *y,
            right: er.right + gap_bar + save_w,
            bottom: *y + bar_h,
        };
        let ir = D2D_RECT_F {
            left: sr.right + gap_bar,
            top: *y + 1.0,
            right: sr.right + gap_bar + info_sz,
            bottom: *y + 1.0 + info_sz,
        };
        (er, sr, ir)
    };
    if p.is_visible(edit_r) {
        draw_button(
            &p.st.surface,
            edit_r,
            p.lang.t("spaces.edit_desktop"),
            ButtonVariant::Primary,
            ControlState {
                hovered: p.is_hovered(edit_r),
                pressed: p.is_pressed(edit_r),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        if edit_r.bottom > p.view_top && edit_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: p.clip(edit_r),
                action: ControlAction::OpenSpacesEditor(active_tpl_id),
                focusable: true,
            });
        }
        draw_button(
            &p.st.surface,
            save_r,
            p.lang.t("spaces.save_current"),
            ButtonVariant::Secondary,
            ControlState {
                hovered: p.is_hovered(save_r),
                pressed: p.is_pressed(save_r),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        if save_r.bottom > p.view_top && save_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: p.clip(save_r),
                action: ControlAction::CaptureSpace,
                focusable: true,
            });
        }
        draw_button(
            &p.st.surface,
            info_r,
            "i",
            if p.st.spaces_info_open {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            ControlState {
                hovered: p.is_hovered(info_r),
                pressed: p.is_pressed(info_r),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        if info_r.bottom > p.view_top && info_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: p.clip(info_r),
                action: ControlAction::ToggleSpacesInfo,
                focusable: true,
            });
        }
    }
    *y += bar_h + p.tokens.space.sm;

    // Collapsible How-to-Use guide card toggled by (i)
    if p.st.spaces_info_open {
        let guide_h = 116.0;
        let gr = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + guide_h,
        };
        if p.is_visible(gr) {
            draw_inset_group(&p.st.surface, gr, p.tokens, 1.0);
            draw_text_line(
                p.st,
                p.lang.t("spaces.info_title"),
                p.tokens.typography.secondary,
                FontWeight::SemiBold,
                TextAlign::Leading,
                p.rtl,
                D2D_RECT_F {
                    left: gr.left + 14.0,
                    top: gr.top + 10.0,
                    right: gr.right - 14.0,
                    bottom: gr.top + 30.0,
                },
                p.tokens.accent,
            );
            if let (Some(bf), Ok(bb)) = (
                p.st.cached_font(
                    p.tokens.typography.caption,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    p.rtl,
                ),
                p.st.surface.get_or_create_brush(p.tokens.text_secondary),
            ) {
                p.st.surface.draw_text_wrapped_ellipsis(
                    p.lang.t("spaces.info_body"),
                    &bf,
                    D2D_RECT_F {
                        left: gr.left + 14.0,
                        top: gr.top + 32.0,
                        right: gr.right - 14.0,
                        bottom: gr.bottom - 10.0,
                    },
                    &bb,
                );
            }
        }
        *y += guide_h + p.tokens.space.sm;
    }

    // Native Windows Shift+Drag / Top-Edge snapping toggle group (single exact-height row)
    let mut snap_grp = InsetGroup::begin(p, *y, toggle_row_h(p.tokens));
    group_toggle_row(
        &mut snap_grp,
        p,
        y,
        "spaces.drag_snap",
        p.lang.t("spaces.drag_snap"),
        p.lang.t("spaces.drag_snap_desc"),
        p.st.spaces_store.drag_snap_enabled,
        ControlAction::ToggleSpacesDragSnap,
        controls,
    );
    snap_grp.end(p, y);

    // Quick template management row: + New Grid & Reset Templates
    let tpl_bar_h = 28.0;
    let new_w = button_w(p, p.lang.t("spaces.new_template")).max(136.0);
    let rst_w = button_w(p, p.lang.t("spaces.reset_templates")).max(152.0);
    let (new_r, rst_r) = if p.rtl {
        let nr = D2D_RECT_F {
            left: p.cx1 - new_w,
            top: *y,
            right: p.cx1,
            bottom: *y + tpl_bar_h,
        };
        let rr = D2D_RECT_F {
            left: nr.left - 8.0 - rst_w,
            top: *y,
            right: nr.left - 8.0,
            bottom: *y + tpl_bar_h,
        };
        (nr, rr)
    } else {
        let nr = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx0 + new_w,
            bottom: *y + tpl_bar_h,
        };
        let rr = D2D_RECT_F {
            left: nr.right + 8.0,
            top: *y,
            right: nr.right + 8.0 + rst_w,
            bottom: *y + tpl_bar_h,
        };
        (nr, rr)
    };
    if p.is_visible(new_r) {
        draw_button(
            &p.st.surface,
            new_r,
            p.lang.t("spaces.new_template"),
            ButtonVariant::Secondary,
            ControlState {
                hovered: p.is_hovered(new_r),
                pressed: p.is_pressed(new_r),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        if new_r.bottom > p.view_top && new_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: p.clip(new_r),
                action: ControlAction::OpenSpacesEditor(None),
                focusable: true,
            });
        }
        draw_button(
            &p.st.surface,
            rst_r,
            p.lang.t("spaces.reset_templates"),
            ButtonVariant::Secondary,
            ControlState {
                hovered: p.is_hovered(rst_r),
                pressed: p.is_pressed(rst_r),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        if rst_r.bottom > p.view_top && rst_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: p.clip(rst_r),
                action: ControlAction::ResetSpaceTemplates,
                focusable: true,
            });
        }
    }
    *y += tpl_bar_h + p.tokens.space.md;

    // Customizable Grid Templates in a wrapping 3-column grid
    section_heading(p, y, p.lang.t("spaces.templates"));
    let templates = p.st.spaces_store.templates.clone();
    let can_del_tpl = templates.len() > 1;
    let gap = 10.0;
    let total_w = (p.cx1 - p.cx0).max(180.0);
    let col_w = (total_w - gap * 2.0) / 3.0;
    let tpl_h = 140.0;
    let rows_count = templates.len().div_ceil(3);
    for row_idx in 0..rows_count {
        for col_idx in 0..3 {
            let idx = row_idx * 3 + col_idx;
            let Some(tpl) = templates.get(idx) else {
                continue;
            };
            let visual_col = if p.rtl { 2 - col_idx } else { col_idx } as f32;
            let card = D2D_RECT_F {
                left: p.cx0 + visual_col * (col_w + gap),
                top: *y,
                right: p.cx0 + visual_col * (col_w + gap) + col_w,
                bottom: *y + tpl_h,
            };
            let is_active = active_tpl_id == Some(tpl.id);
            if p.is_visible(card) {
                draw_inset_group(&p.st.surface, card, p.tokens, 1.0);
                if is_active {
                    unsafe {
                        if let Ok(ab) =
                            p.st.surface
                                .get_or_create_brush(color_with_alpha(p.tokens.accent, 0.85))
                        {
                            p.st.surface.d2d_ctx.DrawRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: card,
                                    radiusX: p.tokens.radii.card,
                                    radiusY: p.tokens.radii.card,
                                },
                                &ab,
                                1.5,
                                None,
                            );
                        }
                    }
                }
                let select_area = D2D_RECT_F {
                    left: card.left,
                    top: card.top,
                    right: card.right,
                    bottom: card.bottom - 30.0,
                };
                let hov = p.is_hovered(select_area);
                let pressed = p.is_pressed(select_area);
                let focused = p.is_ctrl_focused(controls.len());
                if hov || pressed {
                    let col = if pressed {
                        p.tokens.control_pressed
                    } else {
                        p.tokens.surface_hover
                    };
                    unsafe {
                        if let Ok(hb) = p.st.surface.get_or_create_brush(col) {
                            p.st.surface.d2d_ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: select_area,
                                    radiusX: p.tokens.radii.card,
                                    radiusY: p.tokens.radii.card,
                                },
                                &hb,
                            );
                        }
                    }
                }
                if focused {
                    draw_focus_ring(
                        &p.st.surface,
                        select_area,
                        p.tokens.radii.card,
                        p.tokens,
                        1.0,
                    );
                }
                let pv = D2D_RECT_F {
                    left: card.left + 12.0,
                    top: card.top + 10.0,
                    right: card.right - 12.0,
                    bottom: card.top + 82.0,
                };
                draw_zones_preview(p, pv, &tpl.zones, is_active);

                draw_text_line(
                    p.st,
                    &tpl.name,
                    p.tokens.typography.caption,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    p.rtl,
                    D2D_RECT_F {
                        left: card.left + 8.0,
                        top: card.top + 86.0,
                        right: card.right - 8.0,
                        bottom: card.top + 104.0,
                    },
                    if is_active || hov {
                        p.tokens.accent
                    } else {
                        p.tokens.text
                    },
                );
                if select_area.bottom > p.view_top && select_area.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: p.clip(select_area),
                        action: ControlAction::SelectActiveSnapTemplate(tpl.id),
                        focusable: true,
                    });
                }

                // Bottom action buttons inside each template card: Edit | + | ×
                let btn_y = card.bottom - 29.0;
                let btn_h = 22.0;
                let del_w = if can_del_tpl { 26.0 } else { 0.0 };
                let plus_w = 26.0;
                let gap_b = 4.0;
                let edit_btn_w =
                    (col_w - 16.0 - plus_w - del_w - if can_del_tpl { gap_b * 2.0 } else { gap_b })
                        .max(44.0);
                let (eb_r, pb_r, db_r) = if p.rtl {
                    let e = D2D_RECT_F {
                        left: card.right - 8.0 - edit_btn_w,
                        top: btn_y,
                        right: card.right - 8.0,
                        bottom: btn_y + btn_h,
                    };
                    let pl = D2D_RECT_F {
                        left: e.left - gap_b - plus_w,
                        top: btn_y,
                        right: e.left - gap_b,
                        bottom: btn_y + btn_h,
                    };
                    let d = D2D_RECT_F {
                        left: pl.left - gap_b - del_w,
                        top: btn_y,
                        right: pl.left - gap_b,
                        bottom: btn_y + btn_h,
                    };
                    (e, pl, d)
                } else {
                    let e = D2D_RECT_F {
                        left: card.left + 8.0,
                        top: btn_y,
                        right: card.left + 8.0 + edit_btn_w,
                        bottom: btn_y + btn_h,
                    };
                    let pl = D2D_RECT_F {
                        left: e.right + gap_b,
                        top: btn_y,
                        right: e.right + gap_b + plus_w,
                        bottom: btn_y + btn_h,
                    };
                    let d = D2D_RECT_F {
                        left: pl.right + gap_b,
                        top: btn_y,
                        right: pl.right + gap_b + del_w,
                        bottom: btn_y + btn_h,
                    };
                    (e, pl, d)
                };
                draw_button(
                    &p.st.surface,
                    eb_r,
                    p.lang.t("spaces.edit_btn"),
                    ButtonVariant::Secondary,
                    ControlState {
                        hovered: p.is_hovered(eb_r),
                        pressed: p.is_pressed(eb_r),
                        focused: p.is_ctrl_focused(controls.len()),
                        ..ControlState::normal()
                    },
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                if eb_r.bottom > p.view_top && eb_r.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: p.clip(eb_r),
                        action: ControlAction::OpenSpacesEditor(Some(tpl.id)),
                        focusable: true,
                    });
                }
                draw_button(
                    &p.st.surface,
                    pb_r,
                    "+",
                    ButtonVariant::Secondary,
                    ControlState {
                        hovered: p.is_hovered(pb_r),
                        pressed: p.is_pressed(pb_r),
                        focused: p.is_ctrl_focused(controls.len()),
                        ..ControlState::normal()
                    },
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                if pb_r.bottom > p.view_top && pb_r.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: p.clip(pb_r),
                        action: ControlAction::CreateSpaceFromTemplate(tpl.id),
                        focusable: true,
                    });
                }
                if can_del_tpl {
                    draw_button(
                        &p.st.surface,
                        db_r,
                        "×",
                        ButtonVariant::Danger,
                        ControlState {
                            hovered: p.is_hovered(db_r),
                            pressed: p.is_pressed(db_r),
                            focused: p.is_ctrl_focused(controls.len()),
                            ..ControlState::normal()
                        },
                        p.tokens,
                        1.0,
                        p.rtl,
                    );
                    if db_r.bottom > p.view_top && db_r.top < p.view_bottom {
                        controls.push(HitControl {
                            rect: p.clip(db_r),
                            action: ControlAction::DeleteSpaceTemplate(tpl.id),
                            focusable: true,
                        });
                    }
                }
            }
        }
        *y += tpl_h + gap;
    }
    *y += p.tokens.space.xs;

    section_heading(p, y, p.lang.t("spaces.saved"));
    if p.st.spaces_store.spaces.is_empty() {
        let er = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + 76.0,
        };
        if p.is_visible(er) {
            draw_inset_group(&p.st.surface, er, p.tokens, 1.0);
            if let (Some(ef), Ok(eb)) = (
                p.st.cached_font(
                    p.tokens.typography.secondary,
                    FontWeight::Regular,
                    TextAlign::Center,
                    p.rtl,
                ),
                p.st.surface.get_or_create_brush(p.tokens.text_secondary),
            ) {
                p.st.surface.draw_text_wrapped_ellipsis(
                    p.lang.t("spaces.empty_hint"),
                    &ef,
                    D2D_RECT_F {
                        left: er.left + 20.0,
                        top: er.top + 18.0,
                        right: er.right - 20.0,
                        bottom: er.bottom - 14.0,
                    },
                    &eb,
                );
            }
        }
        *y += 88.0;
        return;
    }

    let spaces_snapshot = p.st.spaces_store.spaces.clone();
    let card_h = 104.0;
    let pv_w = 96.0;
    let pv_h = 60.0;
    for space in spaces_snapshot {
        let card = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + card_h,
        };
        if p.is_visible(card) {
            draw_inset_group(&p.st.surface, card, p.tokens, 1.0);
            let pv_rect = if p.rtl {
                D2D_RECT_F {
                    left: card.right - 14.0 - pv_w,
                    top: card.top + 14.0,
                    right: card.right - 14.0,
                    bottom: card.top + 14.0 + pv_h,
                }
            } else {
                D2D_RECT_F {
                    left: card.left + 14.0,
                    top: card.top + 14.0,
                    right: card.left + 14.0 + pv_w,
                    bottom: card.top + 14.0 + pv_h,
                }
            };
            unsafe {
                let ctx = &p.st.surface.d2d_ctx;
                if let Ok(bg) = p.st.surface.get_or_create_brush(p.tokens.surface_idle) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: pv_rect,
                            radiusX: p.tokens.radii.sm,
                            radiusY: p.tokens.radii.sm,
                        },
                        &bg,
                    );
                }
                for slot in &space.slots {
                    let sr = D2D_RECT_F {
                        left: pv_rect.left + 4.0 + slot.x * (pv_w - 8.0),
                        top: pv_rect.top + 4.0 + slot.y * (pv_h - 8.0),
                        right: pv_rect.left + 4.0 + (slot.x + slot.w) * (pv_w - 8.0),
                        bottom: pv_rect.top + 4.0 + (slot.y + slot.h) * (pv_h - 8.0),
                    };
                    let slot_r = p.tokens.radii.xs;
                    if let Ok(fb) =
                        p.st.surface
                            .get_or_create_brush(color_with_alpha(p.tokens.accent_soft, 0.90))
                    {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: sr,
                                radiusX: slot_r,
                                radiusY: slot_r,
                            },
                            &fb,
                        );
                    }
                    if let Ok(sb) =
                        p.st.surface
                            .get_or_create_brush(color_with_alpha(p.tokens.accent, 0.78))
                    {
                        ctx.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: sr,
                                radiusX: slot_r,
                                radiusY: slot_r,
                            },
                            &sb,
                            1.0,
                            None,
                        );
                    }
                }
                draw_specular_rim(&p.st.surface, pv_rect, p.tokens.radii.sm, p.tokens, 0.5);

                let text_l = if p.rtl {
                    card.left + 14.0
                } else {
                    pv_rect.right + 14.0
                };
                let text_r = if p.rtl {
                    pv_rect.left - 14.0
                } else {
                    card.right - 14.0
                };
                if let (Some(tf), Ok(tb)) = (
                    p.st.cached_font(
                        p.tokens.typography.body,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        p.rtl,
                    ),
                    p.st.surface.get_or_create_brush(p.tokens.text),
                ) {
                    let nw: Vec<u16> = space.name.encode_utf16().collect();
                    ctx.DrawText(
                        &nw,
                        &tf,
                        &D2D_RECT_F {
                            left: text_l,
                            top: card.top + 14.0,
                            right: text_r,
                            bottom: card.top + 36.0,
                        },
                        &tb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                let mut stems: Vec<String> = Vec::new();
                for slot in &space.slots {
                    let stem = std::path::Path::new(&slot.exe_path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("app");
                    if stems.len() < 4 {
                        stems.push(stem.to_string());
                    }
                }
                let sub = if stems.is_empty() {
                    "0 win".to_string()
                } else if space.slots.len() > 4 {
                    format!("{}  +{}", stems.join(" · "), space.slots.len() - 4)
                } else {
                    stems.join(" · ")
                };
                if let (Some(sf), Ok(sb)) = (
                    p.st.cached_font(
                        p.tokens.typography.caption,
                        FontWeight::Regular,
                        TextAlign::Leading,
                        p.rtl,
                    ),
                    p.st.surface.get_or_create_brush(p.tokens.text_secondary),
                ) {
                    let sw: Vec<u16> = sub.encode_utf16().collect();
                    ctx.DrawText(
                        &sw,
                        &sf,
                        &D2D_RECT_F {
                            left: text_l,
                            top: card.top + 36.0,
                            right: text_r,
                            bottom: card.top + 54.0,
                        },
                        &sb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                // Inline action buttons along bottom of card
                let btn_y = card.bottom - 36.0;
                let btn_h = 26.0;
                let mut btns: Vec<(String, ControlAction, ButtonVariant, f32)> = vec![(
                    p.lang.t("spaces.restore").to_string(),
                    ControlAction::RestoreSpace(space.id),
                    ButtonVariant::Primary,
                    92.0,
                )];
                for tpl in templates.iter().take(3) {
                    let short: String = tpl.name.chars().take(8).collect();
                    let bw =
                        p.st.cached_font(
                            p.tokens.typography.caption,
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            p.rtl,
                        )
                        .map(|cf| {
                            (p.st.surface.measure_text_width(&short, &cf) + 16.0).clamp(40.0, 74.0)
                        })
                        .unwrap_or(56.0);
                    btns.push((
                        short,
                        ControlAction::ApplySpaceTemplate(space.id, tpl.id),
                        ButtonVariant::Secondary,
                        bw,
                    ));
                }
                btns.push((
                    p.lang.t("common.delete").to_string(),
                    ControlAction::DeleteSpace(space.id),
                    ButtonVariant::Danger,
                    button_w(p, p.lang.t("common.delete")).max(72.0),
                ));
                let mut cur_x = if p.rtl { text_r } else { text_l };
                for (lbl, act, var, bw) in btns {
                    let br = if p.rtl {
                        let r = D2D_RECT_F {
                            left: cur_x - bw,
                            top: btn_y,
                            right: cur_x,
                            bottom: btn_y + btn_h,
                        };
                        cur_x -= bw + 6.0;
                        r
                    } else {
                        let r = D2D_RECT_F {
                            left: cur_x,
                            top: btn_y,
                            right: cur_x + bw,
                            bottom: btn_y + btn_h,
                        };
                        cur_x += bw + 6.0;
                        r
                    };
                    let hov = p.is_hovered(br);
                    draw_button(
                        &p.st.surface,
                        br,
                        &lbl,
                        var,
                        ControlState {
                            hovered: hov,
                            pressed: p.is_pressed(br),
                            focused: p.is_ctrl_focused(controls.len()),
                            ..ControlState::normal()
                        },
                        p.tokens,
                        1.0,
                        p.rtl,
                    );
                    if br.bottom > p.view_top && br.top < p.view_bottom {
                        controls.push(HitControl {
                            rect: p.clip(br),
                            action: act,
                            focusable: true,
                        });
                    }
                }
            }
        }
        *y += card_h + p.tokens.space.sm;
    }
}
