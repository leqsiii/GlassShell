//! Where every part of the panel stands: tiles, pages, sliders and footer.

use super::*;

#[derive(Clone)]
pub(super) struct CcCustomizeRow {
    pub(super) row_rect: D2D_RECT_F,
    pub(super) label: String,
    pub(super) kind: CcCustomizeRowKind,
}

#[derive(Clone, Copy)]
pub(super) enum CcCustomizeRowKind {
    Tile {
        idx: usize,
        visible: bool,
        grip_rect: D2D_RECT_F,
        toggle_rect: D2D_RECT_F,
    },
    AddApp,
    CustomApp {
        app_idx: usize,
        remove_rect: D2D_RECT_F,
    },
}

#[derive(Clone)]
pub(super) struct CcLayout {
    pub(super) total_height: f32,
    pub(super) media_rect: Option<D2D_RECT_F>,
    pub(super) media_pill_rect: Option<D2D_RECT_F>,
    pub(super) media_art_rect: Option<D2D_RECT_F>,
    pub(super) media_info_rect: Option<D2D_RECT_F>,
    pub(super) media_prev_rect: Option<D2D_RECT_F>,
    pub(super) media_play_rect: Option<D2D_RECT_F>,
    pub(super) media_next_rect: Option<D2D_RECT_F>,
    pub(super) media_open_rect: Option<D2D_RECT_F>,
    pub(super) media_divider_y: Option<f32>,
    pub(super) panel_top: f32,
    pub(super) grid_area: Option<D2D_RECT_F>,
    pub(super) tiles: Vec<(CcHitTarget, Option<CcHitTarget>, D2D_RECT_F, D2D_RECT_F)>,
    pub(super) pager_dots: Vec<(usize, D2D_RECT_F)>,
    pub(super) sliders_divider_y: Option<f32>,
    pub(super) sliders_visible: bool,
    pub(super) bright_slider_rect: D2D_RECT_F,
    pub(super) bright_pct_rect: D2D_RECT_F,
    pub(super) display_drill_rect: D2D_RECT_F,
    pub(super) mute_btn_rect: D2D_RECT_F,
    pub(super) vol_slider_rect: D2D_RECT_F,
    pub(super) vol_pct_rect: D2D_RECT_F,
    pub(super) vol_mixer_rect: D2D_RECT_F,
    pub(super) apps_divider_y: Option<f32>,
    pub(super) custom_app_rects: Vec<(usize, D2D_RECT_F, D2D_RECT_F)>,
    pub(super) add_app_rect: Option<D2D_RECT_F>,
    pub(super) footer_divider_y: f32,
    pub(super) battery_pill_rect: Option<D2D_RECT_F>,
    pub(super) edit_controls_rect: D2D_RECT_F,
    pub(super) power_btn_rect: D2D_RECT_F,
    pub(super) settings_btn_rect: D2D_RECT_F,
    #[allow(dead_code)]
    pub(super) subpage_header_bottom: Option<f32>,
    pub(super) subpage_back_rect: Option<D2D_RECT_F>,
    pub(super) subpage_gear_rect: Option<(CcHitTarget, D2D_RECT_F)>,
    pub(super) subpage_rows: Vec<(CcHitTarget, D2D_RECT_F)>,
    pub(super) customize_reset_rect: Option<D2D_RECT_F>,
    pub(super) customize_rows: Vec<CcCustomizeRow>,
    pub(super) customize_total_items: usize,
    pub(super) customize_visible_items: usize,
}

