//! Unified native Direct2D UI component primitives driven exclusively by [`DesignTokens`].

use crate::icons_vec::{draw_vec_chevron_right, draw_vec_search, draw_vec_spinner_ring};
use crate::surface::{FontWeight, GfxSurface, TextAlign};
use crate::theme::{color_with_alpha, contrasting_text_on, draw_specular_rim, DesignTokens};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_ROUNDED_RECT,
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

/// Draws a macOS-style Inset Grouped List container (`draw_liquid_glass_card`
/// layered glass volume, soft offset shadow, and 1.0 DIP top-lit specular border).
pub fn draw_inset_group(surface: &GfxSurface, rect: D2D_RECT_F, tokens: &DesignTokens, alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.004 || rect.bottom <= rect.top || rect.right <= rect.left {
        return;
    }
    let radius = tokens.radii.card;
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    let ctx = &surface.d2d_ctx;
    unsafe {
        // 1. Soft offset ambient elevation shadow (never zero-offset halo)
        let sh_alpha = tokens.effects.shadow_opacity * (if tokens.dark { 0.48 } else { 0.32 }) * a;
        if sh_alpha > 0.004 {
            if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: sh_alpha,
            }) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: rect.left - 0.4,
                            top: rect.top + 1.2,
                            right: rect.right + 0.4,
                            bottom: rect.bottom + 2.4,
                        },
                        radiusX: radius + 0.4,
                        radiusY: radius + 0.4,
                    },
                    &sh_b,
                );
            }
        }

        // 2. Layered vertical glass volume
        let top_c = color_with_alpha(tokens.inset_group_top, a);
        let bot_c = color_with_alpha(tokens.inset_group_bg, a);
        if let Ok(grad_b) =
            surface.get_or_create_vertical_gradient(top_c, bot_c, rect.top, rect.bottom)
        {
            ctx.FillRoundedRectangle(&rr, &grad_b);
        } else if let Ok(fill_b) = surface.get_or_create_brush(bot_c) {
            ctx.FillRoundedRectangle(&rr, &fill_b);
        }
    }

    // 3. 1.0 DIP top-lit vertical specular rim
    draw_specular_rim(surface, rect, radius, tokens, a);
}

/// Elevation & material tier for unified GlassShell surfaces across every crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassSurfaceLevel {
    /// Persistent shell chrome (Dock capsule, TopBar strip).
    Chrome,
    /// Transient floating surfaces (Flyouts, Context Menus, Spotlight, Toasts, Notification banners).
    Floating,
    /// Content containers (Desktop Widgets, Control Center cards, Inset groups).
    Card,
    /// Sub-cards, interactive tiles, and compact nested glass chips.
    Control,
}

/// Renders a unified ecosystem glass surface using `DesignTokens` (respecting dark/light theme,
/// `glass_opacity`, Energy Saver / `blur_enabled` frost fallback, soft offset ambient shadow,
/// top specular sheen, and 1.0 DIP vertical specular rim).
pub fn draw_glass_surface(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    level: GlassSurfaceLevel,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.004 || rect.bottom <= rect.top || rect.right <= rect.left {
        return;
    }
    let h = rect.bottom - rect.top;
    let r = radius.clamp(0.0, (h * 0.5).max(0.0));
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: r,
        radiusY: r,
    };
    let blur_on = tokens.effects.blur_enabled;
    let (sh_mult, sh_dy, top_c, bot_c, sheen_a) = match level {
        GlassSurfaceLevel::Chrome => (
            0.0,
            0.0,
            color_with_alpha(tokens.card_top, if blur_on { 0.85 } else { 0.98 }),
            color_with_alpha(
                tokens.surface_glass,
                if blur_on {
                    if tokens.dark {
                        0.34
                    } else {
                        0.44
                    }
                } else {
                    0.96
                },
            ),
            if tokens.dark { 0.065 } else { 0.14 },
        ),
        GlassSurfaceLevel::Floating => (
            if tokens.dark { 0.72 } else { 0.46 },
            3.0,
            color_with_alpha(
                tokens.surface_elevated,
                if blur_on {
                    if tokens.dark {
                        0.90
                    } else {
                        0.92
                    }
                } else {
                    0.97
                },
            ),
            color_with_alpha(
                tokens.popover_bg,
                if blur_on {
                    if tokens.dark {
                        0.86
                    } else {
                        0.88
                    }
                } else {
                    0.97
                },
            ),
            if tokens.dark { 0.08 } else { 0.16 },
        ),
        GlassSurfaceLevel::Card => (
            if tokens.dark { 0.48 } else { 0.30 },
            1.8,
            color_with_alpha(tokens.inset_group_top, 1.0),
            color_with_alpha(tokens.inset_group_bg, 1.0),
            if tokens.dark { 0.05 } else { 0.10 },
        ),
        GlassSurfaceLevel::Control => (
            if tokens.dark { 0.28 } else { 0.18 },
            1.0,
            color_with_alpha(tokens.seg_pill_top, 1.0),
            color_with_alpha(tokens.pill_glass_bg, 1.0),
            if tokens.dark { 0.04 } else { 0.08 },
        ),
    };

    let ctx = &surface.d2d_ctx;
    unsafe {
        if sh_mult > 0.0 {
            let sh_a = (tokens.effects.shadow_opacity * sh_mult * a).clamp(0.0, 0.42);
            if sh_a > 0.004 {
                if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: sh_a,
                }) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: rect.left - 0.5,
                                top: rect.top + sh_dy * 0.5,
                                right: rect.right + 0.5,
                                bottom: rect.bottom + sh_dy,
                            },
                            radiusX: (r + 0.5).max(1.0),
                            radiusY: (r + 0.5).max(1.0),
                        },
                        &sh_b,
                    );
                }
            }
        }
        let tc = color_with_alpha(top_c, a);
        let bc = color_with_alpha(bot_c, a);
        if let Ok(grad) = surface.get_or_create_vertical_gradient(tc, bc, rect.top, rect.bottom) {
            ctx.FillRoundedRectangle(&rr, &grad);
        } else if let Ok(fb) = surface.get_or_create_brush(bc) {
            ctx.FillRoundedRectangle(&rr, &fb);
        }
        if sheen_a > 0.0 && h >= 18.0 && !tokens.effects.high_contrast {
            let sheen_bot = rect.top + (h * 0.36).clamp(6.0, 44.0);
            if let Ok(sb) = surface.get_or_create_vertical_gradient(
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: sheen_a * a,
                },
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.0,
                },
                rect.top + 0.8,
                sheen_bot,
            ) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: rect.left + 1.2,
                            top: rect.top + 0.8,
                            right: (rect.right - 1.2).max(rect.left + 1.2),
                            bottom: sheen_bot,
                        },
                        radiusX: tokens.radii.inner(r, 1.0),
                        radiusY: tokens.radii.inner(r, 1.0),
                    },
                    &sb,
                );
            }
        }
    }
    draw_specular_rim(surface, rect, r, tokens, a);
}

