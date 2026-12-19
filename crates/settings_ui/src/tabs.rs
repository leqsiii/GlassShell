//! Redesigned Settings Center category pages and live search results in
//! macOS-style Inset Grouped Lists, rendered natively on
//! Direct3D 11 + Direct2D + DirectComposition via `glass_gfx::DesignTokens`.

use crate::model::{
    ControlAction, FocusTarget, HitControl, SettingsState, SettingsTab, SliderKind, SliderTrack,
    UpdateUiStatus,
};
use glass_core::backup::{active_backups_dir, BackupCategory};
use glass_core::footprint::OwnershipStatus;
use glass_core::meta::{has_release_signing_public_key, APP_NAME, APP_VERSION, GITHUB_REPO_URL};
use glass_core::paths;
use glass_core::updater::UpdateCheckResult;
use glass_core::{
    AppConfig, BatteryDisplayMode, CornerPreset, DockMonitorMode, LogLevel, ModuleVisibility,
    PerformanceProfile, SpaceZoneRect, ThemeMode, TopBarModuleId, TopBarMonitorMode, TopBarZone,
    UiDensity, UiLang, UpdateChannel, CURRENT_HIGHLIGHTS,
};
use glass_gfx::{
    color_with_alpha, draw_button, draw_dropdown, draw_empty_state, draw_focus_ring,
    draw_inset_group, draw_inset_row_divider, draw_mini_badge, draw_progress_indicator,
    draw_section_header, draw_segmented_control_animated, draw_settings_row, draw_slider,
    draw_specular_rim, draw_status_indicator, draw_toggle, ButtonVariant, ControlState,
    DesignTokens, FontWeight, StatusTone, TextAlign, ACCENT_PRESETS,
};
use glass_win_shell::{enumerate_monitors, BatteryDetails, PowerMode};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;

pub const SIDE_W: f32 = 240.0;
pub const HEADER_H: f32 = 50.0;
pub const CONTENT_TOP: f32 = HEADER_H + 14.0;
pub const FOOTER_H: f32 = 58.0;
pub const CONTENT_BOTTOM_PAD: f32 = FOOTER_H + 22.0;

pub struct TabRenderResult {
    pub content_h: f32,
    pub visible_h: f32,
    pub scroll_target_y: Option<f32>,
    pub preview_zone_rects: [(TopBarZone, D2D_RECT_F); 3],
    pub preview_chip_rects: Vec<(TopBarModuleId, TopBarZone, D2D_RECT_F)>,
}

fn empty_preview_zones() -> [(TopBarZone, D2D_RECT_F); 3] {
    let z = D2D_RECT_F::default();
    [
        (TopBarZone::Left, z),
        (TopBarZone::Center, z),
        (TopBarZone::Right, z),
    ]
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
        r.bottom >= CONTENT_TOP - 4.0 && r.top <= self.view_bottom + 24.0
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

    fn is_pressed(&self, r: D2D_RECT_F) -> bool {
        let Some((px, py)) = self.st.pressed_pos else {
            return false;
        };
        px >= r.left
            && px <= r.right
            && py >= r.top
            && py <= r.bottom
            && py >= CONTENT_TOP
            && py <= self.view_bottom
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

fn draw_mono_line(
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
    let Some(font) = st.cached_mono_font(size, weight, align, rtl) else {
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

// ── Unified Inset Grouped List Layout Primitives ─────────────────────────────────────────────

fn toggle_row_h(tokens: &DesignTokens) -> f32 {
    (tokens.metrics.row_height + 6.0).clamp(48.0, 58.0)
}

fn slider_row_h(tokens: &DesignTokens) -> f32 {
    (68.0 * tokens.density_scale).clamp(62.0, 76.0)
}

fn info_row_h(tokens: &DesignTokens) -> f32 {
    (tokens.metrics.row_height + 6.0).clamp(48.0, 62.0)
}

fn seg_inset_row_h(tokens: &DesignTokens) -> f32 {
    (tokens.metrics.button_height + 20.0).clamp(48.0, 56.0)
}

fn labeled_seg_row_h(tokens: &DesignTokens) -> f32 {
    (tokens.metrics.button_height + 34.0).clamp(62.0, 72.0)
}

fn module_row_h(tokens: &DesignTokens) -> f32 {
    (40.0 * tokens.density_scale).clamp(36.0, 46.0)
}

fn footprint_row_h(tokens: &DesignTokens) -> f32 {
    (66.0 * tokens.density_scale).clamp(60.0, 74.0)
}

fn backup_row_h(tokens: &DesignTokens) -> f32 {
    (54.0 * tokens.density_scale).clamp(48.0, 62.0)
}

struct InsetGroup {
    row_index: usize,
    pad: f32,
    group_rect: D2D_RECT_F,
}

impl InsetGroup {
    fn begin(p: &PageCtx, y: f32, total_h: f32) -> Self {
        let group_rect = D2D_RECT_F {
            left: p.cx0,
            top: y,
            right: p.cx1,
            bottom: y + total_h,
        };
        if total_h > 1.0 && p.is_visible(group_rect) {
            draw_inset_group(&p.st.surface, group_rect, p.tokens, 1.0);
        }
        Self {
            row_index: 0,
            pad: p.tokens.metrics.card_padding,
            group_rect,
        }
    }

    fn divider_if_needed(&mut self, p: &PageCtx, row_top: f32) {
        if self.row_index > 0 && row_top >= CONTENT_TOP - 4.0 && row_top <= p.view_bottom + 24.0 {
            draw_inset_row_divider(
                &p.st.surface,
                self.group_rect.left + self.pad,
                self.group_rect.right - self.pad,
                row_top,
                p.tokens,
                1.0,
            );
        }
        self.row_index += 1;
    }

    fn draw_row_highlight(
        &self,
        p: &PageCtx,
        row: D2D_RECT_F,
        hovered: bool,
        jumped: bool,
        accent_tint: bool,
    ) {
        let inset = D2D_RECT_F {
            left: row.left + 3.0,
            top: row.top + 2.0,
            right: row.right - 3.0,
            bottom: row.bottom - 2.0,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: inset,
            radiusX: p.tokens.radii.control,
            radiusY: p.tokens.radii.control,
        };
        if jumped || accent_tint {
            let fill = if jumped {
                color_with_alpha(p.tokens.accent_soft, 0.85)
            } else {
                p.tokens.accent_soft
            };
            if let Ok(ab) = p.st.surface.get_or_create_brush(fill) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(&rr, &ab);
                }
            }
            if jumped {
                if let Ok(bd) =
                    p.st.surface
                        .get_or_create_brush(color_with_alpha(p.tokens.accent, 0.72))
                {
                    unsafe {
                        p.st.surface
                            .d2d_ctx
                            .DrawRoundedRectangle(&rr, &bd, 1.1, None);
                    }
                }
            }
        } else if hovered {
            if let Ok(hb) = p.st.surface.get_or_create_brush(p.tokens.surface_hover) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(&rr, &hb);
                }
            }
        }
    }

    fn end(self, p: &PageCtx, y: &mut f32) {
        debug_assert!(
            (*y - self.group_rect.bottom).abs() < 1.0,
            "InsetGroup height mismatch: y={}, bottom={}",
            *y,
            self.group_rect.bottom
        );
        *y += p.tokens.space.md + 4.0;
    }
}

fn section_heading(p: &mut PageCtx, y: &mut f32, title: &str) {
    let rect = D2D_RECT_F {
        left: p.cx0 + 4.0,
        top: *y + 6.0,
        right: p.cx1 - 4.0,
        bottom: *y + 24.0,
    };
    if p.is_visible(rect) {
        draw_section_header(&p.st.surface, rect, title, p.tokens, 1.0, p.rtl);
    }
    *y += 29.0;
}

fn group_info_row(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: Option<&str>,
    title: &str,
    subtitle: &str,
    highlight_accent: bool,
    mono_sub: bool,
) {
    let h = info_row_h(p.tokens);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + h,
    };
    let jumped = setting_id
        .map(|id| p.note_setting_y(id, *y))
        .unwrap_or(false);
    grp.divider_if_needed(p, *y);
    if p.is_visible(row) {
        grp.draw_row_highlight(p, row, false, jumped, highlight_accent);
        let pad = p.tokens.metrics.card_padding;
        let text_r = D2D_RECT_F {
            left: p.cx0 + pad,
            top: *y + 6.0,
            right: p.cx1 - pad,
            bottom: *y + h - 6.0,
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
        let sub_r = D2D_RECT_F {
            top: mid_y,
            ..text_r
        };
        if mono_sub {
            draw_mono_line(
                p.st,
                subtitle,
                p.tokens.typography.caption,
                FontWeight::Regular,
                TextAlign::Leading,
                p.rtl,
                sub_r,
                p.tokens.text_secondary,
            );
        } else {
            draw_text_line(
                p.st,
                subtitle,
                p.tokens.typography.secondary,
                FontWeight::Regular,
                TextAlign::Leading,
                p.rtl,
                sub_r,
                p.tokens.text_secondary,
            );
        }
    }
    *y += h;
}

