//! Redesigned Settings Center category pages and live search results,
//! built on `glass_gfx::DesignTokens` and unified native UI components.

use crate::model::{
    ControlAction, FocusTarget, HitControl, SettingsState, SettingsTab, SliderKind, SliderTrack,
    UpdateUiStatus,
};
use crate::search::search_settings;
use glass_core::backup::{active_backups_dir, BackupCategory};
use glass_core::footprint::OwnershipStatus;
use glass_core::meta::{APP_NAME, APP_VERSION, GITHUB_RELEASES_URL, GITHUB_REPO_URL};
use glass_core::paths;
use glass_core::updater::UpdateCheckResult;
use glass_core::{
    AppConfig, DockMonitorMode, LogLevel, ModuleVisibility, PerformanceProfile, ThemeMode,
    TopBarModuleId, TopBarMonitorMode, UiDensity, UiLang, UpdateChannel,
};
use glass_gfx::{
    color_with_alpha, draw_button, draw_dropdown, draw_empty_state, draw_focus_ring,
    draw_progress_indicator, draw_section_header, draw_segmented_control, draw_settings_card,
    draw_settings_row, draw_slider, draw_status_indicator, draw_toggle, ButtonVariant,
    ControlState, DesignTokens, FontWeight, StatusTone, TextAlign, ACCENT_PRESETS,
};
use glass_win_shell::{enumerate_monitors, BatteryDetails, PowerMode};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;

pub const SIDE_W: f32 = 240.0;
pub const HEADER_H: f32 = 74.0;
pub const CONTENT_TOP: f32 = HEADER_H + 10.0;
pub const FOOTER_H: f32 = 58.0;
pub const CONTENT_BOTTOM_PAD: f32 = FOOTER_H + 6.0;

pub struct TabRenderResult {
    pub content_h: f32,
    pub visible_h: f32,
    pub scroll_target_y: Option<f32>,
}

struct PageCtx<'a> {
    st: &'a SettingsState,
    tokens: &'a DesignTokens,
    lang: UiLang,
    rtl: bool,
    cx0: f32,
    cx1: f32,
    view_bottom: f32,
    ctrl_offset: usize,
    slider_offset: usize,
    focused_target: Option<FocusTarget>,
    scroll_target_y: Option<f32>,
}

impl<'a> PageCtx<'a> {
    fn is_visible(&self, r: D2D_RECT_F) -> bool {
        r.bottom >= CONTENT_TOP - 4.0 && r.top <= self.view_bottom + 4.0
    }

    fn is_hovered(&self, r: D2D_RECT_F) -> bool {
        let Some((hx, hy)) = self.st.hover_pos else {
            return false;
        };
        hx >= r.left
            && hx <= r.right
            && hy >= r.top
            && hy <= r.bottom
            && hy >= CONTENT_TOP
            && hy <= self.view_bottom
    }

    fn is_ctrl_focused(&self, local_idx: usize) -> bool {
        matches!(
            self.focused_target,
            Some(FocusTarget::Control(idx)) if idx == self.ctrl_offset + local_idx
        )
    }

    fn is_slider_focused(&self, local_idx: usize) -> bool {
        matches!(
            self.focused_target,
            Some(FocusTarget::Slider(idx)) if idx == self.slider_offset + local_idx
        )
    }

    fn note_setting_y(&mut self, setting_id: &str, top_y: f32) -> bool {
        if self.st.pending_scroll_to_setting == Some(setting_id) && self.scroll_target_y.is_none() {
            let abs_y = (top_y + self.st.scroll_y - CONTENT_TOP).max(0.0);
            self.scroll_target_y = Some(abs_y);
        }
        self.st.highlighted_setting == Some(setting_id)
    }
}

fn clip_ctrl_rect(r: D2D_RECT_F, view_bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        top: r.top.max(CONTENT_TOP),
        right: r.right,
        bottom: r.bottom.min(view_bottom),
    }
}

fn draw_text_line(
    st: &SettingsState,
    text: &str,
    size: f32,
    weight: FontWeight,
    align: TextAlign,
    rtl: bool,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    if text.is_empty() {
        return;
    }
    let Some(font) = st.cached_font(size, weight, align, rtl) else {
        return;
    };
    let Ok(brush) = st.surface.get_or_create_brush(color) else {
        return;
    };
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        st.surface.d2d_ctx.DrawText(
            &wide,
            &font,
            &rect,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

fn section_heading(p: &mut PageCtx, y: &mut f32, title: &str) {
    let rect = D2D_RECT_F {
        left: p.cx0 + 2.0,
        top: *y + 4.0,
        right: p.cx1 - 2.0,
        bottom: *y + 24.0,
    };
    if p.is_visible(rect) {
        draw_section_header(&p.st.surface, rect, title, p.tokens, 1.0, p.rtl);
    }
    *y += 26.0;
}

fn info_card(
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: Option<&str>,
    title: &str,
    subtitle: &str,
    highlight_accent: bool,
) {
    let row_h = (p.tokens.metrics.row_height + 6.0).clamp(48.0, 66.0);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + row_h,
    };
    let jumped = setting_id
        .map(|id| p.note_setting_y(id, *y))
        .unwrap_or(false);
    if p.is_visible(row) {
        draw_settings_card(
            &p.st.surface,
            row,
            p.tokens,
            ControlState::normal(),
            1.0,
        );
        if highlight_accent || jumped {
            let fill = if jumped {
                color_with_alpha(p.tokens.accent_soft, 0.85)
            } else {
                p.tokens.accent_soft
            };
            if let Ok(ab) = p.st.surface.get_or_create_brush(fill) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: row,
                            radiusX: p.tokens.radii.card,
                            radiusY: p.tokens.radii.card,
                        },
                        &ab,
                    );
                }
            }
            if jumped {
                if let Ok(bd) = p.st.surface.get_or_create_brush(color_with_alpha(p.tokens.accent, 0.7)) {
                    unsafe {
                        p.st.surface.d2d_ctx.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: row,
                                radiusX: p.tokens.radii.card,
                                radiusY: p.tokens.radii.card,
                            },
                            &bd,
                            1.2,
                            None,
                        );
                    }
                }
            }
        }
        let pad = p.tokens.metrics.card_padding;
        let text_r = D2D_RECT_F {
            left: p.cx0 + pad,
            top: *y + 6.0,
            right: p.cx1 - pad,
            bottom: *y + row_h - 6.0,
        };
        let mid_y = (text_r.top + text_r.bottom) * 0.5;
        draw_text_line(
            p.st,
            title,
            p.tokens.typography.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            p.rtl,
            D2D_RECT_F {
                bottom: mid_y + 1.0,
                ..text_r
            },
            p.tokens.text,
        );
        draw_text_line(
            p.st,
            subtitle,
            p.tokens.typography.secondary,
            FontWeight::Regular,
            TextAlign::Leading,
            p.rtl,
            D2D_RECT_F {
                top: mid_y,
                ..text_r
            },
            p.tokens.text_secondary,
        );
    }
    *y += row_h + p.tokens.space.sm;
}

fn toggle_row(
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &str,
    title: &str,
    desc: &str,
    on: bool,
    action: ControlAction,
    ctrls: &mut Vec<HitControl>,
) {
    let row_h = (p.tokens.metrics.row_height + 4.0).max(46.0);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + row_h,
    };
    let jumped = p.note_setting_y(setting_id, *y);
    if p.is_visible(row) {
        let hovered = p.is_hovered(row);
        let focused = p.is_ctrl_focused(ctrls.len());
        draw_settings_card(
            &p.st.surface,
            row,
            p.tokens,
            ControlState {
                hovered,
                focused: false,
                ..ControlState::normal()
            },
            1.0,
        );
        if jumped {
            if let Ok(ab) = p.st.surface.get_or_create_brush(color_with_alpha(p.tokens.accent_soft, 0.7)) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: row,
                            radiusX: p.tokens.radii.card,
                            radiusY: p.tokens.radii.card,
                        },
                        &ab,
                    );
                }
            }
        }
        let slot = draw_settings_row(
            &p.st.surface,
            row,
            title,
            Some(desc),
            44.0,
            ControlState {
                hovered: false,
                focused,
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        draw_toggle(
            &p.st.surface,
            slot,
            if on { 1.0 } else { 0.0 },
            ControlState {
                hovered,
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
        );
        if row.bottom > CONTENT_TOP && row.top < p.view_bottom {
            ctrls.push(HitControl {
                rect: clip_ctrl_rect(row, p.view_bottom),
                action,
                focusable: true,
            });
        }
    }
    *y += row_h + p.tokens.space.sm;
}

fn slider_row(
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &str,
    title: &str,
    desc: &str,
    kind: SliderKind,
    cfg: &AppConfig,
    bat: &BatteryDetails,
    sliders: &mut Vec<SliderTrack>,
) {
    let row_h = (68.0 * p.tokens.density_scale).clamp(62.0, 78.0);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + row_h,
    };
    let jumped = p.note_setting_y(setting_id, *y);
    if p.is_visible(row) {
        let focused = p.is_slider_focused(sliders.len());
        let hovered = p.is_hovered(row);
        draw_settings_card(
            &p.st.surface,
            row,
            p.tokens,
            ControlState {
                hovered,
                focused,
                ..ControlState::normal()
            },
            1.0,
        );
        if jumped {
            if let Ok(ab) = p.st.surface.get_or_create_brush(color_with_alpha(p.tokens.accent_soft, 0.7)) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: row,
                            radiusX: p.tokens.radii.card,
                            radiusY: p.tokens.radii.card,
                        },
                        &ab,
                    );
                }
            }
        }
        let pad = p.tokens.metrics.card_padding;
        let text_r = D2D_RECT_F {
            left: p.cx0 + pad,
            top: *y + 6.0,
            right: p.cx1 - pad,
            bottom: *y + 38.0,
        };
        draw_text_line(
            p.st,
            title,
            p.tokens.typography.body,
            FontWeight::Medium,
            TextAlign::Leading,
            p.rtl,
            D2D_RECT_F {
                bottom: *y + 24.0,
                ..text_r
            },
            p.tokens.text,
        );
        draw_text_line(
            p.st,
            desc,
            p.tokens.typography.secondary,
            FontWeight::Regular,
            TextAlign::Leading,
            p.rtl,
            D2D_RECT_F {
                top: *y + 22.0,
                bottom: *y + 39.0,
                ..text_r
            },
            p.tokens.text_secondary,
        );

        let (min, max) = kind.range();
        let cur = kind.read(cfg, bat);
        let frac = ((cur - min) / (max - min).max(0.001)).clamp(0.0, 1.0);
        let val_str = kind.format_value(cfg, bat, p.lang);
        let slider_rect = D2D_RECT_F {
            left: p.cx0 + pad,
            top: *y + row_h - 28.0,
            right: p.cx1 - pad,
            bottom: *y + row_h - 4.0,
        };
        let is_dragging = p
            .st
            .dragging_slider
            .map(|(dk, _, _)| dk == kind)
            .unwrap_or(false);
        let (track_left, track_right) = draw_slider(
            &p.st.surface,
            slider_rect,
            frac,
            Some(&val_str),
            ControlState {
                hovered: p.is_hovered(slider_rect) || is_dragging,
                pressed: is_dragging,
                focused: false,
                disabled: false,
            },
            p.tokens,
            1.0,
            p.rtl,
        );

        if row.bottom > CONTENT_TOP && row.top < p.view_bottom {
            sliders.push(SliderTrack {
                hit_rect: D2D_RECT_F {
                    left: track_left - 8.0,
                    top: (slider_rect.top - 4.0).max(CONTENT_TOP),
                    right: track_right + 8.0,
                    bottom: (slider_rect.bottom + 2.0).min(p.view_bottom),
                },
                track_left,
                track_right,
                kind,
            });
        }
    }
    *y += row_h + p.tokens.space.sm;
}

