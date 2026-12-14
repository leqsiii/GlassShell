//! Unified native Direct2D UI component primitives driven exclusively by [`DesignTokens`].

use crate::icons_vec::{draw_vec_chevron_right, draw_vec_search, draw_vec_spinner_ring};
use crate::surface::{FontWeight, GfxSurface, TextAlign};
use crate::theme::{adjust_brightness, color_with_alpha, contrasting_text_on, DesignTokens};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;

/// Shared interaction state for native controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ControlState {
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
}

impl ControlState {
    pub const fn normal() -> Self {
        Self {
            hovered: false,
            pressed: false,
            focused: false,
            disabled: false,
        }
    }

    pub const fn disabled() -> Self {
        Self {
            hovered: false,
            pressed: false,
            focused: false,
            disabled: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

impl StatusTone {
    pub fn color(self, tokens: &DesignTokens) -> D2D1_COLOR_F {
        match self {
            Self::Neutral => tokens.text_secondary,
            Self::Accent => tokens.accent,
            Self::Success => tokens.success,
            Self::Warning => tokens.warning,
            Self::Danger => tokens.danger,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyBarState {
    UpToDate,
    Dirty { count: usize },
    Applying,
    Applied,
    Failed,
}

#[derive(Debug, Clone, Copy)]
pub struct ApplyBarLabels<'a> {
    pub status: &'a str,
    pub discard: &'a str,
    pub apply: &'a str,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ApplyBarRects {
    pub discard: D2D_RECT_F,
    pub apply: D2D_RECT_F,
}

fn draw_single_line(
    surface: &GfxSurface,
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
    let Ok(font) = surface.create_font_ex(size, weight, align, rtl) else {
        return;
    };
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        surface.d2d_ctx.DrawText(
            &wide,
            &font,
            &rect,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

fn inset_rect(r: D2D_RECT_F, d: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left + d,
        top: r.top + d,
        right: (r.right - d).max(r.left + d),
        bottom: (r.bottom - d).max(r.top + d),
    }
}

/// Draws a crisp keyboard focus ring around `rect`.
pub fn draw_focus_ring(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    let Ok(brush) = surface.get_or_create_brush(color_with_alpha(tokens.focus_ring, a)) else {
        return;
    };
    let outer = inset_rect(rect, -2.0);
    let r = (radius + 2.0).max(2.0);
    unsafe {
        surface.d2d_ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: outer,
                radiusX: r,
                radiusY: r,
            },
            &brush,
            tokens.effects.focus_ring_width,
            None,
        );
    }
}

/// Draws a section heading label (`SectionHeader`).
pub fn draw_section_header(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    title: &str,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    draw_single_line(
        surface,
        title,
        tokens.typography.section_heading,
        FontWeight::SemiBold,
        TextAlign::Leading,
        rtl,
        rect,
        color_with_alpha(tokens.text_secondary, alpha),
    );
}

/// Draws a rounded settings card surface (`SettingsCard`).
pub fn draw_settings_card(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    tokens: &DesignTokens,
    state: ControlState,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    let bg_c = if state.disabled {
        tokens.disabled_bg
    } else if state.pressed {
        tokens.control_pressed
    } else if state.hovered {
        tokens.card_hover
    } else {
        tokens.card
    };
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.card,
        radiusY: tokens.radii.card,
    };
    unsafe {
        if let Ok(bg_b) = surface.get_or_create_brush(color_with_alpha(bg_c, a)) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bg_b);
        }
        if let Ok(border_b) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
            surface.d2d_ctx.DrawRoundedRectangle(&rr, &border_b, 0.9, None);
        }
    }
    if state.focused && !state.disabled {
        draw_focus_ring(surface, rect, tokens.radii.card, tokens, a);
    }
}

/// Draws a titled settings section container with optional internal row dividers (`SettingsSection`).
pub fn draw_settings_section(
    surface: &GfxSurface,
    header_rect: D2D_RECT_F,
    card_rect: D2D_RECT_F,
    title: &str,
    divider_ys: &[f32],
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    draw_section_header(surface, header_rect, title, tokens, alpha, rtl);
    draw_settings_card(surface, card_rect, tokens, ControlState::normal(), alpha);

    if divider_ys.is_empty() {
        return;
    }
    if let Ok(div_b) = surface.get_or_create_brush(color_with_alpha(tokens.divider, alpha)) {
        let x0 = card_rect.left + tokens.metrics.card_padding;
        let x1 = card_rect.right - tokens.metrics.card_padding;
        if x1 > x0 {
            unsafe {
                for &y in divider_ys {
                    surface.d2d_ctx.DrawLine(
                        D2D_POINT_2F { x: x0, y },
                        D2D_POINT_2F { x: x1, y },
                        &div_b,
                        0.8,
                        None,
                    );
                }
            }
        }
    }
}

/// Draws a standard settings row with title, optional description, and returns the control slot rect (`SettingsRow`).
pub fn draw_settings_row(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    title: &str,
    description: Option<&str>,
    control_slot_w: f32,
    state: ControlState,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) -> D2D_RECT_F {
    let a = alpha.clamp(0.0, 1.0);
    let pad = tokens.metrics.card_padding;
    let slot_w = control_slot_w.max(0.0);
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.control,
        radiusY: tokens.radii.control,
    };

    if state.hovered || state.pressed {
        let fill = if state.pressed {
            tokens.control_pressed
        } else {
            tokens.surface_hover
        };
        if let Ok(b) = surface.get_or_create_brush(color_with_alpha(fill, a)) {
            unsafe {
                surface.d2d_ctx.FillRoundedRectangle(&rr, &b);
            }
        }
    }
    if state.focused && !state.disabled {
        draw_focus_ring(surface, rect, tokens.radii.control, tokens, a);
    }

    let (text_rect, slot_rect) = if rtl {
        let sr = D2D_RECT_F {
            left: rect.left + pad,
            top: rect.top,
            right: (rect.left + pad + slot_w).min(rect.right - pad),
            bottom: rect.bottom,
        };
        let tr = D2D_RECT_F {
            left: (sr.right + tokens.space.md).min(rect.right - pad),
            top: rect.top,
            right: rect.right - pad,
            bottom: rect.bottom,
        };
        (tr, sr)
    } else {
        let sr = D2D_RECT_F {
            left: (rect.right - pad - slot_w).max(rect.left + pad),
            top: rect.top,
            right: rect.right - pad,
            bottom: rect.bottom,
        };
        let tr = D2D_RECT_F {
            left: rect.left + pad,
            top: rect.top,
            right: (sr.left - tokens.space.md).max(rect.left + pad),
            bottom: rect.bottom,
        };
        (tr, sr)
    };

    let title_col = if state.disabled {
        color_with_alpha(tokens.disabled_text, a)
    } else {
        color_with_alpha(tokens.text, a)
    };
    let desc_col = if state.disabled {
        color_with_alpha(tokens.disabled_text, 0.85 * a)
    } else {
        color_with_alpha(tokens.text_secondary, a)
    };

    match description.filter(|d| !d.is_empty()) {
        Some(desc) => {
            let mid_y = (text_rect.top + text_rect.bottom) * 0.5;
            draw_single_line(
                surface,
                title,
                tokens.typography.body,
                FontWeight::Medium,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    bottom: mid_y + 1.0,
                    ..text_rect
                },
                title_col,
            );
            draw_single_line(
                surface,
                desc,
                tokens.typography.secondary,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    top: mid_y,
                    ..text_rect
                },
                desc_col,
            );
        }
        None => {
            draw_single_line(
                surface,
                title,
                tokens.typography.body,
                FontWeight::Medium,
                TextAlign::Leading,
                rtl,
                text_rect,
                title_col,
            );
        }
    }

    slot_rect
}

