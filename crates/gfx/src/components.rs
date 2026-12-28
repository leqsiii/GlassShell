//! Unified native Direct2D UI component primitives driven exclusively by [`DesignTokens`].

use crate::icons_vec::{
    draw_symbol_text, draw_vec_chevron_vertical, draw_vec_close_x, draw_vec_search,
    draw_vec_spinner_ring,
};
use crate::surface::{FontWeight, GfxSurface, TextAlign};
use crate::theme::{
    color_from_rgba, color_with_alpha, contrasting_text_on, draw_cursor_prism_rim, draw_frost_edge,
    draw_glass_sheen, draw_specular_rim, fill_glass_cutout, DesignTokens, HAIRLINE_DARK,
    HAIRLINE_LIGHT,
};
use glass_core::design::LIGHT_PILL_ALPHA;
use glass_core::{logging::log_msg, LogLevel};
use glass_core::{
    ChromaticEdgeMode, SemanticBadgeTone, SurfaceRole, VisualizerPalette, R_CAPSULE, R_KEYCAP,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F,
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
    /// Empty when there is nothing to look through.
    pub review: &'a str,
    pub discard: &'a str,
    pub apply: &'a str,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ApplyBarRects {
    pub review: D2D_RECT_F,
    pub discard: D2D_RECT_F,
    pub apply: D2D_RECT_F,
}

/// `rect` with room for a whole line of text of `size`. Text is centered vertically, so it stays in
/// place, and a row that is too low for larger text does not cut the letters.
pub fn whole_line_rect(rect: D2D_RECT_F, size: f32) -> D2D_RECT_F {
    const LINE: f32 = 1.42;
    let missing = (size * LINE - (rect.bottom - rect.top)).max(0.0) * 0.5;
    D2D_RECT_F {
        top: rect.top - missing,
        bottom: rect.bottom + missing,
        ..rect
    }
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
    let rect = whole_line_rect(rect, size);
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

/// Draws a crisp keyboard-only focus ring around `rect` (`2.0 DIP` outer `accent @ 75%`, `2 DIP` offset).
pub fn draw_focus_ring(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.004 {
        return;
    }
    let ring_color = if tokens.effects.high_contrast {
        color_with_alpha(tokens.focus_ring, a)
    } else {
        color_with_alpha(tokens.accent, 0.75 * a)
    };
    let Ok(brush) = surface.get_or_create_brush(ring_color) else {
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
        color_with_alpha(
            if tokens.solid {
                tokens.text
            } else {
                tokens.text_secondary
            },
            alpha,
        ),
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
        let sh_alpha = if tokens.solid {
            0.0
        } else {
            tokens.effects.shadow_opacity * (if tokens.dark { 0.48 } else { 0.32 }) * a
        };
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

    // 3. Calm whisper hairline border (0.06 alpha) so inset groups read as silky elevation, not wireframes.
    let grp_border = if tokens.effects.high_contrast {
        color_with_alpha(tokens.border, a)
    } else if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.06 * a,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.06 * a,
        }
    };
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(grp_border) {
            let snapped = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rect.left.round() + 0.5,
                    top: rect.top.round() + 0.5,
                    right: (rect.right.round() - 0.5).max(rect.left.round() + 0.5),
                    bottom: (rect.bottom.round() - 0.5).max(rect.top.round() + 0.5),
                },
                radiusX: radius,
                radiusY: radius,
            };
            ctx.DrawRoundedRectangle(&snapped, &bb, 0.85, None);
        }
    }
    draw_glass_sheen(surface, rect, radius, tokens, false, 0.55 * a);
    if tokens.effects.blur_enabled && !tokens.effects.high_contrast {
        draw_specular_rim(surface, rect, radius, tokens, 0.42 * a);
    }
}

/// The glint that follows the pointer along the edge of a hovered control.
pub fn draw_hover_glint(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tokens: &DesignTokens,
    alpha: f32,
) {
    if let Some(pt) = surface.pointer() {
        draw_hover_glint_at(surface, rect, radius, pt, tokens, alpha);
    }
}

/// [`draw_hover_glint`] for content that is drawn away from its place, such as a sliding page:
/// `pt` is the pointer in the coordinates of `rect`.
pub fn draw_hover_glint_at(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    pt: D2D_POINT_2F,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let hidden = tokens.solid
        || tokens.effects.high_contrast
        || tokens.chromatic_edge == ChromaticEdgeMode::Off
        || alpha <= 0.0;
    if hidden {
        return;
    }
    // Under Reduced Motion the light stays where it appeared.
    if crate::global_motion().enabled {
        surface.note_glint();
    }
    draw_cursor_prism_rim(surface, rect, radius, pt, tokens, 0.88 * alpha);
}

/// How far from a lit control the pointer may be to still light its edge.
const GLINT_REACH_DIP: f32 = 6.0;

/// How a glass control answers the pointer, the same in every window: it lights up with
/// [`crate::HoverFade`] and has a glint under the pointer; a press shades it and makes it smaller.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ControlLight {
    /// How lit the control is, from `0.0` to `1.0`.
    pub hover: f32,
    pub pressed: bool,
}

impl ControlLight {
    /// The place of the control: a pressed one is a little smaller.
    pub fn rect(self, rect: D2D_RECT_F, tokens: &DesignTokens) -> D2D_RECT_F {
        if !self.pressed || !tokens.motion.enabled {
            return rect;
        }
        let inset = (1.0 - tokens.motion.press_scale) * 0.5;
        let dx = (rect.right - rect.left) * inset;
        let dy = (rect.bottom - rect.top) * inset;
        D2D_RECT_F {
            left: rect.left + dx,
            top: rect.top + dy,
            right: rect.right - dx,
            bottom: rect.bottom - dy,
        }
    }

    /// The fill between `idle` and `hovered`. A pressed control rests on its idle fill; one that
    /// has no fill of its own keeps the hovered one.
    pub fn fill(self, idle: D2D1_COLOR_F, hovered: D2D1_COLOR_F) -> D2D1_COLOR_F {
        if idle.a <= 0.0 {
            let k = if self.pressed { 1.0 } else { self.hover };
            return color_with_alpha(hovered, k);
        }
        let k = if self.pressed { 0.0 } else { self.hover };
        D2D1_COLOR_F {
            r: idle.r + (hovered.r - idle.r) * k,
            g: idle.g + (hovered.g - idle.g) * k,
            b: idle.b + (hovered.b - idle.b) * k,
            a: idle.a + (hovered.a - idle.a) * k,
        }
    }

    /// Fills the control and returns the place it takes now. Its border goes on top, then
    /// [`Self::draw_glint`].
    #[allow(clippy::too_many_arguments)]
    pub fn draw_fill(
        self,
        surface: &GfxSurface,
        rect: D2D_RECT_F,
        radius: f32,
        idle: D2D1_COLOR_F,
        hovered: D2D1_COLOR_F,
        tokens: &DesignTokens,
        alpha: f32,
    ) -> D2D_RECT_F {
        let rect = self.rect(rect, tokens);
        let radius = radius.min((rect.bottom - rect.top) * 0.5);
        let shape = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        let paint = |color: D2D1_COLOR_F| {
            if color.a <= 0.0 {
                return;
            }
            if let Ok(brush) = surface.get_or_create_brush(color) {
                // SAFETY: called between `BeginDraw` and `EndDraw` of this surface.
                unsafe { surface.d2d_ctx.FillRoundedRectangle(&shape, &brush) };
            }
        };
        if self.pressed && tokens.effects.high_contrast {
            paint(color_with_alpha(tokens.control_pressed, alpha));
        } else {
            paint(color_with_alpha(self.fill(idle, hovered), alpha));
            if self.pressed {
                paint(tokens.press_shade(alpha));
            }
        }
        rect
    }

    /// The light under the pointer; a pressed control has none, and so has one without the pointer.
    pub fn draw_glint(
        self,
        surface: &GfxSurface,
        rect: D2D_RECT_F,
        radius: f32,
        tokens: &DesignTokens,
        alpha: f32,
    ) {
        // A small button answers a little outside its circle, and there it has the light as well.
        let under_pointer = surface.pointer().is_some_and(|p| {
            p.x >= rect.left - GLINT_REACH_DIP
                && p.x <= rect.right + GLINT_REACH_DIP
                && p.y >= rect.top - GLINT_REACH_DIP
                && p.y <= rect.bottom + GLINT_REACH_DIP
        });
        if !self.pressed && under_pointer {
            let radius = radius.min((rect.bottom - rect.top) * 0.5);
            draw_hover_glint(surface, rect, radius, tokens, self.hover * alpha);
        }
    }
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

/// Renders a unified ecosystem neutral Liquid Glass surface using `SurfaceRole` fill and a
/// single crisp outer `draw_specular_rim` (zero gloss sheen band, zero double borders).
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
    let density = ((tokens.effects.glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
    let (sh_mult, sh_dy, fill_c) = match level {
        GlassSurfaceLevel::Chrome => (
            0.0,
            0.0,
            if tokens.effects.high_contrast || !blur_on {
                tokens.surface_glass
            } else {
                color_from_rgba(
                    SurfaceRole::DesktopChrome.base_rgba(tokens.dark, tokens.glass_preset, density),
                    None,
                )
            },
        ),
        GlassSurfaceLevel::Floating => (
            if tokens.dark { 0.72 } else { 0.46 },
            3.0,
            if tokens.effects.high_contrast || !blur_on {
                tokens.popover_bg
            } else {
                tokens.popover_glass()
            },
        ),
        GlassSurfaceLevel::Card => (
            if tokens.dark { 0.48 } else { 0.30 },
            1.8,
            if tokens.effects.high_contrast || !blur_on {
                tokens.inset_group_bg
            } else {
                color_from_rgba(
                    SurfaceRole::DesktopWidget.base_rgba(tokens.dark, tokens.glass_preset, density),
                    None,
                )
            },
        ),
        GlassSurfaceLevel::Control => (
            if tokens.dark { 0.28 } else { 0.18 },
            1.0,
            tokens.pill_glass_bg,
        ),
    };

    let ctx = &surface.d2d_ctx;
    unsafe {
        if sh_mult > 0.0 && !tokens.effects.high_contrast {
            let sh_a = (tokens.effects.shadow_opacity * sh_mult * a).clamp(0.0, 0.42);
            let reach = crate::theme::ShadowReach {
                side: 0.5,
                top: sh_dy * 0.5,
                bottom: sh_dy,
            };
            crate::theme::draw_ambient_shadow(surface, rect, r, reach, sh_a, tokens);
        }
        if let Ok(fb) = surface.get_or_create_brush(color_with_alpha(fill_c, a)) {
            ctx.FillRoundedRectangle(&rr, &fb);
        }
    }
    draw_specular_rim(surface, rect, r, tokens, a);
}

/// Draws a pixel-snapped translucent `1.0 DIP` hairline divider inside an Inset Grouped List.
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
    let line_c = if tokens.effects.high_contrast {
        tokens.hairline_divider
    } else if tokens.dark {
        HAIRLINE_DARK
    } else {
        HAIRLINE_LIGHT
    };
    let y_snap = y.round() + 0.5;
    if let Ok(div_b) = surface.get_or_create_brush(color_with_alpha(line_c, a)) {
        unsafe {
            surface.d2d_ctx.DrawLine(
                D2D_POINT_2F { x: left, y: y_snap },
                D2D_POINT_2F {
                    x: right,
                    y: y_snap,
                },
                &div_b,
                1.0,
                None,
            );
        }
    }
}

/// Window traffic-light configuration (`DESIGN.md` §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrafficLightKind {
    /// Resizable windows (`Settings`, `Quick Look`): all 3 active dots.
    Resizable,
    /// Fixed-utility windows (`About This PC`, `Widget Gallery`, `Widget Inspector`): 1 red + 2 dimmed glass dots.
    FixedUtility,
}

