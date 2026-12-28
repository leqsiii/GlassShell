//! Unified GlassShell Design System tokens, accent presets, contrast helpers, and theme helpers.

use crate::motion::MotionTokens;
use crate::surface::GfxSurface;
use glass_core::design::{
    CATCHLIGHT_DARK_ALPHA, CATCHLIGHT_LIGHT_ALPHA, SHEEN_ACCENT_ALPHA, SHEEN_DARK_ALPHA,
    SHEEN_LIGHT_ALPHA, SHEEN_REACH_DIP, SHEEN_REACH_RATIO,
};
use glass_core::{
    AccentPalette, AnimationConfig, ChromaticEdgeMode, DockGlintStyle, GlassPreset,
    SemanticBadgeTone, SurfaceRole, ThemeConfig, ThemeMode, DARK_BASE_RGB, HAIRLINE_DARK_ALPHA,
    HAIRLINE_LIGHT_ALPHA, LIGHT_BASE_RGB, LIGHT_INK_RGB, ROSE_PINK_RGB, SPLIT_DARK_ALPHA,
    SPLIT_LIGHT_ALPHA,
};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;

/// Canonical 1.0 DIP hairline colors (`DESIGN.md` §2).
pub const HAIRLINE_DARK: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: HAIRLINE_DARK_ALPHA,
};
pub const HAIRLINE_LIGHT: D2D1_COLOR_F = D2D1_COLOR_F {
    r: LIGHT_INK_RGB[0] as f32 / 255.0,
    g: LIGHT_INK_RGB[1] as f32 / 255.0,
    b: LIGHT_INK_RGB[2] as f32 / 255.0,
    a: HAIRLINE_LIGHT_ALPHA,
};
pub const SPLIT_DARK: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: SPLIT_DARK_ALPHA,
};
pub const SPLIT_LIGHT: D2D1_COLOR_F = D2D1_COLOR_F {
    r: LIGHT_INK_RGB[0] as f32 / 255.0,
    g: LIGHT_INK_RGB[1] as f32 / 255.0,
    b: LIGHT_INK_RGB[2] as f32 / 255.0,
    a: SPLIT_LIGHT_ALPHA,
};

#[derive(Debug, Clone, Copy)]
pub struct AccentPreset {
    pub name: &'static str,
    pub rgba: [f32; 4],
}