fn button_row(
    p: &mut PageCtx,
    y: &mut f32,
    buttons: &[(&str, ControlAction, ButtonVariant)],
    ctrls: &mut Vec<HitControl>,
) {
    if buttons.is_empty() {
        return;
    }
    let gap = p.tokens.space.sm;
    let total_w = p.cx1 - p.cx0;
    let btn_w = (total_w - gap * (buttons.len() as f32 - 1.0)) / buttons.len() as f32;
    let h = p.tokens.metrics.button_height.max(32.0);
    for (idx, (label, act, variant)) in buttons.iter().enumerate() {
        let visual_idx = if p.rtl { buttons.len() - 1 - idx } else { idx };
        let bx = p.cx0 + visual_idx as f32 * (btn_w + gap);
        let r = D2D_RECT_F {
            left: bx,
            top: *y,
            right: bx + btn_w,
            bottom: *y + h,
        };
        if p.is_visible(r) {
            let hovered = p.is_hovered(r);
            let focused = p.is_ctrl_focused(ctrls.len());
            draw_button(
                &p.st.surface,
                r,
                label,
                *variant,
                ControlState {
                    hovered,
                    focused,
                    ..ControlState::normal()
                },
                p.tokens,
                1.0,
                p.rtl,
            );
            if r.bottom > CONTENT_TOP && r.top < p.view_bottom {
                ctrls.push(HitControl {
                    rect: clip_ctrl_rect(r, p.view_bottom),
                    action: act.clone(),
                    focusable: true,
                });
            }
        }
    }
    *y += h + p.tokens.space.sm + 1.0;
}

fn segmented_row(
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: Option<&str>,
    items: &[(&str, bool, ControlAction)],
    ctrls: &mut Vec<HitControl>,
) {
    if items.is_empty() {
        return;
    }
    let h = (p.tokens.metrics.button_height + 4.0).max(34.0);
    let r = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + h,
    };
    if let Some(id) = setting_id {
        let _ = p.note_setting_y(id, *y);
    }
    if p.is_visible(r) {
        let labels: Vec<&str> = items.iter().map(|(l, _, _)| *l).collect();
        let selected_idx = items.iter().position(|(_, a, _)| *a).unwrap_or(usize::MAX);
        let n = items.len() as f32;
        let seg_w = ((r.right - r.left) - 6.0) / n.max(1.0);
        let hovered_idx = p.st.hover_pos.and_then(|(hx, hy)| {
            if hy >= r.top && hy <= r.bottom && hx >= r.left + 3.0 && hx <= r.right - 3.0
                && hy >= CONTENT_TOP && hy <= p.view_bottom
            {
                let vis = ((hx - (r.left + 3.0)) / seg_w.max(1.0)).floor() as usize;
                let idx = if p.rtl {
                    items.len().saturating_sub(1 + vis)
                } else {
                    vis
                };
                if idx < items.len() {
                    Some(idx)
                } else {
                    None
                }
            } else {
                None
            }
        });
        let seg_rects = draw_segmented_control(
            &p.st.surface,
            r,
            &labels,
            selected_idx,
            hovered_idx,
            false,
            p.tokens,
            1.0,
            p.rtl,
        );
        for (idx, seg_r) in seg_rects.into_iter().enumerate() {
            if p.is_ctrl_focused(ctrls.len()) {
                draw_focus_ring(&p.st.surface, seg_r, p.tokens.radii.sm, p.tokens, 1.0);
            }
            if seg_r.bottom > CONTENT_TOP && seg_r.top < p.view_bottom {
                ctrls.push(HitControl {
                    rect: clip_ctrl_rect(seg_r, p.view_bottom),
                    action: items[idx].2.clone(),
                    focusable: true,
                });
            }
        }
    }
    *y += h + p.tokens.space.sm + 1.0;
}

pub fn render_tab_content(
    st: &SettingsState,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    module_row_rects: &mut Vec<(usize, D2D_RECT_F)>,
    tokens: &DesignTokens,
    lang: UiLang,
    cx0: f32,
    cx1: f32,
    ctrl_offset: usize,
    slider_offset: usize,
    focused_target: Option<FocusTarget>,
) -> TabRenderResult {
    let view_bottom = st.h - CONTENT_BOTTOM_PAD;
    let mut p = PageCtx {
        st,
        tokens,
        lang,
        rtl: lang.is_rtl(),
        cx0,
        cx1,
        view_bottom,
        ctrl_offset,
        slider_offset,
        focused_target,
        scroll_target_y: None,
    };

    let mut y = CONTENT_TOP - st.scroll_y;
    let start_y = y;

    if !st.search_query.trim().is_empty() {
        render_search_results(&mut p, controls, &mut y);
        return TabRenderResult {
            content_h: (y - start_y).max(0.0),
            visible_h: (view_bottom - CONTENT_TOP).max(1.0),
            scroll_target_y: p.scroll_target_y,
        };
    }

    match st.tab {
        SettingsTab::General => render_general(&mut p, controls, &mut y),
        SettingsTab::Dock => render_dock(&mut p, controls, sliders, &mut y),
        SettingsTab::Previews => render_previews(&mut p, controls, sliders, &mut y),
        SettingsTab::TopBar => render_topbar(&mut p, controls, sliders, module_row_rects, &mut y),
        SettingsTab::Appearance => render_appearance(&mut p, controls, sliders, &mut y),
        SettingsTab::Animations => render_animations(&mut p, controls, sliders, &mut y),
        SettingsTab::Performance => render_performance(&mut p, controls, sliders, &mut y),
        SettingsTab::Battery => render_battery(&mut p, controls, sliders, &mut y),
        SettingsTab::PowerTools => render_powertools(&mut p, controls, &mut y),
        SettingsTab::NotificationsPrivacy => render_notifications_privacy(&mut p, controls, &mut y),
        SettingsTab::BackupRestore => render_backup_restore(&mut p, controls, sliders, &mut y),
        SettingsTab::FootprintCleanup => render_footprint_cleanup(&mut p, controls, &mut y),
        SettingsTab::UpdatesAbout => render_updates_about(&mut p, controls, &mut y),
    }

    TabRenderResult {
        content_h: (y - start_y).max(0.0),
        visible_h: (view_bottom - CONTENT_TOP).max(1.0),
        scroll_target_y: p.scroll_target_y,
    }
}

fn render_search_results(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let matches = search_settings(&p.st.search_query, p.lang);
    section_heading(p, y, p.lang.t("settings.search_results"));

    if matches.is_empty() {
        let empty_r = D2D_RECT_F {
            left: p.cx0,
            top: *y + 8.0,
            right: p.cx1,
            bottom: *y + 148.0,
        };
        if p.is_visible(empty_r) {
            draw_empty_state(
                &p.st.surface,
                empty_r,
                p.lang.t("settings.no_results"),
                Some(p.lang.t("set.search_empty_desc")),
                p.tokens,
                1.0,
                p.rtl,
            );
        }
        *y += 156.0;
        return;
    }

    let selected_idx = p.st.search_selected_idx.min(matches.len().saturating_sub(1));
    let row_h = (p.tokens.metrics.row_height + 4.0).clamp(48.0, 62.0);
    let pad = p.tokens.metrics.card_padding;

    for (idx, m) in matches.iter().enumerate() {
        let row = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + row_h,
        };
        if p.is_visible(row) {
            let hovered = p.is_hovered(row);
            let is_sel = idx == selected_idx;
            let focused = p.is_ctrl_focused(controls.len());
            draw_settings_card(
                &p.st.surface,
                row,
                p.tokens,
                ControlState {
                    hovered,
                    focused,
                    ..ControlState::normal()
                },
                1.0,
            );
            if is_sel {
                if let Ok(ab) = p.st.surface.get_or_create_brush(color_with_alpha(p.tokens.accent_soft, 0.72)) {
                    unsafe {
                        p.st.surface.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: row,
                                radiusX: p.tokens.radii.card,
                                radiusY: p.tokens.radii.card,
                            },
                            &ab,
                        );
                    }
                }
                if let Ok(bd) = p.st.surface.get_or_create_brush(color_with_alpha(p.tokens.accent, 0.78)) {
                    unsafe {
                        p.st.surface.d2d_ctx.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: row,
                                radiusX: p.tokens.radii.card,
                                radiusY: p.tokens.radii.card,
                            },
                            &bd,
                            1.1,
                            None,
                        );
                    }
                }
            }

            let badge_w = 148.0_f32;
            let (text_r, badge_r) = if p.rtl {
                let br = D2D_RECT_F {
                    left: row.left + pad,
                    top: row.top + (row_h - 24.0) * 0.5,
                    right: row.left + pad + badge_w,
                    bottom: row.top + (row_h + 24.0) * 0.5,
                };
                let tr = D2D_RECT_F {
                    left: br.right + p.tokens.space.md,
                    top: row.top + 5.0,
                    right: row.right - pad,
                    bottom: row.bottom - 5.0,
                };
                (tr, br)
            } else {
                let br = D2D_RECT_F {
                    left: row.right - pad - badge_w,
                    top: row.top + (row_h - 24.0) * 0.5,
                    right: row.right - pad,
                    bottom: row.top + (row_h + 24.0) * 0.5,
                };
                let tr = D2D_RECT_F {
                    left: row.left + pad,
                    top: row.top + 5.0,
                    right: br.left - p.tokens.space.md,
                    bottom: row.bottom - 5.0,
                };
                (tr, br)
            };

            let mid_y = (text_r.top + text_r.bottom) * 0.5;
            draw_text_line(
                p.st,
                &m.title,
                p.tokens.typography.body,
                FontWeight::SemiBold,
                TextAlign::Leading,
                p.rtl,
                D2D_RECT_F {
                    bottom: mid_y + 1.0,
                    ..text_r
                },
                p.tokens.text,
            );
            draw_text_line(
                p.st,
                &m.desc,
                p.tokens.typography.secondary,
                FontWeight::Regular,
                TextAlign::Leading,
                p.rtl,
                D2D_RECT_F {
                    top: mid_y,
                    ..text_r
                },
                p.tokens.text_secondary,
            );
            draw_status_indicator(
                &p.st.surface,
                badge_r,
                m.tab_label,
                if is_sel {
                    StatusTone::Accent
                } else {
                    StatusTone::Neutral
                },
                p.tokens,
                1.0,
                p.rtl,
            );

            if row.bottom > CONTENT_TOP && row.top < p.view_bottom {
                controls.push(HitControl {
                    rect: clip_ctrl_rect(row, p.view_bottom),
                    action: ControlAction::JumpToSetting(m.entry.tab, m.entry.id),
                    focusable: true,
                });
            }
        }
        *y += row_h + p.tokens.space.sm;
    }
}