/// Close, minimise and zoom dot colours (`#FF5F57 / #FEBC2E / #28C840`), the only copy of them.
pub fn traffic_light_colors() -> [D2D1_COLOR_F; 3] {
    [
        D2D1_COLOR_F {
            r: 1.0,
            g: 95.0 / 255.0,
            b: 87.0 / 255.0,
            a: 1.0,
        },
        D2D1_COLOR_F {
            r: 254.0 / 255.0,
            g: 188.0 / 255.0,
            b: 46.0 / 255.0,
            a: 1.0,
        },
        D2D1_COLOR_F {
            r: 40.0 / 255.0,
            g: 200.0 / 255.0,
            b: 64.0 / 255.0,
            a: 1.0,
        },
    ]
}

/// Draws macOS-style `12 DIP` window traffic-light dots (`8 DIP` gap, `#FF5F57 / #FEBC2E / #28C840`)
/// with crisp dark hover glyphs (`× − ⤢`) on group hover and a neutral dot when unfocused.
pub fn draw_traffic_lights(
    surface: &GfxSurface,
    origin: D2D_POINT_2F,
    kind: TrafficLightKind,
    window_focused: bool,
    group_hovered: bool,
    dark: bool,
) {
    let r = 6.0_f32;
    let pitch = 20.0_f32; // 12 DIP diameter + 8 DIP gap
                          // White would vanish on light glass, so there an inactive dot is a touch of ink.
    let dimmed = if dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.16,
        }
    } else {
        crate::theme::SPLIT_LIGHT
    };
    let colors = traffic_light_colors();
    let glyph_c = D2D1_COLOR_F {
        r: 0.12,
        g: 0.08,
        b: 0.06,
        a: 0.85,
    };
    let st = surface.round_stroke_style();
    unsafe {
        for (i, &color) in colors.iter().enumerate() {
            let cx = origin.x + r + (i as f32) * pitch;
            let cy = origin.y + r;
            let active = window_focused && (i == 0 || kind == TrafficLightKind::Resizable);
            let fill = if active { color } else { dimmed };
            if let Ok(b) = surface.get_or_create_brush(fill) {
                surface.d2d_ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: r,
                        radiusY: r,
                    },
                    &b,
                );
            }
            if group_hovered && active {
                if let Ok(gb) = surface.get_or_create_brush(glyph_c) {
                    match i {
                        // × Close
                        0 => {
                            let d = 2.6_f32;
                            surface.d2d_ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: cx - d,
                                    y: cy - d,
                                },
                                D2D_POINT_2F {
                                    x: cx + d,
                                    y: cy + d,
                                },
                                &gb,
                                1.25,
                                Some(st),
                            );
                            surface.d2d_ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: cx + d,
                                    y: cy - d,
                                },
                                D2D_POINT_2F {
                                    x: cx - d,
                                    y: cy + d,
                                },
                                &gb,
                                1.25,
                                Some(st),
                            );
                        }
                        // − Minimize
                        1 => {
                            surface.d2d_ctx.DrawLine(
                                D2D_POINT_2F { x: cx - 3.0, y: cy },
                                D2D_POINT_2F { x: cx + 3.0, y: cy },
                                &gb,
                                1.25,
                                Some(st),
                            );
                        }
                        // ⤢ Zoom/Maximize diagonals
                        _ => {
                            let d = 2.5_f32;
                            surface.d2d_ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: cx - d,
                                    y: cy + d,
                                },
                                D2D_POINT_2F {
                                    x: cx + d,
                                    y: cy - d,
                                },
                                &gb,
                                1.15,
                                Some(st),
                            );
                            surface.d2d_ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: cx + 0.4,
                                    y: cy - d,
                                },
                                D2D_POINT_2F {
                                    x: cx + d,
                                    y: cy - d,
                                },
                                &gb,
                                1.15,
                                Some(st),
                            );
                            surface.d2d_ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: cx + d,
                                    y: cy - d,
                                },
                                D2D_POINT_2F {
                                    x: cx + d,
                                    y: cy - 0.4,
                                },
                                &gb,
                                1.15,
                                Some(st),
                            );
                            surface.d2d_ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: cx - 0.4,
                                    y: cy + d,
                                },
                                D2D_POINT_2F {
                                    x: cx - d,
                                    y: cy + d,
                                },
                                &gb,
                                1.15,
                                Some(st),
                            );
                            surface.d2d_ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: cx - d,
                                    y: cy + d,
                                },
                                D2D_POINT_2F {
                                    x: cx - d,
                                    y: cy + 0.4,
                                },
                                &gb,
                                1.15,
                                Some(st),
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Draws a frosted-glass monospace keyboard shortcut badge (`R_KEYCAP = 6 DIP`).
pub fn draw_keycap_badge(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    label: &str,
    tokens: &DesignTokens,
) {
    if label.is_empty() || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: R_KEYCAP,
        radiusY: R_KEYCAP,
    };
    let bg = if tokens.dark {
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
            a: 0.06,
        }
    };
    let bg = tokens.frosted(bg, false, 1.0);
    let bd = if tokens.dark {
        HAIRLINE_DARK
    } else {
        HAIRLINE_LIGHT
    };
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(bg) {
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bb);
        }
        if let Ok(bdb) = surface.get_or_create_brush(bd) {
            surface.d2d_ctx.DrawRoundedRectangle(&rr, &bdb, 1.0, None);
        }
        if let Ok(font) = surface.create_mono_font(
            tokens.typography.badge,
            FontWeight::Medium,
            TextAlign::Center,
            false,
        ) {
            if let Ok(fg) = surface.get_or_create_brush(tokens.text_secondary) {
                let wide: Vec<u16> = label.encode_utf16().collect();
                surface.d2d_ctx.DrawText(
                    &wide,
                    &font,
                    &rect,
                    &fg,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }
}

/// Draws a canonical semantic micro-badge (Blue / Amber / Green / Neutral / Destructive).
pub fn draw_semantic_badge(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    label: &str,
    tone: SemanticBadgeTone,
    tokens: &DesignTokens,
) {
    let status_tone = match tone {
        SemanticBadgeTone::Accent => StatusTone::Accent,
        SemanticBadgeTone::Amber => StatusTone::Warning,
        SemanticBadgeTone::Success => StatusTone::Success,
        SemanticBadgeTone::Neutral => StatusTone::Neutral,
        SemanticBadgeTone::Destructive => StatusTone::Danger,
    };
    draw_mini_badge(surface, rect, label, status_tone, tokens, 1.0, false);
}

/// Standard active segmented-control pills remain calm neutral elevated glass (zero loud accent border/fill).
pub(crate) const SEGMENTED_ACTIVE_ACCENT_TINT: bool = false;

/// Resolves the calm neutral elevated glass fill for `draw_floating_glass_pill`.
#[inline]
pub(crate) fn floating_glass_pill_base_fill(dark: bool, alpha: f32) -> D2D1_COLOR_F {
    let a = alpha.clamp(0.0, 1.0);
    if dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.16 * a,
        }
    } else {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: LIGHT_PILL_ALPHA * a,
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
    if tokens.solid {
        let fill = if accent_tint {
            tokens.accent
        } else {
            tokens.seg_pill_bg
        };
        if let Ok(fb) = surface.get_or_create_brush(color_with_alpha(fill, a)) {
            // SAFETY: called inside the surface's active draw session.
            unsafe {
                ctx.FillRoundedRectangle(&rr, &fb);
            }
        }
        return;
    }
    unsafe {
        // Subtle offset elevation shadow
        let sh_alpha = (if tokens.dark { 0.22 } else { 0.08 }) * a;
        if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
            r: if tokens.dark { 0.0 } else { 12.0 / 255.0 },
            g: if tokens.dark { 0.0 } else { 14.0 / 255.0 },
            b: if tokens.dark { 0.0 } else { 18.0 / 255.0 },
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

        // Calm neutral elevated glass fill (standard segments stay neutral; sidebar uses whisper accent).
        let base_fill = if tokens.effects.high_contrast {
            tokens.control_pressed
        } else {
            floating_glass_pill_base_fill(tokens.dark, a)
        };
        if let Ok(fb) = surface.get_or_create_brush(base_fill) {
            ctx.FillRoundedRectangle(&rr, &fb);
        }

        if accent_tint && !tokens.effects.high_contrast {
            let tint = color_with_alpha(tokens.accent, (if tokens.dark { 0.18 } else { 0.12 }) * a);
            if let Ok(tb) = surface.get_or_create_brush(tint) {
                ctx.FillRoundedRectangle(&rr, &tb);
            }
        }

        let snapped = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.left.round() + 0.5,
                top: rect.top.round() + 0.5,
                right: (rect.right.round() - 0.5).max(rect.left.round() + 0.5),
                bottom: (rect.bottom.round() - 0.5).max(rect.top.round() + 0.5),
            },
            radiusX: radius,
            radiusY: radius,
        };
        if tokens.effects.high_contrast {
            if let Ok(rb) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
                ctx.DrawRoundedRectangle(&snapped, &rb, 1.0, None);
            }
        } else if accent_tint {
            // Whisper accent outline on sidebar active row (never a loud saturated pink line).
            if let Ok(rb) = surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.24 * a)) {
                ctx.DrawRoundedRectangle(&snapped, &rb, 0.8, None);
            }
        } else if tokens.dark {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.18 * a,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.04 * a,
                    },
                },
            ];
            if let Ok(gb) = surface.get_or_create_multi_stop_gradient(
                D2D_POINT_2F {
                    x: snapped.rect.left,
                    y: snapped.rect.top,
                },
                D2D_POINT_2F {
                    x: snapped.rect.left,
                    y: snapped.rect.bottom,
                },
                &stops,
            ) {
                ctx.DrawRoundedRectangle(&snapped, &gb, 0.85, None);
            }
        } else if let Ok(rb) = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.07 * a,
        }) {
            ctx.DrawRoundedRectangle(&snapped, &rb, 0.8, None);
        }
    }
    draw_glass_sheen(surface, rect, radius, tokens, false, a);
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
            // Accent ink on an accent tint misses AA on light glass.
            tokens.text,
        ),
        StatusTone::Success => (
            color_with_alpha(tokens.success, if tokens.dark { 0.18 } else { 0.12 }),
            color_with_alpha(tokens.success, if tokens.dark { 0.36 } else { 0.28 }),
            tokens.success,
        ),
        StatusTone::Warning => (
            color_with_alpha(tokens.warning, if tokens.dark { 0.18 } else { 0.14 }),
            color_with_alpha(tokens.warning, if tokens.dark { 0.36 } else { 0.30 }),
            tokens.warning,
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
    let ink = color_with_alpha(fg_c, a);
    if let Ok(font) = surface.create_font_ex(
        tokens.typography.badge,
        FontWeight::SemiBold,
        TextAlign::Center,
        rtl,
    ) {
        draw_symbol_text(surface, label, &font, rect, 10.0, ink, true, rtl);
    }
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

/// Places a title and its description as one block centered in `rect`.
pub fn text_pair_rects(rect: D2D_RECT_F, tokens: &DesignTokens) -> (D2D_RECT_F, D2D_RECT_F) {
    const LINE: f32 = 1.42;
    let title_h = tokens.typography.body * LINE;
    let desc_h = tokens.typography.secondary * LINE;
    let top = (rect.top + rect.bottom - title_h - desc_h) * 0.5;
    (
        D2D_RECT_F {
            top,
            bottom: top + title_h,
            ..rect
        },
        D2D_RECT_F {
            top: top + title_h,
            bottom: top + title_h + desc_h,
            ..rect
        },
    )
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
            let (title_r, desc_r) = text_pair_rects(text_rect, tokens);
            draw_single_line(
                surface,
                title,
                tokens.typography.body,
                FontWeight::Medium,
                TextAlign::Leading,
                rtl,
                title_r,
                title_col,
            );
            draw_single_line(
                surface,
                desc,
                tokens.typography.secondary,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
                desc_r,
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

/// The one mark for state and position: page dots, and under Dock icons and in window previews.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StateMark {
    pub half_w: f32,
    pub half_h: f32,
    pub alpha: f32,
    /// Share of the accent color, `0..=1`.
    pub accent: f32,
    /// Has the soft opposite-tone edge: the Dock lies over any wallpaper.
    pub keyline: bool,
}

/// Half width and half height of a dot on its way to the capsule, `t` from 0 to 1.
fn page_mark_size(t: f32) -> (f32, f32) {
    use glass_core::design as d;
    (
        d::PAGE_MARK_R + (d::PAGE_MARK_ACTIVE_HALF_W - d::PAGE_MARK_R) * t,
        d::PAGE_MARK_R + (d::PAGE_MARK_ACTIVE_HALF_H - d::PAGE_MARK_R) * t,
    )
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl StateMark {
    /// Dock mark at a (possibly in-between) level: 0 nothing, 1 minimized, 2 open, 3 in front.
    /// From open to in front it stretches exactly as a page dot does.
    pub fn at_level(level: f32) -> Self {
        use glass_core::design as d;
        let appear = level.clamp(0.0, 1.0);
        let open = (level - 1.0).clamp(0.0, 1.0);
        let front = smoothstep(level - 2.0);
        let (half_w, half_h) = page_mark_size(front);
        let dot = d::PAGE_MARK_R * d::STATE_MARK_SCALE;
        // How much smaller than an open dot the mark still is.
        let missing = dot - (d::STATE_MARK_MIN_R * appear + (dot - d::STATE_MARK_MIN_R) * open);
        Self {
            half_w: half_w * d::STATE_MARK_SCALE - missing,
            half_h: half_h * d::STATE_MARK_SCALE - missing,
            alpha: d::STATE_MARK_MIN_ALPHA * appear
                + (d::STATE_MARK_ALPHA - d::STATE_MARK_MIN_ALPHA) * open,
            accent: front,
            keyline: true,
        }
    }

    /// Dot of a page: `shown` is 1 for the page on screen, in between while pages slide.
    pub fn page(shown: f32, hovered: bool) -> Self {
        use glass_core::design as d;
        let t = smoothstep(shown);
        let (half_w, half_h) = page_mark_size(t);
        let rest = if hovered {
            d::PAGE_MARK_HOVER_ALPHA
        } else {
            d::PAGE_MARK_ALPHA
        };
        Self {
            half_w,
            half_h,
            alpha: rest + (d::PAGE_MARK_ACTIVE_ALPHA - rest) * t,
            accent: 0.0,
            keyline: false,
        }
    }

    /// The same mark along a vertical row of pages.
    pub fn vertical(self) -> Self {
        Self {
            half_w: self.half_h,
            half_h: self.half_w,
            ..self
        }
    }

    pub fn scaled(self, scale: f32) -> Self {
        Self {
            half_w: self.half_w * scale,
            half_h: self.half_h * scale,
            ..self
        }
    }
}

/// Draws `mark` centred on `(x, y)`. The caller's frame must be open.
pub fn draw_state_mark(
    surface: &GfxSurface,
    x: f32,
    y: f32,
    mark: StateMark,
    tokens: &DesignTokens,
    alpha: f32,
) -> windows::core::Result<()> {
    use glass_core::design::{STATE_MARK_KEYLINE, STATE_MARK_KEYLINE_ALPHA};
    let fill = |spread: f32, color, alpha: f32| -> windows::core::Result<()> {
        let (half_w, half_h) = (mark.half_w + spread, mark.half_h + spread);
        let radius = half_w.min(half_h);
        let brush = surface.get_or_create_brush(color_with_alpha(color, alpha))?;
        // SAFETY: the caller's frame is open on the surface's device context.
        unsafe {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x - half_w,
                        top: y - half_h,
                        right: x + half_w,
                        bottom: y + half_h,
                    },
                    radiusX: radius,
                    radiusY: radius,
                },
                &brush,
            );
        }
        Ok(())
    };
    let ink = if tokens.effects.high_contrast {
        alpha
    } else {
        mark.alpha * alpha
    };
    if mark.keyline {
        fill(
            STATE_MARK_KEYLINE,
            contrasting_text_on(tokens.text),
            STATE_MARK_KEYLINE_ALPHA * ink,
        )?;
    }
    if mark.accent < 1.0 {
        fill(0.0, tokens.text, ink)?;
    }
    if mark.accent > 0.0 {
        fill(0.0, tokens.accent, mark.accent * alpha)?;
    }
    Ok(())
}