pub const ACCENT_PRESETS: &[AccentPreset] = &[
    AccentPreset {
        name: "Malina",
        rgba: [0.84, 0.12, 0.41, 1.0],
    },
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
        rgba: [
            ROSE_PINK_RGB[0] as f32 / 255.0,
            ROSE_PINK_RGB[1] as f32 / 255.0,
            ROSE_PINK_RGB[2] as f32 / 255.0,
            1.0,
        ],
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
        ThemeMode::Schedule => cfg.dark_mode,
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

/// Computes WCAG 2.1 relative luminance in `[0.0, 1.0]`.
pub fn relative_luminance(c: D2D1_COLOR_F) -> f32 {
    glass_core::wcag_relative_luminance([c.r, c.g, c.b, c.a])
}

/// Computes WCAG 2.1 contrast ratio in `[1.0, 21.0]`.
pub fn contrast_ratio(a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> f32 {
    glass_core::wcag_contrast_ratio([a.r, a.g, a.b, a.a], [b.r, b.g, b.b, b.a])
}

/// Selects high-contrast ink (`#0C0E12`) or white (`#FFFFFF`) foreground text for an arbitrary solid surface color.
pub fn contrasting_text_on(bg: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let dark_ink = D2D1_COLOR_F {
        r: LIGHT_INK_RGB[0] as f32 / 255.0,
        g: LIGHT_INK_RGB[1] as f32 / 255.0,
        b: LIGHT_INK_RGB[2] as f32 / 255.0,
        a: 1.0,
    };
    let light_ink = D2D1_COLOR_F {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    if contrast_ratio(bg, dark_ink) > contrast_ratio(bg, light_ink) {
        dark_ink
    } else {
        light_ink
    }
}

#[inline]
fn tint_rgb(base: [f32; 3], accent: D2D1_COLOR_F, strength: f32) -> (f32, f32, f32) {
    let s = if strength.is_finite() {
        strength.clamp(0.0, 0.15)
    } else {
        0.0
    };
    (
        (base[0] * (1.0 - s) + accent.r * s).clamp(0.0, 1.0),
        (base[1] * (1.0 - s) + accent.g * s).clamp(0.0, 1.0),
        (base[2] * (1.0 - s) + accent.b * s).clamp(0.0, 1.0),
    )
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
    pub title: f32,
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
        (outer - inset)
            .max(glass_core::R_KEYCAP)
            .min(outer.max(2.0))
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
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SystemAccessibilityPrefs {
    pub high_contrast: bool,
    pub reduced_transparency: bool,
    pub hc_palette: Option<HighContrastPalette>,
    /// "Text size" of Windows: `1.0` is 100%.
    pub text_scale: f32,
}

impl Default for SystemAccessibilityPrefs {
    fn default() -> Self {
        Self {
            high_contrast: false,
            reduced_transparency: false,
            hc_palette: None,
            text_scale: 1.0,
        }
    }
}

impl SystemAccessibilityPrefs {
    /// Our own text size on top of the one of Windows, within what every layout can hold.
    pub fn effective_text_scale(&self, own: f32) -> f32 {
        (own * self.text_scale).clamp(0.85, 1.25)
    }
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
    /// What lies behind the window these tokens paint, when it was read at open time.
    pub backdrop: Option<glass_core::BackdropLuma>,
    /// The backdrop turned the theme's appearance around: the user's theme is `dark ^ flipped`.
    pub flipped: bool,
    /// Opaque neutral window without glass optics: see [`DesignTokens::solid_window`].
    pub solid: bool,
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
    pub chromatic_edge: ChromaticEdgeMode,
    pub glass_preset: GlassPreset,
    pub glass_tint_strength: f32,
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
        let text_scale = a11y.effective_text_scale(theme.text_scale);

        let glass_opacity = theme.glass_opacity.clamp(0.15, 0.98);
        let border_opacity = theme.border_opacity.clamp(0.05, 0.60);
        let reduced_transparency = a11y.reduced_transparency || a11y.high_contrast;
        let eff_reduced = reduced_effects || reduced_transparency;
        let blur_active = theme.blur_enabled && !eff_reduced;
        let op_t = ((glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
        let border_scale = (border_opacity / 0.26).clamp(0.25, 2.2);

        // Glass alpha comes only from `SurfaceRole`. A stored preset is honoured while it
        // still matches `glass_opacity`; a hand-tuned opacity drives the `Custom` curve.
        let preset = match theme.glass_preset.glass_opacity_value() {
            Some(v) if (v - glass_opacity).abs() < 0.005 => theme.glass_preset,
            _ => GlassPreset::Custom,
        };
        let role_alpha = |role: SurfaceRole| role.alpha(dark, preset, op_t);
        // Accessibility and blur-off fallbacks stay near-solid and bypass the roles.
        let surface_alpha = |role: SurfaceRole, reduced: f32, no_blur: f32| {
            if a11y.high_contrast {
                1.0
            } else if a11y.reduced_transparency {
                reduced
            } else if blur_active {
                role_alpha(role)
            } else {
                no_blur
            }
        };

        // Shell background (Top Bar, Island, flyouts). Windows take `window_glass` instead.
        let bg_alpha = surface_alpha(SurfaceRole::FloatingPopover, 0.99, 0.97);
        let glass_alpha = surface_alpha(SurfaceRole::FloatingPopover, 0.98, 0.96);
        // No dedicated "elevated" role: in dark the sidebar tier is the one step above popover
        // glass; light shell surfaces all share one clear glass.
        let elevated_role = if dark {
            SurfaceRole::WindowSidebar
        } else {
            SurfaceRole::FloatingPopover
        };
        let elevated_alpha = surface_alpha(elevated_role, 0.99, 0.98);

        let accent_pal = AccentPalette::from_normalized(
            [
                theme.accent_color[0],
                theme.accent_color[1],
                theme.accent_color[2],
            ],
            dark,
        );
        let accent = color_from_rgba(accent_pal.primary, Some(1.0));
        let accent_hover = color_from_rgba(accent_pal.hover, Some(1.0));
        let accent_active = color_from_rgba(accent_pal.pressed, Some(1.0));
        let accent_text = color_from_rgba(accent_pal.ink, Some(1.0));
        let accent_soft = color_from_rgba(accent_pal.soft_fill, None);
        let focus_ring = color_with_alpha(accent, 0.75);
        let glass_tint_strength = theme.effective_glass_tint_strength();
        let chromatic_edge = if a11y.high_contrast {
            ChromaticEdgeMode::Off
        } else {
            theme.chromatic_edge
        };

        let typography = TypographyTokens {
            display: (glass_core::T_DISPLAY * text_scale * 10.0).round() / 10.0,
            page_title: (glass_core::T_PAGE * text_scale * 10.0).round() / 10.0,
            title: (glass_core::T_TITLE * text_scale * 10.0).round() / 10.0,
            section_heading: (glass_core::T_BODY * text_scale * 10.0).round() / 10.0,
            body: (glass_core::T_BODY * text_scale * 10.0).round() / 10.0,
            secondary: (glass_core::T_SECONDARY * text_scale * 10.0).round() / 10.0,
            caption: (glass_core::T_CAPTION * text_scale * 10.0).round() / 10.0,
            numeric: (glass_core::T_BODY * text_scale * 10.0).round() / 10.0,
            badge: (glass_core::T_CAPTION * text_scale * 10.0).round() / 10.0,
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
            popover: (glass_core::R_POPOVER * r_scale).clamp(6.0, 30.0),
            window: (glass_core::R_WINDOW * r_scale).clamp(6.0, 28.0),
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
            focus_ring_width: if a11y.high_contrast { 2.5 } else { 2.0 },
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
                backdrop: None,
                flipped: false,
                solid: false,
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
                chromatic_edge: ChromaticEdgeMode::Off,
                glass_preset: theme.glass_preset,
                glass_tint_strength: 0.0,
            };
        }

        if dark {
            let dark_base = [
                DARK_BASE_RGB[0] as f32 / 255.0,
                DARK_BASE_RGB[1] as f32 / 255.0,
                DARK_BASE_RGB[2] as f32 / 255.0,
            ];
            let (br, bg_g, bb) = tint_rgb(dark_base, accent, glass_tint_strength);
            let (sr, sg, sb) = tint_rgb(
                [
                    (dark_base[0] - 0.016).max(0.0),
                    (dark_base[1] - 0.016).max(0.0),
                    (dark_base[2] - 0.016).max(0.0),
                ],
                accent,
                glass_tint_strength,
            );
            let (er, eg, eb) = tint_rgb(
                [
                    (dark_base[0] + 0.032).min(1.0),
                    (dark_base[1] + 0.032).min(1.0),
                    (dark_base[2] + 0.032).min(1.0),
                ],
                accent,
                glass_tint_strength,
            );
            let bg = D2D1_COLOR_F {
                r: br,
                g: bg_g,
                b: bb,
                a: bg_alpha,
            };
            let sidebar = D2D1_COLOR_F {
                r: sr,
                g: sg,
                b: sb,
                a: (bg_alpha - 0.04).clamp(0.38, 0.98),
            };
            let surface_glass = D2D1_COLOR_F {
                r: br,
                g: bg_g,
                b: bb,
                a: glass_alpha,
            };
            let surface_elevated = D2D1_COLOR_F {
                r: er,
                g: eg,
                b: eb,
                a: elevated_alpha,
            };
            let border = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: (0.075 * border_scale).clamp(0.025, 0.30),
            };
            let divider = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: (HAIRLINE_DARK_ALPHA * border_scale).clamp(0.025, 0.26),
            };
            let rim = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: (0.105 * border_scale).clamp(0.03, 0.36),
            };
            let muted = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.84,
            };
            let text = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.94,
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
                    r: LIGHT_INK_RGB[0] as f32 / 255.0,
                    g: LIGHT_INK_RGB[1] as f32 / 255.0,
                    b: LIGHT_INK_RGB[2] as f32 / 255.0,
                    a: 1.0,
                },
                bg_primary: bg,
                bg_secondary: sidebar,
                popover_bg: surface_glass,
                backdrop: None,
                flipped: false,
                solid: false,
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
                    r: sr,
                    g: sg,
                    b: sb,
                    a: (bg_alpha - 0.06).clamp(0.36, 0.98),
                },
                inset_group_bg: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.040,
                },
                inset_group_top: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.055,
                },
                hairline_divider: HAIRLINE_DARK,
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
                chromatic_edge,
                glass_preset: theme.glass_preset,
                glass_tint_strength,
            }
        } else {
            // Light shell glass; window sidebars fill through `window_glass`. Fallbacks keep the old
            // offset from `bg`.
            let sidebar_light_alpha = if blur_active {
                role_alpha(SurfaceRole::FloatingPopover)
            } else {
                (bg_alpha - 0.04).clamp(0.48, 0.98)
            };
            let light_base = [
                LIGHT_BASE_RGB[0] as f32 / 255.0,
                LIGHT_BASE_RGB[1] as f32 / 255.0,
                LIGHT_BASE_RGB[2] as f32 / 255.0,
            ];
            let ink_r = LIGHT_INK_RGB[0] as f32 / 255.0;
            let ink_g = LIGHT_INK_RGB[1] as f32 / 255.0;
            let ink_b = LIGHT_INK_RGB[2] as f32 / 255.0;
            let (lbr, lbg, lbb) = tint_rgb(light_base, accent, glass_tint_strength);
            let (lsr, lsg, lsb) = tint_rgb(
                [
                    (light_base[0] - 0.035).max(0.0),
                    (light_base[1] - 0.035).max(0.0),
                    (light_base[2] - 0.035).max(0.0),
                ],
                accent,
                glass_tint_strength,
            );
            let (ler, leg, leb) = tint_rgb(
                [
                    (light_base[0] + 0.025).min(1.0),
                    (light_base[1] + 0.025).min(1.0),
                    (light_base[2] + 0.025).min(1.0),
                ],
                accent,
                glass_tint_strength,
            );
            let bg = D2D1_COLOR_F {
                r: lbr,
                g: lbg,
                b: lbb,
                a: bg_alpha,
            };
            let sidebar = D2D1_COLOR_F {
                r: lsr,
                g: lsg,
                b: lsb,
                a: sidebar_light_alpha,
            };
            let surface_glass = D2D1_COLOR_F {
                r: lbr,
                g: lbg,
                b: lbb,
                a: glass_alpha,
            };
            let surface_elevated = D2D1_COLOR_F {
                r: ler,
                g: leg,
                b: leb,
                a: elevated_alpha,
            };
            let border = D2D1_COLOR_F {
                r: ink_r,
                g: ink_g,
                b: ink_b,
                a: (if blur_active { 0.08 } else { 0.095 } * border_scale).clamp(0.03, 0.32),
            };
            let divider = D2D1_COLOR_F {
                r: ink_r,
                g: ink_g,
                b: ink_b,
                a: (HAIRLINE_LIGHT_ALPHA * border_scale).clamp(0.025, 0.24),
            };
            let rim = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: (if blur_active { 0.60 } else { 0.34 } * border_scale).clamp(0.12, 0.80),
            };
            let muted = D2D1_COLOR_F {
                r: ink_r,
                g: ink_g,
                b: ink_b,
                a: if blur_active { 0.96 } else { 0.90 },
            };
            let text = D2D1_COLOR_F {
                r: ink_r,
                g: ink_g,
                b: ink_b,
                a: 0.96,
            };

            Self {
                dark: false,
                bg,
                sidebar,
                card: D2D1_COLOR_F {
                    r: if blur_active { 1.0 } else { 0.0 },
                    g: if blur_active { 1.0 } else { 0.0 },
                    b: if blur_active { 1.0 } else { 0.0 },
                    a: if blur_active { 0.24 } else { 0.045 },
                },
                card_hover: D2D1_COLOR_F {
                    r: if blur_active { 1.0 } else { 0.0 },
                    g: if blur_active { 1.0 } else { 0.0 },
                    b: if blur_active { 1.0 } else { 0.0 },
                    a: if blur_active { 0.36 } else { 0.08 },
                },
                border,
                text,
                muted,
                accent,
                accent_soft,
                // Deep tones: status text has to reach AA on light glass.
                success: D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 100.0 / 255.0,
                    b: 54.0 / 255.0,
                    a: 1.0,
                },
                // Amber darkened to burnt orange for the same reason.
                warning: D2D1_COLOR_F {
                    r: 128.0 / 255.0,
                    g: 71.0 / 255.0,
                    b: 0.0 / 255.0,
                    a: 1.0,
                },
                // Red, same rule.
                danger: D2D1_COLOR_F {
                    r: 176.0 / 255.0,
                    g: 30.0 / 255.0,
                    b: 40.0 / 255.0,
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
                backdrop: None,
                flipped: false,
                solid: false,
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
                    a: (if blur_active { 0.60 } else { 0.54 } * border_scale).clamp(0.18, 0.82),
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
                    a: if blur_active { 0.28 } else { 0.56 },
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
                    r: lsr,
                    g: lsg,
                    b: lsb,
                    a: sidebar_light_alpha,
                },
                inset_group_bg: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: if blur_active { 0.24 } else { 0.62 },
                },
                inset_group_top: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: if blur_active { 0.36 } else { 0.82 },
                },
                hairline_divider: HAIRLINE_LIGHT,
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
                chromatic_edge,
                glass_preset: theme.glass_preset,
                glass_tint_strength,
            }
        }
    }
}

