//! Redesigned Settings Center category pages and live search results in
//! macOS-style Inset Grouped Lists, rendered natively on
//! Direct3D 11 + Direct2D + DirectComposition via `glass_gfx::DesignTokens`.

mod appearance_page;
mod backup_page;
mod previews;
mod spaces_page;
mod updates_page;
mod wallpaper_page;

use crate::model::{
    current_usable_width_key, ControlAction, DockVisibility, FocusTarget, HitControl,
    SettingsState, SettingsTab, SliderKind, SliderTrack, TopBarStyle, UpdateUiStatus,
    WallpaperFilter,
};
pub(crate) use appearance_page::wallpaper_monitor_name;
use appearance_page::{draw_rounded_bitmap, draw_wallpaper_hero_preview, render_appearance};
use backup_page::{
    button_w, measure_badge_w, measure_label_w, render_backup_restore, render_footprint_cleanup,
};
use glass_core::footprint::{FootprintEntry, OwnershipStatus};
use glass_core::meta::{has_release_signing_public_key, APP_NAME, APP_VERSION};
use glass_core::paths;
use glass_core::updater::UpdateCheckResult;
use glass_core::ClockDateStyle;
use glass_core::IslandScreen;
use glass_core::WinKeyTarget;
use glass_core::{
    resolve_dock_monitor_index, resolve_topbar_primary_index, topbar_split_screens,
    topbar_zone_mask, SplitCenter,
};
use glass_core::{
    AppConfig, BatteryDisplayMode, BeatRimIntensity, ChromaticEdgeMode, CornerPreset,
    DockGlintStyle, DockMonitorMode, GlassIslandMode, GlassPreset, LogLevel, ModuleVisibility,
    SemanticBadgeTone, SpaceZoneRect, SurfaceRole, ThemeMode, TopBarModuleId, TopBarMonitorMode,
    UiDensity, UiLang, UpdateChannel, VisualizerPalette, WallpaperFit, WallpaperMode,
    CURRENT_HIGHLIGHTS, WALLPAPER_SLIDESHOW_INTERVALS,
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
use previews::{
    draw_animations_live_preview, draw_appearance_live_preview, draw_bar_with_island,
    draw_dock_live_preview, draw_preview_window, draw_previews_live_preview,
    draw_topbar_live_preview, fill_round, preview_app_tile, preview_glass,
};
use spaces_page::render_spaces;
use updates_page::{render_community, render_own_updates, render_whats_new_card};
use wallpaper_page::render_wallpaper;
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
    let text_scale = glass_gfx::global_accessibility().effective_text_scale(text_scale);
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
            | "dock.always_desktop"
            | "dock.auto_hide_fs"
            | "dock.start_btn"
            | "dock.launchpad_btn"
            | "dock.search_btn"
            | "prev.enabled"
            | "prev.media"
            | "media.visualizer_beat_border"
            | "media.beat_glow_island"
            | "media.beat_glow_widget"
            | "dock.visualizer_beat_border"
            | "topbar.enable"
            | "topbar.clock_24h"
            | "topbar.clock_date"
            | "topbar.clock_date_style"
            | "topbar.clock_seconds"
            | "topbar.clock_centered"
            | "topbar.weather_enabled"
            | "topbar.weather_fahrenheit"
            | "island.show_devices"
            | "island.show_media"
            | "island.show_notifs"
            | "island.show_privacy"
            | "island.show_timers"
            | "island.show_transfers"
            | "win_tb.auto_hide"
            | "win_tb.badges"
            | "win_tb.small_icons"
            | "win_tb.task_view"
            | "win_tb.widgets"
            | "app.blur"
            | "anim.enabled"
            | "bat.show_topbar"
            | "notif.enabled"
            | "notif.updates"
            | "notif.media"
            | "notif.battery"
            | "notif.sounds"
            | "upd.auto_checks"
            | "wp.slideshow_shuffle"
            | "wp.slideshow_pause_on_battery"
    )
}

