//! Unified GlassShell Design System tokens, accent presets, contrast helpers, and theme helpers.

use crate::motion::MotionTokens;
use crate::surface::GfxSurface;
use glass_core::{AnimationConfig, ThemeConfig, ThemeMode};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;

#[derive(Debug, Clone, Copy)]
pub struct AccentPreset {
    pub name: &'static str,
    pub rgba: [f32; 4],
}

pub const ACCENT_PRESETS: &[AccentPreset] = &[
    AccentPreset {
        name: "Ocean Blue",
        rgba: [0.02, 0.42, 0.95, 1.0],
    },
    AccentPreset {
        name: "Cyan",
        rgba: [0.05, 0.72, 0.90, 1.0],
    },
    AccentPreset {
        name: "Emerald",
        rgba: [0.12, 0.74, 0.45, 1.0],
    },
    AccentPreset {
        name: "Violet",
        rgba: [0.48, 0.26, 0.92, 1.0],
    },
    AccentPreset {
        name: "Rose",
        rgba: [0.82, 0.17, 0.38, 1.0],
    },
    AccentPreset {
        name: "Amber",
        rgba: [0.95, 0.62, 0.12, 1.0],
    },
    AccentPreset {
        name: "Coral",
        rgba: [0.80, 0.24, 0.12, 1.0],
    },
    AccentPreset {
        name: "Graphite",
        rgba: [0.38, 0.42, 0.49, 1.0],
    },
];

pub fn resolve_dark_mode(cfg: &ThemeConfig, os_dark: bool) -> bool {
    match cfg.resolved_mode() {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => os_dark,
    }
}

pub fn color_from_rgba(rgba: [f32; 4], alpha_override: Option<f32>) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgba[0].clamp(0.0, 1.0),
        g: rgba[1].clamp(0.0, 1.0),
        b: rgba[2].clamp(0.0, 1.0),
        a: alpha_override.unwrap_or(rgba[3]).clamp(0.0, 1.0),
    }
}

/// Scales a color's alpha channel by `alpha_scale`, clamping to `[0.0, 1.0]`.
pub fn color_with_alpha(c: D2D1_COLOR_F, alpha_scale: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: (c.a * alpha_scale).clamp(0.0, 1.0),
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Computes WCAG 2.1 relative luminance in `[0.0, 1.0]`.
pub fn relative_luminance(c: D2D1_COLOR_F) -> f32 {
    0.2126 * srgb_to_linear(c.r) + 0.7152 * srgb_to_linear(c.g) + 0.0722 * srgb_to_linear(c.b)
}

/// Computes WCAG 2.1 contrast ratio in `[1.0, 21.0]`.
pub fn contrast_ratio(a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Selects high-contrast ink or white foreground text for an arbitrary solid surface color.
pub fn contrasting_text_on(bg: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let dark_ink = D2D1_COLOR_F {
        r: 0.05,
        g: 0.06,
        b: 0.08,
        a: 1.0,
    };
    let light_ink = D2D1_COLOR_F {
        r: 0.99,
        g: 0.99,
        b: 1.0,
        a: 1.0,
    };
    if contrast_ratio(bg, dark_ink) >= contrast_ratio(bg, light_ink) {
        dark_ink
    } else {
        light_ink
    }
}

/// Shifts RGB brightness linearly by `delta` (`-1.0..=1.0`), preserving alpha.
pub fn adjust_brightness(c: D2D1_COLOR_F, delta: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (c.r + delta).clamp(0.0, 1.0),
        g: (c.g + delta).clamp(0.0, 1.0),
        b: (c.b + delta).clamp(0.0, 1.0),
        a: c.a,
    }
}

/// Centralized typographic scale (already scaled by `text_scale`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypographyTokens {
    pub display: f32,
    pub page_title: f32,
    pub section_heading: f32,
    pub body: f32,
    pub secondary: f32,
    pub caption: f32,
    pub numeric: f32,
    pub badge: f32,
}

/// Centralized spacing tokens in DIP.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpacingTokens {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

/// Centralized component dimensions and layout metrics (scaled by `density_scale` where appropriate).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricsTokens {
    pub row_height: f32,
    pub compact_row_height: f32,
    pub button_height: f32,
    pub input_height: f32,
    pub icon_sm: f32,
    pub icon_md: f32,
    pub icon_lg: f32,
    pub sidebar_width: f32,
    pub popover_sm_width: f32,
    pub popover_md_width: f32,
    pub popover_lg_width: f32,
    pub card_padding: f32,
}

/// Centralized concentric corner radius hierarchy in DIP (scaled by `ThemeConfig::effective_radius_scale`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadiiTokens {
    pub scale: f32,
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub control: f32,
    pub card: f32,
    pub popover: f32,
    pub window: f32,
    pub widget_sm: f32,
    pub widget_md: f32,
    pub widget_lg: f32,
    pub pill: f32,
}

impl RadiiTokens {
    /// Computes the macOS concentric inner corner radius for a child inset by `inset` DIP
    /// inside a container with `outer` radius.
    #[inline]
    pub fn inner(&self, outer: f32, inset: f32) -> f32 {
        (outer - inset).clamp(2.0, outer.max(2.0))
    }

    /// Resolves the Dock pill corner radius: either synced to the ecosystem scale or using
    /// the user's independent `dock_corner_radius` slider value.
    #[inline]
    pub fn for_dock(&self, sync_with_ecosystem: bool, independent_dip: f32, pill_h: f32) -> f32 {
        let raw = if sync_with_ecosystem {
            24.0 * self.scale
        } else {
            independent_dip
        };
        raw.clamp(0.0, (pill_h * 0.48).max(4.0))
    }
}

/// Normalized OS High Contrast system colors (`GetSysColor`) applied when High Contrast is active.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HighContrastPalette {
    pub window_bg: [f32; 4],
    pub window_text: [f32; 4],
    pub highlight_bg: [f32; 4],
    pub highlight_text: [f32; 4],
    pub btn_face: [f32; 4],
    pub btn_text: [f32; 4],
    pub gray_text: [f32; 4],
    pub hotlight: [f32; 4],
}

impl HighContrastPalette {
    pub fn default_dark() -> Self {
        Self {
            window_bg: [0.0, 0.0, 0.0, 1.0],
            window_text: [1.0, 1.0, 1.0, 1.0],
            highlight_bg: [0.10, 0.92, 0.98, 1.0],
            highlight_text: [0.0, 0.0, 0.0, 1.0],
            btn_face: [0.08, 0.08, 0.08, 1.0],
            btn_text: [1.0, 1.0, 1.0, 1.0],
            gray_text: [0.25, 0.92, 0.45, 1.0],
            hotlight: [1.0, 0.95, 0.0, 1.0],
        }
    }

    pub fn default_light() -> Self {
        Self {
            window_bg: [1.0, 1.0, 1.0, 1.0],
            window_text: [0.0, 0.0, 0.0, 1.0],
            highlight_bg: [0.22, 0.0, 0.46, 1.0],
            highlight_text: [1.0, 1.0, 1.0, 1.0],
            btn_face: [0.96, 0.96, 0.96, 1.0],
            btn_text: [0.0, 0.0, 0.0, 1.0],
            gray_text: [0.35, 0.35, 0.35, 1.0],
            hotlight: [0.0, 0.28, 0.68, 1.0],
        }
    }
}

/// Live OS accessibility visual flags independent of the user's saved `ThemeConfig`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SystemAccessibilityPrefs {
    pub high_contrast: bool,
    pub reduced_transparency: bool,
    pub hc_palette: Option<HighContrastPalette>,
}

static GLOBAL_ACCESSIBILITY: OnceLock<Mutex<SystemAccessibilityPrefs>> = OnceLock::new();

fn global_accessibility_cell() -> &'static Mutex<SystemAccessibilityPrefs> {
    GLOBAL_ACCESSIBILITY.get_or_init(|| Mutex::new(SystemAccessibilityPrefs::default()))
}