/// Draws the unified animated toggle switch (`38×20` DIP pill) centered inside `rect` (`Toggle`).
pub fn draw_toggle(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    on_progress: f32,
    state: ControlState,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0) * if state.disabled { 0.55 } else { 1.0 };
    let p = on_progress.clamp(0.0, 1.0);
    let pill_w = (rect.right - rect.left).min(38.0).max(28.0);
    let pill_h = (rect.bottom - rect.top).min(20.0).max(16.0);
    let cx = (rect.left + rect.right) * 0.5;
    let cy = (rect.top + rect.bottom) * 0.5;
    let pill = D2D_RECT_F {
        left: cx - pill_w * 0.5,
        top: cy - pill_h * 0.5,
        right: cx + pill_w * 0.5,
        bottom: cy + pill_h * 0.5,
    };
    let r = pill_h * 0.5;

    let off_bg = tokens.surface_idle;
    let on_bg = if state.hovered && !state.disabled {
        tokens.accent_hover
    } else {
        tokens.accent
    };
    let track_c = D2D1_COLOR_F {
        r: off_bg.r + (on_bg.r - off_bg.r) * p,
        g: off_bg.g + (on_bg.g - off_bg.g) * p,
        b: off_bg.b + (on_bg.b - off_bg.b) * p,
        a: (off_bg.a + (on_bg.a - off_bg.a) * p) * a,
    };
    let knob_c = D2D1_COLOR_F {
        r: 0.99,
        g: 0.99,
        b: 1.0,
        a: 0.98 * a,
    };
    let rr = D2D1_ROUNDED_RECT {
        rect: pill,
        radiusX: r,
        radiusY: r,
    };
    unsafe {
        if let Ok(tb) = surface.get_or_create_brush(track_c) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &tb);
        }
        if p < 0.5 {
            if let Ok(bb) = surface.get_or_create_brush(color_with_alpha(tokens.border, a * (1.0 - p))) {
                surface.d2d_ctx.DrawRoundedRectangle(&rr, &bb, 0.85, None);
            }
        }
        let knob_r = (r - 2.4).max(4.0);
        let travel = (pill_w - pill_h).max(0.0);
        let knob_x = pill.left + r + travel * p;
        if let Ok(kb) = surface.get_or_create_brush(knob_c) {
            surface.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: knob_x, y: cy },
                    radiusX: knob_r,
                    radiusY: knob_r,
                },
                &kb,
            );
        }
    }
    if state.focused && !state.disabled {
        draw_focus_ring(surface, pill, r, tokens, a);
    }
}

/// Draws a horizontal slider with active accent track, circular thumb, and right-aligned value badge (`Slider`).
/// Returns `(track_left, track_right)` in DIP for pointer hit-testing.
pub fn draw_slider(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    value: f32,
    value_label: Option<&str>,
    state: ControlState,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) -> (f32, f32) {
    let a = alpha.clamp(0.0, 1.0) * if state.disabled { 0.55 } else { 1.0 };
    let v = value.clamp(0.0, 1.0);
    let badge_w = if value_label.is_some() { 54.0 } else { 0.0 };
    let gap = if value_label.is_some() { tokens.space.sm } else { 0.0 };

    let (track_left, track_right, badge_rect) = if rtl {
        let br = D2D_RECT_F {
            left: rect.left,
            top: (rect.top + rect.bottom) * 0.5 - 11.0,
            right: (rect.left + badge_w).min(rect.right),
            bottom: (rect.top + rect.bottom) * 0.5 + 11.0,
        };
        let tl = (br.right + gap).min(rect.right - 20.0);
        (tl, rect.right - 7.0, br)
    } else {
        let br = D2D_RECT_F {
            left: (rect.right - badge_w).max(rect.left),
            top: (rect.top + rect.bottom) * 0.5 - 11.0,
            right: rect.right,
            bottom: (rect.top + rect.bottom) * 0.5 + 11.0,
        };
        let tr = (br.left - gap).max(rect.left + 20.0);
        (rect.left + 7.0, tr, br)
    };

    let cy = (rect.top + rect.bottom) * 0.5;
    let track_h = 4.5_f32;
    let track_r = track_h * 0.5;
    let track_rect = D2D_RECT_F {
        left: track_left,
        top: cy - track_r,
        right: track_right.max(track_left + 1.0),
        bottom: cy + track_r,
    };
    let span = (track_rect.right - track_rect.left).max(1.0);
    let knob_x = if rtl {
        track_rect.right - span * v
    } else {
        track_rect.left + span * v
    };
    let active_rect = if rtl {
        D2D_RECT_F {
            left: knob_x,
            ..track_rect
        }
    } else {
        D2D_RECT_F {
            right: knob_x,
            ..track_rect
        }
    };

    unsafe {
        if let Ok(tb) = surface.get_or_create_brush(color_with_alpha(tokens.surface_idle, a)) {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: track_rect,
                    radiusX: track_r,
                    radiusY: track_r,
                },
                &tb,
            );
        }
        let fill_c = if state.hovered && !state.disabled {
            tokens.accent_hover
        } else {
            tokens.accent
        };
        if let Ok(fb) = surface.get_or_create_brush(color_with_alpha(fill_c, a)) {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: active_rect,
                    radiusX: track_r,
                    radiusY: track_r,
                },
                &fb,
            );
        }
        let knob_r = if state.pressed {
            8.0
        } else if state.hovered {
            7.5
        } else {
            6.8
        };
        if let Ok(kb) = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.99,
            g: 0.99,
            b: 1.0,
            a,
        }) {
            surface.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: knob_x, y: cy },
                    radiusX: knob_r,
                    radiusY: knob_r,
                },
                &kb,
            );
        }
        if let Ok(rb) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
            surface.d2d_ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: knob_x, y: cy },
                    radiusX: knob_r,
                    radiusY: knob_r,
                },
                &rb,
                0.9,
                None,
            );
        }
    }

    if let Some(lbl) = value_label {
        let badge_rr = D2D1_ROUNDED_RECT {
            rect: badge_rect,
            radiusX: tokens.radii.sm,
            radiusY: tokens.radii.sm,
        };
        unsafe {
            if let Ok(bb) = surface.get_or_create_brush(color_with_alpha(tokens.card, a)) {
                surface.d2d_ctx.FillRoundedRectangle(&badge_rr, &bb);
            }
            if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
                surface.d2d_ctx.DrawRoundedRectangle(&badge_rr, &bd, 0.8, None);
            }
        }
        draw_single_line(
            surface,
            lbl,
            tokens.typography.numeric,
            FontWeight::Medium,
            TextAlign::Center,
            false,
            badge_rect,
            color_with_alpha(tokens.text, a),
        );
    }

    if state.focused && !state.disabled {
        draw_focus_ring(surface, rect, tokens.radii.control, tokens, a);
    }
    (track_rect.left, track_rect.right)
}