/// Draws an indented translucent hairline divider inside an Inset Grouped List container.
pub fn draw_inset_row_divider(
    surface: &GfxSurface,
    left: f32,
    right: f32,
    y: f32,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.004 || right <= left {
        return;
    }
    if let Ok(div_b) = surface.get_or_create_brush(color_with_alpha(tokens.hairline_divider, a)) {
        unsafe {
            surface.d2d_ctx.DrawLine(
                D2D_POINT_2F { x: left, y },
                D2D_POINT_2F { x: right, y },
                &div_b,
                0.85,
                None,
            );
        }
    }
}

/// Draws a floating translucent glass pill with soft offset elevation shadow and top specular rim
/// (used for active sidebar tabs and spring-animated segmented control indicators).
pub fn draw_floating_glass_pill(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tokens: &DesignTokens,
    accent_tint: bool,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.004 || rect.bottom <= rect.top || rect.right <= rect.left {
        return;
    }
    let ctx = &surface.d2d_ctx;
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    unsafe {
        // Subtle offset elevation shadow
        let sh_alpha = (if tokens.dark { 0.24 } else { 0.11 }) * a;
        if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: sh_alpha,
        }) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: rect.left,
                        top: rect.top + 0.9,
                        right: rect.right,
                        bottom: rect.bottom + 1.6,
                    },
                    radiusX: radius,
                    radiusY: radius,
                },
                &sh_b,
            );
        }

        // Layered glass fill
        let top_c = color_with_alpha(tokens.seg_pill_top, a);
        let bot_c = color_with_alpha(tokens.seg_pill_bg, a);
        if let Ok(grad) =
            surface.get_or_create_vertical_gradient(top_c, bot_c, rect.top, rect.bottom)
        {
            ctx.FillRoundedRectangle(&rr, &grad);
        } else if let Ok(fb) = surface.get_or_create_brush(bot_c) {
            ctx.FillRoundedRectangle(&rr, &fb);
        }

        if accent_tint {
            let tint = color_with_alpha(tokens.accent, (if tokens.dark { 0.16 } else { 0.11 }) * a);
            if let Ok(tb) = surface.get_or_create_brush(tint) {
                ctx.FillRoundedRectangle(&rr, &tb);
            }
        }
    }
    draw_specular_rim(surface, rect, radius, tokens, a);
}