/// Vertical page dots, as on a Smart Stack: `shown` of `count` pages, centred on `(x, y)`.
/// They move closer together when `max_len` is short.
#[allow(clippy::too_many_arguments)]
pub fn draw_page_dots(
    surface: &GfxSurface,
    x: f32,
    y: f32,
    shown: usize,
    count: usize,
    max_len: f32,
    tokens: &DesignTokens,
    alpha: f32,
) -> windows::core::Result<()> {
    if count < 2 {
        return Ok(());
    }
    let gaps = (count - 1) as f32;
    let spacing = glass_core::design::PAGE_MARK_STEP.min(max_len / gaps);
    let top = y - gaps * spacing * 0.5;
    for i in 0..count {
        let mark = StateMark::page(if i == shown { 1.0 } else { 0.0 }, false).vertical();
        draw_state_mark(surface, x, top + i as f32 * spacing, mark, tokens, alpha)?;
    }
    Ok(())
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
    let knob_c = toggle_knob_color(a);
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
        draw_glass_sheen(surface, pill, r, tokens, true, a * (0.35 + 0.65 * p));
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
    let _ = draw_vec_chevron_vertical(
        surface,
        chev_x,
        chev_y,
        9.0,
        color_with_alpha(tokens.text_secondary, a),
        open,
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

/// Inner padding of the segmented control track.
const SEGMENT_PAD: f32 = 3.0;

/// Left edges of equal segments, and the right edge of the last one.
fn equal_segment_edges(rect: D2D_RECT_F, n: usize) -> Vec<f32> {
    let total_w = (rect.right - rect.left).max(n as f32 * 24.0);
    let seg_w = (total_w - SEGMENT_PAD * 2.0).max(1.0) / n.max(1) as f32;
    (0..=n)
        .map(|i| rect.left + SEGMENT_PAD + i as f32 * seg_w)
        .collect()
}

/// Widths of segments that need `needs`: equal while every label fits, otherwise by the text.
fn fit_segments(needs: &[f32], inner_w: f32) -> Vec<f32> {
    let n = needs.len().max(1) as f32;
    let equal = inner_w / n;
    if needs.iter().all(|w| *w <= equal) {
        return vec![equal; needs.len()];
    }
    let sum = needs.iter().sum::<f32>().max(1.0);
    if sum <= inner_w {
        needs.iter().map(|w| w + (inner_w - sum) / n).collect()
    } else {
        needs.iter().map(|w| inner_w * w / sum).collect()
    }
}

/// Edges from left to right for `draw_segmented_control_edges`, with room for the longer labels.
pub fn fitted_segment_edges(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    labels: &[&str],
    tokens: &DesignTokens,
    rtl: bool,
) -> Vec<f32> {
    let Ok(font) = surface.create_font_ex(
        tokens.typography.secondary,
        FontWeight::SemiBold,
        TextAlign::Center,
        rtl,
    ) else {
        return equal_segment_edges(rect, labels.len());
    };
    let mut needs: Vec<f32> = labels
        .iter()
        .map(|label| surface.measure_text_width(label, &font) + 12.0)
        .collect();
    if rtl {
        needs.reverse();
    }
    let mut x = rect.left + SEGMENT_PAD;
    let mut edges = vec![x];
    for w in fit_segments(
        &needs,
        (rect.right - rect.left - SEGMENT_PAD * 2.0).max(1.0),
    ) {
        x += w;
        edges.push(x);
    }
    edges
}

/// `draw_segmented_control_edges` with equal segments.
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
    draw_segmented_control_edges(
        surface,
        rect,
        &equal_segment_edges(rect, labels.len()),
        labels,
        selected_idx,
        pill_pos,
        hovered_idx,
        disabled,
        tokens,
        alpha,
        rtl,
    )
}

/// Draws a macOS-style segmented control with a recessed inner track (`3.0` DIP inset)
/// and a spring-animated floating translucent glass pill at `pill_pos` (`0.0..(n-1) as f32`).
/// `edges` are the borders of the segments from left to right (`labels.len() + 1` values).
#[allow(clippy::too_many_arguments)]
pub fn draw_segmented_control_edges(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    edges: &[f32],
    labels: &[&str],
    selected_idx: usize,
    pill_pos: Option<f32>,
    hovered_idx: Option<usize>,
    disabled: bool,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) -> Vec<D2D_RECT_F> {
    if labels.is_empty() || edges.len() != labels.len() + 1 {
        return Vec::new();
    }
    let a = alpha.clamp(0.0, 1.0) * if disabled { 0.55 } else { 1.0 };
    let n = labels.len();
    let pad = SEGMENT_PAD;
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
            for (sep, &sx) in edges.iter().enumerate().take(n).skip(1) {
                let near_pill = active_vis
                    .map(|av| (sep as f32 - (av + 0.5)).abs() < 0.78)
                    .unwrap_or(false);
                if !near_pill {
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
            left: edges[vis_h],
            top: rect.top + pad,
            right: edges[vis_h + 1],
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
        draw_hover_glint(surface, hr, pill_r, tokens, a);
    }

    // Floating spring-animated glass pill
    if let Some(raw_pos) = pill_pos {
        let clamped = raw_pos.clamp(0.0, (n - 1) as f32);
        let visual_pos = if rtl {
            (n - 1) as f32 - clamped
        } else {
            clamped
        };
        // Between two segments the pill takes a position and width between theirs.
        let from = (visual_pos.floor() as usize).min(n - 1);
        let to = (from + 1).min(n - 1);
        let t = visual_pos - from as f32;
        let pill_rect = D2D_RECT_F {
            left: edges[from] + (edges[to] - edges[from]) * t,
            top: rect.top + pad,
            right: edges[from + 1] + (edges[to + 1] - edges[from + 1]) * t,
            bottom: rect.bottom - pad,
        };
        draw_floating_glass_pill(
            surface,
            pill_rect,
            pill_r,
            tokens,
            SEGMENTED_ACTIVE_ACCENT_TINT,
            a,
        );
    }

    let mut out = Vec::with_capacity(n);
    for (idx, &label) in labels.iter().enumerate() {
        let visual_idx = if rtl { n - 1 - idx } else { idx };
        let seg_r = D2D_RECT_F {
            left: edges[visual_idx],
            top: rect.top + pad,
            right: edges[visual_idx + 1],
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

/// The plate under a tile, chip or hovered item: the Power menu tile, shared so that Start and
/// Launchpad match it. `hover` runs from 0 (resting) to 1.
pub fn draw_tile_plate(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tokens: &DesignTokens,
    hover: f32,
    fade: f32,
) {
    let h = hover.clamp(0.0, 1.0);
    let fade = fade.clamp(0.0, 1.0);
    let (rgb, alpha) = if tokens.dark {
        (1.0, 0.08 + 0.07 * h)
    } else if tokens.solid || tokens.effects.high_contrast {
        (0.05, 0.055 + 0.05 * h)
    } else {
        // Light glass takes frosted white, never an ink wash.
        let (rest, lit) = (
            glass_core::FROST_LIGHT_ALPHA,
            glass_core::FROST_LIGHT_HOVER_ALPHA,
        );
        (1.0, rest + (lit - rest) * h)
    };
    let color = D2D1_COLOR_F {
        r: rgb,
        g: rgb,
        b: rgb,
        a: alpha * fade,
    };
    if let Ok(brush) = surface.get_or_create_brush(color) {
        let rounded = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: thread-confined device context; the shape is a valid stack value.
        unsafe {
            surface.d2d_ctx.FillRoundedRectangle(&rounded, &brush);
        }
    }
    crate::theme::draw_frost_edge(surface, rect, radius, tokens, fade);
}

/// Draws a search input with magnifying glass icon, query/placeholder, optional caret, and optional clear button (`SearchField`).
/// Returns the clear (`×`) button rect when `show_clear` is true and query is non-empty.
pub fn search_field_text_rect(rect: D2D_RECT_F, rtl: bool, has_clear: bool) -> D2D_RECT_F {
    if rtl {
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
    }
}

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
    draw_search_field_editing(
        surface,
        rect,
        query,
        query.chars().count(),
        placeholder,
        focused,
        show_clear,
        state,
        tokens,
        alpha,
        rtl,
    )
}

pub fn draw_search_field_editing(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    query: &str,
    caret_char: usize,
    placeholder: &str,
    focused: bool,
    show_clear: bool,
    state: ControlState,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) -> Option<D2D_RECT_F> {
    let a = alpha.clamp(0.0, 1.0);
    let lit = state.hovered || focused;
    let bg = tokens.frosted(if lit { tokens.card_hover } else { tokens.card }, lit, 1.0);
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
    draw_glass_sheen(surface, rect, tokens.radii.control, tokens, false, 0.7 * a);
    if state.hovered && !focused {
        draw_hover_glint(surface, rect, tokens.radii.control, tokens, a);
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

    let text_rect = search_field_text_rect(rect, rtl, has_clear);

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
    }
    if focused {
        if let Ok(font) = surface.create_font_ex(
            tokens.typography.body,
            FontWeight::Regular,
            TextAlign::Leading,
            rtl,
        ) {
            let prefix: String = query
                .chars()
                .take(caret_char.min(query.chars().count()))
                .collect();
            let w = surface.measure_text_width(&prefix, &font);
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

    if let Some(cr) = clear_rect {
        let _ = draw_vec_close_x(
            surface,
            (cr.left + cr.right) * 0.5,
            (cr.top + cr.bottom) * 0.5,
            12.0,
            color_with_alpha(tokens.text_secondary, a),
        );
    }

    if state.focused && !state.disabled {
        draw_focus_ring(surface, rect, tokens.radii.control, tokens, a);
    }
    clear_rect
}

/// Height of the title row shared by every dialog.
pub const DIALOG_HEADER_H: f32 = 48.0;
/// Side and bottom padding shared by every dialog.
pub const DIALOG_PAD: f32 = 20.0;

/// Corner radius of a dialog window; its blur backdrop must use the same one.
pub fn dialog_radius(tokens: &DesignTokens) -> f32 {
    tokens.radii.window.clamp(6.0, glass_core::R_WINDOW + 8.0)
}

/// The surface every dialog sits on (the one of the About window): one quiet pane and its rim.
pub fn draw_dialog_frame(surface: &GfxSurface, w: f32, h: f32, tokens: &DesignTokens, alpha: f32) {
    let density = ((tokens.effects.glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
    let rgba =
        glass_core::SurfaceRole::ReadingPane.base_rgba(tokens.dark, tokens.glass_preset, density);
    let a = alpha.clamp(0.0, 1.0);
    let rect = D2D_RECT_F {
        left: 0.5,
        top: 0.5,
        right: w - 0.5,
        bottom: h - 0.5,
    };
    let radius = dialog_radius(tokens);
    // Opaque tokens (no blur behind the window) and High Contrast take the plain window colour.
    let mut fill = if tokens.solid || tokens.effects.high_contrast {
        tokens.bg
    } else {
        crate::color_from_rgba(rgba, Some(rgba[3]))
    };
    fill.a *= a;
    let rounded = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    if let Ok(b) = surface.get_or_create_brush(fill) {
        // SAFETY: drawing inside the caller's frame on the UI thread.
        unsafe { surface.d2d_ctx.FillRoundedRectangle(&rounded, &b) };
    }
    if tokens.solid {
        let mut edge = tokens.hairline_divider;
        edge.a *= a;
        if let Ok(b) = surface.get_or_create_brush(edge) {
            // SAFETY: as above.
            unsafe {
                surface
                    .d2d_ctx
                    .DrawRoundedRectangle(&rounded, &b, 1.0, None)
            };
        }
    } else {
        crate::draw_specular_rim(surface, rect, radius, tokens, 0.92 * a);
    }
}

/// Width of a text button in a sheet's navigation bar; wide enough for every language.
pub const DIALOG_NAV_W: f32 = 96.0;

/// Hit rects of the leading (cancel) and trailing (confirm) text buttons, mirrored in RTL.
pub fn dialog_nav_rects(w: f32, rtl: bool) -> (D2D_RECT_F, D2D_RECT_F) {
    let at = |left: f32| D2D_RECT_F {
        left,
        top: 10.0,
        right: left + DIALOG_NAV_W,
        bottom: DIALOG_HEADER_H - 10.0,
    };
    let (start, end) = (at(8.0), at(w - 8.0 - DIALOG_NAV_W));
    if rtl {
        (end, start)
    } else {
        (start, end)
    }
}

/// An iOS sheet's navigation bar: `Cancel — Title — Done`. A sheet that edits something is left
/// through these two words; it has no close dot and no footer buttons.
#[allow(clippy::too_many_arguments)]
pub fn draw_dialog_nav(
    surface: &GfxSurface,
    w: f32,
    title: &str,
    leading: Option<(&str, bool)>,
    trailing: Option<(&str, bool)>,
    rtl: bool,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    let tint = |mut c: D2D1_COLOR_F, k: f32| {
        c.a *= a * k;
        c
    };
    let (lead_r, trail_r) = dialog_nav_rects(w, rtl);
    let button = |item: Option<(&str, bool)>, r: D2D_RECT_F, weight: FontWeight| {
        let Some((label, hot)) = item else {
            return;
        };
        if let (Ok(font), Ok(brush)) = (
            surface.create_font_ex(glass_core::T_BODY, weight, TextAlign::Center, rtl),
            surface.get_or_create_brush(tint(tokens.accent, if hot { 0.7 } else { 1.0 })),
        ) {
            surface.draw_text_single_line_centered_ellipsis(label, &font, r, &brush);
        }
    };
    button(leading, lead_r, FontWeight::Regular);
    button(trailing, trail_r, FontWeight::SemiBold);
    if let (Ok(font), Ok(brush)) = (
        surface.create_font_ex(
            glass_core::T_TITLE,
            FontWeight::SemiBold,
            TextAlign::Center,
            rtl,
        ),
        surface.get_or_create_brush(tint(tokens.text, 1.0)),
    ) {
        let side = DIALOG_NAV_W + 12.0;
        surface.draw_text_single_line_centered_ellipsis(
            title,
            &font,
            D2D_RECT_F {
                left: side,
                top: 0.0,
                right: (w - side).max(side + 1.0),
                bottom: DIALOG_HEADER_H,
            },
            &brush,
        );
    }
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
                if tokens.solid {
                    tokens.surface_idle
                } else {
                    tokens.control_pressed
                }
            } else if tokens.solid {
                if state.hovered {
                    tokens.control_pressed
                } else {
                    tokens.pill_glass_bg
                }
            } else if state.hovered {
                tokens.card_hover
            } else {
                tokens.surface_idle
            };
            let base = if state.disabled || state.pressed {
                base
            } else {
                tokens.frosted(base, state.hovered, 1.0)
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
        // Light on the glass; a pressed button sinks and loses it.
        if !state.disabled && !state.pressed && !matches!(variant, ButtonVariant::Ghost) {
            let on_accent = !matches!(variant, ButtonVariant::Secondary);
            draw_glass_sheen(surface, draw_r, tokens.radii.control, tokens, on_accent, a);
        }
        if let Some(bd_c) = border_opt {
            if matches!(variant, ButtonVariant::Secondary) && !state.disabled {
                draw_frost_edge(surface, draw_r, tokens.radii.control, tokens, a);
                draw_specular_rim(surface, draw_r, tokens.radii.control, tokens, a * 0.72);
            } else if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(bd_c, a)) {
                surface.d2d_ctx.DrawRoundedRectangle(&rr, &bd, 0.9, None);
            }
        } else if matches!(variant, ButtonVariant::Primary) && !state.disabled {
            draw_specular_rim(surface, draw_r, tokens.radii.control, tokens, a * 0.70);
        }
    }
    if state.hovered && !state.pressed && !state.disabled {
        draw_hover_glint(surface, draw_r, tokens.radii.control, tokens, a);
    }

    let ink = color_with_alpha(fg, a);
    if let Ok(font) = surface.create_font_ex(
        tokens.typography.body,
        FontWeight::SemiBold,
        TextAlign::Center,
        rtl,
    ) {
        draw_symbol_text(surface, label, &font, draw_r, 14.0, ink, true, rtl);
    }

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

/// Room at each side of the text of a tooltip.
const TOOLTIP_PAD_X: f32 = 11.0;
const TOOLTIP_MAX_W: f32 = 360.0;

/// Width of a tooltip that hugs its text. Never narrower than it is high.
pub fn tooltip_width(text_w: f32, height: f32) -> f32 {
    (text_w.ceil() + TOOLTIP_PAD_X * 2.0).clamp(height, TOOLTIP_MAX_W)
}

/// Where the text of a tooltip goes, centred. A DIP wider than the text, so rounding never cuts it.
pub fn tooltip_text_rect(tip: D2D_RECT_F) -> D2D_RECT_F {
    D2D_RECT_F {
        left: tip.left + TOOLTIP_PAD_X - 1.0,
        right: tip.right - TOOLTIP_PAD_X + 1.0,
        ..tip
    }
}

/// Draws a Sheet 02 neutral Liquid Glass capsule tooltip (`R_CAPSULE`, single outer specular rim,
/// no pointer arrow), above or below the point it names.
pub fn draw_tooltip_bubble(
    surface: &GfxSurface,
    center_x: f32,
    tip_y: f32,
    text: &str,
    above: bool,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.005 || text.is_empty() {
        return;
    }
    let font_size = tokens.typography.secondary.clamp(11.0, 14.5);
    let Ok(font) = surface.create_font_ex(font_size, FontWeight::Medium, TextAlign::Center, rtl)
    else {
        return;
    };
    let label_h = (font_size * 2.15).clamp(26.0, 32.0);
    let label_w = tooltip_width(surface.measure_text_width(text, &font), label_h);
    let Ok(text_b) = surface.get_or_create_brush(tokens.text) else {
        return;
    };
    let Some(tip_rect) = draw_bubble_chrome(surface, center_x, tip_y, label_w, above, tokens, a)
    else {
        return;
    };
    let _txt_op = GfxSurface::with_brush_opacity(&text_b, a);
    surface.draw_text_single_line_centered_ellipsis(
        text,
        &font,
        tooltip_text_rect(tip_rect),
        &text_b,
    );
}

/// A tooltip bubble that reads a level: speaker, bar and number. `None` is an app with no sound.
pub fn draw_level_bubble(
    surface: &GfxSurface,
    center_x: f32,
    tip_y: f32,
    level: Option<f32>,
    fill: f32,
    tokens: &DesignTokens,
    alpha: f32,
) {
    const PAD: f32 = 12.0;
    const ICON: f32 = 14.0;
    const BAR_W: f32 = 76.0;
    const BAR_H: f32 = 4.0;
    const SPACE: f32 = 8.0;
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.005 {
        return;
    }
    let font_size = tokens.typography.secondary.clamp(11.0, 14.5);
    let Ok(font) = surface.create_font_ex(font_size, FontWeight::Medium, TextAlign::Center, false)
    else {
        return;
    };
    // The number keeps the width of "100%", so the bubble does not move while the wheel turns.
    let value_w = surface.measure_text_width("100%", &font).ceil() + 2.0;
    let width = PAD * 2.0 + ICON + SPACE + BAR_W + SPACE + value_w;
    let Some(rect) = draw_bubble_chrome(surface, center_x, tip_y, width, true, tokens, a) else {
        return;
    };
    let cy = (rect.top + rect.bottom) * 0.5;
    let ink = color_with_alpha(tokens.text, a);
    let silent = level.is_none_or(|v| v <= 0.001);
    if let Err(e) =
        crate::draw_vec_speaker(surface, rect.left + PAD + ICON * 0.5, cy, ICON, ink, silent)
    {
        log_msg(LogLevel::Debug, "gfx", &format!("level bubble icon: {e}"));
    }
    let bar_left = rect.left + PAD + ICON + SPACE;
    draw_progress_indicator(
        surface,
        D2D_RECT_F {
            left: bar_left,
            top: cy - BAR_H * 0.5,
            right: bar_left + BAR_W,
            bottom: cy + BAR_H * 0.5,
        },
        Some(if level.is_some() { fill } else { 0.0 }),
        0.0,
        tokens,
        a,
    );
    let value = level.map_or_else(|| "—".into(), |v| format!("{}%", (v * 100.0).round()));
    let Ok(text_b) = surface.get_or_create_brush(tokens.text) else {
        return;
    };
    let _txt_op = GfxSurface::with_brush_opacity(&text_b, a);
    surface.draw_text_single_line_centered_ellipsis(
        &value,
        &font,
        D2D_RECT_F {
            left: bar_left + BAR_W + SPACE,
            right: rect.right - PAD,
            ..rect
        },
        &text_b,
    );
}

/// Shadow, fill and rim of a tooltip bubble `width` wide; returns where its content goes.
fn draw_bubble_chrome(
    surface: &GfxSurface,
    center_x: f32,
    tip_y: f32,
    label_w: f32,
    above: bool,
    tokens: &DesignTokens,
    a: f32,
) -> Option<D2D_RECT_F> {
    let font_size = tokens.typography.secondary.clamp(11.0, 14.5);
    let label_h = (font_size * 2.15).clamp(26.0, 32.0);
    let gap = 5.5_f32;

    let canvas_w = (surface.width_px() as f32 * 96.0 / surface.dpi().max(96.0)).max(label_w + 8.0);
    let (box_top, box_bottom) = if above {
        let bb = tip_y - gap;
        ((bb - label_h).max(2.0), bb)
    } else {
        let bt = tip_y + gap;
        (bt, bt + label_h)
    };
    let box_left = (center_x - label_w * 0.5).clamp(4.0, (canvas_w - label_w - 4.0).max(4.0));
    let box_right = box_left + label_w;
    let tip_rect = D2D_RECT_F {
        left: box_left,
        top: box_top,
        right: box_right,
        bottom: box_bottom,
    };
    let radius = (label_h * 0.5).min(R_CAPSULE);
    let base_fill = if tokens.effects.high_contrast || !tokens.effects.blur_enabled {
        tokens.popover_bg
    } else {
        // Sheet 02 neutral `#1A1A1C` / `#F5F6F8` FloatingPopover boosted for crisp tooltip legibility.
        let mut c = tokens.popover_glass();
        c.a = c.a.max(if tokens.dark { 0.78 } else { 0.86 });
        c
    };

    let Ok(bg_b) = surface.get_or_create_brush(base_fill) else {
        return None;
    };
    let sh_alpha = if tokens.dark { 0.36 } else { 0.14 } * a;

    unsafe {
        if !tokens.effects.high_contrast {
            if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }) {
                let _sh_op = GfxSurface::with_brush_opacity(&sh_b, sh_alpha);
                surface.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: tip_rect.left,
                            top: tip_rect.top + 3.0,
                            right: tip_rect.right,
                            bottom: tip_rect.bottom + 3.0,
                        },
                        radiusX: radius,
                        radiusY: radius,
                    },
                    &sh_b,
                );
            }
        }
        {
            let _bg_op = GfxSurface::with_brush_opacity(&bg_b, a);
            let rr = D2D1_ROUNDED_RECT {
                rect: tip_rect,
                radiusX: radius,
                radiusY: radius,
            };
            surface.d2d_ctx.FillRoundedRectangle(&rr, &bg_b);
        }

        // Single crisp outer specular rim (no double border, no gloss streak).
        draw_specular_rim(surface, tip_rect, radius, tokens, 0.85 * a);
    }
    Some(tip_rect)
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
    review_state: ControlState,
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
        review_state,
        discard_state,
        apply_state,
        if show_actions { 1.0 } else { 0.0 },
        tokens,
        alpha,
        rtl,
    )
}

/// Places the buttons of the Settings footer by the measured width of their labels, so a long
/// translation is not cut. They read towards the end of the bar: review, discard, apply.
pub fn measure_apply_bar_rects(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    labels: ApplyBarLabels<'_>,
    tokens: &DesignTokens,
    rtl: bool,
) -> ApplyBarRects {
    let pad = tokens.space.md;
    let gap = tokens.space.sm;
    let btn_h = (rect.bottom - rect.top - 14.0).clamp(28.0, tokens.metrics.button_height + 2.0);
    let btn_y = (rect.top + rect.bottom - btn_h) * 0.5;
    let font = surface.create_font_ex(
        tokens.typography.body,
        FontWeight::SemiBold,
        TextAlign::Center,
        rtl,
    );
    let width = |label: &str, extra: f32, min: f32, max: f32| match &font {
        _ if label.is_empty() => 0.0,
        Ok(f) => (surface.measure_text_width(label, f) + extra)
            .ceil()
            .clamp(min, max),
        Err(_) => min,
    };
    let raw = [
        width(labels.apply, 32.0, 112.0, 260.0),
        width(labels.discard, 28.0, 88.0, 210.0),
        width(labels.review, 28.0, 76.0, 210.0),
    ];
    // Room for the status beside them.
    let room = (rect.right - rect.left - pad * 3.0 - gap * 2.0 - 130.0).max(180.0);
    let scale = (room / raw.iter().sum::<f32>().max(1.0)).min(1.0);
    let mut used = pad;
    let [apply, discard, review] = raw.map(|w| {
        let w = w * scale;
        let (left, right) = if rtl {
            (rect.left + used, rect.left + used + w)
        } else {
            (rect.right - used - w, rect.right - used)
        };
        if w > 0.0 {
            used += w + gap;
        }
        D2D_RECT_F {
            left,
            top: btn_y,
            right,
            bottom: btn_y + btn_h,
        }
    });
    ApplyBarRects {
        review,
        discard,
        apply,
    }
}

/// Draws the sticky frosted glass Apply / Discard footer bar with smooth spring-driven
/// reveal (`action_progress` in `0.0..=1.0`, rendered via a zero-allocation `OpacityLayerGuard`).
#[allow(clippy::too_many_arguments)]
pub fn draw_apply_changes_bar_animated(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    state: ApplyBarState,
    labels: ApplyBarLabels<'_>,
    review_state: ControlState,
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
    }
    // One step clearer than the dark pane, one step brighter than the light one.
    let glass = tokens.window_glass(if tokens.dark {
        SurfaceRole::WindowSidebar
    } else {
        SurfaceRole::ModalSheet
    });
    fill_glass_cutout(surface, &rr, color_with_alpha(glass, a));
    draw_glass_sheen(surface, rect, tokens.radii.card, tokens, false, a);
    draw_specular_rim(surface, rect, tokens.radii.card, tokens, a);

    let pad = tokens.space.md;
    let bar_rects = measure_apply_bar_rects(surface, rect, labels, tokens, rtl);
    let review_r = bar_rects.review;
    let discard_r = bar_rects.discard;
    let apply_r = bar_rects.apply;
    let status_r = if rtl {
        D2D_RECT_F {
            left: if act_t > 0.02 {
                (review_r.right + pad).min(rect.right - pad)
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
                (review_r.left - pad).max(rect.left + pad)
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
    draw_bar_status(
        surface,
        labels.status,
        if matches!(state, ApplyBarState::Dirty { .. } | ApplyBarState::Failed) {
            FontWeight::SemiBold
        } else {
            FontWeight::Medium
        },
        text_sr,
        tokens,
        a,
        rtl,
    );

    if act_t > 0.02 {
        let slide_y = (1.0 - act_t) * 4.5;
        let anim_review_r = D2D_RECT_F {
            top: review_r.top + slide_y,
            bottom: review_r.bottom + slide_y,
            ..review_r
        };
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
        let eff_review = if can_act {
            review_state
        } else {
            ControlState::disabled()
        };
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
        if !labels.review.is_empty() {
            draw_button(
                surface,
                anim_review_r,
                labels.review,
                ButtonVariant::Secondary,
                eff_review,
                tokens,
                a,
                rtl,
            );
        }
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

    bar_rects
}

/// The status beside the buttons. What does not fit one line, such as an error, takes two.
fn draw_bar_status(
    surface: &GfxSurface,
    status: &str,
    weight: FontWeight,
    rect: D2D_RECT_F,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let size = tokens.typography.secondary;
    let color = color_with_alpha(tokens.text, alpha);
    if let (Ok(font), Ok(ink)) = (
        surface.create_font_ex(size, weight, TextAlign::Leading, rtl),
        surface.get_or_create_brush(color),
    ) {
        if surface.measure_text_width(status, &font) > rect.right - rect.left {
            let cy = (rect.top + rect.bottom) * 0.5;
            let half = (size * 1.4).min((rect.bottom - rect.top) * 0.5);
            let two = D2D_RECT_F {
                top: cy - half,
                bottom: cy + half,
                ..rect
            };
            surface.draw_text_wrapped_ellipsis(status, &font, two, &ink);
            return;
        }
    }
    draw_single_line(
        surface,
        status,
        size,
        weight,
        TextAlign::Leading,
        rtl,
        rect,
        color,
    );
}

/// Canonical default violet-cyan visualizer fallback (`#A855F7 -> #38BDF8`, `sheets_fixed/06.html`).
pub const VIZ_FALLBACK_START: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 168.0 / 255.0,
    g: 85.0 / 255.0,
    b: 247.0 / 255.0,
    a: 1.0,
};
pub const VIZ_FALLBACK_END: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 56.0 / 255.0,
    g: 189.0 / 255.0,
    b: 248.0 / 255.0,
    a: 1.0,
};

/// Resolves `(start_color, end_color)` for dual-scale visualizers and beat rims from `config.media`.
/// Falls back to `#A855F7 -> #38BDF8` when `AlbumArt` or `CustomDuo` colors are absent.
pub fn resolve_visualizer_duo_colors(
    palette: VisualizerPalette,
    art_primary: Option<D2D1_COLOR_F>,
    art_secondary: Option<D2D1_COLOR_F>,
    accent: D2D1_COLOR_F,
    custom_duo: Option<[[u8; 3]; 2]>,
) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    match palette {
        VisualizerPalette::AlbumArt => match (art_primary, art_secondary) {
            (Some(p), Some(s)) => (color_with_alpha(p, 1.0), color_with_alpha(s, 1.0)),
            (Some(p), None) => {
                let end = D2D1_COLOR_F {
                    r: (p.r * 0.48 + VIZ_FALLBACK_END.r * 0.52).clamp(0.0, 1.0),
                    g: (p.g * 0.48 + VIZ_FALLBACK_END.g * 0.52).clamp(0.0, 1.0),
                    b: (p.b * 0.48 + VIZ_FALL_END_B).clamp(0.0, 1.0),
                    a: 1.0,
                };
                (color_with_alpha(p, 1.0), end)
            }
            (None, _) => (VIZ_FALLBACK_START, VIZ_FALLBACK_END),
        },
        VisualizerPalette::Accent => {
            let start = color_with_alpha(accent, 1.0);
            let end = D2D1_COLOR_F {
                r: (accent.r * 0.65 + 0.35).clamp(0.0, 1.0),
                g: (accent.g * 0.72 + 0.28).clamp(0.0, 1.0),
                b: (accent.b * 0.80 + 0.20).clamp(0.0, 1.0),
                a: 1.0,
            };
            (start, end)
        }
        VisualizerPalette::CustomDuo => match custom_duo {
            Some([c0, c1]) => (
                D2D1_COLOR_F {
                    r: c0[0] as f32 / 255.0,
                    g: c0[1] as f32 / 255.0,
                    b: c0[2] as f32 / 255.0,
                    a: 1.0,
                },
                D2D1_COLOR_F {
                    r: c1[0] as f32 / 255.0,
                    g: c1[1] as f32 / 255.0,
                    b: c1[2] as f32 / 255.0,
                    a: 1.0,
                },
            ),
            None => (VIZ_FALLBACK_START, VIZ_FALLBACK_END),
        },
    }
}

const VIZ_FALL_END_B: f32 = (248.0 / 255.0) * 0.52;

/// Pure horizontal layout geometry for [`draw_synchronized_soundwave`].
/// - Micro (`count <= 5`): `2.5 DIP` wide bars, `2.5..=3.0 DIP` gap, centered.
/// - Full (`count > 5`, e.g. 28): spans **100%** of `stage_r` inner content width flush edge-to-edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundwaveLayout {
    pub start_x: f32,
    pub bar_w: f32,
    pub gap: f32,
    pub total_w: f32,
}