/// Draws a compact dropdown selector button (`Dropdown`).
pub fn draw_dropdown(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    selected_label: &str,
    open: bool,
    state: ControlState,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0);
    let bg = if state.disabled {
        tokens.disabled_bg
    } else if open || state.pressed {
        tokens.control_pressed
    } else if state.hovered {
        tokens.card_hover
    } else {
        tokens.card
    };
    let border = if open { tokens.accent } else { tokens.border };
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.control,
        radiusY: tokens.radii.control,
    };
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(color_with_alpha(bg, a)) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bb);
        }
        if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(border, a)) {
            surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd, 1.0, None);
        }
    }

    let pad = 10.0;
    let chev_x = if rtl { rect.left + 12.0 } else { rect.right - 12.0 };
    let chev_y = (rect.top + rect.bottom) * 0.5;
    let text_r = if rtl {
        D2D_RECT_F {
            left: rect.left + 22.0,
            top: rect.top,
            right: rect.right - pad,
            bottom: rect.bottom,
        }
    } else {
        D2D_RECT_F {
            left: rect.left + pad,
            top: rect.top,
            right: rect.right - 22.0,
            bottom: rect.bottom,
        }
    };
    let fg = if state.disabled {
        tokens.disabled_text
    } else {
        tokens.text
    };
    draw_single_line(
        surface,
        selected_label,
        tokens.typography.body,
        FontWeight::Medium,
        TextAlign::Leading,
        rtl,
        text_r,
        color_with_alpha(fg, a),
    );
    let _ = draw_vec_chevron_right(surface, chev_x, chev_y, 9.0, color_with_alpha(tokens.text_secondary, a));
    if state.focused && !state.disabled {
        draw_focus_ring(surface, rect, tokens.radii.control, tokens, a);
    }
}

/// Draws a multi-option segmented control (`SegmentedControl`), returning each segment's rect.
pub fn draw_segmented_control(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    labels: &[&str],
    selected_idx: usize,
    hovered_idx: Option<usize>,
    disabled: bool,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) -> Vec<D2D_RECT_F> {
    if labels.is_empty() {
        return Vec::new();
    }
    let a = alpha.clamp(0.0, 1.0) * if disabled { 0.55 } else { 1.0 };
    let n = labels.len();
    let total_w = (rect.right - rect.left).max(n as f32 * 24.0);
    let pad = 3.0;
    let inner_w = (total_w - pad * 2.0).max(1.0);
    let seg_w = inner_w / n as f32;

    let track_rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.control,
        radiusY: tokens.radii.control,
    };
    unsafe {
        if let Ok(tb) = surface.get_or_create_brush(color_with_alpha(tokens.card, a)) {
            surface.d2d_ctx.FillRoundedRectangle(&track_rr, &tb);
        }
        if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
            surface.d2d_ctx.DrawRoundedRectangle(&track_rr, &bd, 0.85, None);
        }
    }

    let mut out = Vec::with_capacity(n);
    for (idx, &label) in labels.iter().enumerate() {
        let visual_idx = if rtl { n - 1 - idx } else { idx };
        let seg_r = D2D_RECT_F {
            left: rect.left + pad + visual_idx as f32 * seg_w,
            top: rect.top + pad,
            right: rect.left + pad + (visual_idx + 1) as f32 * seg_w,
            bottom: rect.bottom - pad,
        };
        out.push(seg_r);
        let is_sel = idx == selected_idx;
        let is_hov = hovered_idx == Some(idx) && !disabled;
        let seg_rr = D2D1_ROUNDED_RECT {
            rect: seg_r,
            radiusX: (tokens.radii.control - 2.0).max(4.0),
            radiusY: (tokens.radii.control - 2.0).max(4.0),
        };
        if is_sel {
            if let Ok(ab) = surface.get_or_create_brush(color_with_alpha(tokens.accent, a)) {
                unsafe {
                    surface.d2d_ctx.FillRoundedRectangle(&seg_rr, &ab);
                }
            }
        } else if is_hov {
            if let Ok(hb) = surface.get_or_create_brush(color_with_alpha(tokens.surface_hover, a)) {
                unsafe {
                    surface.d2d_ctx.FillRoundedRectangle(&seg_rr, &hb);
                }
            }
        }
        let fg = if is_sel {
            tokens.accent_text
        } else if disabled {
            tokens.disabled_text
        } else {
            tokens.text
        };
        draw_single_line(
            surface,
            label,
            tokens.typography.secondary,
            if is_sel { FontWeight::SemiBold } else { FontWeight::Medium },
            TextAlign::Center,
            rtl,
            seg_r,
            color_with_alpha(fg, a),
        );
    }
    out
}