/// The line under the title of a slider or a choice that its title does not explain.
fn row_note(p: &PageCtx, id: &str) -> Option<&'static str> {
    use glass_core::DockMonitorMode::Follow;
    let key = match id {
        "dock.monitor" if p.st.config.dock.monitor_mode == Follow => "disp.follow_note",
        "topbar.monitor" | "dock.monitor" | "start_menu.monitor" | "island.screen" => "disp.where",
        "dock.mag_range"
        | "dock.reveal_width"
        | "dock.reveal_delay"
        | "dock.auto_hide_delay"
        | "prev.hover_delay"
        | "prev.hide_delay"
        | "prev.max_cards" => crate::search::SEARCH_INDEX
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.desc_key)?,
        _ => return None,
    };
    Some(p.lang.t(key))
}

/// Labels are measured in the size of the title; a note is set smaller.
fn note_w(p: &PageCtx, note: &str) -> f32 {
    measure_label_w(p, note) * p.tokens.typography.secondary / p.tokens.typography.body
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
    "topbar.clock_date_style",
    "topbar.cursor_light",
    "topbar.usable_width",
    "anim.cursor_blur",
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
        "",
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
        let text_room = room - 18.0 - new_w;
        // A note that would be cut off even beside the shortest track is left out.
        let note = row_note(p, setting_id).filter(|n| note_w(p, n) <= text_room - 150.0 - val_w);
        let text_w = measure_label_w(p, title).max(note.map_or(0.0, |n| note_w(p, n)));
        let slot_w = (text_room - text_w).clamp(150.0 + val_w, 236.0 + val_w) + new_w;
        let slot = draw_settings_row(
            &p.st.surface,
            row,
            title,
            note,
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
    let note = setting_id.and_then(|id| row_note(p, id));
    let draw_row = |p: &PageCtx, slot_w: f32| {
        let note = note.filter(|n| note_w(p, n) + 18.0 + slot_w + new_w <= room);
        let slot = draw_settings_row(
            &p.st.surface,
            row,
            title,
            note,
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

// ── 5b. Wallpaper Studio ────────────────────────────────────────────────────────────────────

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

    let blur = cfg.animations.cursor_blur;
    section_heading(p, y, p.lang.t("anim.sec_pointer"));
    let mut grp = InsetGroup::begin(p, *y, th + if blur { sh * 3.0 + th } else { 0.0 });
    group_toggle_row(
        &mut grp,
        p,
        y,
        "anim.cursor_blur",
        p.lang.t("anim.cursor_blur"),
        p.lang.t("anim.cursor_blur_desc"),
        blur,
        ControlAction::ToggleCursorBlur,
        controls,
    );
    let slow_desc = p.lang.t("anim.cursor_blur_min_speed_desc");
    for (id, desc, kind) in [
        ("anim.cursor_blur_length", "", SliderKind::CursorBlurLength),
        (
            "anim.cursor_blur_strength",
            "",
            SliderKind::CursorBlurStrength,
        ),
        (
            "anim.cursor_blur_min_speed",
            slow_desc,
            SliderKind::CursorBlurMinSpeed,
        ),
    ] {
        if blur {
            let title = p.lang.t(id);
            group_slider_row(&mut grp, p, y, id, title, desc, kind, cfg, bat, sliders);
        } else {
            // Search leads to the switch while the sliders are hidden.
            p.note_setting_y(id, *y - th);
        }
    }
    if blur {
        group_toggle_row(
            &mut grp,
            p,
            y,
            "anim.cursor_blur_fullscreen",
            p.lang.t("anim.cursor_blur_fullscreen"),
            p.lang.t("anim.cursor_blur_fullscreen_desc"),
            cfg.animations.cursor_blur_fullscreen,
            ControlAction::ToggleCursorBlurFullscreen,
            controls,
        );
    } else {
        p.note_setting_y("anim.cursor_blur_fullscreen", *y - th);
    }
    grp.end(p, y);
}

// ── 7. Performance ───────────────────────────────────────────────────────────────────────────

// ── 8. Battery & Power ───────────────────────────────────────────────────────────────────────

// ── 9. PowerTools ────────────────────────────────────────────────────────────────────────────

// ── 10. Notifications & Privacy ──────────────────────────────────────────────────────────────

// ── 11. Backup & Restore ─────────────────────────────────────────────────────────────────────

// ── 12. System Footprint & Cleanup ───────────────────────────────────────────────────────────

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