/// Updates the process-wide OS accessibility preferences without mutating user `ThemeConfig`.
/// Returns `true` when the effective values changed.
pub fn set_global_accessibility(prefs: SystemAccessibilityPrefs) -> bool {
    if let Ok(mut guard) = global_accessibility_cell().lock() {
        let changed = *guard != prefs;
        *guard = prefs;
        return changed;
    }
    false
}

/// Reads the current process-wide OS accessibility preferences.
pub fn global_accessibility() -> SystemAccessibilityPrefs {
    global_accessibility_cell()
        .lock()
        .map(|g| *g)
        .unwrap_or_default()
}

/// Centralized glass, blur, shadow, and focus effect tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectTokens {
    pub glass_opacity: f32,
    pub border_opacity: f32,
    pub blur_enabled: bool,
    pub reduced_effects: bool,
    pub high_contrast: bool,
    pub reduced_transparency: bool,
    pub shadow_opacity: f32,
    pub blur_sigma: f32,
    pub hover_alpha: f32,
    pub focus_ring_width: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct DesignTokens {
    pub dark: bool,
    // Legacy & primary color fields (preserved for backward compatibility)
    pub bg: D2D1_COLOR_F,
    pub sidebar: D2D1_COLOR_F,
    pub card: D2D1_COLOR_F,
    pub card_hover: D2D1_COLOR_F,
    pub border: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub muted: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_soft: D2D1_COLOR_F,
    pub success: D2D1_COLOR_F,
    pub warning: D2D1_COLOR_F,
    pub danger: D2D1_COLOR_F,
    pub surface_glass: D2D1_COLOR_F,
    pub surface_elevated: D2D1_COLOR_F,
    pub surface_hover: D2D1_COLOR_F,
    pub surface_idle: D2D1_COLOR_F,
    pub separator: D2D1_COLOR_F,
    pub rim: D2D1_COLOR_F,
    pub text_inverse: D2D1_COLOR_F,
    // Extended semantic colors
    pub bg_primary: D2D1_COLOR_F,
    pub bg_secondary: D2D1_COLOR_F,
    pub popover_bg: D2D1_COLOR_F,
    pub text_secondary: D2D1_COLOR_F,
    pub divider: D2D1_COLOR_F,
    pub accent_hover: D2D1_COLOR_F,
    pub accent_active: D2D1_COLOR_F,
    pub accent_text: D2D1_COLOR_F,
    pub focus_ring: D2D1_COLOR_F,
    pub control_pressed: D2D1_COLOR_F,
    pub disabled_bg: D2D1_COLOR_F,
    pub disabled_text: D2D1_COLOR_F,
    pub shadow_color: D2D1_COLOR_F,
    pub specular_top: D2D1_COLOR_F,
    pub specular_bottom: D2D1_COLOR_F,
    pub card_top: D2D1_COLOR_F,
    pub pill_glass_bg: D2D1_COLOR_F,
    pub pill_glass_border: D2D1_COLOR_F,
    // macOS-style Inset Grouped Lists & glass control tokens
    pub sidebar_backdrop: D2D1_COLOR_F,
    pub inset_group_bg: D2D1_COLOR_F,
    pub inset_group_top: D2D1_COLOR_F,
    pub hairline_divider: D2D1_COLOR_F,
    pub seg_track_bg: D2D1_COLOR_F,
    pub seg_pill_bg: D2D1_COLOR_F,
    pub seg_pill_top: D2D1_COLOR_F,
    pub danger_glass_bg: D2D1_COLOR_F,
    pub danger_glass_hover: D2D1_COLOR_F,
    pub danger_glass_border: D2D1_COLOR_F,
    pub danger_text: D2D1_COLOR_F,
    // Legacy flat layout fields (preserved for backward compatibility)
    pub radius_window: f32,
    pub radius_card: f32,
    pub radius_button: f32,
    pub radius_popover: f32,
    pub radius_row: f32,
    pub radius_pill: f32,
    pub row_height: f32,
    pub padding: f32,
    pub spacing: f32,
    pub density_scale: f32,
    pub text_scale: f32,
    // Structured token groups
    pub typography: TypographyTokens,
    pub space: SpacingTokens,
    pub metrics: MetricsTokens,
    pub radii: RadiiTokens,
    pub effects: EffectTokens,
    pub motion: MotionTokens,
}

impl DesignTokens {
    /// Builds [`DesignTokens`] from [`ThemeConfig`] using `theme.dark_mode` directly
    /// and the current runtime [`MotionTokens`] from [`crate::motion::global_motion`].
    pub fn from_theme(theme: &ThemeConfig) -> Self {
        Self::build_with_motion(
            theme,
            crate::motion::global_motion(),
            theme.dark_mode,
            !theme.blur_enabled,
            global_accessibility(),
        )
    }

    /// Builds [`DesignTokens`] from theme, animation config, and runtime OS preferences,
    /// resolving [`ThemeMode::System`] via `os_dark`.
    pub fn from_theme_with_system(
        theme: &ThemeConfig,
        anim: &AnimationConfig,
        os_dark: bool,
        os_reduced_motion: bool,
        reduced_effects: bool,
    ) -> Self {
        let dark = resolve_dark_mode(theme, os_dark);
        let motion = MotionTokens::from_config(anim, os_reduced_motion);
        Self::build_with_motion(theme, motion, dark, reduced_effects, global_accessibility())
    }

    /// Explicit accessibility-aware builder used by tests and live theme previews without
    /// mutating global state or user [`ThemeConfig`].
    pub fn from_theme_with_accessibility(
        theme: &ThemeConfig,
        anim: &AnimationConfig,
        os_dark: bool,
        os_reduced_motion: bool,
        reduced_effects: bool,
        a11y: SystemAccessibilityPrefs,
    ) -> Self {
        let dark = resolve_dark_mode(theme, os_dark);
        let motion = MotionTokens::from_config(anim, os_reduced_motion);
        Self::build_with_motion(theme, motion, dark, reduced_effects, a11y)
    }