/// `theme` pinned to a light or dark appearance.
pub fn theme_with_appearance(theme: &ThemeConfig, dark: bool) -> ThemeConfig {
    let mut pinned = theme.clone();
    pinned.dark_mode = dark;
    pinned.mode = Some(if dark {
        glass_core::ThemeMode::Dark
    } else {
        glass_core::ThemeMode::Light
    });
    pinned
}

fn solid_greys(dark: bool) -> glass_core::SolidWindowGreys {
    if dark {
        glass_core::SOLID_WINDOW_DARK
    } else {
        glass_core::SOLID_WINDOW_LIGHT
    }
}

impl DesignTokens {
    /// The translucent fill of a popover, banner or menu: the role's alpha, raised when the
    /// backdrop read at open time would otherwise make text unreadable.
    pub fn popover_glass(&self) -> D2D1_COLOR_F {
        self.adapted_glass(|role_alpha| role_alpha)
    }

    /// The same for the large panels of the Top Bar (Control Center and the flyouts): clearer glass
    /// at rest, and the same guarantee for text. Fill with this alpha as it is, scaled only by the
    /// fade of the panel.
    pub fn panel_glass(&self) -> D2D1_COLOR_F {
        self.adapted_glass(|role_alpha| role_alpha * role_alpha)
    }

    fn adapted_glass(&self, at_rest: impl Fn(f32) -> f32) -> D2D1_COLOR_F {
        let density = ((self.effects.glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
        let mut rgba =
            SurfaceRole::FloatingPopover.base_rgba(self.dark, self.glass_preset, density);
        if self.flipped && self.dark {
            rgba[3] = glass_core::FLIPPED_DARK_ALPHA;
        }
        rgba[3] = glass_core::adaptive_popover_alpha(self.dark, at_rest(rgba[3]), self.backdrop);
        color_from_rgba(rgba, None)
    }

    /// Tokens of an opaque window in neutral greys (Settings): no glass, light or rims, whatever
    /// the user's glass settings are. High Contrast keeps the system colours.
    pub fn solid_window(theme: &ThemeConfig) -> Self {
        let t = Self::build_with_motion(
            theme,
            crate::motion::global_motion(),
            theme.dark_mode,
            true,
            global_accessibility(),
        );
        if t.effects.high_contrast {
            return t;
        }
        let greys = solid_greys(t.dark);
        let grey = |v: u8| {
            color_from_rgba(
                [v as f32 / 255.0, v as f32 / 255.0, v as f32 / 255.0, 1.0],
                None,
            )
        };
        // Overlays are white on dark and black on light, so every tint stays neutral.
        let over = |on_dark: f32, on_light: f32| {
            let (v, a) = if t.dark {
                (1.0, on_dark)
            } else {
                (0.0, on_light)
            };
            D2D1_COLOR_F {
                r: v,
                g: v,
                b: v,
                a,
            }
        };
        let hairline = over(0.09, 0.09);
        let secondary = over(0.62, 0.60);
        let card = grey(greys.card);
        let pane = grey(greys.pane);
        let sidebar = grey(greys.sidebar);
        let sheet = grey(greys.sheet);
        let segment = if t.dark { over(0.24, 0.0) } else { grey(255) };
        Self {
            solid: true,
            chromatic_edge: ChromaticEdgeMode::Off,
            bg: pane,
            bg_primary: pane,
            sidebar,
            bg_secondary: sidebar,
            sidebar_backdrop: sidebar,
            surface_glass: sheet,
            surface_elevated: sheet,
            popover_bg: sheet,
            card,
            card_hover: card,
            card_top: card,
            inset_group_bg: card,
            inset_group_top: card,
            text: over(0.92, 0.88),
            muted: secondary,
            text_secondary: secondary,
            border: hairline,
            divider: hairline,
            separator: hairline,
            hairline_divider: hairline,
            surface_hover: over(0.06, 0.045),
            surface_idle: over(0.17, 0.13),
            control_pressed: over(0.13, 0.10),
            pill_glass_bg: over(0.10, 0.06),
            pill_glass_border: over(0.0, 0.0),
            seg_track_bg: over(0.08, 0.06),
            seg_pill_bg: segment,
            seg_pill_top: segment,
            ..t
        }
    }

    /// Fill of a window region (sidebar, pane, sheet): the role's glass with the user's accent
    /// warmth, near-solid when there is no blur behind it to look through.
    pub fn window_glass(&self, role: SurfaceRole) -> D2D1_COLOR_F {
        if self.effects.high_contrast {
            return self.bg;
        }
        if self.solid {
            return match role {
                SurfaceRole::WindowSidebar => self.sidebar,
                SurfaceRole::ModalSheet => self.surface_elevated,
                _ => self.bg,
            };
        }
        let density = ((self.effects.glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
        let [r, g, b, a] = role.base_rgba(self.dark, self.glass_preset, density);
        let (r, g, b) = tint_rgb([r, g, b], self.accent, self.glass_tint_strength);
        let a = if self.effects.blur_enabled { a } else { 0.97 };
        D2D1_COLOR_F { r, g, b, a }
    }

    /// Shade over a glass control while it is pressed.
    pub fn press_shade(&self, alpha: f32) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: (if self.dark { 0.16 } else { 0.08 }) * alpha,
        }
    }

    /// Fill of a chip, idle control or icon well on popover glass. Light theme: frosted white.
    /// Dark and High Contrast keep `other`.
    pub fn frosted(&self, other: D2D1_COLOR_F, hovered: bool, fade: f32) -> D2D1_COLOR_F {
        if self.dark || self.solid || self.effects.high_contrast {
            return other;
        }
        let alpha = if hovered {
            glass_core::FROST_LIGHT_HOVER_ALPHA
        } else {
            glass_core::FROST_LIGHT_ALPHA
        };
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: alpha * fade,
        }
    }

    /// Tokens for a surface over `reading`: the appearance that keeps text apart from the
    /// backdrop, and the reading itself for the glass density.
    pub fn over_backdrop(theme: &ThemeConfig, reading: Option<glass_core::BackdropLuma>) -> Self {
        let mut tokens = Self::from_theme(theme);
        // Solid surfaces (High Contrast, blur off) read the same over anything.
        if !tokens.effects.high_contrast && tokens.effects.blur_enabled {
            let dark = glass_core::adaptive_is_dark(tokens.dark, reading)
                || (!tokens.dark
                    && reading.is_some_and(|r| r.dark < glass_core::FLIP_TO_DARK_ZONE_BELOW));
            if dark != tokens.dark {
                tokens = Self::from_theme(&theme_with_appearance(theme, dark));
                tokens.flipped = true;
            }
        }
        tokens.backdrop = reading;
        tokens
    }

    /// Adds the screen strip (physical px) an open popover is about to grow over, so its glass gets
    /// dense enough for that part too. The appearance stays: a popover must not flip while open.
    pub fn grow_over(&mut self, x: i32, y: i32, width: i32, height: i32) {
        if self.effects.high_contrast || !self.effects.blur_enabled {
            return;
        }
        if let (Some(old), Some(more)) = (
            self.backdrop,
            crate::backdrop_luma::sample_screen(x, y, width, height),
        ) {
            self.backdrop = Some(old.joined(more));
        }
    }

    /// Reads what lies under the screen rectangle (physical px) a window is about to cover.
    /// Call it while that window is still hidden, or it reads itself.
    pub fn sampled(theme: &ThemeConfig, x: i32, y: i32, width: i32, height: i32) -> Self {
        Self::over_backdrop(
            theme,
            crate::backdrop_luma::sample_screen(x, y, width, height),
        )
    }
}

/// Shared floating Liquid Glass card palette derived strictly from `DesignTokens` and
/// `SurfaceRole::FloatingPopover` so Glass Banners, compact status pills, pinned action offers,
/// and fallback overlays match Control Center, Settings, and Dock context menus seamlessly.
#[derive(Debug, Clone, Copy)]
pub struct FloatingCardPalette {
    pub fill: D2D1_COLOR_F,
    pub hover_sheen: D2D1_COLOR_F,
    pub hover_border: D2D1_COLOR_F,
    pub title_ink: D2D1_COLOR_F,
    pub secondary_ink: D2D1_COLOR_F,
    pub meta_ink: D2D1_COLOR_F,
    pub track_bg: D2D1_COLOR_F,
    pub track_fill: D2D1_COLOR_F,
    pub card_radius: f32,
    pub compact_radius: f32,
    pub badge_radius_card: f32,
    pub badge_radius_compact: f32,
    pub blur_dip: f32,
}

/// Builds the canonical floating Liquid Glass card palette from `DesignTokens`.
///
/// Reuses `SurfaceRole::FloatingPopover` neutral base (`#1A1A1C` dark / `#F5F6F8` light) with
/// legibility floors that keep primary and secondary text above WCAG AA even over vibrant bright
/// windows behind the translucent surface.
pub fn floating_card_palette(tokens: &DesignTokens) -> FloatingCardPalette {
    let blur_dip = if tokens.effects.blur_enabled && !tokens.effects.high_contrast {
        SurfaceRole::FloatingPopover.blur_dip()
    } else {
        0.0
    };
    let card_radius = tokens.radii.widget_md;
    let compact_radius = glass_core::R_COMPACT * tokens.radii.scale;
    let badge_radius_card = tokens.radii.md;
    let badge_radius_compact = tokens.radii.sm;

    if tokens.effects.high_contrast {
        return FloatingCardPalette {
            fill: color_with_alpha(tokens.bg_primary, 1.0),
            hover_sheen: tokens.surface_hover,
            hover_border: tokens.focus_ring,
            title_ink: color_with_alpha(tokens.text, 1.0),
            secondary_ink: color_with_alpha(tokens.text_secondary, 1.0),
            meta_ink: color_with_alpha(tokens.muted, 0.96),
            track_bg: tokens.pill_glass_bg,
            track_fill: tokens.accent,
            card_radius,
            compact_radius,
            badge_radius_card,
            badge_radius_compact,
            blur_dip,
        };
    }

    let dark = tokens.dark;
    let fill = if !tokens.effects.blur_enabled || tokens.effects.reduced_effects {
        color_with_alpha(tokens.popover_bg, 0.97)
    } else {
        tokens.popover_glass()
    };

    let solid_fill = D2D1_COLOR_F { a: 1.0, ..fill };
    let title_candidate = color_with_alpha(tokens.text, 0.99);
    let title_ink = if contrast_ratio(title_candidate, solid_fill) >= 4.5 {
        title_candidate
    } else {
        contrasting_text_on(solid_fill)
    };
    let secondary_ink = if dark {
        D2D1_COLOR_F {
            r: (tokens.text.r * 0.90).clamp(0.0, 1.0),
            g: (tokens.text.g * 0.91).clamp(0.0, 1.0),
            b: (tokens.text.b * 0.94).clamp(0.0, 1.0),
            a: 0.94,
        }
    } else {
        D2D1_COLOR_F {
            r: LIGHT_INK_RGB[0] as f32 / 255.0 + 0.08,
            g: LIGHT_INK_RGB[1] as f32 / 255.0 + 0.10,
            b: LIGHT_INK_RGB[2] as f32 / 255.0 + 0.14,
            a: 0.94,
        }
    };
    let meta_ink = if dark {
        color_with_alpha(tokens.muted, 0.92)
    } else {
        color_with_alpha(tokens.muted, 0.96)
    };
    let hover_sheen = if dark {
        color_with_alpha(tokens.surface_hover, 0.55)
    } else {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.14,
        }
    };
    let hover_border = color_with_alpha(tokens.accent, if dark { 0.42 } else { 0.36 });
    let track_bg = if dark {
        tokens.pill_glass_bg
    } else {
        tokens.seg_track_bg
    };