fn render_general(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let paths_info = paths::current_paths();
    let mode_desc = format!(
        "{}: {}  •  {}",
        p.lang.t("set.storage_mode"),
        paths_info.mode_label(),
        paths_info.data_dir.display()
    );
    section_heading(p, y, p.lang.t("set.sec_environment"));
    info_card(
        p,
        y,
        Some("general.portable"),
        &format!("{APP_NAME} v{APP_VERSION}"),
        &mode_desc,
        true,
    );
    if paths_info.portable_dir_readonly {
        info_card(
            p,
            y,
            None,
            p.lang.t("set.portable_ro_title"),
            p.lang.t("set.portable_ro_desc"),
            false,
        );
    }

    // Unified Dropdown row for 25-language selector
    let active_lang_label = if p.st.config.general.language.eq_ignore_ascii_case("auto") {
        format!("{} ({})", p.lang.t("common.auto_os"), p.lang.native_name())
    } else {
        p.lang.native_name().to_string()
    };
    let row_h = (p.tokens.metrics.row_height + 2.0).max(46.0);
    let lang_row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + row_h,
    };
    let jumped_lang = p.note_setting_y("general.language", *y);
    if p.is_visible(lang_row) {
        draw_settings_card(
            &p.st.surface,
            lang_row,
            p.tokens,
            ControlState {
                hovered: p.is_hovered(lang_row),
                ..ControlState::normal()
            },
            1.0,
        );
        if jumped_lang {
            if let Ok(ab) = p.st.surface.get_or_create_brush(color_with_alpha(p.tokens.accent_soft, 0.7)) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: lang_row,
                            radiusX: p.tokens.radii.card,
                            radiusY: p.tokens.radii.card,
                        },
                        &ab,
                    );
                }
            }
        }
        let slot = draw_settings_row(
            &p.st.surface,
            lang_row,
            p.lang.t("common.language"),
            Some(p.lang.t("tab.general_desc")),
            230.0,
            ControlState::normal(),
            p.tokens,
            1.0,
            p.rtl,
        );
        let dd_r = D2D_RECT_F {
            left: slot.left,
            top: lang_row.top + (row_h - p.tokens.metrics.input_height) * 0.5,
            right: slot.right,
            bottom: lang_row.top + (row_h + p.tokens.metrics.input_height) * 0.5,
        };
        draw_dropdown(
            &p.st.surface,
            dd_r,
            &active_lang_label,
            p.st.lang_dropdown_open,
            ControlState {
                hovered: p.is_hovered(lang_row),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        if lang_row.bottom > CONTENT_TOP && lang_row.top < p.view_bottom {
            controls.push(HitControl {
                rect: clip_ctrl_rect(lang_row, p.view_bottom),
                action: ControlAction::ToggleLangDropdown,
                focusable: true,
            });
        }
    }
    *y += row_h + p.tokens.space.sm;

    if p.st.lang_dropdown_open {
        button_row(
            p,
            y,
            &[(
                p.lang.t("common.auto_os"),
                ControlAction::SetLanguage("auto".into()),
                if p.st.config.general.language.eq_ignore_ascii_case("auto") {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                },
            )],
            controls,
        );
        for chunk in UiLang::ALL.chunks(3) {
            let row_items: Vec<(&str, bool, ControlAction)> = chunk
                .iter()
                .map(|&l| {
                    let selected =
                        !p.st.config.general.language.eq_ignore_ascii_case("auto") && l == p.lang;
                    (
                        l.native_name(),
                        selected,
                        ControlAction::SetLanguage(l.code().to_string()),
                    )
                })
                .collect();
            segmented_row(p, y, None, &row_items, controls);
        }
    }

    section_heading(p, y, p.lang.t("set.sec_startup_shell"));
    toggle_row(
        p,
        y,
        "general.autostart",
        p.lang.t("common.autostart"),
        p.lang.t("set.autostart_desc"),
        p.st.autostart_enabled,
        ControlAction::ToggleAutostart,
        controls,
    );
    toggle_row(
        p,
        y,
        "general.watchdog",
        p.lang.t("set.watchdog_title"),
        p.lang.t("set.watchdog_desc"),
        p.st.config.general.enable_watchdog,
        ControlAction::ToggleWatchdog,
        controls,
    );
    toggle_row(
        p,
        y,
        "general.spotlight",
        p.lang.t("set.spotlight_title"),
        p.lang.t("set.spotlight_desc"),
        p.st.config.general.spotlight_enabled,
        ControlAction::ToggleSpotlight,
        controls,
    );
    toggle_row(
        p,
        y,
        "general.launchpad",
        p.lang.t("set.launchpad_title"),
        p.lang.t("set.launchpad_desc"),
        p.st.config.general.launchpad_enabled,
        ControlAction::ToggleLaunchpad,
        controls,
    );
    toggle_row(
        p,
        y,
        "general.confirm_destructive",
        p.lang.t("set.confirm_destructive"),
        p.lang.t("set.confirm_destructive_desc"),
        p.st.config.general.confirm_destructive_actions,
        ControlAction::ToggleConfirmDestructive,
        controls,
    );

    let _ = p.note_setting_y("general.reset_defaults", *y);
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("set.open_data_dir"),
                ControlAction::OpenDataDir,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("common.reset_defaults"),
                ControlAction::ResetDefaults,
                ButtonVariant::Danger,
            ),
        ],
        controls,
    );
}

fn render_dock(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    section_heading(p, y, p.lang.t("set.sec_sizing"));
    slider_row(p, y, "dock.icon_size", p.lang.t("dock_cfg.icon_size"), p.lang.t("dock_cfg.icon_size_desc"), SliderKind::DockIconSize, cfg, bat, sliders);
    slider_row(p, y, "dock.max_icon_size", p.lang.t("dock_cfg.magnification"), p.lang.t("dock_cfg.magnification_desc"), SliderKind::DockMaxIconSize, cfg, bat, sliders);
    slider_row(p, y, "dock.mag_range", p.lang.t("dock_cfg.mag_radius"), p.lang.t("dock_cfg.mag_radius_desc"), SliderKind::DockMagnifyRange, cfg, bat, sliders);
    slider_row(p, y, "dock.spacing", p.lang.t("dock_cfg.spacing"), p.lang.t("dock_cfg.spacing_desc"), SliderKind::DockIconSpacing, cfg, bat, sliders);

    section_heading(p, y, p.lang.t("set.sec_motion"));
    slider_row(p, y, "dock.slide_speed", p.lang.t("dock_cfg.slide_speed"), p.lang.t("dock_cfg.slide_speed_desc"), SliderKind::DockSlideSpeed, cfg, bat, sliders);
    slider_row(p, y, "dock.auto_hide_delay", p.lang.t("dock_cfg.hide_delay"), p.lang.t("dock_cfg.hide_delay_desc"), SliderKind::DockAutoHideDelay, cfg, bat, sliders);
    slider_row(p, y, "dock.reveal_delay", p.lang.t("dock_cfg.reveal_delay"), p.lang.t("dock_cfg.reveal_delay_desc"), SliderKind::DockRevealDelay, cfg, bat, sliders);

    section_heading(p, y, p.lang.t("set.sec_behavior"));
    toggle_row(p, y, "dock.auto_hide", p.lang.t("dock_cfg.auto_hide"), p.lang.t("dock_cfg.auto_hide_desc"), cfg.dock.auto_hide, ControlAction::ToggleAutoHide, controls);
    toggle_row(p, y, "dock.auto_hide_max", p.lang.t("dock_cfg.hide_maximized"), p.lang.t("dock_cfg.hide_maximized_desc"), cfg.dock.auto_hide_maximized, ControlAction::ToggleAutoHideMax, controls);
    toggle_row(p, y, "dock.always_desktop", p.lang.t("dock_cfg.show_desktop"), p.lang.t("dock_cfg.show_desktop_desc"), cfg.dock.always_show_on_desktop, ControlAction::ToggleAlwaysOnDesktop, controls);
    toggle_row(p, y, "dock.hide_taskbar", p.lang.t("dock.hide_taskbar"), p.lang.t("dock_cfg.hide_win_taskbar_desc"), cfg.dock.hide_windows_taskbar, ControlAction::ToggleHideTaskbar, controls);
    toggle_row(p, y, "dock.auto_hide_fs", p.lang.t("dock_cfg.hide_fullscreen"), p.lang.t("dock_cfg.hide_fullscreen_desc"), cfg.dock.auto_hide_fullscreen, ControlAction::ToggleAutoHideFs, controls);
    toggle_row(p, y, "dock.start_btn", p.lang.t("dock_cfg.start_launchpad"), p.lang.t("dock_cfg.start_launchpad_desc"), cfg.dock.show_start_button, ControlAction::ToggleStartBtn, controls);
    toggle_row(p, y, "dock.search_btn", p.lang.t("dock_cfg.search_btn"), p.lang.t("dock_cfg.search_btn_desc"), cfg.dock.show_search_button, ControlAction::ToggleDockSearchButton, controls);
    toggle_row(p, y, "dock.cal_minimized", p.lang.t("dock_cfg.cal_minimized"), p.lang.t("dock_cfg.cal_minimized_desc"), cfg.dock.show_minimized_windows, ControlAction::ToggleCalendarAndMin, controls);

    section_heading(p, y, p.lang.t("dock_cfg.monitor"));
    let monitors = enumerate_monitors();
    let mut dock_mon_owned: Vec<(String, bool, ControlAction)> = Vec::new();
    dock_mon_owned.push((
        p.lang.t("monitor.primary").to_string(),
        cfg.dock.monitor_mode == DockMonitorMode::Primary,
        ControlAction::SetDockMonitor(DockMonitorMode::Primary, 0),
    ));
    for (idx, _) in monitors.iter().enumerate().take(4) {
        dock_mon_owned.push((
            format!("{} {}", p.lang.t("monitor.display_n"), idx + 1),
            cfg.dock.monitor_mode == DockMonitorMode::Specific && cfg.dock.monitor_index == idx,
            ControlAction::SetDockMonitor(DockMonitorMode::Specific, idx),
        ));
    }
    let dock_mon_opts: Vec<(&str, bool, ControlAction)> = dock_mon_owned
        .iter()
        .map(|(lbl, sel, act)| (lbl.as_str(), *sel, act.clone()))
        .collect();
    segmented_row(p, y, Some("dock.monitor"), &dock_mon_opts, controls);
}