pub fn compute_soundwave_layout(stage_r: D2D_RECT_F, count: usize) -> SoundwaveLayout {
    let stage_w = (stage_r.right - stage_r.left).max(0.0);
    if count == 0 {
        return SoundwaveLayout {
            start_x: stage_r.left,
            bar_w: 0.0,
            gap: 0.0,
            total_w: 0.0,
        };
    }
    let gaps = count.saturating_sub(1) as f32;
    if count <= 5 {
        let mut bar_w = 2.5_f32;
        let gap = if count > 1 {
            ((stage_w - count as f32 * bar_w) / gaps).clamp(2.5, 3.0)
        } else {
            0.0
        };
        if count as f32 * bar_w + gaps * gap > stage_w {
            bar_w = ((stage_w - gaps * 2.0) / count as f32).max(1.5);
        }
        let total_w = count as f32 * bar_w + gaps * gap;
        return SoundwaveLayout {
            start_x: stage_r.left + (stage_w - total_w) * 0.5,
            bar_w,
            gap,
            total_w,
        };
    }

    // Full-scale (e.g. 28 bars): flush edge-to-edge across 100% of `stage_r` inner width.
    let mut bar_w = 3.0_f32;
    let gap = if count > 1 {
        let raw_gap = (stage_w - count as f32 * bar_w) / gaps;
        if raw_gap < 1.5 {
            bar_w = ((stage_w - gaps * 1.5) / count as f32).max(1.4);
            ((stage_w - count as f32 * bar_w) / gaps).max(0.5)
        } else {
            raw_gap
        }
    } else {
        0.0
    };
    let total_w = if count > 1 {
        count as f32 * bar_w + gaps * gap
    } else {
        bar_w
    };
    SoundwaveLayout {
        start_x: stage_r.left,
        bar_w,
        gap,
        total_w,
    }
}