    FloatingCardPalette {
        fill,
        hover_sheen,
        hover_border,
        title_ink,
        secondary_ink,
        meta_ink,
        track_bg,
        track_fill: tokens.accent,
        card_radius,
        compact_radius,
        badge_radius_card,
        badge_radius_compact,
        blur_dip,
    }
}

/// Resolves `(badge_fill, glyph_ink)` for a semantic icon badge strictly from `DesignTokens`.
pub fn semantic_icon_badge_colors(
    tone: SemanticBadgeTone,
    tokens: &DesignTokens,
) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    let bg = match tone {
        SemanticBadgeTone::Accent => tokens.accent,
        SemanticBadgeTone::Success => tokens.success,
        SemanticBadgeTone::Amber => tokens.warning,
        SemanticBadgeTone::Destructive => tokens.danger,
        SemanticBadgeTone::Neutral => {
            if tokens.effects.high_contrast {
                tokens.sidebar
            } else if tokens.dark {
                // Translucent frosted glass well so neutral badges harmonize with Liquid Glass
                // pills instead of reading as an opaque flat gray block.
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.12,
                }
            } else {
                D2D1_COLOR_F {
                    r: LIGHT_INK_RGB[0] as f32 / 255.0,
                    g: LIGHT_INK_RGB[1] as f32 / 255.0,
                    b: LIGHT_INK_RGB[2] as f32 / 255.0,
                    a: 0.12,
                }
            }
        }
    };
    let glyph = match tone {
        SemanticBadgeTone::Neutral => {
            if tokens.effects.high_contrast {
                tokens.text
            } else {
                color_with_alpha(tokens.text, 0.92)
            }
        }
        _ => contrasting_text_on(D2D1_COLOR_F { a: 1.0, ..bg }),
    };
    (bg, glyph)
}

/// Draws ONE crisp pixel-snapped outer optical bevel (`1.25 DIP`) using cached multi-stop
/// gradients (zero per-frame allocations). Removes inner double borders and hard top Fresnel
/// streaks. Honors `ChromaticEdgeMode` (`Off`, `Subtle`, `Prism`) and High Contrast.
pub fn draw_specular_rim(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tokens: &DesignTokens,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.004 || tokens.solid || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let stroke_w = 1.5_f32;
    let half = stroke_w * 0.5;
    let snapped = D2D_RECT_F {
        left: rect.left + half,
        top: rect.top + half,
        right: (rect.right - half).max(rect.left + half),
        bottom: (rect.bottom - half).max(rect.top + half),
    };
    let h = (snapped.bottom - snapped.top).max(0.0);
    let r = (radius - half).clamp(0.0, (h * 0.5).max(0.0));
    let rr = D2D1_ROUNDED_RECT {
        rect: snapped,
        radiusX: r,
        radiusY: r,
    };

    unsafe {
        if tokens.effects.high_contrast {
            if let Ok(solid) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
                surface
                    .d2d_ctx
                    .DrawRoundedRectangle(&rr, &solid, stroke_w, None);
            }
            return;
        }

        let start = D2D_POINT_2F {
            x: snapped.left,
            y: snapped.top,
        };
        let end = D2D_POINT_2F {
            x: snapped.right,
            y: snapped.bottom,
        };
        let unit_start = D2D_POINT_2F { x: 0.0, y: 0.0 };
        let unit_end = D2D_POINT_2F { x: 1.0, y: 1.0 };
        let mode = if !tokens.effects.blur_enabled {
            ChromaticEdgeMode::Off
        } else {
            tokens.chromatic_edge
        };
        let light_scale = if tokens.dark { 1.0_f32 } else { 1.35_f32 };
        let disp = match mode {
            ChromaticEdgeMode::Off => 0.0_f32,
            ChromaticEdgeMode::Subtle => 1.0_f32,
            ChromaticEdgeMode::Prism => 1.35_f32,
        };

        let stops = if disp == 0.0 {
            let s0 = if tokens.dark { 0.24_f32 } else { 0.48_f32 };
            let s1 = if tokens.dark { 0.05_f32 } else { 0.14_f32 };
            let s2 = if tokens.dark { 0.03_f32 } else { 0.08_f32 };
            let s3 = if tokens.dark { 0.11_f32 } else { 0.22_f32 };
            [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: s0.clamp(0.0, 1.0),
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 0.45,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: s1.clamp(0.0, 1.0),
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 0.72,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: s2.clamp(0.0, 1.0),
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: s3.clamp(0.0, 1.0),
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: s3.clamp(0.0, 1.0),
                    },
                },
            ]
        } else {
            // 5-stop cyan / white / sides / rose / warm catchlight (`DESIGN.md` §3).
            let m = disp * light_scale;
            [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: D2D1_COLOR_F {
                        r: 165.0 / 255.0,
                        g: 232.0 / 255.0,
                        b: 1.0,
                        a: (0.24 * m).clamp(0.0, 1.0),
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 0.24,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: (0.30 * m).clamp(0.0, 1.0),
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 0.52,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: (0.08 * m).clamp(0.0, 1.0),
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 0.78,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 198.0 / 255.0,
                        b: 214.0 / 255.0,
                        a: (0.22 * m).clamp(0.0, 1.0),
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 224.0 / 255.0,
                        b: 190.0 / 255.0,
                        a: (0.16 * m).clamp(0.0, 1.0),
                    },
                },
            ]
        };

        let stop_slice = if disp == 0.0 {
            &stops[..4]
        } else {
            &stops[..5]
        };
        if let Ok(grad) =
            surface.get_or_create_multi_stop_gradient(unit_start, unit_end, stop_slice)
        {
            let _op = GfxSurface::with_brush_opacity(&grad, a);
            let prev_start = grad.GetStartPoint();
            let prev_end = grad.GetEndPoint();
            grad.SetStartPoint(start);
            grad.SetEndPoint(end);
            surface
                .d2d_ctx
                .DrawRoundedRectangle(&rr, &grad, stroke_w, None);
            grad.SetStartPoint(prev_start);
            grad.SetEndPoint(prev_end);
        } else if let Ok(solid) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
            surface
                .d2d_ctx
                .DrawRoundedRectangle(&rr, &solid, stroke_w, None);
        }
    }
}