pub(super) fn tile_def_from_id(id: &str) -> Option<(CcHitTarget, Option<CcHitTarget>)> {
    match id {
        "wifi" => Some((CcHitTarget::WifiToggle, Some(CcHitTarget::WifiOpen))),
        "bluetooth" => Some((CcHitTarget::BtToggle, Some(CcHitTarget::BtOpen))),
        "studio" => Some((CcHitTarget::StudioEffects, None)),
        "airplane" => Some((CcHitTarget::Airplane, None)),
        "accessibility" => Some((CcHitTarget::Accessibility, None)),
        "energy_saver" => Some((CcHitTarget::EnergySaver, None)),
        "night_light" => Some((
            CcHitTarget::NightLight,
            (!glass_win_shell::package::is_packaged()).then_some(CcHitTarget::NightLightOpen),
        )),
        "focus_dnd" => Some((CcHitTarget::FocusDnd, None)),
        "hotspot" => Some((CcHitTarget::Hotspot, None)),
        "projection" => Some((CcHitTarget::Projection, Some(CcHitTarget::ProjectionOpen))),
        "theme" => Some((CcHitTarget::ThemeToggle, None)),
        "awake" => Some((CcHitTarget::Awake, None)),
        _ => None,
    }
}

pub(super) fn tile_display_name(id: &str, lang: UiLang) -> String {
    match id {
        "wifi" => lang.t("mod.wifi").to_string(),
        "bluetooth" => lang.t("mod.bluetooth").to_string(),
        "studio" => lang.t("cc.studio_effects").to_string(),
        "airplane" => lang.t("cc.airplane_mode").to_string(),
        "accessibility" => lang.t("cc.accessibility").to_string(),
        "energy_saver" => lang.t("cc.energy_saver").to_string(),
        "night_light" => lang.t("cc.night_light").to_string(),
        "focus_dnd" => lang.t("cc.focus_dnd").to_string(),
        "hotspot" => lang.t("cc.hotspot").to_string(),
        "projection" => lang.t("cc.project").to_string(),
        "theme" => lang.t("cc.theme_dark").to_string(),
        "awake" => lang.t("cc.keep_awake").to_string(),
        other => other.to_string(),
    }
}

/// Filters visible tiles for the active hardware matrix without mutating user preferences.
pub(super) fn visible_tile_ids_for_hw(
    cfg: &ControlCenterConfig,
    hw: CcHardwareFlags,
) -> Vec<String> {
    cfg.visible_tiles()
        .into_iter()
        .filter(|id| match id.as_str() {
            "energy_saver" => hw.battery_present,
            "bluetooth" => hw.bt_available,
            _ => true,
        })
        .collect()
}

pub(super) fn page_count_for_hw(cfg: &ControlCenterConfig, hw: CcHardwareFlags) -> usize {
    let n = visible_tile_ids_for_hw(cfg, hw).len().max(1);
    n.div_ceil(6)
}

#[cfg(test)]
pub(super) fn page_count_for_cfg(cfg: &ControlCenterConfig) -> usize {
    page_count_for_hw(cfg, CcHardwareFlags::default())
}

pub(super) fn page_tile_defs_for_hw(
    cfg: &ControlCenterConfig,
    hw: CcHardwareFlags,
    page: usize,
) -> Vec<(CcHitTarget, Option<CcHitTarget>)> {
    let vis = visible_tile_ids_for_hw(cfg, hw);
    let start = page.saturating_mul(6);
    if start >= vis.len() {
        return Vec::new();
    }
    let end = (start + 6).min(vis.len());
    vis[start..end]
        .iter()
        .filter_map(|id| tile_def_from_id(id))
        .collect()
}

pub(super) fn all_tile_defs(page: usize) -> Vec<(CcHitTarget, Option<CcHitTarget>)> {
    let all_cfg = ControlCenterConfig {
        hidden_tiles: Vec::new(),
        ..ControlCenterConfig::default()
    };
    page_tile_defs_for_hw(&all_cfg, CcHardwareFlags::default(), page)
}

#[cfg(test)]
pub(super) fn page_tile_defs(page: usize) -> Vec<(CcHitTarget, Option<CcHitTarget>)> {
    page_tile_defs_for_hw(
        &ControlCenterConfig::default(),
        CcHardwareFlags::default(),
        page,
    )
}