/// Pure Hanning bell-curve bar height & opacity evaluator for [`draw_synchronized_soundwave`].
/// Smoothly tapers outer bars down to calm tiny `3.0..=3.5 DIP` dots and collapses all micro
/// bars to crisp `3.0 DIP` static dots when paused (`!is_playing`).
pub fn compute_soundwave_bar_height_alpha(
    idx: usize,
    count: usize,
    raw_lvl: f32,
    grow: f32,
    is_playing: bool,
    min_dot_h: f32,
    max_h: f32,
    alpha: f32,
) -> (f32, f32) {
    let a = alpha.clamp(0.0, 1.0);
    if !is_playing {
        let dot_h = min_dot_h.min(max_h);
        return (dot_h, (0.48 * a).clamp(0.0, 1.0));
    }
    let lvl = if raw_lvl.is_finite() {
        raw_lvl.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let g = grow.clamp(0.0, 1.0);
    let env = if count <= 1 {
        1.0
    } else if count <= 5 {
        let u = idx as f32 / (count - 1) as f32;
        0.44 + 0.56 * (0.5 * (1.0 - (std::f32::consts::TAU * u).cos()))
    } else {
        // Calm Hanning bell curve: `0.04` at exact outer edges tapering softly to `1.0` at center.
        let u = idx as f32 / (count - 1) as f32;
        let hann = 0.5 * (1.0 - (std::f32::consts::TAU * u).cos());
        0.04 + 0.96 * hann.powf(0.88)
    };
    let eff_lvl = (lvl * env * (0.28 + 0.72 * g)).clamp(0.0, 1.0);
    let bar_h = (min_dot_h + (max_h - min_dot_h) * eff_lvl).clamp(min_dot_h.min(max_h), max_h);
    let bar_alpha = ((0.52 + 0.48 * eff_lvl) * a).clamp(0.0, 1.0);
    (bar_h, bar_alpha)
}

/// Renders vertically centered symmetric rounded-capsule audio visualizer bars inside `stage_r`.
///
/// - Micro (`<= 5` bars): `2.5 DIP` wide, `2.5–3.0 DIP` gap; collapses to calm `3.0 DIP` static dots when paused.
/// - Full (`> 5` bars, e.g. 28): spans **100%** of `stage_r` width with a calm Hanning bell curve.
#[allow(clippy::too_many_arguments)]
pub fn draw_synchronized_soundwave(
    surface: &GfxSurface,
    stage_r: D2D_RECT_F,
    bars: &[f32],
    grow: f32,
    is_playing: bool,
    start_color: D2D1_COLOR_F,
    end_color: D2D1_COLOR_F,
    // Ink of the surface under the visualizer, used for the paused dots.
    paused_ink: D2D1_COLOR_F,
    alpha: f32,
) {
    let count = bars.len();
    let a = alpha.clamp(0.0, 1.0);
    if count == 0 || a <= 0.01 {
        return;
    }
    let stage_w = stage_r.right - stage_r.left;
    let stage_h = stage_r.bottom - stage_r.top;
    if stage_w < 8.0 || stage_h < 4.0 {
        return;
    }

    let layout = compute_soundwave_layout(stage_r, count);
    let cy = (stage_r.top + stage_r.bottom) * 0.5;
    let max_h = (stage_h - 2.0).max(4.0);
    let min_dot_h = 3.0_f32.min(max_h);

    let sc = color_with_alpha(start_color, 1.0);
    let ec = color_with_alpha(end_color, 1.0);
    let use_neutral_dots = !is_playing;
    let grad = if use_neutral_dots {
        None
    } else {
        surface
            .get_or_create_horizontal_gradient(
                sc,
                ec,
                layout.start_x,
                (layout.start_x + layout.total_w).max(layout.start_x + 1.0),
            )
            .ok()
    };
    let fallback_brush = if grad.is_none() {
        let fb_col = if use_neutral_dots {
            // Subtle neutral paused dots: theme ink, 0.48 alpha modulated below.
            color_with_alpha(paused_ink, 1.0)
        } else {
            sc
        };
        surface.get_or_create_brush(fb_col).ok()
    } else {
        None
    };

    let ctx = &surface.d2d_ctx;
    for (i, &raw_lvl) in bars.iter().enumerate() {
        let (bar_h, bar_alpha) = compute_soundwave_bar_height_alpha(
            i, count, raw_lvl, grow, is_playing, min_dot_h, max_h, a,
        );
        let draw_w = if !is_playing {
            // Keep paused dots cleanly circular (`3.0 × 3.0 DIP`, centered in bar slot).
            min_dot_h.min(layout.bar_w.max(min_dot_h))
        } else {
            layout.bar_w
        };
        let slot_cx = layout.start_x + i as f32 * (layout.bar_w + layout.gap) + layout.bar_w * 0.5;
        let x = slot_cx - draw_w * 0.5;
        let r = (draw_w.min(bar_h) * 0.5).max(0.8);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: cy - bar_h * 0.5,
                right: x + draw_w,
                bottom: cy + bar_h * 0.5,
            },
            radiusX: r,
            radiusY: r,
        };
        if let Some(ref b) = grad {
            let _op = GfxSurface::with_brush_opacity(b, bar_alpha);
            // SAFETY: Thread-confined UI device context inside active frame.
            unsafe {
                ctx.FillRoundedRectangle(&rr, b);
            }
        } else if let Some(ref b) = fallback_brush {
            let _op = GfxSurface::with_brush_opacity(b, bar_alpha);
            // SAFETY: Thread-confined UI device context inside active frame.
            unsafe {
                ctx.FillRoundedRectangle(&rr, b);
            }
        }
    }
}