/// Draws a compact semantic mini-tag pill (used for System Footprint ownership/status badges).
pub fn draw_mini_badge(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    label: &str,
    tone: StatusTone,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.004 || label.is_empty() {
        return;
    }
    let (bg_c, bd_c, fg_c) = match tone {
        StatusTone::Neutral => (
            tokens.pill_glass_bg,
            tokens.pill_glass_border,
            tokens.text_secondary,
        ),
        StatusTone::Accent => (
            color_with_alpha(tokens.accent, if tokens.dark { 0.18 } else { 0.12 }),
            color_with_alpha(tokens.accent, if tokens.dark { 0.34 } else { 0.26 }),
            if tokens.dark {
                tokens.text
            } else {
                tokens.accent
            },
        ),
        StatusTone::Success => (
            color_with_alpha(tokens.success, if tokens.dark { 0.18 } else { 0.12 }),
            color_with_alpha(tokens.success, if tokens.dark { 0.36 } else { 0.28 }),
            if tokens.dark {
                D2D1_COLOR_F {
                    r: 0.45,
                    g: 0.92,
                    b: 0.64,
                    a: 1.0,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.06,
                    g: 0.48,
                    b: 0.25,
                    a: 1.0,
                }
            },
        ),
        StatusTone::Warning => (
            color_with_alpha(tokens.warning, if tokens.dark { 0.18 } else { 0.14 }),
            color_with_alpha(tokens.warning, if tokens.dark { 0.36 } else { 0.30 }),
            if tokens.dark {
                D2D1_COLOR_F {
                    r: 0.99,
                    g: 0.78,
                    b: 0.34,
                    a: 1.0,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.62,
                    g: 0.36,
                    b: 0.02,
                    a: 1.0,
                }
            },
        ),
        StatusTone::Danger => (
            tokens.danger_glass_bg,
            tokens.danger_glass_border,
            tokens.danger_text,
        ),
    };
    let h = (rect.bottom - rect.top).max(1.0);
    let r = (h * 0.5).min(6.0);
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: r,
        radiusY: r,
    };
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(color_with_alpha(bg_c, a)) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bb);
        }
        if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(bd_c, a)) {
            surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd, 0.75, None);
        }
    }
    draw_single_line(
        surface,
        label,
        tokens.typography.badge,
        FontWeight::SemiBold,
        TextAlign::Center,
        rtl,
        rect,
        color_with_alpha(fg_c, a),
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
            surface
                .d2d_ctx
                .DrawRoundedRectangle(&rr, &border_b, 0.9, None);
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
    let pill_w = (rect.right - rect.left).clamp(28.0, 38.0);
    let pill_h = (rect.bottom - rect.top).clamp(16.0, 20.0);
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
            if let Ok(bb) =
                surface.get_or_create_brush(color_with_alpha(tokens.border, a * (1.0 - p)))
            {
                surface.d2d_ctx.DrawRoundedRectangle(&rr, &bb, 0.85, None);
            }
        }
        let knob_r = (r - 2.4).max(4.0);
        let travel = (pill_w - pill_h).max(0.0);
        let knob_x = pill.left + r + travel * p;
        // Tactile macOS Sequoia / iOS press stretch: elongates knob toward travel direction while held.
        let stretch = if state.pressed && !state.disabled {
            (travel * 0.24).clamp(2.0, 4.5)
        } else {
            0.0
        };
        let (k_left, k_right) = if p < 0.5 {
            (knob_x - knob_r, knob_x + knob_r + stretch)
        } else {
            (knob_x - knob_r - stretch, knob_x + knob_r)
        };
        let knob_rect = D2D_RECT_F {
            left: k_left,
            top: cy - knob_r,
            right: k_right,
            bottom: cy + knob_r,
        };
        if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.18 * a,
        }) {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: knob_rect.left,
                        top: knob_rect.top + 0.85,
                        right: knob_rect.right,
                        bottom: knob_rect.bottom + 0.85,
                    },
                    radiusX: knob_r,
                    radiusY: knob_r,
                },
                &sh_b,
            );
        }
        if let Ok(kb) = surface.get_or_create_brush(knob_c) {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: knob_rect,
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

/// Draws a horizontal slider with active accent track, glass pill thumb, and optional right-aligned value badge (`Slider`).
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
    let gap = if value_label.is_some() {
        tokens.space.sm
    } else {
        0.0
    };

    let thumb_half_w = if state.pressed {
        11.5
    } else if state.hovered {
        11.0
    } else {
        10.5
    };
    let thumb_half_h = if state.pressed {
        7.0
    } else if state.hovered {
        6.6
    } else {
        6.2
    };
    let end_inset = 11.5_f32;

    let (track_left, track_right, badge_rect) = if rtl {
        let br = D2D_RECT_F {
            left: rect.left,
            top: (rect.top + rect.bottom) * 0.5 - 11.0,
            right: (rect.left + badge_w).min(rect.right),
            bottom: (rect.top + rect.bottom) * 0.5 + 11.0,
        };
        let tl = if value_label.is_some() {
            (br.right + gap + end_inset).min(rect.right - 20.0)
        } else {
            (rect.left + end_inset).min(rect.right - end_inset)
        };
        (tl, (rect.right - end_inset).max(tl + 1.0), br)
    } else {
        let br = D2D_RECT_F {
            left: (rect.right - badge_w).max(rect.left),
            top: (rect.top + rect.bottom) * 0.5 - 11.0,
            right: rect.right,
            bottom: (rect.top + rect.bottom) * 0.5 + 11.0,
        };
        let tr = if value_label.is_some() {
            (br.left - gap - end_inset).max(rect.left + 20.0)
        } else {
            (rect.right - end_inset).max(rect.left + end_inset + 1.0)
        };
        ((rect.left + end_inset).min(tr - 1.0), tr, br)
    };

    let cy = (rect.top + rect.bottom) * 0.5;
    let track_h = 5.0_f32;
    let track_r = track_h * 0.5;
    let full_track_rect = D2D_RECT_F {
        left: (track_left - end_inset + 2.0).max(rect.left),
        top: cy - track_r,
        right: (track_right + end_inset - 2.0).min(if value_label.is_some() && !rtl {
            badge_rect.left - gap
        } else {
            rect.right
        }),
        bottom: cy + track_r,
    };
    let span = (track_right - track_left).max(1.0);
    let knob_x = if rtl {
        track_right - span * v
    } else {
        track_left + span * v
    };
    let active_rect = if rtl {
        D2D_RECT_F {
            left: knob_x.min(full_track_rect.right),
            ..full_track_rect
        }
    } else {
        D2D_RECT_F {
            right: knob_x.max(full_track_rect.left),
            ..full_track_rect
        }
    };

    unsafe {
        // Recessed glass track
        let track_c = if tokens.dark {
            tokens.seg_track_bg
        } else {
            tokens.surface_idle
        };
        if let Ok(tb) = surface.get_or_create_brush(color_with_alpha(track_c, a)) {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: full_track_rect,
                    radiusX: track_r,
                    radiusY: track_r,
                },
                &tb,
            );
        }
        if let Ok(tbd) = surface.get_or_create_brush(color_with_alpha(tokens.hairline_divider, a)) {
            surface.d2d_ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: full_track_rect,
                    radiusX: track_r,
                    radiusY: track_r,
                },
                &tbd,
                0.7,
                None,
            );
        }

        // Accent active fill
        let fill_c = if (state.hovered || state.pressed) && !state.disabled {
            tokens.accent_hover
        } else {
            tokens.accent
        };
        if active_rect.right > active_rect.left + 0.5 {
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
        }

        // Glass pill thumb (macOS Sequoia capsule knob)
        let knob_rect = D2D_RECT_F {
            left: knob_x - thumb_half_w,
            top: cy - thumb_half_h,
            right: knob_x + thumb_half_w,
            bottom: cy + thumb_half_h,
        };
        let knob_r = thumb_half_h;
        // Soft offset shadow under pill thumb
        if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: (if tokens.dark { 0.34 } else { 0.18 }) * a,
        }) {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: knob_rect.left,
                        top: knob_rect.top + 1.1,
                        right: knob_rect.right,
                        bottom: knob_rect.bottom + 1.8,
                    },
                    radiusX: knob_r,
                    radiusY: knob_r,
                },
                &sh_b,
            );
        }
        // Top-lit glass pill fill
        let thumb_top = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.99 * a,
        };
        let thumb_bot = D2D1_COLOR_F {
            r: if tokens.dark { 0.88 } else { 0.94 },
            g: if tokens.dark { 0.90 } else { 0.95 },
            b: if tokens.dark { 0.95 } else { 0.98 },
            a: 0.96 * a,
        };
        let knob_rr = D2D1_ROUNDED_RECT {
            rect: knob_rect,
            radiusX: knob_r,
            radiusY: knob_r,
        };
        if let Ok(grad) = surface.get_or_create_vertical_gradient(
            thumb_top,
            thumb_bot,
            knob_rect.top,
            knob_rect.bottom,
        ) {
            surface.d2d_ctx.FillRoundedRectangle(&knob_rr, &grad);
        } else if let Ok(kb) = surface.get_or_create_brush(thumb_top) {
            surface.d2d_ctx.FillRoundedRectangle(&knob_rr, &kb);
        }
        let rim_c = if state.pressed {
            color_with_alpha(tokens.accent, 0.72 * a)
        } else if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.45 * a,
            }
        } else {
            D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.16 * a,
            }
        };
        if let Ok(rb) = surface.get_or_create_brush(rim_c) {
            surface
                .d2d_ctx
                .DrawRoundedRectangle(&knob_rr, &rb, 0.9, None);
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
                surface
                    .d2d_ctx
                    .DrawRoundedRectangle(&badge_rr, &bd, 0.8, None);
            }
        }
        surface.draw_tabular_line(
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
    (track_left, track_right)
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
    let chev_x = if rtl {
        rect.left + 12.0
    } else {
        rect.right - 12.0
    };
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
    let _ = draw_vec_chevron_right(
        surface,
        chev_x,
        chev_y,
        9.0,
        color_with_alpha(tokens.text_secondary, a),
    );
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
    draw_segmented_control_animated(
        surface,
        rect,
        labels,
        selected_idx,
        if selected_idx < labels.len() {
            Some(selected_idx as f32)
        } else {
            None
        },
        hovered_idx,
        disabled,
        tokens,
        alpha,
        rtl,
    )
}