/// Draws a search input with magnifying glass icon, query/placeholder, optional caret, and optional clear button (`SearchField`).
/// Returns the clear (`×`) button rect when `show_clear` is true and query is non-empty.
pub fn draw_search_field(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    query: &str,
    placeholder: &str,
    focused: bool,
    show_clear: bool,
    state: ControlState,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) -> Option<D2D_RECT_F> {
    let a = alpha.clamp(0.0, 1.0);
    let bg = if state.hovered || focused {
        tokens.card_hover
    } else {
        tokens.card
    };
    let border = if focused { tokens.accent } else { tokens.border };
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.control,
        radiusY: tokens.radii.control,
    };
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(color_with_alpha(bg, a)) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bb);
        }
        if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(border, a)) {
            surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd, if focused { 1.3 } else { 0.9 }, None);
        }
    }

    let cy = (rect.top + rect.bottom) * 0.5;
    let icon_x = if rtl { rect.right - 16.0 } else { rect.left + 16.0 };
    let _ = draw_vec_search(
        surface,
        icon_x,
        cy,
        tokens.metrics.icon_sm,
        color_with_alpha(tokens.text_secondary, a),
    );

    let has_clear = show_clear && !query.is_empty();
    let clear_rect = if has_clear {
        Some(if rtl {
            D2D_RECT_F {
                left: rect.left + 4.0,
                top: cy - 11.0,
                right: rect.left + 26.0,
                bottom: cy + 11.0,
            }
        } else {
            D2D_RECT_F {
                left: rect.right - 26.0,
                top: cy - 11.0,
                right: rect.right - 4.0,
                bottom: cy + 11.0,
            }
        })
    } else {
        None
    };

    let text_rect = if rtl {
        D2D_RECT_F {
            left: rect.left + if has_clear { 28.0 } else { 10.0 },
            top: rect.top,
            right: rect.right - 30.0,
            bottom: rect.bottom,
        }
    } else {
        D2D_RECT_F {
            left: rect.left + 30.0,
            top: rect.top,
            right: rect.right - if has_clear { 28.0 } else { 10.0 },
            bottom: rect.bottom,
        }
    };

    if query.is_empty() {
        draw_single_line(
            surface,
            placeholder,
            tokens.typography.body,
            FontWeight::Regular,
            TextAlign::Leading,
            rtl,
            text_rect,
            color_with_alpha(tokens.text_secondary, 0.85 * a),
        );
    } else {
        draw_single_line(
            surface,
            query,
            tokens.typography.body,
            FontWeight::Regular,
            TextAlign::Leading,
            rtl,
            text_rect,
            color_with_alpha(tokens.text, a),
        );
        if focused {
            if let Ok(font) = surface.create_font_ex(
                tokens.typography.body,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
            ) {
                let w = surface.measure_text_width(query, &font);
                let caret_x = if rtl {
                    (text_rect.right - w - 1.5).max(text_rect.left + 1.0)
                } else {
                    (text_rect.left + w + 1.5).min(text_rect.right - 1.0)
                };
                if let Ok(cb) = surface.get_or_create_brush(color_with_alpha(tokens.accent, a)) {
                    unsafe {
                        surface.d2d_ctx.DrawLine(
                            D2D_POINT_2F { x: caret_x, y: cy - 7.5 },
                            D2D_POINT_2F { x: caret_x, y: cy + 7.5 },
                            &cb,
                            1.5,
                            None,
                        );
                    }
                }
            }
        }
    }

    if let Some(cr) = clear_rect {
        draw_single_line(
            surface,
            "×",
            tokens.typography.body,
            FontWeight::SemiBold,
            TextAlign::Center,
            false,
            cr,
            color_with_alpha(tokens.text_secondary, a),
        );
    }

    if state.focused && !state.disabled {
        draw_focus_ring(surface, rect, tokens.radii.control, tokens, a);
    }
    clear_rect
}

/// Draws a standard action button with WCAG-checked foreground contrast (`Button`).
pub fn draw_button(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    label: &str,
    variant: ButtonVariant,
    state: ControlState,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0) * if state.disabled { 0.52 } else { 1.0 };
    let draw_r = if state.pressed && !state.disabled {
        inset_rect(rect, 0.75)
    } else {
        rect
    };
    let rr = D2D1_ROUNDED_RECT {
        rect: draw_r,
        radiusX: tokens.radii.control,
        radiusY: tokens.radii.control,
    };

    let (bg, border_opt, fg) = match variant {
        ButtonVariant::Primary => {
            let base = if state.disabled {
                tokens.disabled_bg
            } else if state.pressed {
                tokens.accent_active
            } else if state.hovered {
                tokens.accent_hover
            } else {
                tokens.accent
            };
            let text_c = if state.disabled {
                tokens.disabled_text
            } else {
                contrasting_text_on(base)
            };
            (base, None, text_c)
        }
        ButtonVariant::Secondary => {
            let base = if state.disabled {
                tokens.disabled_bg
            } else if state.pressed {
                tokens.control_pressed
            } else if state.hovered {
                tokens.card_hover
            } else {
                tokens.surface_idle
            };
            let text_c = if state.disabled {
                tokens.disabled_text
            } else {
                tokens.text
            };
            (base, Some(tokens.border), text_c)
        }
        ButtonVariant::Ghost => {
            let base = if state.disabled {
                D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }
            } else if state.pressed {
                tokens.control_pressed
            } else if state.hovered {
                tokens.surface_hover
            } else {
                D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }
            };
            let text_c = if state.disabled {
                tokens.disabled_text
            } else {
                tokens.text
            };
            (base, None, text_c)
        }
        ButtonVariant::Danger => {
            let base = if state.disabled {
                tokens.disabled_bg
            } else if state.pressed {
                adjust_brightness(tokens.danger, -0.08)
            } else if state.hovered {
                adjust_brightness(tokens.danger, 0.07)
            } else {
                tokens.danger
            };
            let text_c = if state.disabled {
                tokens.disabled_text
            } else {
                contrasting_text_on(base)
            };
            (base, None, text_c)
        }
    };

    unsafe {
        if bg.a > 0.001 {
            if let Ok(bb) = surface.get_or_create_brush(color_with_alpha(bg, a)) {
                surface.d2d_ctx.FillRoundedRectangle(&rr, &bb);
            }
        }
        if let Some(bd_c) = border_opt {
            if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(bd_c, a)) {
                surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd, 0.9, None);
            }
        }
    }

    draw_single_line(
        surface,
        label,
        tokens.typography.body,
        FontWeight::SemiBold,
        TextAlign::Center,
        rtl,
        draw_r,
        color_with_alpha(fg, a),
    );

    if state.focused && !state.disabled {
        draw_focus_ring(surface, draw_r, tokens.radii.control, tokens, a);
    }
}