pub(super) fn build_tiles_for_page(
    width: f32,
    gy: f32,
    cfg: &ControlCenterConfig,
    hw: CcHardwareFlags,
    page: usize,
) -> (
    D2D_RECT_F,
    Vec<(CcHitTarget, Option<CcHitTarget>, D2D_RECT_F, D2D_RECT_F)>,
) {
    let page_count = page_count_for_hw(cfg, hw);
    let defs = page_tile_defs_for_hw(cfg, hw, page);
    let cols = 3usize;
    let rows = if page_count == 1 && defs.len() <= 3 {
        1usize
    } else {
        2usize
    };
    // Full-width centered 3x2 grid (vertical right-side pager rail removed per Sheet 03).
    let grid_w = width - OUTER_PAD * 2.0;
    let col_w = (grid_w - TILE_GAP_X * (cols as f32 - 1.0)) / cols as f32;
    let grid_h = TILE_CELL_H * rows as f32 + if rows > 1 { TILE_GAP_Y } else { 0.0 };
    let grid_area = D2D_RECT_F {
        left: OUTER_PAD,
        top: gy,
        right: OUTER_PAD + grid_w,
        bottom: gy + grid_h,
    };
    let mut tiles = Vec::with_capacity(defs.len());
    for (i, &(primary, secondary)) in defs.iter().enumerate() {
        let r = i / cols;
        let c = i % cols;
        let bx = OUTER_PAD + c as f32 * (col_w + TILE_GAP_X);
        let by = gy + r as f32 * (TILE_CELL_H + TILE_GAP_Y);
        let btn_rect = D2D_RECT_F {
            left: bx,
            top: by,
            right: bx + col_w,
            bottom: by + TILE_BTN_H,
        };
        let label_rect = D2D_RECT_F {
            left: bx - 3.0,
            top: by + TILE_BTN_H + 5.0,
            right: bx + col_w + 3.0,
            bottom: by + TILE_CELL_H + 3.0,
        };
        tiles.push((primary, secondary, btn_rect, label_rect));
    }
    (grid_area, tiles)
}