fn group_toggle_row_badge(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &'static str,
    title: &str,
    desc: &str,
    on: bool,
    badge_label: &str,
    badge_tone: StatusTone,
    action: ControlAction,
    ctrls: &mut Vec<HitControl>,
) {
    let h = toggle_row_h(p.tokens);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + h,
    };
    let jumped = p.note_setting_y(setting_id, *y);
    let toggle_progress = p.st.sync_toggle_spring(setting_id, on);
    let badge_w = measure_badge_w(p, badge_label);
    grp.divider_if_needed(p, *y);
    if p.is_visible(row) {
        let hovered = p.is_hovered(row);
        let focused = p.is_ctrl_focused(ctrls.len());
        grp.draw_row_highlight(p, row, hovered, jumped, false);
        let slot = draw_settings_row(
            &p.st.surface,
            row,
            title,
            Some(desc),
            44.0 + badge_w + 10.0,
            ControlState {
                hovered: false,
                focused,
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        let badge_h = 16.0;
        let badge_y = (row.top + row.bottom - badge_h) * 0.5;
        let (toggle_slot, badge_r) = if p.rtl {
            (
                D2D_RECT_F {
                    right: slot.left + 44.0,
                    ..slot
                },
                D2D_RECT_F {
                    left: slot.right - badge_w,
                    top: badge_y,
                    right: slot.right,
                    bottom: badge_y + badge_h,
                },
            )
        } else {
            (
                D2D_RECT_F {
                    left: slot.right - 44.0,
                    ..slot
                },
                D2D_RECT_F {
                    left: slot.left,
                    top: badge_y,
                    right: slot.left + badge_w,
                    bottom: badge_y + badge_h,
                },
            )
        };
        draw_mini_badge(
            &p.st.surface,
            badge_r,
            badge_label,
            badge_tone,
            p.tokens,
            1.0,
            p.rtl,
        );
        draw_toggle(
            &p.st.surface,
            toggle_slot,
            toggle_progress,
            ControlState {
                hovered,
                pressed: p.is_pressed(row),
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
    *y += h;
}

fn group_toggle_row_new(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &'static str,
    title: &str,
    desc: &str,
    on: bool,
    action: ControlAction,
    ctrls: &mut Vec<HitControl>,
) {
    group_toggle_row_badge(
        grp,
        p,
        y,
        setting_id,
        title,
        desc,
        on,
        p.lang.t("common.new"),
        StatusTone::Accent,
        action,
        ctrls,
    );
}

fn group_toggle_row(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &'static str,
    title: &str,
    desc: &str,
    on: bool,
    action: ControlAction,
    ctrls: &mut Vec<HitControl>,
) {
    let h = toggle_row_h(p.tokens);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + h,
    };
    let jumped = p.note_setting_y(setting_id, *y);
    let toggle_progress = p.st.sync_toggle_spring(setting_id, on);
    grp.divider_if_needed(p, *y);
    if p.is_visible(row) {
        let hovered = p.is_hovered(row);
        let focused = p.is_ctrl_focused(ctrls.len());
        grp.draw_row_highlight(p, row, hovered, jumped, false);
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
            toggle_progress,
            ControlState {
                hovered,
                pressed: p.is_pressed(row),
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
    *y += h;
}

fn group_slider_row(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &'static str,
    title: &str,
    desc: &str,
    kind: SliderKind,
    cfg: &AppConfig,
    bat: &BatteryDetails,
    sliders: &mut Vec<SliderTrack>,
) {
    group_slider_row_ex(
        grp, p, y, setting_id, title, desc, kind, cfg, bat, sliders, true,
    );
}

#[allow(clippy::too_many_arguments)]
fn group_slider_row_ex(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &'static str,
    title: &str,
    desc: &str,
    kind: SliderKind,
    cfg: &AppConfig,
    bat: &BatteryDetails,
    sliders: &mut Vec<SliderTrack>,
    enabled: bool,
) {
    let h = slider_row_h(p.tokens);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + h,
    };
    let jumped = p.note_setting_y(setting_id, *y);
    grp.divider_if_needed(p, *y);
    if p.is_visible(row) {
        let focused = enabled && p.is_slider_focused(sliders.len());
        let hovered = enabled && p.is_hovered(row);
        let is_dragging = enabled
            && p.st
                .dragging_slider
                .map(|(dk, _, _)| dk == kind)
                .unwrap_or(false);
        grp.draw_row_highlight(p, row, hovered || is_dragging, jumped, false);

        let pad = p.tokens.metrics.card_padding;
        let val_str = kind.format_value(cfg, bat, p.lang);
        let val_w = 88.0_f32;
        let top_line_top = *y + 7.0;
        let top_line_bot = *y + 25.0;
        let (title_r, val_r) = if p.rtl {
            (
                D2D_RECT_F {
                    left: p.cx0 + pad + val_w + 8.0,
                    top: top_line_top,
                    right: p.cx1 - pad,
                    bottom: top_line_bot,
                },
                D2D_RECT_F {
                    left: p.cx0 + pad,
                    top: top_line_top,
                    right: p.cx0 + pad + val_w,
                    bottom: top_line_bot,
                },
            )
        } else {
            (
                D2D_RECT_F {
                    left: p.cx0 + pad,
                    top: top_line_top,
                    right: p.cx1 - pad - val_w - 8.0,
                    bottom: top_line_bot,
                },
                D2D_RECT_F {
                    left: p.cx1 - pad - val_w,
                    top: top_line_top,
                    right: p.cx1 - pad,
                    bottom: top_line_bot,
                },
            )
        };

        let title_col = if enabled {
            p.tokens.text
        } else {
            p.tokens.disabled_text
        };
        draw_text_line(
            p.st,
            title,
            p.tokens.typography.body,
            FontWeight::Medium,
            TextAlign::Leading,
            p.rtl,
            title_r,
            title_col,
        );
        // Tabular figures (tnum) in top-right (or top-left in RTL) aligned cleanly with the title
        p.st.surface.draw_tabular_line(
            &val_str,
            p.tokens.typography.numeric,
            FontWeight::SemiBold,
            TextAlign::Trailing,
            p.rtl,
            val_r,
            if !enabled {
                p.tokens.disabled_text
            } else if is_dragging {
                p.tokens.accent
            } else {
                p.tokens.text
            },
        );
        draw_text_line(
            p.st,
            desc,
            p.tokens.typography.secondary,
            FontWeight::Regular,
            TextAlign::Leading,
            p.rtl,
            D2D_RECT_F {
                left: p.cx0 + pad,
                top: *y + 24.0,
                right: p.cx1 - pad,
                bottom: *y + 40.0,
            },
            if enabled {
                p.tokens.text_secondary
            } else {
                p.tokens.disabled_text
            },
        );

        let (min, max) = kind.range();
        let cur = kind.read(cfg, bat);
        let frac = ((cur - min) / (max - min).max(0.001)).clamp(0.0, 1.0);
        // Full-width clean slider track with glass pill thumb (value already displayed top-right)
        let slider_rect = D2D_RECT_F {
            left: p.cx0 + pad,
            top: *y + h - 25.0,
            right: p.cx1 - pad,
            bottom: *y + h - 4.0,
        };
        let (track_left, track_right) = draw_slider(
            &p.st.surface,
            slider_rect,
            frac,
            None,
            ControlState {
                hovered: enabled && (p.is_hovered(slider_rect) || is_dragging),
                pressed: is_dragging,
                focused: false,
                disabled: !enabled,
            },
            p.tokens,
            if enabled { 1.0 } else { 0.55 },
            p.rtl,
        );

        if focused {
            let focus_r = D2D_RECT_F {
                left: row.left + 3.0,
                top: row.top + 2.0,
                right: row.right - 3.0,
                bottom: row.bottom - 2.0,
            };
            draw_focus_ring(
                &p.st.surface,
                focus_r,
                p.tokens.radii.control,
                p.tokens,
                1.0,
            );
        }

        if enabled && row.bottom > CONTENT_TOP && row.top < p.view_bottom {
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
    *y += h;
}

fn draw_segmented_in_rect(
    p: &mut PageCtx,
    r: D2D_RECT_F,
    spring_id: Option<&'static str>,
    items: &[(&str, bool, ControlAction)],
    ctrls: &mut Vec<HitControl>,
) {
    if items.is_empty() || !p.is_visible(r) {
        return;
    }
    let labels: Vec<&str> = items.iter().map(|(l, _, _)| *l).collect();
    let selected_idx = items.iter().position(|(_, a, _)| *a).unwrap_or(usize::MAX);
    let pill_pos = if selected_idx < items.len() {
        spring_id.map(|id| p.st.sync_seg_spring(id, selected_idx))
    } else {
        None
    };
    let n = items.len() as f32;
    let seg_w = ((r.right - r.left) - 6.0) / n.max(1.0);
    let hovered_idx = p.st.hover_pos.and_then(|(hx, hy)| {
        if hy >= r.top
            && hy <= r.bottom
            && hx >= r.left + 3.0
            && hx <= r.right - 3.0
            && hy >= CONTENT_TOP
            && hy <= p.view_bottom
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
    let seg_rects = draw_segmented_control_animated(
        &p.st.surface,
        r,
        &labels,
        selected_idx,
        pill_pos,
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

fn group_segmented_row(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: Option<&'static str>,
    title: Option<&str>,
    items: &[(&str, bool, ControlAction)],
    ctrls: &mut Vec<HitControl>,
) {
    let h = if title.is_some() {
        labeled_seg_row_h(p.tokens)
    } else {
        seg_inset_row_h(p.tokens)
    };
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + h,
    };
    let jumped = setting_id
        .map(|id| p.note_setting_y(id, *y))
        .unwrap_or(false);
    grp.divider_if_needed(p, *y);
    if p.is_visible(row) {
        if jumped {
            grp.draw_row_highlight(p, row, false, true, false);
        }
        let pad = p.tokens.metrics.card_padding;
        let seg_h = (p.tokens.metrics.button_height + 2.0).clamp(32.0, 38.0);
        let seg_top = if let Some(lbl) = title {
            draw_text_line(
                p.st,
                lbl,
                p.tokens.typography.secondary,
                FontWeight::Medium,
                TextAlign::Leading,
                p.rtl,
                D2D_RECT_F {
                    left: p.cx0 + pad,
                    top: *y + 6.0,
                    right: p.cx1 - pad,
                    bottom: *y + 23.0,
                },
                p.tokens.text_secondary,
            );
            *y + h - seg_h - 7.0
        } else {
            *y + (h - seg_h) * 0.5
        };
        let seg_r = D2D_RECT_F {
            left: p.cx0 + pad,
            top: seg_top,
            right: p.cx1 - pad,
            bottom: seg_top + seg_h,
        };
        draw_segmented_in_rect(p, seg_r, setting_id, items, ctrls);
    }
    *y += h;
}

fn standalone_segmented_row(
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: Option<&'static str>,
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
    draw_segmented_in_rect(p, r, setting_id, items, ctrls);
    *y += h + p.tokens.space.sm;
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
    let h = p.tokens.metrics.button_height.max(33.0);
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
                    pressed: p.is_pressed(r),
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
    *y += h + p.tokens.space.sm + 2.0;
}

// ── Main Dispatch ────────────────────────────────────────────────────────────────────────────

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
            content_h: (y - start_y + 12.0).max(0.0),
            visible_h: (view_bottom - CONTENT_TOP).max(1.0),
            scroll_target_y: p.scroll_target_y,
            preview_zone_rects: empty_preview_zones(),
            preview_chip_rects: Vec::new(),
        };
    }

    let mut preview_zone_rects = empty_preview_zones();
    let mut preview_chip_rects = Vec::new();

    match st.tab {
        SettingsTab::General => render_general(&mut p, controls, &mut y),
        SettingsTab::Dock => render_dock(&mut p, controls, sliders, &mut y),
        SettingsTab::Previews => render_previews(&mut p, controls, sliders, &mut y),
        SettingsTab::TopBar => render_topbar(
            &mut p,
            controls,
            sliders,
            module_row_rects,
            &mut preview_zone_rects,
            &mut preview_chip_rects,
            &mut y,
        ),
        SettingsTab::Spaces => render_spaces(&mut p, controls, &mut y),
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
        content_h: (y - start_y + 12.0).max(0.0),
        visible_h: (view_bottom - CONTENT_TOP).max(1.0),
        scroll_target_y: p.scroll_target_y,
        preview_zone_rects,
        preview_chip_rects,
    }
}

// ── Search Results (Single Inset Grouped List) ───────────────────────────────────────────────

fn render_search_results(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let matches = p.st.cached_search_matches(p.lang);
    section_heading(p, y, p.lang.t("settings.search_results"));

    if matches.is_empty() {
        let empty_r = D2D_RECT_F {
            left: p.cx0,
            top: *y + 4.0,
            right: p.cx1,
            bottom: *y + 144.0,
        };
        if p.is_visible(empty_r) {
            draw_inset_group(&p.st.surface, empty_r, p.tokens, 1.0);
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
        *y += 152.0;
        return;
    }

    let selected_idx =
        p.st.search_selected_idx
            .min(matches.len().saturating_sub(1));
    let row_h = (p.tokens.metrics.row_height + 6.0).clamp(48.0, 62.0);
    let pad = p.tokens.metrics.card_padding;
    let total_h = row_h * matches.len() as f32;
    let mut grp = InsetGroup::begin(p, *y, total_h);

    for (idx, m) in matches.iter().enumerate() {
        let row = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + row_h,
        };
        grp.divider_if_needed(p, *y);
        if p.is_visible(row) {
            let hovered = p.is_hovered(row);
            let is_sel = idx == selected_idx;
            let focused = p.is_ctrl_focused(controls.len());
            grp.draw_row_highlight(p, row, hovered, is_sel, false);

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

            if focused {
                draw_focus_ring(
                    &p.st.surface,
                    D2D_RECT_F {
                        left: row.left + 3.0,
                        top: row.top + 2.0,
                        right: row.right - 3.0,
                        bottom: row.bottom - 2.0,
                    },
                    p.tokens.radii.control,
                    p.tokens,
                    1.0,
                );
            }

            if row.bottom > CONTENT_TOP && row.top < p.view_bottom {
                controls.push(HitControl {
                    rect: clip_ctrl_rect(row, p.view_bottom),
                    action: ControlAction::JumpToSetting(m.entry.tab, m.entry.id),
                    focusable: true,
                });
            }
        }
        *y += row_h;
    }
    grp.end(p, y);
}

// ── 1. General ───────────────────────────────────────────────────────────────────────────────

fn render_general(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let paths_info = paths::current_paths();
    let mode_desc = format!(
        "{}: {}  •  {}",
        p.lang.t("set.storage_mode"),
        paths_info.mode_label(),
        paths_info.data_dir.display()
    );
    section_heading(p, y, p.lang.t("set.sec_environment"));

    let lang_row_h = toggle_row_h(p.tokens);
    let env_h = info_row_h(p.tokens)
        + if paths_info.portable_dir_readonly {
            info_row_h(p.tokens)
        } else {
            0.0
        }
        + lang_row_h;
    let mut env_grp = InsetGroup::begin(p, *y, env_h);
    group_info_row(
        &mut env_grp,
        p,
        y,
        Some("general.portable"),
        &format!("{APP_NAME} v{APP_VERSION}"),
        &mode_desc,
        true,
        false,
    );
    if paths_info.portable_dir_readonly {
        group_info_row(
            &mut env_grp,
            p,
            y,
            None,
            p.lang.t("set.portable_ro_title"),
            p.lang.t("set.portable_ro_desc"),
            false,
            false,
        );
    }

    // Interface Language dropdown row (dedicated description, no longer duplicating tab desc!)
    let active_lang_label = if p.st.config.general.language.eq_ignore_ascii_case("auto") {
        format!("{} ({})", p.lang.t("common.auto_os"), p.lang.native_name())
    } else {
        p.lang.native_name().to_string()
    };
    let lang_row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + lang_row_h,
    };
    let jumped_lang = p.note_setting_y("general.language", *y);
    env_grp.divider_if_needed(p, *y);
    if p.is_visible(lang_row) {
        let hovered = p.is_hovered(lang_row);
        env_grp.draw_row_highlight(p, lang_row, hovered, jumped_lang, false);
        let slot = draw_settings_row(
            &p.st.surface,
            lang_row,
            p.lang.t("common.language"),
            Some(p.lang.t("set.language_desc")),
            230.0,
            ControlState::normal(),
            p.tokens,
            1.0,
            p.rtl,
        );
        let dd_r = D2D_RECT_F {
            left: slot.left,
            top: lang_row.top + (lang_row_h - p.tokens.metrics.input_height) * 0.5,
            right: slot.right,
            bottom: lang_row.top + (lang_row_h + p.tokens.metrics.input_height) * 0.5,
        };
        draw_dropdown(
            &p.st.surface,
            dd_r,
            &active_lang_label,
            p.st.lang_dropdown_open,
            ControlState {
                hovered,
                pressed: p.is_pressed(lang_row),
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
    *y += lang_row_h;
    env_grp.end(p, y);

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
            standalone_segmented_row(p, y, None, &row_items, controls);
        }
        *y += 4.0;
    }

    // Reusable What's New card (reads CURRENT_HIGHLIGHTS so future updates auto-populate)
    render_whats_new_card(p, controls, y);

    section_heading(p, y, p.lang.t("set.sec_startup_shell"));
    let th = toggle_row_h(p.tokens);
    let mut start_grp = InsetGroup::begin(p, *y, th * 6.0);
    group_toggle_row(
        &mut start_grp,
        p,
        y,
        "general.autostart",
        p.lang.t("common.autostart"),
        p.lang.t("set.autostart_desc"),
        p.st.autostart_enabled,
        ControlAction::ToggleAutostart,
        controls,
    );
    group_toggle_row(
        &mut start_grp,
        p,
        y,
        "general.desktop_context_menu",
        p.lang.t("set.desktop_ctx_title"),
        p.lang.t("set.desktop_ctx_desc"),
        p.st.desktop_context_menu_enabled,
        ControlAction::ToggleDesktopContextMenu,
        controls,
    );
    group_toggle_row(
        &mut start_grp,
        p,
        y,
        "general.watchdog",
        p.lang.t("set.watchdog_title"),
        p.lang.t("set.watchdog_desc"),
        p.st.config.general.enable_watchdog,
        ControlAction::ToggleWatchdog,
        controls,
    );
    group_toggle_row(
        &mut start_grp,
        p,
        y,
        "general.spotlight",
        p.lang.t("set.spotlight_title"),
        p.lang.t("set.spotlight_desc"),
        p.st.config.general.spotlight_enabled,
        ControlAction::ToggleSpotlight,
        controls,
    );
    group_toggle_row(
        &mut start_grp,
        p,
        y,
        "general.launchpad",
        p.lang.t("set.launchpad_title"),
        p.lang.t("set.launchpad_desc"),
        p.st.config.general.launchpad_enabled,
        ControlAction::ToggleLaunchpad,
        controls,
    );
    group_toggle_row(
        &mut start_grp,
        p,
        y,
        "general.confirm_destructive",
        p.lang.t("set.confirm_destructive"),
        p.lang.t("set.confirm_destructive_desc"),
        p.st.config.general.confirm_destructive_actions,
        ControlAction::ToggleConfirmDestructive,
        controls,
    );
    start_grp.end(p, y);

    section_heading(p, y, p.lang.t("set.widgets_section"));
    let mut w_grp = InsetGroup::begin(p, *y, th * 3.0);
    group_toggle_row(
        &mut w_grp,
        p,
        y,
        "general.widgets_enabled",
        p.lang.t("set.widgets_enable"),
        p.lang.t("set.widgets_enable_desc"),
        p.st.config.widgets.enabled,
        ControlAction::ToggleWidgetsEnabled,
        controls,
    );
    group_toggle_row(
        &mut w_grp,
        p,
        y,
        "general.widgets_locked",
        p.lang.t("widgets.lock_positions"),
        p.lang.t("set.widgets_lock_desc"),
        p.st.config.widgets.locked,
        ControlAction::ToggleWidgetsLocked,
        controls,
    );
    group_toggle_row(
        &mut w_grp,
        p,
        y,
        "general.widgets_hide_fs",
        p.lang.t("widgets.hide_fullscreen"),
        p.lang.t("set.widgets_hide_fs_desc"),
        p.st.config.widgets.hide_in_fullscreen,
        ControlAction::ToggleWidgetsHideFullscreen,
        controls,
    );
    w_grp.end(p, y);

    button_row(
        p,
        y,
        &[(
            p.lang.t("widgets.gallery_title"),
            ControlAction::OpenWidgetGallery,
            ButtonVariant::Primary,
        )],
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
                p.lang.t("setup.rerun"),
                ControlAction::RunFirstRunSetup,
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

// ── 2. Dock ──────────────────────────────────────────────────────────────────────────────────

fn render_dock(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let sh = slider_row_h(p.tokens);
    let th = toggle_row_h(p.tokens);

    // Master Enable Dock toggle hoisted right to the top for instant discovery
    let mut g0 = InsetGroup::begin(p, *y, th);
    group_toggle_row(
        &mut g0,
        p,
        y,
        "dock.enable",
        p.lang.t("dock_cfg.enable"),
        p.lang.t("dock_cfg.enable_desc"),
        cfg.dock.enabled,
        ControlAction::ToggleDockEnabled,
        controls,
    );
    g0.end(p, y);

    if !cfg.dock.enabled {
        render_windows_taskbar_section(p, controls, y);
    }

    section_heading(p, y, p.lang.t("set.sec_sizing"));
    let mut g1 = InsetGroup::begin(p, *y, sh * 4.0);
    group_slider_row(
        &mut g1,
        p,
        y,
        "dock.icon_size",
        p.lang.t("dock_cfg.icon_size"),
        p.lang.t("dock_cfg.icon_size_desc"),
        SliderKind::DockIconSize,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut g1,
        p,
        y,
        "dock.max_icon_size",
        p.lang.t("dock_cfg.magnification"),
        p.lang.t("dock_cfg.magnification_desc"),
        SliderKind::DockMaxIconSize,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut g1,
        p,
        y,
        "dock.mag_range",
        p.lang.t("dock_cfg.mag_radius"),
        p.lang.t("dock_cfg.mag_radius_desc"),
        SliderKind::DockMagnifyRange,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut g1,
        p,
        y,
        "dock.spacing",
        p.lang.t("dock_cfg.spacing"),
        p.lang.t("dock_cfg.spacing_desc"),
        SliderKind::DockIconSpacing,
        cfg,
        bat,
        sliders,
    );
    g1.end(p, y);

    section_heading(p, y, p.lang.t("set.sec_motion"));
    let mut g2 = InsetGroup::begin(p, *y, sh * 3.0);
    group_slider_row(
        &mut g2,
        p,
        y,
        "dock.slide_speed",
        p.lang.t("dock_cfg.slide_speed"),
        p.lang.t("dock_cfg.slide_speed_desc"),
        SliderKind::DockSlideSpeed,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "dock.auto_hide_delay",
        p.lang.t("dock_cfg.hide_delay"),
        p.lang.t("dock_cfg.hide_delay_desc"),
        SliderKind::DockAutoHideDelay,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "dock.reveal_delay",
        p.lang.t("dock_cfg.reveal_delay"),
        p.lang.t("dock_cfg.reveal_delay_desc"),
        SliderKind::DockRevealDelay,
        cfg,
        bat,
        sliders,
    );
    g2.end(p, y);

    section_heading(p, y, p.lang.t("set.sec_behavior"));
    let mut g3 = InsetGroup::begin(p, *y, th * 10.0);
    group_toggle_row(
        &mut g3,
        p,
        y,
        "dock.auto_hide",
        p.lang.t("dock_cfg.auto_hide"),
        p.lang.t("dock_cfg.auto_hide_desc"),
        cfg.dock.auto_hide,
        ControlAction::ToggleAutoHide,
        controls,
    );
    group_toggle_row(
        &mut g3,
        p,
        y,
        "dock.auto_hide_max",
        p.lang.t("dock_cfg.hide_maximized"),
        p.lang.t("dock_cfg.hide_maximized_desc"),
        cfg.dock.auto_hide_maximized,
        ControlAction::ToggleAutoHideMax,
        controls,
    );
    group_toggle_row(
        &mut g3,
        p,
        y,
        "dock.always_desktop",
        p.lang.t("dock_cfg.show_desktop"),
        p.lang.t("dock_cfg.show_desktop_desc"),
        cfg.dock.always_show_on_desktop,
        ControlAction::ToggleAlwaysOnDesktop,
        controls,
    );
    group_toggle_row(
        &mut g3,
        p,
        y,
        "dock.reserve_work_area",
        p.lang.t("dock_cfg.reserve_work_area"),
        p.lang.t("dock_cfg.reserve_work_area_desc"),
        cfg.dock.reserve_work_area,
        ControlAction::ToggleDockReserveWorkArea,
        controls,
    );
    group_toggle_row(
        &mut g3,
        p,
        y,
        "dock.hide_taskbar",
        p.lang.t("dock.hide_taskbar"),
        p.lang.t("dock_cfg.hide_win_taskbar_desc"),
        cfg.dock.hide_windows_taskbar,
        ControlAction::ToggleHideTaskbar,
        controls,
    );
    group_toggle_row(
        &mut g3,
        p,
        y,
        "dock.auto_hide_fs",
        p.lang.t("dock_cfg.hide_fullscreen"),
        p.lang.t("dock_cfg.hide_fullscreen_desc"),
        cfg.dock.auto_hide_fullscreen,
        ControlAction::ToggleAutoHideFs,
        controls,
    );
    group_toggle_row(
        &mut g3,
        p,
        y,
        "dock.start_btn",
        p.lang.t("dock_cfg.start_btn"),
        p.lang.t("dock_cfg.start_btn_desc"),
        cfg.dock.show_start_button,
        ControlAction::ToggleStartBtn,
        controls,
    );
    group_toggle_row(
        &mut g3,
        p,
        y,
        "dock.launchpad_btn",
        p.lang.t("dock_cfg.launchpad_btn"),
        p.lang.t("dock_cfg.launchpad_btn_desc"),
        cfg.dock.show_launchpad_button,
        ControlAction::ToggleLaunchpadBtn,
        controls,
    );
    group_toggle_row(
        &mut g3,
        p,
        y,
        "dock.search_btn",
        p.lang.t("dock_cfg.search_btn"),
        p.lang.t("dock_cfg.search_btn_desc"),
        cfg.dock.show_search_button,
        ControlAction::ToggleDockSearchButton,
        controls,
    );
    group_toggle_row(
        &mut g3,
        p,
        y,
        "dock.cal_minimized",
        p.lang.t("dock_cfg.cal_minimized"),
        p.lang.t("dock_cfg.cal_minimized_desc"),
        cfg.dock.show_minimized_windows,
        ControlAction::ToggleCalendarAndMin,
        controls,
    );
    g3.end(p, y);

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
    let mut g4 = InsetGroup::begin(p, *y, seg_inset_row_h(p.tokens));
    group_segmented_row(
        &mut g4,
        p,
        y,
        Some("dock.monitor"),
        None,
        &dock_mon_opts,
        controls,
    );
    g4.end(p, y);

    if cfg.dock.enabled {
        render_windows_taskbar_section(p, controls, y);
    }
}

fn render_windows_taskbar_section(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let wt = p.st.win_taskbar;
    let caps = glass_win_shell::WindowsTaskbarCapabilities::for_build(wt.os_build);
    let th = toggle_row_h(p.tokens);
    let lsh = labeled_seg_row_h(p.tokens);
    let show_hidden_note = p.st.config.dock.enabled && p.st.config.dock.hide_windows_taskbar;
    let total_h = (if show_hidden_note {
        info_row_h(p.tokens)
    } else {
        0.0
    }) + th * 3.0 // auto-hide, task view, badges
        + lsh // search mode
        + if caps.supports_alignment { lsh } else { 0.0 }
        + if caps.supports_widgets { th } else { 0.0 }
        + if caps.supports_small_icons { th } else { 0.0 };

    section_heading(p, y, p.lang.t("win_tb.section"));
    let mut grp = InsetGroup::begin(p, *y, total_h);
    if show_hidden_note {
        group_info_row(
            &mut grp,
            p,
            y,
            None,
            p.lang.t("win_tb.section"),
            p.lang.t("win_tb.hidden_note"),
            false,
            false,
        );
    }
    group_toggle_row(
        &mut grp,
        p,
        y,
        "win_tb.auto_hide",
        p.lang.t("win_tb.auto_hide"),
        p.lang.t("win_tb.auto_hide_desc"),
        wt.auto_hide,
        ControlAction::ToggleWinTaskbarAutoHide,
        controls,
    );
    if caps.supports_alignment {
        group_segmented_row(
            &mut grp,
            p,
            y,
            Some("win_tb.alignment"),
            Some(p.lang.t("win_tb.alignment")),
            &[
                (
                    p.lang.t("win_tb.align_left"),
                    !wt.alignment_center,
                    ControlAction::SetWinTaskbarAlignment(false),
                ),
                (
                    p.lang.t("win_tb.align_center"),
                    wt.alignment_center,
                    ControlAction::SetWinTaskbarAlignment(true),
                ),
            ],
            controls,
        );
    }
    group_segmented_row(
        &mut grp,
        p,
        y,
        Some("win_tb.search"),
        Some(p.lang.t("win_tb.search")),
        &[
            (
                p.lang.t("win_tb.search_hide"),
                wt.search_mode == 0,
                ControlAction::SetWinTaskbarSearchMode(0),
            ),
            (
                p.lang.t("win_tb.search_icon"),
                wt.search_mode == 1,
                ControlAction::SetWinTaskbarSearchMode(1),
            ),
            (
                p.lang.t("win_tb.search_box"),
                wt.search_mode >= 2,
                ControlAction::SetWinTaskbarSearchMode(2),
            ),
        ],
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "win_tb.task_view",
        p.lang.t("win_tb.task_view"),
        p.lang.t("win_tb.task_view_desc"),
        wt.show_task_view,
        ControlAction::ToggleWinTaskbarTaskView,
        controls,
    );
    if caps.supports_widgets {
        group_toggle_row(
            &mut grp,
            p,
            y,
            "win_tb.widgets",
            p.lang.t("win_tb.widgets"),
            p.lang.t("win_tb.widgets_desc"),
            wt.show_widgets,
            ControlAction::ToggleWinTaskbarWidgets,
            controls,
        );
    }
    if caps.supports_small_icons {
        group_toggle_row(
            &mut grp,
            p,
            y,
            "win_tb.small_icons",
            p.lang.t("win_tb.small_icons"),
            p.lang.t("win_tb.small_icons_desc"),
            wt.small_icons,
            ControlAction::ToggleWinTaskbarSmallIcons,
            controls,
        );
    }
    group_toggle_row(
        &mut grp,
        p,
        y,
        "win_tb.badges",
        p.lang.t("win_tb.badges"),
        p.lang.t("win_tb.badges_desc"),
        wt.show_badges,
        ControlAction::ToggleWinTaskbarBadges,
        controls,
    );
    grp.end(p, y);

    button_row(
        p,
        y,
        &[(
            p.lang.t("win_tb.open_native"),
            ControlAction::OpenWindowsTaskbarSettings,
            ButtonVariant::Secondary,
        )],
        controls,
    );
}

// ── 3. Previews ──────────────────────────────────────────────────────────────────────────────

fn render_previews(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let th = toggle_row_h(p.tokens);
    let sh = slider_row_h(p.tokens);

    section_heading(p, y, p.lang.t("set.sec_preview_behavior"));
    let mut g1 = InsetGroup::begin(p, *y, th * 3.0);
    group_toggle_row(
        &mut g1,
        p,
        y,
        "prev.enabled",
        p.lang.t("prev.dwm_title"),
        p.lang.t("prev.dwm_desc"),
        cfg.dock.show_window_previews,
        ControlAction::TogglePreviews,
        controls,
    );
    group_toggle_row(
        &mut g1,
        p,
        y,
        "prev.compact",
        p.lang.t("prev.compact"),
        p.lang.t("prev.compact_desc"),
        cfg.dock.preview_compact_mode,
        ControlAction::TogglePreviewCompact,
        controls,
    );
    group_toggle_row(
        &mut g1,
        p,
        y,
        "prev.media",
        p.lang.t("prev.media_controls"),
        p.lang.t("prev.media_controls_desc"),
        cfg.dock.preview_media_controls,
        ControlAction::TogglePreviewMedia,
        controls,
    );
    g1.end(p, y);

    section_heading(p, y, p.lang.t("set.sec_preview_layout"));
    let mut g2 = InsetGroup::begin(p, *y, sh * 4.0);
    group_slider_row(
        &mut g2,
        p,
        y,
        "prev.hover_delay",
        p.lang.t("prev.hover_delay"),
        p.lang.t("prev.hover_delay_desc"),
        SliderKind::PreviewShowDelay,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "prev.card_width",
        p.lang.t("prev.card_width"),
        p.lang.t("prev.card_width_desc"),
        SliderKind::PreviewCardSize,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "prev.max_cards",
        p.lang.t("prev.max_cards"),
        p.lang.t("prev.max_cards_desc"),
        SliderKind::PreviewMaxVisible,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "prev.hide_delay",
        p.lang.t("prev.hide_delay"),
        p.lang.t("prev.hide_delay_desc"),
        SliderKind::PreviewHideDelay,
        cfg,
        bat,
        sliders,
    );
    g2.end(p, y);
}

// ── 4. Top Bar & Modules ─────────────────────────────────────────────────────────────────────

fn module_preview_tag(id: TopBarModuleId) -> &'static str {
    match id {
        TopBarModuleId::Logo => "◆",
        TopBarModuleId::ActiveApp => "App",
        TopBarModuleId::MediaPlayer => "▶ Media",
        TopBarModuleId::AudioEqualizer => "EQ",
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
        TopBarModuleId::Weather => "21°",
        TopBarModuleId::ControlCenter => "CC",
        TopBarModuleId::Clock => "12:00",
    }
}

fn preview_chip_width(id: TopBarModuleId) -> f32 {
    match id {
        TopBarModuleId::Logo => 24.0,
        TopBarModuleId::ActiveApp => 36.0,
        TopBarModuleId::MediaPlayer => 48.0,
        TopBarModuleId::AudioEqualizer => 28.0,
        TopBarModuleId::Clock => 42.0,
        TopBarModuleId::Weather => 34.0,
        TopBarModuleId::KeepAwake => 38.0,
        _ => 28.0,
    }
}

fn render_topbar(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    module_row_rects: &mut Vec<(usize, D2D_RECT_F)>,
    preview_zone_rects: &mut [(TopBarZone, D2D_RECT_F); 3],
    preview_chip_rects: &mut Vec<(TopBarModuleId, TopBarZone, D2D_RECT_F)>,
    y: &mut f32,
) {
    // Master Enable TopBar toggle hoisted right to the top for instant discovery
    let th_top = toggle_row_h(p.tokens);
    let mut g_enable = InsetGroup::begin(p, *y, th_top);
    group_toggle_row(
        &mut g_enable,
        p,
        y,
        "topbar.enable",
        p.lang.t("tb_cfg.enable"),
        p.lang.t("tb_cfg.enable_desc"),
        p.st.config.topbar.enabled,
        ControlAction::ToggleTopBar,
        controls,
    );
    g_enable.end(p, y);

    let _ = p.note_setting_y("topbar.modules", *y);
    section_heading(p, y, p.lang.t("topbar.modules_title"));

    // Interactive 3-Zone Live Top Bar Preview Card (supports direct drag & drop across Left/Center/Right)
    let preview_card_h = 104.0;
    let preview_card = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + preview_card_h,
    };
    if p.is_visible(preview_card) {
        draw_inset_group(&p.st.surface, preview_card, p.tokens, 1.0);
        let cust_w = 152.0_f32;
        let rst_w = 128.0_f32;
        let (lbl_r, cust_r, rst_r) = if p.rtl {
            let rst = D2D_RECT_F {
                left: p.cx0 + 10.0,
                top: *y + 6.0,
                right: p.cx0 + 10.0 + rst_w,
                bottom: *y + 30.0,
            };
            let cust = D2D_RECT_F {
                left: rst.right + 6.0,
                top: *y + 6.0,
                right: rst.right + 6.0 + cust_w,
                bottom: *y + 30.0,
            };
            let lbl = D2D_RECT_F {
                left: cust.right + 10.0,
                top: *y + 8.0,
                right: p.cx1 - 14.0,
                bottom: *y + 28.0,
            };
            (lbl, cust, rst)
        } else {
            let rst = D2D_RECT_F {
                left: p.cx1 - 10.0 - rst_w,
                top: *y + 6.0,
                right: p.cx1 - 10.0,
                bottom: *y + 30.0,
            };
            let cust = D2D_RECT_F {
                left: rst.left - 6.0 - cust_w,
                top: *y + 6.0,
                right: rst.left - 6.0,
                bottom: *y + 30.0,
            };
            let lbl = D2D_RECT_F {
                left: p.cx0 + 14.0,
                top: *y + 8.0,
                right: cust.left - 10.0,
                bottom: *y + 28.0,
            };
            (lbl, cust, rst)
        };
        draw_text_line(
            p.st,
            p.lang.t("topbar.live_preview"),
            p.tokens.typography.secondary,
            FontWeight::SemiBold,
            TextAlign::Leading,
            p.rtl,
            lbl_r,
            p.tokens.text_secondary,
        );
        draw_button(
            &p.st.surface,
            cust_r,
            p.lang.t("topbar.customize"),
            ButtonVariant::Secondary,
            ControlState {
                hovered: p.is_hovered(cust_r),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        if cust_r.bottom > CONTENT_TOP && cust_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: clip_ctrl_rect(cust_r, p.view_bottom),
                action: ControlAction::EnterTopBarEditMode,
                focusable: true,
            });
        }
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
            top: *y + 52.0,
            right: p.cx1 - 12.0,
            bottom: *y + 92.0,
        };
        let bar_w = (bar_r.right - bar_r.left).max(120.0);
        let z_gap = 6.0_f32;
        let usable_w = (bar_w - z_gap * 2.0).max(90.0);
        let left_w = usable_w * 0.28;
        let center_w = usable_w * 0.24;
        let right_w = usable_w - left_w - center_w;
        let z_order = if p.rtl {
            [
                (TopBarZone::Right, right_w),
                (TopBarZone::Center, center_w),
                (TopBarZone::Left, left_w),
            ]
        } else {
            [
                (TopBarZone::Left, left_w),
                (TopBarZone::Center, center_w),
                (TopBarZone::Right, right_w),
            ]
        };
        let mut zx = bar_r.left;
        for (zi, (zone, zw)) in z_order.into_iter().enumerate() {
            preview_zone_rects[zi] = (
                zone,
                D2D_RECT_F {
                    left: zx,
                    top: bar_r.top,
                    right: zx + zw,
                    bottom: bar_r.bottom,
                },
            );
            zx += zw + z_gap;
        }

        // Zone micro-labels above the preview strip
        for (zone, zr) in preview_zone_rects.iter() {
            let z_lbl_r = D2D_RECT_F {
                left: zr.left + 2.0,
                top: *y + 34.0,
                right: zr.right - 2.0,
                bottom: *y + 50.0,
            };
            let align = match zone {
                TopBarZone::Left => TextAlign::Leading,
                TopBarZone::Center => TextAlign::Center,
                TopBarZone::Right => TextAlign::Trailing,
            };
            let is_drop_zone =
                p.st.dragging_preview_module
                    .as_ref()
                    .map(|d| d.active && d.target_zone == *zone)
                    .unwrap_or(false);
            draw_text_line(
                p.st,
                p.lang.t(zone.i18n_key()),
                (p.tokens.typography.caption - 0.5).max(9.5),
                if is_drop_zone {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Medium
                },
                align,
                p.rtl,
                z_lbl_r,
                if is_drop_zone {
                    p.tokens.accent
                } else {
                    p.tokens.text_secondary
                },
            );
        }

        unsafe {
            if let (
                Ok(bg_b),
                Ok(bd_b),
                Ok(chip_acc_b),
                Ok(chip_idle_b),
                Ok(accent_b),
                Ok(zone_hi_b),
            ) = (
                p.st.surface.get_or_create_brush(p.tokens.seg_track_bg),
                p.st.surface.get_or_create_brush(p.tokens.border),
                p.st.surface.get_or_create_brush(p.tokens.accent_soft),
                p.st.surface.get_or_create_brush(p.tokens.card),
                p.st.surface.get_or_create_brush(p.tokens.accent),
                p.st.surface
                    .get_or_create_brush(color_with_alpha(p.tokens.accent, 0.13)),
            ) {
                let bar_rr = D2D1_ROUNDED_RECT {
                    rect: bar_r,
                    radiusX: p.tokens.radii.md,
                    radiusY: p.tokens.radii.md,
                };
                p.st.surface.d2d_ctx.FillRoundedRectangle(&bar_rr, &bg_b);
                p.st.surface
                    .d2d_ctx
                    .DrawRoundedRectangle(&bar_rr, &bd_b, 0.9, None);

                let active_drag = p.st.dragging_preview_module.as_ref().filter(|d| d.active);

                // Subtle zone dividers + drop-target zone glow
                for (zi, (zone, zr)) in preview_zone_rects.iter().enumerate() {
                    if let Some(drag) = active_drag {
                        if drag.target_zone == *zone {
                            let z_fill = D2D_RECT_F {
                                left: zr.left + 2.0,
                                top: zr.top + 2.0,
                                right: zr.right - 2.0,
                                bottom: zr.bottom - 2.0,
                            };
                            p.st.surface.d2d_ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: z_fill,
                                    radiusX: 6.0,
                                    radiusY: 6.0,
                                },
                                &zone_hi_b,
                            );
                        }
                    }
                    if zi > 0 {
                        let div_x = zr.left - z_gap * 0.5;
                        p.st.surface.d2d_ctx.DrawLine(
                            D2D_POINT_2F {
                                x: div_x,
                                y: bar_r.top + 6.0,
                            },
                            D2D_POINT_2F {
                                x: div_x,
                                y: bar_r.bottom - 6.0,
                            },
                            &bd_b,
                            0.9,
                            None,
                        );
                    }
                }

                // Draw visible/contextual module pills in each of the 3 zones
                for (zone, zr) in preview_zone_rects.iter().copied() {
                    let ids: Vec<TopBarModuleId> = p
                        .st
                        .topbar_modules
                        .zone_ordered(zone)
                        .into_iter()
                        .filter(|&id| p.st.topbar_modules.mode_of(id) != ModuleVisibility::Hidden)
                        .collect();
                    if ids.is_empty() {
                        continue;
                    }
                    let gap = 3.5_f32;
                    let widths: Vec<f32> = ids.iter().map(|&id| preview_chip_width(id)).collect();
                    let inner_l = zr.left + 5.0;
                    let inner_r = zr.right - 5.0;
                    let avail = (inner_r - inner_l).max(18.0);
                    let total_natural: f32 =
                        widths.iter().sum::<f32>() + gap * (ids.len().saturating_sub(1) as f32);
                    let scale = if total_natural > avail {
                        (avail / total_natural).clamp(0.58, 1.0)
                    } else {
                        1.0
                    };
                    let scaled_total: f32 = widths.iter().map(|w| w * scale).sum::<f32>()
                        + (gap * scale) * (ids.len().saturating_sub(1) as f32);
                    let mut cx = match zone {
                        TopBarZone::Left => inner_l,
                        TopBarZone::Center => inner_l + ((avail - scaled_total) * 0.5).max(0.0),
                        TopBarZone::Right => (inner_r - scaled_total).max(inner_l),
                    };

                    for (&id, &nat_w) in ids.iter().zip(widths.iter()) {
                        let pw = (nat_w * scale).max(16.0);
                        if cx + pw > inner_r + 1.5 {
                            break;
                        }
                        let chip = D2D_RECT_F {
                            left: cx,
                            top: bar_r.top + 6.0,
                            right: (cx + pw).min(inner_r),
                            bottom: bar_r.bottom - 6.0,
                        };
                        preview_chip_rects.push((id, zone, chip));

                        let mode = p.st.topbar_modules.mode_of(id);
                        let is_dragged = active_drag.map(|d| d.id == id).unwrap_or(false);
                        let is_hovered = !is_dragged && p.is_hovered(chip);
                        let chip_rr = D2D1_ROUNDED_RECT {
                            rect: chip,
                            radiusX: 5.5,
                            radiusY: 5.5,
                        };
                        if is_dragged {
                            if let Ok(ghost_slot_b) =
                                p.st.surface
                                    .get_or_create_brush(color_with_alpha(p.tokens.accent, 0.14))
                            {
                                p.st.surface
                                    .d2d_ctx
                                    .FillRoundedRectangle(&chip_rr, &ghost_slot_b);
                            }
                            p.st.surface
                                .d2d_ctx
                                .DrawRoundedRectangle(&chip_rr, &accent_b, 1.0, None);
                        } else {
                            let fill_brush = if is_hovered {
                                p.st.surface
                                    .get_or_create_brush(p.tokens.surface_hover)
                                    .ok()
                            } else {
                                None
                            };
                            p.st.surface.d2d_ctx.FillRoundedRectangle(
                                &chip_rr,
                                fill_brush
                                    .as_ref()
                                    .unwrap_or(if mode == ModuleVisibility::Show {
                                        &chip_acc_b
                                    } else {
                                        &chip_idle_b
                                    }),
                            );
                            if is_hovered {
                                p.st.surface
                                    .d2d_ctx
                                    .DrawRoundedRectangle(&chip_rr, &accent_b, 0.9, None);
                            } else if mode == ModuleVisibility::Contextual {
                                p.st.surface
                                    .d2d_ctx
                                    .DrawRoundedRectangle(&chip_rr, &bd_b, 0.9, None);
                            }
                            let lbl = module_preview_tag(id);
                            if id == TopBarModuleId::Clock {
                                p.st.surface.draw_tabular_line(
                                    lbl,
                                    p.tokens.typography.caption,
                                    FontWeight::SemiBold,
                                    TextAlign::Center,
                                    false,
                                    chip,
                                    p.tokens.text,
                                );
                            } else {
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
                            }
                        }
                        cx += pw + gap * scale;
                    }
                }

                // Active drag insertion indicator + floating lifted ghost chip
                if let Some(drag) = active_drag {
                    let ix = drag.insert_x.clamp(bar_r.left + 4.0, bar_r.right - 4.0);
                    let ins_r = D2D_RECT_F {
                        left: ix - 1.3,
                        top: bar_r.top + 4.0,
                        right: ix + 1.3,
                        bottom: bar_r.bottom - 4.0,
                    };
                    p.st.surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: ins_r,
                            radiusX: 1.3,
                            radiusY: 1.3,
                        },
                        &accent_b,
                    );

                    let gw = drag.chip_w.clamp(24.0, 56.0);
                    let gh = (bar_r.bottom - bar_r.top) - 10.0;
                    let gl = (drag.cur_x - drag.grab_offset_x).clamp(bar_r.left, bar_r.right - gw);
                    let gt =
                        (drag.cur_y - gh * 0.5).clamp(bar_r.top - 10.0, bar_r.bottom - gh + 10.0);
                    let ghost = D2D_RECT_F {
                        left: gl,
                        top: gt,
                        right: gl + gw,
                        bottom: gt + gh,
                    };
                    if let Ok(sh_b) = p.st.surface.get_or_create_brush(D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.26,
                    }) {
                        p.st.surface.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: ghost.left,
                                    top: ghost.top + 2.5,
                                    right: ghost.right,
                                    bottom: ghost.bottom + 2.5,
                                },
                                radiusX: 6.0,
                                radiusY: 6.0,
                            },
                            &sh_b,
                        );
                    }
                    if let Ok(gb) = p.st.surface.get_or_create_brush(p.tokens.seg_pill_bg) {
                        let g_rr = D2D1_ROUNDED_RECT {
                            rect: ghost,
                            radiusX: 6.0,
                            radiusY: 6.0,
                        };
                        p.st.surface.d2d_ctx.FillRoundedRectangle(&g_rr, &gb);
                        p.st.surface
                            .d2d_ctx
                            .DrawRoundedRectangle(&g_rr, &accent_b, 1.2, None);
                        draw_specular_rim(&p.st.surface, ghost, 6.0, p.tokens, 0.9);
                        draw_text_line(
                            p.st,
                            module_preview_tag(drag.id),
                            p.tokens.typography.caption,
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            false,
                            ghost,
                            p.tokens.text,
                        );
                    }
                }
            }
        }
    }
    *y += preview_card_h + 6.0;

    let hint_r = D2D_RECT_F {
        left: p.cx0 + 4.0,
        top: *y,
        right: p.cx1 - 4.0,
        bottom: *y + 18.0,
    };
    if p.is_visible(hint_r) {
        draw_text_line(
            p.st,
            p.lang.t("topbar.preview_drag_hint"),
            p.tokens.typography.caption,
            FontWeight::Regular,
            TextAlign::Leading,
            p.rtl,
            hint_r,
            p.tokens.text_secondary,
        );
    }
    *y += 22.0;

    // Unified Inset Group for TopBar Module Editor (calm neutral-gray Hidden pill + full RTL)
    let total_mods = p.st.topbar_modules.modules.len();
    let m_row_h = module_row_h(p.tokens);
    let mut mod_grp = InsetGroup::begin(p, *y, m_row_h * total_mods as f32);

    for (idx, entry) in p.st.topbar_modules.modules.iter().enumerate() {
        let row = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + m_row_h,
        };
        mod_grp.divider_if_needed(p, *y);
        if p.is_visible(row) {
            module_row_rects.push((idx, row));
            let is_selected = p.st.selected_module_idx == Some(idx);
            let is_dragging =
                p.st.dragging_module
                    .map(|(di, _)| di == idx)
                    .unwrap_or(false);
            let hovered = p.is_hovered(row);
            mod_grp.draw_row_highlight(p, row, hovered, is_selected || is_dragging, false);

            let (grip_r, title_r, select_r, zone_r, track_r, up_r, dn_r) = if p.rtl {
                let dn = D2D_RECT_F {
                    left: row.left + 8.0,
                    top: row.top + 6.0,
                    right: row.left + 30.0,
                    bottom: row.bottom - 6.0,
                };
                let up = D2D_RECT_F {
                    left: row.left + 34.0,
                    top: row.top + 6.0,
                    right: row.left + 56.0,
                    bottom: row.bottom - 6.0,
                };
                let tr = D2D_RECT_F {
                    left: row.left + 64.0,
                    top: row.top + 5.0,
                    right: row.left + 250.0,
                    bottom: row.bottom - 5.0,
                };
                let zn = D2D_RECT_F {
                    left: row.left + 256.0,
                    top: row.top + 7.0,
                    right: row.left + 282.0,
                    bottom: row.bottom - 7.0,
                };
                let grip = D2D_RECT_F {
                    left: row.right - 26.0,
                    top: row.top,
                    right: row.right - 8.0,
                    bottom: row.bottom,
                };
                let ttl = D2D_RECT_F {
                    left: row.left + 288.0,
                    top: row.top,
                    right: row.right - 28.0,
                    bottom: row.bottom,
                };
                let sel = D2D_RECT_F {
                    left: row.left + 284.0,
                    top: row.top,
                    right: row.right,
                    bottom: row.bottom,
                };
                (grip, ttl, sel, zn, tr, up, dn)
            } else {
                let grip = D2D_RECT_F {
                    left: row.left + 8.0,
                    top: row.top,
                    right: row.left + 26.0,
                    bottom: row.bottom,
                };
                let ttl = D2D_RECT_F {
                    left: row.left + 28.0,
                    top: row.top,
                    right: row.right - 288.0,
                    bottom: row.bottom,
                };
                let sel = D2D_RECT_F {
                    left: row.left,
                    top: row.top,
                    right: row.right - 284.0,
                    bottom: row.bottom,
                };
                let zn = D2D_RECT_F {
                    left: row.right - 282.0,
                    top: row.top + 7.0,
                    right: row.right - 256.0,
                    bottom: row.bottom - 7.0,
                };
                let tr = D2D_RECT_F {
                    left: row.right - 250.0,
                    top: row.top + 5.0,
                    right: row.right - 64.0,
                    bottom: row.bottom - 5.0,
                };
                let up = D2D_RECT_F {
                    left: row.right - 56.0,
                    top: row.top + 6.0,
                    right: row.right - 34.0,
                    bottom: row.bottom - 6.0,
                };
                let dn = D2D_RECT_F {
                    left: row.right - 30.0,
                    top: row.top + 6.0,
                    right: row.right - 8.0,
                    bottom: row.bottom - 6.0,
                };
                (grip, ttl, sel, zn, tr, up, dn)
            };

            // Clickable zone badge (L / C / R) to cycle zone directly from the list
            let z_hov = p.is_hovered(zone_r);
            let z_bg = if z_hov {
                p.tokens.accent_soft
            } else {
                p.tokens.seg_track_bg
            };
            let z_rr = D2D1_ROUNDED_RECT {
                rect: zone_r,
                radiusX: 5.5,
                radiusY: 5.5,
            };
            if let Ok(zb) = p.st.surface.get_or_create_brush(z_bg) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(&z_rr, &zb);
                }
            }
            if let Ok(zbd) = p.st.surface.get_or_create_brush(if z_hov {
                p.tokens.accent
            } else {
                p.tokens.border
            }) {
                unsafe {
                    p.st.surface
                        .d2d_ctx
                        .DrawRoundedRectangle(&z_rr, &zbd, 0.85, None);
                }
            }
            draw_text_line(
                p.st,
                entry.zone.short_label(),
                p.tokens.typography.caption,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
                zone_r,
                if z_hov {
                    p.tokens.text
                } else {
                    p.tokens.text_secondary
                },
            );
            controls.push(HitControl {
                rect: clip_ctrl_rect(zone_r, p.view_bottom),
                action: ControlAction::CycleTopBarModuleZone(idx),
                focusable: false,
            });

            draw_text_line(
                p.st,
                "⋮⋮",
                p.tokens.typography.numeric,
                FontWeight::Medium,
                TextAlign::Center,
                false,
                grip_r,
                p.tokens.text_secondary,
            );
            let title = TopBarModuleId::from_str(&entry.id)
                .map(|id| p.lang.t(id.i18n_key()))
                .unwrap_or(entry.id.as_str());
            let title_col = if entry.mode == ModuleVisibility::Hidden {
                p.tokens.text_secondary
            } else {
                p.tokens.text
            };
            draw_text_line(
                p.st,
                title,
                p.tokens.typography.body,
                FontWeight::Medium,
                TextAlign::Leading,
                p.rtl,
                title_r,
                title_col,
            );
            if p.is_ctrl_focused(controls.len()) {
                draw_focus_ring(&p.st.surface, select_r, p.tokens.radii.sm, p.tokens, 1.0);
            }
            controls.push(HitControl {
                rect: clip_ctrl_rect(select_r, p.view_bottom),
                action: ControlAction::SelectTopBarModule(idx),
                focusable: true,
            });

            // Compact recessed segmented track for Show / Context / Hidden
            if let Ok(tb) = p.st.surface.get_or_create_brush(p.tokens.seg_track_bg) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: track_r,
                            radiusX: 7.0,
                            radiusY: 7.0,
                        },
                        &tb,
                    );
                }
            }
            let modes = [
                (
                    ModuleVisibility::Show,
                    p.lang.t("topbar.mode_show"),
                    56.0_f32,
                ),
                (
                    ModuleVisibility::Contextual,
                    p.lang.t("topbar.mode_contextual"),
                    66.0_f32,
                ),
                (
                    ModuleVisibility::Hidden,
                    p.lang.t("topbar.mode_hidden"),
                    56.0_f32,
                ),
            ];
            let mut mx = track_r.left + 2.0;
            let iter_modes: Vec<(ModuleVisibility, &str, f32)> = if p.rtl {
                modes.into_iter().rev().collect()
            } else {
                modes.into_iter().collect()
            };
            for (m, mlbl, mw) in iter_modes {
                let pill = D2D_RECT_F {
                    left: mx,
                    top: track_r.top + 2.0,
                    right: (mx + mw).min(track_r.right - 2.0),
                    bottom: track_r.bottom - 2.0,
                };
                let active = entry.mode == m;
                let phov = p.is_hovered(pill);

                // Semantic pill styling: Show = Accent, Contextual = Soft Accent, Hidden = Calm Neutral Gray!
                let (fill_opt, border_opt, text_col) = if active {
                    match m {
                        ModuleVisibility::Show => {
                            (Some(p.tokens.accent), None, p.tokens.accent_text)
                        }
                        ModuleVisibility::Contextual => (
                            Some(p.tokens.accent_soft),
                            Some(color_with_alpha(p.tokens.accent, 0.55)),
                            p.tokens.text,
                        ),
                        ModuleVisibility::Hidden => (
                            Some(p.tokens.seg_pill_bg),
                            Some(p.tokens.border),
                            p.tokens.text_secondary,
                        ),
                    }
                } else if phov {
                    (Some(p.tokens.surface_hover), None, p.tokens.text)
                } else {
                    (None, None, p.tokens.text_secondary)
                };

                let pill_rr = D2D1_ROUNDED_RECT {
                    rect: pill,
                    radiusX: 5.5,
                    radiusY: 5.5,
                };
                if let Some(fc) = fill_opt {
                    if let Ok(fb) = p.st.surface.get_or_create_brush(fc) {
                        unsafe {
                            p.st.surface.d2d_ctx.FillRoundedRectangle(&pill_rr, &fb);
                        }
                    }
                }
                if let Some(bc) = border_opt {
                    if let Ok(bb) = p.st.surface.get_or_create_brush(bc) {
                        unsafe {
                            p.st.surface
                                .d2d_ctx
                                .DrawRoundedRectangle(&pill_rr, &bb, 0.9, None);
                        }
                    }
                }
                draw_text_line(
                    p.st,
                    mlbl,
                    p.tokens.typography.caption,
                    if active {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Medium
                    },
                    TextAlign::Center,
                    p.rtl,
                    pill,
                    text_col,
                );
                controls.push(HitControl {
                    rect: clip_ctrl_rect(pill, p.view_bottom),
                    action: ControlAction::SetTopBarModuleMode(idx, m),
                    focusable: false,
                });
                mx += mw + 2.0;
            }

            for (btn_r, lbl, enabled, act) in [
                (up_r, "↑", idx > 0, ControlAction::MoveTopBarModuleUp(idx)),
                (
                    dn_r,
                    "↓",
                    idx + 1 < total_mods,
                    ControlAction::MoveTopBarModuleDown(idx),
                ),
            ] {
                let bhov = enabled && p.is_hovered(btn_r);
                let fill_c = if bhov {
                    p.tokens.surface_hover
                } else {
                    p.tokens.seg_track_bg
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
        *y += m_row_h;
    }
    mod_grp.end(p, y);

    if let Some((_, cur_y)) = p.st.dragging_module {
        if !module_row_rects.is_empty() {
            let mut line_y = module_row_rects[0].1.top - 1.0;
            for (_, r) in module_row_rects.iter() {
                if cur_y > (r.top + r.bottom) * 0.5 {
                    line_y = r.bottom + 1.0;
                }
            }
            if line_y >= CONTENT_TOP && line_y <= p.view_bottom {
                if let Ok(acc_b) = p.st.surface.get_or_create_brush(p.tokens.accent) {
                    unsafe {
                        p.st.surface.d2d_ctx.DrawLine(
                            D2D_POINT_2F {
                                x: p.cx0 + 8.0,
                                y: line_y,
                            },
                            D2D_POINT_2F {
                                x: p.cx1 - 8.0,
                                y: line_y,
                            },
                            &acc_b,
                            2.0,
                            None,
                        );
                    }
                }
            }
        }
    }

    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let th = toggle_row_h(p.tokens);
    let sh = slider_row_h(p.tokens);

    section_heading(p, y, p.lang.t("tb_cfg.section"));
    let mut tb_grp = InsetGroup::begin(p, *y, th * 6.0 + sh);
    group_toggle_row(
        &mut tb_grp,
        p,
        y,
        "topbar.corner_strip",
        p.lang.t("tb_cfg.corner_strip"),
        p.lang.t("tb_cfg.corner_strip_desc"),
        cfg.topbar.show_desktop_strip,
        ControlAction::ToggleDesktopStrip,
        controls,
    );
    group_toggle_row(
        &mut tb_grp,
        p,
        y,
        "topbar.adaptive_color",
        p.lang.t("tb_cfg.adaptive_color"),
        p.lang.t("tb_cfg.adaptive_color_desc"),
        cfg.topbar.adaptive_color,
        ControlAction::ToggleAdaptiveBar,
        controls,
    );
    group_toggle_row(
        &mut tb_grp,
        p,
        y,
        "topbar.adaptive_solid",
        p.lang.t("tb_cfg.adaptive_solid"),
        p.lang.t("tb_cfg.adaptive_solid_desc"),
        cfg.topbar.adaptive_disable_glass,
        ControlAction::ToggleAdaptiveSolid,
        controls,
    );
    group_toggle_row(
        &mut tb_grp,
        p,
        y,
        "topbar.reserve_workarea",
        p.lang.t("tb_cfg.reserve_workarea"),
        p.lang.t("tb_cfg.reserve_workarea_desc"),
        cfg.topbar.reserve_work_area,
        ControlAction::ToggleReserveWorkArea,
        controls,
    );
    group_toggle_row(
        &mut tb_grp,
        p,
        y,
        "topbar.global_menu",
        p.lang.t("tb_cfg.global_menu"),
        p.lang.t("tb_cfg.global_menu_desc"),
        cfg.topbar.show_global_menu,
        ControlAction::ToggleGlobalMenu,
        controls,
    );
    group_toggle_row_badge(
        &mut tb_grp,
        p,
        y,
        "island.enable",
        p.lang.t("island.enable"),
        p.lang.t("island.enable_desc"),
        cfg.topbar.glass_island_enabled,
        p.lang.t("common.beta"),
        StatusTone::Warning,
        ControlAction::ToggleGlassIsland,
        controls,
    );
    group_slider_row(
        &mut tb_grp,
        p,
        y,
        "topbar.height",
        p.lang.t("tb_cfg.height"),
        p.lang.t("tb_cfg.height_desc"),
        SliderKind::TopBarHeight,
        cfg,
        bat,
        sliders,
    );
    tb_grp.end(p, y);

    section_heading(p, y, p.lang.t("set.sec_clock_weather"));
    let cw_count = if cfg.topbar.weather.enabled { 6.0 } else { 5.0 };
    let mut cw_grp = InsetGroup::begin(p, *y, th * cw_count);
    group_toggle_row(
        &mut cw_grp,
        p,
        y,
        "topbar.clock_centered",
        p.lang.t("tb_cfg.center_clock"),
        p.lang.t("tb_cfg.center_clock_desc"),
        cfg.topbar.clock_centered,
        ControlAction::ToggleClockCentered,
        controls,
    );
    group_toggle_row(
        &mut cw_grp,
        p,
        y,
        "topbar.clock_24h",
        p.lang.t("clock.24h"),
        p.lang.t("clock.24h_desc"),
        cfg.topbar.clock_24h,
        ControlAction::ToggleClock24h,
        controls,
    );
    group_toggle_row(
        &mut cw_grp,
        p,
        y,
        "topbar.clock_seconds",
        p.lang.t("clock.seconds"),
        p.lang.t("clock.seconds_desc"),
        cfg.topbar.clock_show_seconds,
        ControlAction::ToggleClockSeconds,
        controls,
    );
    group_toggle_row(
        &mut cw_grp,
        p,
        y,
        "topbar.clock_date",
        p.lang.t("clock.show_date"),
        p.lang.t("clock.show_date_desc"),
        cfg.topbar.clock_show_date,
        ControlAction::ToggleClockShowDate,
        controls,
    );
    let weather_title = p.lang.t("tb_cfg.weather_title");
    let weather_desc = if cfg.topbar.weather.has_coords && !cfg.topbar.weather.city_name.is_empty()
    {
        p.lang.t("tb_cfg.weather_desc_city")
    } else {
        p.lang.t("tb_cfg.weather_desc_unset")
    };
    group_toggle_row(
        &mut cw_grp,
        p,
        y,
        "topbar.weather_enabled",
        weather_title,
        weather_desc,
        cfg.topbar.weather.enabled,
        ControlAction::ToggleWeatherWidget,
        controls,
    );
    if cfg.topbar.weather.enabled {
        group_toggle_row(
            &mut cw_grp,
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
    cw_grp.end(p, y);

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
            cfg.topbar.monitor_mode == TopBarMonitorMode::Specific
                && cfg.topbar.monitor_index == idx,
            ControlAction::SetTopBarMonitor(TopBarMonitorMode::Specific, idx),
        ));
    }
    let tb_mon_opts: Vec<(&str, bool, ControlAction)> = tb_mon_owned
        .iter()
        .map(|(lbl, sel, act)| (lbl.as_str(), *sel, act.clone()))
        .collect();
    let mut mon_grp = InsetGroup::begin(p, *y, seg_inset_row_h(p.tokens));
    group_segmented_row(
        &mut mon_grp,
        p,
        y,
        Some("topbar.monitor"),
        None,
        &tb_mon_opts,
        controls,
    );
    mon_grp.end(p, y);
}