/// Draws a macOS-style segmented control with a recessed inner track (`3.0` DIP inset)
/// and a spring-animated floating translucent glass pill at `pill_pos` (`0.0..(n-1) as f32`).
#[allow(clippy::too_many_arguments)]
pub fn draw_segmented_control_animated(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    labels: &[&str],
    selected_idx: usize,
    pill_pos: Option<f32>,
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
    let pad = 3.0_f32;
    let inner_w = (total_w - pad * 2.0).max(1.0);
    let seg_w = inner_w / n as f32;
    let track_r = tokens.radii.control + 1.0;
    let pill_r = (track_r - 2.5).max(5.0);

    let track_rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: track_r,
        radiusY: track_r,
    };
    unsafe {
        if let Ok(tb) = surface.get_or_create_brush(color_with_alpha(tokens.seg_track_bg, a)) {
            surface.d2d_ctx.FillRoundedRectangle(&track_rr, &tb);
        }
        if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(tokens.hairline_divider, a)) {
            surface
                .d2d_ctx
                .DrawRoundedRectangle(&track_rr, &bd, 0.85, None);
        }
    }

    // Subtle vertical hairlines between inactive non-adjacent segments
    if n > 2 {
        let active_vis = pill_pos.map(|p| {
            let clamped = p.clamp(0.0, (n - 1) as f32);
            if rtl {
                (n - 1) as f32 - clamped
            } else {
                clamped
            }
        });
        if let Ok(div_b) =
            surface.get_or_create_brush(color_with_alpha(tokens.hairline_divider, 0.9 * a))
        {
            for sep in 1..n {
                let near_pill = active_vis
                    .map(|av| (sep as f32 - (av + 0.5)).abs() < 0.78)
                    .unwrap_or(false);
                if !near_pill {
                    let sx = rect.left + pad + sep as f32 * seg_w;
                    unsafe {
                        surface.d2d_ctx.DrawLine(
                            D2D_POINT_2F {
                                x: sx,
                                y: rect.top + 7.5,
                            },
                            D2D_POINT_2F {
                                x: sx,
                                y: rect.bottom - 7.5,
                            },
                            &div_b,
                            0.75,
                            None,
                        );
                    }
                }
            }
        }
    }

    // Hover highlight on inactive hovered segment
    if let Some(h_idx) = hovered_idx.filter(|&i| i < n && i != selected_idx && !disabled) {
        let vis_h = if rtl { n - 1 - h_idx } else { h_idx };
        let hr = D2D_RECT_F {
            left: rect.left + pad + vis_h as f32 * seg_w,
            top: rect.top + pad,
            right: rect.left + pad + (vis_h + 1) as f32 * seg_w,
            bottom: rect.bottom - pad,
        };
        if let Ok(hb) =
            surface.get_or_create_brush(color_with_alpha(tokens.surface_hover, 0.85 * a))
        {
            unsafe {
                surface.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: hr,
                        radiusX: pill_r,
                        radiusY: pill_r,
                    },
                    &hb,
                );
            }
        }
    }

    // Floating spring-animated glass pill
    if let Some(raw_pos) = pill_pos {
        let clamped = raw_pos.clamp(0.0, (n - 1) as f32);
        let visual_pos = if rtl {
            (n - 1) as f32 - clamped
        } else {
            clamped
        };
        let pill_rect = D2D_RECT_F {
            left: rect.left + pad + visual_pos * seg_w,
            top: rect.top + pad,
            right: rect.left + pad + (visual_pos + 1.0) * seg_w,
            bottom: rect.bottom - pad,
        };
        draw_floating_glass_pill(surface, pill_rect, pill_r, tokens, true, a);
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
        let fg = if disabled {
            tokens.disabled_text
        } else if is_sel || is_hov {
            tokens.text
        } else {
            tokens.text_secondary
        };
        draw_single_line(
            surface,
            label,
            tokens.typography.secondary,
            if is_sel {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            },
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
    let border = if focused {
        tokens.accent
    } else {
        tokens.border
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
        if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(border, a)) {
            surface
                .d2d_ctx
                .DrawRoundedRectangle(&rr, &bd, if focused { 1.3 } else { 0.9 }, None);
        }
    }

    let cy = (rect.top + rect.bottom) * 0.5;
    let icon_x = if rtl {
        rect.right - 16.0
    } else {
        rect.left + 16.0
    };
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
                            D2D_POINT_2F {
                                x: caret_x,
                                y: cy - 7.5,
                            },
                            D2D_POINT_2F {
                                x: caret_x,
                                y: cy + 7.5,
                            },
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
                tokens.accent_text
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
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }
            } else if state.pressed {
                tokens.control_pressed
            } else if state.hovered {
                tokens.surface_hover
            } else {
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }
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
                color_with_alpha(tokens.danger_glass_hover, 1.25)
            } else if state.hovered {
                tokens.danger_glass_hover
            } else {
                tokens.danger_glass_bg
            };
            let border = if state.disabled {
                tokens.border
            } else if state.hovered || state.pressed {
                color_with_alpha(tokens.danger_glass_border, 1.4)
            } else {
                tokens.danger_glass_border
            };
            let text_c = if state.disabled {
                tokens.disabled_text
            } else {
                tokens.danger_text
            };
            (base, Some(border), text_c)
        }
    };

    unsafe {
        if bg.a > 0.001 {
            if let Ok(bb) = surface.get_or_create_brush(color_with_alpha(bg, a)) {
                surface.d2d_ctx.FillRoundedRectangle(&rr, &bb);
            }
        }
        if let Some(bd_c) = border_opt {
            if matches!(variant, ButtonVariant::Secondary) && !state.disabled {
                draw_specular_rim(surface, draw_r, tokens.radii.control, tokens, a * 0.72);
            } else if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(bd_c, a)) {
                surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd, 0.9, None);
            }
        } else if matches!(variant, ButtonVariant::Primary) && !state.disabled {
            draw_specular_rim(surface, draw_r, tokens.radii.control, tokens, a * 0.45);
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

/// Draws a Hold-to-Confirm action button with an RTL-aware clipped progress fill.
/// Uses `tokens.danger` fill for `ButtonVariant::Danger` and `tokens.accent` otherwise, keeping
/// foreground contrast legible across Dark/Light themes and respecting `progress` in `[0.0, 1.0]`.
pub fn draw_hold_to_confirm_button(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    label: &str,
    variant: ButtonVariant,
    state: ControlState,
    progress: f32,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0) * if state.disabled { 0.52 } else { 1.0 };
    let p = if progress.is_nan() {
        0.0
    } else {
        progress.clamp(0.0, 1.0)
    };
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

    // Draw base chrome using existing `draw_button` palette (without text so fill stays beneath text).
    let (bg, border_opt, base_fg, fill_c) = match variant {
        ButtonVariant::Danger => (
            if state.disabled {
                tokens.disabled_bg
            } else if state.hovered || state.pressed {
                tokens.danger_glass_hover
            } else {
                tokens.danger_glass_bg
            },
            if state.disabled {
                tokens.border
            } else {
                tokens.danger_glass_border
            },
            if state.disabled {
                tokens.disabled_text
            } else {
                tokens.danger_text
            },
            tokens.danger,
        ),
        _ => (
            if state.disabled {
                tokens.disabled_bg
            } else if state.hovered || state.pressed {
                tokens.card_hover
            } else {
                tokens.surface_idle
            },
            tokens.border,
            if state.disabled {
                tokens.disabled_text
            } else {
                tokens.text
            },
            tokens.accent,
        ),
    };

    unsafe {
        if bg.a > 0.001 {
            if let Ok(bb) = surface.get_or_create_brush(color_with_alpha(bg, a)) {
                surface.d2d_ctx.FillRoundedRectangle(&rr, &bb);
            }
        }
        if p > 0.001 && !state.disabled {
            let w = (draw_r.right - draw_r.left).max(0.0);
            let fill_w = w * p;
            let clip_r = if rtl {
                D2D_RECT_F {
                    left: draw_r.right - fill_w,
                    ..draw_r
                }
            } else {
                D2D_RECT_F {
                    right: draw_r.left + fill_w,
                    ..draw_r
                }
            };
            // SAFETY: `PushAxisAlignedClip` is always paired with `PopAxisAlignedClip` below with no early return.
            surface
                .d2d_ctx
                .PushAxisAlignedClip(&clip_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if let Ok(fb) = surface.get_or_create_brush(color_with_alpha(fill_c, a * 0.88)) {
                surface.d2d_ctx.FillRoundedRectangle(&rr, &fb);
            }
            surface.d2d_ctx.PopAxisAlignedClip();
        }
        if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(border_opt, a)) {
            surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd, 0.9, None);
        }
        if !state.disabled {
            draw_specular_rim(surface, draw_r, tokens.radii.control, tokens, a * 0.45);
        }
    }

    let fg = if p > 0.55 && !state.disabled {
        contrasting_text_on(fill_c)
    } else {
        base_fg
    };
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
    let Ok(font) = surface.create_font_ex(font_size, FontWeight::Medium, TextAlign::Center, rtl)
    else {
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
        surface
            .d2d_ctx
            .DrawRoundedRectangle(&rr, &border_b, 1.0, None);

        if let Ok(geom) = surface.d2d_factory.CreatePathGeometry() {
            if let Ok(sink) = geom.Open() {
                let overlap_y = if arrow_down {
                    base_y - 1.5
                } else {
                    base_y + 1.5
                };
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: tip_x - arrow_half_w,
                        y: overlap_y,
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddLine(D2D_POINT_2F { x: tip_x, y: tip_y });
                sink.AddLine(D2D_POINT_2F {
                    x: tip_x + arrow_half_w,
                    y: overlap_y,
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    surface.d2d_ctx.FillGeometry(&geom, &bg_b, None);
                    surface.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            x: tip_x - arrow_half_w,
                            y: base_y,
                        },
                        D2D_POINT_2F { x: tip_x, y: tip_y },
                        &border_b,
                        1.0,
                        None,
                    );
                    surface.d2d_ctx.DrawLine(
                        D2D_POINT_2F { x: tip_x, y: tip_y },
                        D2D_POINT_2F {
                            x: tip_x + arrow_half_w,
                            y: base_y,
                        },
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
        if let Ok(bg_b) = surface.get_or_create_brush(color_with_alpha(tokens.surface_elevated, a))
        {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bg_b);
        }
        if let Ok(bd_b) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
            surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd_b, 1.0, None);
        }
        if !matches!(tone, StatusTone::Neutral) {
            let dot_x = if rtl {
                rect.right - 14.0
            } else {
                rect.left + 14.0
            };
            let dot_y = (rect.top + rect.bottom) * 0.5;
            if let Ok(dot_b) = surface.get_or_create_brush(color_with_alpha(tone.color(tokens), a))
            {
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
                if let Ok(tb) =
                    surface.get_or_create_brush(color_with_alpha(tokens.surface_idle, a))
                {
                    surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect,
                            radiusX: r,
                            radiusY: r,
                        },
                        &tb,
                    );
                }
                if fill_w > 0.5 {
                    let fill_rect = D2D_RECT_F {
                        right: rect.left + fill_w.max(h.min(rect.right - rect.left)),
                        ..rect
                    };
                    if let Ok(fb) = surface.get_or_create_brush(color_with_alpha(tokens.accent, a))
                    {
                        surface.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: fill_rect,
                                radiusX: r,
                                radiusY: r,
                            },
                            &fb,
                        );
                    }
                }
            }
        }
        None => {
            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            let sz = (rect.right - rect.left)
                .min(rect.bottom - rect.top)
                .clamp(12.0, 28.0);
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
        let dot_x = if rtl {
            rect.right - 10.0
        } else {
            rect.left + 10.0
        };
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
                D2D_RECT_F {
                    bottom: mid_y + 1.0,
                    ..text_r
                },
                color_with_alpha(tokens.text, a),
            );
            draw_single_line(
                surface,
                sub,
                tokens.typography.caption,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    top: mid_y,
                    ..text_r
                },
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
            color_with_alpha(
                if active {
                    tokens.accent
                } else {
                    tokens.text_secondary
                },
                a,
            ),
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
    let show_actions = matches!(state, ApplyBarState::Dirty { .. } | ApplyBarState::Failed);
    draw_apply_changes_bar_animated(
        surface,
        rect,
        state,
        labels,
        discard_state,
        apply_state,
        if show_actions { 1.0 } else { 0.0 },
        tokens,
        alpha,
        rtl,
    )
}