pub(super) fn customize_subview_layout(
    width: f32,
    panel_top: f32,
    cfg: &ControlCenterConfig,
    hw: CcHardwareFlags,
    lang: UiLang,
    scroll: usize,
) -> (
    D2D_RECT_F,
    D2D_RECT_F,
    f32,
    Vec<CcCustomizeRow>,
    usize,
    usize,
    f32,
) {
    let hy = panel_top + 10.0;
    let back_rect = D2D_RECT_F {
        left: OUTER_PAD,
        top: hy,
        right: OUTER_PAD + 28.0,
        bottom: hy + 28.0,
    };
    let reset_rect = D2D_RECT_F {
        left: width - OUTER_PAD - 62.0,
        top: hy + 1.0,
        right: width - OUTER_PAD,
        bottom: hy + 27.0,
    };
    let header_bottom = panel_top + SUBPAGE_HEADER_H;

    let order = cfg.normalized_tile_order();
    let mut all_items: Vec<(String, CcCustomizeRowKind)> =
        Vec::with_capacity(order.len() + 1 + cfg.custom_apps.len());
    for (idx, id) in order.iter().enumerate() {
        let display_label = if id == "wifi" && !hw.wifi_has_adapter {
            lang.t("wifi.ethernet").to_string()
        } else {
            tile_display_name(id, lang)
        };
        all_items.push((
            display_label,
            CcCustomizeRowKind::Tile {
                idx,
                visible: !cfg.is_tile_hidden(id),
                grip_rect: D2D_RECT_F::default(),
                toggle_rect: D2D_RECT_F::default(),
            },
        ));
    }
    all_items.push((
        lang.t("cc.add_app_exe").to_string(),
        CcCustomizeRowKind::AddApp,
    ));
    for (app_idx, app) in cfg.custom_apps.iter().enumerate() {
        all_items.push((
            app.name.clone(),
            CcCustomizeRowKind::CustomApp {
                app_idx,
                remove_rect: D2D_RECT_F::default(),
            },
        ));
    }

    let total_items = all_items.len();
    // Variant 1 hides Now Playing & Sliders so Edit Controls breathes cleanly with minimal scrolling.
    const MAX_VISIBLE_ROWS: usize = 12;
    let max_scroll = total_items.saturating_sub(MAX_VISIBLE_ROWS);
    let start = scroll.min(max_scroll);
    let end = (start + MAX_VISIBLE_ROWS).min(total_items);

    let mut ry = header_bottom + 4.0;
    let row_h = 33.0_f32;
    let mut rows = Vec::with_capacity(end.saturating_sub(start));
    for (label, kind) in all_items
        .into_iter()
        .skip(start)
        .take(end.saturating_sub(start))
    {
        let rr = D2D_RECT_F {
            left: OUTER_PAD,
            top: ry,
            right: width - OUTER_PAD,
            bottom: ry + row_h,
        };
        let resolved_kind = match kind {
            CcCustomizeRowKind::Tile { idx, visible, .. } => {
                let grip_rect = D2D_RECT_F {
                    left: rr.left,
                    top: rr.top,
                    right: rr.left + 26.0,
                    bottom: rr.bottom,
                };
                let toggle_rect = D2D_RECT_F {
                    left: rr.right - 38.0,
                    top: rr.top + 4.0,
                    right: rr.right,
                    bottom: rr.bottom - 4.0,
                };
                CcCustomizeRowKind::Tile {
                    idx,
                    visible,
                    grip_rect,
                    toggle_rect,
                }
            }
            CcCustomizeRowKind::AddApp => CcCustomizeRowKind::AddApp,
            CcCustomizeRowKind::CustomApp { app_idx, .. } => {
                let remove_rect = D2D_RECT_F {
                    left: rr.right - 28.0,
                    top: rr.top + 3.0,
                    right: rr.right - 2.0,
                    bottom: rr.bottom - 3.0,
                };
                CcCustomizeRowKind::CustomApp {
                    app_idx,
                    remove_rect,
                }
            }
        };
        rows.push(CcCustomizeRow {
            row_rect: rr,
            label,
            kind: resolved_kind,
        });
        ry += row_h;
    }

    let visible_items = rows.len();
    (
        back_rect,
        reset_rect,
        header_bottom,
        rows,
        total_items,
        visible_items,
        ry + 6.0,
    )
}