// ── 5. Appearance ────────────────────────────────────────────────────────────────────────────

fn render_appearance(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    section_heading(p, y, p.lang.t("app_cfg.theme_mode"));
    let cur_mode = p.st.config.theme.resolved_mode();
    let swatch_row_h = 66.0_f32;
    let theme_grp_h = seg_inset_row_h(p.tokens) + swatch_row_h + labeled_seg_row_h(p.tokens);
    let mut g1 = InsetGroup::begin(p, *y, theme_grp_h);

    group_segmented_row(
        &mut g1,
        p,
        y,
        Some("app.theme_mode"),
        None,
        &[
            (
                p.lang.t("theme.system"),
                cur_mode == ThemeMode::System,
                ControlAction::SetThemeMode(ThemeMode::System),
            ),
            (
                p.lang.t("theme.dark"),
                cur_mode == ThemeMode::Dark,
                ControlAction::SetThemeMode(ThemeMode::Dark),
            ),
            (
                p.lang.t("theme.light"),
                cur_mode == ThemeMode::Light,
                ControlAction::SetThemeMode(ThemeMode::Light),
            ),
        ],
        controls,
    );

    // Accent Color swatches row inside the Appearance group
    let swatch_row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + swatch_row_h,
    };
    let jumped_acc = p.note_setting_y("app.accent_color", *y);
    g1.divider_if_needed(p, *y);
    if p.is_visible(swatch_row) {
        if jumped_acc {
            g1.draw_row_highlight(p, swatch_row, false, true, false);
        }
        let pad = p.tokens.metrics.card_padding;
        draw_text_line(
            p.st,
            p.lang.t("app_cfg.accent_color"),
            p.tokens.typography.secondary,
            FontWeight::Medium,
            TextAlign::Leading,
            p.rtl,
            D2D_RECT_F {
                left: p.cx0 + pad,
                top: *y + 6.0,
                right: p.cx1 - pad,
                bottom: *y + 23.0,
            },
            p.tokens.text_secondary,
        );
        let spacing = (p.cx1 - p.cx0 - pad * 2.0) / ACCENT_PRESETS.len() as f32;
        let cy = *y + 44.0;
        for (idx, preset) in ACCENT_PRESETS.iter().enumerate() {
            let cx = p.cx0 + pad + spacing * (idx as f32 + 0.5);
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
                top: (*y + 24.0).max(CONTENT_TOP),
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
    *y += swatch_row_h;

    group_segmented_row(
        &mut g1,
        p,
        y,
        Some("app.density"),
        Some(p.lang.t("app_cfg.density")),
        &[
            (
                p.lang.t("app_cfg.compact"),
                p.st.config.theme.ui_density == UiDensity::Compact,
                ControlAction::SetUiDensity(UiDensity::Compact),
            ),
            (
                p.lang.t("app_cfg.comfortable"),
                p.st.config.theme.ui_density == UiDensity::Comfortable,
                ControlAction::SetUiDensity(UiDensity::Comfortable),
            ),
            (
                p.lang.t("app_cfg.spacious"),
                p.st.config.theme.ui_density == UiDensity::Spacious,
                ControlAction::SetUiDensity(UiDensity::Spacious),
            ),
        ],
        controls,
    );
    g1.end(p, y);

    section_heading(p, y, p.lang.t("set.sec_visual"));
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let th = toggle_row_h(p.tokens);
    let sh = slider_row_h(p.tokens);
    let mut g2 = InsetGroup::begin(p, *y, th * 2.0 + sh * 4.0 + labeled_seg_row_h(p.tokens));
    group_toggle_row(
        &mut g2,
        p,
        y,
        "app.blur",
        p.lang.t("app_cfg.blur"),
        p.lang.t("app_cfg.blur_desc"),
        cfg.theme.blur_enabled,
        ControlAction::ToggleBlur,
        controls,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "app.opacity",
        p.lang.t("app_cfg.opacity"),
        p.lang.t("app_cfg.opacity_desc"),
        SliderKind::GlassOpacity,
        cfg,
        bat,
        sliders,
    );
    let active_preset = CornerPreset::from_scale(cfg.theme.effective_radius_scale());
    group_segmented_row(
        &mut g2,
        p,
        y,
        Some("app.corner_preset"),
        Some(p.lang.t("app_cfg.corner_preset")),
        &[
            (
                p.lang.t("app_cfg.corner_sharp"),
                active_preset == Some(CornerPreset::Sharp),
                ControlAction::SetCornerPreset(CornerPreset::Sharp),
            ),
            (
                p.lang.t("app_cfg.corner_balanced"),
                active_preset == Some(CornerPreset::Balanced),
                ControlAction::SetCornerPreset(CornerPreset::Balanced),
            ),
            (
                p.lang.t("app_cfg.corner_macos"),
                active_preset == Some(CornerPreset::MacOS),
                ControlAction::SetCornerPreset(CornerPreset::MacOS),
            ),
            (
                p.lang.t("app_cfg.corner_liquid"),
                active_preset == Some(CornerPreset::Liquid),
                ControlAction::SetCornerPreset(CornerPreset::Liquid),
            ),
        ],
        controls,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "app.radius_scale",
        p.lang.t("app_cfg.radius_scale"),
        p.lang.t("app_cfg.radius_scale_desc"),
        SliderKind::RadiusScale,
        cfg,
        bat,
        sliders,
    );
    group_toggle_row(
        &mut g2,
        p,
        y,
        "app.dock_sync_radius",
        p.lang.t("app_cfg.dock_sync_radius"),
        p.lang.t("app_cfg.dock_sync_radius_desc"),
        cfg.theme.dock_sync_radius,
        ControlAction::ToggleDockSyncRadius,
        controls,
    );
    group_slider_row_ex(
        &mut g2,
        p,
        y,
        "app.corner_radius",
        p.lang.t("app_cfg.corner_radius"),
        p.lang.t("app_cfg.corner_radius_desc"),
        SliderKind::DockCornerRadius,
        cfg,
        bat,
        sliders,
        !cfg.theme.dock_sync_radius,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "app.text_scale",
        p.lang.t("app_cfg.text_scale"),
        p.lang.t("app_cfg.text_scale_desc"),
        SliderKind::TextScale,
        cfg,
        bat,
        sliders,
    );
    g2.end(p, y);
}

// ── 6. Animations ────────────────────────────────────────────────────────────────────────────

fn render_animations(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let th = toggle_row_h(p.tokens);
    let sh = slider_row_h(p.tokens);

    section_heading(p, y, p.lang.t("set.sec_motion"));
    let mut grp = InsetGroup::begin(p, *y, th * 4.0 + sh);
    group_toggle_row(
        &mut grp,
        p,
        y,
        "anim.enabled",
        p.lang.t("anim.enable"),
        p.lang.t("anim.enable_desc"),
        cfg.animations.enabled,
        ControlAction::ToggleAnimations,
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "anim.reduced_motion",
        p.lang.t("anim.reduced_motion"),
        p.lang.t("anim.reduced_motion_desc"),
        cfg.animations.reduced_motion,
        ControlAction::ToggleReducedMotion,
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "anim.respect_os",
        p.lang.t("anim.respect_os"),
        p.lang.t("anim.respect_os_desc"),
        cfg.animations.respect_os_reduced_motion,
        ControlAction::ToggleRespectOsMotion,
        controls,
    );
    group_toggle_row_new(
        &mut grp,
        p,
        y,
        "anim.haptics",
        p.lang.t("anim.haptics"),
        p.lang.t("anim.haptics_desc"),
        cfg.general.haptics_enabled,
        ControlAction::ToggleHaptics,
        controls,
    );
    group_slider_row(
        &mut grp,
        p,
        y,
        "anim.speed",
        p.lang.t("anim.speed"),
        p.lang.t("anim.speed_desc"),
        SliderKind::AnimIntensity,
        cfg,
        bat,
        sliders,
    );
    grp.end(p, y);
}

// ── 7. Performance ───────────────────────────────────────────────────────────────────────────

fn render_performance(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    section_heading(p, y, p.lang.t("perf.profile"));
    let prof = p.st.config.performance.profile;
    let prof_summary = match prof {
        PerformanceProfile::LowResource => p.lang.t("perf.low_summary"),
        PerformanceProfile::Balanced => p.lang.t("perf.balanced_summary"),
        PerformanceProfile::HighQuality => p.lang.t("perf.high_summary"),
    };
    let mut g1 = InsetGroup::begin(p, *y, seg_inset_row_h(p.tokens) + info_row_h(p.tokens));
    group_segmented_row(
        &mut g1,
        p,
        y,
        Some("perf.profile"),
        None,
        &[
            (
                p.lang.t("perf.low"),
                prof == PerformanceProfile::LowResource,
                ControlAction::SetPerfProfile(PerformanceProfile::LowResource),
            ),
            (
                p.lang.t("perf.balanced"),
                prof == PerformanceProfile::Balanced,
                ControlAction::SetPerfProfile(PerformanceProfile::Balanced),
            ),
            (
                p.lang.t("perf.high"),
                prof == PerformanceProfile::HighQuality,
                ControlAction::SetPerfProfile(PerformanceProfile::HighQuality),
            ),
        ],
        controls,
    );
    group_info_row(
        &mut g1,
        p,
        y,
        None,
        p.lang.t("perf.behavior"),
        prof_summary,
        true,
        false,
    );
    g1.end(p, y);

    section_heading(p, y, p.lang.t("set.sec_hardware"));
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let th = toggle_row_h(p.tokens);
    let sh = slider_row_h(p.tokens);
    let hw = &p.st.hardware;
    let hw_line1 = format!(
        "CPU: {}  •  RAM: {} / {} MB",
        hw.logical_cores, hw.avail_ram_mb, hw.total_ram_mb
    );
    let hw_line2 = format!(
        "GPU: {} ({} MB VRAM){}",
        hw.gpu_name,
        hw.gpu_vram_mb,
        if hw.is_software_warp_only {
            " • WARP"
        } else {
            ""
        }
    );
    let mut g2 = InsetGroup::begin(p, *y, th * 2.0 + sh + info_row_h(p.tokens));
    group_toggle_row(
        &mut g2,
        p,
        y,
        "perf.gpu",
        p.lang.t("perf.gpu_title"),
        p.lang.t("perf.gpu_desc"),
        cfg.performance.hardware_acceleration,
        ControlAction::ToggleHardwareAccel,
        controls,
    );
    group_toggle_row(
        &mut g2,
        p,
        y,
        "perf.pause_hidden",
        p.lang.t("perf.pause_hidden"),
        p.lang.t("perf.pause_hidden_desc"),
        cfg.performance.pause_hidden_rendering,
        ControlAction::TogglePauseHidden,
        controls,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "perf.cache_limit",
        p.lang.t("perf.cache_limit"),
        p.lang.t("perf.cache_limit_desc"),
        SliderKind::CacheLimitMb,
        cfg,
        bat,
        sliders,
    );
    group_info_row(&mut g2, p, y, None, &hw_line1, &hw_line2, false, true);
    g2.end(p, y);
}

// ── 8. Battery & Power ───────────────────────────────────────────────────────────────────────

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
    let mut g1 = InsetGroup::begin(p, *y, info_row_h(p.tokens) + seg_inset_row_h(p.tokens));
    group_info_row(
        &mut g1,
        p,
        y,
        Some("bat.power_mode"),
        &status_title,
        sub_str,
        false,
        false,
    );
    group_segmented_row(
        &mut g1,
        p,
        y,
        Some("bat.power_mode_seg"),
        None,
        &[
            (
                p.lang.t("bat.power_saver"),
                bat.power_mode == PowerMode::PowerSaver,
                ControlAction::SetPowerMode(PowerMode::PowerSaver),
            ),
            (
                p.lang.t("perf.balanced"),
                bat.power_mode == PowerMode::Balanced,
                ControlAction::SetPowerMode(PowerMode::Balanced),
            ),
            (
                p.lang.t("tab.performance"),
                bat.power_mode == PowerMode::HighPerformance,
                ControlAction::SetPowerMode(PowerMode::HighPerformance),
            ),
        ],
        controls,
    );
    g1.end(p, y);

    section_heading(p, y, p.lang.t("set.sec_timeouts"));
    let cfg = &p.st.config;
    let sh = slider_row_h(p.tokens);
    let mut g2 = InsetGroup::begin(p, *y, sh * 4.0);
    group_slider_row(
        &mut g2,
        p,
        y,
        "bat.screen_off",
        p.lang.t("bat.screen_off"),
        p.lang.t("bat.screen_off_desc"),
        SliderKind::BatteryScreenTimeout,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "bat.sleep",
        p.lang.t("bat.sleep"),
        p.lang.t("bat.sleep_desc"),
        SliderKind::BatterySleepTimeout,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "bat.saver_threshold",
        p.lang.t("bat.saver_threshold"),
        p.lang.t("bat.saver_threshold_desc"),
        SliderKind::BatterySaverThreshold,
        cfg,
        bat,
        sliders,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "bat.low_alert",
        p.lang.t("bat.low_alert"),
        p.lang.t("bat.low_alert_desc"),
        SliderKind::LowBatteryAlertPct,
        cfg,
        bat,
        sliders,
    );
    g2.end(p, y);

    section_heading(p, y, p.lang.t("set.sec_battery_bar"));
    let th = toggle_row_h(p.tokens);
    let mut g3 = InsetGroup::begin(p, *y, th * 3.0 + labeled_seg_row_h(p.tokens));
    group_toggle_row(
        &mut g3,
        p,
        y,
        "bat.show_topbar",
        p.lang.t("bat.show_topbar"),
        p.lang.t("bat.show_topbar_desc"),
        cfg.topbar.show_battery,
        ControlAction::ToggleShowBattery,
        controls,
    );
    let bat_mode = cfg.battery.effective_display_mode();
    group_segmented_row(
        &mut g3,
        p,
        y,
        Some("bat.display_mode"),
        Some(p.lang.t("bat.display_mode")),
        &[
            (
                p.lang.t("bat.mode_both"),
                bat_mode == BatteryDisplayMode::IconAndPercent,
                ControlAction::SetBatDisplayMode(BatteryDisplayMode::IconAndPercent),
            ),
            (
                p.lang.t("bat.mode_icon"),
                bat_mode == BatteryDisplayMode::IconOnly,
                ControlAction::SetBatDisplayMode(BatteryDisplayMode::IconOnly),
            ),
            (
                p.lang.t("bat.mode_pct"),
                bat_mode == BatteryDisplayMode::PercentOnly,
                ControlAction::SetBatDisplayMode(BatteryDisplayMode::PercentOnly),
            ),
        ],
        controls,
    );
    group_toggle_row(
        &mut g3,
        p,
        y,
        "bat.colorize",
        p.lang.t("bat.colorize"),
        p.lang.t("bat.colorize_desc"),
        cfg.battery.colorize_icon,
        ControlAction::ToggleBatColorize,
        controls,
    );
    group_toggle_row(
        &mut g3,
        p,
        y,
        "bat.reduce_blur",
        p.lang.t("bat.reduce_blur"),
        p.lang.t("bat.reduce_blur_desc"),
        cfg.battery.reduce_effects_on_battery_saver,
        ControlAction::ToggleBatReduceEffects,
        controls,
    );
    g3.end(p, y);

    button_row(
        p,
        y,
        &[
            (
                p.lang.t("bat.health_report"),
                ControlAction::GenerateBatteryReport,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("bat.win_power"),
                ControlAction::OpenWinPowerSettings,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );
}

// ── 9. PowerTools ────────────────────────────────────────────────────────────────────────────

fn render_powertools(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let pt = &p.st.config.powertools;
    let th = toggle_row_h(p.tokens);
    section_heading(p, y, p.lang.t("set.sec_utilities"));
    let mut grp = InsetGroup::begin(p, *y, th * 13.0);
    group_toggle_row(
        &mut grp,
        p,
        y,
        "pt.always_on_top",
        p.lang.t("pt_cfg.aot_title"),
        p.lang.t("pt_cfg.aot_desc"),
        pt.always_on_top,
        ControlAction::TogglePtAlwaysOnTop,
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "pt.awake",
        p.lang.t("pt_cfg.awake_title"),
        p.lang.t("pt_cfg.awake_desc"),
        pt.awake,
        ControlAction::TogglePtAwake,
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "pt.color_picker",
        p.lang.t("pt_cfg.color_picker_title"),
        p.lang.t("pt_cfg.color_picker_desc"),
        pt.color_picker,
        ControlAction::TogglePtColorPicker,
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "pt.window_hopper",
        p.lang.t("pt_cfg.hopper_title"),
        p.lang.t("pt_cfg.hopper_desc"),
        pt.window_hopper,
        ControlAction::TogglePtWindowHopper,
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "pt.plain_paste",
        p.lang.t("pt_cfg.plain_paste_title"),
        p.lang.t("pt_cfg.plain_paste_desc"),
        pt.plain_text_paste,
        ControlAction::TogglePtPlainPaste,
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "pt.light_switch",
        p.lang.t("pt_cfg.light_switch_title"),
        p.lang.t("pt_cfg.light_switch_desc"),
        pt.light_switch,
        ControlAction::TogglePtLightSwitch,
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "pt.screen_ruler",
        p.lang.t("pt_cfg.ruler_title"),
        p.lang.t("pt_cfg.ruler_desc"),
        pt.screen_ruler,
        ControlAction::TogglePtScreenRuler,
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "pt.fancy_zones",
        p.lang.t("pt_cfg.fancy_zones_title"),
        p.lang.t("pt_cfg.fancy_zones_desc"),
        pt.fancy_zones,
        ControlAction::TogglePtFancyZones,
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "pt.power_display",
        p.lang.t("pt_cfg.ddc_title"),
        p.lang.t("pt_cfg.ddc_desc"),
        pt.power_display,
        ControlAction::TogglePtPowerDisplay,
        controls,
    );
    group_toggle_row(
        &mut grp,
        p,
        y,
        "pt.grab_move",
        p.lang.t("pt_cfg.alt_drag_title"),
        p.lang.t("pt_cfg.alt_drag_desc"),
        pt.grab_and_move,
        ControlAction::TogglePtGrabMove,
        controls,
    );
    group_toggle_row_new(
        &mut grp,
        p,
        y,
        "pt.clipboard_history",
        p.lang.t("pt_cfg.clipboard_history_title"),
        p.lang.t("pt_cfg.clipboard_history_desc"),
        pt.clipboard_history,
        ControlAction::TogglePtClipboardHistory,
        controls,
    );
    group_toggle_row_new(
        &mut grp,
        p,
        y,
        "pt.quick_look",
        p.lang.t("pt_cfg.quick_look_title"),
        p.lang.t("pt_cfg.quick_look_desc"),
        pt.quick_look,
        ControlAction::TogglePtQuickLook,
        controls,
    );
    group_toggle_row_new(
        &mut grp,
        p,
        y,
        "pt.center_window",
        p.lang.t("pt_cfg.center_window_title"),
        p.lang.t("pt_cfg.center_window_desc"),
        pt.center_window,
        ControlAction::TogglePtCenterWindow,
        controls,
    );
    grp.end(p, y);

    let _ = p.note_setting_y("pt.clear_clipboard", *y);
    button_row(
        p,
        y,
        &[(
            p.lang.t("spot.cmd_clear_clipboard"),
            ControlAction::ClearClipboardHistory,
            ButtonVariant::Danger,
        )],
        controls,
    );
}

// ── 10. Notifications & Privacy ──────────────────────────────────────────────────────────────

fn render_notifications_privacy(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let cfg = &p.st.config;
    let th = toggle_row_h(p.tokens);

    section_heading(p, y, p.lang.t("cal.notifications_title"));
    let bridge_status_h = if cfg.notifications.windows_bridge_enabled {
        info_row_h(p.tokens)
    } else {
        0.0
    };
    let mut g1 = InsetGroup::begin(p, *y, th * 10.0 + bridge_status_h);
    group_toggle_row(
        &mut g1,
        p,
        y,
        "notif.enabled",
        p.lang.t("notif.enable"),
        p.lang.t("notif.enable_desc"),
        cfg.notifications.enabled,
        ControlAction::ToggleNotifications,
        controls,
    );
    group_toggle_row(
        &mut g1,
        p,
        y,
        "notif.updates",
        p.lang.t("notif.updates"),
        p.lang.t("notif.updates_desc"),
        cfg.notifications.update_notifications,
        ControlAction::ToggleUpdateNotifs,
        controls,
    );
    group_toggle_row(
        &mut g1,
        p,
        y,
        "notif.media",
        p.lang.t("notif.media"),
        p.lang.t("notif.media_desc"),
        cfg.notifications.media_toast,
        ControlAction::ToggleMediaToast,
        controls,
    );
    group_toggle_row(
        &mut g1,
        p,
        y,
        "notif.battery",
        p.lang.t("notif.battery"),
        p.lang.t("notif.battery_desc"),
        cfg.notifications.battery_alerts,
        ControlAction::ToggleBatteryAlerts,
        controls,
    );
    group_toggle_row(
        &mut g1,
        p,
        y,
        "notif.sounds",
        p.lang.t("notif.sounds"),
        p.lang.t("notif.sounds_desc"),
        cfg.notifications.sounds_enabled,
        ControlAction::ToggleSounds,
        controls,
    );
    group_toggle_row(
        &mut g1,
        p,
        y,
        "notif.bridge_enable",
        p.lang.t("notif.bridge_enable"),
        p.lang.t("notif.bridge_desc"),
        cfg.notifications.windows_bridge_enabled,
        ControlAction::ToggleWinNotifBridge,
        controls,
    );
    if cfg.notifications.windows_bridge_enabled {
        let status = glass_win_shell::current_notification_bridge_status();
        let (label, ok) = match status {
            glass_win_shell::NotificationBridgeStatus::ActivePortable { count } => (
                format!("{} ({count})", p.lang.t("notif.bridge_active_portable")),
                true,
            ),
            glass_win_shell::NotificationBridgeStatus::Active { count } => {
                (format!("WinRT ({count})"), true)
            }
            glass_win_shell::NotificationBridgeStatus::AccessDenied => {
                ("Access denied".to_string(), false)
            }
            glass_win_shell::NotificationBridgeStatus::Error(e) => (e, false),
            glass_win_shell::NotificationBridgeStatus::Disabled
            | glass_win_shell::NotificationBridgeStatus::UnavailableUnpackaged => {
                (p.lang.t("notif.bridge_active_portable").to_string(), true)
            }
        };
        group_info_row(
            &mut g1,
            p,
            y,
            None,
            p.lang.t("notif.bridge_enable"),
            &label,
            ok,
            false,
        );
    }
    group_toggle_row(
        &mut g1,
        p,
        y,
        "notif.bridge_banners",
        p.lang.t("notif.bridge_banners"),
        p.lang.t("notif.bridge_banners_desc"),
        cfg.notifications.show_windows_banners,
        ControlAction::ToggleWinNotifBanners,
        controls,
    );
    group_toggle_row_new(
        &mut g1,
        p,
        y,
        "layout.flash_enable",
        p.lang.t("layout.flash_enable"),
        p.lang.t("layout.flash_desc"),
        cfg.notifications.layout_flash_enabled,
        ControlAction::ToggleLayoutFlash,
        controls,
    );
    group_toggle_row(
        &mut g1,
        p,
        y,
        "layout.always_on_top",
        p.lang.t("layout.always_on_top"),
        p.lang.t("layout.always_on_top_desc"),
        cfg.notifications.layout_always_on_top,
        ControlAction::ToggleLayoutAlwaysOnTop,
        controls,
    );
    let pos_row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + th,
    };
    let jumped_pos = p.note_setting_y("notif.banner_pos", *y);
    g1.divider_if_needed(p, *y);
    if p.is_visible(pos_row) {
        let hovered = p.is_hovered(pos_row);
        g1.draw_row_highlight(p, pos_row, hovered, jumped_pos, false);
        let slot = draw_settings_row(
            &p.st.surface,
            pos_row,
            p.lang.t("notif.banner_pos"),
            None,
            232.0,
            ControlState::normal(),
            p.tokens,
            1.0,
            p.rtl,
        );
        let dd_r = D2D_RECT_F {
            left: slot.left,
            top: pos_row.top + (th - p.tokens.metrics.input_height) * 0.5,
            right: slot.right,
            bottom: pos_row.top + (th + p.tokens.metrics.input_height) * 0.5,
        };
        draw_dropdown(
            &p.st.surface,
            dd_r,
            p.lang.t(cfg.notifications.banner_position.i18n_key()),
            false,
            ControlState {
                hovered,
                pressed: p.is_pressed(pos_row),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        if pos_row.bottom > CONTENT_TOP && pos_row.top < p.view_bottom {
            controls.push(HitControl {
                rect: clip_ctrl_rect(pos_row, p.view_bottom),
                action: ControlAction::OpenNotifBannerPosPicker,
                focusable: true,
            });
        }
    }
    *y += th;
    g1.end(p, y);

    let id_avail = glass_win_shell::is_user_notification_listener_available();
    button_row(
        p,
        y,
        &[
            (
                if id_avail {
                    p.lang.t("notif.identity_unregister")
                } else {
                    p.lang.t("notif.identity_register")
                },
                if id_avail {
                    ControlAction::UnregisterNotifIdentity
                } else {
                    ControlAction::RegisterNotifIdentity
                },
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("notif.open_win_settings"),
                ControlAction::OpenWinNotifSettings,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );

    section_heading(p, y, p.lang.t("priv.section"));
    let ll = cfg.privacy.log_level;
    let mut g2 = InsetGroup::begin(
        p,
        *y,
        info_row_h(p.tokens) + labeled_seg_row_h(p.tokens) + th,
    );
    group_info_row(
        &mut g2,
        p,
        y,
        None,
        p.lang.t("priv.zero_telemetry"),
        p.lang.t("priv.zero_telemetry_desc"),
        true,
        false,
    );
    group_segmented_row(
        &mut g2,
        p,
        y,
        Some("priv.log_level"),
        Some(p.lang.t("priv.log_level")),
        &[
            (
                p.lang.t("log.off"),
                ll == LogLevel::Off,
                ControlAction::SetLogLevel(LogLevel::Off),
            ),
            (
                p.lang.t("log.error"),
                ll == LogLevel::Error,
                ControlAction::SetLogLevel(LogLevel::Error),
            ),
            (
                p.lang.t("log.warn"),
                ll == LogLevel::Warn,
                ControlAction::SetLogLevel(LogLevel::Warn),
            ),
            (
                p.lang.t("log.info"),
                ll == LogLevel::Info,
                ControlAction::SetLogLevel(LogLevel::Info),
            ),
            (
                p.lang.t("log.debug"),
                ll == LogLevel::Debug,
                ControlAction::SetLogLevel(LogLevel::Debug),
            ),
        ],
        controls,
    );
    group_toggle_row(
        &mut g2,
        p,
        y,
        "priv.diag_mode",
        p.lang.t("priv.diag_mode"),
        p.lang.t("priv.diag_mode_desc"),
        cfg.privacy.diagnostic_mode,
        ControlAction::ToggleDiagnosticMode,
        controls,
    );
    g2.end(p, y);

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

// ── 11. Backup & Restore ─────────────────────────────────────────────────────────────────────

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
            (
                p.lang.t("backup.export_zip"),
                ControlAction::ExportBackupZip,
                ButtonVariant::Primary,
            ),
            (
                p.lang.t("backup.import_zip"),
                ControlAction::ImportBackupFile,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );

    section_heading(p, y, p.lang.t("bak.scope"));
    let rc = p.st.restore_category;
    let mut g_scope = InsetGroup::begin(p, *y, seg_inset_row_h(p.tokens));
    group_segmented_row(
        &mut g_scope,
        p,
        y,
        Some("bak.scope"),
        None,
        &[
            (
                p.lang.t("common.all"),
                rc == BackupCategory::All,
                ControlAction::SetRestoreCategory(BackupCategory::All),
            ),
            (
                p.lang.t("tab.appearance"),
                rc == BackupCategory::Appearance,
                ControlAction::SetRestoreCategory(BackupCategory::Appearance),
            ),
            (
                p.lang.t("set.dock_and_bar"),
                rc == BackupCategory::DockAndTopBar,
                ControlAction::SetRestoreCategory(BackupCategory::DockAndTopBar),
            ),
            (
                p.lang.t("bak.perf_tools"),
                rc == BackupCategory::PerformanceAndPowerTools,
                ControlAction::SetRestoreCategory(BackupCategory::PerformanceAndPowerTools),
            ),
        ],
        controls,
    );
    g_scope.end(p, y);

    section_heading(p, y, p.lang.t("set.sec_backup_files"));
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let mut g_bak = InsetGroup::begin(p, *y, toggle_row_h(p.tokens) + slider_row_h(p.tokens));
    group_toggle_row(
        &mut g_bak,
        p,
        y,
        "bak.auto_update",
        p.lang.t("bak.auto_before_update"),
        p.lang.t("bak.auto_before_update_desc"),
        cfg.backup.auto_backup_before_update,
        ControlAction::ToggleAutoBackupBeforeUpdate,
        controls,
    );
    group_slider_row(
        &mut g_bak,
        p,
        y,
        "bak.retention",
        p.lang.t("bak.retention"),
        p.lang.t("bak.retention_desc"),
        SliderKind::BackupRetention,
        cfg,
        bat,
        sliders,
    );
    g_bak.end(p, y);

    let bdir = active_backups_dir(&p.st.config);
    let _ = p.note_setting_y("bak.create_now", *y);
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("bak.create_now"),
                ControlAction::CreateQuickBackup,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("bak.open_folder"),
                ControlAction::OpenBackupsDir,
                ButtonVariant::Secondary,
            ),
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
            draw_inset_group(&p.st.surface, empty_r, p.tokens, 1.0);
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
        let items: Vec<_> = p.st.local_backups.iter().take(8).cloned().collect();
        let row_h = backup_row_h(p.tokens);
        let pad = p.tokens.metrics.card_padding;
        let mut list_grp = InsetGroup::begin(p, *y, row_h * items.len() as f32);
        for b in items {
            let row = D2D_RECT_F {
                left: p.cx0,
                top: *y,
                right: p.cx1,
                bottom: *y + row_h,
            };
            list_grp.divider_if_needed(p, *y);
            if p.is_visible(row) {
                let hovered = p.is_hovered(row);
                list_grp.draw_row_highlight(p, row, hovered, false, false);

                let btn_h = 28.0_f32;
                let btn_y = row.top + (row_h - btn_h) * 0.5;
                let del_w = 76.0_f32;
                let rst_w = 82.0_f32;
                let gap = 6.0_f32;
                let (text_r, rst_r, del_r) = if p.rtl {
                    let dr = D2D_RECT_F {
                        left: row.left + pad,
                        top: btn_y,
                        right: row.left + pad + del_w,
                        bottom: btn_y + btn_h,
                    };
                    let rr = D2D_RECT_F {
                        left: dr.right + gap,
                        top: btn_y,
                        right: dr.right + gap + rst_w,
                        bottom: btn_y + btn_h,
                    };
                    let tr = D2D_RECT_F {
                        left: rr.right + 12.0,
                        top: row.top + 6.0,
                        right: row.right - pad,
                        bottom: row.bottom - 6.0,
                    };
                    (tr, rr, dr)
                } else {
                    let dr = D2D_RECT_F {
                        left: row.right - pad - del_w,
                        top: btn_y,
                        right: row.right - pad,
                        bottom: btn_y + btn_h,
                    };
                    let rr = D2D_RECT_F {
                        left: dr.left - gap - rst_w,
                        top: btn_y,
                        right: dr.left - gap,
                        bottom: btn_y + btn_h,
                    };
                    let tr = D2D_RECT_F {
                        left: row.left + pad,
                        top: row.top + 6.0,
                        right: rr.left - 12.0,
                        bottom: row.bottom - 6.0,
                    };
                    (tr, rr, dr)
                };

                let mid_y = (text_r.top + text_r.bottom) * 0.5;
                draw_text_line(
                    p.st,
                    &b.file_name,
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
                draw_mono_line(
                    p.st,
                    &sub,
                    p.tokens.typography.caption,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    p.rtl,
                    D2D_RECT_F {
                        top: mid_y,
                        ..text_r
                    },
                    p.tokens.text_secondary,
                );

                draw_button(
                    &p.st.surface,
                    rst_r,
                    p.lang.t("common.restore"),
                    ButtonVariant::Secondary,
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
                        action: ControlAction::RestoreLocalBackup(b.path.clone()),
                        focusable: true,
                    });
                }
                draw_button(
                    &p.st.surface,
                    del_r,
                    p.lang.t("common.delete"),
                    ButtonVariant::Danger,
                    ControlState {
                        hovered: p.is_hovered(del_r),
                        focused: p.is_ctrl_focused(controls.len()),
                        ..ControlState::normal()
                    },
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                if del_r.bottom > CONTENT_TOP && del_r.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: clip_ctrl_rect(del_r, p.view_bottom),
                        action: ControlAction::DeleteLocalBackup(b.path),
                        focusable: true,
                    });
                }
            }
            *y += row_h;
        }
        list_grp.end(p, y);
    }
}