/// Draws a square/circular icon button container (`IconButton`). Caller draws the icon inside `rect`.
pub fn draw_icon_button(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    active: bool,
    state: ControlState,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0) * if state.disabled { 0.52 } else { 1.0 };
    let bg = if active {
        if state.hovered && !state.disabled {
            tokens.accent_hover
        } else {
            tokens.accent
        }
    } else if state.pressed && !state.disabled {
        tokens.control_pressed
    } else if state.hovered && !state.disabled {
        tokens.surface_hover
    } else {
        tokens.card
    };
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.control,
        radiusY: tokens.radii.control,
    };
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(color_with_alpha(bg, a)) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bb);
        }
        if !active {
            if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(tokens.border, 0.7 * a)) {
                surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd, 0.8, None);
            }
        }
    }
    if state.focused && !state.disabled {
        draw_focus_ring(surface, rect, tokens.radii.control, tokens, a);
    }
}

/// Draws a frosted tooltip bubble with optional downward or upward pointer arrow (`Tooltip`).
pub fn draw_tooltip_bubble(
    surface: &GfxSurface,
    center_x: f32,
    tip_y: f32,
    text: &str,
    arrow_down: bool,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.005 || text.is_empty() {
        return;
    }
    let font_size = tokens.typography.secondary.clamp(11.0, 15.0);
    let Ok(font) = surface.create_font_ex(font_size, FontWeight::Medium, TextAlign::Center, rtl) else {
        return;
    };
    let measured_w = surface.measure_text_width(text, &font);
    let label_w = (measured_w + 22.0).clamp(52.0, 268.0);
    let label_h = (font_size * 2.15).clamp(25.0, 34.0);
    let arrow_h = 6.0;
    let arrow_half_w = 6.5;

    let canvas_w = (surface.width_px() as f32 * 96.0 / surface.dpi().max(96.0)).max(label_w + 8.0);
    let (box_top, box_bottom, base_y) = if arrow_down {
        let bb = tip_y - arrow_h;
        ((bb - label_h).max(2.0), bb, bb)
    } else {
        let bt = tip_y + arrow_h;
        (bt, bt + label_h, bt)
    };
    let box_left = (center_x - label_w * 0.5).clamp(4.0, (canvas_w - label_w - 4.0).max(4.0));
    let box_right = box_left + label_w;
    let tip_x = center_x.clamp(box_left + 12.0, box_right - 12.0);
    let tip_rect = D2D_RECT_F {
        left: box_left,
        top: box_top,
        right: box_right,
        bottom: box_bottom,
    };

    let Ok(bg_b) = surface.get_or_create_brush(color_with_alpha(tokens.surface_elevated, a)) else {
        return;
    };
    let Ok(border_b) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) else {
        return;
    };
    let Ok(text_b) = surface.get_or_create_brush(color_with_alpha(tokens.text, a)) else {
        return;
    };

    unsafe {
        let rr = D2D1_ROUNDED_RECT {
            rect: tip_rect,
            radiusX: tokens.radii.md,
            radiusY: tokens.radii.md,
        };
        surface.d2d_ctx.FillRoundedRectangle(&rr, &bg_b);
        surface.d2d_ctx.DrawRoundedRectangle(&rr, &border_b, 1.0, None);

        if let Ok(geom) = surface.d2d_factory.CreatePathGeometry() {
            if let Ok(sink) = geom.Open() {
                let overlap_y = if arrow_down { base_y - 1.5 } else { base_y + 1.5 };
                sink.BeginFigure(
                    D2D_POINT_2F { x: tip_x - arrow_half_w, y: overlap_y },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddLine(D2D_POINT_2F { x: tip_x, y: tip_y });
                sink.AddLine(D2D_POINT_2F { x: tip_x + arrow_half_w, y: overlap_y });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    surface.d2d_ctx.FillGeometry(&geom, &bg_b, None);
                    surface.d2d_ctx.DrawLine(
                        D2D_POINT_2F { x: tip_x - arrow_half_w, y: base_y },
                        D2D_POINT_2F { x: tip_x, y: tip_y },
                        &border_b,
                        1.0,
                        None,
                    );
                    surface.d2d_ctx.DrawLine(
                        D2D_POINT_2F { x: tip_x, y: tip_y },
                        D2D_POINT_2F { x: tip_x + arrow_half_w, y: base_y },
                        &border_b,
                        1.0,
                        None,
                    );
                }
            }
        }

        let wide: Vec<u16> = text.encode_utf16().collect();
        surface.d2d_ctx.DrawText(
            &wide,
            &font,
            &tip_rect,
            &text_b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

/// Draws a unified floating HUD/notification toast pill (`NotificationToast`).
pub fn draw_toast_pill(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    text: &str,
    tone: StatusTone,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0);
    let h = (rect.bottom - rect.top).max(1.0);
    let rad = (h * 0.5).min(tokens.radii.popover);
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: rad,
        radiusY: rad,
    };
    unsafe {
        if let Ok(bg_b) = surface.get_or_create_brush(color_with_alpha(tokens.surface_elevated, a)) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bg_b);
        }
        if let Ok(bd_b) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
            surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd_b, 1.0, None);
        }
        if !matches!(tone, StatusTone::Neutral) {
            let dot_x = if rtl { rect.right - 14.0 } else { rect.left + 14.0 };
            let dot_y = (rect.top + rect.bottom) * 0.5;
            if let Ok(dot_b) = surface.get_or_create_brush(color_with_alpha(tone.color(tokens), a)) {
                surface.d2d_ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: dot_x, y: dot_y },
                        radiusX: 3.5,
                        radiusY: 3.5,
                    },
                    &dot_b,
                );
            }
        }
    }
    let text_rect = if matches!(tone, StatusTone::Neutral) {
        rect
    } else if rtl {
        D2D_RECT_F {
            right: rect.right - 18.0,
            ..rect
        }
    } else {
        D2D_RECT_F {
            left: rect.left + 18.0,
            ..rect
        }
    };
    draw_single_line(
        surface,
        text,
        tokens.typography.body,
        FontWeight::Medium,
        TextAlign::Center,
        rtl,
        text_rect,
        color_with_alpha(tokens.text, a),
    );
}