pub(super) fn subview_rows_for(
    width: f32,
    panel_top: f32,
    view: CcView,
) -> (
    D2D_RECT_F,
    Option<(CcHitTarget, D2D_RECT_F)>,
    f32,
    Vec<(CcHitTarget, D2D_RECT_F)>,
    f32,
) {
    let hy = panel_top + 10.0;
    let back_rect = D2D_RECT_F {
        left: OUTER_PAD,
        top: hy,
        right: OUTER_PAD + 28.0,
        bottom: hy + 28.0,
    };
    let header_gear_rect = D2D_RECT_F {
        left: width - OUTER_PAD - 28.0,
        top: hy,
        right: width - OUTER_PAD,
        bottom: hy + 28.0,
    };
    let header_bottom = panel_top + SUBPAGE_HEADER_H;
    let mut ry = header_bottom + 6.0;
    let mut rows = Vec::new();
    let mut gear_action = None;
    match view {
        CcView::Accessibility => {
            gear_action = Some((CcHitTarget::A11yAllSettings, header_gear_rect));
            let row_targets = [
                CcHitTarget::A11yMagnifier,
                CcHitTarget::A11yColorFilters,
                CcHitTarget::A11yCaptions,
                CcHitTarget::A11yHighContrast,
                CcHitTarget::A11yNarrator,
                CcHitTarget::A11yOsk,
            ];
            for t in row_targets {
                let h = 38.0;
                rows.push((
                    t,
                    D2D_RECT_F {
                        left: OUTER_PAD,
                        top: ry,
                        right: width - OUTER_PAD,
                        bottom: ry + h,
                    },
                ));
                ry += h;
            }
        }
        CcView::StudioEffects => {
            gear_action = Some((CcHitTarget::StudioCameraSettings, header_gear_rect));
            let row_targets = [CcHitTarget::StudioMicMute, CcHitTarget::StudioOpenCamera];
            for t in row_targets {
                let h = 40.0;
                rows.push((
                    t,
                    D2D_RECT_F {
                        left: OUTER_PAD,
                        top: ry,
                        right: width - OUTER_PAD,
                        bottom: ry + h,
                    },
                ));
                ry += h;
            }
        }
        CcView::NightLight => {
            gear_action = Some((CcHitTarget::NlOpenWindowsSettings, header_gear_rect));
            // Header inline On/Off switch sits neatly to the left of the hollow settings gear.
            rows.push((
                CcHitTarget::NlToggle,
                D2D_RECT_F {
                    left: header_gear_rect.left - 44.0,
                    top: hy,
                    right: header_gear_rect.left - 8.0,
                    bottom: hy + 28.0,
                },
            ));
            // Warmth slider (caption sits neatly above track)
            ry += 28.0;
            rows.push((
                CcHitTarget::NlStrengthSlider,
                D2D_RECT_F {
                    left: OUTER_PAD,
                    top: ry,
                    right: width - OUTER_PAD,
                    bottom: ry + 32.0,
                },
            ));
            ry += 44.0;
            // Three compact warmth presets
            let total_w = width - OUTER_PAD * 2.0;
            let gap = 8.0_f32;
            let pill_w = (total_w - gap * 2.0) / 3.0;
            for (idx, target) in [
                CcHitTarget::NlPresetSubtle,
                CcHitTarget::NlPresetBalanced,
                CcHitTarget::NlPresetWarm,
            ]
            .into_iter()
            .enumerate()
            {
                let px = OUTER_PAD + idx as f32 * (pill_w + gap);
                rows.push((
                    target,
                    D2D_RECT_F {
                        left: px,
                        top: ry,
                        right: px + pill_w,
                        bottom: ry + 32.0,
                    },
                ));
            }
            ry += 40.0;
        }
        CcView::Main | CcView::Customize => {}
    }
    (back_rect, gear_action, header_bottom, rows, ry + 8.0)
}

#[cfg(test)]
pub(super) fn compute_layout_for(
    width: f32,
    has_media: bool,
    view: CcView,
    page: usize,
    battery_present: bool,
    cc_cfg: &ControlCenterConfig,
    lang: UiLang,
    customize_scroll: usize,
) -> CcLayout {
    compute_layout_for_hw(
        width,
        has_media,
        view,
        page,
        CcHardwareFlags {
            battery_present,
            bt_available: true,
            wifi_has_adapter: true,
        },
        cc_cfg,
        lang,
        customize_scroll,
    )
}