// ── 12. System Footprint & Cleanup ───────────────────────────────────────────────────────────

fn measure_badge_w(p: &PageCtx, text: &str) -> f32 {
    let text_w =
        p.st.cached_font(
            p.tokens.typography.badge,
            FontWeight::SemiBold,
            TextAlign::Center,
            p.rtl,
        )
        .map(|fmt| p.st.surface.measure_text_width(text, &fmt))
        .unwrap_or_else(|| text.chars().count() as f32 * 6.4);
    (text_w + 14.0).clamp(40.0, 140.0)
}

fn render_footprint_cleanup(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let mut sum_grp = InsetGroup::begin(p, *y, info_row_h(p.tokens));
    group_info_row(
        &mut sum_grp,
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
        false,
    );
    sum_grp.end(p, y);

    let entries = p.st.manifest.entries.clone();
    if !entries.is_empty() {
        let row_h = footprint_row_h(p.tokens);
        let pad = p.tokens.metrics.card_padding;
        let mut fp_grp = InsetGroup::begin(p, *y, row_h * entries.len() as f32);

        for entry in entries {
            let row = D2D_RECT_F {
                left: p.cx0,
                top: *y,
                right: p.cx1,
                bottom: *y + row_h,
            };
            fp_grp.divider_if_needed(p, *y);
            if p.is_visible(row) {
                let own_lbl = match entry.ownership {
                    OwnershipStatus::ConfirmedOwned => p.lang.t("fp.owned"),
                    OwnershipStatus::DetectedLegacy => p.lang.t("fp.legacy"),
                };
                let own_tone = match entry.ownership {
                    OwnershipStatus::ConfirmedOwned => StatusTone::Accent,
                    OwnershipStatus::DetectedLegacy => StatusTone::Warning,
                };
                let req_lbl = if entry.required {
                    p.lang.t("fp.required")
                } else if entry.user_enabled {
                    p.lang.t("fp.opt_enabled")
                } else {
                    p.lang.t("fp.opt_inactive")
                };
                let (sz_str, sz_tone) = if entry.size_bytes > 0 {
                    (
                        format!("{:.1} KB", entry.size_bytes as f64 / 1024.0),
                        StatusTone::Success,
                    )
                } else if entry.exists {
                    (p.lang.t("set.active").to_string(), StatusTone::Success)
                } else {
                    (p.lang.t("set.not_present").to_string(), StatusTone::Neutral)
                };

                // Measure & place neat mini-badges on the trailing edge (no raw [...] brackets!)
                let badges: [(&str, StatusTone); 3] = [
                    (own_lbl, own_tone),
                    (req_lbl, StatusTone::Neutral),
                    (sz_str.as_str(), sz_tone),
                ];
                let badge_h = 18.0_f32;
                let badge_top = *y + 8.0;
                let badge_gap = 5.0_f32;
                let title_top = *y + 7.0;
                let title_bot = *y + 27.0;

                let title_r = if p.rtl {
                    let mut bx = p.cx0 + pad;
                    let max_bx = p.cx0 + (p.cx1 - p.cx0) * 0.58;
                    for (lbl, tone) in badges.iter().rev() {
                        let bw = measure_badge_w(p, lbl);
                        if bx + bw > max_bx {
                            break;
                        }
                        let br = D2D_RECT_F {
                            left: bx,
                            top: badge_top,
                            right: bx + bw,
                            bottom: badge_top + badge_h,
                        };
                        draw_mini_badge(&p.st.surface, br, lbl, *tone, p.tokens, 1.0, p.rtl);
                        bx += bw + badge_gap;
                    }
                    D2D_RECT_F {
                        left: bx + 6.0,
                        top: title_top,
                        right: p.cx1 - pad,
                        bottom: title_bot,
                    }
                } else {
                    let mut bx = p.cx1 - pad;
                    let min_bx = p.cx0 + (p.cx1 - p.cx0) * 0.42;
                    for (lbl, tone) in badges.iter().rev() {
                        let bw = measure_badge_w(p, lbl);
                        if bx - bw < min_bx {
                            break;
                        }
                        let br = D2D_RECT_F {
                            left: bx - bw,
                            top: badge_top,
                            right: bx,
                            bottom: badge_top + badge_h,
                        };
                        draw_mini_badge(&p.st.surface, br, lbl, *tone, p.tokens, 1.0, p.rtl);
                        bx -= bw + badge_gap;
                    }
                    D2D_RECT_F {
                        left: p.cx0 + pad,
                        top: title_top,
                        right: (bx - 6.0).max(p.cx0 + pad + 40.0),
                        bottom: title_bot,
                    }
                };

                draw_text_line(
                    p.st,
                    &entry.name,
                    p.tokens.typography.body,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    p.rtl,
                    title_r,
                    p.tokens.text,
                );
                // Muted monospace file/registry path
                draw_mono_line(
                    p.st,
                    &entry.location,
                    p.tokens.typography.caption,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    false,
                    D2D_RECT_F {
                        left: p.cx0 + pad,
                        top: *y + 28.0,
                        right: p.cx1 - pad,
                        bottom: *y + 44.0,
                    },
                    p.tokens.text_secondary,
                );
                // Purpose subtitle
                draw_text_line(
                    p.st,
                    &entry.purpose,
                    p.tokens.typography.caption,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    p.rtl,
                    D2D_RECT_F {
                        left: p.cx0 + pad,
                        top: *y + 44.0,
                        right: p.cx1 - pad,
                        bottom: *y + row_h - 4.0,
                    },
                    p.tokens.text_secondary,
                );
            }
            *y += row_h;
        }
        fp_grp.end(p, y);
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
            (
                p.lang.t("fp.clear_cache"),
                ControlAction::ClearCache,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("fp.clear_logs"),
                ControlAction::ClearLogs,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("fp.clear_updates"),
                ControlAction::ClearUpdates,
                ButtonVariant::Secondary,
            ),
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

// ── 13. Updates & About ──────────────────────────────────────────────────────────────────────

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
        UpdateUiStatus::Result(UpdateCheckResult::OfflineOrError(e)) | UpdateUiStatus::Error(e) => {
            e.clone()
        }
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
                "SHA-256 + ECDSA P-256 OK"
            } else if staged.sha256_verified {
                "SHA-256 OK"
            } else {
                "—"
            };
            format!("v{} ({sig_lbl})", staged.version)
        }
    };

    let verify_badge = if has_release_signing_public_key() {
        p.lang.t("upd.verification_signed")
    } else {
        p.lang.t("upd.verification_sha256")
    };

    let sub_info = if let Some(rel) = &p.st.latest_release {
        let size_mb = rel
            .portable_asset
            .as_ref()
            .map(|a| format!("{:.1} MB", a.size as f64 / 1_048_576.0))
            .unwrap_or_else(|| "—".into());
        format!(
            "{}  •  {}  •  {}",
            if rel.published_at.is_empty() {
                "—"
            } else {
                &rel.published_at
            },
            size_mb,
            verify_badge
        )
    } else {
        format!(
            "{}: {:?}  •  {}",
            p.lang.t("upd.channel"),
            p.st.config.updates.channel,
            verify_badge
        )
    };

    let ch = p.st.config.updates.channel;
    let upd_grp_h = info_row_h(p.tokens) + labeled_seg_row_h(p.tokens) + toggle_row_h(p.tokens);
    let mut upd_grp = InsetGroup::begin(p, *y, upd_grp_h);
    group_info_row(
        &mut upd_grp,
        p,
        y,
        None,
        &status_title,
        &sub_info,
        true,
        false,
    );
    group_segmented_row(
        &mut upd_grp,
        p,
        y,
        Some("upd.channel"),
        Some(p.lang.t("upd.channel")),
        &[
            (
                p.lang.t("set.stable_channel"),
                ch == UpdateChannel::Stable,
                ControlAction::SetUpdateChannel(UpdateChannel::Stable),
            ),
            (
                p.lang.t("set.beta_channel"),
                ch == UpdateChannel::Beta,
                ControlAction::SetUpdateChannel(UpdateChannel::Beta),
            ),
        ],
        controls,
    );
    group_toggle_row(
        &mut upd_grp,
        p,
        y,
        "upd.auto_checks",
        p.lang.t("upd.auto_checks"),
        p.lang.t("upd.auto_checks_desc"),
        p.st.config.updates.auto_check,
        ControlAction::ToggleAutoCheckUpdates,
        controls,
    );
    upd_grp.end(p, y);

    match &p.st.update_status {
        UpdateUiStatus::Checking => {
            let prog_r = D2D_RECT_F {
                left: (p.cx0 + p.cx1) * 0.5 - 12.0,
                top: *y,
                right: (p.cx0 + p.cx1) * 0.5 + 12.0,
                bottom: *y + 24.0,
            };
            if p.is_visible(prog_r) {
                draw_progress_indicator(
                    &p.st.surface,
                    prog_r,
                    None,
                    p.st.upd_spinner_phase,
                    p.tokens,
                    1.0,
                );
            }
            *y += 30.0;
        }
        UpdateUiStatus::Downloading { total, .. } if *total > 0 => {
            let frac = p.st.upd_progress_spring.value.clamp(0.0, 1.0);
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
        UpdateUiStatus::Downloading { .. } => {
            let prog_r = D2D_RECT_F {
                left: p.cx0,
                top: *y + 2.0,
                right: p.cx1,
                bottom: *y + 8.0,
            };
            if p.is_visible(prog_r) {
                let track_w = (prog_r.right - prog_r.left).max(1.0);
                let h = (prog_r.bottom - prog_r.top).max(4.0);
                let seg_w = (track_w * 0.28).max(36.0);
                let t = (p.st.upd_spinner_phase / std::f32::consts::TAU).clamp(0.0, 1.0);
                let slide = 0.5 - 0.5 * (t * std::f32::consts::TAU).cos();
                let seg_left = prog_r.left + (track_w - seg_w) * slide;
                let seg_r = D2D_RECT_F {
                    left: seg_left,
                    top: prog_r.top,
                    right: seg_left + seg_w,
                    bottom: prog_r.bottom,
                };
                let r = h * 0.5;
                unsafe {
                    if let Ok(tb) = p.st.surface.get_or_create_brush(p.tokens.surface_idle) {
                        p.st.surface.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: prog_r,
                                radiusX: r,
                                radiusY: r,
                            },
                            &tb,
                        );
                    }
                    if let Ok(ab) = p.st.surface.get_or_create_brush(p.tokens.accent) {
                        p.st.surface.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: seg_r,
                                radiusX: r,
                                radiusY: r,
                            },
                            &ab,
                        );
                    }
                }
            }
            *y += 16.0;
        }
        UpdateUiStatus::ReadyToInstall(_) => {
            let badge_txt = p.lang.t("upd.ready");
            let bw = measure_badge_w(p, badge_txt);
            let badge_r = if p.rtl {
                D2D_RECT_F {
                    left: p.cx1 - bw,
                    top: *y,
                    right: p.cx1,
                    bottom: *y + 20.0,
                }
            } else {
                D2D_RECT_F {
                    left: p.cx0,
                    top: *y,
                    right: p.cx0 + bw,
                    bottom: *y + 20.0,
                }
            };
            if p.is_visible(badge_r) {
                let enter_a = p.st.upd_card_enter_spring.value.clamp(0.0, 1.0);
                draw_mini_badge(
                    &p.st.surface,
                    badge_r,
                    badge_txt,
                    StatusTone::Success,
                    p.tokens,
                    enter_a,
                    p.rtl,
                );
            }
            *y += 28.0;
        }
        _ => {}
    }

    let _ = p.note_setting_y("upd.check_now", *y);
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("updates.check_now"),
                ControlAction::CheckForUpdates,
                ButtonVariant::Primary,
            ),
            (
                p.lang.t("upd.open_releases"),
                ControlAction::OpenGitHubReleases,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("upd.changelog"),
                ControlAction::OpenChangelog,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );

    if let Some(rel) = p.st.latest_release.clone() {
        let enter_p = p.st.upd_card_enter_spring.value.clamp(0.0, 1.0);
        *y += (1.0 - enter_p) * 6.0;
        let preview_lines: Vec<&str> = rel
            .notes
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .take(3)
            .collect();
        if !preview_lines.is_empty() {
            let notes_title = format!("{} — v{}", p.lang.t("upd.release_notes"), rel.version);
            let notes_preview = preview_lines.join("  •  ");
            let mut notes_grp = InsetGroup::begin(p, *y, info_row_h(p.tokens));
            group_info_row(
                &mut notes_grp,
                p,
                y,
                None,
                &notes_title,
                &notes_preview,
                false,
                false,
            );
            notes_grp.end(p, y);
        }
        let primary_upd_lbl = if matches!(p.st.update_status, UpdateUiStatus::ReadyToInstall(_)) {
            p.lang.t("upd.restart_install")
        } else {
            p.lang.t("updates.download_install")
        };
        button_row(
            p,
            y,
            &[
                (
                    primary_upd_lbl,
                    ControlAction::DownloadAndStageUpdate,
                    ButtonVariant::Primary,
                ),
                (
                    p.lang.t("upd.skip_version"),
                    ControlAction::SkipLatestVersion,
                    ButtonVariant::Secondary,
                ),
            ],
            controls,
        );
    }

    section_heading(p, y, p.lang.t("upd.history"));
    if p.st.update_history.is_empty() {
        let mut empty_grp = InsetGroup::begin(p, *y, info_row_h(p.tokens));
        group_info_row(
            &mut empty_grp,
            p,
            y,
            None,
            p.lang.t("upd.no_history"),
            GITHUB_REPO_URL,
            false,
            true,
        );
        empty_grp.end(p, y);
    } else {
        let hist: Vec<_> = p.st.update_history.iter().take(6).cloned().collect();
        let row_h = info_row_h(p.tokens);
        let pad = p.tokens.metrics.card_padding;
        let mut h_grp = InsetGroup::begin(p, *y, row_h * hist.len() as f32);
        for h in hist {
            let row = D2D_RECT_F {
                left: p.cx0,
                top: *y,
                right: p.cx1,
                bottom: *y + row_h,
            };
            h_grp.divider_if_needed(p, *y);
            if p.is_visible(row) {
                let bw = measure_badge_w(p, &h.status);
                let badge_h = 18.0_f32;
                let (title_r, badge_r) = if p.rtl {
                    (
                        D2D_RECT_F {
                            left: p.cx0 + pad + bw + 8.0,
                            top: *y + 6.0,
                            right: p.cx1 - pad,
                            bottom: *y + row_h * 0.5 + 1.0,
                        },
                        D2D_RECT_F {
                            left: p.cx0 + pad,
                            top: *y + 7.0,
                            right: p.cx0 + pad + bw,
                            bottom: *y + 7.0 + badge_h,
                        },
                    )
                } else {
                    (
                        D2D_RECT_F {
                            left: p.cx0 + pad,
                            top: *y + 6.0,
                            right: p.cx1 - pad - bw - 8.0,
                            bottom: *y + row_h * 0.5 + 1.0,
                        },
                        D2D_RECT_F {
                            left: p.cx1 - pad - bw,
                            top: *y + 7.0,
                            right: p.cx1 - pad,
                            bottom: *y + 7.0 + badge_h,
                        },
                    )
                };
                draw_text_line(
                    p.st,
                    &format!("v{} → v{}", h.from_version, h.to_version),
                    p.tokens.typography.body,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    p.rtl,
                    title_r,
                    p.tokens.text,
                );
                let tone = if h.status.eq_ignore_ascii_case("ok")
                    || h.status.eq_ignore_ascii_case("applied")
                    || h.status.eq_ignore_ascii_case("installed")
                {
                    StatusTone::Success
                } else {
                    StatusTone::Neutral
                };
                draw_mini_badge(
                    &p.st.surface,
                    badge_r,
                    &h.status,
                    tone,
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                draw_text_line(
                    p.st,
                    &h.notes,
                    p.tokens.typography.secondary,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    p.rtl,
                    D2D_RECT_F {
                        left: p.cx0 + pad,
                        top: *y + row_h * 0.5,
                        right: p.cx1 - pad,
                        bottom: *y + row_h - 6.0,
                    },
                    p.tokens.text_secondary,
                );
            }
            *y += row_h;
        }
        h_grp.end(p, y);
    }

    section_heading(p, y, p.lang.t("upd.sec_community"));
    let _ = p.note_setting_y("upd.report_bug", *y);
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("upd.report_bug"),
                ControlAction::ReportBug,
                ButtonVariant::Primary,
            ),
            (
                p.lang.t("spot.cmd_diagnostics"),
                ControlAction::ExportDiagnostics,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );
    let _ = p.note_setting_y("upd.feedback", *y);
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("upd.request_feature"),
                ControlAction::RequestFeature,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("upd.discussions"),
                ControlAction::OpenDiscussions,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );

    section_heading(p, y, p.lang.t("set.sec_about"));
    let mut abt_grp = InsetGroup::begin(p, *y, info_row_h(p.tokens));
    group_info_row(
        &mut abt_grp,
        p,
        y,
        None,
        &format!("{APP_NAME} v{APP_VERSION}  •  MIT (2026 leqsiii)"),
        &format!("{GITHUB_REPO_URL}  •  {verify_badge}"),
        false,
        true,
    );
    abt_grp.end(p, y);
}