/// Soft pool of light under the cursor, clipped to `bounds`. It only adds light: no edge, no line.
pub fn draw_cursor_light(
    surface: &GfxSurface,
    bounds: D2D_RECT_F,
    at: D2D_POINT_2F,
    tokens: &DesignTokens,
    intensity: f32,
) {
    let k = intensity.clamp(0.0, 1.0);
    if k <= 0.004 || tokens.effects.high_contrast || tokens.chromatic_edge == ChromaticEdgeMode::Off
    {
        return;
    }
    if let Ok(brush) = surface.unit_glow_brush() {
        let _op = GfxSurface::with_brush_opacity(&brush, k * glass_core::CURSOR_LIGHT_ALPHA);
        let reach = glass_core::CURSOR_LIGHT_REACH_DIP;
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            brush.SetTransform(&windows::Foundation::Numerics::Matrix3x2 {
                M11: reach,
                M12: 0.0,
                M21: 0.0,
                M22: reach,
                M31: at.x,
                M32: at.y,
            });
            let area = D2D_RECT_F {
                left: (at.x - reach).max(bounds.left),
                top: bounds.top,
                right: (at.x + reach).min(bounds.right),
                bottom: bounds.bottom,
            };
            surface.d2d_ctx.FillRectangle(&area, &brush);
        }
    }
}

/// Draws a localized `±55°` cursor-tracked catchlight on the Dock pill rim (matching
/// `docs/design/sheets_fixed/09.html`): `Halo` wraps the full rim, `Fade` lets it dissolve
/// downward and `Off` draws nothing. Works cleanly in all `ChromaticEdgeMode` modes and uses
/// cached gradient brushes repositioned via `SetTransform` (zero per-frame gradient LRU churn).
pub fn draw_dock_cursor_glint_rim(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    cursor_x_dip: f32,
    tokens: &DesignTokens,
    intensity: f32,
    style: DockGlintStyle,
) {
    if style == DockGlintStyle::Off {
        return;
    }
    let k = intensity.clamp(0.0, 1.0);
    if k <= 0.004
        || tokens.effects.high_contrast
        || rect.right <= rect.left
        || rect.bottom <= rect.top
    {
        return;
    }
    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    let mx = cursor_x_dip.clamp(rect.left + 8.0, rect.right - 8.0);
    // Quantize span to 4 DIP buckets so smooth Dock magnification never churns the gradient LRU cache.
    let half_span = (((w * 0.34).clamp(64.0, 110.0) / 4.0).round() * 4.0).max(64.0);
    let (glint_rgb, peak_a, side_a) = if tokens.dark {
        ((1.0_f32, 1.0_f32, 1.0_f32), 0.80_f32, 0.44_f32)
    } else {
        // Subtle crisp luminous edge + slate contrast on Light Glass `#F5F6F8` so glint stays visible.
        ((0.28_f32, 0.34_f32, 0.44_f32), 0.52_f32, 0.24_f32)
    };
    let stops = match tokens.chromatic_edge {
        ChromaticEdgeMode::Off => [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: D2D1_COLOR_F {
                    r: glint_rgb.0,
                    g: glint_rgb.1,
                    b: glint_rgb.2,
                    a: 0.0,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.28,
                color: D2D1_COLOR_F {
                    r: glint_rgb.0,
                    g: glint_rgb.1,
                    b: glint_rgb.2,
                    a: side_a,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.50,
                color: D2D1_COLOR_F {
                    r: glint_rgb.0,
                    g: glint_rgb.1,
                    b: glint_rgb.2,
                    a: peak_a,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.72,
                color: D2D1_COLOR_F {
                    r: glint_rgb.0,
                    g: glint_rgb.1,
                    b: glint_rgb.2,
                    a: side_a * 0.95,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: D2D1_COLOR_F {
                    r: glint_rgb.0,
                    g: glint_rgb.1,
                    b: glint_rgb.2,
                    a: 0.0,
                },
            },
        ],
        ChromaticEdgeMode::Subtle => [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.0,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.24,
                color: D2D1_COLOR_F {
                    r: 132.0 / 255.0,
                    g: 236.0 / 255.0,
                    b: 1.0,
                    a: 0.58,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.50,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.84,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.76,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 196.0 / 255.0,
                    b: 214.0 / 255.0,
                    a: 0.46,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.0,
                },
            },
        ],
        ChromaticEdgeMode::Prism => [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.0,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.22,
                color: D2D1_COLOR_F {
                    r: 132.0 / 255.0,
                    g: 236.0 / 255.0,
                    b: 1.0,
                    a: 0.76,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.48,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.92,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.74,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 196.0 / 255.0,
                    b: 214.0 / 255.0,
                    a: 0.62,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.0,
                },
            },
        ],
    };
    let stroke_w = 1.6_f32;
    let half = stroke_w * 0.5;
    let rim_r = D2D_RECT_F {
        left: rect.left + half,
        top: rect.top + half,
        right: (rect.right - half).max(rect.left + half),
        bottom: (rect.bottom - half).max(rect.top + half),
    };
    let r = (radius - half).clamp(0.0, ((rim_r.bottom - rim_r.top) * 0.5).max(0.0));
    let start = D2D_POINT_2F {
        x: -half_span,
        y: 0.0,
    };
    let end = D2D_POINT_2F {
        x: half_span,
        y: 0.0,
    };
    let fade_mask = if style == DockGlintStyle::Fade {
        let white = |a: f32| D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a,
        };
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: white(1.0),
            },
            D2D1_GRADIENT_STOP {
                position: 0.35,
                color: white(0.95),
            },
            D2D1_GRADIENT_STOP {
                position: 0.75,
                color: white(0.35),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: white(0.0),
            },
        ];
        surface
            .get_or_create_multi_stop_gradient(
                D2D_POINT_2F { x: 0.0, y: 0.0 },
                D2D_POINT_2F { x: 0.0, y: 1.0 },
                &stops,
            )
            .ok()
    } else {
        None
    };
    if let Ok(grad) = surface.get_or_create_multi_stop_gradient(start, end, &stops) {
        let _op = GfxSurface::with_brush_opacity(&grad, k * if tokens.dark { 1.0 } else { 0.88 });
        // SAFETY: Thread-confined UI context inside active frame; restores transform, layer and
        // clip immediately, and releases the opacity-brush COM reference after PopLayer.
        unsafe {
            let mut prev_tf = windows::Foundation::Numerics::Matrix3x2::identity();
            grad.GetTransform(&mut prev_tf);
            grad.SetTransform(&windows::Foundation::Numerics::Matrix3x2::translation(
                mx, rect.top,
            ));
            let shape = D2D1_ROUNDED_RECT {
                rect: rim_r,
                radiusX: r,
                radiusY: r,
            };
            if let Some(mask) = fade_mask {
                let mut prev_mask_tf = windows::Foundation::Numerics::Matrix3x2::identity();
                mask.GetTransform(&mut prev_mask_tf);
                mask.SetTransform(&windows::Foundation::Numerics::Matrix3x2 {
                    M11: 1.0,
                    M12: 0.0,
                    M21: 0.0,
                    M22: h,
                    M31: 0.0,
                    M32: rect.top,
                });
                let mut params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: rect,
                    geometricMask: std::mem::ManuallyDrop::new(None),
                    maskAntialiasMode:
                        windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: std::mem::ManuallyDrop::new(Some(mask.clone().into())),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                surface.d2d_ctx.PushLayer(&params, None);
                surface
                    .d2d_ctx
                    .DrawRoundedRectangle(&shape, &grad, stroke_w, None);
                surface.d2d_ctx.PopLayer();
                std::mem::ManuallyDrop::drop(&mut params.opacityBrush);
                mask.SetTransform(&prev_mask_tf);
            } else {
                surface
                    .d2d_ctx
                    .DrawRoundedRectangle(&shape, &grad, stroke_w, None);
            }
            grad.SetTransform(&prev_tf);
        }
    }
}