    fn build_with_motion(
        theme: &ThemeConfig,
        motion: MotionTokens,
        dark: bool,
        reduced_effects: bool,
        a11y: SystemAccessibilityPrefs,
    ) -> Self {
        let density_scale = theme.ui_density.row_scale();
        let text_scale = theme.text_scale.clamp(0.85, 1.25);

        let glass_opacity = theme.glass_opacity.clamp(0.15, 0.98);
        let border_opacity = theme.border_opacity.clamp(0.05, 0.60);
        let reduced_transparency = a11y.reduced_transparency || a11y.high_contrast;
        let eff_reduced = reduced_effects || reduced_transparency;
        let blur_active = theme.blur_enabled && !eff_reduced;
        let op_t = ((glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
        let border_scale = (border_opacity / 0.26).clamp(0.25, 2.2);

        let bg_alpha = if a11y.high_contrast {
            1.0
        } else if a11y.reduced_transparency {
            0.99
        } else if blur_active {
            if dark {
                0.34 + 0.48 * op_t
            } else {
                0.42 + 0.44 * op_t
            }
        } else {
            0.97
        };
        let glass_alpha = if a11y.high_contrast {
            1.0
        } else if a11y.reduced_transparency {
            0.98
        } else if blur_active {
            if dark {
                0.28 + 0.50 * op_t
            } else {
                0.36 + 0.48 * op_t
            }
        } else {
            0.96
        };
        let elevated_alpha = if a11y.high_contrast {
            1.0
        } else if a11y.reduced_transparency {
            0.99
        } else if blur_active {
            if dark {
                0.38 + 0.46 * op_t
            } else {
                0.46 + 0.42 * op_t
            }
        } else {
            0.98
        };

        let accent = color_from_rgba(theme.accent_color, Some(1.0));
        let accent_hover = adjust_brightness(accent, if dark { 0.04 } else { -0.06 });
        let accent_active = adjust_brightness(accent, if dark { -0.07 } else { -0.14 });
        let accent_text = contrasting_text_on(accent);
        let accent_soft = color_from_rgba(theme.accent_color, Some(if dark { 0.22 } else { 0.16 }));
        let focus_ring = color_with_alpha(accent, 0.92);

        let typography = TypographyTokens {
            display: (20.0 * text_scale * 10.0).round() / 10.0,
            page_title: (18.0 * text_scale * 10.0).round() / 10.0,
            section_heading: (13.0 * text_scale * 10.0).round() / 10.0,
            body: (13.0 * text_scale * 10.0).round() / 10.0,
            secondary: (11.5 * text_scale * 10.0).round() / 10.0,
            caption: (10.5 * text_scale * 10.0).round() / 10.0,
            numeric: (12.5 * text_scale * 10.0).round() / 10.0,
            badge: (10.0 * text_scale * 10.0).round() / 10.0,
        };

        let space = SpacingTokens {
            xs: 4.0,
            sm: 8.0,
            md: 12.0,
            lg: 16.0,
            xl: 24.0,
        };

        let metrics = MetricsTokens {
            row_height: (48.0 * density_scale).clamp(40.0, 58.0),
            compact_row_height: (32.0 * density_scale).clamp(26.0, 38.0),
            button_height: (32.0 * density_scale).clamp(28.0, 38.0),
            input_height: (32.0 * density_scale).clamp(28.0, 38.0),
            icon_sm: 14.0,
            icon_md: 16.0,
            icon_lg: 20.0,
            sidebar_width: 236.0,
            popover_sm_width: 264.0,
            popover_md_width: 312.0,
            popover_lg_width: 348.0,
            card_padding: (15.0 * density_scale).clamp(11.0, 20.0),
        };

        let r_scale = theme.effective_radius_scale();
        let radii = RadiiTokens {
            scale: r_scale,
            xs: (4.0 * r_scale).clamp(2.0, 8.0),
            sm: (6.0 * r_scale).clamp(3.0, 12.0),
            md: (9.0 * r_scale).clamp(4.0, 16.0),
            lg: (11.0 * r_scale).clamp(5.0, 18.0),
            control: (9.0 * r_scale).clamp(4.0, 16.0),
            card: (12.0 * r_scale).clamp(5.0, 20.0),
            popover: (16.0 * r_scale).clamp(6.0, 26.0),
            window: (16.0 * r_scale).clamp(6.0, 26.0),
            widget_sm: (20.0 * r_scale).clamp(8.0, 30.0),
            widget_md: (22.0 * r_scale).clamp(9.0, 32.0),
            widget_lg: (24.0 * r_scale).clamp(10.0, 34.0),
            pill: 999.0,
        };

        let effects = EffectTokens {
            glass_opacity,
            border_opacity,
            blur_enabled: blur_active,
            reduced_effects: eff_reduced,
            high_contrast: a11y.high_contrast,
            reduced_transparency,
            shadow_opacity: if a11y.high_contrast {
                0.0
            } else if dark {
                0.22
            } else {
                0.12
            },
            blur_sigma: if blur_active { 26.0 } else { 0.0 },
            hover_alpha: if dark { 0.10 } else { 0.07 },
            focus_ring_width: if a11y.high_contrast { 2.5 } else { 1.8 },
        };

        if a11y.high_contrast {
            let pal = a11y.hc_palette.unwrap_or_else(|| {
                if dark {
                    HighContrastPalette::default_dark()
                } else {
                    HighContrastPalette::default_light()
                }
            });
            let bg = color_from_rgba(pal.window_bg, Some(1.0));
            let text = color_from_rgba(pal.window_text, Some(1.0));
            let hc_dark = relative_luminance(bg) < 0.5;
            let sidebar = color_from_rgba(pal.btn_face, Some(1.0));
            let hc_accent = color_from_rgba(pal.highlight_bg, Some(1.0));
            let hc_accent_text = {
                let candidate = color_from_rgba(pal.highlight_text, Some(1.0));
                if contrast_ratio(hc_accent, candidate) >= 4.5 {
                    candidate
                } else {
                    contrasting_text_on(hc_accent)
                }
            };
            let hc_muted = {
                let candidate = color_from_rgba(pal.gray_text, Some(1.0));
                if contrast_ratio(bg, candidate) >= 4.5 {
                    candidate
                } else {
                    text
                }
            };
            let hc_border = color_from_rgba(pal.btn_text, Some(0.95));
            let hc_divider = color_from_rgba(pal.window_text, Some(0.75));
            let hc_btn_face = color_from_rgba(pal.btn_face, Some(1.0));
            let hc_hot = color_from_rgba(pal.hotlight, Some(1.0));
            let hc_danger = if hc_dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.40,
                    b: 0.40,
                    a: 1.0,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.65,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0,
                }
            };
            let hc_success = if hc_dark {
                D2D1_COLOR_F {
                    r: 0.25,
                    g: 0.95,
                    b: 0.45,
                    a: 1.0,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.45,
                    b: 0.12,
                    a: 1.0,
                }
            };
            return Self {
                dark: hc_dark,
                bg,
                sidebar,
                card: hc_btn_face,
                card_hover: color_with_alpha(hc_accent, 0.35),
                border: hc_border,
                text,
                muted: hc_muted,
                accent: hc_accent,
                accent_soft: color_with_alpha(hc_accent, 0.28),
                success: hc_success,
                warning: hc_hot,
                danger: hc_danger,
                surface_glass: bg,
                surface_elevated: hc_btn_face,
                surface_hover: color_with_alpha(hc_accent, 0.28),
                surface_idle: hc_btn_face,
                separator: hc_divider,
                rim: hc_border,
                text_inverse: hc_accent_text,
                bg_primary: bg,
                bg_secondary: sidebar,
                popover_bg: bg,
                text_secondary: hc_muted,
                divider: hc_divider,
                accent_hover: adjust_brightness(hc_accent, if hc_dark { 0.08 } else { -0.08 }),
                accent_active: adjust_brightness(hc_accent, if hc_dark { -0.08 } else { -0.14 }),
                accent_text: hc_accent_text,
                focus_ring: hc_hot,
                control_pressed: color_with_alpha(hc_accent, 0.48),
                disabled_bg: bg,
                disabled_text: hc_muted,
                shadow_color: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                },
                specular_top: hc_border,
                specular_bottom: hc_border,
                card_top: hc_btn_face,
                pill_glass_bg: hc_btn_face,
                pill_glass_border: hc_border,
                sidebar_backdrop: sidebar,
                inset_group_bg: bg,
                inset_group_top: bg,
                hairline_divider: hc_divider,
                seg_track_bg: bg,
                seg_pill_bg: hc_btn_face,
                seg_pill_top: hc_btn_face,
                danger_glass_bg: bg,
                danger_glass_hover: color_with_alpha(hc_danger, 0.25),
                danger_glass_border: hc_danger,
                danger_text: hc_danger,
                radius_window: radii.window,
                radius_card: radii.card,
                radius_button: radii.control,
                radius_popover: radii.popover,
                radius_row: radii.md,
                radius_pill: radii.md,
                row_height: 32.0,
                padding: 14.0,
                spacing: 8.0,
                density_scale,
                text_scale,
                typography,
                space,
                metrics,
                radii,
                effects,
                motion,
            };
        }