/// Computes DirectWrite-measured Discard and Apply button rectangles for the sticky Settings
/// footer so long localized labels (e.g. Russian/German/Ukrainian) never clip with ellipsis.
pub fn measure_apply_bar_rects(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    discard_label: &str,
    apply_label: &str,
    tokens: &DesignTokens,
    rtl: bool,
) -> ApplyBarRects {
    let pad = tokens.space.md;
    let gap = tokens.space.sm;
    let btn_h = (rect.bottom - rect.top - 14.0).clamp(28.0, tokens.metrics.button_height + 2.0);
    let btn_y = (rect.top + rect.bottom - btn_h) * 0.5;
    let bar_w = (rect.right - rect.left).max(1.0);

    let (raw_apply_w, raw_discard_w) = if let Ok(fmt) = surface.create_font_ex(
        tokens.typography.body,
        FontWeight::SemiBold,
        TextAlign::Center,
        rtl,
    ) {
        let aw = (surface.measure_text_width(apply_label, &fmt) + 32.0).ceil();
        let dw = (surface.measure_text_width(discard_label, &fmt) + 28.0).ceil();
        (aw.clamp(112.0, 260.0), dw.clamp(88.0, 210.0))
    } else {
        (132.0, 96.0)
    };

    // Reserve reasonable room for the left/right status indicator while keeping full button labels readable
    let max_btns_w = (bar_w - pad * 3.0 - gap - 130.0).max(180.0);
    let total_raw = raw_apply_w + raw_discard_w;
    let (apply_w, discard_w) = if total_raw > max_btns_w && total_raw > 1.0 {
        let scale = max_btns_w / total_raw;
        (
            (raw_apply_w * scale).max(96.0),
            (raw_discard_w * scale).max(76.0),
        )
    } else {
        (raw_apply_w, raw_discard_w)
    };

    let (discard, apply) = if rtl {
        let ar = D2D_RECT_F {
            left: rect.left + pad,
            top: btn_y,
            right: (rect.left + pad + apply_w).min(rect.right - pad),
            bottom: btn_y + btn_h,
        };
        let dr = D2D_RECT_F {
            left: (ar.right + gap).min(rect.right - pad),
            top: btn_y,
            right: (ar.right + gap + discard_w).min(rect.right - pad),
            bottom: btn_y + btn_h,
        };
        (dr, ar)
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
        (dr, ar)
    };

    ApplyBarRects { discard, apply }
}