/// Replaces what is already drawn under `shape` with `fill` instead of blending over it. A sheet or
/// bar floating inside a window then shows the blurred desktop, not the text it covers.
pub fn fill_glass_cutout(surface: &GfxSurface, shape: &D2D1_ROUNDED_RECT, fill: D2D1_COLOR_F) {
    let Ok(brush) = surface.get_or_create_brush(fill) else {
        return;
    };
    // SAFETY: called inside the surface's active draw session; the blend mode is restored at once.
    unsafe {
        surface.d2d_ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
        surface.d2d_ctx.FillRoundedRectangle(shape, &brush);
        surface
            .d2d_ctx
            .SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
    }
}

/// Light falling on glass from above: a soft glow under the top edge and a thin catchlight that
/// fades towards the corners. `on_accent` is for solid accent fills. No-op in High Contrast and
/// without blur, where surfaces are not glass.
pub fn draw_glass_sheen(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tokens: &DesignTokens,
    on_accent: bool,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    if a <= 0.004
        || w <= 2.0
        || h <= 2.0
        || tokens.effects.high_contrast
        || !tokens.effects.blur_enabled
    {
        return;
    }
    let white = |a: f32| D2D1_COLOR_F {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a,
    };
    let stop = |position: f32, a: f32| D2D1_GRADIENT_STOP {
        position,
        color: white(a),
    };
    let (glow, line) = if on_accent {
        (SHEEN_ACCENT_ALPHA, CATCHLIGHT_DARK_ALPHA)
    } else if tokens.dark {
        (SHEEN_DARK_ALPHA, CATCHLIGHT_DARK_ALPHA)
    } else {
        (SHEEN_LIGHT_ALPHA, CATCHLIGHT_LIGHT_ALPHA)
    };
    let r = radius.clamp(0.0, h * 0.5);
    let reach = (h * SHEEN_REACH_RATIO).min(SHEEN_REACH_DIP);
    let origin = D2D_POINT_2F { x: 0.0, y: 0.0 };
    // Unit gradients moved into place, so scrolling never churns the gradient cache.
    // SAFETY: called inside the surface's active draw session; brush end points are restored.
    unsafe {
        if let Ok(brush) = surface.get_or_create_multi_stop_gradient(
            origin,
            D2D_POINT_2F { x: 0.0, y: 1.0 },
            &[stop(0.0, glow), stop(0.45, glow * 0.32), stop(1.0, 0.0)],
        ) {
            let _op = GfxSurface::with_brush_opacity(&brush, a);
            let (prev_start, prev_end) = (brush.GetStartPoint(), brush.GetEndPoint());
            brush.SetStartPoint(D2D_POINT_2F {
                x: 0.0,
                y: rect.top,
            });
            brush.SetEndPoint(D2D_POINT_2F {
                x: 0.0,
                y: rect.top + reach,
            });
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: r,
                    radiusY: r,
                },
                &brush,
            );
            brush.SetStartPoint(prev_start);
            brush.SetEndPoint(prev_end);
        }

        let (x0, x1) = (rect.left + r * 0.7, rect.right - r * 0.7);
        if x1 - x0 < 6.0 {
            return;
        }
        if let Ok(brush) = surface.get_or_create_multi_stop_gradient(
            origin,
            D2D_POINT_2F { x: 1.0, y: 0.0 },
            &[
                stop(0.0, 0.0),
                stop(0.22, line),
                stop(0.60, line * 0.55),
                stop(1.0, 0.0),
            ],
        ) {
            let _op = GfxSurface::with_brush_opacity(&brush, a);
            let (prev_start, prev_end) = (brush.GetStartPoint(), brush.GetEndPoint());
            let y = rect.top + 1.0;
            let (from, to) = (D2D_POINT_2F { x: x0, y }, D2D_POINT_2F { x: x1, y });
            brush.SetStartPoint(from);
            brush.SetEndPoint(to);
            surface.d2d_ctx.DrawLine(from, to, &brush, 1.0, None);
            brush.SetStartPoint(prev_start);
            brush.SetEndPoint(prev_end);
        }
    }
}

/// Edge of a frosted chip on light glass: an ink hairline under a specular rim.
pub fn draw_frost_edge(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tokens: &DesignTokens,
    fade: f32,
) {
    if tokens.dark || tokens.effects.high_contrast || fade <= 0.001 {
        return;
    }
    let shape = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    if let Ok(line) = surface.get_or_create_brush(color_with_alpha(HAIRLINE_LIGHT, fade)) {
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            surface
                .d2d_ctx
                .DrawRoundedRectangle(&shape, &line, 0.9, None)
        };
    }
    draw_specular_rim(surface, rect, radius, tokens, 0.6 * fade);
}

/// How far an ambient shadow reaches past the body that casts it.
#[derive(Debug, Clone, Copy)]
pub struct ShadowReach {
    pub side: f32,
    /// Offset of the top edge; positive tucks the shadow under the body.
    pub top: f32,
    pub bottom: f32,
}

/// Soft shadow under a glass body, drawn before its fill. Light glass is thin enough to show a
/// filled shadow through itself as a grey veil, so there the shadow is only a rim outside the body.
pub fn draw_ambient_shadow(
    surface: &GfxSurface,
    body: D2D_RECT_F,
    radius: f32,
    reach: ShadowReach,
    alpha: f32,
    tokens: &DesignTokens,
) {
    let shade = D2D1_COLOR_F {
        a: alpha.clamp(0.0, 1.0),
        ..SHADOW_BLACK
    };
    if shade.a <= 0.004 {
        return;
    }
    let Ok(brush) = surface.get_or_create_brush(shade) else {
        return;
    };
    let ctx = &surface.d2d_ctx;
    if tokens.dark || tokens.solid || !tokens.effects.blur_enabled {
        let shape = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: body.left - reach.side,
                top: body.top + reach.top,
                right: body.right + reach.side,
                bottom: body.bottom + reach.bottom,
            },
            radiusX: (radius + 0.5).max(1.0),
            radiusY: (radius + 0.5).max(1.0),
        };
        // SAFETY: called inside the surface's active draw session.
        unsafe { ctx.FillRoundedRectangle(&shape, &brush) };
        return;
    }
    let half = LIGHT_SHADOW_RIM_DIP * 0.5;
    let shape = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: body.left - half,
            top: body.top - half,
            right: body.right + half,
            bottom: body.bottom + half + LIGHT_SHADOW_DROP_DIP,
        },
        radiusX: radius + half,
        radiusY: radius + half,
    };
    // SAFETY: called inside the surface's active draw session.
    unsafe { ctx.DrawRoundedRectangle(&shape, &brush, LIGHT_SHADOW_RIM_DIP, None) };
}

/// Where the light of [`draw_cursor_prism_rim`] sits and how far it reaches.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PrismBand {
    center: (f32, f32),
    /// Unit vector along which the colors run.
    axis: (f32, f32),
    half_span: f32,
}

fn cursor_prism_band(rect: D2D_RECT_F, radius: f32, cursor: D2D_POINT_2F) -> PrismBand {
    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    let round = (w - h).abs() <= 1.0 && radius >= w.min(h) * 0.5 - 1.0;
    if round {
        // On a circle the light turns with the pointer. A straight band is as wide as a small
        // button, and moving the pointer over it would change nothing.
        let r = w.min(h) * 0.5;
        let (cx, cy) = (rect.left + w * 0.5, rect.top + h * 0.5);
        let (dx, dy) = (cursor.x - cx, cursor.y - cy);
        let len = dx.hypot(dy);
        let (ux, uy) = if len < 0.5 {
            (0.0, -1.0)
        } else {
            (dx / len, dy / len)
        };
        return PrismBand {
            center: (cx + ux * r, cy + uy * r),
            axis: (-uy, ux),
            half_span: r * 55.0_f32.to_radians().sin(),
        };
    }
    let x = cursor
        .x
        .clamp(rect.left + 4.0, (rect.right - 4.0).max(rect.left + 4.0));
    let y = cursor.y.clamp(rect.top, rect.bottom);
    let to_side = (x - rect.left).min(rect.right - x);
    let to_top_or_bottom = (y - rect.top).min(rect.bottom - y);
    PrismBand {
        center: (x, y),
        axis: if to_side <= to_top_or_bottom {
            (0.0, 1.0)
        } else {
            (1.0, 0.0)
        },
        // Localized span clamped to keep wide pills/cards focused instead of stretching
        // edge-to-edge.
        half_span: (w.min(h) * 0.95).clamp(24.0, 110.0),
    }
}