        if dark {
            let bg = D2D1_COLOR_F {
                r: 0.095,
                g: 0.105,
                b: 0.125,
                a: bg_alpha,
            };
            let sidebar = D2D1_COLOR_F {
                r: 0.075,
                g: 0.085,
                b: 0.105,
                a: (bg_alpha - 0.04).clamp(0.38, 0.98),
            };
            let surface_glass = D2D1_COLOR_F {
                r: 0.11,
                g: 0.125,
                b: 0.17,
                a: glass_alpha,
            };
            let surface_elevated = D2D1_COLOR_F {
                r: 0.15,
                g: 0.17,
                b: 0.22,
                a: elevated_alpha,
            };
            let border = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: (0.095 * border_scale).clamp(0.03, 0.34),
            };
            let divider = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: (0.075 * border_scale).clamp(0.025, 0.26),
            };
            let rim = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: (0.105 * border_scale).clamp(0.03, 0.36),
            };
            let muted = D2D1_COLOR_F {
                r: 0.64,
                g: 0.68,
                b: 0.75,
                a: 0.92,
            };
            let text = D2D1_COLOR_F {
                r: 0.96,
                g: 0.97,
                b: 1.0,
                a: 1.0,
            };

            Self {
                dark: true,
                bg,
                sidebar,
                card: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.055,
                },
                card_hover: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.095,
                },
                border,
                text,
                muted,
                accent,
                accent_soft,
                success: D2D1_COLOR_F {
                    r: 0.18,
                    g: 0.78,
                    b: 0.45,
                    a: 1.0,
                },
                warning: D2D1_COLOR_F {
                    r: 0.96,
                    g: 0.68,
                    b: 0.18,
                    a: 1.0,
                },
                danger: D2D1_COLOR_F {
                    r: 0.92,
                    g: 0.24,
                    b: 0.26,
                    a: 1.0,
                },
                surface_glass,
                surface_elevated,
                surface_hover: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.10,
                },
                surface_idle: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.14,
                },
                separator: divider,
                rim,
                text_inverse: D2D1_COLOR_F {
                    r: 0.08,
                    g: 0.09,
                    b: 0.12,
                    a: 1.0,
                },
                bg_primary: bg,
                bg_secondary: sidebar,
                popover_bg: surface_glass,
                text_secondary: muted,
                divider,
                accent_hover,
                accent_active,
                accent_text,
                focus_ring,
                control_pressed: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.16,
                },
                disabled_bg: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.04,
                },
                disabled_text: D2D1_COLOR_F {
                    r: 0.62,
                    g: 0.66,
                    b: 0.74,
                    a: 0.68,
                },
                shadow_color: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: effects.shadow_opacity,
                },
                specular_top: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: (0.155 * border_scale).clamp(0.05, 0.42),
                },
                specular_bottom: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: (0.035 * border_scale).clamp(0.012, 0.16),
                },
                card_top: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.082,
                },
                pill_glass_bg: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.085,
                },
                pill_glass_border: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: (0.11 * border_scale).clamp(0.04, 0.28),
                },
                sidebar_backdrop: D2D1_COLOR_F {
                    r: 0.062,
                    g: 0.072,
                    b: 0.094,
                    a: (bg_alpha - 0.06).clamp(0.36, 0.98),
                },
                inset_group_bg: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.048,
                },
                inset_group_top: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.075,
                },
                hairline_divider: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: (0.065 * border_scale).clamp(0.025, 0.20),
                },
                seg_track_bg: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.28,
                },
                seg_pill_bg: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.145,
                },
                seg_pill_top: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.22,
                },
                danger_glass_bg: D2D1_COLOR_F {
                    r: 0.94,
                    g: 0.25,
                    b: 0.28,
                    a: 0.14,
                },
                danger_glass_hover: D2D1_COLOR_F {
                    r: 0.94,
                    g: 0.25,
                    b: 0.28,
                    a: 0.26,
                },
                danger_glass_border: D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.36,
                    b: 0.38,
                    a: 0.34,
                },
                danger_text: D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.48,
                    b: 0.49,
                    a: 1.0,
                },
                radius_window: radii.window,
                radius_card: radii.card,
                radius_button: radii.control,
                radius_popover: radii.popover,
                radius_row: radii.md,
                radius_pill: radii.md,
                row_height: 32.0,
                padding: 14.0,
                spacing: 8.0,
                density_scale,
                text_scale,
                typography,
                space,
                metrics,
                radii,
                effects,
                motion,
            }
        } else {
            let bg = D2D1_COLOR_F {
                r: 0.95,
                g: 0.96,
                b: 0.98,
                a: bg_alpha,
            };
            let sidebar = D2D1_COLOR_F {
                r: 0.90,
                g: 0.915,
                b: 0.945,
                a: (bg_alpha - 0.04).clamp(0.48, 0.98),
            };
            let surface_glass = D2D1_COLOR_F {
                r: 0.95,
                g: 0.965,
                b: 0.99,
                a: glass_alpha,
            };
            let surface_elevated = D2D1_COLOR_F {
                r: 0.98,
                g: 0.99,
                b: 1.0,
                a: elevated_alpha,
            };
            let border = D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: (0.095 * border_scale).clamp(0.03, 0.32),
            };
            let divider = D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: (0.075 * border_scale).clamp(0.025, 0.24),
            };
            let rim = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: (0.34 * border_scale).clamp(0.12, 0.65),
            };
            let muted = D2D1_COLOR_F {
                r: 0.36,
                g: 0.39,
                b: 0.45,
                a: 0.92,
            };
            let text = D2D1_COLOR_F {
                r: 0.10,
                g: 0.11,
                b: 0.14,
                a: 1.0,
            };

            Self {
                dark: false,
                bg,
                sidebar,
                card: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.045,
                },
                card_hover: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.08,
                },
                border,
                text,
                muted,
                accent,
                accent_soft,
                success: D2D1_COLOR_F {
                    r: 0.10,
                    g: 0.64,
                    b: 0.36,
                    a: 1.0,
                },
                warning: D2D1_COLOR_F {
                    r: 0.85,
                    g: 0.52,
                    b: 0.08,
                    a: 1.0,
                },
                danger: D2D1_COLOR_F {
                    r: 0.86,
                    g: 0.20,
                    b: 0.22,
                    a: 1.0,
                },
                surface_glass,
                surface_elevated,
                surface_hover: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.07,
                },
                surface_idle: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.09,
                },
                separator: divider,
                rim,
                text_inverse: D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.99,
                    b: 1.0,
                    a: 1.0,
                },
                bg_primary: bg,
                bg_secondary: sidebar,
                popover_bg: surface_glass,
                text_secondary: muted,
                divider,
                accent_hover,
                accent_active,
                accent_text,
                focus_ring,
                control_pressed: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.13,
                },
                disabled_bg: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.03,
                },
                disabled_text: D2D1_COLOR_F {
                    r: 0.32,
                    g: 0.35,
                    b: 0.42,
                    a: 0.66,
                },
                shadow_color: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: effects.shadow_opacity,
                },
                specular_top: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: (0.54 * border_scale).clamp(0.18, 0.82),
                },
                specular_bottom: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: (0.075 * border_scale).clamp(0.025, 0.24),
                },
                card_top: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.56,
                },
                pill_glass_bg: D2D1_COLOR_F {
                    r: 0.06,
                    g: 0.08,
                    b: 0.14,
                    a: 0.06,
                },
                pill_glass_border: D2D1_COLOR_F {
                    r: 0.06,
                    g: 0.08,
                    b: 0.14,
                    a: (0.10 * border_scale).clamp(0.035, 0.26),
                },
                sidebar_backdrop: D2D1_COLOR_F {
                    r: 0.875,
                    g: 0.892,
                    b: 0.928,
                    a: (bg_alpha - 0.05).clamp(0.46, 0.98),
                },
                inset_group_bg: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.62,
                },
                inset_group_top: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.82,
                },
                hairline_divider: D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: (0.06 * border_scale).clamp(0.025, 0.18),
                },
                seg_track_bg: D2D1_COLOR_F {
                    r: 0.06,
                    g: 0.08,
                    b: 0.14,
                    a: 0.075,
                },
                seg_pill_bg: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.88,
                },
                seg_pill_top: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.98,
                },
                danger_glass_bg: D2D1_COLOR_F {
                    r: 0.86,
                    g: 0.18,
                    b: 0.21,
                    a: 0.10,
                },
                danger_glass_hover: D2D1_COLOR_F {
                    r: 0.86,
                    g: 0.18,
                    b: 0.21,
                    a: 0.20,
                },
                danger_glass_border: D2D1_COLOR_F {
                    r: 0.86,
                    g: 0.18,
                    b: 0.21,
                    a: 0.28,
                },
                danger_text: D2D1_COLOR_F {
                    r: 0.64,
                    g: 0.08,
                    b: 0.11,
                    a: 1.0,
                },
                radius_window: radii.window,
                radius_card: radii.card,
                radius_button: radii.control,
                radius_popover: radii.popover,
                radius_row: radii.md,
                radius_pill: radii.md,
                row_height: 32.0,
                padding: 14.0,
                spacing: 8.0,
                density_scale,
                text_scale,
                typography,
                space,
                metrics,
                radii,
                effects,
                motion,
            }
        }
    }
}