/// Draws the sticky frosted glass Apply / Discard footer bar with smooth spring-driven
/// reveal (`action_progress` in `0.0..=1.0`, rendered via a zero-allocation `OpacityLayerGuard`).
#[allow(clippy::too_many_arguments)]
pub fn draw_apply_changes_bar_animated(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    state: ApplyBarState,
    labels: ApplyBarLabels<'_>,
    discard_state: ControlState,
    apply_state: ControlState,
    action_progress: f32,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) -> ApplyBarRects {
    let a = alpha.clamp(0.0, 1.0);
    let act_t = action_progress.clamp(0.0, 1.0);
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.card,
        radiusY: tokens.radii.card,
    };
    unsafe {
        // Soft offset shadow lifting the floating sticky bar
        let sh_a = (if tokens.dark { 0.28 } else { 0.12 }) * a;
        if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: sh_a,
        }) {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: rect.left,
                        top: rect.top + 1.5,
                        right: rect.right,
                        bottom: rect.bottom + 3.0,
                    },
                    radiusX: tokens.radii.card,
                    radiusY: tokens.radii.card,
                },
                &sh_b,
            );
        }
        if let Ok(bg) = surface.get_or_create_brush(color_with_alpha(tokens.surface_elevated, a)) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bg);
        }
    }
    draw_specular_rim(surface, rect, tokens.radii.card, tokens, a);

    let pad = tokens.space.md;
    let bar_rects =
        measure_apply_bar_rects(surface, rect, labels.discard, labels.apply, tokens, rtl);
    let discard_r = bar_rects.discard;
    let apply_r = bar_rects.apply;
    let status_r = if rtl {
        D2D_RECT_F {
            left: if act_t > 0.02 {
                (discard_r.right + pad).min(rect.right - pad)
            } else {
                rect.left + pad
            },
            top: rect.top,
            right: rect.right - pad,
            bottom: rect.bottom,
        }
    } else {
        D2D_RECT_F {
            left: rect.left + pad,
            top: rect.top,
            right: if act_t > 0.02 {
                (discard_r.left - pad).max(rect.left + pad)
            } else {
                rect.right - pad
            },
            bottom: rect.bottom,
        }
    };

    let tone = match state {
        ApplyBarState::UpToDate => StatusTone::Success,
        ApplyBarState::Dirty { .. } => StatusTone::Accent,
        ApplyBarState::Applying => StatusTone::Accent,
        ApplyBarState::Applied => StatusTone::Success,
        ApplyBarState::Failed => StatusTone::Danger,
    };
    let dot_r = 3.8;
    let cy = (status_r.top + status_r.bottom) * 0.5;
    let dot_x = if rtl {
        status_r.right - 7.0
    } else {
        status_r.left + 7.0
    };
    let dot_col = tone.color(tokens);
    unsafe {
        if let Ok(glow_b) = surface.get_or_create_brush(color_with_alpha(dot_col, 0.24 * a)) {
            surface.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: dot_x, y: cy },
                    radiusX: dot_r + 2.6,
                    radiusY: dot_r + 2.6,
                },
                &glow_b,
            );
        }
        if let Ok(db) = surface.get_or_create_brush(color_with_alpha(dot_col, a)) {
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
        D2D_RECT_F {
            right: status_r.right - 18.0,
            ..status_r
        }
    } else {
        D2D_RECT_F {
            left: status_r.left + 18.0,
            ..status_r
        }
    };
    draw_single_line(
        surface,
        labels.status,
        tokens.typography.secondary,
        if matches!(state, ApplyBarState::Dirty { .. } | ApplyBarState::Failed) {
            FontWeight::SemiBold
        } else {
            FontWeight::Medium
        },
        TextAlign::Leading,
        rtl,
        text_sr,
        color_with_alpha(tokens.text, a),
    );

    if act_t > 0.02 {
        let slide_y = (1.0 - act_t) * 4.5;
        let anim_discard_r = D2D_RECT_F {
            top: discard_r.top + slide_y,
            bottom: discard_r.bottom + slide_y,
            ..discard_r
        };
        let anim_apply_r = D2D_RECT_F {
            top: apply_r.top + slide_y,
            bottom: apply_r.bottom + slide_y,
            ..apply_r
        };
        let can_act = matches!(state, ApplyBarState::Dirty { .. } | ApplyBarState::Failed);
        let eff_discard = if can_act {
            discard_state
        } else {
            ControlState::disabled()
        };
        let eff_apply = if can_act {
            apply_state
        } else {
            ControlState::disabled()
        };
        let _layer = if act_t < 0.995 {
            Some(surface.push_opacity_layer(act_t, rect))
        } else {
            None
        };
        draw_button(
            surface,
            anim_discard_r,
            labels.discard,
            ButtonVariant::Secondary,
            eff_discard,
            tokens,
            a,
            rtl,
        );
        draw_button(
            surface,
            anim_apply_r,
            labels.apply,
            ButtonVariant::Primary,
            eff_apply,
            tokens,
            a,
            rtl,
        );
    }

    ApplyBarRects {
        discard: discard_r,
        apply: apply_r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::shutdown_shared_gfx;
    use crate::surface::tests::{create_headless_test_hwnd, TEST_GFX_LOCK};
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
            let header_r = D2D_RECT_F {
                left: 20.0,
                top: 12.0,
                right: 760.0,
                bottom: 34.0,
            };
            let card_r = D2D_RECT_F {
                left: 20.0,
                top: 38.0,
                right: 760.0,
                bottom: 260.0,
            };
            draw_settings_section(
                &surf,
                header_r,
                card_r,
                "Section",
                &[90.0, 150.0],
                &tokens,
                1.0,
                rtl,
            );

            let row1 = D2D_RECT_F {
                left: 20.0,
                top: 40.0,
                right: 760.0,
                bottom: 88.0,
            };
            let slot1 = draw_settings_row(
                &surf,
                row1,
                "Setting Toggle",
                Some("Secondary description"),
                48.0,
                ControlState {
                    hovered: true,
                    focused: true,
                    ..ControlState::normal()
                },
                &tokens,
                1.0,
                rtl,
            );
            draw_toggle(&surf, slot1, 0.75, ControlState::normal(), &tokens, 1.0);

            let row2 = D2D_RECT_F {
                left: 20.0,
                top: 94.0,
                right: 760.0,
                bottom: 144.0,
            };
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
            let (tl, tr) = draw_slider(
                &surf,
                slot2,
                0.65,
                Some("65%"),
                ControlState::normal(),
                &tokens,
                1.0,
                rtl,
            );
            assert!(tr > tl);

            let dd_r = D2D_RECT_F {
                left: 20.0,
                top: 160.0,
                right: 240.0,
                bottom: 194.0,
            };
            draw_dropdown(
                &surf,
                dd_r,
                "English",
                true,
                ControlState::normal(),
                &tokens,
                1.0,
                rtl,
            );

            let seg_r = D2D_RECT_F {
                left: 260.0,
                top: 160.0,
                right: 540.0,
                bottom: 194.0,
            };
            let segs = draw_segmented_control(
                &surf,
                seg_r,
                &["Low", "Balanced", "High"],
                1,
                Some(2),
                false,
                &tokens,
                1.0,
                rtl,
            );
            assert_eq!(segs.len(), 3);

            let search_r = D2D_RECT_F {
                left: 560.0,
                top: 160.0,
                right: 760.0,
                bottom: 194.0,
            };
            let clr = draw_search_field(
                &surf,
                search_r,
                "accent",
                "Search...",
                true,
                true,
                ControlState::normal(),
                &tokens,
                1.0,
                rtl,
            );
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
                draw_button(
                    &surf,
                    br,
                    "Action",
                    var,
                    ControlState::normal(),
                    &tokens,
                    1.0,
                    rtl,
                );
            }

            let icon_r = D2D_RECT_F {
                left: 560.0,
                top: 210.0,
                right: 594.0,
                bottom: 244.0,
            };
            draw_icon_button(&surf, icon_r, true, ControlState::normal(), &tokens, 1.0);

            draw_tooltip_bubble(
                &surf,
                200.0,
                310.0,
                "Tooltip Preview",
                true,
                &tokens,
                1.0,
                rtl,
            );
            draw_toast_pill(
                &surf,
                D2D_RECT_F {
                    left: 280.0,
                    top: 280.0,
                    right: 480.0,
                    bottom: 314.0,
                },
                "Saved",
                StatusTone::Success,
                &tokens,
                1.0,
                rtl,
            );
            draw_progress_indicator(
                &surf,
                D2D_RECT_F {
                    left: 20.0,
                    top: 330.0,
                    right: 240.0,
                    bottom: 336.0,
                },
                Some(0.6),
                0.0,
                &tokens,
                1.0,
            );
            draw_progress_indicator(
                &surf,
                D2D_RECT_F {
                    left: 260.0,
                    top: 324.0,
                    right: 284.0,
                    bottom: 348.0,
                },
                None,
                1.2,
                &tokens,
                1.0,
            );
            draw_status_indicator(
                &surf,
                D2D_RECT_F {
                    left: 300.0,
                    top: 322.0,
                    right: 440.0,
                    bottom: 346.0,
                },
                "Connected",
                StatusTone::Success,
                &tokens,
                1.0,
                rtl,
            );
            draw_device_list_item(
                &surf,
                D2D_RECT_F {
                    left: 20.0,
                    top: 360.0,
                    right: 360.0,
                    bottom: 408.0,
                },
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
                D2D_RECT_F {
                    left: 380.0,
                    top: 360.0,
                    right: 580.0,
                    bottom: 430.0,
                },
                "No Items",
                Some("Nothing matches filter"),
                &tokens,
                1.0,
                rtl,
            );
            draw_loading_state(
                &surf,
                D2D_RECT_F {
                    left: 600.0,
                    top: 360.0,
                    right: 760.0,
                    bottom: 430.0,
                },
                "Loading...",
                0.5,
                &tokens,
                1.0,
                rtl,
            );
            let bar = draw_apply_changes_bar(
                &surf,
                D2D_RECT_F {
                    left: 20.0,
                    top: 560.0,
                    right: 760.0,
                    bottom: 612.0,
                },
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

            // Long localized button labels must dynamically widen beyond legacy 132 DIP cap
            let ru_rects = measure_apply_bar_rects(
                &surf,
                D2D_RECT_F {
                    left: 20.0,
                    top: 560.0,
                    right: 760.0,
                    bottom: 612.0,
                },
                "Отменить",
                "Применить изменения",
                &tokens,
                rtl,
            );
            assert!(
                (ru_rects.apply.right - ru_rects.apply.left) > 150.0,
                "Russian 'Применить изменения' button should widen dynamically, got {}",
                ru_rects.apply.right - ru_rects.apply.left
            );

            surf.end_frame_immediate()
                .expect("component frame should present cleanly");
        }

        drop(surf);
        shutdown_shared_gfx();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}