fn render_previews(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    section_heading(p, y, p.lang.t("set.sec_preview_behavior"));
    toggle_row(p, y, "prev.enabled", p.lang.t("prev.dwm_title"), p.lang.t("prev.dwm_desc"), cfg.dock.show_window_previews, ControlAction::TogglePreviews, controls);
    toggle_row(p, y, "prev.compact", p.lang.t("prev.compact"), p.lang.t("prev.compact_desc"), cfg.dock.preview_compact_mode, ControlAction::TogglePreviewCompact, controls);
    toggle_row(p, y, "prev.media", p.lang.t("prev.media_controls"), p.lang.t("prev.media_controls_desc"), cfg.dock.preview_media_controls, ControlAction::TogglePreviewMedia, controls);

    section_heading(p, y, p.lang.t("set.sec_preview_layout"));
    slider_row(p, y, "prev.hover_delay", p.lang.t("prev.hover_delay"), p.lang.t("prev.hover_delay_desc"), SliderKind::PreviewShowDelay, cfg, bat, sliders);
    slider_row(p, y, "prev.card_width", p.lang.t("prev.card_width"), p.lang.t("prev.card_width_desc"), SliderKind::PreviewCardSize, cfg, bat, sliders);
    slider_row(p, y, "prev.max_cards", p.lang.t("prev.max_cards"), p.lang.t("prev.max_cards_desc"), SliderKind::PreviewMaxVisible, cfg, bat, sliders);
    slider_row(p, y, "prev.hide_delay", p.lang.t("prev.hide_delay"), p.lang.t("prev.hide_delay_desc"), SliderKind::PreviewHideDelay, cfg, bat, sliders);
}

fn module_preview_tag(id: TopBarModuleId) -> &'static str {
    match id {
        TopBarModuleId::Logo => "◆",
        TopBarModuleId::ActiveApp => "App",
        TopBarModuleId::MediaPlayer => "▶ Media",
        TopBarModuleId::SystemTray => "•••",
        TopBarModuleId::Microphone => "Mic",
        TopBarModuleId::KeepAwake => "Awake",
        TopBarModuleId::Bluetooth => "BT",
        TopBarModuleId::Display => "Disp",
        TopBarModuleId::Search => "⌕",
        TopBarModuleId::Wifi => "WiFi",
        TopBarModuleId::Battery => "Bat",
        TopBarModuleId::Volume => "Vol",
        TopBarModuleId::KeyboardLayout => "EN",
        TopBarModuleId::ControlCenter => "CC",
        TopBarModuleId::Clock => "12:00",
    }
}