/// Draws a 1.0 DIP rounded-rectangle specular border catching overhead light via a cached
/// vertical gradient (`tokens.specular_top` -> `tokens.specular_bottom`), plus a subtle
/// VisionOS optical inner refraction bevel and top-edge Fresnel glint when blur is enabled.
pub fn draw_specular_rim(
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
    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    let top_c = color_with_alpha(tokens.specular_top, a);
    let bot_c = color_with_alpha(tokens.specular_bottom, a);
    unsafe {
        if let Ok(grad) =
            surface.get_or_create_vertical_gradient(top_c, bot_c, rect.top, rect.bottom)
        {
            surface.d2d_ctx.DrawRoundedRectangle(&rr, &grad, 1.0, None);
        } else if let Ok(solid) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
            surface.d2d_ctx.DrawRoundedRectangle(&rr, &solid, 1.0, None);
        }

        if tokens.effects.blur_enabled && !tokens.effects.high_contrast {
            if h >= 18.0 && w >= 24.0 {
                let inner_rect = D2D_RECT_F {
                    left: rect.left + 1.0,
                    top: rect.top + 1.0,
                    right: rect.right - 1.0,
                    bottom: rect.bottom - 1.0,
                };
                let inner_r = (radius - 1.0).max(0.0);
                let (in_top, in_bot) = if tokens.dark {
                    (
                        D2D1_COLOR_F {
                            r: 0.92,
                            g: 0.97,
                            b: 1.0,
                            a: 0.13 * a,
                        },
                        D2D1_COLOR_F {
                            r: 0.68,
                            g: 0.85,
                            b: 1.0,
                            a: 0.04 * a,
                        },
                    )
                } else {
                    (
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.34 * a,
                        },
                        D2D1_COLOR_F {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.03 * a,
                        },
                    )
                };
                if let Ok(in_grad) = surface.get_or_create_vertical_gradient(
                    in_top,
                    in_bot,
                    inner_rect.top,
                    inner_rect.bottom,
                ) {
                    surface.d2d_ctx.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: inner_rect,
                            radiusX: inner_r,
                            radiusY: inner_r,
                        },
                        &in_grad,
                        0.75,
                        None,
                    );
                }
            }
            if w - radius * 2.0 >= 16.0 {
                let glint_a = (if tokens.dark { 0.24 } else { 0.52 }) * a;
                if let Ok(glint_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: glint_a,
                }) {
                    surface.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            x: rect.left + radius,
                            y: rect.top + 0.7,
                        },
                        D2D_POINT_2F {
                            x: rect.right - radius,
                            y: rect.top + 0.7,
                        },
                        &glint_b,
                        0.9,
                        None,
                    );
                }
            }
        }
    }
}

/// Draws a multi-layered macOS-style liquid-glass card with soft offset ambient shadow,
/// top-lit translucent gradient volume, and a 1.0 DIP vertical specular border.
pub fn draw_liquid_glass_card(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tokens: &DesignTokens,
    hovered: bool,
    pressed: bool,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.004 {
        return;
    }
    let ctx = &surface.d2d_ctx;
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    unsafe {
        // 1. Soft offset ambient elevation shadow (never zero-offset halo)
        let sh_alpha = tokens.effects.shadow_opacity * (if tokens.dark { 0.52 } else { 0.42 }) * a;
        if sh_alpha > 0.005 {
            if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: sh_alpha,
            }) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: rect.left - 0.5,
                            top: rect.top + 1.2,
                            right: rect.right + 0.5,
                            bottom: rect.bottom + 2.2,
                        },
                        radiusX: radius + 0.5,
                        radiusY: radius + 0.5,
                    },
                    &sh_b,
                );
            }
        }

        // 2. Layered vertical glass fill
        let (top_base, bot_base) = if pressed {
            (tokens.control_pressed, tokens.card_hover)
        } else if hovered {
            (
                D2D1_COLOR_F {
                    a: (tokens.card_top.a * 1.22).min(0.85),
                    ..tokens.card_top
                },
                tokens.card_hover,
            )
        } else {
            (tokens.card_top, tokens.card)
        };
        let top_c = color_with_alpha(top_base, a);
        let bot_c = color_with_alpha(bot_base, a);
        if let Ok(grad_b) =
            surface.get_or_create_vertical_gradient(top_c, bot_c, rect.top, rect.bottom)
        {
            ctx.FillRoundedRectangle(&rr, &grad_b);
        } else if let Ok(fill_b) = surface.get_or_create_brush(bot_c) {
            ctx.FillRoundedRectangle(&rr, &fill_b);
        }
    }

    // 3. Delicate 1.0 DIP vertical-gradient specular edge (lighter at rest, crisper on hover)
    let rim_a = if hovered || pressed {
        0.90 * a
    } else {
        0.68 * a
    };
    draw_specular_rim(surface, rect, radius, tokens, rim_a);
}

/// Computes `(track_color, fill_color, num_color, ring_color)` for [`draw_glass_pill_slider_state`],
/// maintaining WCAG AA contrast (`>= 4.5:1`) on the numeric label even when `enabled` is `false`.
pub fn pill_slider_palette(
    tokens: &DesignTokens,
    enabled: bool,
    alpha: f32,
) -> (D2D1_COLOR_F, D2D1_COLOR_F, D2D1_COLOR_F, D2D1_COLOR_F) {
    let a = alpha.clamp(0.0, 1.0);
    if enabled {
        let track_c = color_with_alpha(tokens.surface_idle, a);
        let fill_c = if tokens.dark {
            D2D1_COLOR_F {
                r: 0.97,
                g: 0.98,
                b: 1.0,
                a: 0.96 * a,
            }
        } else {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.98 * a,
            }
        };
        let num_c = D2D1_COLOR_F {
            r: 0.14,
            g: 0.16,
            b: 0.22,
            a: 0.96 * a,
        };
        let ring_c = D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: if tokens.dark { 0.18 * a } else { 0.22 * a },
        };
        (track_c, fill_c, num_c, ring_c)
    } else if tokens.dark {
        let track_c = color_with_alpha(tokens.surface_idle, 0.72 * a);
        let fill_c = D2D1_COLOR_F {
            r: 0.25,
            g: 0.28,
            b: 0.36,
            a: 0.86 * a,
        };
        let num_c = D2D1_COLOR_F {
            r: 0.91,
            g: 0.94,
            b: 0.99,
            a: 0.92 * a,
        };
        let ring_c = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.14 * a,
        };
        (track_c, fill_c, num_c, ring_c)
    } else {
        let track_c = color_with_alpha(tokens.surface_idle, 0.78 * a);
        let fill_c = D2D1_COLOR_F {
            r: 0.80,
            g: 0.83,
            b: 0.88,
            a: 0.88 * a,
        };
        let num_c = D2D1_COLOR_F {
            r: 0.13,
            g: 0.15,
            b: 0.21,
            a: 0.90 * a,
        };
        let ring_c = D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.15 * a,
        };
        (track_c, fill_c, num_c, ring_c)
    }
}

/// Draws a full-height Apple-style frosted pill slider with numeric percentage label inside the thumb track.
pub fn draw_glass_pill_slider(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    value: f32,
    tokens: &DesignTokens,
    alpha: f32,
) {
    draw_glass_pill_slider_state(surface, rect, value, true, tokens, alpha);
}

