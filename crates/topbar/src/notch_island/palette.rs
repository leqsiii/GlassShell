//! Colours the notch takes from the bar and the artwork.

use super::*;

/// Synchronized adaptive Glass Island palette derived from the active TopBar color and OS theme.
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct NotchPalette {
    pub fill: D2D1_COLOR_F,
    pub rim: D2D1_COLOR_F,
    pub fg_primary: D2D1_COLOR_F,
    pub fg_secondary: D2D1_COLOR_F,
    pub glass_idle: D2D1_COLOR_F,
    pub glass_hover: D2D1_COLOR_F,
    pub seek_track: D2D1_COLOR_F,
    pub light_surface: bool,
}

/// Computes an adaptive Glass Island palette synchronized with `bar_bg` while keeping
/// foreground text and controls strictly legible (>= 4.5:1 WCAG AA contrast).
pub(crate) fn compute_adaptive_notch_palette(
    bar_bg: [f32; 4],
    tokens: &DesignTokens,
) -> NotchPalette {
    if tokens.effects.high_contrast {
        return NotchPalette {
            fill: tokens.bg_primary,
            rim: tokens.border,
            fg_primary: tokens.text,
            fg_secondary: tokens.muted,
            glass_idle: tokens.surface_elevated,
            glass_hover: tokens.surface_hover,
            seek_track: tokens.border,
            light_surface: !tokens.dark,
        };
    }

    let br = bar_bg[0].clamp(0.0, 1.0);
    let bg = bar_bg[1].clamp(0.0, 1.0);
    let bb = bar_bg[2].clamp(0.0, 1.0);
    let bar_lum = relative_luminance(D2D1_COLOR_F {
        r: br,
        g: bg,
        b: bb,
        a: 1.0,
    });
    let alpha = if tokens.effects.blur_enabled {
        0.94
    } else {
        0.97
    };

    if bar_lum >= 0.52 {
        let r = br * 0.72 + 0.95 * 0.28;
        let g = bg * 0.72 + 0.96 * 0.28;
        let b = bb * 0.72 + 0.985 * 0.28;
        let fill = D2D1_COLOR_F { r, g, b, a: alpha };
        let fg_primary = contrasting_text_on(fill);
        let fg_secondary = D2D1_COLOR_F {
            r: 0.22,
            g: 0.25,
            b: 0.32,
            a: 0.94,
        };
        NotchPalette {
            fill,
            rim: D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.14,
            },
            fg_primary,
            fg_secondary,
            glass_idle: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: glass_core::FROST_LIGHT_ALPHA,
            },
            glass_hover: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: glass_core::FROST_LIGHT_HOVER_ALPHA,
            },
            seek_track: D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.17,
            },
            light_surface: true,
        }
    } else {
        let mut r = br * 0.58 + 0.055 * 0.42;
        let mut g = bg * 0.58 + 0.062 * 0.42;
        let mut b = bb * 0.58 + 0.085 * 0.42;
        let blended_lum = relative_luminance(D2D1_COLOR_F { r, g, b, a: 1.0 });
        if blended_lum > 0.24 {
            let scale = (0.18 / blended_lum).sqrt().clamp(0.35, 1.0);
            r *= scale;
            g *= scale;
            b *= scale;
        }
        let fill = D2D1_COLOR_F { r, g, b, a: alpha };
        let fg_primary = D2D1_COLOR_F {
            r: 0.97,
            g: 0.975,
            b: 0.99,
            a: 0.98,
        };
        let fg_secondary = D2D1_COLOR_F {
            r: 0.74,
            g: 0.77,
            b: 0.84,
            a: 0.94,
        };
        NotchPalette {
            fill,
            rim: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.15,
            },
            fg_primary,
            fg_secondary,
            glass_idle: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.075,
            },
            glass_hover: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.135,
            },
            seek_track: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.20,
            },
            light_surface: false,
        }
    }
}

/// Ensures accent color pops cleanly against either light or dark adaptive notch surfaces.
pub(super) fn readable_notch_accent_on(c: D2D1_COLOR_F, bg: D2D1_COLOR_F) -> D2D1_COLOR_F {
    if contrast_ratio(c, bg) >= 3.2 {
        return color_with_alpha(c, 0.98);
    }
    let bg_lum = relative_luminance(bg);
    if bg_lum >= 0.5 {
        D2D1_COLOR_F {
            r: (c.r * 0.58).clamp(0.0, 1.0),
            g: (c.g * 0.58).clamp(0.0, 1.0),
            b: (c.b * 0.58).clamp(0.0, 1.0),
            a: 0.98,
        }
    } else {
        D2D1_COLOR_F {
            r: (c.r + 0.35).clamp(0.0, 1.0),
            g: (c.g + 0.35).clamp(0.0, 1.0),
            b: (c.b + 0.42).clamp(0.0, 1.0),
            a: 0.98,
        }
    }
}
