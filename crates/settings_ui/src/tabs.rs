//! Redesigned Settings Center category pages and live search results in
//! macOS-style Inset Grouped Lists, rendered natively on
//! Direct3D 11 + Direct2D + DirectComposition via `glass_gfx::DesignTokens`.

use crate::model::{
    ControlAction, DockVisibility, FocusTarget, HitControl, SettingsState, SettingsTab, SliderKind,
    SliderTrack, TopBarStyle, UpdateUiStatus, WallpaperFilter,
};
use glass_core::footprint::{FootprintEntry, OwnershipStatus};
use glass_core::meta::{has_release_signing_public_key, APP_NAME, APP_VERSION};
use glass_core::paths;
use glass_core::updater::UpdateCheckResult;
use glass_core::IslandScreen;
use glass_core::WinKeyTarget;
use glass_core::{
    resolve_dock_monitor_index, resolve_topbar_primary_index, topbar_split_screens,
    topbar_zone_mask, SplitCenter,
};
use glass_core::{
    AppConfig, BatteryDisplayMode, BeatRimIntensity, ChromaticEdgeMode, CornerPreset,
    DockGlintStyle, DockMonitorMode, GlassIslandMode, GlassPreset, LogLevel, ModuleVisibility,
    PerformanceProfile, SemanticBadgeTone, SpaceZoneRect, SurfaceRole, ThemeMode, TopBarModuleId,
    TopBarMonitorMode, UiDensity, UiLang, UpdateChannel, VisualizerPalette, WallpaperFit,
    WallpaperMode, CURRENT_HIGHLIGHTS, WALLPAPER_SLIDESHOW_INTERVALS,
};
use glass_gfx::{
    color_with_alpha, draw_button, draw_dropdown, draw_empty_state, draw_focus_ring,
    draw_inset_group, draw_inset_row_divider, draw_keycap_badge, draw_mini_badge,
    draw_progress_indicator, draw_section_header, draw_segmented_control_edges,
    draw_semantic_badge, draw_settings_row, draw_slider, draw_specular_rim, draw_status_indicator,
    draw_toggle, draw_vec_chevron_right, fitted_segment_edges, whole_line_rect, ButtonVariant,
    ControlState, DesignTokens, FontWeight, StatusTone, TextAlign, ACCENT_PRESETS,
};
use glass_win_shell::appbar::MonitorDescriptor;
use glass_win_shell::requirements::SystemState;
use glass_win_shell::{
    enumerate_monitors, evaluate_readability, has_haptic_touchpad, is_clipboard_paused,
    BatteryDetails, PowerMode, WallpaperColorAnalysis, WallpaperReadability, WallpaperSource,
};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;

mod minis;
mod shell_pages;
mod system_pages;

use minis::{
    corner_tile, draw_hue_swatch, draw_island_live_preview, group_tiles_row, theme_tile,
    tiles_row_h,
};
use shell_pages::{render_displays, render_dock, render_island, render_start_menu, render_topbar};
use system_pages::{
    render_battery, render_general, render_notifications, render_performance, render_powertools,
    render_privacy,
};

/// Width of the sidebar at normal text size: use [`side_w`].
const SIDE_W: f32 = 240.0;
/// The part of `SIDE_W` that holds the page names.
const SIDE_LABEL_W: f32 = 172.0;

/// Width of the sidebar. Larger text widens the column with the page names.
pub(crate) fn side_w(text_scale: f32) -> f32 {
    SIDE_W + (SIDE_LABEL_W * (text_scale - 1.0)).max(0.0).round()
}
pub const HEADER_H: f32 = 50.0;
pub const CONTENT_TOP: f32 = HEADER_H + 14.0;
pub const FOOTER_H: f32 = 58.0;
pub const CONTENT_BOTTOM_PAD: f32 = FOOTER_H + 22.0;

pub struct TabRenderResult {
    pub content_h: f32,
    pub visible_h: f32,
    pub scroll_target_y: Option<f32>,
}

struct PageCtx<'a> {
    st: &'a SettingsState,
    tokens: &'a DesignTokens,
    /// The shell's own glass, for the miniatures: the window around them is opaque.
    glass: &'a DesignTokens,
    lang: UiLang,
    rtl: bool,
    cx0: f32,
    cx1: f32,
    view_top: f32,
    view_bottom: f32,
    ctrl_offset: usize,
    slider_offset: usize,
    focused_target: Option<FocusTarget>,
    scroll_target_y: Option<f32>,
}

impl<'a> PageCtx<'a> {
    fn is_visible(&self, r: D2D_RECT_F) -> bool {
        r.bottom >= self.view_top - 4.0 && r.top <= self.view_bottom + 24.0
    }

    fn is_hovered(&self, r: D2D_RECT_F) -> bool {
        let Some((hx, hy)) = self.st.hover_pos else {
            return false;
        };
        hx >= r.left
            && hx <= r.right
            && hy >= r.top
            && hy <= r.bottom
            && hy >= self.view_top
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
            && py >= self.view_top
            && py <= self.view_bottom
    }

    /// The part of a control the pointer can reach: rows scroll under the pinned preview.
    fn clip(&self, r: D2D_RECT_F) -> D2D_RECT_F {
        D2D_RECT_F {
            top: r.top.max(self.view_top),
            bottom: r.bottom.min(self.view_bottom),
            ..r
        }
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
            let abs_y = (top_y + self.st.scroll_y - self.view_top).max(0.0);
            self.scroll_target_y = Some(abs_y);
        }
        self.st.highlighted_setting == Some(setting_id)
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
    let rect = whole_line_rect(rect, size);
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
    let rect = whole_line_rect(rect, size);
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

/// Rows whose title already says everything. The description still feeds the settings search.
fn title_is_enough(id: &str) -> bool {
    matches!(
        id,
        "general.autostart"
            | "general.confirm_destructive"
            | "general.desktop_context_menu"
            | "dock.always_desktop"
            | "dock.auto_hide_fs"
            | "dock.start_btn"
            | "dock.launchpad_btn"
            | "dock.search_btn"
            | "prev.enabled"
            | "prev.compact"
            | "prev.media"
            | "topbar.corner_strip"
            | "topbar.cursor_light"
            | "media.visualizer_beat_border"
            | "media.beat_glow_island"
            | "media.beat_glow_widget"
            | "dock.visualizer_beat_border"
            | "topbar.enable"
            | "topbar.global_menu"
            | "topbar.clock_24h"
            | "topbar.clock_date"
            | "topbar.clock_seconds"
            | "topbar.clock_centered"
            | "topbar.weather_enabled"
            | "topbar.weather_fahrenheit"
            | "island.show_devices"
            | "island.show_layout"
            | "island.show_media"
            | "island.show_notifs"
            | "island.show_privacy"
            | "island.show_shelf"
            | "island.show_timers"
            | "island.show_transfers"
            | "win_tb.auto_hide"
            | "win_tb.badges"
            | "win_tb.small_icons"
            | "win_tb.task_view"
            | "win_tb.widgets"
            | "app.blur"
            | "anim.enabled"
            | "anim.respect_os"
            | "bat.show_topbar"
            | "bat.reduce_blur"
            | "notif.enabled"
            | "notif.updates"
            | "notif.media"
            | "notif.battery"
            | "notif.sounds"
            | "bak.auto_update"
            | "upd.auto_checks"
            | "wp.slideshow_shuffle"
            | "wp.slideshow_pause_on_battery"
    )
}

/// Every row has the same height: the title leads, the control trails.
fn slider_row_h(tokens: &DesignTokens) -> f32 {
    toggle_row_h(tokens)
}

fn info_row_h(tokens: &DesignTokens) -> f32 {
    (tokens.metrics.row_height + 6.0).clamp(48.0, 62.0)
}

fn seg_inset_row_h(tokens: &DesignTokens) -> f32 {
    (tokens.metrics.button_height + 20.0).clamp(48.0, 56.0)
}

fn labeled_seg_row_h(tokens: &DesignTokens) -> f32 {
    toggle_row_h(tokens)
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
    /// Room kept at the start of each row for a picture.
    lead: f32,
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
            lead: 0.0,
            group_rect,
        }
    }

    /// The part of the row that holds its text and control.
    fn text_row(&self, p: &PageCtx, row: D2D_RECT_F) -> D2D_RECT_F {
        if p.rtl {
            D2D_RECT_F {
                right: row.right - self.lead,
                ..row
            }
        } else {
            D2D_RECT_F {
                left: row.left + self.lead,
                ..row
            }
        }
    }

    fn divider_if_needed(&mut self, p: &PageCtx, row_top: f32) {
        if self.row_index > 0 && row_top >= p.view_top - 4.0 && row_top <= p.view_bottom + 24.0 {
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
                color_with_alpha(p.tokens.accent, 0.22)
            } else {
                p.tokens.accent_soft
            };
            if let Ok(ab) = p.st.surface.get_or_create_brush(fill) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(&rr, &ab);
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
        grp.draw_row_highlight(p, row, false, jumped, false);
        let pad = p.tokens.metrics.card_padding;
        let text_r = D2D_RECT_F {
            left: p.cx0 + pad,
            top: *y + 6.0,
            right: p.cx1 - pad,
            bottom: *y + h - 6.0,
        };
        let (mut title_r, sub_r) = glass_gfx::text_pair_rects(text_r, p.tokens);
        if subtitle.is_empty() {
            title_r = text_r;
        }
        draw_text_line(
            p.st,
            title,
            p.tokens.typography.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            p.rtl,
            title_r,
            p.tokens.text,
        );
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

/// Rows that carry "New". A page that is new as a whole has it in the sidebar instead.
/// Clear the list when the next feature release replaces them.
const NEW_SETTINGS: &[&str] = &[
    "general.layout_assist",
    "dock.reveal_width",
    "dock.glint",
    "topbar.cursor_light",
];

/// Room the "New" badge of a row takes from its control; zero for the other rows.
fn new_badge_room(p: &PageCtx, setting_id: &str) -> f32 {
    if NEW_SETTINGS.contains(&setting_id) {
        measure_badge_w(p, p.lang.t("common.new")) + 10.0
    } else {
        0.0
    }
}

/// Draws the badge at the start of `slot` and returns what is left for the control.
fn draw_new_badge(p: &PageCtx, slot: D2D_RECT_F, room: f32) -> D2D_RECT_F {
    if room <= 0.0 {
        return slot;
    }
    let (left, rest) = if p.rtl {
        let right = slot.right - room;
        (right + 10.0, D2D_RECT_F { right, ..slot })
    } else {
        let left = slot.left + room;
        (slot.left, D2D_RECT_F { left, ..slot })
    };
    let top = (slot.top + slot.bottom - 16.0) * 0.5;
    draw_mini_badge(
        &p.st.surface,
        D2D_RECT_F {
            left,
            top,
            right: left + room - 10.0,
            bottom: top + 16.0,
        },
        p.lang.t("common.new"),
        StatusTone::Accent,
        p.tokens,
        1.0,
        p.rtl,
    );
    rest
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
            (!title_is_enough(setting_id)).then_some(desc),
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
        if row.bottom > p.view_top && row.top < p.view_bottom {
            ctrls.push(HitControl {
                rect: p.clip(row),
                action,
                focusable: true,
            });
        }
    }
    *y += h;
}

/// Splits a trailing parenthesized shortcut suffix (e.g. `"Color Picker  (Win+Shift+C)"`)
/// into `("Color Picker", Some("Win+Shift+C"))` so shortcuts render as calm right-aligned keycaps.
pub fn split_title_shortcut(raw: &str) -> (&str, Option<&str>) {
    let trimmed = raw.trim_end();
    if let Some(without_close) = trimmed.strip_suffix(')') {
        if let Some(open_idx) = without_close.rfind('(') {
            let candidate = without_close[open_idx + 1..].trim();
            let title = without_close[..open_idx].trim_end();
            if !title.is_empty() && !candidate.is_empty() {
                return (title, Some(candidate));
            }
        }
    }
    (raw, None)
}

/// Computes the single right-aligned status/size pill for a `System Footprint` entry.
pub fn footprint_status_pill(entry: &FootprintEntry, lang: UiLang) -> (String, SemanticBadgeTone) {
    if entry.ownership == OwnershipStatus::DetectedLegacy {
        return (lang.t("fp.legacy").to_string(), SemanticBadgeTone::Amber);
    }
    if entry.size_bytes >= 1_048_576 {
        (
            format!("{:.1} MB", entry.size_bytes as f64 / 1_048_576.0),
            SemanticBadgeTone::Success,
        )
    } else if entry.size_bytes > 0 {
        (
            format!("{:.1} KB", entry.size_bytes as f64 / 1024.0),
            SemanticBadgeTone::Success,
        )
    } else if entry.exists {
        (lang.t("set.active").to_string(), SemanticBadgeTone::Success)
    } else {
        (
            lang.t("set.not_present").to_string(),
            SemanticBadgeTone::Neutral,
        )
    }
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
    if split_title_shortcut(title)
        .1
        .is_some_and(|keys| keys.contains('+'))
    {
        group_toggle_row_keycap(grp, p, y, setting_id, title, desc, on, action, ctrls);
        return;
    }
    if NEW_SETTINGS.contains(&setting_id) {
        let (badge, tone) = (p.lang.t("common.new"), StatusTone::Accent);
        group_toggle_row_badge(
            grp, p, y, setting_id, title, desc, on, badge, tone, action, ctrls,
        );
        return;
    }
    group_toggle_row_ex(grp, p, y, setting_id, title, desc, on, true, action, ctrls);
}

#[allow(clippy::too_many_arguments)]
fn group_toggle_row_ex(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &'static str,
    title: &str,
    desc: &str,
    on: bool,
    enabled: bool,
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
        let hovered = enabled && p.is_hovered(row);
        let focused = enabled && p.is_ctrl_focused(ctrls.len());
        grp.draw_row_highlight(p, row, hovered, jumped, false);
        let slot = draw_settings_row(
            &p.st.surface,
            row,
            title,
            (!title_is_enough(setting_id)).then_some(desc),
            44.0,
            ControlState {
                hovered: false,
                focused,
                disabled: !enabled,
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
                pressed: enabled && p.is_pressed(row),
                disabled: !enabled,
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
        );
        if enabled && row.bottom > p.view_top && row.top < p.view_bottom {
            ctrls.push(HitControl {
                rect: p.clip(row),
                action,
                focusable: true,
            });
        }
    }
    *y += h;
}