/// Draws a full-height Apple-style frosted pill slider with explicit `enabled` state so disabled
/// sliders (e.g. non-DDC external monitor brightness) preserve crisp WCAG AA label contrast.
pub fn draw_glass_pill_slider_state(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    value: f32,
    enabled: bool,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let ctx = &surface.d2d_ctx;
    let a = alpha.clamp(0.0, 1.0);
    let v = value.clamp(0.0, 1.0);
    let w = (rect.right - rect.left).max(1.0);
    let h = (rect.bottom - rect.top).max(1.0);
    let r = h * 0.5;
    unsafe {
        let (track_c, fill_c, num_c, ring_c) = pill_slider_palette(tokens, enabled, a);

        let Ok(track_b) = surface.get_or_create_brush(track_c) else {
            return;
        };
        let Ok(fill_b) = surface.get_or_create_brush(fill_c) else {
            return;
        };
        let Ok(num_b) = surface.get_or_create_brush(num_c) else {
            return;
        };
        let Ok(ring_b) = surface.get_or_create_brush(ring_c) else {
            return;
        };
        let Ok(font_num) =
            surface.create_medium_font(tokens.typography.numeric.clamp(10.5, 14.0), false)
        else {
            return;
        };

        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: r,
                radiusY: r,
            },
            &track_b,
        );
        if !tokens.dark || !enabled {
            ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: r,
                    radiusY: r,
                },
                &ring_b,
                0.8,
                None,
            );
        }

        let min_fill = h.max(28.0).min(w);
        let fill_w = (min_fill + (w - min_fill) * v).clamp(min_fill, w);
        let fill_rect = D2D_RECT_F {
            left: rect.left,
            top: rect.top,
            right: rect.left + fill_w,
            bottom: rect.bottom,
        };
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: fill_rect,
                radiusX: r,
                radiusY: r,
            },
            &fill_b,
        );

        if enabled {
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: fill_rect.right - r,
                        y: rect.top + r,
                    },
                    radiusX: (r - 0.5).max(0.5),
                    radiusY: (r - 0.5).max(0.5),
                },
                &ring_b,
                1.0,
                None,
            );
        } else {
            ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: fill_rect,
                    radiusX: r,
                    radiusY: r,
                },
                &ring_b,
                0.85,
                None,
            );
        }

        let pct = format!("{}", (v * 100.0).round() as i32);
        let pw: Vec<u16> = pct.encode_utf16().collect();
        ctx.DrawText(
            &pw,
            &font_num,
            &D2D_RECT_F {
                left: rect.left + 10.0,
                top: rect.top,
                right: (rect.left + 46.0).min(rect.right),
                bottom: rect.bottom,
            },
            &num_b,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

/// Draws a minimalist warm-tinted pill slider for Night Light color temperature (no duplicate inner number).
pub fn draw_glass_warmth_slider(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    value: f32,
    active: bool,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let ctx = &surface.d2d_ctx;
    let a = alpha.clamp(0.0, 1.0);
    let v = value.clamp(0.0, 1.0);
    let w = (rect.right - rect.left).max(1.0);
    let h = (rect.bottom - rect.top).max(1.0);
    let r = h * 0.5;
    unsafe {
        let track_c = color_with_alpha(tokens.surface_idle, a);
        let fill_c = if active {
            // Interpolate from soft warm cream (low warmth) to rich sunset amber (high warmth)
            D2D1_COLOR_F {
                r: 0.99,
                g: (0.86 - 0.34 * v).clamp(0.45, 0.92),
                b: (0.62 - 0.44 * v).clamp(0.14, 0.70),
                a: 0.96 * a,
            }
        } else {
            D2D1_COLOR_F {
                r: 0.72,
                g: 0.68,
                b: 0.62,
                a: if tokens.dark { 0.45 * a } else { 0.55 * a },
            }
        };
        let knob_c = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: if active { 0.98 * a } else { 0.78 * a },
        };
        let ring_c = D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: if tokens.dark { 0.20 * a } else { 0.24 * a },
        };

        let Ok(track_b) = surface.get_or_create_brush(track_c) else {
            return;
        };
        let Ok(fill_b) = surface.get_or_create_brush(fill_c) else {
            return;
        };
        let Ok(knob_b) = surface.get_or_create_brush(knob_c) else {
            return;
        };
        let Ok(ring_b) = surface.get_or_create_brush(ring_c) else {
            return;
        };

        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: r,
                radiusY: r,
            },
            &track_b,
        );
        if !tokens.dark {
            ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: r,
                    radiusY: r,
                },
                &ring_b,
                0.8,
                None,
            );
        }

        let min_fill = h.max(24.0).min(w);
        let fill_w = (min_fill + (w - min_fill) * v).clamp(min_fill, w);
        let fill_rect = D2D_RECT_F {
            left: rect.left,
            top: rect.top,
            right: rect.left + fill_w,
            bottom: rect.bottom,
        };
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: fill_rect,
                radiusX: r,
                radiusY: r,
            },
            &fill_b,
        );

        let knob_r = (r - 2.2).max(2.0);
        let knob_cx = fill_rect.right - r;
        let knob_cy = rect.top + r;
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: knob_cx,
                    y: knob_cy,
                },
                radiusX: knob_r,
                radiusY: knob_r,
            },
            &knob_b,
        );
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: knob_cx,
                    y: knob_cy,
                },
                radiusX: knob_r,
                radiusY: knob_r,
            },
            &ring_b,
            0.9,
            None,
        );
    }
}

/// Draws a unified Apple-style frosted volume/mixer slider (clean frosted track + crisp white
/// fill pill + circular thumb) used consistently across Master, System Sounds, and app mixers.
pub fn draw_glass_compact_slider(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    value: f32,
    muted: bool,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let ctx = &surface.d2d_ctx;
    let a = alpha.clamp(0.0, 1.0);
    let v = if muted { 0.0 } else { value.clamp(0.0, 1.0) };
    let w = (rect.right - rect.left).max(1.0);
    let h = (rect.bottom - rect.top).max(1.0);
    let r = h * 0.5;
    unsafe {
        let track_c = if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.125 * a,
            }
        } else {
            D2D1_COLOR_F {
                r: 0.04,
                g: 0.06,
                b: 0.12,
                a: 0.095 * a,
            }
        };
        let fill_c = if muted {
            color_with_alpha(tokens.muted, 0.45 * a)
        } else if tokens.dark {
            D2D1_COLOR_F {
                r: 0.96,
                g: 0.97,
                b: 1.0,
                a: 0.92 * a,
            }
        } else {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.97 * a,
            }
        };
        let knob_c = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: if muted { 0.72 * a } else { 0.99 * a },
        };
        let ring_c = D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: if tokens.dark { 0.16 * a } else { 0.18 * a },
        };

        let Ok(track_b) = surface.get_or_create_brush(track_c) else {
            return;
        };
        let Ok(fill_b) = surface.get_or_create_brush(fill_c) else {
            return;
        };
        let Ok(knob_b) = surface.get_or_create_brush(knob_c) else {
            return;
        };
        let Ok(ring_b) = surface.get_or_create_brush(ring_c) else {
            return;
        };

        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: r,
                radiusY: r,
            },
            &track_b,
        );
        if !tokens.dark {
            ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: r,
                    radiusY: r,
                },
                &ring_b,
                0.7,
                None,
            );
        }
        let min_fill = h.min(w);
        let fill_w = (min_fill + (w - min_fill) * v).clamp(min_fill, w);
        let fill_rect = D2D_RECT_F {
            left: rect.left,
            top: rect.top,
            right: rect.left + fill_w,
            bottom: rect.bottom,
        };
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: fill_rect,
                radiusX: r,
                radiusY: r,
            },
            &fill_b,
        );
        let knob_r = (r - 1.5).max(3.5);
        let knob_pt = D2D_POINT_2F {
            x: fill_rect.right - r,
            y: rect.top + r,
        };
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: knob_pt,
                radiusX: knob_r,
                radiusY: knob_r,
            },
            &knob_b,
        );
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: knob_pt,
                radiusX: knob_r,
                radiusY: knob_r,
            },
            &ring_b,
            0.75,
            None,
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkyTone {
    ClearDay,
    ClearNight,
    PartlyCloudy,
    Cloudy,
    Rain,
    Snow,
    Storm,
    Fog,
}