/// Draws a localized `±55°` cursor-tracked prismatic hover catchlight flare along the outer rim
/// (`DESIGN.md` §3). No-op when `intensity <= 0.001`, `ChromaticEdgeMode::Off`, or High Contrast.
pub fn draw_cursor_prism_rim(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    cursor_pt: D2D_POINT_2F,
    tokens: &DesignTokens,
    intensity: f32,
) {
    let k = intensity.clamp(0.0, 1.0);
    if k <= 0.001
        || tokens.effects.high_contrast
        || tokens.chromatic_edge == ChromaticEdgeMode::Off
        || rect.right <= rect.left
        || rect.bottom <= rect.top
    {
        return;
    }
    let band = cursor_prism_band(rect, radius, cursor_pt);
    // The gradient itself never turns, so it is cached once; the transform below turns it.
    let start = D2D_POINT_2F {
        x: -band.half_span,
        y: 0.0,
    };
    let end = D2D_POINT_2F {
        x: band.half_span,
        y: 0.0,
    };
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.0,
            },
        },
        D2D1_GRADIENT_STOP {
            position: 0.25,
            color: D2D1_COLOR_F {
                r: 122.0 / 255.0,
                g: 236.0 / 255.0,
                b: 1.0,
                a: 0.40,
            },
        },
        D2D1_GRADIENT_STOP {
            position: 0.50,
            color: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.60,
            },
        },
        D2D1_GRADIENT_STOP {
            position: 0.75,
            color: D2D1_COLOR_F {
                r: 1.0,
                g: 206.0 / 255.0,
                b: 178.0 / 255.0,
                a: 0.36,
            },
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.0,
            },
        },
    ];
    let stroke_w = 1.5_f32;
    let half = stroke_w * 0.5;
    let rim_r = D2D_RECT_F {
        left: rect.left + half,
        top: rect.top + half,
        right: (rect.right - half).max(rect.left + half),
        bottom: (rect.bottom - half).max(rect.top + half),
    };
    let r = (radius - half).clamp(0.0, ((rim_r.bottom - rim_r.top) * 0.5).max(0.0));
    if let Ok(grad) = surface.get_or_create_multi_stop_gradient(start, end, &stops) {
        let _op = GfxSurface::with_brush_opacity(&grad, k);
        // SAFETY: Thread-confined UI context inside active frame; restores transform immediately.
        unsafe {
            let mut prev_tf = windows::Foundation::Numerics::Matrix3x2::identity();
            grad.GetTransform(&mut prev_tf);
            grad.SetTransform(&windows::Foundation::Numerics::Matrix3x2 {
                M11: band.axis.0,
                M12: band.axis.1,
                M21: -band.axis.1,
                M22: band.axis.0,
                M31: band.center.0,
                M32: band.center.1,
            });
            surface.d2d_ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: rim_r,
                    radiusX: r,
                    radiusY: r,
                },
                &grad,
                stroke_w,
                None,
            );
            grad.SetTransform(&prev_tf);
        }
    }
}

/// Renders the canonical parent dimming scrim behind `SurfaceRole::ModalSheet` (`DESIGN.md` §2):
/// `rgba(0, 0, 0, 0.45)` dark / `rgba(12, 14, 18, 0.28)` light.
pub fn draw_modal_scrim(surface: &GfxSurface, bounds: D2D_RECT_F, is_dark: bool) {
    if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
        return;
    }
    let rgba = glass_core::modal_scrim_rgba(is_dark);
    if let Ok(brush) = surface.get_or_create_brush(color_from_rgba(rgba, None)) {
        unsafe {
            surface.d2d_ctx.FillRectangle(&bounds, &brush);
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
        let reach = ShadowReach {
            side: 0.5,
            top: 1.2,
            bottom: 2.2,
        };
        draw_ambient_shadow(surface, rect, radius, reach, sh_alpha, tokens);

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

    // Light glass: an ink hairline separates the translucent card from its shell.
    if !tokens.dark && tokens.effects.blur_enabled {
        if let Ok(line_b) = surface.get_or_create_brush(color_with_alpha(tokens.border, a)) {
            unsafe {
                ctx.DrawRoundedRectangle(&rr, &line_b, 1.0, None);
            }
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

const SHADOW_BLACK: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};
const LIGHT_SHADOW_RIM_DIP: f32 = 1.2;
const LIGHT_SHADOW_DROP_DIP: f32 = 0.6;

/// Weather colours for light surfaces, where the bright set fades into the glass.
pub const WEATHER_SUN_ON_LIGHT: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.95,
    g: 0.55,
    b: 0.02,
    a: 1.0,
};
pub const WEATHER_CLOUD_ON_LIGHT: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.36,
    g: 0.44,
    b: 0.57,
    a: 1.0,
};
pub const WEATHER_RAIN_ON_LIGHT: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.05,
    g: 0.40,
    b: 0.88,
    a: 1.0,
};

pub const WEATHER_SUN: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.98,
    g: 0.78,
    b: 0.22,
    a: 1.0,
};