fn render_whats_new_card(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let hdr_h = 34.0;
    let row_h = 42.0;
    let ver_lbl = format!("v{APP_VERSION}");
    let total_h = hdr_h + CURRENT_HIGHLIGHTS.len() as f32 * row_h;

    section_heading(p, y, p.lang.t("wn.title"));
    let mut grp = InsetGroup::begin(p, *y, total_h);

    // Top action bar: version pill + button to reopen popup
    let hdr_row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + hdr_h,
    };
    if p.is_visible(hdr_row) {
        let ver_w = measure_badge_w(p, &ver_lbl);
        let btn_w = 104.0;
        let (ver_r, btn_r) = if p.rtl {
            (
                D2D_RECT_F {
                    left: hdr_row.right - 14.0 - ver_w,
                    top: hdr_row.top + 8.0,
                    right: hdr_row.right - 14.0,
                    bottom: hdr_row.top + 26.0,
                },
                D2D_RECT_F {
                    left: hdr_row.left + 12.0,
                    top: hdr_row.top + 5.0,
                    right: hdr_row.left + 12.0 + btn_w,
                    bottom: hdr_row.top + 29.0,
                },
            )
        } else {
            (
                D2D_RECT_F {
                    left: hdr_row.left + 14.0,
                    top: hdr_row.top + 8.0,
                    right: hdr_row.left + 14.0 + ver_w,
                    bottom: hdr_row.top + 26.0,
                },
                D2D_RECT_F {
                    left: hdr_row.right - 12.0 - btn_w,
                    top: hdr_row.top + 5.0,
                    right: hdr_row.right - 12.0,
                    bottom: hdr_row.top + 29.0,
                },
            )
        };
        draw_mini_badge(
            &p.st.surface,
            ver_r,
            &ver_lbl,
            StatusTone::Accent,
            p.tokens,
            1.0,
            p.rtl,
        );
        draw_button(
            &p.st.surface,
            btn_r,
            p.lang.t("common.open_verb"),
            ButtonVariant::Secondary,
            ControlState {
                hovered: p.is_hovered(btn_r),
                pressed: p.is_pressed(btn_r),
                focused: p.is_ctrl_focused(controls.len()),
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        if btn_r.bottom > CONTENT_TOP && btn_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: clip_ctrl_rect(btn_r, p.view_bottom),
                action: ControlAction::OpenWhatsNewPopup,
                focusable: true,
            });
        }
    }
    *y += hdr_h;
    // Register header row with `grp` so the first highlight row gets a clean inset divider.
    grp.divider_if_needed(p, hdr_row.top);

    for item in CURRENT_HIGHLIGHTS {
        let row = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + row_h,
        };
        grp.divider_if_needed(p, *y);
        if p.is_visible(row) {
            let hov = p.is_hovered(row);
            let focused = p.is_ctrl_focused(controls.len());
            grp.draw_row_highlight(p, row, hov || p.is_pressed(row), false, false);
            if focused {
                draw_focus_ring(
                    &p.st.surface,
                    D2D_RECT_F {
                        left: row.left + 3.0,
                        top: row.top + 2.0,
                        right: row.right - 3.0,
                        bottom: row.bottom - 2.0,
                    },
                    p.tokens.radii.sm,
                    p.tokens,
                    1.0,
                );
            }
            let pad = 14.0;
            draw_text_line(
                p.st,
                p.lang.t(item.title_key),
                p.tokens.typography.secondary,
                FontWeight::SemiBold,
                TextAlign::Leading,
                p.rtl,
                D2D_RECT_F {
                    left: row.left + pad,
                    top: row.top + 5.0,
                    right: row.right - pad,
                    bottom: row.top + 22.0,
                },
                p.tokens.text,
            );
            draw_text_line(
                p.st,
                p.lang.t(item.desc_key),
                p.tokens.typography.caption,
                FontWeight::Regular,
                TextAlign::Leading,
                p.rtl,
                D2D_RECT_F {
                    left: row.left + pad,
                    top: row.top + 22.0,
                    right: row.right - pad,
                    bottom: row.bottom - 4.0,
                },
                p.tokens.text_secondary,
            );
            if row.bottom > CONTENT_TOP && row.top < p.view_bottom {
                controls.push(HitControl {
                    rect: clip_ctrl_rect(row, p.view_bottom),
                    action: ControlAction::SelectTab(crate::whats_new_modal::tab_from_id(
                        item.target_tab_id,
                    )),
                    focusable: true,
                });
            }
        }
        *y += row_h;
    }
    grp.end(p, y);
}

