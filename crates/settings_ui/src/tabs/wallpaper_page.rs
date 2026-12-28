//! The Wallpaper page.

use super::*;

pub(super) fn render_wallpaper(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let wp = &cfg.wallpaper;
    let bat = &p.st.battery;
    let th = toggle_row_h(p.tokens);
    let sh = slider_row_h(p.tokens);

    if let Ok(mut hits) = p.st.wp.thumb_hit_rects.try_borrow_mut() {
        hits.clear();
    }

    // 1. Live Glass Readability Hero Preview Card
    draw_wallpaper_hero_preview(p, controls, y);

    // 2. Mode, Monitor & Fit
    section_heading(p, y, p.lang.t("wp.sec_mode"));
    let multi_mon = p.st.wp.monitors.len() > 1;
    let solid_row_h = if wp.mode == WallpaperMode::SolidColor {
        info_row_h(p.tokens)
    } else {
        0.0
    };
    let mon_row_h = if multi_mon {
        labeled_seg_row_h(p.tokens)
    } else {
        info_row_h(p.tokens)
    };
    let g1_h = labeled_seg_row_h(p.tokens) * 2.0 + mon_row_h + solid_row_h;
    let mut g1 = InsetGroup::begin(p, *y, g1_h);
    group_segmented_row(
        &mut g1,
        p,
        y,
        Some("wp.mode"),
        Some(p.lang.t("wp.mode")),
        &[
            (
                p.lang.t("wp.mode_picture"),
                wp.mode == WallpaperMode::Picture,
                ControlAction::SetWallpaperMode(WallpaperMode::Picture),
            ),
            (
                p.lang.t("wp.mode_solid"),
                wp.mode == WallpaperMode::SolidColor,
                ControlAction::SetWallpaperMode(WallpaperMode::SolidColor),
            ),
            (
                p.lang.t("wp.mode_slideshow"),
                wp.mode == WallpaperMode::Slideshow,
                ControlAction::SetWallpaperMode(WallpaperMode::Slideshow),
            ),
        ],
        controls,
    );
    if multi_mon {
        let mut mon_items: Vec<(String, bool, ControlAction)> = Vec::new();
        mon_items.push((
            p.lang.t("wp.monitor_all").to_string(),
            p.st.wp.selected_monitor_idx == 0,
            ControlAction::SetWallpaperMonitor(0),
        ));
        for (i, m) in p.st.wp.monitors.iter().enumerate().take(4) {
            mon_items.push((
                wallpaper_monitor_name(m, p.lang),
                p.st.wp.selected_monitor_idx == i + 1,
                ControlAction::SetWallpaperMonitor(i + 1),
            ));
        }
        let borrowed: Vec<(&str, bool, ControlAction)> = mon_items
            .iter()
            .map(|(l, s, a)| (l.as_str(), *s, a.clone()))
            .collect();
        group_segmented_row(
            &mut g1,
            p,
            y,
            Some("wp.monitor"),
            Some(p.lang.t("wp.monitor")),
            &borrowed,
            controls,
        );
    } else {
        let mon_sub =
            p.st.wp
                .monitors
                .first()
                .map(|m| {
                    format!(
                        "{}  ({}×{})",
                        wallpaper_monitor_name(m, p.lang),
                        m.width,
                        m.height
                    )
                })
                .unwrap_or_else(|| p.lang.t("wp.monitor_all").to_string());
        group_info_row(
            &mut g1,
            p,
            y,
            Some("wp.monitor"),
            p.lang.t("wp.monitor"),
            &mon_sub,
            false,
        );
    }
    let fit_items = [
        (
            p.lang.t("wp.fit_fill"),
            wp.fit == WallpaperFit::Fill,
            ControlAction::SetWallpaperFit(WallpaperFit::Fill),
        ),
        (
            p.lang.t("wp.fit_fit"),
            wp.fit == WallpaperFit::Fit,
            ControlAction::SetWallpaperFit(WallpaperFit::Fit),
        ),
        (
            p.lang.t("wp.fit_stretch"),
            wp.fit == WallpaperFit::Stretch,
            ControlAction::SetWallpaperFit(WallpaperFit::Stretch),
        ),
        (
            p.lang.t("wp.fit_tile"),
            wp.fit == WallpaperFit::Tile,
            ControlAction::SetWallpaperFit(WallpaperFit::Tile),
        ),
        (
            p.lang.t("wp.fit_center"),
            wp.fit == WallpaperFit::Center,
            ControlAction::SetWallpaperFit(WallpaperFit::Center),
        ),
        (
            p.lang.t("wp.fit_span"),
            wp.fit == WallpaperFit::Span,
            ControlAction::SetWallpaperFit(WallpaperFit::Span),
        ),
    ];
    group_segmented_row(
        &mut g1,
        p,
        y,
        Some("wp.fit"),
        Some(p.lang.t("wp.fit")),
        &fit_items,
        controls,
    );
    if wp.mode == WallpaperMode::SolidColor {
        let h = info_row_h(p.tokens);
        let row = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + h,
        };
        g1.divider_if_needed(p, *y);
        if p.is_visible(row) {
            let editor_w = button_w(p, p.lang.t("wp.open_color_editor")).max(124.0);
            let slot = draw_settings_row(
                &p.st.surface,
                row,
                p.lang.t("wp.solid_color"),
                Some(p.lang.t("wp.solid_color_desc")),
                32.0 + editor_w,
                ControlState::normal(),
                p.tokens,
                1.0,
                p.rtl,
            );
            let sw = D2D_RECT_F {
                left: if p.rtl { slot.right - 24.0 } else { slot.left },
                top: (slot.top + slot.bottom - 24.0) * 0.5,
                right: if p.rtl { slot.right } else { slot.left + 24.0 },
                bottom: (slot.top + slot.bottom + 24.0) * 0.5,
            };
            let sc = wp.solid_color;
            let sw_rr = D2D1_ROUNDED_RECT {
                rect: sw,
                radiusX: p.tokens.radii.control,
                radiusY: p.tokens.radii.control,
            };
            if let Ok(br) = p.st.surface.get_or_create_brush(D2D1_COLOR_F {
                r: sc[0] as f32 / 255.0,
                g: sc[1] as f32 / 255.0,
                b: sc[2] as f32 / 255.0,
                a: 1.0,
            }) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(&sw_rr, &br);
                }
            }
            draw_specular_rim(&p.st.surface, sw, 7.0, p.tokens, 0.9);
            let btn_r = D2D_RECT_F {
                left: if p.rtl { slot.left } else { slot.left + 32.0 },
                top: (slot.top + slot.bottom - 28.0) * 0.5,
                right: if p.rtl { slot.right - 32.0 } else { slot.right },
                bottom: (slot.top + slot.bottom + 28.0) * 0.5,
            };
            draw_button(
                &p.st.surface,
                btn_r,
                p.lang.t("wp.open_color_editor"),
                ButtonVariant::Secondary,
                ControlState {
                    hovered: p.is_hovered(btn_r),
                    pressed: p.is_pressed(btn_r),
                    focused: p.is_ctrl_focused(controls.len()),
                    disabled: false,
                },
                p.tokens,
                1.0,
                p.rtl,
            );
            if btn_r.bottom > p.view_top && btn_r.top < p.view_bottom {
                controls.push(HitControl {
                    rect: p.clip(btn_r),
                    action: ControlAction::OpenWallpaperSolidColorEditor,
                    focusable: true,
                });
            }
        }
        *y += h;
    }
    g1.end(p, y);

    // Render Slideshow directly above Gallery only when Slideshow mode is active;
    // otherwise show Wallpaper Gallery immediately under Display & Mode so the
    // 18-wallpaper grid sits front-and-center above the fold.
    let render_slideshow = |p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32| {
        section_heading(p, y, p.lang.t("wp.sec_slideshow"));
        let nav_row_h = 44.0;
        let ss_h = info_row_h(p.tokens) + nav_row_h + labeled_seg_row_h(p.tokens) + th * 2.0;
        let mut gs = InsetGroup::begin(p, *y, ss_h);
        let src_folder_txt = if wp.slideshow_folder.trim().is_empty() {
            p.lang.t("wp.slideshow_pack").to_string()
        } else {
            wp.slideshow_folder.clone()
        };
        {
            let h = info_row_h(p.tokens);
            let row = D2D_RECT_F {
                left: p.cx0,
                top: *y,
                right: p.cx1,
                bottom: *y + h,
            };
            gs.divider_if_needed(p, *y);
            if p.is_visible(row) {
                let choose_w = button_w(p, p.lang.t("wp.choose_folder")).max(105.0);
                let add_w = button_w(p, p.lang.t("wp.add_folder")).max(105.0);
                let slot = draw_settings_row(
                    &p.st.surface,
                    row,
                    p.lang.t("wp.slideshow_folder"),
                    Some(&src_folder_txt),
                    choose_w + 8.0 + add_w,
                    ControlState::normal(),
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                let btn_y = (slot.top + slot.bottom - 26.0) * 0.5;
                let b1 = D2D_RECT_F {
                    left: slot.left,
                    top: btn_y,
                    right: slot.left + choose_w,
                    bottom: btn_y + 26.0,
                };
                let b2 = D2D_RECT_F {
                    left: slot.left + choose_w + 8.0,
                    top: btn_y,
                    right: slot.right,
                    bottom: btn_y + 26.0,
                };
                draw_button(
                    &p.st.surface,
                    b1,
                    p.lang.t("wp.choose_folder"),
                    ButtonVariant::Secondary,
                    ControlState {
                        hovered: p.is_hovered(b1),
                        pressed: p.is_pressed(b1),
                        ..ControlState::normal()
                    },
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                draw_button(
                    &p.st.surface,
                    b2,
                    p.lang.t("wp.add_folder"),
                    ButtonVariant::Secondary,
                    ControlState {
                        hovered: p.is_hovered(b2),
                        pressed: p.is_pressed(b2),
                        ..ControlState::normal()
                    },
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                if b1.bottom > p.view_top && b1.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: p.clip(b1),
                        action: ControlAction::ChooseSlideshowFolder,
                        focusable: true,
                    });
                    controls.push(HitControl {
                        rect: p.clip(b2),
                        action: ControlAction::AddSlideshowFolder,
                        focusable: true,
                    });
                }
            }
            *y += h;
        }
        {
            let row = D2D_RECT_F {
                left: p.cx0,
                top: *y,
                right: p.cx1,
                bottom: *y + nav_row_h,
            };
            gs.divider_if_needed(p, *y);
            if p.is_visible(row) {
                let pad = p.tokens.metrics.card_padding;
                let btn_y = (row.top + row.bottom - 26.0) * 0.5;
                let btn_w = button_w(p, p.lang.t("wp.prev_wallpaper"))
                    .max(button_w(p, p.lang.t("wp.next_wallpaper")))
                    .max(136.0);
                let (bp, bn) = if p.rtl {
                    (
                        D2D_RECT_F {
                            left: row.right - pad - btn_w,
                            top: btn_y,
                            right: row.right - pad,
                            bottom: btn_y + 26.0,
                        },
                        D2D_RECT_F {
                            left: row.right - pad - btn_w * 2.0 - 8.0,
                            top: btn_y,
                            right: row.right - pad - btn_w - 8.0,
                            bottom: btn_y + 26.0,
                        },
                    )
                } else {
                    (
                        D2D_RECT_F {
                            left: row.left + pad,
                            top: btn_y,
                            right: row.left + pad + btn_w,
                            bottom: btn_y + 26.0,
                        },
                        D2D_RECT_F {
                            left: row.left + pad + btn_w + 8.0,
                            top: btn_y,
                            right: row.left + pad + btn_w * 2.0 + 8.0,
                            bottom: btn_y + 26.0,
                        },
                    )
                };
                draw_button(
                    &p.st.surface,
                    bp,
                    p.lang.t("wp.prev_wallpaper"),
                    ButtonVariant::Secondary,
                    ControlState {
                        hovered: p.is_hovered(bp),
                        pressed: p.is_pressed(bp),
                        ..ControlState::normal()
                    },
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                draw_button(
                    &p.st.surface,
                    bn,
                    p.lang.t("wp.next_wallpaper"),
                    ButtonVariant::Secondary,
                    ControlState {
                        hovered: p.is_hovered(bn),
                        pressed: p.is_pressed(bn),
                        ..ControlState::normal()
                    },
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                if bp.bottom > p.view_top && bp.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: p.clip(bp),
                        action: ControlAction::SlideshowPrevWallpaper,
                        focusable: true,
                    });
                    controls.push(HitControl {
                        rect: p.clip(bn),
                        action: ControlAction::SlideshowNextWallpaper,
                        focusable: true,
                    });
                }
            }
            *y += nav_row_h;
        }
        let iv_labels: Vec<(&str, bool, ControlAction)> = WALLPAPER_SLIDESHOW_INTERVALS
            .iter()
            .map(|&m| {
                let lbl = match m {
                    1 => "1m",
                    10 => "10m",
                    30 => "30m",
                    60 => "1h",
                    360 => "6h",
                    _ => "1d",
                };
                (
                    lbl,
                    wp.slideshow_interval_mins == m,
                    ControlAction::SetSlideshowInterval(m),
                )
            })
            .collect();
        group_segmented_row(
            &mut gs,
            p,
            y,
            Some("wp.slideshow_interval"),
            Some(p.lang.t("wp.slideshow_interval")),
            &iv_labels,
            controls,
        );
        group_toggle_row(
            &mut gs,
            p,
            y,
            "wp.slideshow_shuffle",
            p.lang.t("wp.slideshow_shuffle"),
            p.lang.t("wp.slideshow_shuffle_desc"),
            wp.slideshow_shuffle,
            ControlAction::ToggleSlideshowShuffle,
            controls,
        );
        group_toggle_row(
            &mut gs,
            p,
            y,
            "wp.slideshow_pause_on_battery",
            p.lang.t("wp.slideshow_battery"),
            p.lang.t("wp.slideshow_battery_desc"),
            wp.slideshow_pause_on_battery,
            ControlAction::ToggleSlideshowPauseBattery,
            controls,
        );
        gs.end(p, y);
    };

    if wp.mode == WallpaperMode::Slideshow {
        render_slideshow(p, controls, y);
    }

    // 4. Wallpaper Gallery with calm VisionOS filter pills + 3-column 16:9 grid
    section_heading(p, y, p.lang.t("wp.sec_gallery"));
    let filter_r = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + 32.0,
    };
    draw_segmented_in_rect(
        p,
        filter_r,
        Some("wp.filter"),
        &[
            (
                p.lang.t("wp.filter_all"),
                p.st.wp.filter == WallpaperFilter::All,
                ControlAction::SetWallpaperFilter(WallpaperFilter::All),
            ),
            (
                p.lang.t("wp.filter_pack"),
                p.st.wp.filter == WallpaperFilter::BundledPack,
                ControlAction::SetWallpaperFilter(WallpaperFilter::BundledPack),
            ),
            (
                p.lang.t("wp.filter_custom"),
                p.st.wp.filter == WallpaperFilter::Custom,
                ControlAction::SetWallpaperFilter(WallpaperFilter::Custom),
            ),
            (
                p.lang.t("wp.filter_day_night"),
                p.st.wp.filter == WallpaperFilter::DayNight,
                ControlAction::SetWallpaperFilter(WallpaperFilter::DayNight),
            ),
        ],
        controls,
    );
    *y += 38.0;
    let hint_r = D2D_RECT_F {
        left: p.cx0 + 2.0,
        top: *y,
        right: p.cx1 - 2.0,
        bottom: *y + 18.0,
    };
    if p.is_visible(hint_r) {
        draw_text_line(
            p.st,
            p.lang.t("wp.drop_hint"),
            p.tokens.typography.caption,
            FontWeight::Regular,
            TextAlign::Leading,
            p.rtl,
            hint_r,
            p.tokens.text_secondary,
        );
    }
    *y += 24.0;

    let filtered: Vec<_> =
        p.st.wp
            .catalog
            .iter()
            .filter(|it| match p.st.wp.filter {
                WallpaperFilter::All => true,
                WallpaperFilter::BundledPack => it.source == WallpaperSource::BundledPack,
                WallpaperFilter::Custom => it.source == WallpaperSource::CustomImport,
                WallpaperFilter::DayNight => {
                    let ps = it.path.to_string_lossy();
                    (!wp.day_wallpaper.is_empty() && ps.eq_ignore_ascii_case(&wp.day_wallpaper))
                        || (!wp.night_wallpaper.is_empty()
                            && ps.eq_ignore_ascii_case(&wp.night_wallpaper))
                }
            })
            .collect();

    let cols = 3usize;
    let grid_gap = 12.0;
    let total_w = (p.cx1 - p.cx0).max(240.0);
    let card_w = (total_w - grid_gap * (cols - 1) as f32) / cols as f32;
    let card_h = (card_w * 9.0 / 16.0).clamp(76.0, 128.0);
    let card_rad = p
        .tokens
        .radii
        .inner(p.tokens.radii.card, 4.0)
        .clamp(8.0, 14.0);

    if filtered.is_empty() {
        let empty_r = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + 92.0,
        };
        if p.is_visible(empty_r) {
            draw_inset_group(&p.st.surface, empty_r, p.tokens, 1.0);
            draw_text_line(
                p.st,
                p.lang.t("wp.not_set"),
                p.tokens.typography.secondary,
                FontWeight::Medium,
                TextAlign::Center,
                p.rtl,
                empty_r,
                p.tokens.text_secondary,
            );
        }
        *y += 104.0;
    } else {
        for (idx, item) in filtered.iter().enumerate() {
            let row = idx / cols;
            let col_raw = idx % cols;
            let col = if p.rtl { cols - 1 - col_raw } else { col_raw };
            let cx = p.cx0 + col as f32 * (card_w + grid_gap);
            let cy = *y + row as f32 * (card_h + grid_gap);
            let rect = D2D_RECT_F {
                left: cx,
                top: cy,
                right: cx + card_w,
                bottom: cy + card_h,
            };
            if p.is_visible(rect) {
                let path_str = item.path.to_string_lossy();
                let is_selected = !p.st.wp.selected_path.is_empty()
                    && path_str.eq_ignore_ascii_case(&p.st.wp.selected_path);
                let applied = &p.st.draft_mgr.committed.config.wallpaper.active_wallpaper;
                let is_active = !applied.is_empty() && path_str.eq_ignore_ascii_case(applied);
                let is_day = !wp.day_wallpaper.is_empty()
                    && path_str.eq_ignore_ascii_case(&wp.day_wallpaper);
                let is_night = !wp.night_wallpaper.is_empty()
                    && path_str.eq_ignore_ascii_case(&wp.night_wallpaper);

                let rr = D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: card_rad,
                    radiusY: card_rad,
                };
                if let Some(bmp) = p.st.wp.thumbs.peek(&path_str) {
                    draw_rounded_bitmap(p.st, bmp, rect, card_rad);
                } else if let Ok(br) = p.st.surface.get_or_create_brush(p.tokens.surface_idle) {
                    unsafe {
                        p.st.surface.d2d_ctx.FillRoundedRectangle(&rr, &br);
                    }
                }
                if is_selected {
                    if let Ok(ab) = p.st.surface.get_or_create_brush(p.tokens.accent) {
                        unsafe {
                            p.st.surface
                                .d2d_ctx
                                .DrawRoundedRectangle(&rr, &ab, 2.4, None);
                        }
                    }
                } else if p.is_hovered(rect) {
                    draw_specular_rim(&p.st.surface, rect, card_rad, p.tokens, 1.15);
                } else {
                    draw_specular_rim(&p.st.surface, rect, card_rad, p.tokens, 0.55);
                }

                // Corner badges for Day / Night / Active
                let mut badge_x = rect.right - 22.0;
                for (show, glyph, tone) in [
                    (is_active, "✓", SemanticBadgeTone::Success),
                    (is_night, "☾", SemanticBadgeTone::Accent),
                    (is_day, "☀", SemanticBadgeTone::Amber),
                ] {
                    if show {
                        let br_r = D2D_RECT_F {
                            left: badge_x,
                            top: rect.top + 6.0,
                            right: badge_x + 16.0,
                            bottom: rect.top + 22.0,
                        };
                        draw_semantic_badge(&p.st.surface, br_r, glyph, tone, p.tokens);
                        badge_x -= 20.0;
                    }
                }

                if is_selected || p.is_hovered(rect) {
                    let cap_r = D2D_RECT_F {
                        left: rect.left + 6.0,
                        top: rect.bottom - 22.0,
                        right: rect.right - 6.0,
                        bottom: rect.bottom - 5.0,
                    };
                    let cap_bg = D2D1_COLOR_F {
                        r: 0.06,
                        g: 0.06,
                        b: 0.07,
                        a: 0.68,
                    };
                    let cap_rr = D2D1_ROUNDED_RECT {
                        rect: cap_r,
                        radiusX: p.tokens.radii.sm,
                        radiusY: p.tokens.radii.sm,
                    };
                    if let Ok(br) = p.st.surface.get_or_create_brush(cap_bg) {
                        unsafe {
                            p.st.surface.d2d_ctx.FillRoundedRectangle(&cap_rr, &br);
                        }
                    }
                    draw_text_line(
                        p.st,
                        &item.display_name,
                        glass_core::T_CAPTION,
                        FontWeight::Medium,
                        TextAlign::Center,
                        false,
                        cap_r,
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.96,
                        },
                    );
                }

                if rect.bottom > p.view_top && rect.top < p.view_bottom {
                    let clipped = p.clip(rect);
                    if let Ok(mut hits) = p.st.wp.thumb_hit_rects.try_borrow_mut() {
                        hits.push((clipped, item.path.clone(), item.source));
                    }
                    controls.push(HitControl {
                        rect: clipped,
                        action: ControlAction::SelectWallpaperThumb(item.path.clone()),
                        focusable: true,
                    });
                }
            }
        }
        let rows = filtered.len().div_ceil(cols);
        *y += rows as f32 * (card_h + grid_gap) + 6.0;
    }

    // 5. Dynamic Day / Night Pair
    section_heading(p, y, p.lang.t("wp.sec_day_night"));
    let dn_h = 84.0 + info_row_h(p.tokens) - 18.0;
    let mut gdn = InsetGroup::begin(p, *y, dn_h);
    let slot_row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + 84.0,
    };
    gdn.divider_if_needed(p, *y);
    if p.is_visible(slot_row) {
        let pad = p.tokens.metrics.card_padding;
        let half_w = ((slot_row.right - slot_row.left) - pad * 2.0 - 12.0) * 0.5;
        let clear_w = button_w(p, p.lang.t("wp.clear")).max(54.0);
        for (i, (label, path_val, clear_act)) in [
            (
                p.lang.t("wp.day_slot"),
                wp.day_wallpaper.as_str(),
                ControlAction::ClearDayWallpaper,
            ),
            (
                p.lang.t("wp.night_slot"),
                wp.night_wallpaper.as_str(),
                ControlAction::ClearNightWallpaper,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let x0 = slot_row.left + pad + i as f32 * (half_w + 12.0);
            let card_r = D2D_RECT_F {
                left: x0,
                top: slot_row.top + 10.0,
                right: x0 + half_w,
                bottom: slot_row.bottom - 10.0,
            };
            let thumb_r = D2D_RECT_F {
                left: card_r.left,
                top: card_r.top,
                right: card_r.left + 96.0,
                bottom: card_r.bottom,
            };
            let trr = D2D1_ROUNDED_RECT {
                rect: thumb_r,
                radiusX: p.tokens.radii.control,
                radiusY: p.tokens.radii.control,
            };
            if !path_val.is_empty() {
                if let Some(bmp) = p.st.wp.thumbs.peek(path_val) {
                    draw_rounded_bitmap(p.st, bmp, thumb_r, 8.0);
                } else if let Ok(br) = p.st.surface.get_or_create_brush(p.tokens.accent_soft) {
                    unsafe {
                        p.st.surface.d2d_ctx.FillRoundedRectangle(&trr, &br);
                    }
                }
            } else if let Ok(br) = p.st.surface.get_or_create_brush(p.tokens.surface_idle) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(&trr, &br);
                }
            }
            draw_specular_rim(&p.st.surface, thumb_r, 8.0, p.tokens, 0.7);
            let name = if path_val.is_empty() {
                p.lang.t("wp.not_set").to_string()
            } else {
                std::path::Path::new(path_val)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Wallpaper")
                    .to_string()
            };
            draw_text_line(
                p.st,
                label,
                glass_core::T_SECONDARY,
                FontWeight::SemiBold,
                TextAlign::Leading,
                p.rtl,
                D2D_RECT_F {
                    left: thumb_r.right + 10.0,
                    top: card_r.top + 6.0,
                    right: card_r.right,
                    bottom: card_r.top + 26.0,
                },
                p.tokens.text,
            );
            draw_text_line(
                p.st,
                &name,
                glass_core::T_CAPTION,
                FontWeight::Regular,
                TextAlign::Leading,
                p.rtl,
                D2D_RECT_F {
                    left: thumb_r.right + 10.0,
                    top: card_r.top + 26.0,
                    right: card_r.right - clear_w - 6.0,
                    bottom: card_r.bottom - 6.0,
                },
                p.tokens.text_secondary,
            );
            if !path_val.is_empty() {
                let clr_r = D2D_RECT_F {
                    left: card_r.right - clear_w,
                    top: card_r.top + 32.0,
                    right: card_r.right,
                    bottom: card_r.top + 56.0,
                };
                draw_button(
                    &p.st.surface,
                    clr_r,
                    p.lang.t("wp.clear"),
                    ButtonVariant::Secondary,
                    ControlState {
                        hovered: p.is_hovered(clr_r),
                        pressed: p.is_pressed(clr_r),
                        ..ControlState::normal()
                    },
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                if clr_r.bottom > p.view_top && clr_r.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: p.clip(clr_r),
                        action: clear_act,
                        focusable: true,
                    });
                }
            }
        }
    }
    *y += 84.0;
    let desc_h = info_row_h(p.tokens) - 18.0;
    let desc_r = D2D_RECT_F {
        left: p.cx0 + p.tokens.metrics.card_padding,
        top: *y,
        right: p.cx1 - p.tokens.metrics.card_padding,
        bottom: *y + desc_h,
    };
    if p.is_visible(desc_r) {
        draw_text_line(
            p.st,
            p.lang.t("wp.day_night_desc"),
            p.tokens.typography.caption,
            FontWeight::Regular,
            TextAlign::Leading,
            p.rtl,
            desc_r,
            p.tokens.text_secondary,
        );
    }
    *y += desc_h;
    gdn.end(p, y);

    // 6. Lightweight Pre-Rendered Effects & Accent Matching
    section_heading(p, y, p.lang.t("wp.sec_effects"));
    let gfx_h = sh * 2.0 + th + info_row_h(p.tokens);
    let mut gg = InsetGroup::begin(p, *y, gfx_h);
    group_slider_row(
        &mut gg,
        p,
        y,
        "wp.dim_pct",
        p.lang.t("wp.dim_pct"),
        p.lang.t("wp.dim_pct_desc"),
        SliderKind::WallpaperDim,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut gg,
        p,
        y,
        "wp.blur_pct",
        p.lang.t("wp.blur_pct"),
        p.lang.t("wp.blur_pct_desc"),
        SliderKind::WallpaperBlur,
        cfg,
        bat,
        sliders,
    );
    group_toggle_row(
        &mut gg,
        p,
        y,
        "wp.auto_accent",
        p.lang.t("wp.auto_accent"),
        p.lang.t("wp.auto_accent_desc"),
        wp.auto_accent_from_wallpaper,
        ControlAction::ToggleWallpaperAutoAccent,
        controls,
    );
    {
        let h = info_row_h(p.tokens);
        let row = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + h,
        };
        let _ = p.note_setting_y("wp.clear_fx_cache", *y);
        gg.divider_if_needed(p, *y);
        if p.is_visible(row) {
            let clear_w = button_w(p, p.lang.t("wp.clear")).max(84.0);
            let slot = draw_settings_row(
                &p.st.surface,
                row,
                p.lang.t("wp.clear_fx_cache"),
                Some(p.lang.t("wp.clear_fx_cache_desc")),
                108.0 + clear_w,
                ControlState::normal(),
                p.tokens,
                1.0,
                p.rtl,
            );
            let mb = p.st.wp.fx_cache_bytes as f64 / (1024.0 * 1024.0);
            let sz_txt = if mb >= 1.0 {
                format!("{mb:.1} MB")
            } else {
                format!("{:.0} KB", p.st.wp.fx_cache_bytes as f64 / 1024.0)
            };
            p.st.surface.draw_tabular_line(
                &sz_txt,
                glass_core::T_CAPTION,
                FontWeight::Medium,
                TextAlign::Trailing,
                false,
                D2D_RECT_F {
                    left: slot.left,
                    top: slot.top,
                    right: slot.right - clear_w - 8.0,
                    bottom: slot.bottom,
                },
                p.tokens.text_secondary,
            );
            let btn_r = D2D_RECT_F {
                left: slot.right - clear_w,
                top: (slot.top + slot.bottom - 26.0) * 0.5,
                right: slot.right,
                bottom: (slot.top + slot.bottom + 26.0) * 0.5,
            };
            draw_button(
                &p.st.surface,
                btn_r,
                p.lang.t("wp.clear"),
                ButtonVariant::Secondary,
                ControlState {
                    hovered: p.is_hovered(btn_r),
                    pressed: p.is_pressed(btn_r),
                    ..ControlState::normal()
                },
                p.tokens,
                1.0,
                p.rtl,
            );
            if btn_r.bottom > p.view_top && btn_r.top < p.view_bottom {
                controls.push(HitControl {
                    rect: p.clip(btn_r),
                    action: ControlAction::ClearWallpaperFxCache,
                    focusable: true,
                });
            }
        }
        *y += h;
    }
    gg.end(p, y);
    if wp.mode != WallpaperMode::Slideshow {
        render_slideshow(p, controls, y);
    }
}