#[allow(clippy::too_many_arguments)]
fn group_toggle_row_keycap(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &'static str,
    raw_title: &str,
    desc: &str,
    on: bool,
    action: ControlAction,
    ctrls: &mut Vec<HitControl>,
) {
    let (title, shortcut_opt) = split_title_shortcut(raw_title);
    let h = toggle_row_h(p.tokens);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + h,
    };
    let jumped = p.note_setting_y(setting_id, *y);
    let toggle_progress = p.st.sync_toggle_spring(setting_id, on);
    let cap_w = shortcut_opt
        .map(|sc| {
            // Same size as `draw_keycap_badge` uses, or the label is cut at a larger text size.
            let size = p.tokens.typography.badge;
            p.st.cached_mono_font(size, FontWeight::Medium, TextAlign::Center, false)
                .map(|f| p.st.surface.measure_text_width(sc, &f) + 14.0)
                .unwrap_or(68.0)
                .clamp(38.0, 190.0)
        })
        .unwrap_or(0.0);
    grp.divider_if_needed(p, *y);
    if p.is_visible(row) {
        let hovered = p.is_hovered(row);
        let focused = p.is_ctrl_focused(ctrls.len());
        grp.draw_row_highlight(p, row, hovered, jumped, false);
        let reserve_w = if cap_w > 0.0 {
            44.0 + cap_w + 10.0
        } else {
            44.0
        };
        let slot = draw_settings_row(
            &p.st.surface,
            grp.text_row(p, row),
            title,
            Some(desc),
            reserve_w,
            ControlState {
                hovered: false,
                focused,
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        let toggle_slot = if let Some(sc) = shortcut_opt {
            let cap_h = 20.0_f32;
            let cap_y = (row.top + row.bottom - cap_h) * 0.5;
            let (ts, cap_r) = if p.rtl {
                (
                    D2D_RECT_F {
                        right: slot.left + 44.0,
                        ..slot
                    },
                    D2D_RECT_F {
                        left: slot.right - cap_w,
                        top: cap_y,
                        right: slot.right,
                        bottom: cap_y + cap_h,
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
                        top: cap_y,
                        right: slot.left + cap_w,
                        bottom: cap_y + cap_h,
                    },
                )
            };
            draw_keycap_badge(&p.st.surface, cap_r, sc, p.tokens);
            ts
        } else {
            slot
        };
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
        if row.bottom > p.view_top && row.top < p.view_bottom {
            ctrls.push(HitControl {
                rect: p.clip(row),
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
        grp, p, y, setting_id, title, desc, kind, cfg, bat, sliders, true, None,
    );
}

#[allow(clippy::too_many_arguments)]
fn group_usable_width_row(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &'static str,
    title: &str,
    desc: &str,
    cfg: &AppConfig,
    bat: &BatteryDetails,
    sliders: &mut Vec<SliderTrack>,
    controls: &mut Vec<HitControl>,
) {
    group_slider_row_ex(
        grp,
        p,
        y,
        setting_id,
        title,
        desc,
        SliderKind::TopBarUsableWidth,
        cfg,
        bat,
        sliders,
        true,
        Some(controls),
    );
}

#[allow(clippy::too_many_arguments)]
fn group_slider_row_ex(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &'static str,
    title: &str,
    _desc: &str,
    kind: SliderKind,
    cfg: &AppConfig,
    bat: &BatteryDetails,
    sliders: &mut Vec<SliderTrack>,
    enabled: bool,
    controls: Option<&mut Vec<HitControl>>,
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
    let (min, max) = kind.effective_range(cfg);
    let editable = kind == SliderKind::TopBarUsableWidth && controls.is_some();
    let cur = kind.read(cfg, bat).clamp(min, max);
    let val_str = if editable {
        match p.st.usable_width_edit.as_deref() {
            Some(buf) => format!("{buf}_"),
            None => format!("{cur:.0} px"),
        }
    } else {
        kind.format_value(cfg, bat, p.lang)
    };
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
        let val_w = (measure_label_w(p, &val_str) + 4.0).max(58.0);
        // The track gives way to a long title, never the other way round.
        let room = p.cx1 - p.cx0 - pad * 2.0;
        let new_w = new_badge_room(p, setting_id);
        let slot_w = (room - measure_label_w(p, title) - 18.0 - new_w)
            .clamp(150.0 + val_w, 236.0 + val_w)
            + new_w;
        let slot = draw_settings_row(
            &p.st.surface,
            row,
            title,
            None,
            slot_w,
            ControlState {
                disabled: !enabled,
                ..ControlState::normal()
            },
            p.tokens,
            1.0,
            p.rtl,
        );
        let slot = draw_new_badge(p, slot, new_w);
        let mid = (row.top + row.bottom) * 0.5;
        let track = |left: f32, right: f32| D2D_RECT_F {
            left,
            top: mid - 10.5,
            right,
            bottom: mid + 10.5,
        };
        let (slider_rect, val_r) = if p.rtl {
            (
                track(slot.left + val_w + 6.0, slot.right),
                track(slot.left, slot.left + val_w),
            )
        } else {
            (
                track(slot.left, slot.right - val_w - 6.0),
                track(slot.right - val_w, slot.right),
            )
        };
        p.st.surface.draw_tabular_line(
            &val_str,
            p.tokens.typography.numeric,
            FontWeight::Medium,
            TextAlign::Trailing,
            p.rtl,
            val_r,
            if !enabled {
                p.tokens.disabled_text
            } else if is_dragging {
                p.tokens.accent
            } else {
                p.tokens.text_secondary
            },
        );
        let frac = ((cur - min) / (max - min).max(0.001)).clamp(0.0, 1.0);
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
            1.0,
            p.rtl,
        );

        if editable {
            if let Some(ctrls) = controls {
                ctrls.push(HitControl {
                    rect: D2D_RECT_F {
                        left: val_r.left - 6.0,
                        top: val_r.top - 3.0,
                        right: val_r.right + 6.0,
                        bottom: val_r.bottom + 3.0,
                    },
                    action: ControlAction::FocusTopBarUsableWidth,
                    focusable: true,
                });
            }
        }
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

        if enabled && row.bottom > p.view_top && row.top < p.view_bottom {
            sliders.push(SliderTrack {
                hit_rect: D2D_RECT_F {
                    left: track_left - 8.0,
                    top: (slider_rect.top - 4.0).max(p.view_top),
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

/// A row that leads to another page.
#[allow(clippy::too_many_arguments)]
fn group_link_row(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &'static str,
    title: &str,
    desc: &str,
    action: ControlAction,
    ctrls: &mut Vec<HitControl>,
) {
    let row = full_row(p, *y, toggle_row_h(p.tokens));
    *y = row.bottom;
    let jumped = p.note_setting_y(setting_id, row.top);
    grp.divider_if_needed(p, row.top);
    if !p.is_visible(row) {
        return;
    }
    grp.draw_row_highlight(p, row, p.is_hovered(row), jumped, false);
    let slot = draw_settings_row(
        &p.st.surface,
        grp.text_row(p, row),
        title,
        Some(desc),
        18.0,
        ControlState {
            focused: p.is_ctrl_focused(ctrls.len()),
            ..ControlState::normal()
        },
        p.tokens,
        1.0,
        p.rtl,
    );
    let (x, mid) = (
        (slot.left + slot.right) * 0.5,
        (slot.top + slot.bottom) * 0.5,
    );
    let ink = p.tokens.text_secondary;
    // The whole row is the control, so a missing arrow costs nothing.
    let _ = if p.rtl {
        glass_gfx::draw_vec_chevron_left(&p.st.surface, x, mid, 12.0, ink)
    } else {
        draw_vec_chevron_right(&p.st.surface, x, mid, 12.0, ink)
    };
    push_row(p, row, action, ctrls);
}

/// A row that folds the ones under it.
fn group_disclosure_row(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    title: &str,
    open: bool,
    action: ControlAction,
    ctrls: &mut Vec<HitControl>,
) {
    let row = full_row(p, *y, toggle_row_h(p.tokens));
    *y = row.bottom;
    grp.divider_if_needed(p, row.top);
    if !p.is_visible(row) {
        return;
    }
    grp.draw_row_highlight(p, row, p.is_hovered(row), false, false);
    let slot = draw_settings_row(
        &p.st.surface,
        row,
        title,
        None,
        18.0,
        ControlState {
            focused: p.is_ctrl_focused(ctrls.len()),
            ..ControlState::normal()
        },
        p.tokens,
        1.0,
        p.rtl,
    );
    // The whole row is the control, so a missing arrow costs nothing.
    let _ = glass_gfx::draw_vec_chevron_vertical(
        &p.st.surface,
        (slot.left + slot.right) * 0.5,
        (slot.top + slot.bottom) * 0.5,
        12.0,
        p.tokens.text_secondary,
        open,
    );
    push_row(p, row, action, ctrls);
}

fn full_row(p: &PageCtx, top: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: p.cx0,
        top,
        right: p.cx1,
        bottom: top + h,
    }
}

fn push_row(p: &PageCtx, row: D2D_RECT_F, action: ControlAction, ctrls: &mut Vec<HitControl>) {
    if row.bottom > p.view_top && row.top < p.view_bottom {
        ctrls.push(HitControl {
            rect: p.clip(row),
            action,
            focusable: true,
        });
    }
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
    let edges = fitted_segment_edges(&p.st.surface, r, &labels, p.tokens, p.rtl);
    let hovered_idx = p.st.hover_pos.and_then(|(hx, hy)| {
        if hy >= r.top
            && hy <= r.bottom
            && hx >= r.left + 3.0
            && hx <= r.right - 3.0
            && hy >= p.view_top
            && hy <= p.view_bottom
        {
            let vis = edges[1..].iter().take_while(|edge| hx >= **edge).count();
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
    let seg_rects = draw_segmented_control_edges(
        &p.st.surface,
        r,
        &edges,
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
        if seg_r.bottom > p.view_top && seg_r.top < p.view_bottom {
            ctrls.push(HitControl {
                rect: p.clip(seg_r),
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
    if let Some(title) = title {
        group_choice_row(grp, p, y, setting_id, title, items, ctrls);
        return;
    }
    let h = seg_inset_row_h(p.tokens);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + h,
    };
    let jumped = setting_id.is_some_and(|id| p.note_setting_y(id, *y));
    grp.divider_if_needed(p, *y);
    if p.is_visible(row) {
        if jumped {
            grp.draw_row_highlight(p, row, false, true, false);
        }
        let pad = p.tokens.metrics.card_padding;
        let seg_h = (p.tokens.metrics.button_height + 2.0).clamp(32.0, 38.0);
        let seg_top = *y + (h - seg_h) * 0.5;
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

/// The most choices shown side by side; more of them open as a list.
const MAX_SEGMENTS: usize = 4;

/// A title with its choices on the same line: segments while they fit, a drop-down list otherwise.
fn group_choice_row(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: Option<&'static str>,
    title: &str,
    items: &[(&str, bool, ControlAction)],
    ctrls: &mut Vec<HitControl>,
) {
    let h = toggle_row_h(p.tokens);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + h,
    };
    *y += h;
    let jumped = setting_id.is_some_and(|id| p.note_setting_y(id, row.top));
    grp.divider_if_needed(p, row.top);
    if !p.is_visible(row) {
        return;
    }
    let room = p.cx1 - p.cx0 - p.tokens.metrics.card_padding * 2.0;
    let new_w = setting_id.map_or(0.0, |id| new_badge_room(p, id));
    let free = room - measure_label_w(p, title) - 18.0 - new_w;
    let widths: Vec<f32> = items
        .iter()
        .map(|(label, _, _)| measure_label_w(p, label) + 22.0)
        .collect();
    let equal = widths.iter().copied().fold(0.0, f32::max) * items.len() as f32 + 6.0;
    let fitted = widths.iter().sum::<f32>() + 6.0;
    let limit = free.min(room * 0.68);
    let seg_w = [equal, fitted].into_iter().find(|w| *w <= limit);
    let mid = (row.top + row.bottom) * 0.5;
    let draw_row = |p: &PageCtx, slot_w: f32| {
        let slot = draw_settings_row(
            &p.st.surface,
            row,
            title,
            None,
            slot_w + new_w,
            ControlState::normal(),
            p.tokens,
            1.0,
            p.rtl,
        );
        draw_new_badge(p, slot, new_w)
    };
    if let Some(seg_w) = seg_w.filter(|_| items.len() <= MAX_SEGMENTS) {
        grp.draw_row_highlight(p, row, false, jumped, false);
        let slot = draw_row(p, seg_w);
        let half = (p.tokens.metrics.button_height * 0.5).clamp(14.0, 17.0);
        let seg_r = D2D_RECT_F {
            top: mid - half,
            bottom: mid + half,
            ..slot
        };
        draw_segmented_in_rect(p, seg_r, setting_id, items, ctrls);
        return;
    }
    let hovered = p.is_hovered(row);
    grp.draw_row_highlight(p, row, hovered, jumped, false);
    let value = items.iter().find(|i| i.1).map_or("", |i| i.0);
    let slot = draw_row(
        p,
        (measure_label_w(p, value) + 46.0).clamp(120.0, free.max(120.0)),
    );
    let half = p.tokens.metrics.input_height * 0.5;
    let anchor = D2D_RECT_F {
        top: mid - half,
        bottom: mid + half,
        ..slot
    };
    draw_dropdown(
        &p.st.surface,
        anchor,
        value,
        false,
        ControlState {
            hovered,
            pressed: p.is_pressed(row),
            focused: p.is_ctrl_focused(ctrls.len()),
            ..ControlState::normal()
        },
        p.tokens,
        1.0,
        p.rtl,
    );
    if row.bottom > p.view_top && row.top < p.view_bottom {
        ctrls.push(HitControl {
            rect: p.clip(row),
            action: ControlAction::OpenChoices {
                anchor,
                items: items
                    .iter()
                    .map(|(label, on, action)| (label.to_string(), *on, action.clone()))
                    .collect(),
            },
            focusable: true,
        });
    }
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
    // Buttons whose labels do not fit side by side go to the next line.
    let mut used = 0.0;
    let fitting = buttons
        .iter()
        .take_while(|(label, _, _)| {
            used += measure_label_w(p, label) + 12.0 + if used > 0.0 { gap } else { 0.0 };
            used <= total_w
        })
        .count()
        .max(1);
    if fitting < buttons.len() {
        button_row(p, y, &buttons[..fitting], ctrls);
        button_row(p, y, &buttons[fitting..], ctrls);
        return;
    }
    // Equal widths while every label fits; otherwise room goes where the text is.
    let room = total_w - gap * (buttons.len() as f32 - 1.0);
    let equal_w = room / buttons.len() as f32;
    let needs: Vec<f32> = buttons
        .iter()
        .map(|(label, _, _)| button_w(p, label))
        .collect();
    let widths: Vec<f32> = if needs.iter().all(|w| *w <= equal_w) {
        vec![equal_w; buttons.len()]
    } else {
        let spare = (room - needs.iter().sum::<f32>()) / buttons.len() as f32;
        needs.iter().map(|w| w + spare).collect()
    };
    let h = p.tokens.metrics.button_height.max(33.0);
    for (idx, (label, act, variant)) in buttons.iter().enumerate() {
        let btn_w = widths[idx];
        let before: f32 = widths[..idx].iter().map(|w| w + gap).sum();
        let bx = if p.rtl {
            p.cx1 - before - btn_w
        } else {
            p.cx0 + before
        };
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
            if r.bottom > p.view_top && r.top < p.view_bottom {
                ctrls.push(HitControl {
                    rect: p.clip(r),
                    action: act.clone(),
                    focusable: true,
                });
            }
        }
    }
    *y += h + p.tokens.space.sm + 2.0;
}

// ── Main Dispatch ────────────────────────────────────────────────────────────────────────────

/// Height of the preview pinned above a page, with the gap under it. Zero: the page has none.
fn stage_h(tab: SettingsTab) -> f32 {
    match tab {
        SettingsTab::Dock => 104.0,
        SettingsTab::Previews => 136.0,
        SettingsTab::TopBar => 76.0,
        SettingsTab::Island => 104.0,
        SettingsTab::Appearance => 124.0,
        SettingsTab::Animations => 128.0,
        SettingsTab::NotificationsPrivacy => 116.0,
        _ => 0.0,
    }
}

const STAGE_GAP: f32 = 12.0;

/// Where the scrolling part of the page starts.
pub fn view_top(st: &SettingsState) -> f32 {
    let h = stage_h(st.tab);
    if h > 0.0 && st.search_query.trim().is_empty() {
        CONTENT_TOP + h + STAGE_GAP
    } else {
        CONTENT_TOP
    }
}

struct ClipGuard<'a>(&'a windows::Win32::Graphics::Direct2D::ID2D1DeviceContext);

impl Drop for ClipGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: pairs the clip pushed when this guard was made, in the same draw session.
        unsafe { self.0.PopAxisAlignedClip() }
    }
}

fn draw_pinned_stage(p: &mut PageCtx, controls: &mut Vec<HitControl>) {
    if view_top(p.st) <= CONTENT_TOP {
        return;
    }
    let stage = D2D_RECT_F {
        left: p.cx0,
        top: CONTENT_TOP,
        right: p.cx1,
        bottom: CONTENT_TOP + stage_h(p.st.tab),
    };
    draw_preview_stage(p, stage);
    match p.st.tab {
        SettingsTab::Dock => draw_dock_live_preview(p, stage),
        SettingsTab::Previews => draw_previews_live_preview(p, stage),
        SettingsTab::TopBar => draw_topbar_live_preview(p, stage),
        SettingsTab::Island => draw_island_live_preview(p, stage),
        SettingsTab::Appearance => draw_appearance_live_preview(p, stage),
        SettingsTab::Animations => draw_animations_live_preview(p, controls, stage),
        SettingsTab::NotificationsPrivacy => draw_notifications_live_preview(p, stage),
        _ => {}
    }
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
    let glass = DesignTokens::from_theme(&st.config.theme);
    let mut p = PageCtx {
        st,
        tokens,
        glass: &glass,
        lang,
        rtl: lang.is_rtl(),
        cx0,
        cx1,
        view_top: CONTENT_TOP,
        view_bottom,
        ctrl_offset,
        slider_offset,
        focused_target,
        scroll_target_y: None,
    };

    // The preview stays in place while the settings scroll under it.
    draw_pinned_stage(&mut p, controls);
    p.view_top = view_top(st);
    let page_clip = D2D_RECT_F {
        left: cx0 - 8.0,
        top: p.view_top,
        right: cx1 + 8.0,
        bottom: st.h,
    };
    // SAFETY: called inside the surface's active draw session; popped by `ClipGuard`.
    let _clip = unsafe {
        st.surface
            .d2d_ctx
            .PushAxisAlignedClip(&page_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        ClipGuard(&st.surface.d2d_ctx)
    };

    let mut y = p.view_top - st.scroll_y;
    let start_y = y;

    if !st.search_query.trim().is_empty() {
        render_search_results(&mut p, controls, &mut y);
        return TabRenderResult {
            content_h: (y - start_y + 28.0).max(0.0),
            visible_h: (view_bottom - p.view_top).max(1.0),
            scroll_target_y: p.scroll_target_y,
        };
    }

    match st.tab {
        SettingsTab::General => render_general(&mut p, controls, &mut y),
        SettingsTab::Dock => render_dock(&mut p, controls, sliders, &mut y),
        SettingsTab::StartMenu => render_start_menu(&mut p, controls, &mut y),
        SettingsTab::Previews => render_previews(&mut p, controls, sliders, &mut y),
        SettingsTab::TopBar => render_topbar(&mut p, controls, sliders, module_row_rects, &mut y),
        SettingsTab::Island => render_island(&mut p, controls, sliders, &mut y),
        SettingsTab::Displays => render_displays(&mut p, controls, &mut y),
        SettingsTab::Spaces => render_spaces(&mut p, controls, &mut y),
        SettingsTab::Appearance => render_appearance(&mut p, controls, sliders, &mut y),
        SettingsTab::Wallpaper => render_wallpaper(&mut p, controls, sliders, &mut y),
        SettingsTab::Animations => render_animations(&mut p, controls, sliders, &mut y),
        SettingsTab::Music => render_music(&mut p, controls, sliders, &mut y),
        SettingsTab::Performance => render_performance(&mut p, controls, sliders, &mut y),
        SettingsTab::Battery => render_battery(&mut p, controls, sliders, &mut y),
        SettingsTab::PowerTools => render_powertools(&mut p, controls, &mut y),
        SettingsTab::NotificationsPrivacy => render_notifications(&mut p, controls, &mut y),
        SettingsTab::BackupRestore => render_backup_restore(&mut p, controls, sliders, &mut y),
        SettingsTab::FootprintCleanup => render_footprint_cleanup(&mut p, controls, &mut y),
        SettingsTab::UpdatesAbout => render_updates_about(&mut p, controls, &mut y),
    }

    TabRenderResult {
        content_h: (y - start_y + 28.0).max(0.0),
        visible_h: (view_bottom - p.view_top).max(1.0),
        scroll_target_y: p.scroll_target_y,
    }
}

// ── Search Results (Single Inset Grouped List) ───────────────────────────────────────────────

fn render_search_results(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let matches = p.st.cached_search_matches(p.lang);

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

            if row.bottom > p.view_top && row.top < p.view_bottom {
                controls.push(HitControl {
                    rect: p.clip(row),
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

/// A requirement: what it is for, and a button only while something is left to do.
fn group_action_row(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    title: &str,
    desc: &str,
    action: Option<(&str, ControlAction)>,
    controls: &mut Vec<HitControl>,
) {
    let h = toggle_row_h(p.tokens);
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + h,
    };
    grp.divider_if_needed(p, *y);
    if p.is_visible(row) {
        let width = action
            .as_ref()
            .map_or(112.0, |(label, _)| button_w(p, label).max(112.0));
        grp.draw_row_highlight(p, row, false, false, false);
        let slot = draw_settings_row(
            &p.st.surface,
            row,
            title,
            Some(desc),
            width,
            ControlState::normal(),
            p.tokens,
            1.0,
            p.rtl,
        );
        match action {
            Some((label, action)) => {
                let height = 26.0_f32;
                let top = (row.top + row.bottom - height) * 0.5;
                let button = D2D_RECT_F {
                    left: slot.left,
                    top,
                    right: slot.right,
                    bottom: top + height,
                };
                draw_button(
                    &p.st.surface,
                    button,
                    label,
                    ButtonVariant::Secondary,
                    ControlState {
                        hovered: p.is_hovered(button),
                        pressed: p.is_pressed(button),
                        focused: p.is_ctrl_focused(controls.len()),
                        ..ControlState::normal()
                    },
                    p.tokens,
                    1.0,
                    p.rtl,
                );
                if button.bottom > p.view_top && button.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: p.clip(button),
                        action,
                        focusable: true,
                    });
                }
            }
            None => draw_text_line(
                p.st,
                "\u{2713}",
                p.tokens.typography.body,
                FontWeight::SemiBold,
                TextAlign::Center,
                p.rtl,
                slot,
                p.tokens.success,
            ),
        }
    }
    *y += h;
}

thread_local! {
    static SYSTEM_STATE: std::cell::Cell<Option<(std::time::Instant, SystemState)>> =
        const { std::cell::Cell::new(None) };
}

/// Read at most every two seconds: the page is redrawn on every frame.
fn system_state() -> SystemState {
    SYSTEM_STATE.with(|cache| match cache.get() {
        Some((at, state)) if at.elapsed().as_secs() < 2 => state,
        _ => {
            let state = glass_win_shell::requirements::system_state();
            cache.set(Some((std::time::Instant::now(), state)));
            state
        }
    })
}

/// Flips a Windows switch at once: it is not part of the GlassShell draft.
pub(crate) fn toggle_system_setting(transparency: bool) {
    let state = glass_win_shell::requirements::system_state();
    let result = if transparency {
        glass_win_shell::requirements::set_transparency(!state.transparency)
    } else {
        glass_win_shell::requirements::set_animations(!state.animations)
    };
    if let Err(e) = result {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Warn,
            "settings",
            &format!("Windows setting not changed: {e}"),
        );
    }
    SYSTEM_STATE.with(|cache| cache.set(None));
}

// ── 2. Dock ──────────────────────────────────────────────────────────────────────────────────

/// Everything that reacts to music, wherever it is drawn.
fn render_music(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let th = toggle_row_h(p.tokens);
    let seg_h = labeled_seg_row_h(p.tokens);

    section_heading(p, y, p.lang.t("mod.audio_equalizer"));
    let places = [
        (
            "media.player_viz",
            cfg.media.visualizer_in_player,
            ControlAction::TogglePlayerVisualizer,
        ),
        (
            "media.viz_topbar",
            cfg.media.visualizer_in_topbar,
            ControlAction::ToggleTopbarVisualizer,
        ),
        (
            "media.viz_island",
            cfg.media.visualizer_in_island,
            ControlAction::ToggleIslandVisualizer,
        ),
        (
            "media.viz_widget",
            cfg.media.visualizer_in_widget,
            ControlAction::ToggleWidgetVisualizer,
        ),
        (
            "media.viz_banner",
            cfg.media.visualizer_in_banner,
            ControlAction::ToggleBannerVisualizer,
        ),
    ];
    let mut g = InsetGroup::begin(p, *y, th * places.len() as f32 + seg_h);
    for (id, on, action) in places {
        let title = p.lang.t(id);
        group_toggle_row(&mut g, p, y, id, title, "", on, action, controls);
    }
    group_segmented_row(
        &mut g,
        p,
        y,
        Some("app.viz_palette"),
        Some(p.lang.t("app.viz_palette_title")),
        &[
            (
                p.lang.t("app.viz_palette_album"),
                cfg.media.visualizer_palette == VisualizerPalette::AlbumArt,
                ControlAction::SetVisualizerPalette(VisualizerPalette::AlbumArt),
            ),
            (
                p.lang.t("app.viz_palette_accent"),
                cfg.media.visualizer_palette == VisualizerPalette::Accent,
                ControlAction::SetVisualizerPalette(VisualizerPalette::Accent),
            ),
            (
                p.lang.t("app.viz_palette_duo"),
                cfg.media.visualizer_palette == VisualizerPalette::CustomDuo,
                ControlAction::SetVisualizerPalette(VisualizerPalette::CustomDuo),
            ),
        ],
        controls,
    );
    g.end(p, y);

    section_heading(p, y, p.lang.t("dock.visualizer_beat_border"));
    let glows = [
        (
            "dock.visualizer_beat_border",
            "media.beat_glow_dock",
            cfg.dock.visualizer_beat_border,
            ControlAction::ToggleDockBeatBorder,
        ),
        (
            "media.visualizer_beat_border",
            "media.visualizer_beat_border",
            cfg.media.visualizer_beat_border,
            ControlAction::ToggleVisualizerBeatBorder,
        ),
        (
            "media.beat_glow_island",
            "media.beat_glow_island",
            cfg.media.beat_border_in_island,
            ControlAction::ToggleIslandBeatGlow,
        ),
        (
            "media.beat_glow_widget",
            "media.beat_glow_widget",
            cfg.media.beat_border_in_widget,
            ControlAction::ToggleWidgetBeatGlow,
        ),
    ];
    let glow_on = glows.iter().any(|glow| glow.2)
        || p.st.highlighted_setting == Some("media.beat_rim_intensity");
    let strength_h = if glow_on { seg_h } else { 0.0 };
    let mut g = InsetGroup::begin(p, *y, th * glows.len() as f32 + strength_h);
    for (id, title, on, action) in glows {
        let title = p.lang.t(title);
        let desc = p.lang.t("media.visualizer_beat_border_desc");
        group_toggle_row(&mut g, p, y, id, title, desc, on, action, controls);
    }
    if glow_on {
        group_segmented_row(
            &mut g,
            p,
            y,
            Some("media.beat_rim_intensity"),
            Some(p.lang.t("media.beat_rim_intensity")),
            &[
                (
                    p.lang.t("media.beat_rim_subtle"),
                    cfg.media.beat_rim_intensity == BeatRimIntensity::Subtle,
                    ControlAction::SetBeatRimIntensity(BeatRimIntensity::Subtle),
                ),
                (
                    p.lang.t("media.beat_rim_medium"),
                    cfg.media.beat_rim_intensity == BeatRimIntensity::Medium,
                    ControlAction::SetBeatRimIntensity(BeatRimIntensity::Medium),
                ),
                (
                    p.lang.t("media.beat_rim_strong"),
                    cfg.media.beat_rim_intensity == BeatRimIntensity::Strong,
                    ControlAction::SetBeatRimIntensity(BeatRimIntensity::Strong),
                ),
            ],
            controls,
        );
    }
    g.end(p, y);

    section_heading(p, y, p.lang.t("lyrics.title"));
    let lyrics_on = cfg.media.lyrics_enabled;
    let height = toggle_row_h(p.tokens)
        + if lyrics_on {
            toggle_row_h(p.tokens) + slider_row_h(p.tokens)
        } else {
            0.0
        };
    let mut lg = InsetGroup::begin(p, *y, height);
    group_toggle_row_badge(
        &mut lg,
        p,
        y,
        "media.lyrics",
        p.lang.t("media.lyrics"),
        p.lang.t("media.lyrics_desc"),
        lyrics_on,
        p.lang.t("common.beta"),
        StatusTone::Warning,
        ControlAction::ToggleLyrics,
        controls,
    );
    if lyrics_on {
        group_toggle_row(
            &mut lg,
            p,
            y,
            "media.lyrics_words",
            p.lang.t("media.lyrics_words"),
            "",
            cfg.media.lyrics_words,
            ControlAction::ToggleLyricsWords,
            controls,
        );
        group_slider_row(
            &mut lg,
            p,
            y,
            "media.lyrics_offset",
            p.lang.t("media.lyrics_offset"),
            "",
            SliderKind::LyricsOffset,
            cfg,
            bat,
            sliders,
        );
    } else {
        p.note_setting_y("media.lyrics_words", *y);
        p.note_setting_y("media.lyrics_offset", *y);
    }
    lg.end(p, y);

    section_heading(p, y, p.lang.t("sound.title"));
    let mut g = InsetGroup::begin(p, *y, th);
    group_toggle_row(
        &mut g,
        p,
        y,
        "notif.ear_pause",
        p.lang.t("notif.ear_pause"),
        p.lang.t("notif.ear_pause_desc"),
        cfg.notifications.pause_on_ear_removal,
        ControlAction::ToggleEarPause,
        controls,
    );
    g.end(p, y);
}

/// The interface language; its list opens under the row.
fn render_language(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let lang_row_h = toggle_row_h(p.tokens);
    let mut env_grp = InsetGroup::begin(p, *y, lang_row_h);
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
            None,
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
        if lang_row.bottom > p.view_top && lang_row.top < p.view_bottom {
            controls.push(HitControl {
                rect: p.clip(lang_row),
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
    let mut assist_grp = InsetGroup::begin(p, *y, lang_row_h);
    group_toggle_row(
        &mut assist_grp,
        p,
        y,
        "general.layout_assist",
        p.lang.t("set.layout_assist"),
        p.lang.t("set.layout_assist_desc"),
        p.st.config.general.layout_switch_assist,
        ControlAction::ToggleLayoutSwitchAssist,
        controls,
    );
    assist_grp.end(p, y);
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

// ── 5. Appearance ────────────────────────────────────────────────────────────────────────────

/// Appearance settings that live in the folded "Advanced" group.
pub(crate) fn is_advanced_appearance(id: &str) -> bool {
    matches!(
        id,
        "app.tint_strength"
            | "app.chromatic_edge"
            | "app.radius_scale"
            | "app.dock_sync_radius"
            | "app.corner_radius"
    )
}

fn render_appearance(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let th = toggle_row_h(p.tokens);
    let sh = slider_row_h(p.tokens);

    section_heading(p, y, p.lang.t("app_cfg.theme_mode"));
    let cur_mode = cfg.theme.resolved_mode();
    let sched_row_h = if cur_mode == ThemeMode::Schedule {
        44.0
    } else {
        0.0
    };
    let swatch_row_h = th;
    let mut g1 = InsetGroup::begin(p, *y, tiles_row_h() + sched_row_h + swatch_row_h);
    let items = [
        (p.lang.t("theme.system"), ThemeMode::System),
        (p.lang.t("theme.light"), ThemeMode::Light),
        (p.lang.t("theme.dark"), ThemeMode::Dark),
        (p.lang.t("settings.theme_schedule"), ThemeMode::Schedule),
    ]
    .map(|(label, m)| (label, cur_mode == m, ControlAction::SetThemeMode(m)));
    group_tiles_row(
        &mut g1,
        p,
        y,
        "app.theme_mode",
        &items,
        controls,
        theme_tile,
    );

    if cur_mode == ThemeMode::Schedule {
        let srow = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + sched_row_h,
        };
        g1.divider_if_needed(p, *y);
        if p.is_visible(srow) {
            let pad = p.tokens.metrics.card_padding;
            let mid_x = (p.cx0 + p.cx1) * 0.5;
            let stepper = |lbl: &str,
                           hour: u8,
                           x0: f32,
                           x1: f32,
                           dec: ControlAction,
                           inc: ControlAction,
                           ctrls: &mut Vec<HitControl>| {
                let bh = 24.0_f32;
                let bw = 24.0_f32;
                let by = (srow.top + srow.bottom - bh) * 0.5;
                let val_txt = format!("{hour:02}:00");
                let inc_r = D2D_RECT_F {
                    left: x1 - bw,
                    top: by,
                    right: x1,
                    bottom: by + bh,
                };
                let val_r = D2D_RECT_F {
                    left: inc_r.left - 54.0,
                    top: by,
                    right: inc_r.left - 2.0,
                    bottom: by + bh,
                };
                let dec_r = D2D_RECT_F {
                    left: val_r.left - bw - 2.0,
                    top: by,
                    right: val_r.left - 2.0,
                    bottom: by + bh,
                };
                draw_text_line(
                    p.st,
                    lbl,
                    p.tokens.typography.secondary,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    p.rtl,
                    D2D_RECT_F {
                        left: x0,
                        top: by,
                        right: dec_r.left - 6.0,
                        bottom: by + bh,
                    },
                    p.tokens.text_secondary,
                );
                p.st.surface.draw_tabular_line(
                    &val_txt,
                    p.tokens.typography.numeric,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    false,
                    val_r,
                    p.tokens.text,
                );
                for (r, sym, act) in [(dec_r, "−", dec), (inc_r, "+", inc)] {
                    draw_button(
                        &p.st.surface,
                        r,
                        sym,
                        ButtonVariant::Secondary,
                        ControlState {
                            hovered: p.is_hovered(r),
                            pressed: p.is_pressed(r),
                            ..ControlState::normal()
                        },
                        p.tokens,
                        1.0,
                        false,
                    );
                    if r.bottom > p.view_top && r.top < p.view_bottom {
                        ctrls.push(HitControl {
                            rect: p.clip(r),
                            action: act,
                            focusable: true,
                        });
                    }
                }
            };
            stepper(
                p.lang.t("theme.light"),
                cfg.powertools.light_switch_day_hour,
                p.cx0 + pad,
                mid_x - 10.0,
                ControlAction::AdjustScheduleDayHour(-1),
                ControlAction::AdjustScheduleDayHour(1),
                controls,
            );
            stepper(
                p.lang.t("theme.dark"),
                cfg.powertools.light_switch_night_hour,
                mid_x + 10.0,
                p.cx1 - pad,
                ControlAction::AdjustScheduleNightHour(-1),
                ControlAction::AdjustScheduleNightHour(1),
                controls,
            );
        }
        *y += sched_row_h;
    }

    let row = full_row(p, *y, swatch_row_h);
    *y = row.bottom;
    let jumped_acc = p.note_setting_y("app.accent_color", row.top);
    g1.divider_if_needed(p, row.top);
    if p.is_visible(row) {
        g1.draw_row_highlight(p, row, false, jumped_acc, false);
        const STEP: f32 = 30.0;
        const DISC: f32 = 10.0;
        let count = ACCENT_PRESETS.len() + 1;
        let title = p.lang.t("app_cfg.accent_color");
        let slot = draw_settings_row(
            &p.st.surface,
            row,
            title,
            None,
            STEP * count as f32,
            ControlState::normal(),
            p.tokens,
            1.0,
            p.rtl,
        );
        let cy = (row.top + row.bottom) * 0.5;
        let circle = |cx: f32, r: f32| D2D_RECT_F {
            left: cx - r,
            top: cy - r,
            right: cx + r,
            bottom: cy + r,
        };
        let accent = cfg.theme.accent_color;
        let is_preset = |rgba: &[f32; 4]| (0..3).all(|i| (accent[i] - rgba[i]).abs() < 0.03);
        let custom = !ACCENT_PRESETS.iter().any(|preset| is_preset(&preset.rgba));
        for idx in 0..count {
            let vis = if p.rtl { count - 1 - idx } else { idx };
            let cx = slot.left + STEP * (vis as f32 + 0.5);
            let hit = D2D_RECT_F {
                left: cx - STEP * 0.5,
                right: cx + STEP * 0.5,
                ..row
            };
            // The last one is the colour wheel: it opens the colour editor.
            let preset = ACCENT_PRESETS.get(idx);
            let (selected, action) = match preset {
                Some(preset) => (
                    is_preset(&preset.rgba),
                    ControlAction::SetAccentColor(preset.rgba),
                ),
                None => (custom, ControlAction::OpenColorEditor),
            };
            if selected {
                minis::stroke_round(p, circle(cx, 13.0), 13.0, p.tokens.text, 2.0);
            } else if p.is_hovered(hit) {
                minis::stroke_round(p, circle(cx, 13.0), 13.0, p.tokens.border, 1.4);
            }
            match preset {
                Some(preset) => {
                    let [r, g, b, _] = preset.rgba;
                    fill_round(p, circle(cx, DISC), DISC, D2D1_COLOR_F { r, g, b, a: 1.0 });
                }
                None => draw_hue_swatch(p, cx, cy, DISC, custom),
            }
            if p.is_ctrl_focused(controls.len()) {
                let ring = circle(cx, STEP * 0.5);
                draw_focus_ring(&p.st.surface, ring, p.tokens.radii.sm, p.tokens, 1.0);
            }
            push_row(p, hit, action, controls);
        }
    }

    g1.end(p, y);

    section_heading(p, y, p.lang.t("tb.style_glass"));
    let mut g2 = InsetGroup::begin(p, *y, th + labeled_seg_row_h(p.tokens) + sh);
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
    group_segmented_row(
        &mut g2,
        p,
        y,
        Some("app.glass_preset"),
        Some(p.lang.t("settings.glass_preset")),
        &[
            (
                p.lang.t("app.glass_clear"),
                cfg.theme.glass_preset == GlassPreset::Clear,
                ControlAction::SetGlassPreset(GlassPreset::Clear),
            ),
            (
                p.lang.t("perf.balanced"),
                cfg.theme.glass_preset == GlassPreset::Balanced,
                ControlAction::SetGlassPreset(GlassPreset::Balanced),
            ),
            (
                p.lang.t("app.glass_tinted"),
                cfg.theme.glass_preset == GlassPreset::Tinted,
                ControlAction::SetGlassPreset(GlassPreset::Tinted),
            ),
            (
                p.lang.t("widgets.timer_custom"),
                cfg.theme.glass_preset == GlassPreset::Custom,
                ControlAction::SetGlassPreset(GlassPreset::Custom),
            ),
        ],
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
    g2.end(p, y);

    section_heading(p, y, p.lang.t("set.sec_visual"));
    let mut g3 = InsetGroup::begin(p, *y, tiles_row_h() + labeled_seg_row_h(p.tokens) + sh);
    let active_preset = CornerPreset::from_scale(cfg.theme.effective_radius_scale());
    let items = [
        (p.lang.t("app_cfg.corner_sharp"), CornerPreset::Sharp),
        (p.lang.t("app_cfg.corner_balanced"), CornerPreset::Balanced),
        (p.lang.t("app_cfg.corner_macos"), CornerPreset::MacOS),
        (p.lang.t("app_cfg.corner_liquid"), CornerPreset::Liquid),
    ]
    .map(|(label, c)| {
        (
            label,
            active_preset == Some(c),
            ControlAction::SetCornerPreset(c),
        )
    });
    group_tiles_row(
        &mut g3,
        p,
        y,
        "app.corner_preset",
        &items,
        controls,
        corner_tile,
    );
    group_segmented_row(
        &mut g3,
        p,
        y,
        Some("app.density"),
        Some(p.lang.t("app_cfg.density")),
        &[
            (
                p.lang.t("app_cfg.compact"),
                cfg.theme.ui_density == UiDensity::Compact,
                ControlAction::SetUiDensity(UiDensity::Compact),
            ),
            (
                p.lang.t("app_cfg.comfortable"),
                cfg.theme.ui_density == UiDensity::Comfortable,
                ControlAction::SetUiDensity(UiDensity::Comfortable),
            ),
            (
                p.lang.t("app_cfg.spacious"),
                cfg.theme.ui_density == UiDensity::Spacious,
                ControlAction::SetUiDensity(UiDensity::Spacious),
            ),
        ],
        controls,
    );
    group_slider_row(
        &mut g3,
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
    g3.end(p, y);

    let adv_open = p.st.advanced_geometry_open;
    let adv_h = if adv_open {
        sh * 3.0 + th + labeled_seg_row_h(p.tokens)
    } else {
        0.0
    };
    let mut g5 = InsetGroup::begin(p, *y, th + adv_h);
    // Rarely changed fine-tuning stays folded
    let title = p.lang.t("settings.advanced_geometry");
    let action = ControlAction::ToggleAdvancedGeometry;
    group_disclosure_row(&mut g5, p, y, title, adv_open, action, controls);
    if adv_open {
        group_slider_row(
            &mut g5,
            p,
            y,
            "app.tint_strength",
            p.lang.t("app.tint_strength_title"),
            p.lang.t("app.tint_strength_desc"),
            SliderKind::GlassTintStrength,
            cfg,
            bat,
            sliders,
        );
        group_segmented_row(
            &mut g5,
            p,
            y,
            Some("app.chromatic_edge"),
            Some(p.lang.t("app.chromatic_edge_title")),
            &[
                (
                    p.lang.t("common.off"),
                    cfg.theme.chromatic_edge == ChromaticEdgeMode::Off,
                    ControlAction::SetChromaticEdge(ChromaticEdgeMode::Off),
                ),
                (
                    p.lang.t("media.beat_rim_subtle"),
                    cfg.theme.chromatic_edge == ChromaticEdgeMode::Subtle,
                    ControlAction::SetChromaticEdge(ChromaticEdgeMode::Subtle),
                ),
                (
                    p.lang.t("app.chromatic_prism"),
                    cfg.theme.chromatic_edge == ChromaticEdgeMode::Prism,
                    ControlAction::SetChromaticEdge(ChromaticEdgeMode::Prism),
                ),
            ],
            controls,
        );
        group_slider_row(
            &mut g5,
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
            &mut g5,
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
            &mut g5,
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
            None,
        );
    }
    g5.end(p, y);
}

// ── 5b. Wallpaper Studio ────────────────────────────────────────────────────────────────────

fn draw_rounded_bitmap(
    st: &SettingsState,
    bmp: &glass_gfx::IconBitmap,
    rect: D2D_RECT_F,
    radius: f32,
) {
    let ctx = &st.surface.d2d_ctx;
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    let Ok(geom) = (unsafe { st.surface.d2d_factory.CreateRoundedRectangleGeometry(&rr) }) else {
        unsafe {
            ctx.DrawBitmap(
                &bmp.bitmap,
                Some(&rect),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        }
        return;
    };
    let mut params = D2D1_LAYER_PARAMETERS1 {
        contentBounds: rect,
        geometricMask: std::mem::ManuallyDrop::new(Some(geom.into())),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity: 1.0,
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    {
        struct LayerPop<'a>(&'a windows::Win32::Graphics::Direct2D::ID2D1DeviceContext);
        impl Drop for LayerPop<'_> {
            fn drop(&mut self) {
                unsafe {
                    self.0.PopLayer();
                }
            }
        }
        unsafe {
            ctx.PushLayer(&params, None);
        }
        let _guard = LayerPop(ctx);
        unsafe {
            ctx.DrawBitmap(
                &bmp.bitmap,
                Some(&rect),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        }
    }
    // SAFETY: `PopLayer` has already executed via `_guard` drop above, so releasing the
    // owned `ID2D1Geometry` COM reference cannot leave a dangling mask pointer.
    unsafe {
        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
    }
}

/// "Display 1 (Primary)" in the user's language.
pub(crate) fn wallpaper_monitor_name(
    m: &glass_win_shell::WallpaperMonitorInfo,
    lang: UiLang,
) -> String {
    let name = format!("{} {}", lang.t("monitor.display_n"), m.number);
    if m.is_primary {
        format!("{name} ({})", lang.t("monitor.primary"))
    } else {
        name
    }
}

fn draw_wallpaper_hero_preview(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let cfg = &p.st.config;
    let wp = &cfg.wallpaper;
    let w = (p.cx1 - p.cx0).max(260.0);
    let hero_h = (w * 0.40).clamp(188.0, 248.0);
    let hero_r = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + hero_h,
    };
    let rad = p.tokens.radii.card.max(16.0);
    let effective_path = if !p.st.wp.selected_path.is_empty() {
        p.st.wp.selected_path.as_str()
    } else if !wp.active_wallpaper.is_empty() {
        wp.active_wallpaper.as_str()
    } else {
        p.st.wp.current_os.wallpaper_path.as_str()
    };

    if p.is_visible(hero_r) {
        let rr = D2D1_ROUNDED_RECT {
            rect: hero_r,
            radiusX: rad,
            radiusY: rad,
        };
        if wp.mode == WallpaperMode::SolidColor {
            let c = wp.solid_color;
            let fill = D2D1_COLOR_F {
                r: c[0] as f32 / 255.0,
                g: c[1] as f32 / 255.0,
                b: c[2] as f32 / 255.0,
                a: 1.0,
            };
            if let Ok(br) = p.st.surface.get_or_create_brush(fill) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(&rr, &br);
                }
            }
        } else if let Some((ref h_path, _hd, _hb, ref bmp)) = p.st.wp.hero_bitmap {
            if h_path.eq_ignore_ascii_case(effective_path) {
                draw_rounded_bitmap(p.st, bmp, hero_r, rad);
            } else if let Some(tbmp) = p.st.wp.thumbs.peek(effective_path) {
                draw_rounded_bitmap(p.st, tbmp, hero_r, rad);
            } else {
                preview_wallpaper(p, hero_r, rad);
            }
        } else if let Some(tbmp) = p.st.wp.thumbs.peek(effective_path) {
            draw_rounded_bitmap(p.st, tbmp, hero_r, rad);
        } else {
            preview_wallpaper(p, hero_r, rad);
        }

        // Subtle live dimming overlay when hero bitmap hasn't re-baked yet.
        let need_live_dim = wp.mode != WallpaperMode::SolidColor
            && wp.dim_pct > 0
            && !p.st.wp.hero_bitmap.as_ref().is_some_and(|(hp, hd, _, _)| {
                hp.eq_ignore_ascii_case(effective_path) && *hd == wp.dim_pct
            });
        if need_live_dim {
            let dim_col = D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: (wp.dim_pct as f32 / 100.0).clamp(0.0, 0.45),
            };
            if let Ok(br) = p.st.surface.get_or_create_brush(dim_col) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(&rr, &br);
                }
            }
        }

        let analysis = if wp.mode == WallpaperMode::SolidColor {
            let c = wp.solid_color;
            let lum = glass_core::wcag_relative_luminance([
                c[0] as f32 / 255.0,
                c[1] as f32 / 255.0,
                c[2] as f32 / 255.0,
                1.0,
            ]);
            WallpaperColorAnalysis {
                dominant_accent: c,
                avg_luminance: lum,
                ui_luminance: lum,
            }
        } else {
            p.st.wp
                .thumb_analysis
                .get(effective_path)
                .copied()
                .unwrap_or_default()
        };
        let eff_dim = if wp.mode == WallpaperMode::SolidColor {
            0
        } else {
            wp.dim_pct
        };
        // Popovers follow what is under them, so the preview has to do the same.
        let hero_glass = {
            let gain = 1.0 - eff_dim.min(40) as f32 / 100.0;
            let luma = (analysis.avg_luminance * gain.powf(2.2)).clamp(0.0, 1.0);
            DesignTokens::over_backdrop(
                &cfg.theme,
                Some(glass_core::BackdropLuma {
                    dark: luma,
                    bright: luma,
                }),
            )
        };

        // Miniature Top Bar inside the hero preview
        let bar_h = 22.0;
        let bar_r = D2D_RECT_F {
            left: hero_r.left + 10.0,
            top: hero_r.top + 8.0,
            right: hero_r.right - 10.0,
            bottom: hero_r.top + 8.0 + bar_h,
        };
        let density = ((cfg.theme.glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
        let top_bg =
            SurfaceRole::DesktopChrome.base_rgba(hero_glass.dark, cfg.theme.glass_preset, density);
        let tint_s = cfg.theme.effective_glass_tint_strength();
        let blend_tint = |base: [f32; 4]| -> D2D1_COLOR_F {
            let a = cfg.theme.accent_color;
            D2D1_COLOR_F {
                r: base[0] * (1.0 - tint_s) + a[0] * tint_s,
                g: base[1] * (1.0 - tint_s) + a[1] * tint_s,
                b: base[2] * (1.0 - tint_s) + a[2] * tint_s,
                a: base[3],
            }
        };
        let bar_rr = D2D1_ROUNDED_RECT {
            rect: bar_r,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        if let Ok(br) = p.st.surface.get_or_create_brush(blend_tint(top_bg)) {
            unsafe {
                p.st.surface.d2d_ctx.FillRoundedRectangle(&bar_rr, &br);
            }
        }
        draw_specular_rim(&p.st.surface, bar_r, 11.0, &hero_glass, 0.72);
        let clock_r = if p.rtl {
            D2D_RECT_F {
                left: bar_r.left + 10.0,
                top: bar_r.top,
                right: bar_r.left + 84.0,
                bottom: bar_r.bottom,
            }
        } else {
            D2D_RECT_F {
                left: bar_r.right - 84.0,
                top: bar_r.top,
                right: bar_r.right - 10.0,
                bottom: bar_r.bottom,
            }
        };
        p.st.surface.draw_tabular_line(
            "12:45",
            glass_core::T_CAPTION,
            FontWeight::SemiBold,
            if p.rtl {
                TextAlign::Leading
            } else {
                TextAlign::Trailing
            },
            false,
            clock_r,
            hero_glass.text,
        );
        let brand_r = if p.rtl {
            D2D_RECT_F {
                left: bar_r.right - 110.0,
                top: bar_r.top,
                right: bar_r.right - 10.0,
                bottom: bar_r.bottom,
            }
        } else {
            D2D_RECT_F {
                left: bar_r.left + 10.0,
                top: bar_r.top,
                right: bar_r.left + 110.0,
                bottom: bar_r.bottom,
            }
        };
        draw_text_line(
            p.st,
            "GlassShell",
            glass_core::T_CAPTION,
            FontWeight::SemiBold,
            if p.rtl {
                TextAlign::Trailing
            } else {
                TextAlign::Leading
            },
            p.rtl,
            brand_r,
            hero_glass.text,
        );

        // Floating miniature Liquid Glass card reflecting real user theme settings
        let pill_w = 196.0_f32.min(w - 40.0);
        let pill_h = 74.0;
        let pill_x = (hero_r.left + hero_r.right - pill_w) * 0.5;
        let pill_y = (hero_r.top + hero_r.bottom - pill_h) * 0.5 + 4.0;
        let pill_r = D2D_RECT_F {
            left: pill_x,
            top: pill_y,
            right: pill_x + pill_w,
            bottom: pill_y + pill_h,
        };
        let pill_rad = hero_glass.radii.inner(rad, 8.0).clamp(10.0, 20.0);
        let pill_bg = SurfaceRole::FloatingPopover.base_rgba(
            hero_glass.dark,
            cfg.theme.glass_preset,
            density,
        );
        let pill_rr = D2D1_ROUNDED_RECT {
            rect: pill_r,
            radiusX: pill_rad,
            radiusY: pill_rad,
        };
        preview_shadow(p, pill_r, pill_rad);
        if let Ok(br) = p.st.surface.get_or_create_brush(blend_tint(pill_bg)) {
            unsafe {
                p.st.surface.d2d_ctx.FillRoundedRectangle(&pill_rr, &br);
            }
        }
        let rim_strength = match cfg.theme.chromatic_edge {
            ChromaticEdgeMode::Off => 0.45,
            ChromaticEdgeMode::Subtle => 0.90,
            ChromaticEdgeMode::Prism => 1.25,
        };
        draw_specular_rim(&p.st.surface, pill_r, pill_rad, &hero_glass, rim_strength);
        draw_text_line(
            p.st,
            p.lang.t("widgets.clock_theme_glass"),
            glass_core::T_SECONDARY,
            FontWeight::SemiBold,
            TextAlign::Leading,
            p.rtl,
            D2D_RECT_F {
                left: pill_r.left + 14.0,
                top: pill_r.top + 14.0,
                right: pill_r.right - 64.0,
                bottom: pill_r.top + 34.0,
            },
            hero_glass.text,
        );
        p.st.surface.draw_tabular_line(
            &format!("{:.0}%", cfg.theme.glass_opacity * 100.0),
            glass_core::T_CAPTION,
            FontWeight::Regular,
            TextAlign::Leading,
            false,
            D2D_RECT_F {
                left: pill_r.left + 14.0,
                top: pill_r.top + 36.0,
                right: pill_r.right - 64.0,
                bottom: pill_r.top + 56.0,
            },
            hero_glass.text_secondary,
        );
        let toggle_slot = D2D_RECT_F {
            left: pill_r.right - 56.0,
            top: pill_r.top + 25.0,
            right: pill_r.right - 12.0,
            bottom: pill_r.top + 49.0,
        };
        draw_toggle(
            &p.st.surface,
            toggle_slot,
            1.0,
            ControlState::normal(),
            &hero_glass,
            1.0,
        );

        // Bottom-left Readability Pill computed from wallpaper luminance
        let readability = evaluate_readability(analysis, p.tokens.dark, eff_dim);
        let (badge_txt, badge_tone) = match readability {
            WallpaperReadability::HighContrast => (
                format!("✓ {}", p.lang.t("wp.readability_high")),
                SemanticBadgeTone::Success,
            ),
            WallpaperReadability::BrightConsiderDim => (
                p.lang.t("wp.readability_bright").to_string(),
                SemanticBadgeTone::Amber,
            ),
            WallpaperReadability::DarkConsiderLight => (
                p.lang.t("wp.readability_dark").to_string(),
                SemanticBadgeTone::Accent,
            ),
        };
        let pill_badge_w =
            p.st.cached_font(
                p.tokens.typography.badge,
                FontWeight::SemiBold,
                TextAlign::Center,
                p.rtl,
            )
            .map(|f| p.st.surface.measure_text_width(&badge_txt, &f) + 26.0)
            .unwrap_or(140.0)
            .clamp(108.0, (w - 28.0).max(120.0));
        let badge_r = if p.rtl {
            D2D_RECT_F {
                left: hero_r.right - 12.0 - pill_badge_w,
                top: hero_r.bottom - 32.0,
                right: hero_r.right - 12.0,
                bottom: hero_r.bottom - 10.0,
            }
        } else {
            D2D_RECT_F {
                left: hero_r.left + 12.0,
                top: hero_r.bottom - 32.0,
                right: hero_r.left + 12.0 + pill_badge_w,
                bottom: hero_r.bottom - 10.0,
            }
        };
        let badge_bg = if p.tokens.dark {
            D2D1_COLOR_F {
                r: 0.08,
                g: 0.08,
                b: 0.10,
                a: 0.86,
            }
        } else {
            D2D1_COLOR_F {
                r: 0.96,
                g: 0.97,
                b: 0.98,
                a: 0.94,
            }
        };
        let brr = D2D1_ROUNDED_RECT {
            rect: badge_r,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        if let Ok(br) = p.st.surface.get_or_create_brush(badge_bg) {
            unsafe {
                p.st.surface.d2d_ctx.FillRoundedRectangle(&brr, &br);
            }
        }
        draw_semantic_badge(&p.st.surface, badge_r, &badge_txt, badge_tone, p.tokens);
        draw_specular_rim(&p.st.surface, badge_r, 11.0, p.tokens, 0.65);
        draw_specular_rim(&p.st.surface, hero_r, rad, p.tokens, 1.0);
    }
    *y += hero_h + 12.0;

    // Action row. A chosen picture is applied by the Apply Changes bar.
    let btn_h = 32.0;
    let has_prev = !wp.previous_windows_wallpaper.trim().is_empty()
        || wp.previous_windows_solid_color.is_some();
    let btns: [(&str, ButtonVariant, bool, ControlAction); 3] = [
        (
            p.lang.t("wp.extract_accent"),
            ButtonVariant::Secondary,
            wp.mode != WallpaperMode::SolidColor && !effective_path.is_empty(),
            ControlAction::ExtractWallpaperAccent,
        ),
        (
            p.lang.t("wp.restore_prev"),
            ButtonVariant::Secondary,
            has_prev && !p.st.wp.busy,
            ControlAction::RestorePreviousWallpaper,
        ),
        (
            p.lang.t("wp.import_images"),
            ButtonVariant::Secondary,
            !p.st.wp.busy,
            ControlAction::ImportWallpaperImages,
        ),
    ];
    let gap = 8.0;
    let start = if p.rtl { p.cx1 } else { p.cx0 };
    let mut x = start;
    for (label, variant, enabled, action) in btns {
        let bw = button_w(p, label).max(84.0);
        let over = if p.rtl {
            x - bw < p.cx0
        } else {
            x + bw > p.cx1
        };
        if over && x != start {
            x = start;
            *y += btn_h + gap;
        }
        let r = if p.rtl {
            let rr = D2D_RECT_F {
                left: x - bw,
                top: *y,
                right: x,
                bottom: *y + btn_h,
            };
            x = rr.left - gap;
            rr
        } else {
            let rr = D2D_RECT_F {
                left: x,
                top: *y,
                right: x + bw,
                bottom: *y + btn_h,
            };
            x = rr.right + gap;
            rr
        };
        if p.is_visible(r) {
            draw_button(
                &p.st.surface,
                r,
                label,
                variant,
                ControlState {
                    hovered: enabled && p.is_hovered(r),
                    pressed: enabled && p.is_pressed(r),
                    focused: enabled && p.is_ctrl_focused(controls.len()),
                    disabled: !enabled,
                },
                p.tokens,
                1.0,
                p.rtl,
            );
            if enabled && r.bottom > p.view_top && r.top < p.view_bottom {
                controls.push(HitControl {
                    rect: p.clip(r),
                    action,
                    focusable: true,
                });
            }
        }
    }
    *y += btn_h + p.tokens.space.md;
}

fn render_wallpaper(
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
    let haptics_ok = has_haptic_touchpad();
    group_toggle_row_ex(
        &mut grp,
        p,
        y,
        "anim.haptics",
        p.lang.t("anim.haptics"),
        if haptics_ok {
            p.lang.t("anim.haptics_desc")
        } else {
            p.lang.t("anim.haptics_unsupported")
        },
        haptics_ok && cfg.general.haptics_enabled,
        haptics_ok,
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

// ── 8. Battery & Power ───────────────────────────────────────────────────────────────────────

// ── 9. PowerTools ────────────────────────────────────────────────────────────────────────────

// ── 10. Notifications & Privacy ──────────────────────────────────────────────────────────────

// ── 11. Backup & Restore ─────────────────────────────────────────────────────────────────────

fn render_backup_restore(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let _ = p.note_setting_y("bak.export_import", *y);
    let _ = p.note_setting_y("bak.create_now", *y);
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("bak.create_now"),
                ControlAction::CreateQuickBackup,
                ButtonVariant::Primary,
            ),
            (
                p.lang.t("backup.export_zip"),
                ControlAction::ExportBackupZip,
                ButtonVariant::Secondary,
            ),
            (
                p.lang.t("backup.import_zip"),
                ControlAction::ImportBackupFile,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );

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

    button_row(
        p,
        y,
        &[(
            p.lang.t("bak.open_folder"),
            ControlAction::OpenBackupsDir,
            ButtonVariant::Secondary,
        )],
        controls,
    );

    section_heading(p, y, p.lang.t("bak.available"));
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
                let del_w = button_w(p, p.lang.t("common.delete")).max(76.0);
                let rst_w = button_w(p, p.lang.t("common.restore")).max(82.0);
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
                    "v{} · {:.1} KB · {}",
                    b.app_version,
                    b.size_bytes as f64 / 1024.0,
                    status_lbl
                );
                p.st.surface.draw_tabular_line(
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
                if rst_r.bottom > p.view_top && rst_r.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: p.clip(rst_r),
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
                if del_r.bottom > p.view_top && del_r.top < p.view_bottom {
                    controls.push(HitControl {
                        rect: p.clip(del_r),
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

fn measure_label_w(p: &PageCtx, text: &str) -> f32 {
    p.st.cached_font(
        p.tokens.typography.body,
        FontWeight::SemiBold,
        TextAlign::Center,
        p.rtl,
    )
    .map(|fmt| p.st.surface.measure_text_width(text, &fmt))
    .unwrap_or_else(|| text.chars().count() as f32 * 7.2)
}

/// Width of a `draw_button` that shows its whole label.
fn button_w(p: &PageCtx, label: &str) -> f32 {
    (measure_label_w(p, label) + 26.0).ceil()
}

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
    render_privacy(p, controls, y);

    // The list opens by itself when it holds old files to move or remove.
    let legacy = |e: &FootprintEntry| e.ownership == OwnershipStatus::DetectedLegacy;
    let open = p.st.footprint_open || p.st.manifest.entries.iter().any(legacy);
    p.note_setting_y("fp.manifest", *y);
    section_heading(p, y, p.lang.t("fp.files_title"));
    let title = format!("{} {}", p.st.manifest.entries.len(), p.lang.t("fp.tracked"));
    let mut g = InsetGroup::begin(p, *y, toggle_row_h(p.tokens));
    let action = ControlAction::ToggleFootprintList;
    group_disclosure_row(&mut g, p, y, &title, open, action, controls);
    g.end(p, y);

    let entries = p.st.manifest.entries.clone();
    if open && !entries.is_empty() {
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
                // Single right-aligned status/size pill (no redundant [Owned]/[Required] clutter)
                let (pill_lbl, pill_tone) = footprint_status_pill(&entry, p.lang);
                let is_autostart_active =
                    p.st.autostart_enabled && entry.location.contains(r"\Run\GlassShell");
                let is_legacy_appdata = entry.ownership == OwnershipStatus::DetectedLegacy
                    && (entry.name.contains("Legacy %APPDATA%")
                        || entry.location.contains(r"AppData\Roaming\GlassShell"));
                let badge_w = measure_badge_w(p, &pill_lbl);
                let rm_w = if is_legacy_appdata {
                    button_w(p, p.lang.t("sheet.legacy_migrate_btn")).max(138.0)
                } else {
                    button_w(p, p.lang.t("fp.remove_autostart")).max(118.0)
                };
                let badge_h = 18.0_f32;
                let badge_top = *y + 8.0;
                let title_top = *y + 7.0;
                let title_bot = *y + 27.0;

                let title_r = if p.rtl {
                    let br = D2D_RECT_F {
                        left: p.cx0 + pad,
                        top: badge_top,
                        right: p.cx0 + pad + badge_w,
                        bottom: badge_top + badge_h,
                    };
                    draw_semantic_badge(&p.st.surface, br, &pill_lbl, pill_tone, p.tokens);
                    let mut left_x = br.right + 6.0;
                    if is_autostart_active || is_legacy_appdata {
                        let btn_lbl = if is_legacy_appdata {
                            p.lang.t("sheet.legacy_migrate_btn")
                        } else {
                            p.lang.t("fp.remove_autostart")
                        };
                        let btn_act = if is_legacy_appdata {
                            ControlAction::MigrateLegacyAppData
                        } else {
                            ControlAction::RemoveAutostartIntegration
                        };
                        let rm_r = D2D_RECT_F {
                            left: left_x,
                            top: *y + 5.0,
                            right: left_x + rm_w,
                            bottom: *y + 29.0,
                        };
                        draw_button(
                            &p.st.surface,
                            rm_r,
                            btn_lbl,
                            ButtonVariant::Secondary,
                            ControlState {
                                hovered: p.is_hovered(rm_r),
                                pressed: p.is_pressed(rm_r),
                                ..ControlState::normal()
                            },
                            p.tokens,
                            1.0,
                            p.rtl,
                        );
                        if rm_r.bottom > p.view_top && rm_r.top < p.view_bottom {
                            controls.push(HitControl {
                                rect: p.clip(rm_r),
                                action: btn_act,
                                focusable: true,
                            });
                        }
                        left_x = rm_r.right + 8.0;
                    }
                    D2D_RECT_F {
                        left: left_x,
                        top: title_top,
                        right: p.cx1 - pad,
                        bottom: title_bot,
                    }
                } else {
                    let br = D2D_RECT_F {
                        left: p.cx1 - pad - badge_w,
                        top: badge_top,
                        right: p.cx1 - pad,
                        bottom: badge_top + badge_h,
                    };
                    draw_semantic_badge(&p.st.surface, br, &pill_lbl, pill_tone, p.tokens);
                    let mut right_x = br.left - 8.0;
                    if is_autostart_active || is_legacy_appdata {
                        let btn_lbl = if is_legacy_appdata {
                            p.lang.t("sheet.legacy_migrate_btn")
                        } else {
                            p.lang.t("fp.remove_autostart")
                        };
                        let btn_act = if is_legacy_appdata {
                            ControlAction::MigrateLegacyAppData
                        } else {
                            ControlAction::RemoveAutostartIntegration
                        };
                        let rm_r = D2D_RECT_F {
                            left: right_x - rm_w,
                            top: *y + 5.0,
                            right: right_x,
                            bottom: *y + 29.0,
                        };
                        draw_button(
                            &p.st.surface,
                            rm_r,
                            btn_lbl,
                            ButtonVariant::Secondary,
                            ControlState {
                                hovered: p.is_hovered(rm_r),
                                pressed: p.is_pressed(rm_r),
                                ..ControlState::normal()
                            },
                            p.tokens,
                            1.0,
                            p.rtl,
                        );
                        if rm_r.bottom > p.view_top && rm_r.top < p.view_bottom {
                            controls.push(HitControl {
                                rect: p.clip(rm_r),
                                action: btn_act,
                                focusable: true,
                            });
                        }
                        right_x = rm_r.left - 8.0;
                    }
                    D2D_RECT_F {
                        left: p.cx0 + pad,
                        top: title_top,
                        right: right_x.max(p.cx0 + pad + 40.0),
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
                    glass_core::footprint::purpose_key(&entry.purpose)
                        .map_or(entry.purpose.as_str(), |key| p.lang.t(key)),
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
        &[(
            p.lang.t("fp.export_manifest"),
            ControlAction::ExportManifest,
            ButtonVariant::Secondary,
        )],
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
        ][..if p.st.store_package { 2 } else { 3 }],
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
    if p.st.store_package {
        render_store_updates(p, controls, y);
    } else {
        render_own_updates(p, controls, y);
    }

    render_whats_new_card(p, controls, y);
    render_community(p, controls, y);
}

/// The Store installs the updates of its package, so there is nothing to choose here.
fn render_store_updates(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    // Search knows these rows of the portable copy. Here all of them lead to this group.
    for id in ["upd.channel", "upd.auto_checks", "upd.check_now"] {
        p.note_setting_y(id, *y);
    }
    let title = format!("{APP_NAME} {APP_VERSION}");
    let desc = p.lang.t("upd.store_desc");
    let mut g = InsetGroup::begin(p, *y, info_row_h(p.tokens));
    group_info_row(&mut g, p, y, None, &title, desc, false);
    g.end(p, y);
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("upd.open_store"),
                ControlAction::OpenStoreUpdates,
                ButtonVariant::Primary,
            ),
            (
                p.lang.t("upd.changelog"),
                ControlAction::OpenChangelog,
                ButtonVariant::Secondary,
            ),
        ],
        controls,
    );
}

fn render_own_updates(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let status_title = match &p.st.update_status {
        UpdateUiStatus::Idle => format!("{APP_NAME} {APP_VERSION}"),
        UpdateUiStatus::Checking => p.lang.t("upd.checking").to_string(),
        UpdateUiStatus::Result(UpdateCheckResult::UpToDate { current, latest }) => {
            glass_core::updater::format_up_to_date_status(
                p.lang.t("upd.up_to_date"),
                p.lang.t("upd.newer_than_latest_fmt"),
                current,
                latest.as_deref(),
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
        // No date when the GitHub API did not answer and only the manifest is known.
        [rel.published_at.as_str(), &size_mb, verify_badge]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    } else {
        format!("MIT · 2026 leqsiii · {verify_badge}")
    };

    let ch = p.st.config.updates.channel;
    let upd_grp_h = info_row_h(p.tokens) + labeled_seg_row_h(p.tokens) + toggle_row_h(p.tokens);
    let mut upd_grp = InsetGroup::begin(p, *y, upd_grp_h);
    group_info_row(&mut upd_grp, p, y, None, &status_title, &sub_info, false);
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
    let has_release = p.st.latest_release.is_some();
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("updates.check_now"),
                ControlAction::CheckForUpdates,
                if has_release {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Primary
                },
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
            let notes_preview = preview_lines.join(" · ");
            let mut notes_grp = InsetGroup::begin(p, *y, info_row_h(p.tokens));
            group_info_row(
                &mut notes_grp,
                p,
                y,
                None,
                &notes_title,
                &notes_preview,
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
            "",
            false,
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
}

fn render_community(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    section_heading(p, y, p.lang.t("upd.sec_community"));
    let _ = p.note_setting_y("upd.report_bug", *y);
    let _ = p.note_setting_y("upd.feedback", *y);
    button_row(
        p,
        y,
        &[
            (
                p.lang.t("upd.report_bug"),
                ControlAction::ReportBug,
                ButtonVariant::Secondary,
            ),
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
    let _ = p.note_setting_y("upd.support", *y);
    let mut g = InsetGroup::begin(p, *y, toggle_row_h(p.tokens));
    let open = Some((p.lang.t("common.open_verb"), ControlAction::OpenDonate));
    let (title, desc) = (p.lang.t("upd.support"), p.lang.t("upd.support_desc"));
    group_action_row(&mut g, p, y, title, desc, open, controls);
    g.end(p, y);
}

fn render_whats_new_card(p: &mut PageCtx, controls: &mut Vec<HitControl>, y: &mut f32) {
    let hdr_h = 34.0;
    let row_h = 56.0;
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
        let btn_w = button_w(p, p.lang.t("common.open_verb")).max(104.0);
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
        if btn_r.bottom > p.view_top && btn_r.top < p.view_bottom {
            controls.push(HitControl {
                rect: p.clip(btn_r),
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
            let show_beta = item.id == "lyrics";
            let beta_txt = p.lang.t("common.beta");
            let beta_w = if show_beta {
                measure_badge_w(p, beta_txt)
            } else {
                0.0
            };
            let (title_l, title_r, beta_opt) = if show_beta {
                if p.rtl {
                    (
                        row.left + pad + beta_w + 8.0,
                        row.right - pad,
                        Some(D2D_RECT_F {
                            left: row.left + pad,
                            top: row.top + 5.0,
                            right: row.left + pad + beta_w,
                            bottom: row.top + 21.0,
                        }),
                    )
                } else {
                    (
                        row.left + pad,
                        row.right - pad - beta_w - 8.0,
                        Some(D2D_RECT_F {
                            left: row.right - pad - beta_w,
                            top: row.top + 5.0,
                            right: row.right - pad,
                            bottom: row.top + 21.0,
                        }),
                    )
                }
            } else {
                (row.left + pad, row.right - pad, None)
            };
            draw_text_line(
                p.st,
                p.lang.t(item.title_key),
                p.tokens.typography.secondary,
                FontWeight::SemiBold,
                TextAlign::Leading,
                p.rtl,
                D2D_RECT_F {
                    left: title_l,
                    top: row.top + 5.0,
                    right: title_r,
                    bottom: row.top + 22.0,
                },
                p.tokens.text,
            );
            if let Some(br) = beta_opt {
                draw_mini_badge(
                    &p.st.surface,
                    br,
                    beta_txt,
                    StatusTone::Warning,
                    p.tokens,
                    1.0,
                    p.rtl,
                );
            }
            if let (Some(df), Ok(sb)) = (
                p.st.cached_font(
                    p.tokens.typography.caption,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    p.rtl,
                ),
                p.st.surface.get_or_create_brush(p.tokens.text_secondary),
            ) {
                p.st.surface.draw_text_wrapped_ellipsis(
                    p.lang.t(item.desc_key),
                    &df,
                    D2D_RECT_F {
                        left: row.left + pad,
                        top: row.top + 22.0,
                        right: row.right - pad,
                        bottom: row.bottom - 5.0,
                    },
                    &sb,
                );
            }
            if row.bottom > p.view_top && row.top < p.view_bottom {
                controls.push(HitControl {
                    rect: p.clip(row),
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

/// A small desktop with one app window per zone.
fn draw_zones_preview(p: &PageCtx, rect: D2D_RECT_F, zones: &[SpaceZoneRect], active: bool) {
    const EDGE: f32 = 4.0;
    const GAP: f32 = 1.5;
    preview_wallpaper(p, rect, p.tokens.radii.sm);
    let w = (rect.right - rect.left - EDGE * 2.0).max(1.0);
    let h = (rect.bottom - rect.top - EDGE * 2.0).max(1.0);
    for z in zones {
        let left = rect.left + EDGE + z.x * w + GAP;
        let top = rect.top + EDGE + z.y * h + GAP;
        let zone = D2D_RECT_F {
            left,
            top,
            right: (left + z.w * w - GAP * 2.0).max(left + 3.0),
            bottom: (top + z.h * h - GAP * 2.0).max(top + 3.0),
        };
        draw_preview_window(p, zone, false);
        if active {
            if let Ok(b) = p.st.surface.get_or_create_brush(p.tokens.accent) {
                // SAFETY: called inside the surface's active draw session.
                unsafe {
                    p.st.surface.d2d_ctx.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: zone,
                            radiusX: 5.0,
                            radiusY: 5.0,
                        },
                        &b,
                        1.5,
                        None,
                    );
                }
            }
        }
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

#[cfg(test)]
fn preview_card_rect(cx0: f32, cx1: f32, y: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: cx0,
        top: y,
        right: cx1.max(cx0 + 120.0),
        bottom: y + h.max(32.0),
    }
}

fn mini_banner_toast_rect(
    screen: D2D_RECT_F,
    pos: glass_core::NotificationBannerPosition,
) -> D2D_RECT_F {
    let tw = 188.0_f32;
    let th = 46.0_f32;
    let pad = 10.0_f32;
    let (left, top) = match pos {
        glass_core::NotificationBannerPosition::TopCenter => {
            ((screen.left + screen.right - tw) * 0.5, screen.top + pad)
        }
        glass_core::NotificationBannerPosition::TopRight => {
            (screen.right - pad - tw, screen.top + pad)
        }
        glass_core::NotificationBannerPosition::BottomLeft => {
            (screen.left + pad, screen.bottom - pad - th)
        }
        glass_core::NotificationBannerPosition::BottomCenter => (
            (screen.left + screen.right - tw) * 0.5,
            screen.bottom - pad - th,
        ),
        glass_core::NotificationBannerPosition::BottomRight => {
            (screen.right - pad - tw, screen.bottom - pad - th)
        }
    };
    D2D_RECT_F {
        left,
        top,
        right: left + tw,
        bottom: top + th,
    }
}

/// Backdrop of every live preview: a small desktop with a wallpaper.
fn draw_preview_stage(p: &PageCtx, stage: D2D_RECT_F) {
    preview_wallpaper(p, stage, p.tokens.radii.card);
}

fn preview_wallpaper(p: &PageCtx, stage: D2D_RECT_F, r: f32) {
    let ramp = if p.tokens.dark {
        glass_core::PREVIEW_WALLPAPER_DARK
    } else {
        glass_core::PREVIEW_WALLPAPER_LIGHT
    };
    let stop = |position: f32, c: [u8; 3]| D2D1_GRADIENT_STOP {
        position,
        color: rgb8(c),
    };
    let stops = [stop(0.0, ramp[0]), stop(0.55, ramp[1]), stop(1.0, ramp[2])];
    let from = D2D_POINT_2F {
        x: stage.left,
        y: stage.top,
    };
    let to = D2D_POINT_2F {
        x: stage.right,
        y: stage.bottom,
    };
    if let Ok(b) =
        p.st.surface
            .get_or_create_multi_stop_gradient(from, to, &stops)
    {
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            p.st.surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: stage,
                    radiusX: r,
                    radiusY: r,
                },
                &b,
            );
        }
    }
}

/// A soft shadow around a glass panel, drawn outside it so the glass itself stays clear.
fn preview_shadow(p: &PageCtx, rect: D2D_RECT_F, radius: f32) {
    let black = D2D1_COLOR_F {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    let strength = p.glass.effects.shadow_opacity * 0.28;
    for i in 0..5 {
        let out = i as f32 + 0.5;
        let fade = 1.0 - i as f32 / 5.0;
        let Ok(b) =
            p.st.surface
                .get_or_create_brush(color_with_alpha(black, strength * fade * fade))
        else {
            return;
        };
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            p.st.surface.d2d_ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: rect.left - out,
                        top: rect.top - out + 1.0,
                        right: rect.right + out,
                        bottom: rect.bottom + out + 1.0,
                    },
                    radiusX: radius + out,
                    radiusY: radius + out,
                },
                &b,
                1.0,
                None,
            );
        }
    }
}

fn rgb8(c: [u8; 3]) -> D2D1_COLOR_F {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    D2D1_COLOR_F { r, g, b, a: 1.0 }
}

const WHITE: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

fn preview_text(
    p: &PageCtx,
    text: &str,
    size: f32,
    weight: FontWeight,
    align: TextAlign,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    draw_text_line(p.st, text, size, weight, align, p.rtl, rect, color);
}

/// The menu bar strip that tells the reader which edge of the desktop is the top.
fn preview_menu_bar(p: &PageCtx, stage: D2D_RECT_F) -> D2D_RECT_F {
    let bar = D2D_RECT_F {
        left: stage.left + 6.0,
        top: stage.top + 6.0,
        right: stage.right - 6.0,
        bottom: stage.top + 24.0,
    };
    fill_round(p, bar, 6.0, p.glass.popover_glass());
    let text = D2D_RECT_F {
        left: bar.left + 8.0,
        right: bar.right - 8.0,
        ..bar
    };
    for (s, w, align) in [
        (APP_NAME, FontWeight::SemiBold, TextAlign::Leading),
        ("22:41", FontWeight::Medium, TextAlign::Trailing),
    ] {
        preview_text(p, s, glass_core::T_CAPTION, w, align, text, p.glass.text);
    }
    bar
}

/// An app icon: a coloured tile with a white glyph.
const PREVIEW_START: usize = 7;
const PREVIEW_LAUNCHPAD: usize = 8;
const PREVIEW_CALENDAR: usize = 9;
const PREVIEW_WINDOW: usize = 10;

fn preview_app_tile(p: &PageCtx, tile: D2D_RECT_F, app: usize) {
    use glass_core::icon_tile as c;
    use glass_gfx as g;
    let s = tile.right - tile.left;
    let colors = [
        c::BLUE,
        c::PINK,
        c::GREEN,
        c::ORANGE,
        c::PURPLE,
        c::TEAL,
        c::GRAY,
        c::INDIGO,
        c::GRAY,
    ];
    let s26 = s * 0.26;
    if app == PREVIEW_CALENDAR {
        // A white sheet with a red head and the day.
        fill_round(p, tile, s26, WHITE);
        let part = |l: f32, t: f32, r: f32, b: f32| D2D_RECT_F {
            left: tile.left + s * l,
            top: tile.top + s * t,
            right: tile.left + s * r,
            bottom: tile.top + s * b,
        };
        fill_round(p, part(0.24, 0.16, 0.76, 0.27), s * 0.05, rgb8(c::RED));
        for (row, cols) in [(0.42, 3), (0.62, 2)] {
            for col in 0..cols {
                let l = 0.22 + 0.21 * col as f32;
                fill_round(
                    p,
                    part(l, row, l + 0.13, row + 0.13),
                    s * 0.03,
                    rgb8(c::GRAY),
                );
            }
        }
        return;
    }
    if app == PREVIEW_WINDOW {
        // A minimized window: a small picture of it.
        let win = D2D_RECT_F {
            top: tile.top + s * 0.14,
            bottom: tile.bottom - s * 0.14,
            ..tile
        };
        fill_round(p, win, s * 0.10, p.glass.bg_primary);
        minis::stroke_round(p, win, s * 0.10, p.glass.text_secondary, 1.0);
        for (i, w) in [(0, 0.5), (1, 0.7), (2, 0.4)] {
            let top = win.top + s * (0.18 + 0.17 * i as f32);
            let line = D2D_RECT_F {
                left: win.left + s * 0.14,
                top,
                right: win.left + s * (0.14 + w),
                bottom: top + s * 0.07,
            };
            fill_round(p, line, s * 0.03, p.glass.text_secondary);
        }
        return;
    }
    let color = colors[app.min(colors.len() - 1)];
    fill_round(p, tile, s * 0.26, rgb8(color));
    glass_gfx::draw_glass_sheen(&p.st.surface, tile, s * 0.26, p.glass, true, 1.0);
    let (x, y) = (
        (tile.left + tile.right) * 0.5,
        (tile.top + tile.bottom) * 0.5,
    );
    let (surface, sz) = (&p.st.surface, s * 0.56);
    // Decorative preview: a glyph that fails to draw leaves a plain tile.
    let _ = match app {
        0 => g::draw_vec_file_doc(surface, x, y, sz, WHITE, false),
        1 => g::draw_vec_music_note(surface, x, y, sz, WHITE),
        2 => g::draw_vec_phone(surface, x, y, sz, WHITE),
        3 => g::draw_vec_sun(surface, x, y, sz, WHITE),
        4 => g::draw_vec_file_image(surface, x, y, sz, WHITE),
        5 => g::draw_vec_search(surface, x, y, sz, WHITE),
        6 => g::draw_vec_gear(surface, x, y, sz, WHITE),
        PREVIEW_START => g::draw_vec_glass_emblem(surface, x, y, sz, WHITE),
        _ => g::draw_vec_widgets_grid(surface, x, y, sz, WHITE),
    };
}

/// A glass panel on the desktop with the user's glass, tint, corners, accent and beat glow.
fn draw_appearance_live_preview(p: &PageCtx, stage: D2D_RECT_F) {
    let cfg = &p.st.config;
    if p.is_visible(stage) {
        let bar = preview_menu_bar(p, stage);
        let cx = (stage.left + stage.right) * 0.5;
        let cy = (bar.bottom + stage.bottom) * 0.5;
        let panel = D2D_RECT_F {
            left: cx - 160.0,
            top: cy - 44.0,
            right: cx + 160.0,
            bottom: cy + 44.0,
        };
        let r = p.glass.radii.card;
        preview_shadow(p, panel, r);
        fill_round(
            p,
            panel,
            r,
            p.glass.window_glass(SurfaceRole::FloatingPopover),
        );
        draw_specular_rim(&p.st.surface, panel, r, p.glass, 1.0);
        let row = |top: f32| D2D_RECT_F {
            left: panel.left + 14.0,
            top,
            right: panel.right - 14.0,
            bottom: top + 24.0,
        };
        let (first, second) = (row(panel.top + 14.0), row(panel.top + 50.0));
        let preset = match cfg.theme.glass_preset {
            GlassPreset::Clear => p.lang.t("app.glass_clear"),
            GlassPreset::Balanced => p.lang.t("perf.balanced"),
            GlassPreset::Tinted => p.lang.t("app.glass_tinted"),
            GlassPreset::Custom => p.lang.t("widgets.timer_custom"),
        };
        preview_text(
            p,
            p.lang.t("settings.glass_preset"),
            p.glass.typography.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            first,
            p.glass.text,
        );
        preview_text(
            p,
            &format!("{preset} · {:.0}%", cfg.theme.glass_opacity * 100.0),
            p.glass.typography.secondary,
            FontWeight::Regular,
            TextAlign::Trailing,
            first,
            p.glass.text_secondary,
        );
        preview_text(
            p,
            p.lang.t("app_cfg.accent_color"),
            p.glass.typography.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            second,
            p.glass.text,
        );
        let toggle = if p.rtl {
            D2D_RECT_F {
                right: second.left + 38.0,
                ..second
            }
        } else {
            D2D_RECT_F {
                left: second.right - 38.0,
                ..second
            }
        };
        draw_toggle(
            &p.st.surface,
            toggle,
            1.0,
            ControlState::normal(),
            p.glass,
            1.0,
        );
    }
}

fn fill_round(p: &PageCtx, rect: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
    if let Ok(b) = p.st.surface.get_or_create_brush(color) {
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            p.st.surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: radius,
                    radiusY: radius,
                },
                &b,
            );
        }
    }
}

/// A miniature glass panel lit like the real ones.
fn preview_glass(p: &PageCtx, rect: D2D_RECT_F, radius: f32) {
    preview_shadow(p, rect, radius);
    fill_round(p, rect, radius, p.glass.popover_glass());
    draw_specular_rim(&p.st.surface, rect, radius, p.glass, 0.7);
}

fn draw_dock_live_preview(p: &PageCtx, rect: D2D_RECT_F) {
    let cfg = &p.st.config.dock;
    if p.is_visible(rect) {
        const SCALE: f32 = 0.52;
        let general = &p.st.config.general;
        // The buttons and the end of the Dock follow their settings.
        let mut tiles: Vec<usize> = Vec::with_capacity(10);
        tiles.extend(cfg.show_start_button.then_some(PREVIEW_START));
        tiles.extend(cfg.show_launchpad_button.then_some(PREVIEW_LAUNCHPAD));
        tiles.extend((cfg.show_search_button && general.spotlight_enabled).then_some(5));
        tiles.extend([0, 1, 2, 4]);
        if cfg.show_right_section {
            tiles.extend(cfg.show_calendar_tile.then_some(PREVIEW_CALENDAR));
            tiles.extend(cfg.show_minimized_windows.then_some(PREVIEW_WINDOW));
        }
        let count = tiles.len();
        let ico = cfg.icon_size * SCALE;
        let gap = cfg.icon_spacing * SCALE;
        let pad = 7.0;
        let cx = (rect.left + rect.right) * 0.5;
        let bottom = rect.bottom - 12.0;
        let pointer =
            p.st.hover_pos
                .filter(|_| p.is_hovered(rect))
                .map_or(cx, |(x, _)| x);
        let peak = (cfg.max_icon_size / cfg.icon_size.max(1.0)).clamp(1.0, 2.0);
        let reach = (cfg.magnification_range * SCALE).max(1.0);
        let rest_w = count as f32 * ico + (count - 1) as f32 * gap;
        let size_at = |i: usize| {
            let at = cx - rest_w * 0.5 + i as f32 * (ico + gap) + ico * 0.5;
            let d = ((at - pointer).abs() / reach).min(1.0);
            let k = (d * std::f32::consts::FRAC_PI_2).cos();
            (ico * (1.0 + (peak - 1.0) * k * k)).min(rect.bottom - rect.top - 26.0)
        };
        let sizes: Vec<f32> = (0..count).map(size_at).collect();
        let inner_w = sizes.iter().sum::<f32>() + (count - 1) as f32 * gap;
        let cap = D2D_RECT_F {
            left: cx - inner_w * 0.5 - pad,
            top: bottom - ico - pad * 2.0,
            right: cx + inner_w * 0.5 + pad,
            bottom,
        };
        let rad = (cfg.corner_radius * SCALE).clamp(6.0, (cap.bottom - cap.top) * 0.5);
        preview_glass(p, cap, rad);
        let mut x = cap.left + pad;
        for (app, s) in tiles.into_iter().zip(sizes) {
            let tile = D2D_RECT_F {
                left: x,
                top: bottom - pad - s,
                right: x + s,
                bottom: bottom - pad,
            };
            preview_app_tile(p, tile, app);
            // Dots mark running apps, as in the Dock itself.
            if app < 3 {
                let mid = x + s * 0.5;
                let dot = D2D_RECT_F {
                    left: mid - 1.3,
                    top: bottom - 5.0,
                    right: mid + 1.3,
                    bottom: bottom - 2.4,
                };
                fill_round(p, dot, 1.3, p.glass.text);
            }
            x += s + gap;
        }
        if cfg.visualizer_beat_border {
            let (vs, ve) = glass_gfx::resolve_visualizer_duo_colors(
                p.st.config.media.visualizer_palette,
                None,
                None,
                p.tokens.accent,
                p.st.config.media.visualizer_duo,
            );
            glass_gfx::draw_beat_reactive_rim_duo_intensity(
                &p.st.surface,
                cap,
                rad,
                vs,
                ve,
                0.72,
                true,
                p.tokens,
                p.st.config.media.beat_rim_intensity.multiplier(),
            );
        }
    }
}

fn draw_topbar_live_preview(p: &PageCtx, rect: D2D_RECT_F) {
    if p.is_visible(rect) {
        draw_bar_with_island(p, rect);
    }
}

/// The user's own bar, with the Island when it sits there. The pages of both show this picture.
fn draw_bar_with_island(p: &PageCtx, rect: D2D_RECT_F) {
    let tb = &p.st.config.topbar;
    let bh = tb.height.clamp(24.0, 38.0);
    let bar_r = D2D_RECT_F {
        left: rect.left + 12.0,
        top: rect.top + 10.0,
        right: rect.right - 12.0,
        bottom: rect.top + 10.0 + bh,
    };
    let style = TopBarStyle::from_config(tb);
    let bg = match style {
        TopBarStyle::Glass => p.glass.popover_glass(),
        TopBarStyle::AdaptiveGlass => color_with_alpha(p.glass.accent, 0.46),
        TopBarStyle::SolidSeamless => D2D1_COLOR_F {
            a: 1.0,
            ..p.glass.bg_primary
        },
    };
    fill_round(p, bar_r, p.tokens.radii.sm, bg);
    let clk = if tb.clock_24h {
        if tb.clock_show_seconds {
            "22:41:08"
        } else {
            "22:41"
        }
    } else if tb.clock_show_seconds {
        "10:41:08 PM"
    } else {
        "10:41 PM"
    };
    // The date is in digits, so it needs no translation.
    let clk = if tb.clock_show_date {
        format!("23.12  {clk}")
    } else {
        clk.to_string()
    };
    let island = (tb.glass_island_enabled && tb.glass_island.mode == GlassIslandMode::TopBarNotch)
        .then(|| minis::island_pill_rect(p, rect, bar_r.top));
    draw_topbar_preview_modules(p, bar_r, &clk, island);
    if let Some(pill) = island {
        minis::draw_island_pill(p, pill);
    }
}

/// The bar's visible modules in their real zones and order, so edits show up at once.
fn draw_topbar_preview_modules(
    p: &PageCtx,
    bar: D2D_RECT_F,
    clock: &str,
    island: Option<D2D_RECT_F>,
) {
    use glass_core::TopBarZone;
    let surface = &p.st.surface;
    let Some(font) = p.st.cached_font(
        p.tokens.typography.secondary,
        FontWeight::Medium,
        TextAlign::Center,
        p.rtl,
    ) else {
        return;
    };
    let cy = (bar.top + bar.bottom) * 0.5;
    let gap = 9.0;
    let icon = 13.0;
    let battery = p.st.config.battery.effective_display_mode();
    let fahrenheit = p.st.config.topbar.weather.use_fahrenheit;
    for zone in [TopBarZone::Left, TopBarZone::Center, TopBarZone::Right] {
        let items: Vec<(TopBarModuleId, bool, &str, bool, f32)> =
            p.st.topbar_modules
                .modules
                .iter()
                .filter(|m| m.zone == zone && m.mode != ModuleVisibility::Hidden)
                .filter_map(|m| {
                    let id = TopBarModuleId::from_str(&m.id)?;
                    let text = match id {
                        TopBarModuleId::ActiveApp => APP_NAME,
                        TopBarModuleId::Clock => clock,
                        TopBarModuleId::KeyboardLayout => "EN",
                        TopBarModuleId::Battery if battery != BatteryDisplayMode::IconOnly => "80%",
                        TopBarModuleId::Weather if fahrenheit => "70°",
                        TopBarModuleId::Weather => "21°",
                        _ => "",
                    };
                    let glyph = text.is_empty()
                        || id == TopBarModuleId::Weather
                        || (id == TopBarModuleId::Battery
                            && battery == BatteryDisplayMode::IconAndPercent);
                    let text_w = if text.is_empty() {
                        0.0
                    } else {
                        surface.measure_text_width(text, &font)
                    };
                    let both = if glyph && text_w > 0.0 { 4.0 } else { 0.0 };
                    let w = text_w + both + if glyph { icon } else { 0.0 };
                    Some((id, m.mode == ModuleVisibility::Show, text, glyph, w))
                })
                .collect();
        let total: f32 = items.iter().map(|i| i.4 + gap).sum::<f32>() - gap;
        let mut next = match (zone, island) {
            // The Island takes the middle, and what was there stands beside it.
            (TopBarZone::Center, Some(pill)) => pill.left - gap - total,
            (TopBarZone::Center, None) => (bar.left + bar.right - total) * 0.5,
            (TopBarZone::Left, _) => bar.left + 12.0,
            (TopBarZone::Right, _) => bar.right - 12.0 - total,
        };
        for (id, always, text, glyph, w) in items {
            let x = next;
            next += w + gap;
            // As in the bar: no room beside the Island, no module.
            if island.is_some_and(|pill| x < pill.right + gap && x + w > pill.left - gap) {
                continue;
            }
            let x = if p.rtl {
                bar.left + bar.right - x - w
            } else {
                x
            };
            // Contextual modules appear only when needed, so they are drawn fainter.
            let ink = color_with_alpha(p.glass.text, if always { 1.0 } else { 0.45 });
            let mut text_x = x;
            if glyph {
                draw_module_glyph(surface, id, x + icon * 0.5, cy, icon, ink);
                text_x += icon + 4.0;
            }
            if !text.is_empty() {
                draw_text_line(
                    p.st,
                    text,
                    p.tokens.typography.secondary,
                    FontWeight::Medium,
                    TextAlign::Center,
                    p.rtl,
                    D2D_RECT_F {
                        left: text_x - 4.0,
                        top: bar.top,
                        right: x + w + 4.0,
                        bottom: bar.bottom,
                    },
                    ink,
                );
            }
        }
    }
}

fn draw_module_glyph(
    s: &glass_gfx::GfxSurface,
    id: TopBarModuleId,
    x: f32,
    y: f32,
    sz: f32,
    c: D2D1_COLOR_F,
) {
    use glass_gfx as g;
    // Decorative preview: a glyph that fails to draw leaves a gap, nothing depends on it.
    let _ = match id {
        TopBarModuleId::Logo => g::draw_vec_glass_emblem(s, x, y, sz, c),
        TopBarModuleId::MediaPlayer => g::draw_vec_music_note(s, x, y, sz, c),
        TopBarModuleId::AudioEqualizer => g::draw_vec_mixer_sliders(s, x, y, sz, c),
        TopBarModuleId::SystemTray => g::draw_vec_shelf_tray(s, x, y, sz, c),
        TopBarModuleId::Microphone => g::draw_vec_mic(s, x, y, sz, c, false),
        TopBarModuleId::KeepAwake => g::draw_vec_coffee(s, x, y, sz, c),
        TopBarModuleId::Bluetooth => g::draw_vec_bluetooth_ex(s, x, y, sz, c, true),
        TopBarModuleId::Display => g::draw_vec_display(s, x, y, sz, c),
        TopBarModuleId::Search => g::draw_vec_search(s, x, y, sz, c),
        TopBarModuleId::Wifi => g::draw_vec_wifi(s, x, y, sz, c),
        TopBarModuleId::Battery => g::draw_vec_battery_glyph(s, x, y, sz, c),
        TopBarModuleId::Volume => g::draw_vec_speaker(s, x, y, sz, c, false),
        TopBarModuleId::Weather => g::draw_vec_sun(s, x, y, sz, c),
        TopBarModuleId::ControlCenter => g::draw_vec_control_center(s, x, y, sz, c),
        TopBarModuleId::ActiveApp | TopBarModuleId::KeyboardLayout | TopBarModuleId::Clock => {
            Ok(())
        }
    };
}

/// Window thumbnails open above the Dock icon under the pointer.
fn draw_previews_live_preview(p: &PageCtx, stage: D2D_RECT_F) {
    const APPS: [(usize, &str); 3] = [(0, "Explorer"), (1, "Spotify"), (4, "Photos")];
    let cfg = &p.st.config.dock;
    if p.is_visible(stage) {
        let cx = (stage.left + stage.right) * 0.5;
        let dock = D2D_RECT_F {
            left: cx - 56.0,
            top: stage.bottom - 42.0,
            right: cx + 56.0,
            bottom: stage.bottom - 8.0,
        };
        preview_glass(p, dock, 11.0);
        for (i, (app, _)) in APPS.into_iter().enumerate() {
            let left = dock.left + 7.0 + i as f32 * 37.0;
            let tile = D2D_RECT_F {
                left,
                top: dock.top + 5.0,
                right: left + 24.0,
                bottom: dock.top + 29.0,
            };
            preview_app_tile(p, tile, app);
        }
        let count = if cfg.show_window_previews {
            APPS.len()
        } else {
            0
        };
        let cw = cfg.preview_card_size.clamp(140.0, 320.0) * 0.52;
        let ch = if cfg.preview_compact_mode { 30.0 } else { 78.0 };
        let gap = 8.0;
        let total = count as f32 * (cw + gap) - gap;
        let bottom = dock.top - 9.0;
        for (i, (app, name)) in APPS.into_iter().enumerate().take(count) {
            let left = cx - total * 0.5 + i as f32 * (cw + gap);
            let card = D2D_RECT_F {
                left,
                top: bottom - ch,
                right: left + cw,
                bottom,
            };
            preview_glass(p, card, p.glass.radii.control);
            let icon = D2D_RECT_F {
                left: card.left + 8.0,
                top: card.top + 7.0,
                right: card.left + 24.0,
                bottom: card.top + 23.0,
            };
            preview_app_tile(p, icon, app);
            preview_text(
                p,
                name,
                glass_core::T_CAPTION,
                FontWeight::SemiBold,
                TextAlign::Leading,
                D2D_RECT_F {
                    left: icon.right + 6.0,
                    top: icon.top,
                    right: card.right - 6.0,
                    bottom: icon.bottom,
                },
                p.glass.text,
            );
            if !cfg.preview_compact_mode {
                let shot = D2D_RECT_F {
                    left: card.left + 8.0,
                    top: icon.bottom + 6.0,
                    right: card.right - 8.0,
                    bottom: card.bottom - 8.0,
                };
                draw_preview_window(p, shot, app == 1 && cfg.preview_media_controls);
            }
        }
    }
}

/// A tiny app window: title bar dots, a sidebar and lines of content, or player buttons.
fn draw_preview_window(p: &PageCtx, shot: D2D_RECT_F, player: bool) {
    fill_round(p, shot, 5.0, p.tokens.bg_primary);
    let ink = |a: f32| color_with_alpha(p.tokens.text, a);
    if player {
        let (x, y) = (
            (shot.left + shot.right) * 0.5,
            (shot.top + shot.bottom) * 0.5,
        );
        // Decorative preview: nothing depends on these glyphs.
        let _ = glass_gfx::draw_vec_media_prev(&p.st.surface, x - 24.0, y, 12.0, ink(0.8));
        let _ = glass_gfx::draw_vec_media_pause(&p.st.surface, x, y, 14.0, ink(1.0));
        let _ = glass_gfx::draw_vec_media_next(&p.st.surface, x + 24.0, y, 12.0, ink(0.8));
        return;
    }
    let bar = |left: f32, top: f32, w: f32, a: f32| {
        fill_round(
            p,
            D2D_RECT_F {
                left,
                top,
                right: (left + w).min(shot.right - 6.0),
                bottom: top + 3.0,
            },
            1.5,
            ink(a),
        );
    };
    let w = shot.right - shot.left;
    let split = shot.left + w * 0.30;
    for i in 0..4 {
        let top = shot.top + 9.0 + i as f32 * 10.0;
        if top + 6.0 > shot.bottom {
            break;
        }
        bar(shot.left + 6.0, top, w * 0.18, 0.22);
        bar(split, top, w * [0.58, 0.44, 0.52, 0.30][i], 0.40);
    }
}

/// Three real motions side by side: an icon growing in the Dock, a panel opening from the Top Bar
/// and a window taking a new size.
fn draw_animations_live_preview(p: &PageCtx, controls: &mut Vec<HitControl>, stage: D2D_RECT_F) {
    if p.is_visible(stage) {
        // The springs may overshoot, which is the point of the preview.
        let spring = |i: usize| p.st.anim_preview_springs[i].value.max(0.0);
        let col_w = (stage.right - stage.left) / 3.0;
        let base = stage.bottom - 30.0;
        let mid = |i: f32| {
            let i = if p.rtl { 2.0 - i } else { i };
            stage.left + col_w * (i + 0.5)
        };

        let cx = mid(0.0);
        let grow = 22.0 + 14.0 * spring(0);
        let dock_w = 22.0 * 2.0 + grow + 12.0 + 16.0;
        let dock = D2D_RECT_F {
            left: cx - dock_w * 0.5,
            top: base - 34.0,
            right: cx + dock_w * 0.5,
            bottom: base,
        };
        preview_glass(p, dock, 10.0);
        let mut x = dock.left + 8.0;
        for (app, size) in [(0, 22.0), (1, grow), (4, 22.0)] {
            let tile = D2D_RECT_F {
                left: x,
                top: base - 6.0 - size,
                right: x + size,
                bottom: base - 6.0,
            };
            preview_app_tile(p, tile, app);
            x += size + 6.0;
        }

        let cx = mid(1.0);
        let strip = D2D_RECT_F {
            left: cx - 62.0,
            top: stage.top + 34.0,
            right: cx + 62.0,
            bottom: stage.top + 48.0,
        };
        preview_glass(p, strip, 5.0);
        let line = |left: f32, y: f32, w: f32| {
            let r = D2D_RECT_F {
                left,
                top: y - 1.5,
                right: left + w,
                bottom: y + 1.5,
            };
            fill_round(p, r, 1.5, color_with_alpha(p.glass.text, 0.55));
        };
        let bar_y = (strip.top + strip.bottom) * 0.5;
        line(strip.left + 7.0, bar_y, 22.0);
        line(cx - 7.0, bar_y, 14.0);
        line(strip.right - 21.0, bar_y, 14.0);
        // As a real panel of the bar: whole from the first frame, with what is inside it.
        let open = spring(1);
        if open > 0.02 {
            let _fade = p.st.surface.push_opacity_layer(open, stage);
            let k = glass_gfx::WINDOW_ENTER_SCALE + (1.0 - glass_gfx::WINDOW_ENTER_SCALE) * open;
            let top = strip.bottom + 5.0 - glass_gfx::POPOVER_ENTER_SLIDE_DIP * (1.0 - open);
            let panel = D2D_RECT_F {
                left: cx - 40.0 * k,
                top,
                right: cx + 40.0 * k,
                bottom: top + (base - strip.bottom - 9.0) * k,
            };
            preview_glass(p, panel, 9.0);
            for (i, w) in [38.0, 28.0, 34.0].into_iter().enumerate() {
                let y = panel.top + (panel.bottom - panel.top) * (i as f32 + 0.5) / 3.0;
                let dot = D2D_RECT_F {
                    left: panel.left + 9.0,
                    top: y - 5.0,
                    right: panel.left + 19.0,
                    bottom: y + 5.0,
                };
                let on = if i == 0 { 1.0 } else { 0.35 };
                fill_round(p, dot, 5.0, color_with_alpha(p.glass.accent, on));
                line(dot.right + 6.0, y, w * k);
            }
        }
        let cx = mid(2.0);
        let k = spring(2);
        let (w, h) = (48.0 + 52.0 * k, 28.0 + 26.0 * k);
        let window = D2D_RECT_F {
            left: cx - w * 0.5,
            top: base - h,
            right: cx + w * 0.5,
            bottom: base,
        };
        draw_preview_window(p, window, false);

        for (i, tab) in [SettingsTab::Dock, SettingsTab::TopBar, SettingsTab::Spaces]
            .into_iter()
            .enumerate()
        {
            let cx = mid(i as f32);
            preview_text(
                p,
                tab.label(p.lang),
                glass_core::T_CAPTION,
                FontWeight::SemiBold,
                TextAlign::Center,
                D2D_RECT_F {
                    left: cx - col_w * 0.5,
                    top: base + 6.0,
                    right: cx + col_w * 0.5,
                    bottom: stage.bottom - 6.0,
                },
                p.glass.text,
            );
        }

        let label = p.lang.t("anim.preview_replay");
        let btn_w = (measure_label_w(p, label) + 22.0).max(64.0);
        let btn = D2D_RECT_F {
            left: stage.right - 10.0 - btn_w,
            top: stage.top + 8.0,
            right: stage.right - 10.0,
            bottom: stage.top + 30.0,
        };
        let hovered = p.is_hovered(btn);
        preview_glass(p, btn, 11.0);
        if hovered {
            fill_round(p, btn, 11.0, p.glass.surface_hover);
        }
        preview_text(
            p,
            label,
            glass_core::T_CAPTION,
            FontWeight::SemiBold,
            TextAlign::Center,
            btn,
            p.glass.text,
        );
        if btn.bottom > p.view_top && btn.top < p.view_bottom {
            controls.push(HitControl {
                rect: p.clip(btn),
                action: ControlAction::ReplayAnimationPreview,
                focusable: true,
            });
        }
    }
}

/// A banner in the corner of the desktop where real ones will appear.
fn draw_notifications_live_preview(p: &PageCtx, stage: D2D_RECT_F) {
    if p.is_visible(stage) {
        let bar = preview_menu_bar(p, stage);
        if p.st.config.notifications.enabled {
            let desktop = D2D_RECT_F {
                top: bar.bottom - 4.0,
                ..stage
            };
            let toast = mini_banner_toast_rect(desktop, p.st.config.notifications.banner_position);
            preview_glass(p, toast, p.glass.radii.control);
            let mid = (toast.top + toast.bottom) * 0.5;
            let icon_left = if p.rtl {
                toast.right - 36.0
            } else {
                toast.left + 10.0
            };
            let icon = D2D_RECT_F {
                left: icon_left,
                top: mid - 13.0,
                right: icon_left + 26.0,
                bottom: mid + 13.0,
            };
            preview_app_tile(p, icon, 1);
            let text = D2D_RECT_F {
                left: if p.rtl {
                    toast.left + 10.0
                } else {
                    icon.right + 9.0
                },
                right: if p.rtl {
                    icon.left - 9.0
                } else {
                    toast.right - 10.0
                },
                ..toast
            };
            let (title_r, sub_r) = glass_gfx::text_pair_rects(text, p.glass);
            preview_text(
                p,
                "Spotify",
                p.glass.typography.secondary,
                FontWeight::SemiBold,
                TextAlign::Leading,
                title_r,
                p.glass.text,
            );
            preview_text(
                p,
                p.lang.t("media.title"),
                glass_core::T_CAPTION,
                FontWeight::Regular,
                TextAlign::Leading,
                sub_r,
                p.glass.text_secondary,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_new_badge_belongs_to_a_setting() {
        for id in super::NEW_SETTINGS {
            assert!(
                crate::search::SEARCH_INDEX.iter().any(|e| e.id == *id),
                "{id} is not a setting"
            );
        }
    }

    #[test]
    fn the_sidebar_widens_with_larger_text_only() {
        assert_eq!(side_w(0.85), 240.0);
        assert_eq!(side_w(1.0), 240.0);
        assert_eq!(side_w(1.25) - 240.0, SIDE_LABEL_W * 0.25);
    }

    use super::*;
    use glass_core::footprint::FootprintKind;

    fn sample_entry(ownership: OwnershipStatus, size_bytes: u64, exists: bool) -> FootprintEntry {
        FootprintEntry {
            name: "Item".into(),
            location: "Data/Item".into(),
            kind: FootprintKind::Directory,
            purpose: "Test".into(),
            required: false,
            optional: true,
            user_enabled: true,
            removable: true,
            ownership,
            size_bytes,
            exists,
        }
    }

    #[test]
    fn footprint_status_pill_emits_single_semantic_pill() {
        let mb = sample_entry(OwnershipStatus::ConfirmedOwned, 8_912_896, true);
        let (lbl, tone) = footprint_status_pill(&mb, UiLang::En);
        assert_eq!(lbl, "8.5 MB");
        assert_eq!(tone, SemanticBadgeTone::Success);

        let kb = sample_entry(OwnershipStatus::ConfirmedOwned, 4_096, true);
        let (lbl, tone) = footprint_status_pill(&kb, UiLang::En);
        assert_eq!(lbl, "4.0 KB");
        assert_eq!(tone, SemanticBadgeTone::Success);

        let active = sample_entry(OwnershipStatus::ConfirmedOwned, 0, true);
        let (lbl, tone) = footprint_status_pill(&active, UiLang::En);
        assert_eq!(lbl, UiLang::En.t("set.active"));
        assert_eq!(tone, SemanticBadgeTone::Success);

        let missing = sample_entry(OwnershipStatus::ConfirmedOwned, 0, false);
        let (lbl, tone) = footprint_status_pill(&missing, UiLang::En);
        assert_eq!(lbl, UiLang::En.t("set.not_present"));
        assert_eq!(tone, SemanticBadgeTone::Neutral);

        let legacy = sample_entry(OwnershipStatus::DetectedLegacy, 128, true);
        let (lbl, tone) = footprint_status_pill(&legacy, UiLang::En);
        assert_eq!(lbl, UiLang::En.t("fp.legacy"));
        assert_eq!(tone, SemanticBadgeTone::Amber);
    }

    #[test]
    fn split_title_shortcut_extracts_parenthesized_hotkey() {
        assert_eq!(
            split_title_shortcut("Color Picker  (Win+Shift+C)"),
            ("Color Picker", Some("Win+Shift+C"))
        );
        assert_eq!(
            split_title_shortcut("Quick Look (Space)"),
            ("Quick Look", Some("Space"))
        );
        assert_eq!(split_title_shortcut("Keep Awake"), ("Keep Awake", None));
    }

    #[test]
    fn live_preview_cards_stay_positive_and_within_content_bounds() {
        let cx0 = 24.0_f32;
        let cx1 = 680.0_f32;
        for h in [64.0_f32, 68.0, 74.0, 82.0, 88.0, 96.0] {
            let r = preview_card_rect(cx0, cx1, 12.0, h);
            assert!(r.left >= cx0 && r.right <= cx1);
            assert!(r.right - r.left > 200.0);
            assert!((r.bottom - r.top - h).abs() < 0.01);
        }
        // The sample banner sits strictly inside the preview stage for all positions.
        let screen = preview_card_rect(cx0, cx1, 12.0, 104.0);
        for pos in glass_core::NotificationBannerPosition::ALL.iter().copied() {
            let toast = mini_banner_toast_rect(screen, pos);
            assert!(toast.left >= screen.left && toast.right <= screen.right);
            assert!(toast.top >= screen.top && toast.bottom <= screen.bottom);
            assert!(toast.right > toast.left && toast.bottom > toast.top);
        }
    }
}