fn render_topbar(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    module_row_rects: &mut Vec<(usize, D2D_RECT_F)>,
    y: &mut f32,
) {
    let _ = p.note_setting_y("topbar.modules", *y);
    section_heading(p, y, p.lang.t("topbar.modules_title"));

    let preview_card_h = 76.0;
    let preview_card = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + preview_card_h,
    };
    if p.is_visible(preview_card) {
        draw_settings_card(&p.st.surface, preview_card, p.tokens, ControlState::normal(), 1.0);
        draw_text_line(
            p.st,
            p.lang.t("topbar.live_preview"),
            p.tokens.typography.secondary,
            FontWeight::SemiBold,
            TextAlign::Leading,
            p.rtl,
            D2D_RECT_F {
                left: p.cx0 + 12.0,
                top: *y + 6.0,
                right: p.cx1 - 160.0,
                bottom: *y + 26.0,
            },
            p.tokens.text_secondary,
        );
        let rst_r = D2D_RECT_F {
            left: p.cx1 - 152.0,
            top: *y + 5.0,
            right: p.cx1 - 10.0,
            bottom: *y + 27.0,
        };
        draw_button(
            &p.st.surface,
            rst_r,
            p.lang.t("topbar.restore_default"),
            ButtonVariant::Ghost,
            ControlState {
                hovered: p.is_hovered(rst_r),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        if rst_r.bottom > CONTENT_TOP && rst_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: clip_ctrl_rect(rst_r, p.view_bottom),
                action: ControlAction::ResetTopBarModulesDefault,
                focusable: true,
            });
        }

        let bar_r = D2D_RECT_F {
            left: p.cx0 + 12.0,
            top: *y + 34.0,
            right: p.cx1 - 12.0,
            bottom: *y + 64.0,
        };
        unsafe {
            if let (Ok(bg_b), Ok(bd_b), Ok(chip_acc_b), Ok(chip_idle_b)) = (
                p.st.surface.get_or_create_brush(p.tokens.surface_hover),
                p.st.surface.get_or_create_brush(p.tokens.border),
                p.st.surface.get_or_create_brush(p.tokens.accent_soft),
                p.st.surface.get_or_create_brush(p.tokens.card),
            ) {
                p.st.surface.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: bar_r,
                        radiusX: p.tokens.radii.md,
                        radiusY: p.tokens.radii.md,
                    },
                    &bg_b,
                );
                p.st.surface.d2d_ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: bar_r,
                        radiusX: p.tokens.radii.md,
                        radiusY: p.tokens.radii.md,
                    },
                    &bd_b,
                    1.0,
                    None,
                );

                let mut lx = bar_r.left + 8.0;
                for left_id in [TopBarModuleId::Logo, TopBarModuleId::ActiveApp] {
                    let mode = p.st.topbar_modules.mode_of(left_id);
                    if mode == ModuleVisibility::Hidden {
                        continue;
                    }
                    let lbl = module_preview_tag(left_id);
                    let pw = if left_id == TopBarModuleId::Logo { 24.0 } else { 36.0 };
                    let chip = D2D_RECT_F {
                        left: lx,
                        top: bar_r.top + 5.0,
                        right: lx + pw,
                        bottom: bar_r.bottom - 5.0,
                    };
                    p.st.surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: chip, radiusX: 5.0, radiusY: 5.0 },
                        if mode == ModuleVisibility::Show { &chip_acc_b } else { &chip_idle_b },
                    );
                    draw_text_line(
                        p.st,
                        lbl,
                        p.tokens.typography.caption,
                        FontWeight::Medium,
                        TextAlign::Center,
                        false,
                        chip,
                        p.tokens.text,
                    );
                    lx += pw + 4.0;
                }

                if p.st.config.topbar.clock_centered
                    && p.st.topbar_modules.mode_of(TopBarModuleId::Clock) != ModuleVisibility::Hidden
                {
                    let cx = (bar_r.left + bar_r.right) * 0.5;
                    let clk_r = D2D_RECT_F {
                        left: cx - 22.0,
                        top: bar_r.top + 5.0,
                        right: cx + 22.0,
                        bottom: bar_r.bottom - 5.0,
                    };
                    p.st.surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: clk_r, radiusX: 5.0, radiusY: 5.0 },
                        &chip_acc_b,
                    );
                    draw_text_line(
                        p.st,
                        "12:00",
                        p.tokens.typography.caption,
                        FontWeight::Medium,
                        TextAlign::Center,
                        false,
                        clk_r,
                        p.tokens.text,
                    );
                }

                let mut rx = bar_r.right - 8.0;
                for id in p.st.topbar_modules.right_side_ordered().into_iter().rev() {
                    if id == TopBarModuleId::Clock && p.st.config.topbar.clock_centered {
                        continue;
                    }
                    let mode = p.st.topbar_modules.mode_of(id);
                    if mode == ModuleVisibility::Hidden {
                        continue;
                    }
                    let lbl = module_preview_tag(id);
                    let pw = match id {
                        TopBarModuleId::MediaPlayer => 56.0,
                        TopBarModuleId::Clock | TopBarModuleId::KeepAwake => 42.0,
                        _ => 30.0,
                    };
                    if rx - pw <= lx + 8.0 {
                        break;
                    }
                    let chip = D2D_RECT_F {
                        left: rx - pw,
                        top: bar_r.top + 5.0,
                        right: rx,
                        bottom: bar_r.bottom - 5.0,
                    };
                    p.st.surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: chip, radiusX: 5.0, radiusY: 5.0 },
                        if mode == ModuleVisibility::Show { &chip_acc_b } else { &chip_idle_b },
                    );
                    if mode == ModuleVisibility::Contextual {
                        p.st.surface.d2d_ctx.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: chip, radiusX: 5.0, radiusY: 5.0 },
                            &bd_b,
                            1.0,
                            None,
                        );
                    }
                    draw_text_line(
                        p.st,
                        lbl,
                        p.tokens.typography.caption,
                        FontWeight::Medium,
                        TextAlign::Center,
                        false,
                        chip,
                        if mode == ModuleVisibility::Show {
                            p.tokens.text
                        } else {
                            p.tokens.text_secondary
                        },
                    );
                    rx -= pw + 4.0;
                }
            }
        }
    }
    *y += preview_card_h + 6.0;

    let hint_r = D2D_RECT_F {
        left: p.cx0 + 2.0,
        top: *y,
        right: p.cx1,
        bottom: *y + 18.0,
    };
    if p.is_visible(hint_r) {
        draw_text_line(
            p.st,
            p.lang.t("topbar.drag_hint"),
            p.tokens.typography.caption,
            FontWeight::Regular,
            TextAlign::Leading,
            p.rtl,
            hint_r,
            p.tokens.text_secondary,
        );
    }
    *y += 22.0;

    let total_mods = p.st.topbar_modules.modules.len();
    for (idx, entry) in p.st.topbar_modules.modules.iter().enumerate() {
        let row_h = (38.0 * p.tokens.density_scale).clamp(34.0, 44.0);
        let row = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + row_h,
        };
        if p.is_visible(row) {
            module_row_rects.push((idx, row));
            let is_selected = p.st.selected_module_idx == Some(idx);
            let is_dragging = p.st.dragging_module.map(|(di, _)| di == idx).unwrap_or(false);
            let hovered = p.is_hovered(row);
            draw_settings_card(
                &p.st.surface,
                row,
                p.tokens,
                ControlState {
                    hovered,
                    focused: p.is_ctrl_focused(controls.len()),
                    ..ControlState::normal()
                },
                1.0,
            );
            if is_selected || is_dragging {
                unsafe {
                    if let (Ok(soft_b), Ok(acc_b)) = (
                        p.st.surface.get_or_create_brush(p.tokens.accent_soft),
                        p.st.surface.get_or_create_brush(p.tokens.accent),
                    ) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: row,
                            radiusX: p.tokens.radii.card,
                            radiusY: p.tokens.radii.card,
                        };
                        p.st.surface.d2d_ctx.FillRoundedRectangle(&rr, &soft_b);
                        p.st.surface.d2d_ctx.DrawRoundedRectangle(&rr, &acc_b, 1.2, None);
                    }
                }
            }

            draw_text_line(
                p.st,
                "⋮⋮",
                p.tokens.typography.numeric,
                FontWeight::Medium,
                TextAlign::Center,
                false,
                D2D_RECT_F {
                    left: row.left + 8.0,
                    top: row.top,
                    right: row.left + 26.0,
                    bottom: row.bottom,
                },
                p.tokens.text_secondary,
            );
            let title = TopBarModuleId::from_str(&entry.id)
                .map(|id| p.lang.t(id.i18n_key()))
                .unwrap_or(entry.id.as_str());
            draw_text_line(
                p.st,
                title,
                p.tokens.typography.body,
                FontWeight::Medium,
                TextAlign::Leading,
                p.rtl,
                D2D_RECT_F {
                    left: row.left + 28.0,
                    top: row.top,
                    right: row.right - 252.0,
                    bottom: row.bottom,
                },
                p.tokens.text,
            );
            controls.push(HitControl {
                rect: clip_ctrl_rect(
                    D2D_RECT_F {
                        left: row.left,
                        top: row.top,
                        right: row.right - 250.0,
                        bottom: row.bottom,
                    },
                    p.view_bottom,
                ),
                action: ControlAction::SelectTopBarModule(idx),
                focusable: true,
            });

            let modes = [
                (ModuleVisibility::Show, p.lang.t("topbar.mode_show"), 56.0_f32),
                (ModuleVisibility::Contextual, p.lang.t("topbar.mode_contextual"), 66.0_f32),
                (ModuleVisibility::Hidden, p.lang.t("topbar.mode_hidden"), 56.0_f32),
            ];
            let mut mx = row.right - 246.0;
            for (m, mlbl, mw) in modes {
                let pill = D2D_RECT_F {
                    left: mx,
                    top: row.top + 6.0,
                    right: mx + mw,
                    bottom: row.bottom - 6.0,
                };
                let active = entry.mode == m;
                let phov = p.is_hovered(pill);
                let fill_c = if active {
                    p.tokens.accent
                } else if phov {
                    p.tokens.surface_hover
                } else {
                    p.tokens.surface_idle
                };
                if let Ok(fb) = p.st.surface.get_or_create_brush(fill_c) {
                    unsafe {
                        p.st.surface.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: pill,
                                radiusX: p.tokens.radii.sm,
                                radiusY: p.tokens.radii.sm,
                            },
                            &fb,
                        );
                    }
                }
                draw_text_line(
                    p.st,
                    mlbl,
                    p.tokens.typography.caption,
                    if active { FontWeight::SemiBold } else { FontWeight::Medium },
                    TextAlign::Center,
                    p.rtl,
                    pill,
                    if active { p.tokens.accent_text } else { p.tokens.text },
                );
                controls.push(HitControl {
                    rect: clip_ctrl_rect(pill, p.view_bottom),
                    action: ControlAction::SetTopBarModuleMode(idx, m),
                    focusable: false,
                });
                mx += mw + 4.0;
            }

            let up_r = D2D_RECT_F {
                left: row.right - 56.0,
                top: row.top + 6.0,
                right: row.right - 34.0,
                bottom: row.bottom - 6.0,
            };
            let dn_r = D2D_RECT_F {
                left: row.right - 30.0,
                top: row.top + 6.0,
                right: row.right - 8.0,
                bottom: row.bottom - 6.0,
            };
            for (btn_r, lbl, enabled, act) in [
                (up_r, "↑", idx > 0, ControlAction::MoveTopBarModuleUp(idx)),
                (dn_r, "↓", idx + 1 < total_mods, ControlAction::MoveTopBarModuleDown(idx)),
            ] {
                let bhov = enabled && p.is_hovered(btn_r);
                let fill_c = if bhov {
                    p.tokens.accent_soft
                } else {
                    p.tokens.surface_idle
                };
                if let Ok(fb) = p.st.surface.get_or_create_brush(fill_c) {
                    unsafe {
                        p.st.surface.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: btn_r,
                                radiusX: p.tokens.radii.sm,
                                radiusY: p.tokens.radii.sm,
                            },
                            &fb,
                        );
                    }
                }
                draw_text_line(
                    p.st,
                    lbl,
                    p.tokens.typography.secondary,
                    FontWeight::Medium,
                    TextAlign::Center,
                    false,
                    btn_r,
                    if enabled {
                        p.tokens.text
                    } else {
                        p.tokens.disabled_text
                    },
                );
                if enabled {
                    controls.push(HitControl {
                        rect: clip_ctrl_rect(btn_r, p.view_bottom),
                        action: act,
                        focusable: false,
                    });
                }
            }
        }
        *y += row_h + 6.0;
    }

    if let Some((_, cur_y)) = p.st.dragging_module {
        if !module_row_rects.is_empty() {
            let mut line_y = module_row_rects[0].1.top - 3.0;
            for (_, r) in module_row_rects.iter() {
                if cur_y > (r.top + r.bottom) * 0.5 {
                    line_y = r.bottom + 3.0;
                }
            }
            if line_y >= CONTENT_TOP && line_y <= p.view_bottom {
                if let Ok(acc_b) = p.st.surface.get_or_create_brush(p.tokens.accent) {
                    unsafe {
                        p.st.surface.d2d_ctx.DrawLine(
                            D2D_POINT_2F { x: p.cx0 + 4.0, y: line_y },
                            D2D_POINT_2F { x: p.cx1 - 4.0, y: line_y },
                            &acc_b,
                            2.0,
                            None,
                        );
                    }
                }
            }
        }
    }

    *y += 8.0;
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    section_heading(p, y, p.lang.t("tb_cfg.section"));
    toggle_row(p, y, "topbar.enable", p.lang.t("tb_cfg.enable"), p.lang.t("tb_cfg.enable_desc"), cfg.topbar.enabled, ControlAction::ToggleTopBar, controls);
    toggle_row(p, y, "topbar.corner_strip", p.lang.t("tb_cfg.corner_strip"), p.lang.t("tb_cfg.corner_strip_desc"), cfg.topbar.show_desktop_strip, ControlAction::ToggleDesktopStrip, controls);
    toggle_row(p, y, "topbar.adaptive_color", p.lang.t("tb_cfg.adaptive_color"), p.lang.t("tb_cfg.adaptive_color_desc"), cfg.topbar.adaptive_color, ControlAction::ToggleAdaptiveBar, controls);
    toggle_row(p, y, "topbar.adaptive_solid", p.lang.t("tb_cfg.adaptive_solid"), p.lang.t("tb_cfg.adaptive_solid_desc"), cfg.topbar.adaptive_disable_glass, ControlAction::ToggleAdaptiveSolid, controls);
    toggle_row(p, y, "topbar.reserve_workarea", p.lang.t("tb_cfg.reserve_workarea"), p.lang.t("tb_cfg.reserve_workarea_desc"), cfg.topbar.reserve_work_area, ControlAction::ToggleReserveWorkArea, controls);
    toggle_row(p, y, "topbar.clock_centered", p.lang.t("tb_cfg.center_clock"), p.lang.t("tb_cfg.center_clock_desc"), cfg.topbar.clock_centered, ControlAction::ToggleClockCentered, controls);
    toggle_row(p, y, "topbar.clock_24h", p.lang.t("clock.24h"), p.lang.t("clock.24h_desc"), cfg.topbar.clock_24h, ControlAction::ToggleClock24h, controls);
    toggle_row(p, y, "topbar.clock_seconds", p.lang.t("clock.seconds"), p.lang.t("clock.seconds_desc"), cfg.topbar.clock_show_seconds, ControlAction::ToggleClockSeconds, controls);
    toggle_row(p, y, "topbar.clock_date", p.lang.t("clock.show_date"), p.lang.t("clock.show_date_desc"), cfg.topbar.clock_show_date, ControlAction::ToggleClockShowDate, controls);
    toggle_row(p, y, "topbar.global_menu", p.lang.t("tb_cfg.global_menu"), p.lang.t("tb_cfg.global_menu_desc"), cfg.topbar.show_global_menu, ControlAction::ToggleGlobalMenu, controls);
    let weather_title = p.lang.t("tb_cfg.weather_title");
    let weather_desc = if cfg.topbar.weather.has_coords && !cfg.topbar.weather.city_name.is_empty() {
        p.lang.t("tb_cfg.weather_desc_city")
    } else {
        p.lang.t("tb_cfg.weather_desc_unset")
    };
    toggle_row(p, y, "topbar.weather_enabled", weather_title, weather_desc, cfg.topbar.weather.enabled, ControlAction::ToggleWeatherWidget, controls);
    if cfg.topbar.weather.enabled {
        toggle_row(
            p,
            y,
            "topbar.weather_fahrenheit",
            p.lang.t("tb_cfg.weather_fahrenheit"),
            p.lang.t("tb_cfg.weather_fahrenheit_desc"),
            cfg.topbar.weather.use_fahrenheit,
            ControlAction::ToggleWeatherFahrenheit,
            controls,
        );
    }
    slider_row(p, y, "topbar.height", p.lang.t("tb_cfg.height"), p.lang.t("tb_cfg.height_desc"), SliderKind::TopBarHeight, cfg, bat, sliders);

    section_heading(p, y, p.lang.t("tb_cfg.monitor"));
    let monitors = enumerate_monitors();
    let mut tb_mon_owned: Vec<(String, bool, ControlAction)> = Vec::new();
    tb_mon_owned.push((
        p.lang.t("monitor.primary").to_string(),
        cfg.topbar.monitor_mode == TopBarMonitorMode::Primary,
        ControlAction::SetTopBarMonitor(TopBarMonitorMode::Primary, 0),
    ));
    tb_mon_owned.push((
        p.lang.t("monitor.all").to_string(),
        cfg.topbar.monitor_mode == TopBarMonitorMode::All,
        ControlAction::SetTopBarMonitor(TopBarMonitorMode::All, 0),
    ));
    for (idx, _) in monitors.iter().enumerate().take(4) {
        tb_mon_owned.push((
            format!("{} {}", p.lang.t("monitor.display_n"), idx + 1),
            cfg.topbar.monitor_mode == TopBarMonitorMode::Specific && cfg.topbar.monitor_index == idx,
            ControlAction::SetTopBarMonitor(TopBarMonitorMode::Specific, idx),
        ));
    }
    let tb_mon_opts: Vec<(&str, bool, ControlAction)> = tb_mon_owned
        .iter()
        .map(|(lbl, sel, act)| (lbl.as_str(), *sel, act.clone()))
        .collect();
    segmented_row(p, y, Some("topbar.monitor"), &tb_mon_opts, controls);
}