/// Draws a determinate progress bar (`Some(0..=1)`) or an indeterminate spinner (`None`) (`ProgressIndicator`).
pub fn draw_progress_indicator(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    progress: Option<f32>,
    phase_rad: f32,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    match progress {
        Some(p) => {
            let v = p.clamp(0.0, 1.0);
            let h = (rect.bottom - rect.top).max(2.0);
            let r = h * 0.5;
            let fill_w = (rect.right - rect.left).max(0.0) * v;
            unsafe {
                if let Ok(tb) = surface.get_or_create_brush(color_with_alpha(tokens.surface_idle, a)) {
                    surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect, radiusX: r, radiusY: r },
                        &tb,
                    );
                }
                if fill_w > 0.5 {
                    let fill_rect = D2D_RECT_F {
                        right: rect.left + fill_w.max(h.min(rect.right - rect.left)),
                        ..rect
                    };
                    if let Ok(fb) = surface.get_or_create_brush(color_with_alpha(tokens.accent, a)) {
                        surface.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: fill_rect, radiusX: r, radiusY: r },
                            &fb,
                        );
                    }
                }
            }
        }
        None => {
            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            let sz = (rect.right - rect.left).min(rect.bottom - rect.top).clamp(12.0, 28.0);
            let _ = draw_vec_spinner_ring(
                surface,
                cx,
                cy,
                sz,
                color_with_alpha(tokens.accent, a),
                phase_rad,
            );
        }
    }
}

/// Draws a compact status badge with semantic dot and label (`StatusIndicator`).
pub fn draw_status_indicator(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    label: &str,
    tone: StatusTone,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0);
    let tone_c = tone.color(tokens);
    let bg_c = color_with_alpha(tone_c, 0.16 * a);
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.sm,
        radiusY: tokens.radii.sm,
    };
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(bg_c) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bb);
        }
        let cy = (rect.top + rect.bottom) * 0.5;
        let dot_x = if rtl { rect.right - 10.0 } else { rect.left + 10.0 };
        if let Ok(db) = surface.get_or_create_brush(color_with_alpha(tone_c, a)) {
            surface.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: dot_x, y: cy },
                    radiusX: 3.2,
                    radiusY: 3.2,
                },
                &db,
            );
        }
    }
    let text_r = if rtl {
        D2D_RECT_F {
            left: rect.left + 6.0,
            top: rect.top,
            right: rect.right - 18.0,
            bottom: rect.bottom,
        }
    } else {
        D2D_RECT_F {
            left: rect.left + 18.0,
            top: rect.top,
            right: rect.right - 6.0,
            bottom: rect.bottom,
        }
    };
    draw_single_line(
        surface,
        label,
        tokens.typography.caption,
        FontWeight::SemiBold,
        TextAlign::Leading,
        rtl,
        text_r,
        color_with_alpha(tokens.text, a),
    );
}

/// Draws a device or peripheral list item with title, optional subtitle, and optional badge (`DeviceListItem`).
pub fn draw_device_list_item(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    title: &str,
    subtitle: Option<&str>,
    badge: Option<&str>,
    active: bool,
    state: ControlState,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0);
    let bg = if active {
        tokens.accent_soft
    } else if state.pressed {
        tokens.control_pressed
    } else if state.hovered {
        tokens.surface_hover
    } else {
        tokens.card
    };
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.control,
        radiusY: tokens.radii.control,
    };
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(color_with_alpha(bg, a)) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bb);
        }
        if active {
            if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.55 * a)) {
                surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd, 1.0, None);
            }
        }
    }

    let badge_w = if badge.is_some() { 76.0 } else { 0.0 };
    let pad = tokens.space.md;
    let (text_r, badge_r) = if rtl {
        let br = D2D_RECT_F {
            left: rect.left + pad,
            top: rect.top,
            right: (rect.left + pad + badge_w).min(rect.right - pad),
            bottom: rect.bottom,
        };
        let tr = D2D_RECT_F {
            left: (br.right + tokens.space.sm).min(rect.right - pad),
            top: rect.top,
            right: rect.right - pad,
            bottom: rect.bottom,
        };
        (tr, br)
    } else {
        let br = D2D_RECT_F {
            left: (rect.right - pad - badge_w).max(rect.left + pad),
            top: rect.top,
            right: rect.right - pad,
            bottom: rect.bottom,
        };
        let tr = D2D_RECT_F {
            left: rect.left + pad,
            top: rect.top,
            right: (br.left - tokens.space.sm).max(rect.left + pad),
            bottom: rect.bottom,
        };
        (tr, br)
    };

    match subtitle.filter(|s| !s.is_empty()) {
        Some(sub) => {
            let mid_y = (text_r.top + text_r.bottom) * 0.5;
            draw_single_line(
                surface,
                title,
                tokens.typography.body,
                FontWeight::Medium,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F { bottom: mid_y + 1.0, ..text_r },
                color_with_alpha(tokens.text, a),
            );
            draw_single_line(
                surface,
                sub,
                tokens.typography.caption,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F { top: mid_y, ..text_r },
                color_with_alpha(tokens.text_secondary, a),
            );
        }
        None => {
            draw_single_line(
                surface,
                title,
                tokens.typography.body,
                FontWeight::Medium,
                TextAlign::Leading,
                rtl,
                text_r,
                color_with_alpha(tokens.text, a),
            );
        }
    }

    if let Some(b_txt) = badge {
        draw_single_line(
            surface,
            b_txt,
            tokens.typography.caption,
            FontWeight::SemiBold,
            TextAlign::Trailing,
            rtl,
            badge_r,
            color_with_alpha(if active { tokens.accent } else { tokens.text_secondary }, a),
        );
    }

    if state.focused && !state.disabled {
        draw_focus_ring(surface, rect, tokens.radii.control, tokens, a);
    }
}