impl SkyTone {
    pub const ALL: &'static [SkyTone] = &[
        SkyTone::ClearDay,
        SkyTone::ClearNight,
        SkyTone::PartlyCloudy,
        SkyTone::Cloudy,
        SkyTone::Rain,
        SkyTone::Snow,
        SkyTone::Storm,
        SkyTone::Fog,
    ];
}

pub const WEATHER_SUN: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.98,
    g: 0.78,
    b: 0.22,
    a: 1.0,
};

pub const WEATHER_BOLT: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.98,
    g: 0.76,
    b: 0.18,
    a: 1.0,
};

pub const WEATHER_RAIN: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.40,
    g: 0.72,
    b: 1.0,
    a: 1.0,
};

/// Returns `(top, bottom)` gradient colors for a macOS Weather-style sky card.
pub fn sky_gradient(tone: SkyTone) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    let c = |r, g, b| D2D1_COLOR_F { r, g, b, a: 1.0 };
    match tone {
        SkyTone::ClearDay => (c(0.16, 0.45, 0.86), c(0.28, 0.54, 0.88)),
        SkyTone::ClearNight => (c(0.05, 0.09, 0.22), c(0.14, 0.20, 0.40)),
        SkyTone::PartlyCloudy => (c(0.22, 0.44, 0.76), c(0.36, 0.52, 0.76)),
        SkyTone::Cloudy => (c(0.30, 0.37, 0.48), c(0.42, 0.49, 0.60)),
        SkyTone::Rain => (c(0.22, 0.29, 0.40), c(0.34, 0.42, 0.54)),
        SkyTone::Snow => (c(0.30, 0.40, 0.55), c(0.40, 0.50, 0.64)),
        SkyTone::Storm => (c(0.15, 0.16, 0.26), c(0.29, 0.30, 0.44)),
        SkyTone::Fog => (c(0.33, 0.38, 0.45), c(0.43, 0.48, 0.55)),
    }
}