fn render_appearance(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    section_heading(p, y, p.lang.t("app_cfg.theme_mode"));
    let cur_mode = p.st.config.theme.resolved_mode();
    segmented_row(
        p,
        y,
        Some("app.theme_mode"),
        &[
            (p.lang.t("theme.system"), cur_mode == ThemeMode::System, ControlAction::SetThemeMode(ThemeMode::System)),
            (p.lang.t("theme.dark"), cur_mode == ThemeMode::Dark, ControlAction::SetThemeMode(ThemeMode::Dark)),
            (p.lang.t("theme.light"), cur_mode == ThemeMode::Light, ControlAction::SetThemeMode(ThemeMode::Light)),
        ],
        controls,
    );

    section_heading(p, y, p.lang.t("app_cfg.accent_color"));
    let swatch_row_h = 48.0;
    let swatch_card = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + swatch_row_h,
    };
    let _ = p.note_setting_y("app.accent_color", *y);
    if p.is_visible(swatch_card) {
        draw_settings_card(&p.st.surface, swatch_card, p.tokens, ControlState::normal(), 1.0);
        let spacing = (p.cx1 - p.cx0 - 28.0) / ACCENT_PRESETS.len() as f32;
        for (idx, preset) in ACCENT_PRESETS.iter().enumerate() {
            let cx = p.cx0 + 14.0 + spacing * (idx as f32 + 0.5);
            let cy = *y + swatch_row_h * 0.5;
            let c = D2D1_COLOR_F {
                r: preset.rgba[0],
                g: preset.rgba[1],
                b: preset.rgba[2],
                a: 1.0,
            };
            let selected = (p.st.config.theme.accent_color[0] - preset.rgba[0]).abs() < 0.03
                && (p.st.config.theme.accent_color[1] - preset.rgba[1]).abs() < 0.03
                && (p.st.config.theme.accent_color[2] - preset.rgba[2]).abs() < 0.03;
            let hit = D2D_RECT_F {
                left: cx - 16.0,
                top: (*y).max(CONTENT_TOP),
                right: cx + 16.0,
                bottom: (*y + swatch_row_h).min(p.view_bottom),
            };
            let hovered = p.is_hovered(hit);
            unsafe {
                if selected {
                    if let Ok(ring_b) = p.st.surface.get_or_create_brush(p.tokens.text) {
                        p.st.surface.d2d_ctx.DrawEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 14.5,
                                radiusY: 14.5,
                            },
                            &ring_b,
                            2.0,
                            None,
                        );
                    }
                } else if hovered {
                    if let Ok(ring_b) = p.st.surface.get_or_create_brush(p.tokens.border) {
                        p.st.surface.d2d_ctx.DrawEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 14.0,
                                radiusY: 14.0,
                            },
                            &ring_b,
                            1.4,
                            None,
                        );
                    }
                }
                if let Ok(sb) = p.st.surface.get_or_create_brush(c) {
                    p.st.surface.d2d_ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: 11.0,
                            radiusY: 11.0,
                        },
                        &sb,
                    );
                }
            }
            if hit.bottom > hit.top {
                if p.is_ctrl_focused(controls.len()) {
                    draw_focus_ring(&p.st.surface, hit, p.tokens.radii.sm, p.tokens, 1.0);
                }
                controls.push(HitControl {
                    rect: hit,
                    action: ControlAction::SetAccentColor(preset.rgba),
                    focusable: true,
                });
            }
        }
    }
    *y += swatch_row_h + p.tokens.space.sm + 1.0;

    section_heading(p, y, p.lang.t("app_cfg.density"));
    segmented_row(
        p,
        y,
        Some("app.density"),
        &[
            (p.lang.t("app_cfg.compact"), p.st.config.theme.ui_density == UiDensity::Compact, ControlAction::SetUiDensity(UiDensity::Compact)),
            (p.lang.t("app_cfg.comfortable"), p.st.config.theme.ui_density == UiDensity::Comfortable, ControlAction::SetUiDensity(UiDensity::Comfortable)),
            (p.lang.t("app_cfg.spacious"), p.st.config.theme.ui_density == UiDensity::Spacious, ControlAction::SetUiDensity(UiDensity::Spacious)),
        ],
        controls,
    );

    section_heading(p, y, p.lang.t("set.sec_visual"));
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    toggle_row(p, y, "app.blur", p.lang.t("app_cfg.blur"), p.lang.t("app_cfg.blur_desc"), cfg.theme.blur_enabled, ControlAction::ToggleBlur, controls);
    slider_row(p, y, "app.opacity", p.lang.t("app_cfg.opacity"), p.lang.t("app_cfg.opacity_desc"), SliderKind::GlassOpacity, cfg, bat, sliders);
    slider_row(p, y, "app.corner_radius", p.lang.t("app_cfg.corner_radius"), p.lang.t("app_cfg.corner_radius_desc"), SliderKind::DockCornerRadius, cfg, bat, sliders);
    slider_row(p, y, "app.text_scale", p.lang.t("app_cfg.text_scale"), p.lang.t("app_cfg.text_scale_desc"), SliderKind::TextScale, cfg, bat, sliders);
}

fn render_animations(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    section_heading(p, y, p.lang.t("set.sec_motion"));
    toggle_row(p, y, "anim.enabled", p.lang.t("anim.enable"), p.lang.t("anim.enable_desc"), cfg.animations.enabled, ControlAction::ToggleAnimations, controls);
    toggle_row(p, y, "anim.reduced_motion", p.lang.t("anim.reduced_motion"), p.lang.t("anim.reduced_motion_desc"), cfg.animations.reduced_motion, ControlAction::ToggleReducedMotion, controls);
    toggle_row(p, y, "anim.respect_os", p.lang.t("anim.respect_os"), p.lang.t("anim.respect_os_desc"), cfg.animations.respect_os_reduced_motion, ControlAction::ToggleRespectOsMotion, controls);
    slider_row(p, y, "anim.speed", p.lang.t("anim.speed"), p.lang.t("anim.speed_desc"), SliderKind::AnimIntensity, cfg, bat, sliders);
}

fn render_performance(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    section_heading(p, y, p.lang.t("perf.profile"));
    let prof = p.st.config.performance.profile;
    segmented_row(
        p,
        y,
        Some("perf.profile"),
        &[
            (p.lang.t("perf.low"), prof == PerformanceProfile::LowResource, ControlAction::SetPerfProfile(PerformanceProfile::LowResource)),
            (p.lang.t("perf.balanced"), prof == PerformanceProfile::Balanced, ControlAction::SetPerfProfile(PerformanceProfile::Balanced)),
            (p.lang.t("perf.high"), prof == PerformanceProfile::HighQuality, ControlAction::SetPerfProfile(PerformanceProfile::HighQuality)),
        ],
        controls,
    );

    let prof_summary = match prof {
        PerformanceProfile::LowResource => p.lang.t("perf.low_summary"),
        PerformanceProfile::Balanced => p.lang.t("perf.balanced_summary"),
        PerformanceProfile::HighQuality => p.lang.t("perf.high_summary"),
    };
    info_card(p, y, None, p.lang.t("perf.behavior"), prof_summary, true);

    section_heading(p, y, p.lang.t("set.sec_hardware"));
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    toggle_row(p, y, "perf.gpu", p.lang.t("perf.gpu_title"), p.lang.t("perf.gpu_desc"), cfg.performance.hardware_acceleration, ControlAction::ToggleHardwareAccel, controls);
    toggle_row(p, y, "perf.pause_hidden", p.lang.t("perf.pause_hidden"), p.lang.t("perf.pause_hidden_desc"), cfg.performance.pause_hidden_rendering, ControlAction::TogglePauseHidden, controls);
    slider_row(p, y, "perf.cache_limit", p.lang.t("perf.cache_limit"), p.lang.t("perf.cache_limit_desc"), SliderKind::CacheLimitMb, cfg, bat, sliders);

    let hw = &p.st.hardware;
    let hw_line1 = format!(
        "CPU: {}  •  RAM: {} / {} MB",
        hw.logical_cores, hw.avail_ram_mb, hw.total_ram_mb
    );
    let hw_line2 = format!(
        "GPU: {} ({} MB VRAM){}",
        hw.gpu_name,
        hw.gpu_vram_mb,
        if hw.is_software_warp_only { " • WARP" } else { "" }
    );
    info_card(p, y, None, &hw_line1, &hw_line2, false);
}