/// Pure white (`#FFFFFF`) toggle switch knob enforced OS-wide in both Dark and Light modes.
pub const TOGGLE_KNOB_WHITE: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

/// Returns the canonical pure white `#FFFFFF` toggle knob color scaled by `alpha`.
#[inline]
pub fn toggle_knob_color(alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: TOGGLE_KNOB_WHITE.r,
        g: TOGGLE_KNOB_WHITE.g,
        b: TOGGLE_KNOB_WHITE.b,
        a: alpha.clamp(0.0, 1.0),
    }
}

/// Computes dynamic kick-driven beat-rim opacity: stays calm at `base_alpha` between beats
/// and punches cleanly up to `base_alpha + punch_alpha * beat_env.powf(0.85)` on real kicks.
#[inline]
pub fn compute_beat_rim_alpha(base_alpha: f32, beat_pulse: f32) -> f32 {
    let beat_env = if beat_pulse.is_finite() {
        beat_pulse.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let b = base_alpha.clamp(0.0, 1.0);
    (b * (1.0 + 1.8 * beat_env.powf(0.85))).clamp(0.0, 1.0)
}

/// Pure computed geometry for a kick-reactive optical rim kept strictly *inside* `rect`
/// (zero negative expansion outside `rect`, eliminating 1-bit `HRGN` clipping and double-shell bleed).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeatRimGeometry {
    pub inner_rect: D2D_RECT_F,
    pub inner_radius: f32,
    pub inner_stroke_w: f32,
    pub inner_alpha: f32,
    pub glow_rect: D2D_RECT_F,
    pub glow_radius: f32,
    pub glow_stroke_w: f32,
    pub glow_alpha: f32,
}

/// Computes strictly-contained beat rim strokes. Returns `None` at rest (`beat_pulse <= 0.01`)
/// so no flat double rim lingers between kicks.
pub fn compute_beat_rim_geometry(
    rect: D2D_RECT_F,
    radius: f32,
    beat_pulse: f32,
    intensity_mult: f32,
) -> Option<BeatRimGeometry> {
    if !beat_pulse.is_finite()
        || !intensity_mult.is_finite()
        || intensity_mult <= 0.01
        || beat_pulse <= 0.01
        || rect.right <= rect.left
        || rect.bottom <= rect.top
    {
        return None;
    }
    let m = intensity_mult.clamp(0.20, 2.0);
    let beat_env = beat_pulse.clamp(0.0, 1.0);
    let kick = beat_env.powf(0.85);
    let max_half = ((rect.right - rect.left).min(rect.bottom - rect.top) * 0.25).max(0.5);

    // Crisp leading optical edge inset by exactly half its stroke width so outer edge == `rect`.
    let inner_stroke_w = (1.2 + 1.0 * kick * m.min(1.35)).min(max_half * 2.0);
    let inner_half = inner_stroke_w * 0.5;
    let inner_rect = inset_rect(rect, inner_half);
    let inner_radius = (radius - inner_half).max(1.5);
    let inner_alpha = (0.76 * m * kick).clamp(0.0, 1.0);

    // Soft diffused inner bloom inset strictly inside `rect` (never overflows `RoundedBlurBackdrop`).
    let glow_stroke_w = (2.6 + 2.4 * beat_env * m.min(1.35)).min(max_half * 2.0);
    let glow_half = glow_stroke_w * 0.5;
    let glow_rect = inset_rect(rect, glow_half);
    let glow_radius = (radius - glow_half).max(1.5);
    let glow_alpha = (0.34 * m * beat_env.powf(0.80)).clamp(0.0, 0.72);

    Some(BeatRimGeometry {
        inner_rect,
        inner_radius,
        inner_stroke_w,
        inner_alpha,
        glow_rect,
        glow_radius,
        glow_stroke_w,
        glow_alpha,
    })
}