/// Maps a temperature in Celsius to the Apple Weather spectrum color (cool indigo -> cyan -> mint -> amber -> orange -> red).
pub fn temperature_color(celsius: f32) -> D2D1_COLOR_F {
    const STOPS: [(f32, [f32; 3]); 6] = [
        (-15.0, [0.36, 0.48, 0.98]),
        (-5.0, [0.30, 0.70, 1.0]),
        (5.0, [0.35, 0.85, 0.75]),
        (15.0, [0.98, 0.84, 0.30]),
        (25.0, [1.0, 0.58, 0.22]),
        (35.0, [0.98, 0.30, 0.25]),
    ];
    if !celsius.is_finite() {
        let s = STOPS[2].1;
        return D2D1_COLOR_F {
            r: s[0],
            g: s[1],
            b: s[2],
            a: 1.0,
        };
    }
    if celsius <= STOPS[0].0 {
        let s = STOPS[0].1;
        return D2D1_COLOR_F {
            r: s[0],
            g: s[1],
            b: s[2],
            a: 1.0,
        };
    }
    for w in STOPS.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if celsius <= t1 {
            let f = ((celsius - t0) / (t1 - t0)).clamp(0.0, 1.0);
            return D2D1_COLOR_F {
                r: c0[0] + (c1[0] - c0[0]) * f,
                g: c0[1] + (c1[1] - c0[1]) * f,
                b: c0[2] + (c1[2] - c0[2]) * f,
                a: 1.0,
            };
        }
    }
    let s = STOPS[STOPS.len() - 1].1;
    D2D1_COLOR_F {
        r: s[0],
        g: s[1],
        b: s[2],
        a: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_core::UiDensity;

    #[test]
    fn design_tokens_preserve_layout_defaults_and_alpha_scaling() {
        let mut cfg = ThemeConfig::default();
        cfg.dark_mode = true;
        let dark_tokens = DesignTokens::from_theme(&cfg);
        assert!(dark_tokens.dark);
        assert_eq!(dark_tokens.radius_popover, 16.0);
        assert_eq!(dark_tokens.radius_row, 9.0);
        assert_eq!(dark_tokens.radius_pill, 9.0);
        assert_eq!(dark_tokens.row_height, 32.0);
        assert_eq!(dark_tokens.padding, 14.0);
        assert_eq!(dark_tokens.spacing, 8.0);

        cfg.dark_mode = false;
        let light_tokens = DesignTokens::from_theme(&cfg);
        assert!(!light_tokens.dark);
        assert!(light_tokens.surface_glass.r > 0.9);
        assert!(light_tokens.text_inverse.r > 0.9);

        let c = D2D1_COLOR_F {
            r: 0.2,
            g: 0.4,
            b: 0.6,
            a: 0.5,
        };
        let scaled = color_with_alpha(c, 0.5);
        assert!((scaled.a - 0.25).abs() < 1e-6);
        assert_eq!(color_with_alpha(c, 3.0).a, 1.0);
        assert_eq!(color_with_alpha(c, -1.0).a, 0.0);
    }

    #[test]
    fn system_theme_mode_tracks_os_dark_flag() {
        let mut cfg = ThemeConfig::default();
        cfg.mode = Some(ThemeMode::System);
        cfg.dark_mode = false;
        let t_dark = DesignTokens::from_theme_with_system(
            &cfg,
            &AnimationConfig::default(),
            true,
            false,
            false,
        );
        let t_light = DesignTokens::from_theme_with_system(
            &cfg,
            &AnimationConfig::default(),
            false,
            false,
            false,
        );
        assert!(t_dark.dark);
        assert!(!t_light.dark);
    }

    #[test]
    fn contrasting_text_meets_wcag_aa_across_all_accent_presets() {
        for preset in ACCENT_PRESETS {
            let bg = color_from_rgba(preset.rgba, Some(1.0));
            let fg = contrasting_text_on(bg);
            let ratio = contrast_ratio(bg, fg);
            assert!(
                ratio >= 4.5,
                "accent '{}' achieved insufficient WCAG contrast ratio {ratio:.2}",
                preset.name
            );
            if preset.name == "Ocean Blue" {
                assert!(
                    fg.r > 0.9 && fg.g > 0.9 && fg.b > 0.9,
                    "Ocean Blue should select light/white ink for primary buttons, got {fg:?}"
                );
            }
        }
    }

    #[test]
    fn glass_opacity_border_opacity_text_scale_and_density_propagate() {
        let mut low_cfg = ThemeConfig::default();
        low_cfg.glass_opacity = 0.20;
        low_cfg.border_opacity = 0.10;
        low_cfg.text_scale = 0.90;
        low_cfg.ui_density = UiDensity::Compact;

        let mut high_cfg = ThemeConfig::default();
        high_cfg.glass_opacity = 0.92;
        high_cfg.border_opacity = 0.50;
        high_cfg.text_scale = 1.20;
        high_cfg.ui_density = UiDensity::Spacious;

        let low = DesignTokens::from_theme(&low_cfg);
        let high = DesignTokens::from_theme(&high_cfg);

        assert!(high.surface_glass.a > low.surface_glass.a);
        assert!(high.border.a > low.border.a);
        assert!(high.divider.a > low.divider.a);
        assert!(high.typography.body > low.typography.body);
        assert!(high.metrics.row_height > low.metrics.row_height);

        // Disabling blur raises surface opacity so glass remains legible without backdrop blur.
        let mut no_blur = low_cfg.clone();
        no_blur.blur_enabled = false;
        let solid = DesignTokens::from_theme(&no_blur);
        assert!(solid.surface_glass.a >= 0.95);
        assert_eq!(solid.effects.blur_sigma, 0.0);
        assert!(high.specular_top.a > high.specular_bottom.a);
    }

    #[test]
    fn pill_slider_label_meets_wcag_aa_when_enabled_and_disabled_in_both_themes() {
        let blend_over = |fg: D2D1_COLOR_F, bg: D2D1_COLOR_F| -> D2D1_COLOR_F {
            let a = fg.a.clamp(0.0, 1.0);
            D2D1_COLOR_F {
                r: fg.r * a + bg.r * (1.0 - a),
                g: fg.g * a + bg.g * (1.0 - a),
                b: fg.b * a + bg.b * (1.0 - a),
                a: 1.0,
            }
        };
        for dark in [true, false] {
            let mut cfg = ThemeConfig::default();
            cfg.dark_mode = dark;
            let tokens = DesignTokens::from_theme(&cfg);
            let base = D2D1_COLOR_F {
                a: 1.0,
                ..tokens.surface_glass
            };
            for enabled in [true, false] {
                let (_, fill, num, _) = pill_slider_palette(&tokens, enabled, 1.0);
                let comp_fill = blend_over(fill, base);
                let comp_num = blend_over(num, comp_fill);
                let ratio = contrast_ratio(comp_fill, comp_num);
                assert!(
                    ratio >= 4.5,
                    "pill slider (dark={dark}, enabled={enabled}) failed WCAG AA: {ratio:.2}"
                );
            }
        }
    }

    #[test]
    fn danger_glass_button_text_meets_wcag_aa_in_both_themes() {
        let blend_over = |fg: D2D1_COLOR_F, bg: D2D1_COLOR_F| -> D2D1_COLOR_F {
            let a = fg.a.clamp(0.0, 1.0);
            D2D1_COLOR_F {
                r: fg.r * a + bg.r * (1.0 - a),
                g: fg.g * a + bg.g * (1.0 - a),
                b: fg.b * a + bg.b * (1.0 - a),
                a: 1.0,
            }
        };
        for dark in [true, false] {
            let mut cfg = ThemeConfig::default();
            cfg.dark_mode = dark;
            let tokens = DesignTokens::from_theme(&cfg);
            let base = D2D1_COLOR_F {
                a: 1.0,
                ..tokens.bg_primary
            };
            for btn_bg in [tokens.danger_glass_bg, tokens.danger_glass_hover] {
                let comp_bg = blend_over(btn_bg, base);
                let ratio = contrast_ratio(comp_bg, tokens.danger_text);
                assert!(
                    ratio >= 4.5,
                    "danger glass button (dark={dark}) failed WCAG AA: {ratio:.2}"
                );
            }
        }
    }

    #[test]
    fn sky_gradients_meet_large_text_contrast_against_white() {
        let white = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };
        for &tone in SkyTone::ALL {
            let (top, bot) = sky_gradient(tone);
            let cr_top = contrast_ratio(white, top);
            let cr_bot = contrast_ratio(white, bot);
            assert!(
                cr_top >= 3.0,
                "SkyTone::{tone:?} top contrast too low: {cr_top:.2}"
            );
            assert!(
                cr_bot >= 3.0,
                "SkyTone::{tone:?} bottom contrast too low: {cr_bot:.2}"
            );
        }
        let nan_col = temperature_color(f32::NAN);
        let five_col = temperature_color(5.0);
        assert!((nan_col.r - five_col.r).abs() < 1e-5);
        assert!((nan_col.g - five_col.g).abs() < 1e-5);
        assert!((nan_col.b - five_col.b).abs() < 1e-5);
    }

    #[test]
    fn ecosystem_corner_presets_scale_radii_consistently_and_concentric() {
        let mut cfg = ThemeConfig::default();
        cfg.set_corner_preset(glass_core::CornerPreset::Sharp);
        let sharp = DesignTokens::from_theme(&cfg);
        cfg.set_corner_preset(glass_core::CornerPreset::MacOS);
        let macos = DesignTokens::from_theme(&cfg);
        cfg.set_corner_preset(glass_core::CornerPreset::Liquid);
        let liquid = DesignTokens::from_theme(&cfg);

        assert!(sharp.radii.window < macos.radii.window);
        assert!(macos.radii.window < liquid.radii.window);
        assert_eq!(sharp.radius_popover, sharp.radii.popover);
        assert_eq!(liquid.radius_card, liquid.radii.card);
        assert_eq!(macos.radii.inner(22.0, 10.0), 12.0);
        assert_eq!(macos.radii.for_dock(false, 14.0, 64.0), 14.0);
        assert_eq!(sharp.radii.for_dock(true, 14.0, 64.0), 12.0);
    }

    #[test]
    fn reduced_transparency_and_high_contrast_tokens_enforce_solid_wcag_aa_surfaces() {
        let mut cfg = ThemeConfig::default();
        cfg.blur_enabled = true;
        cfg.glass_opacity = 0.35;
        let anim = AnimationConfig::default();

        let rt = DesignTokens::from_theme_with_accessibility(
            &cfg,
            &anim,
            true,
            false,
            false,
            SystemAccessibilityPrefs {
                high_contrast: false,
                reduced_transparency: true,
                hc_palette: None,
            },
        );
        assert!(rt.effects.reduced_transparency);
        assert!(!rt.effects.high_contrast);
        assert!(!rt.effects.blur_enabled);
        assert_eq!(rt.effects.blur_sigma, 0.0);
        assert!(rt.bg.a >= 0.98);
        assert!(rt.surface_glass.a >= 0.97);

        for pal in [
            HighContrastPalette::default_dark(),
            HighContrastPalette::default_light(),
        ] {
            let hc = DesignTokens::from_theme_with_accessibility(
                &cfg,
                &anim,
                true,
                false,
                false,
                SystemAccessibilityPrefs {
                    high_contrast: true,
                    reduced_transparency: false,
                    hc_palette: Some(pal),
                },
            );
            assert!(hc.effects.high_contrast);
            assert!(hc.effects.reduced_transparency);
            assert!(!hc.effects.blur_enabled);
            assert_eq!(hc.bg.a, 1.0);
            assert_eq!(hc.popover_bg.a, 1.0);
            assert!(hc.border.a >= 0.90);
            assert!(hc.effects.focus_ring_width >= 2.0);
            assert!(contrast_ratio(hc.bg, hc.text) >= 4.5);
            assert!(contrast_ratio(hc.accent, hc.accent_text) >= 4.5);
            assert!(contrast_ratio(hc.bg, hc.muted) >= 4.5);
        }
    }

    #[test]
    fn low_glass_opacity_is_genuinely_translucent_and_primary_accents_use_white_ink() {
        let mut cfg = ThemeConfig::default();
        cfg.blur_enabled = true;
        cfg.dark_mode = true;
        cfg.glass_opacity = 0.15;
        let dark_tok = DesignTokens::from_theme(&cfg);
        assert!(dark_tok.bg.a <= 0.58, "got dark bg.a={}", dark_tok.bg.a);
        assert!(
            dark_tok.sidebar_backdrop.a <= 0.52,
            "got dark sidebar_backdrop.a={}",
            dark_tok.sidebar_backdrop.a
        );

        cfg.dark_mode = false;
        let light_tok = DesignTokens::from_theme(&cfg);
        assert!(light_tok.bg.a <= 0.58, "got light bg.a={}", light_tok.bg.a);
        assert!(
            light_tok.sidebar_backdrop.a <= 0.52,
            "got light sidebar_backdrop.a={}",
            light_tok.sidebar_backdrop.a
        );

        for name in ["Ocean Blue", "Violet", "Rose", "Coral", "Graphite"] {
            let preset = ACCENT_PRESETS
                .iter()
                .find(|p| p.name == name)
                .expect("preset exists");
            cfg.accent_color = preset.rgba;
            let tok = DesignTokens::from_theme(&cfg);
            assert!(
                tok.accent_text.r > 0.9 && tok.accent_text.g > 0.9 && tok.accent_text.b > 0.9,
                "preset {name} should use crisp white text, got {:?}",
                tok.accent_text
            );
            let cr = contrast_ratio(tok.accent, tok.accent_text);
            assert!(cr >= 4.5, "preset {name} contrast too low: {cr:.2}");
        }
    }
}