fn render_battery(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let bat = &p.st.battery;
    let status_title = if !bat.present {
        p.lang.t("bat.desktop_ac").to_string()
    } else if bat.is_charging {
        format!("{}% — {}", bat.percent, p.lang.t("bat.charging_ac"))
    } else if let Some(secs) = bat.remaining_secs {
        let m = secs / 60;
        format!("{}% — ~{}h {:02}m", bat.percent, m / 60, m % 60)
    } else {
        format!("{}% — {}", bat.percent, p.lang.t("bat.on_battery"))
    };
    let sub_str = if bat.battery_saver {
        p.lang.t("bat.saver_active")
    } else {
        p.lang.t("bat.select_mode_desc")
    };
    section_heading(p, y, p.lang.t("set.sec_power_mode"));
    info_card(p, y, Some("bat.power_mode"), &status_title, sub_str, false);

    segmented_row(
        p,
        y,
        None,
        &[
            (p.lang.t("bat.power_saver"), bat.power_mode == PowerMode::PowerSaver, ControlAction::SetPowerMode(PowerMode::PowerSaver)),
            (p.lang.t("perf.balanced"), bat.power_mode == PowerMode::Balanced, ControlAction::SetPowerMode(PowerMode::Balanced)),
            (p.lang.t("tab.performance"), bat.power_mode == PowerMode::HighPerformance, ControlAction::SetPowerMode(PowerMode::HighPerformance)),
        ],
        controls,
    );

    section_heading(p, y, p.lang.t("set.sec_timeouts"));
    let cfg = &p.st.config;
    slider_row(p, y, "bat.screen_off", p.lang.t("bat.screen_off"), p.lang.t("bat.screen_off_desc"), SliderKind::BatteryScreenTimeout, cfg, bat, sliders);
    slider_row(p, y, "bat.sleep", p.lang.t("bat.sleep"), p.lang.t("bat.sleep_desc"), SliderKind::BatterySleepTimeout, cfg, bat, sliders);
    slider_row(p, y, "bat.saver_threshold", p.lang.t("bat.saver_threshold"), p.lang.t("bat.saver_threshold_desc"), SliderKind::BatterySaverThreshold, cfg, bat, sliders);
    slider_row(p, y, "bat.low_alert", p.lang.t("bat.low_alert"), p.lang.t("bat.low_alert_desc"), SliderKind::LowBatteryAlertPct, cfg, bat, sliders);

    section_heading(p, y, p.lang.t("set.sec_battery_bar"));
    toggle_row(p, y, "bat.show_topbar", p.lang.t("bat.show_topbar"), p.lang.t("bat.show_topbar_desc"), cfg.topbar.show_battery, ControlAction::ToggleShowBattery, controls);
    toggle_row(p, y, "bat.show_pct", p.lang.t("bat.show_pct"), p.lang.t("bat.show_pct_desc"), cfg.battery.show_percentage, ControlAction::ToggleBatPercentage, controls);
    toggle_row(p, y, "bat.colorize", p.lang.t("bat.colorize"), p.lang.t("bat.colorize_desc"), cfg.battery.colorize_icon, ControlAction::ToggleBatColorize, controls);
    toggle_row(p, y, "bat.reduce_blur", p.lang.t("bat.reduce_blur"), p.lang.t("bat.reduce_blur_desc"), cfg.battery.reduce_effects_on_battery_saver, ControlAction::ToggleBatReduceEffects, controls);

    button_row(
        p,
        y,
        &[
            (p.lang.t("bat.health_report"), ControlAction::GenerateBatteryReport, ButtonVariant::Secondary),
            (p.lang.t("bat.win_power"), ControlAction::OpenWinPowerSettings, ButtonVariant::Secondary),
        ],
        controls,
    );
}

fn render_powertools(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let pt = &p.st.config.powertools;
    section_heading(p, y, p.lang.t("set.sec_utilities"));
    toggle_row(p, y, "pt.always_on_top", p.lang.t("pt_cfg.aot_title"), p.lang.t("pt_cfg.aot_desc"), pt.always_on_top, ControlAction::TogglePtAlwaysOnTop, controls);
    toggle_row(p, y, "pt.awake", p.lang.t("pt_cfg.awake_title"), p.lang.t("pt_cfg.awake_desc"), pt.awake, ControlAction::TogglePtAwake, controls);
    toggle_row(p, y, "pt.color_picker", p.lang.t("pt_cfg.color_picker_title"), p.lang.t("pt_cfg.color_picker_desc"), pt.color_picker, ControlAction::TogglePtColorPicker, controls);
    toggle_row(p, y, "pt.window_hopper", p.lang.t("pt_cfg.hopper_title"), p.lang.t("pt_cfg.hopper_desc"), pt.window_hopper, ControlAction::TogglePtWindowHopper, controls);
    toggle_row(p, y, "pt.plain_paste", p.lang.t("pt_cfg.plain_paste_title"), p.lang.t("pt_cfg.plain_paste_desc"), pt.plain_text_paste, ControlAction::TogglePtPlainPaste, controls);
    toggle_row(p, y, "pt.light_switch", p.lang.t("pt_cfg.light_switch_title"), p.lang.t("pt_cfg.light_switch_desc"), pt.light_switch, ControlAction::TogglePtLightSwitch, controls);
    toggle_row(p, y, "pt.screen_ruler", p.lang.t("pt_cfg.ruler_title"), p.lang.t("pt_cfg.ruler_desc"), pt.screen_ruler, ControlAction::TogglePtScreenRuler, controls);
    toggle_row(p, y, "pt.fancy_zones", p.lang.t("pt_cfg.fancy_zones_title"), p.lang.t("pt_cfg.fancy_zones_desc"), pt.fancy_zones, ControlAction::TogglePtFancyZones, controls);
    toggle_row(p, y, "pt.power_display", p.lang.t("pt_cfg.ddc_title"), p.lang.t("pt_cfg.ddc_desc"), pt.power_display, ControlAction::TogglePtPowerDisplay, controls);
    toggle_row(p, y, "pt.grab_move", p.lang.t("pt_cfg.alt_drag_title"), p.lang.t("pt_cfg.alt_drag_desc"), pt.grab_and_move, ControlAction::TogglePtGrabMove, controls);
}

fn render_notifications_privacy(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let cfg = &p.st.config;
    section_heading(p, y, p.lang.t("cal.notifications_title"));
    toggle_row(p, y, "notif.enabled", p.lang.t("notif.enable"), p.lang.t("notif.enable_desc"), cfg.notifications.enabled, ControlAction::ToggleNotifications, controls);
    toggle_row(p, y, "notif.updates", p.lang.t("notif.updates"), p.lang.t("notif.updates_desc"), cfg.notifications.update_notifications, ControlAction::ToggleUpdateNotifs, controls);
    toggle_row(p, y, "notif.media", p.lang.t("notif.media"), p.lang.t("notif.media_desc"), cfg.notifications.media_toast, ControlAction::ToggleMediaToast, controls);
    toggle_row(p, y, "notif.battery", p.lang.t("notif.battery"), p.lang.t("notif.battery_desc"), cfg.notifications.battery_alerts, ControlAction::ToggleBatteryAlerts, controls);
    toggle_row(p, y, "notif.sounds", p.lang.t("notif.sounds"), p.lang.t("notif.sounds_desc"), cfg.notifications.sounds_enabled, ControlAction::ToggleSounds, controls);

    section_heading(p, y, p.lang.t("priv.section"));
    info_card(p, y, None, p.lang.t("priv.zero_telemetry"), p.lang.t("priv.zero_telemetry_desc"), true);

    section_heading(p, y, p.lang.t("priv.log_level"));
    let ll = cfg.privacy.log_level;
    segmented_row(
        p,
        y,
        Some("priv.log_level"),
        &[
            (p.lang.t("log.off"), ll == LogLevel::Off, ControlAction::SetLogLevel(LogLevel::Off)),
            (p.lang.t("log.error"), ll == LogLevel::Error, ControlAction::SetLogLevel(LogLevel::Error)),
            (p.lang.t("log.warn"), ll == LogLevel::Warn, ControlAction::SetLogLevel(LogLevel::Warn)),
            (p.lang.t("log.info"), ll == LogLevel::Info, ControlAction::SetLogLevel(LogLevel::Info)),
            (p.lang.t("log.debug"), ll == LogLevel::Debug, ControlAction::SetLogLevel(LogLevel::Debug)),
        ],
        controls,
    );
    toggle_row(p, y, "priv.diag_mode", p.lang.t("priv.diag_mode"), p.lang.t("priv.diag_mode_desc"), cfg.privacy.diagnostic_mode, ControlAction::ToggleDiagnosticMode, controls);
    let _ = p.note_setting_y("priv.export_diag", *y);
    button_row(
        p,
        y,
        &[(
            p.lang.t("priv.export_diag"),
            ControlAction::ExportDiagnostics,
            ButtonVariant::Secondary,
        )],
        controls,
    );
}

fn render_backup_restore(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let _ = p.note_setting_y("bak.export_import", *y);
    button_row(
        p,
        y,
        &[
            (p.lang.t("backup.export_zip"), ControlAction::ExportBackupZip, ButtonVariant::Primary),
            (p.lang.t("backup.import_zip"), ControlAction::ImportBackupFile, ButtonVariant::Secondary),
        ],
        controls,
    );

    section_heading(p, y, p.lang.t("bak.scope"));
    let rc = p.st.restore_category;
    segmented_row(
        p,
        y,
        None,
        &[
            (p.lang.t("common.all"), rc == BackupCategory::All, ControlAction::SetRestoreCategory(BackupCategory::All)),
            (p.lang.t("tab.appearance"), rc == BackupCategory::Appearance, ControlAction::SetRestoreCategory(BackupCategory::Appearance)),
            (p.lang.t("set.dock_and_bar"), rc == BackupCategory::DockAndTopBar, ControlAction::SetRestoreCategory(BackupCategory::DockAndTopBar)),
            (p.lang.t("bak.perf_tools"), rc == BackupCategory::PerformanceAndPowerTools, ControlAction::SetRestoreCategory(BackupCategory::PerformanceAndPowerTools)),
        ],
        controls,
    );

    section_heading(p, y, p.lang.t("set.sec_backup_files"));
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    toggle_row(p, y, "bak.auto_update", p.lang.t("bak.auto_before_update"), p.lang.t("bak.auto_before_update_desc"), cfg.backup.auto_backup_before_update, ControlAction::ToggleAutoBackupBeforeUpdate, controls);
    slider_row(p, y, "bak.retention", p.lang.t("bak.retention"), p.lang.t("bak.retention_desc"), SliderKind::BackupRetention, cfg, bat, sliders);

    let bdir = active_backups_dir(&p.st.config);
    let _ = p.note_setting_y("bak.create_now", *y);
    button_row(
        p,
        y,
        &[
            (p.lang.t("bak.create_now"), ControlAction::CreateQuickBackup, ButtonVariant::Secondary),
            (p.lang.t("bak.open_folder"), ControlAction::OpenBackupsDir, ButtonVariant::Secondary),
        ],
        controls,
    );

    section_heading(
        p,
        y,
        &format!("{} ({})", p.lang.t("bak.available"), bdir.display()),
    );
    if p.st.local_backups.is_empty() {
        let empty_r = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + 92.0,
        };
        if p.is_visible(empty_r) {
            draw_settings_card(&p.st.surface, empty_r, p.tokens, ControlState::normal(), 1.0);
            draw_empty_state(
                &p.st.surface,
                empty_r,
                p.lang.t("bak.none"),
                Some(p.lang.t("bak.none_desc")),
                p.tokens,
                1.0,
                p.rtl,
            );
        }
        *y += 98.0;
    } else {
        let items = p.st.local_backups.clone();
        for b in items.into_iter().take(8) {
            let status_lbl = if b.valid {
                p.lang.t("set.crc_ok")
            } else {
                p.lang.t("set.corrupted")
            };
            let sub = format!(
                "v{}  •  {:.1} KB  •  {}",
                b.app_version,
                b.size_bytes as f64 / 1024.0,
                status_lbl
            );
            info_card(p, y, None, &b.file_name, &sub, false);
            button_row(
                p,
                y,
                &[
                    (p.lang.t("common.restore"), ControlAction::RestoreLocalBackup(b.path.clone()), ButtonVariant::Secondary),
                    (p.lang.t("common.delete"), ControlAction::DeleteLocalBackup(b.path), ButtonVariant::Danger),
                ],
                controls,
            );
        }
    }
}