pub(super) fn compute_layout_for_hw(
    width: f32,
    has_media: bool,
    view: CcView,
    page: usize,
    hw: CcHardwareFlags,
    cc_cfg: &ControlCenterConfig,
    lang: UiLang,
    customize_scroll: usize,
) -> CcLayout {
    let mut y = 0.0_f32;
    let mut media_rect = None;
    let mut media_pill_rect = None;
    let mut media_art_rect = None;
    let mut media_info_rect = None;
    let mut media_prev_rect = None;
    let mut media_play_rect = None;
    let mut media_next_rect = None;
    let mut media_open_rect = None;
    let mut media_divider_y = None;

    // Variant 1 Full Subpage Morph: hide Now Playing and Sliders inside focused subpages!
    let is_main = view == CcView::Main;

    if is_main && has_media && cc_cfg.show_media_card {
        let mr = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: width,
            bottom: MEDIA_ROW_H,
        };
        media_rect = Some(mr);
        let art_y = MEDIA_TOP_PAD;
        let art_r = D2D_RECT_F {
            left: OUTER_PAD,
            top: art_y,
            right: OUTER_PAD + MEDIA_ART_SZ,
            bottom: art_y + MEDIA_ART_SZ,
        };
        media_art_rect = Some(art_r);

        // Right-aligned compact transport cluster: [|<] (>) [>|] [>]
        let cy = art_y + MEDIA_ART_SZ * 0.5;
        let chev_r = D2D_RECT_F {
            left: width - OUTER_PAD - 14.0,
            top: cy - 12.0,
            right: width - OUTER_PAD + 2.0,
            bottom: cy + 12.0,
        };
        let next_r = D2D_RECT_F {
            left: chev_r.left - 22.0,
            top: cy - 12.0,
            right: chev_r.left - 2.0,
            bottom: cy + 12.0,
        };
        let play_r = D2D_RECT_F {
            left: next_r.left - 32.0,
            top: cy - 14.0,
            right: next_r.left - 4.0,
            bottom: cy + 14.0,
        };
        let prev_r = D2D_RECT_F {
            left: play_r.left - 24.0,
            top: cy - 12.0,
            right: play_r.left - 4.0,
            bottom: cy + 12.0,
        };
        media_open_rect = Some(chev_r);
        media_next_rect = Some(next_r);
        media_play_rect = Some(play_r);
        media_prev_rect = Some(prev_r);

        let info_left = art_r.right + 12.0;
        let info_right = (prev_r.left - 8.0).max(info_left + 40.0);
        media_pill_rect = Some(D2D_RECT_F {
            left: info_left,
            top: art_y - 1.0,
            right: info_right.min(info_left + 128.0),
            bottom: art_y + 14.0,
        });
        media_info_rect = Some(D2D_RECT_F {
            left: info_left,
            top: art_y + 13.0,
            right: info_right,
            bottom: art_r.bottom + 1.0,
        });
        y = MEDIA_ROW_H;
        media_divider_y = Some(y);
    }

    let panel_top = y;
    let mut tiles = Vec::new();
    let mut pager_dots = Vec::new();
    let mut grid_area = None;
    let mut subpage_header_bottom = None;
    let mut subpage_back_rect = None;
    let mut subpage_gear_rect = None;
    let mut subpage_rows = Vec::new();
    let mut customize_reset_rect = None;
    let mut customize_rows = Vec::new();
    let mut customize_total_items = 0usize;
    let mut customize_visible_items = 0usize;

    match view {
        CcView::Main => {
            let gy = panel_top + GRID_PAD_TOP;
            let p_count = page_count_for_hw(cc_cfg, hw);
            let clamped_page = page.min(p_count.saturating_sub(1));
            let (ga, t) = build_tiles_for_page(width, gy, cc_cfg, hw, clamped_page);
            let grid_h = ga.bottom - ga.top;
            grid_area = Some(ga);
            tiles = t;
            y = gy + grid_h;

            if p_count > 1 {
                let dots_cy = y + 10.0;
                let dot_step = glass_core::design::PAGE_MARK_STEP;
                let total_w = (p_count.saturating_sub(1)) as f32 * dot_step;
                let start_cx = (width - total_w) * 0.5;
                for p_idx in 0..p_count {
                    let cx = start_cx + p_idx as f32 * dot_step;
                    pager_dots.push((
                        p_idx,
                        D2D_RECT_F {
                            left: cx - dot_step * 0.5,
                            top: dots_cy - 6.0,
                            right: cx + dot_step * 0.5,
                            bottom: dots_cy + 6.0,
                        },
                    ));
                }
                y += PAGER_BAR_H;
            }
            y += GRID_PAD_BOT;
        }
        CcView::Accessibility | CcView::StudioEffects | CcView::NightLight => {
            let (back_r, gear_r, hdr_bot, rows, next_y) = subview_rows_for(width, panel_top, view);
            subpage_back_rect = Some(back_r);
            subpage_gear_rect = gear_r;
            subpage_header_bottom = Some(hdr_bot);
            subpage_rows = rows;
            y = next_y;
        }
        CcView::Customize => {
            let (back_r, reset_r, hdr_bot, rows, tot, vis, next_y) =
                customize_subview_layout(width, panel_top, cc_cfg, hw, lang, customize_scroll);
            subpage_back_rect = Some(back_r);
            customize_reset_rect = Some(reset_r);
            subpage_header_bottom = Some(hdr_bot);
            customize_rows = rows;
            customize_total_items = tot;
            customize_visible_items = vis;
            y = next_y;
        }
    }

    let mut sliders_divider_y = None;
    let mut bright_slider_rect = D2D_RECT_F::default();
    let mut bright_pct_rect = D2D_RECT_F::default();
    let mut display_drill_rect = D2D_RECT_F::default();
    let mut mute_btn_rect = D2D_RECT_F::default();
    let mut vol_slider_rect = D2D_RECT_F::default();
    let mut vol_pct_rect = D2D_RECT_F::default();
    let mut vol_mixer_rect = D2D_RECT_F::default();

    if is_main {
        sliders_divider_y = Some(y);
        y += SLIDERS_PAD_V;
        let drill_w = 42.0_f32;
        let drill_h = 32.0_f32;
        let pct_w = 34.0_f32;
        let row_gap = 8.0_f32;

        // Brightness row: [Hero Spatial Slider] [65%] [[🖥 >]]
        display_drill_rect = D2D_RECT_F {
            left: width - OUTER_PAD - drill_w,
            top: y + (SLIDER_ROW_H - drill_h) * 0.5,
            right: width - OUTER_PAD,
            bottom: y + (SLIDER_ROW_H + drill_h) * 0.5,
        };
        bright_pct_rect = D2D_RECT_F {
            left: display_drill_rect.left - row_gap - pct_w,
            top: y,
            right: display_drill_rect.left - row_gap,
            bottom: y + SLIDER_ROW_H,
        };
        bright_slider_rect = D2D_RECT_F {
            left: OUTER_PAD,
            top: y,
            right: bright_pct_rect.left - row_gap,
            bottom: y + SLIDER_ROW_H,
        };
        y += SLIDER_ROW_H + SLIDER_ROW_GAP;

        // Volume row: [Hero Spatial Slider w/ left mute icon region] [40%] [[🎚 >]]
        vol_mixer_rect = D2D_RECT_F {
            left: width - OUTER_PAD - drill_w,
            top: y + (SLIDER_ROW_H - drill_h) * 0.5,
            right: width - OUTER_PAD,
            bottom: y + (SLIDER_ROW_H + drill_h) * 0.5,
        };
        vol_pct_rect = D2D_RECT_F {
            left: vol_mixer_rect.left - row_gap - pct_w,
            top: y,
            right: vol_mixer_rect.left - row_gap,
            bottom: y + SLIDER_ROW_H,
        };
        vol_slider_rect = D2D_RECT_F {
            left: OUTER_PAD,
            top: y,
            right: vol_pct_rect.left - row_gap,
            bottom: y + SLIDER_ROW_H,
        };
        mute_btn_rect = D2D_RECT_F {
            left: vol_slider_rect.left,
            top: vol_slider_rect.top,
            right: vol_slider_rect.left + 32.0,
            bottom: vol_slider_rect.bottom,
        };
        y += SLIDER_ROW_H + SLIDERS_PAD_V;
    }

    // Quick-Launch Custom Apps row (directly on shell separated by hairline, Main only)
    let mut apps_divider_y = None;
    let mut custom_app_rects = Vec::new();
    let mut add_app_rect = None;
    if is_main && !cc_cfg.custom_apps.is_empty() {
        apps_divider_y = Some(y);
        let app_count = cc_cfg.custom_apps.len();
        let cols = 5usize;
        let show_add = app_count < 16;
        let total_slots = app_count + usize::from(show_add);
        let rows = total_slots.div_ceil(cols).min(3);
        let inner_w = width - OUTER_PAD * 2.0;
        let gap_x = 8.0_f32;
        let cell_w = (inner_w - gap_x * (cols as f32 - 1.0)) / cols as f32;
        let icon_sz = 38.0_f32;
        let row_h = icon_sz + 18.0;
        let gap_y = 6.0_f32;
        let start_y = y + 12.0;
        let max_slots = (rows * cols).min(total_slots);
        for slot in 0..max_slots {
            let r = slot / cols;
            let c = slot % cols;
            let cx = OUTER_PAD + c as f32 * (cell_w + gap_x) + cell_w * 0.5;
            let top = start_y + r as f32 * (row_h + gap_y);
            let btn_r = D2D_RECT_F {
                left: cx - icon_sz * 0.5,
                top,
                right: cx + icon_sz * 0.5,
                bottom: top + icon_sz,
            };
            let lbl_r = D2D_RECT_F {
                left: cx - cell_w * 0.5 - 2.0,
                top: btn_r.bottom + 2.0,
                right: cx + cell_w * 0.5 + 2.0,
                bottom: btn_r.bottom + 17.0,
            };
            if slot < app_count {
                custom_app_rects.push((slot, btn_r, lbl_r));
            } else {
                add_app_rect = Some(btn_r);
            }
        }
        y = start_y + rows as f32 * row_h + (rows.saturating_sub(1)) as f32 * gap_y + 10.0;
    }

    // Footer (1 DIP hairline on top; battery pill left [hidden on Desktop PCs!]; 3 circular 28x28 buttons right)
    let footer_divider_y = y;
    let btn_sz = 28.0_f32;
    let btn_top = y + (FOOTER_H - btn_sz) * 0.5;
    let btn_bot = btn_top + btn_sz;
    let battery_pill_rect = hw.battery_present.then_some(D2D_RECT_F {
        left: OUTER_PAD,
        top: btn_top + 1.0,
        right: OUTER_PAD + 74.0,
        bottom: btn_bot - 1.0,
    });
    let settings_btn_rect = D2D_RECT_F {
        left: width - OUTER_PAD - btn_sz,
        top: btn_top,
        right: width - OUTER_PAD,
        bottom: btn_bot,
    };
    let power_btn_rect = D2D_RECT_F {
        left: settings_btn_rect.left - 8.0 - btn_sz,
        top: btn_top,
        right: settings_btn_rect.left - 8.0,
        bottom: btn_bot,
    };
    // Circular 28x28 pencil button on Main/subviews; ONE solid Primary CTA `Done` pill inside Customize.
    let edit_controls_rect = if view == CcView::Customize {
        let right = power_btn_rect.left - 8.0;
        let min_left = battery_pill_rect
            .map(|b| b.right + 10.0)
            .unwrap_or(OUTER_PAD);
        D2D_RECT_F {
            left: (right - 72.0).max(min_left),
            top: btn_top,
            right,
            bottom: btn_bot,
        }
    } else {
        D2D_RECT_F {
            left: power_btn_rect.left - 8.0 - btn_sz,
            top: btn_top,
            right: power_btn_rect.left - 8.0,
            bottom: btn_bot,
        }
    };
    y += FOOTER_H;

    CcLayout {
        total_height: y,
        media_rect,
        media_pill_rect,
        media_art_rect,
        media_info_rect,
        media_prev_rect,
        media_play_rect,
        media_next_rect,
        media_open_rect,
        media_divider_y,
        panel_top,
        grid_area,
        tiles,
        pager_dots,
        sliders_divider_y,
        sliders_visible: is_main,
        bright_slider_rect,
        bright_pct_rect,
        display_drill_rect,
        mute_btn_rect,
        vol_slider_rect,
        vol_pct_rect,
        vol_mixer_rect,
        apps_divider_y,
        custom_app_rects,
        add_app_rect,
        footer_divider_y,
        battery_pill_rect,
        edit_controls_rect,
        power_btn_rect,
        settings_btn_rect,
        subpage_header_bottom,
        subpage_back_rect,
        subpage_gear_rect,
        subpage_rows,
        customize_reset_rect,
        customize_rows,
        customize_total_items,
        customize_visible_items,
    }
}