/// Draws a centered empty-state message (`EmptyState`).
pub fn draw_empty_state(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    title: &str,
    subtitle: Option<&str>,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0);
    let cy = (rect.top + rect.bottom) * 0.5;
    let pad_r = D2D_RECT_F {
        left: rect.left + tokens.space.lg,
        top: (cy - 22.0).max(rect.top),
        right: rect.right - tokens.space.lg,
        bottom: (cy + 2.0).min(rect.bottom),
    };
    draw_single_line(
        surface,
        title,
        tokens.typography.body,
        FontWeight::SemiBold,
        TextAlign::Center,
        rtl,
        pad_r,
        color_with_alpha(tokens.text, a),
    );
    if let Some(sub) = subtitle.filter(|s| !s.is_empty()) {
        if let (Ok(font), Ok(brush)) = (
            surface.create_font_ex(
                tokens.typography.secondary,
                FontWeight::Regular,
                TextAlign::Center,
                rtl,
            ),
            surface.get_or_create_brush(color_with_alpha(tokens.text_secondary, a)),
        ) {
            let base: ID2D1Brush = brush.into();
            surface.draw_text_wrapped_ellipsis(
                sub,
                &font,
                D2D_RECT_F {
                    left: pad_r.left,
                    top: cy + 4.0,
                    right: pad_r.right,
                    bottom: (cy + 46.0).min(rect.bottom),
                },
                &base,
            );
        }
    }
}

/// Draws a centered loading spinner with label (`LoadingState`).
pub fn draw_loading_state(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    label: &str,
    phase_rad: f32,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0);
    let cx = (rect.left + rect.right) * 0.5;
    let cy = (rect.top + rect.bottom) * 0.5 - 10.0;
    let _ = draw_vec_spinner_ring(
        surface,
        cx,
        cy,
        20.0,
        color_with_alpha(tokens.accent, a),
        phase_rad,
    );
    draw_single_line(
        surface,
        label,
        tokens.typography.secondary,
        FontWeight::Medium,
        TextAlign::Center,
        rtl,
        D2D_RECT_F {
            left: rect.left + tokens.space.md,
            top: cy + 14.0,
            right: rect.right - tokens.space.md,
            bottom: (cy + 36.0).min(rect.bottom),
        },
        color_with_alpha(tokens.text_secondary, a),
    );
}