fn draw_zones_wireframe(p: &PageCtx, rect: D2D_RECT_F, zones: &[SpaceZoneRect], active: bool) {
    let w = (rect.right - rect.left - 8.0).max(1.0);
    let h = (rect.bottom - rect.top - 8.0).max(1.0);
    let pad = 1.5_f32;
    unsafe {
        let ctx = &p.st.surface.d2d_ctx;
        if let Ok(bg) = p.st.surface.get_or_create_brush(p.tokens.surface_idle) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: p.tokens.radii.sm,
                    radiusY: p.tokens.radii.sm,
                },
                &bg,
            );
        }
        for z in zones {
            let sr = D2D_RECT_F {
                left: rect.left + 4.0 + z.x * w + pad,
                top: rect.top + 4.0 + z.y * h + pad,
                right: (rect.left + 4.0 + (z.x + z.w) * w - pad)
                    .max(rect.left + 4.0 + z.x * w + 4.0),
                bottom: (rect.top + 4.0 + (z.y + z.h) * h - pad)
                    .max(rect.top + 4.0 + z.y * h + 4.0),
            };
            let cell_r = p.tokens.radii.xs;
            let fill_alpha = if active { 1.0 } else { 0.80 };
            if let Ok(fb) =
                p.st.surface
                    .get_or_create_brush(color_with_alpha(p.tokens.accent_soft, fill_alpha))
            {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: sr,
                        radiusX: cell_r,
                        radiusY: cell_r,
                    },
                    &fb,
                );
            }
            let stroke_alpha = if active { 0.98 } else { 0.70 };
            if let Ok(sb) =
                p.st.surface
                    .get_or_create_brush(color_with_alpha(p.tokens.accent, stroke_alpha))
            {
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: sr,
                        radiusX: cell_r,
                        radiusY: cell_r,
                    },
                    &sb,
                    if active { 1.25 } else { 0.9 },
                    None,
                );
            }
        }
        draw_specular_rim(
            &p.st.surface,
            rect,
            p.tokens.radii.sm,
            p.tokens,
            if active { 0.72 } else { 0.45 },
        );
    }
}