/// Renders a punchy, kick-reactive luminous optical rim unified across ALL media surfaces:
/// `Dock`, `Media Popover`, `Glass Island` (`Home` + `Compact Media`), `Now Playing Widget`,
/// and subtle `Top Bar` Media Pill. Strictly contained inside `rect` with zero resting double rim.
#[allow(clippy::too_many_arguments)]
pub fn draw_beat_reactive_rim_duo_intensity(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    start_color: D2D1_COLOR_F,
    end_color: D2D1_COLOR_F,
    beat_pulse: f32,
    enabled: bool,
    tokens: &DesignTokens,
    intensity_mult: f32,
) {
    if !enabled || !tokens.motion.enabled || tokens.effects.high_contrast {
        return;
    }
    let Some(geom) = compute_beat_rim_geometry(rect, radius, beat_pulse, intensity_mult) else {
        return;
    };
    let sc = color_with_alpha(start_color, 1.0);
    let ec = color_with_alpha(end_color, 1.0);

    let ctx = &surface.d2d_ctx;
    let brush = surface
        .get_or_create_horizontal_gradient(sc, ec, 0.0, 1.0)
        .ok();
    let fallback = if brush.is_none() {
        surface.get_or_create_brush(sc).ok()
    } else {
        None
    };

    let draw_with = |b: &windows::Win32::Graphics::Direct2D::ID2D1Brush| {
        if geom.glow_alpha > 0.015 {
            let _op = GfxSurface::with_brush_opacity(b, geom.glow_alpha);
            // SAFETY: Thread-confined UI device context inside active frame.
            unsafe {
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: geom.glow_rect,
                        radiusX: geom.glow_radius,
                        radiusY: geom.glow_radius,
                    },
                    b,
                    geom.glow_stroke_w,
                    None,
                );
            }
        }
        {
            let _op = GfxSurface::with_brush_opacity(b, geom.inner_alpha);
            // SAFETY: Thread-confined UI device context inside active frame.
            unsafe {
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: geom.inner_rect,
                        radiusX: geom.inner_radius,
                        radiusY: geom.inner_radius,
                    },
                    b,
                    geom.inner_stroke_w,
                    None,
                );
            }
        }
    };

    if let Some(b) = brush {
        use windows::core::Interface;
        if let Ok(base) = b.cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>() {
            // SAFETY: Thread-confined UI gradient brush; restores endpoints right after drawing.
            unsafe {
                let prev_start = b.GetStartPoint();
                let prev_end = b.GetEndPoint();
                b.SetStartPoint(D2D_POINT_2F {
                    x: rect.left,
                    y: 0.0,
                });
                b.SetEndPoint(D2D_POINT_2F {
                    x: rect.right.max(rect.left + 1.0),
                    y: 0.0,
                });
                draw_with(&base);
                b.SetStartPoint(prev_start);
                b.SetEndPoint(prev_end);
            }
        }
    } else if let Some(b) = fallback {
        use windows::core::Interface;
        if let Ok(base) = b.cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>() {
            draw_with(&base);
        }
    }
}

/// Renders a punchy violet-cyan / palette-synced beat-reactive optical edge using `Medium` (`0.85×`) strength.
#[allow(clippy::too_many_arguments)]
pub fn draw_beat_reactive_rim_duo(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    start_color: D2D1_COLOR_F,
    end_color: D2D1_COLOR_F,
    beat_pulse: f32,
    enabled: bool,
    tokens: &DesignTokens,
) {
    draw_beat_reactive_rim_duo_intensity(
        surface,
        rect,
        radius,
        start_color,
        end_color,
        beat_pulse,
        enabled,
        tokens,
        glass_core::BeatRimIntensity::Medium.multiplier(),
    );
}

/// Renders a subtle beat-reactive accent rim glow around an active media glass surface.
///
/// Honors `enabled`, `tokens.motion.enabled`, and `tokens.effects.high_contrast`, and uses
/// [`GfxSurface::with_brush_opacity`] to avoid per-frame brush-cache allocations.
pub fn draw_beat_reactive_rim(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    accent_color: D2D1_COLOR_F,
    beat_pulse: f32,
    enabled: bool,
    tokens: &DesignTokens,
) {
    let end = D2D1_COLOR_F {
        r: (accent_color.r * 0.65 + 0.35).clamp(0.0, 1.0),
        g: (accent_color.g * 0.72 + 0.28).clamp(0.0, 1.0),
        b: (accent_color.b * 0.80 + 0.20).clamp(0.0, 1.0),
        a: 1.0,
    };
    draw_beat_reactive_rim_duo(
        surface,
        rect,
        radius,
        accent_color,
        end,
        beat_pulse,
        enabled,
        tokens,
    );
}

const COMPACT_THUMB_R: f32 = 7.0;

/// Where [`draw_compact_precision_slider`] puts the centre of the thumb. With `rtl` the value grows
/// to the left.
pub fn compact_slider_thumb_x(track: D2D_RECT_F, value: f32, rtl: bool) -> f32 {
    let span = (track.right - track.left - COMPACT_THUMB_R * 2.0).max(0.0);
    let x = COMPACT_THUMB_R + span * value.clamp(0.0, 1.0);
    if rtl {
        track.right - x
    } else {
        track.left + x
    }
}

/// The value whose thumb is under `x`: the reverse of [`compact_slider_thumb_x`].
pub fn compact_slider_value_at(track: D2D_RECT_F, x: f32, rtl: bool) -> f32 {
    let span = (track.right - track.left - COMPACT_THUMB_R * 2.0).max(1.0);
    let from = if rtl { track.right - x } else { x - track.left };
    ((from - COMPACT_THUMB_R) / span).clamp(0.0, 1.0)
}