/// Draws the persistent bottom Apply / Discard action bar primitive (`ApplyChangesBar`),
/// returning the Discard and Apply button bounds for hit-testing in Phase 3/4.
pub fn draw_apply_changes_bar(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    state: ApplyBarState,
    labels: ApplyBarLabels<'_>,
    discard_state: ControlState,
    apply_state: ControlState,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) -> ApplyBarRects {
    let a = alpha.clamp(0.0, 1.0);
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.card,
        radiusY: tokens.radii.card,
    };
    unsafe {
        if let Ok(bg) = surface.get_or_create_brush(color_with_alpha(tokens.surface_elevated, a)) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bg);
        }
        if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
            surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd, 1.0, None);
        }
    }

    let pad = tokens.space.md;
    let btn_h = (rect.bottom - rect.top - 14.0).clamp(28.0, tokens.metrics.button_height + 2.0);
    let btn_y = (rect.top + rect.bottom - btn_h) * 0.5;
    let apply_w = 128.0_f32;
    let discard_w = 96.0_f32;
    let gap = tokens.space.sm;

    let (discard_r, apply_r, status_r) = if rtl {
        let ar = D2D_RECT_F {
            left: rect.left + pad,
            top: btn_y,
            right: rect.left + pad + apply_w,
            bottom: btn_y + btn_h,
        };
        let dr = D2D_RECT_F {
            left: ar.right + gap,
            top: btn_y,
            right: ar.right + gap + discard_w,
            bottom: btn_y + btn_h,
        };
        let sr = D2D_RECT_F {
            left: (dr.right + pad).min(rect.right - pad),
            top: rect.top,
            right: rect.right - pad,
            bottom: rect.bottom,
        };
        (dr, ar, sr)
    } else {
        let ar = D2D_RECT_F {
            left: (rect.right - pad - apply_w).max(rect.left + pad),
            top: btn_y,
            right: rect.right - pad,
            bottom: btn_y + btn_h,
        };
        let dr = D2D_RECT_F {
            left: (ar.left - gap - discard_w).max(rect.left + pad),
            top: btn_y,
            right: (ar.left - gap).max(rect.left + pad),
            bottom: btn_y + btn_h,
        };
        let sr = D2D_RECT_F {
            left: rect.left + pad,
            top: rect.top,
            right: (dr.left - pad).max(rect.left + pad),
            bottom: rect.bottom,
        };
        (dr, ar, sr)
    };

    let tone = match state {
        ApplyBarState::UpToDate => StatusTone::Neutral,
        ApplyBarState::Dirty { .. } => StatusTone::Accent,
        ApplyBarState::Applying => StatusTone::Accent,
        ApplyBarState::Applied => StatusTone::Success,
        ApplyBarState::Failed => StatusTone::Danger,
    };
    let dot_r = 3.5;
    let cy = (status_r.top + status_r.bottom) * 0.5;
    let dot_x = if rtl { status_r.right - 6.0 } else { status_r.left + 6.0 };
    if let Ok(db) = surface.get_or_create_brush(color_with_alpha(tone.color(tokens), a)) {
        unsafe {
            surface.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: dot_x, y: cy },
                    radiusX: dot_r,
                    radiusY: dot_r,
                },
                &db,
            );
        }
    }
    let text_sr = if rtl {
        D2D_RECT_F { right: status_r.right - 16.0, ..status_r }
    } else {
        D2D_RECT_F { left: status_r.left + 16.0, ..status_r }
    };
    draw_single_line(
        surface,
        labels.status,
        tokens.typography.secondary,
        FontWeight::Medium,
        TextAlign::Leading,
        rtl,
        text_sr,
        color_with_alpha(tokens.text, a),
    );

    let can_act = matches!(state, ApplyBarState::Dirty { .. } | ApplyBarState::Failed);
    let eff_discard = if can_act { discard_state } else { ControlState::disabled() };
    let eff_apply = if can_act { apply_state } else { ControlState::disabled() };
    draw_button(
        surface,
        discard_r,
        labels.discard,
        ButtonVariant::Secondary,
        eff_discard,
        tokens,
        a,
        rtl,
    );
    draw_button(
        surface,
        apply_r,
        labels.apply,
        ButtonVariant::Primary,
        eff_apply,
        tokens,
        a,
        rtl,
    );

    ApplyBarRects {
        discard: discard_r,
        apply: apply_r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::tests::{create_headless_test_hwnd, TEST_GFX_LOCK};
    use crate::surface::shutdown_shared_gfx;
    use glass_core::ThemeConfig;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;

    #[test]
    fn all_unified_components_render_cleanly_in_dark_light_and_rtl() {
        let _lock = TEST_GFX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let hwnd = create_headless_test_hwnd();
        let mut surf = GfxSurface::new_with_options(hwnd, 800, 640, 96.0, false)
            .expect("WARP GfxSurface should initialize");
        surf.resize(800, 640, 96.0).unwrap();

        for (dark, rtl) in [(true, false), (false, false), (true, true)] {
            let mut cfg = ThemeConfig::default();
            cfg.dark_mode = dark;
            let tokens = DesignTokens::from_theme(&cfg);

            surf.begin_frame();
            let header_r = D2D_RECT_F { left: 20.0, top: 12.0, right: 760.0, bottom: 34.0 };
            let card_r = D2D_RECT_F { left: 20.0, top: 38.0, right: 760.0, bottom: 260.0 };
            draw_settings_section(&surf, header_r, card_r, "Section", &[90.0, 150.0], &tokens, 1.0, rtl);

            let row1 = D2D_RECT_F { left: 20.0, top: 40.0, right: 760.0, bottom: 88.0 };
            let slot1 = draw_settings_row(
                &surf,
                row1,
                "Setting Toggle",
                Some("Secondary description"),
                48.0,
                ControlState { hovered: true, focused: true, ..ControlState::normal() },
                &tokens,
                1.0,
                rtl,
            );
            draw_toggle(&surf, slot1, 0.75, ControlState::normal(), &tokens, 1.0);

            let row2 = D2D_RECT_F { left: 20.0, top: 94.0, right: 760.0, bottom: 144.0 };
            let slot2 = draw_settings_row(
                &surf,
                row2,
                "Slider Setting",
                None,
                220.0,
                ControlState::normal(),
                &tokens,
                1.0,
                rtl,
            );
            let (tl, tr) = draw_slider(&surf, slot2, 0.65, Some("65%"), ControlState::normal(), &tokens, 1.0, rtl);
            assert!(tr > tl);

            let dd_r = D2D_RECT_F { left: 20.0, top: 160.0, right: 240.0, bottom: 194.0 };
            draw_dropdown(&surf, dd_r, "English", true, ControlState::normal(), &tokens, 1.0, rtl);

            let seg_r = D2D_RECT_F { left: 260.0, top: 160.0, right: 540.0, bottom: 194.0 };
            let segs = draw_segmented_control(&surf, seg_r, &["Low", "Balanced", "High"], 1, Some(2), false, &tokens, 1.0, rtl);
            assert_eq!(segs.len(), 3);

            let search_r = D2D_RECT_F { left: 560.0, top: 160.0, right: 760.0, bottom: 194.0 };
            let clr = draw_search_field(&surf, search_r, "accent", "Search...", true, true, ControlState::normal(), &tokens, 1.0, rtl);
            assert!(clr.is_some());

            for (idx, var) in [
                ButtonVariant::Primary,
                ButtonVariant::Secondary,
                ButtonVariant::Ghost,
                ButtonVariant::Danger,
            ]
            .into_iter()
            .enumerate()
            {
                let br = D2D_RECT_F {
                    left: 20.0 + idx as f32 * 130.0,
                    top: 210.0,
                    right: 140.0 + idx as f32 * 130.0,
                    bottom: 244.0,
                };
                draw_button(&surf, br, "Action", var, ControlState::normal(), &tokens, 1.0, rtl);
            }

            let icon_r = D2D_RECT_F { left: 560.0, top: 210.0, right: 594.0, bottom: 244.0 };
            draw_icon_button(&surf, icon_r, true, ControlState::normal(), &tokens, 1.0);

            draw_tooltip_bubble(&surf, 200.0, 310.0, "Tooltip Preview", true, &tokens, 1.0, rtl);
            draw_toast_pill(
                &surf,
                D2D_RECT_F { left: 280.0, top: 280.0, right: 480.0, bottom: 314.0 },
                "Saved",
                StatusTone::Success,
                &tokens,
                1.0,
                rtl,
            );
            draw_progress_indicator(
                &surf,
                D2D_RECT_F { left: 20.0, top: 330.0, right: 240.0, bottom: 336.0 },
                Some(0.6),
                0.0,
                &tokens,
                1.0,
            );
            draw_progress_indicator(
                &surf,
                D2D_RECT_F { left: 260.0, top: 324.0, right: 284.0, bottom: 348.0 },
                None,
                1.2,
                &tokens,
                1.0,
            );
            draw_status_indicator(
                &surf,
                D2D_RECT_F { left: 300.0, top: 322.0, right: 440.0, bottom: 346.0 },
                "Connected",
                StatusTone::Success,
                &tokens,
                1.0,
                rtl,
            );
            draw_device_list_item(
                &surf,
                D2D_RECT_F { left: 20.0, top: 360.0, right: 360.0, bottom: 408.0 },
                "WH-1000XM5",
                Some("Battery 85%"),
                Some("Active"),
                true,
                ControlState::normal(),
                &tokens,
                1.0,
                rtl,
            );
            draw_empty_state(
                &surf,
                D2D_RECT_F { left: 380.0, top: 360.0, right: 580.0, bottom: 430.0 },
                "No Items",
                Some("Nothing matches filter"),
                &tokens,
                1.0,
                rtl,
            );
            draw_loading_state(
                &surf,
                D2D_RECT_F { left: 600.0, top: 360.0, right: 760.0, bottom: 430.0 },
                "Loading...",
                0.5,
                &tokens,
                1.0,
                rtl,
            );
            let bar = draw_apply_changes_bar(
                &surf,
                D2D_RECT_F { left: 20.0, top: 560.0, right: 760.0, bottom: 612.0 },
                ApplyBarState::Dirty { count: 2 },
                ApplyBarLabels {
                    status: "2 unsaved changes",
                    discard: "Discard",
                    apply: "Apply Changes",
                },
                ControlState::normal(),
                ControlState::normal(),
                &tokens,
                1.0,
                rtl,
            );
            assert!(bar.apply.right > bar.apply.left);
            assert!(bar.discard.right > bar.discard.left);

            surf.end_frame_immediate().expect("component frame should present cleanly");
        }

        drop(surf);
        shutdown_shared_gfx();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}