pub const WEATHER_CLOUD: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.95,
    g: 0.97,
    b: 1.0,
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

    #[test]
    fn light_on_a_round_button_turns_with_the_pointer() {
        let rect = D2D_RECT_F {
            left: 10.0,
            top: 10.0,
            right: 38.0,
            bottom: 38.0,
        };
        let at = |x, y| cursor_prism_band(rect, 14.0, D2D_POINT_2F { x, y });
        let (top, right) = (at(24.0, 14.0), at(34.0, 24.0));
        assert_eq!(top.center, (24.0, 10.0));
        assert_eq!(right.center, (38.0, 24.0));
        assert!(top.axis.0.abs() > 0.99 && right.axis.1.abs() > 0.99);
        assert!(top.half_span < 14.0, "narrower than the button");
        // The middle has no direction, but still a light.
        assert_eq!(at(24.0, 24.0).center, (24.0, 10.0));
    }

    #[test]
    fn light_on_a_wide_card_stays_under_the_pointer() {
        let rect = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: 200.0,
            bottom: 60.0,
        };
        let band = cursor_prism_band(rect, 14.0, D2D_POINT_2F { x: 90.0, y: 20.0 });
        assert_eq!(band.center, (90.0, 20.0));
        assert_eq!(band.axis, (1.0, 0.0));
        assert!((band.half_span - 57.0).abs() < 0.01);
    }
    use glass_core::UiDensity;

    #[test]
    fn light_semantic_colors_reach_aa_on_light_glass_and_frost() {
        let theme = ThemeConfig {
            dark_mode: false,
            mode: Some(glass_core::ThemeMode::Light),
            ..ThemeConfig::default()
        };
        let tokens = DesignTokens::from_theme(&theme);
        assert!(!tokens.dark);
        let over = |top: D2D1_COLOR_F, under: D2D1_COLOR_F| D2D1_COLOR_F {
            r: top.r * top.a + under.r * (1.0 - top.a),
            g: top.g * top.a + under.g * (1.0 - top.a),
            b: top.b * top.a + under.b * (1.0 - top.a),
            a: 1.0,
        };
        // A light window or wallpaper behind the popover, down to sRGB 80%.
        for level in [1.0, 0.9, 0.8] {
            let behind = D2D1_COLOR_F {
                r: level,
                g: level,
                b: level,
                a: 1.0,
            };
            // The popover is read against its backdrop before it shows.
            let luma = glass_core::wcag_relative_luminance([level, level, level, 1.0]);
            let mut tokens = tokens;
            tokens.backdrop = Some(glass_core::BackdropLuma {
                dark: luma,
                bright: luma,
            });
            let glass = over(tokens.popover_glass(), behind);
            let chip = over(tokens.frosted(tokens.surface_idle, false, 1.0), glass);
            for (name, ink) in [
                ("success", tokens.success),
                ("warning", tokens.warning),
                ("danger", tokens.danger),
            ] {
                for surface in [glass, chip] {
                    let cr = contrast_ratio(ink, surface);
                    assert!(cr >= 4.5, "{name} over {level}: {cr:.2}");
                }
            }
        }
    }

    #[test]
    fn panel_glass_is_clear_at_rest_and_readable_over_a_white_zone() {
        let zone = |dark, bright| Some(glass_core::BackdropLuma { dark, bright });
        for theme_dark in [true, false] {
            let cfg = theme_with_appearance(&ThemeConfig::default(), theme_dark);
            let rest = DesignTokens::over_backdrop(&cfg, zone(0.0, 0.0));
            assert!(rest.dark, "dark glass over black");
            assert!(rest.panel_glass().a < rest.popover_glass().a);

            // Half on black, half on white: the case where the Wi-Fi panel could not be read.
            let mixed = DesignTokens::over_backdrop(&cfg, zone(0.0, 1.0));
            let glass = mixed.panel_glass();
            let on_white = |c: f32| c * glass.a + (1.0 - glass.a);
            let painted = D2D1_COLOR_F {
                r: on_white(glass.r),
                g: on_white(glass.g),
                b: on_white(glass.b),
                a: 1.0,
            };
            let cr = contrast_ratio(mixed.text, painted);
            assert!(cr >= 4.5, "theme_dark={theme_dark}: {cr:.2}");
        }
    }

    #[test]
    fn design_tokens_preserve_layout_defaults_and_alpha_scaling() {
        let mut cfg = ThemeConfig::default();
        cfg.dark_mode = true;
        let dark_tokens = DesignTokens::from_theme(&cfg);
        assert!(dark_tokens.dark);
        assert_eq!(dark_tokens.radius_popover, glass_core::R_POPOVER);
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
    fn glass_token_alphas_follow_surface_roles() {
        for dark in [true, false] {
            for preset in [
                GlassPreset::Clear,
                GlassPreset::Balanced,
                GlassPreset::Tinted,
            ] {
                let mut cfg = ThemeConfig::default();
                cfg.mode = Some(if dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                });
                cfg.dark_mode = dark;
                cfg.glass_preset = preset;
                cfg.glass_opacity = preset.glass_opacity_value().unwrap();
                let t = DesignTokens::from_theme_with_accessibility(
                    &cfg,
                    &AnimationConfig::default(),
                    dark,
                    false,
                    false,
                    SystemAccessibilityPrefs::default(),
                );
                let expect = |role: SurfaceRole| role.alpha(dark, preset, 0.5);
                let elevated_role = if dark {
                    SurfaceRole::WindowSidebar
                } else {
                    SurfaceRole::FloatingPopover
                };
                assert_eq!(t.bg.a, expect(SurfaceRole::FloatingPopover));
                assert_eq!(t.surface_glass.a, expect(SurfaceRole::FloatingPopover));
                assert_eq!(t.surface_elevated.a, expect(elevated_role));
            }
        }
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
    fn default_accent_reads_on_light_and_dark_surfaces() {
        let accent = color_from_rgba(ThemeConfig::default().accent_color, Some(1.0));
        let surface = |[r, g, b]: [u8; 3]| D2D1_COLOR_F {
            r: f32::from(r) / 255.0,
            g: f32::from(g) / 255.0,
            b: f32::from(b) / 255.0,
            a: 1.0,
        };
        let white = surface([255; 3]);
        assert!(contrast_ratio(accent, white) >= 4.5);
        assert!(contrast_ratio(accent, surface(glass_core::LIGHT_BASE_RGB)) >= 4.5);
        assert!(contrast_ratio(accent, surface(glass_core::DARK_BASE_RGB)) >= 3.0);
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
        assert!(
            (sharp.radii.for_dock(true, 14.0, 64.0) - (glass_core::R_POPOVER * 0.35)).abs() < 0.01
        );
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
                ..Default::default()
            },
        );
        let large = DesignTokens::from_theme_with_accessibility(
            &cfg,
            &anim,
            true,
            false,
            false,
            SystemAccessibilityPrefs {
                text_scale: 1.2,
                ..Default::default()
            },
        );
        assert!((large.text_scale - cfg.text_scale * 1.2).abs() < 1e-6);
        assert!(large.typography.body > rt.typography.body);
        let huge = SystemAccessibilityPrefs {
            text_scale: 2.25,
            ..Default::default()
        };
        assert_eq!(huge.effective_text_scale(1.0), 1.25);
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
                    hc_palette: Some(pal),
                    ..Default::default()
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
        for (name, fill) in [
            ("bg", light_tok.bg),
            ("surface_glass", light_tok.surface_glass),
            ("sidebar_backdrop", light_tok.sidebar_backdrop),
        ] {
            assert!(fill.a <= 0.12, "got light {name}.a={}", fill.a);
        }

        for name in ["Ocean Blue", "Violet", "Coral", "Graphite"] {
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

        // Canonical Rose Pink #FF375F must choose #0C0E12 dark ink (5.52:1) over white (3.52:1).
        let rose = ACCENT_PRESETS
            .iter()
            .find(|p| p.name == "Rose")
            .expect("Rose preset exists");
        cfg.accent_color = rose.rgba;
        let rose_tok = DesignTokens::from_theme(&cfg);
        assert!(
            rose_tok.accent_text.r < 0.1
                && rose_tok.accent_text.g < 0.1
                && rose_tok.accent_text.b < 0.12,
            "Rose #FF375F should select #0C0E12 ink, got {:?}",
            rose_tok.accent_text
        );
        assert!(contrast_ratio(rose_tok.accent, rose_tok.accent_text) >= 4.5);
    }

    #[test]
    fn v22_neutral_graphite_base_light_ink_and_tint_strength() {
        let mut cfg = ThemeConfig::default();
        cfg.dark_mode = true;
        cfg.glass_tint_strength = 0.0;
        let dark = DesignTokens::from_theme(&cfg);
        assert!((dark.bg.r - 26.0 / 255.0).abs() < 1e-4);
        assert!((dark.bg.g - 26.0 / 255.0).abs() < 1e-4);
        assert!((dark.bg.b - 28.0 / 255.0).abs() < 1e-4);
        assert!((dark.hairline_divider.a - HAIRLINE_DARK_ALPHA).abs() < 1e-5);
        assert_eq!(dark.effects.focus_ring_width, 2.0);
        assert!((dark.focus_ring.a - 0.75).abs() < 1e-4);

        cfg.glass_tint_strength = 0.15;
        cfg.accent_color = [1.0, 0.0, 0.0, 1.0];
        let tinted = DesignTokens::from_theme(&cfg);
        assert!(tinted.bg.r > dark.bg.r + 0.05);

        cfg.dark_mode = false;
        cfg.glass_tint_strength = 0.0;
        let light = DesignTokens::from_theme(&cfg);
        assert!((light.bg.r - 245.0 / 255.0).abs() < 1e-4);
        assert!((light.bg.g - 246.0 / 255.0).abs() < 1e-4);
        assert!((light.bg.b - 248.0 / 255.0).abs() < 1e-4);
        assert!((light.hairline_divider.a - HAIRLINE_LIGHT_ALPHA).abs() < 1e-5);
        assert!((light.text.r - 12.0 / 255.0).abs() < 1e-4);
    }

    #[test]
    fn specular_rim_reuses_cached_gradient_across_varying_rects_and_alphas() {
        use crate::surface::shutdown_shared_gfx;
        use crate::surface::tests::{create_headless_test_hwnd, TEST_GFX_LOCK};
        use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;

        let _lock = TEST_GFX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let hwnd = create_headless_test_hwnd();
        let surf = GfxSurface::new_with_options(hwnd, 640, 320, 96.0, false)
            .expect("WARP GfxSurface should initialize");
        let cfg = ThemeConfig::default();
        let tokens = DesignTokens::from_theme(&cfg);

        let before = surf.gradient_cache_len();
        let _frame = surf.begin_frame_guard();
        for i in 0..40 {
            let fi = i as f32;
            let rect = D2D_RECT_F {
                left: 10.0 + fi * 1.75,
                top: 12.0 + fi * 0.5,
                right: 320.0 + fi * 4.3,
                bottom: 84.0 + fi * 1.25,
            };
            let alpha = 0.25 + (i % 16) as f32 * 0.045;
            draw_specular_rim(&surf, rect, 18.0, &tokens, alpha);
        }
        let added = surf.gradient_cache_len().saturating_sub(before);
        assert!(
            added <= 1,
            "draw_specular_rim must reuse a single cached gradient across varying rects/alphas, added={added}"
        );
        drop(_frame);
        drop(surf);
        shutdown_shared_gfx();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}