/// Renders the unified **Compact Precision Slider** (`sheets_fixed/02.html` Variant B):
/// `6 DIP` frosted pill track + bright fill + `14 DIP` circular white thumb (`r = 7 DIP`).
pub fn draw_compact_precision_slider(
    surface: &GfxSurface,
    track_bounds: D2D_RECT_F,
    value: f32,
    muted: bool,
    tokens: &DesignTokens,
    alpha: f32,
    rtl: bool,
) {
    let a = alpha.clamp(0.0, 1.0);
    let v = if muted {
        0.0
    } else if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cy = (track_bounds.top + track_bounds.bottom) * 0.5;
    let track_h = 6.0_f32;
    let track_r = 3.0_f32;
    let thumb_r = COMPACT_THUMB_R;
    let inner_l = track_bounds.left;
    let inner_r = track_bounds.right.max(inner_l + thumb_r * 2.0);
    let track_rect = D2D_RECT_F {
        left: inner_l,
        top: cy - track_h * 0.5,
        right: inner_r,
        bottom: cy + track_h * 0.5,
    };
    let thumb_cx = compact_slider_thumb_x(track_rect, v, rtl);

    let track_c = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.12 * a,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.12 * a,
        }
    };
    // Light glass: accent fill on a pale, hairlined track.
    let soft = !tokens.dark && !tokens.effects.high_contrast;
    let fill_c = if muted {
        color_with_alpha(tokens.muted, 0.42 * a)
    } else if soft {
        color_with_alpha(tokens.accent, a)
    } else if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.94 * a,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.88 * a,
        }
    };
    let sh_c = D2D1_COLOR_F {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: if tokens.dark { 0.42 * a } else { 0.24 * a },
    };
    let thumb_c = D2D1_COLOR_F {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: if muted { 0.72 * a } else { a },
    };

    // The soft track is paler than the default and takes a hairline instead.
    let track_c = if soft {
        color_with_alpha(HAIRLINE_LIGHT, a)
    } else {
        track_c
    };
    let ctx = &surface.d2d_ctx;
    unsafe {
        if let Ok(tb) = surface.get_or_create_brush(track_c) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: track_rect,
                    radiusX: track_r,
                    radiusY: track_r,
                },
                &tb,
            );
        }
        if soft {
            if let Ok(line) = surface.get_or_create_brush(color_with_alpha(HAIRLINE_LIGHT, a)) {
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: track_rect,
                        radiusX: track_r,
                        radiusY: track_r,
                    },
                    &line,
                    0.9,
                    None,
                );
            }
        }
        if v > 0.002 {
            let (fill_l, fill_r) = if rtl {
                (
                    (thumb_cx - 1.0).max(inner_l).min(inner_r - track_h),
                    inner_r,
                )
            } else {
                (
                    inner_l,
                    (thumb_cx + 1.0).min(inner_r).max(inner_l + track_h),
                )
            };
            if let Ok(fb) = surface.get_or_create_brush(fill_c) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: fill_l,
                            top: track_rect.top,
                            right: fill_r,
                            bottom: track_rect.bottom,
                        },
                        radiusX: track_r,
                        radiusY: track_r,
                    },
                    &fb,
                );
            }
        }
        if let Ok(sb) = surface.get_or_create_brush(sh_c) {
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: thumb_cx,
                        y: cy + 1.0,
                    },
                    radiusX: thumb_r + 0.5,
                    radiusY: thumb_r + 0.5,
                },
                &sb,
            );
        }
        if let Ok(kb) = surface.get_or_create_brush(thumb_c) {
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: thumb_cx, y: cy },
                    radiusX: thumb_r,
                    radiusY: thumb_r,
                },
                &kb,
            );
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_tooltip_hugs_its_text() {
        use super::{tooltip_text_rect, tooltip_width, D2D_RECT_F, TOOLTIP_MAX_W};
        let tip = |text_w: f32| D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: tooltip_width(text_w, 28.0),
            bottom: 28.0,
        };
        for text_w in [20.0, 41.3, 200.0] {
            let outer = tip(text_w);
            let text = tooltip_text_rect(outer);
            assert_eq!(text.left - outer.left, outer.right - text.right);
            let spare = text.right - text.left - text_w;
            assert!((2.0..=3.0).contains(&spare), "{text_w}: {spare}");
        }
        assert_eq!(tip(1.0).right, 28.0);
        assert_eq!(tip(5000.0).right, TOOLTIP_MAX_W);
    }
    #[test]
    fn a_control_lights_up_with_the_pointer_and_shrinks_when_pressed() {
        let tokens = super::DesignTokens::from_theme(&Default::default());
        let rect = super::D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: 100.0,
            bottom: 50.0,
        };
        let clear = super::color_with_alpha(tokens.text, 0.0);
        let lit = tokens.text;
        let half = super::ControlLight {
            hover: 0.5,
            pressed: false,
        };
        assert_eq!(half.rect(rect, &tokens), rect);
        assert!((half.fill(clear, lit).a - lit.a * 0.5).abs() < 1e-4);

        let pressed = super::ControlLight {
            hover: 1.0,
            pressed: true,
        };
        let small = pressed.rect(rect, &tokens);
        assert!(small.left >= 0.0 && small.right <= 100.0);
        assert!((small.left - (100.0 - small.right)).abs() < 1e-3);
        assert_eq!(pressed.fill(clear, lit).a, lit.a);
        assert_eq!(pressed.fill(tokens.accent, lit), tokens.accent);
    }

    use super::*;
    use crate::surface::shutdown_shared_gfx;
    use crate::surface::tests::{create_headless_test_hwnd, TEST_GFX_LOCK};
    use glass_core::ThemeConfig;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;

    #[test]
    fn a_click_on_the_thumb_keeps_the_value() {
        let track = D2D_RECT_F {
            left: 100.0,
            top: 0.0,
            right: 300.0,
            bottom: 14.0,
        };
        for rtl in [false, true] {
            for v in [0.0, 0.25, 0.5, 1.0] {
                let x = compact_slider_thumb_x(track, v, rtl);
                assert!(x >= track.left + 7.0 && x <= track.right - 7.0);
                assert!((compact_slider_value_at(track, x, rtl) - v).abs() < 1e-5);
            }
            let (low, high) = if rtl { (999.0, 0.0) } else { (0.0, 999.0) };
            assert_eq!(compact_slider_value_at(track, low, rtl), 0.0);
            assert_eq!(compact_slider_value_at(track, high, rtl), 1.0);
        }
    }

    #[test]
    fn a_low_row_does_not_cut_the_letters() {
        let row = |top, bottom| D2D_RECT_F {
            left: 0.0,
            top,
            right: 50.0,
            bottom,
        };
        assert_eq!(whole_line_rect(row(6.0, 24.0), 12.0), row(6.0, 24.0));
        let grown = whole_line_rect(row(6.0, 24.0), 16.25);
        assert!(grown.bottom - grown.top >= 16.25 * 1.4);
        assert_eq!(grown.top + grown.bottom, 30.0);
    }

    #[test]
    fn segments_are_equal_until_a_label_needs_more() {
        assert_eq!(fit_segments(&[40.0, 90.0, 60.0], 300.0), [100.0; 3]);
        let wide = fit_segments(&[40.0, 150.0, 80.0], 300.0);
        assert_eq!(wide, [50.0, 160.0, 90.0]);
        // Too much text: the track is still filled exactly.
        let over = fit_segments(&[200.0, 400.0], 300.0);
        assert_eq!(over, [100.0, 200.0]);
        assert_eq!(fit_segments(&[], 300.0), [0.0; 0]);
    }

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
                    review: "Review (2)",
                    discard: "Discard",
                    apply: "Apply Changes",
                },
                ControlState::normal(),
                ControlState::normal(),
                ControlState::normal(),
                &tokens,
                1.0,
                rtl,
            );
            assert!(bar.apply.right > bar.apply.left);
            assert!(bar.discard.right > bar.discard.left);

            // Long labels widen their buttons, and the status keeps its room beside them, also
            // with the largest text.
            let mut large = tokens;
            large.typography.body *= 1.25;
            let bar_r = D2D_RECT_F {
                left: 20.0,
                top: 560.0,
                right: 760.0,
                bottom: 612.0,
            };
            let ru = ApplyBarLabels {
                status: "",
                review: "Обзор (1)",
                discard: "Отменить",
                apply: "Применить изменения",
            };
            for t in [&tokens, &large] {
                let r = measure_apply_bar_rects(&surf, bar_r, ru, t, rtl);
                let mut row = [r.review, r.discard, r.apply];
                if rtl {
                    row.reverse();
                }
                assert!(row[0].right < row[1].left && row[1].right < row[2].left);
                let status = if rtl {
                    bar_r.right - row[2].right
                } else {
                    row[0].left - bar_r.left
                };
                assert!(status >= 130.0, "{status}");
            }
            let ru_rects = measure_apply_bar_rects(&surf, bar_r, ru, &tokens, rtl);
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

    #[test]
    fn full_28bar_soundwave_spans_100pct_width_with_symmetric_hanning_envelope() {
        let stage = D2D_RECT_F {
            left: 16.0,
            top: 0.0,
            right: 328.0,
            bottom: 42.0,
        };
        let layout = compute_soundwave_layout(stage, 28);
        assert!((layout.start_x - stage.left).abs() < 1e-4);
        let right_edge = layout.start_x + 28.0 * layout.bar_w + 27.0 * layout.gap;
        assert!(
            (right_edge - stage.right).abs() < 1e-3,
            "28-bar wave must span 100% of stage width: right_edge={right_edge}, stage.right={}",
            stage.right
        );

        let (h_edge_l, _) =
            compute_soundwave_bar_height_alpha(0, 28, 1.0, 1.0, true, 3.0, 40.0, 1.0);
        let (h_edge_r, _) =
            compute_soundwave_bar_height_alpha(27, 28, 1.0, 1.0, true, 3.0, 40.0, 1.0);
        let (h_mid, _) = compute_soundwave_bar_height_alpha(13, 28, 1.0, 1.0, true, 3.0, 40.0, 1.0);
        assert!(
            (h_edge_l - h_edge_r).abs() < 1e-4,
            "outer bars must match symmetrically"
        );
        assert!(
            (3.0..=4.8).contains(&h_edge_l),
            "outer bars taper softly to tiny dots: {h_edge_l}"
        );
        assert!(h_mid > 35.0, "center bar should peak calmly: {h_mid}");
        for i in 0..14 {
            let (hl, _) =
                compute_soundwave_bar_height_alpha(i, 28, 0.85, 1.0, true, 3.0, 40.0, 1.0);
            let (hr, _) =
                compute_soundwave_bar_height_alpha(27 - i, 28, 0.85, 1.0, true, 3.0, 40.0, 1.0);
            assert!(
                (hl - hr).abs() < 1e-4,
                "symmetry mismatch at {i} vs {}",
                27 - i
            );
        }
    }

    #[test]
    fn micro_5bar_soundwave_collapses_to_calm_3dip_dots_when_paused() {
        let stage = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: 40.0,
            bottom: 16.0,
        };
        let layout = compute_soundwave_layout(stage, 5);
        assert!((layout.bar_w - 2.5).abs() < 1e-4);
        assert!((2.5..=3.0).contains(&layout.gap));
        for i in 0..5 {
            let (h, a) = compute_soundwave_bar_height_alpha(i, 5, 0.9, 1.0, false, 3.0, 14.0, 1.0);
            assert!(
                (h - 3.0).abs() < 1e-4,
                "paused micro bar {i} must be 3 DIP dot, got {h}"
            );
            assert!((a - 0.48).abs() < 1e-4);
        }
    }

    #[test]
    fn visualizer_palette_and_beat_rim_envelope_behave_calmly() {
        let accent = D2D1_COLOR_F {
            r: 0.04,
            g: 0.52,
            b: 1.0,
            a: 1.0,
        };
        let (s_fb, e_fb) =
            resolve_visualizer_duo_colors(VisualizerPalette::AlbumArt, None, None, accent, None);
        assert!((s_fb.r - VIZ_FALLBACK_START.r).abs() < 1e-4);
        assert!((e_fb.b - VIZ_FALLBACK_END.b).abs() < 1e-4);

        let (s_ac, _) =
            resolve_visualizer_duo_colors(VisualizerPalette::Accent, None, None, accent, None);
        assert!((s_ac.b - accent.b).abs() < 1e-4);

        let (s_cu, e_cu) = resolve_visualizer_duo_colors(
            VisualizerPalette::CustomDuo,
            None,
            None,
            accent,
            Some([[255, 0, 128], [0, 200, 255]]),
        );
        assert!((s_cu.r - 1.0).abs() < 1e-4 && (e_cu.b - 1.0).abs() < 1e-4);

        assert!((compute_beat_rim_alpha(0.3, 0.0) - 0.3).abs() < 1e-4);
        assert!(compute_beat_rim_alpha(0.3, 1.0) > 0.80);
        assert!((compute_beat_rim_alpha(0.3, f32::NAN) - 0.3).abs() < 1e-4);
        let subtle = glass_core::BeatRimIntensity::Subtle.multiplier();
        let medium = glass_core::BeatRimIntensity::Medium.multiplier();
        let strong = glass_core::BeatRimIntensity::Strong.multiplier();
        assert!(subtle < medium && medium < strong);
    }

    #[test]
    fn segmented_control_active_pill_is_calm_neutral_elevated_glass() {
        const { assert!(!SEGMENTED_ACTIVE_ACCENT_TINT) };
        let dark_pill = floating_glass_pill_base_fill(true, 1.0);
        assert_eq!(dark_pill.r, 1.0);
        assert_eq!(dark_pill.g, 1.0);
        assert_eq!(dark_pill.b, 1.0);
        assert!((dark_pill.a - 0.16).abs() < 1e-4);

        let light_pill = floating_glass_pill_base_fill(false, 1.0);
        assert_eq!(light_pill.r, 1.0);
        assert_eq!(light_pill.g, 1.0);
        assert_eq!(light_pill.b, 1.0);
        assert!((light_pill.a - LIGHT_PILL_ALPHA).abs() < 1e-4);
    }

    #[test]
    fn toggle_knob_is_pure_white_in_dark_light_and_rose_accent() {
        for alpha in [0.0_f32, 0.5, 1.0] {
            let c = toggle_knob_color(alpha);
            assert_eq!((c.r, c.g, c.b), (1.0, 1.0, 1.0));
            assert!((c.a - alpha).abs() < 1e-5);
        }
        assert_eq!(
            (
                TOGGLE_KNOB_WHITE.r,
                TOGGLE_KNOB_WHITE.g,
                TOGGLE_KNOB_WHITE.b
            ),
            (1.0, 1.0, 1.0)
        );
    }

    #[test]
    fn beat_rim_fades_cleanly_to_zero_and_stays_inside_outer_rect() {
        let rect = D2D_RECT_F {
            left: 10.0,
            top: 8.0,
            right: 260.0,
            bottom: 44.0,
        };
        assert!(compute_beat_rim_geometry(rect, 18.0, 0.0, 0.85).is_none());
        assert!(compute_beat_rim_geometry(rect, 18.0, 0.005, 1.35).is_none());
        assert!(compute_beat_rim_geometry(rect, 18.0, f32::NAN, 1.0).is_none());

        for m in [0.40_f32, 0.85, 1.35] {
            let g = compute_beat_rim_geometry(rect, 18.0, 1.0, m).unwrap();
            let inner_half = g.inner_stroke_w * 0.5;
            let glow_half = g.glow_stroke_w * 0.5;
            assert!(g.inner_rect.left - inner_half >= rect.left - 1e-4);
            assert!(g.inner_rect.top - inner_half >= rect.top - 1e-4);
            assert!(g.inner_rect.right + inner_half <= rect.right + 1e-4);
            assert!(g.inner_rect.bottom + inner_half <= rect.bottom + 1e-4);
            assert!(g.glow_rect.left - glow_half >= rect.left - 1e-4);
            assert!(g.glow_rect.top - glow_half >= rect.top - 1e-4);
            assert!(g.glow_rect.right + glow_half <= rect.right + 1e-4);
            assert!(g.glow_rect.bottom + glow_half <= rect.bottom + 1e-4);
        }
    }

    #[test]
    fn paused_soundwave_ink_is_visible_on_light_and_dark_glass() {
        let lum = |c: D2D1_COLOR_F| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        for dark in [true, false] {
            let theme = glass_core::ThemeConfig {
                dark_mode: dark,
                mode: Some(if dark {
                    glass_core::config::ThemeMode::Dark
                } else {
                    glass_core::config::ThemeMode::Light
                }),
                ..Default::default()
            };
            let t = crate::theme::DesignTokens::from_theme(&theme);
            // A 0.48 dot over the opaque surface color differs from it by this much.
            let delta = 0.48 * (lum(t.text) - lum(t.popover_bg)).abs();
            assert!(delta > 0.2, "dark={dark} delta={delta}");
        }
    }

    #[test]
    fn marks_stretch_from_a_dot_into_the_capsule() {
        let (dot, hovered) = (StateMark::page(0.0, false), StateMark::page(0.0, true));
        let shown = StateMark::page(1.0, false);
        assert_eq!(dot.half_w, dot.half_h);
        assert!(dot.half_w < shown.half_w && dot.alpha < hovered.alpha);
        assert!((StateMark::page(1.0, true).alpha - shown.alpha).abs() < 0.001);
        assert_eq!(shown.vertical().half_h, shown.half_w);
        assert!(shown.half_w + dot.half_w < glass_core::design::PAGE_MARK_STEP);

        // The Dock mark is the page dot at a smaller scale, at every moment of the motion.
        for t in [0.0, 0.3, 0.7, 1.0] {
            let (dock, page) = (StateMark::at_level(2.0 + t), StateMark::page(t, false));
            let small = page.scaled(glass_core::design::STATE_MARK_SCALE);
            assert!((dock.half_w - small.half_w).abs() < 0.01);
            assert!((dock.half_h - small.half_h).abs() < 0.01);
        }
        assert!(StateMark::at_level(0.0).half_h.abs() < 0.001);
    }
}