fn render_footprint_cleanup(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    info_card(
        p,
        y,
        None,
        &format!(
            "{}: {}  •  {} {}",
            p.lang.t("set.storage_mode"),
            p.st.manifest.storage_mode,
            p.st.manifest.entries.len(),
            p.lang.t("fp.tracked")
        ),
        p.lang.t("fp.policy_note"),
        true,
    );

    let entries = p.st.manifest.entries.clone();
    for entry in entries {
        let own = match entry.ownership {
            OwnershipStatus::ConfirmedOwned => p.lang.t("fp.owned"),
            OwnershipStatus::DetectedLegacy => p.lang.t("fp.legacy"),
        };
        let req = if entry.required {
            p.lang.t("fp.required")
        } else if entry.user_enabled {
            p.lang.t("fp.opt_enabled")
        } else {
            p.lang.t("fp.opt_inactive")
        };
        let sz_str = if entry.size_bytes > 0 {
            format!("{:.1} KB", entry.size_bytes as f64 / 1024.0)
        } else if entry.exists {
            p.lang.t("set.active").to_string()
        } else {
            p.lang.t("set.not_present").to_string()
        };
        let title = format!("{}  [{} • {} • {}]", entry.name, own, req, sz_str);
        let sub = format!("{} — {}", entry.location, entry.purpose);
        info_card(p, y, None, &title, &sub, false);
    }

    button_row(
        p,
        y,
        &[
            (
                p.lang.t("fp.open_app_folder"),
                ControlAction::OpenFootprintPath(paths::current_paths().exe_dir),
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("fp.export_manifest"),
                ControlAction::ExportManifest,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );

    let _ = p.note_setting_y("fp.cleanup", *y);
    section_heading(p, y, p.lang.t("fp.safe_cleanup"));
    button_row(
        p,
        y,
        &[
            (p.lang.t("fp.clear_cache"), ControlAction::ClearCache, ButtonVariant::Secondary),
            (p.lang.t("fp.clear_logs"), ControlAction::ClearLogs, ButtonVariant::Secondary),
            (p.lang.t("fp.clear_updates"), ControlAction::ClearUpdates, ButtonVariant::Secondary),
        ],
        controls,
    );
    button_row(
        p,
        y,
        &[(
            p.lang.t("fp.remove_autostart"),
            ControlAction::RemoveAutostartIntegration,
            ButtonVariant::Secondary,
        )],
        controls,
    );
    let _ = p.note_setting_y("fp.uninstall", *y);
    button_row(
        p,
        y,
        &[(
            p.lang.t("cleanup.uninstall_btn"),
            ControlAction::CleanUninstall,
            ButtonVariant::Danger,
        )],
        controls,
    );
}

fn render_updates_about(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let status_title = match &p.st.update_status {
        UpdateUiStatus::Idle => format!(
            "{APP_NAME} v{APP_VERSION}  ({}/{})",
            p.st.config.updates.repo_owner, p.st.config.updates.repo_name
        ),
        UpdateUiStatus::Checking => p.lang.t("upd.checking").to_string(),
        UpdateUiStatus::Result(UpdateCheckResult::UpToDate { current, latest }) => {
            format!(
                "{} (v{current}{})",
                p.lang.t("upd.up_to_date"),
                latest
                    .as_ref()
                    .map(|l| format!(" • v{l}"))
                    .unwrap_or_default()
            )
        }
        UpdateUiStatus::Result(UpdateCheckResult::UpdateAvailable(rel)) => {
            format!(
                "{}: v{} ({})",
                p.lang.t("upd.available"),
                rel.version,
                if rel.prerelease {
                    p.lang.t("set.beta_channel")
                } else {
                    p.lang.t("set.stable_channel")
                }
            )
        }
        UpdateUiStatus::Result(UpdateCheckResult::Skipped(rel)) => {
            format!("v{} — {}", rel.version, p.lang.t("upd.skip_version"))
        }
        UpdateUiStatus::Result(UpdateCheckResult::Disabled) => {
            p.lang.t("set.updates_disabled").to_string()
        }
        UpdateUiStatus::Result(UpdateCheckResult::OfflineOrError(e))
        | UpdateUiStatus::Error(e) => e.clone(),
        UpdateUiStatus::Downloading { downloaded, total } => {
            if *total > 0 {
                let pct = (*downloaded as f64 * 100.0 / *total as f64).min(100.0);
                format!(
                    "{pct:.0}% ({:.1} / {:.1} MB)",
                    *downloaded as f64 / 1_048_576.0,
                    *total as f64 / 1_048_576.0
                )
            } else {
                format!("{:.1} MB", *downloaded as f64 / 1_048_576.0)
            }
        }
        UpdateUiStatus::ReadyToInstall(staged) => {
            let sig_lbl = if staged.manifest_signature_verified {
                "ECDSA P-256 OK"
            } else {
                "SHA-256"
            };
            format!(
                "v{} ({} • {})",
                staged.version,
                if staged.sha256_verified { "OK" } else { "—" },
                sig_lbl
            )
        }
    };

    let sub_info = if let Some(rel) = &p.st.latest_release {
        let size_mb = rel
            .portable_asset
            .as_ref()
            .map(|a| format!("{:.1} MB", a.size as f64 / 1_048_576.0))
            .unwrap_or_else(|| "—".into());
        format!(
            "{}  •  {}  •  {}",
            if rel.published_at.is_empty() { "—" } else { &rel.published_at },
            size_mb,
            rel.notes.lines().next().unwrap_or(GITHUB_RELEASES_URL)
        )
    } else {
        format!(
            "{}: {:?}  •  HTTPS + SHA256SUMS",
            p.lang.t("upd.channel"),
            p.st.config.updates.channel
        )
    };
    info_card(p, y, None, &status_title, &sub_info, true);

    match &p.st.update_status {
        UpdateUiStatus::Checking => {
            let prog_r = D2D_RECT_F {
                left: (p.cx0 + p.cx1) * 0.5 - 12.0,
                top: *y,
                right: (p.cx0 + p.cx1) * 0.5 + 12.0,
                bottom: *y + 24.0,
            };
            if p.is_visible(prog_r) {
                draw_progress_indicator(&p.st.surface, prog_r, None, 0.8, p.tokens, 1.0);
            }
            *y += 30.0;
        }
        UpdateUiStatus::Downloading { downloaded, total } if *total > 0 => {
            let frac = (*downloaded as f32 / *total as f32).clamp(0.0, 1.0);
            let prog_r = D2D_RECT_F {
                left: p.cx0,
                top: *y + 2.0,
                right: p.cx1,
                bottom: *y + 8.0,
            };
            if p.is_visible(prog_r) {
                draw_progress_indicator(&p.st.surface, prog_r, Some(frac), 0.0, p.tokens, 1.0);
            }
            *y += 16.0;
        }
        _ => {}
    }

    section_heading(p, y, p.lang.t("upd.channel"));
    let ch = p.st.config.updates.channel;
    segmented_row(
        p,
        y,
        Some("upd.channel"),
        &[
            (p.lang.t("set.stable_channel"), ch == UpdateChannel::Stable, ControlAction::SetUpdateChannel(UpdateChannel::Stable)),
            (p.lang.t("set.beta_channel"), ch == UpdateChannel::Beta, ControlAction::SetUpdateChannel(UpdateChannel::Beta)),
        ],
        controls,
    );

    toggle_row(
        p,
        y,
        "upd.auto_checks",
        p.lang.t("upd.auto_checks"),
        p.lang.t("upd.auto_checks_desc"),
        p.st.config.updates.auto_check,
        ControlAction::ToggleAutoCheckUpdates,
        controls,
    );

    let _ = p.note_setting_y("upd.check_now", *y);
    button_row(
        p,
        y,
        &[
            (p.lang.t("updates.check_now"), ControlAction::CheckForUpdates, ButtonVariant::Primary),
            (p.lang.t("upd.open_releases"), ControlAction::OpenGitHubReleases, ButtonVariant::Secondary),
        ],
        controls,
    );

    if p.st.latest_release.is_some() {
        button_row(
            p,
            y,
            &[
                (p.lang.t("updates.download_install"), ControlAction::DownloadAndStageUpdate, ButtonVariant::Primary),
                (p.lang.t("upd.skip_version"), ControlAction::SkipLatestVersion, ButtonVariant::Secondary),
            ],
            controls,
        );
    }

    section_heading(p, y, p.lang.t("upd.history"));
    if p.st.update_history.is_empty() {
        let empty_r = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + 84.0,
        };
        if p.is_visible(empty_r) {
            draw_settings_card(&p.st.surface, empty_r, p.tokens, ControlState::normal(), 1.0);
            draw_empty_state(
                &p.st.surface,
                empty_r,
                p.lang.t("upd.no_history"),
                Some(GITHUB_REPO_URL),
                p.tokens,
                1.0,
                p.rtl,
            );
        }
        *y += 92.0;
    } else {
        for h in p.st.update_history.iter().take(6) {
            info_card(
                p,
                y,
                None,
                &format!("v{} → v{}  [{}]", h.from_version, h.to_version, h.status),
                &h.notes,
                false,
            );
        }
    }

    section_heading(p, y, p.lang.t("set.sec_about"));
    info_card(
        p,
        y,
        None,
        &format!("{APP_NAME} v{APP_VERSION}  •  MIT (2026 leqsiii)"),
        &format!("{GITHUB_REPO_URL}  •  Windows x64 Native Shell"),
        false,
    );
}