fn render_spaces(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let _ = p.note_setting_y("spaces.title", *y);

    let active_tpl_id = p.st.spaces_store.active_snap_template().map(|t| t.id);

    // Top action bar: Edit Grid on Desktop + Save Current Layout + (i) How-to-Use toggle
    let bar_h = 34.0;
    let info_sz = 32.0;
    let gap_bar = 8.0;
    let avail_w = (p.cx1 - p.cx0 - info_sz - gap_bar * 2.0).max(200.0);
    let edit_w = (avail_w * 0.52).clamp(130.0, 232.0);
    let save_w = (avail_w - edit_w).clamp(100.0, 220.0);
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
        if edit_r.bottom > CONTENT_TOP && edit_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: clip_ctrl_rect(edit_r, p.view_bottom),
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
        if save_r.bottom > CONTENT_TOP && save_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: clip_ctrl_rect(save_r, p.view_bottom),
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
        if info_r.bottom > CONTENT_TOP && info_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: clip_ctrl_rect(info_r, p.view_bottom),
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
    let new_w = 136.0;
    let rst_w = 152.0;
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
        if new_r.bottom > CONTENT_TOP && new_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: clip_ctrl_rect(new_r, p.view_bottom),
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
        if rst_r.bottom > CONTENT_TOP && rst_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: clip_ctrl_rect(rst_r, p.view_bottom),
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
    let tpl_h = 114.0;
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
                    bottom: card.top + 56.0,
                };
                draw_zones_wireframe(p, pv, &tpl.zones, is_active);

                if is_active {
                    let badge_txt = p.lang.t("spaces.active_badge");
                    let bx = if p.rtl {
                        card.left + 8.0
                    } else {
                        card.right - 56.0
                    };
                    draw_mini_badge(
                        &p.st.surface,
                        D2D_RECT_F {
                            left: bx,
                            top: card.top + 6.0,
                            right: bx + 48.0,
                            bottom: card.top + 22.0,
                        },
                        badge_txt,
                        StatusTone::Accent,
                        p.tokens,
                        1.0,
                        p.rtl,
                    );
                }

                draw_text_line(
                    p.st,
                    &tpl.name,
                    p.tokens.typography.caption,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    p.rtl,
                    D2D_RECT_F {
                        left: card.left + 8.0,
                        top: card.top + 60.0,
                        right: card.right - 8.0,
                        bottom: card.top + 78.0,
                    },
                    if is_active || hov {
                        p.tokens.accent
                    } else {
                        p.tokens.text
                    },
                );
                if select_area.bottom > CONTENT_TOP && select_area.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: clip_ctrl_rect(select_area, p.view_bottom),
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
                if eb_r.bottom > CONTENT_TOP && eb_r.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: clip_ctrl_rect(eb_r, p.view_bottom),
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
                if pb_r.bottom > CONTENT_TOP && pb_r.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: clip_ctrl_rect(pb_r, p.view_bottom),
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
                    if db_r.bottom > CONTENT_TOP && db_r.top < p.view_bottom {
                        controls.push(HitControl {
                            rect: clip_ctrl_rect(db_r, p.view_bottom),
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
                    72.0,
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
                    if br.bottom > CONTENT_TOP && br.top < p.view_bottom {
                        controls.push(HitControl {
                            rect: clip_ctrl_rect(br, p.view_bottom),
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
