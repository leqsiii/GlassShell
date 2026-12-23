//! Pure-Rust canonical GlassShell OS v2.2 design system primitives (`DESIGN.md` & `MOTION.md`).
//! Zero Win32/D2D dependencies so every token, curve, contrast rule, and hardware classifier
//! is exhaustively unit-testable on any platform.

use crate::config::{CornerPreset, GlassPreset};

/// Neutral achromatic dark glass base (`#1A1A1C`) — zero cold-navy SaaS tint.
pub const DARK_BASE_RGB: [u8; 3] = [26, 26, 28];
/// Neutral daylight light glass base (`#F5F6F8`).
pub const LIGHT_BASE_RGB: [u8; 3] = [245, 246, 248];
/// High-contrast light-mode ink (`#0C0E12`).
pub const LIGHT_INK_RGB: [u8; 3] = [12, 14, 18];
/// Canonical Rose Pink accent (`#FF375F`).
pub const ROSE_PINK_RGB: [u8; 3] = [255, 55, 95];

/// Canonical 1.0 DIP hairline divider alpha values (`DESIGN.md` §2).
pub const HAIRLINE_DARK_ALPHA: f32 = 0.07;
pub const HAIRLINE_LIGHT_ALPHA: f32 = 0.08;
pub const SPLIT_DARK_ALPHA: f32 = 0.12;
pub const SPLIT_LIGHT_ALPHA: f32 = 0.14;

/// 5-tier concentric corner radii ladder at `CornerPreset::MacOS` (`1.00×`), in DIP (`DESIGN.md` §6).
pub const R_HERO: f32 = 28.0;
pub const R_POPOVER: f32 = 24.0;
pub const R_WIDGET: f32 = 22.0;
pub const R_WINDOW: f32 = 20.0;
pub const R_COMPACT: f32 = 18.0;
pub const R_CAPSULE: f32 = 999.0;
pub const R_KEYCAP: f32 = 6.0;

/// Type ladder in DIP before text scale (`DESIGN.md` §5). Nothing readable goes below `T_CAPTION`:
/// smaller Segoe text falls apart at 96 DPI with grayscale antialiasing.
pub const T_CAPTION: f32 = 11.0;
pub const T_SECONDARY: f32 = 12.0;
pub const T_BODY: f32 = 13.0;
pub const T_TITLE: f32 = 15.0;
pub const T_PAGE: f32 = 18.0;
pub const T_DISPLAY: f32 = 20.0;

/// Dock state under an icon: filled dot = open, ring = minimized, glowing capsule = in front.
pub const DOCK_DOT_R: f32 = 2.3;
pub const DOCK_RING_STROKE: f32 = 1.3;
pub const DOCK_CAPSULE_HALF_W: f32 = 6.0;
pub const DOCK_CAPSULE_HALF_H: f32 = 1.9;
/// Opposite-tone outline, so a mark stays visible whatever the glass lies over.
pub const DOCK_MARK_KEYLINE: f32 = 1.0;
pub const DOCK_MARK_KEYLINE_ALPHA: f32 = 0.60;
pub const DOCK_MARK_ALPHA: f32 = 0.92;
/// Glow rings around the capsule as `(spread, alpha)`, outermost first.
pub const DOCK_GLOW_DARK: [(f32, f32); 3] = [(5.0, 0.08), (3.0, 0.16), (1.4, 0.30)];
pub const DOCK_GLOW_LIGHT: [(f32, f32); 3] = [(4.0, 0.07), (2.4, 0.13), (1.2, 0.24)];

/// Soft light that follows the cursor along the Top Bar.
pub const CURSOR_LIGHT_ALPHA: f32 = 0.20;
pub const CURSOR_LIGHT_REACH_DIP: f32 = 110.0;

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn lerp3(clear: f32, balanced: f32, tinted: f32, d: f32) -> f32 {
    if d <= 0.5 {
        lerp(clear, balanced, d * 2.0)
    } else {
        lerp(balanced, tinted, (d - 0.5) * 2.0)
    }
}

#[inline]
fn clamp_unit(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        fallback
    }
}

/// Canonical v2.2 `CornerPreset` multipliers (`DESIGN.md` §2):
/// `Sharp = 0.35`, `Balanced = 0.72`, `MacOS = 1.00`, `Liquid = 1.18`.
#[inline]
pub fn corner_preset_multiplier(preset: CornerPreset) -> f32 {
    match preset {
        CornerPreset::Sharp => 0.35,
        CornerPreset::Balanced => 0.72,
        CornerPreset::MacOS => 1.00,
        CornerPreset::Liquid => 1.18,
    }
}

/// Concentric nested corner radius (`DESIGN.md` §6): `(outer - inset).max(6.0)`.
#[inline]
pub fn concentric_radius(outer: f32, inset: f32) -> f32 {
    let o = if outer.is_finite() { outer } else { 0.0 };
    let i = if inset.is_finite() {
        inset.max(0.0)
    } else {
        0.0
    };
    (o - i).max(6.0)
}

/// Semantic material role determining neutral glass opacity and blur sigma (`DESIGN.md` §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceRole {
    /// Persistent shell chrome (Dock, Desktop Top Bar).
    DesktopChrome,
    /// All 11 Desktop Widgets (enforces legibility floor >= 0.36 dark / >= 0.38 light).
    DesktopWidget,
    /// Transient popovers (Control Center, flyouts, Island, Spotlight, Alt+Tab, menus, previews).
    FloatingPopover,
    /// Utility window navigation sidebars (Settings, Widget Gallery).
    WindowSidebar,
    /// Reading panes (Settings content pane, About This PC, Quick Look).
    ReadingPane,
    /// Parent-scrimmed modal sheets (enforces >= 0.84 dark / >= 0.68 light).
    ModalSheet,
}

/// Backdrop saturation behind light glass ("vibrance"); dark glass stays at `1.0`.
pub const LIGHT_VIBRANCE: f32 = 1.7;
/// Window glass (Settings, sheets, About) carries a denser fill than the Dock, so what it blurs is
/// saturated harder to keep the colour of the wallpaper alive through it.
pub const LIGHT_WINDOW_VIBRANCE: f32 = 2.0;
pub const DARK_WINDOW_VIBRANCE: f32 = 1.35;

/// Soft light falling on glass from above: alpha at the top edge, fading to zero within
/// `SHEEN_REACH_DIP` (or `SHEEN_REACH_RATIO` of the height on small controls).
pub const SHEEN_DARK_ALPHA: f32 = 0.10;
pub const SHEEN_LIGHT_ALPHA: f32 = 0.42;
/// Same light on a solid accent fill, weaker so the label keeps its contrast.
pub const SHEEN_ACCENT_ALPHA: f32 = 0.24;
pub const SHEEN_REACH_DIP: f32 = 44.0;
pub const SHEEN_REACH_RATIO: f32 = 0.62;
/// Thin bright line just under the top edge, fading out towards the corners.
pub const CATCHLIGHT_DARK_ALPHA: f32 = 0.34;
pub const CATCHLIGHT_LIGHT_ALPHA: f32 = 0.92;
/// Selected pill (sidebar row, segment) on light glass: frosted, not solid white.
pub const LIGHT_PILL_ALPHA: f32 = 0.68;

/// Top wash of the light Dock pill, fading to zero at the bottom edge.
pub const DOCK_LIGHT_WASH_ALPHA: f32 = 0.08;

/// Fill alpha of light glass. Text over it relies on the ink following the backdrop
/// (`adaptive_is_dark`) and, on popovers, on `adaptive_popover_alpha`.
pub fn light_glass_alpha(preset: GlassPreset, custom_density: f32) -> f32 {
    lerp3(0.06, 0.12, 0.40, preset_density(preset, custom_density))
}

fn preset_density(preset: GlassPreset, custom_density: f32) -> f32 {
    match preset {
        GlassPreset::Clear => 0.0,
        GlassPreset::Balanced => 0.5,
        GlassPreset::Tinted => 1.0,
        GlassPreset::Custom => clamp_unit(custom_density, 0.5),
    }
}

impl SurfaceRole {
    /// Returns the effective glass fill alpha for `is_dark`, `preset`, and `custom_density` (`0..=1`).
    pub fn alpha(self, is_dark: bool, preset: GlassPreset, custom_density: f32) -> f32 {
        let d = preset_density(preset, custom_density);
        if !is_dark {
            // Shell surfaces follow their backdrop and can stay as clear as the Dock. Windows are
            // dragged over anything and never change appearance, so their own fill has to keep dark
            // ink readable even over black (DESIGN.md §2).
            return match self {
                Self::WindowSidebar => lerp3(0.54, 0.67, 0.80, d),
                Self::ReadingPane => lerp3(0.60, 0.74, 0.86, d),
                Self::ModalSheet => lerp3(0.72, 0.84, 0.92, d),
                Self::DesktopChrome | Self::DesktopWidget | Self::FloatingPopover => {
                    light_glass_alpha(preset, custom_density)
                }
            };
        }
        match self {
            Self::DesktopChrome => lerp3(0.24, 0.44, 0.68, d),
            Self::DesktopWidget => lerp(0.36, 0.72, d).max(0.36),
            Self::FloatingPopover => lerp3(0.36, 0.58, 0.76, d),
            Self::WindowSidebar => lerp3(0.54, 0.64, 0.78, d),
            Self::ReadingPane => lerp3(0.68, 0.78, 0.88, d),
            Self::ModalSheet => lerp(0.84, 0.92, d).max(0.84),
        }
    }

    /// Returns the Gaussian blur radius in DIP associated with this material tier.
    #[inline]
    pub fn blur_dip(self) -> f32 {
        match self {
            Self::DesktopChrome => 28.0,
            Self::DesktopWidget => 34.0,
            Self::FloatingPopover | Self::WindowSidebar => 36.0,
            Self::ReadingPane => 40.0,
            Self::ModalSheet => 44.0,
        }
    }

    /// Neutral RGBA base color for this surface role.
    #[inline]
    pub fn base_rgba(self, is_dark: bool, preset: GlassPreset, custom_density: f32) -> [f32; 4] {
        let rgb = if is_dark {
            DARK_BASE_RGB
        } else {
            if matches!(self, Self::FloatingPopover) {
                LIGHT_GLASS_RGB
            } else {
                LIGHT_BASE_RGB
            }
        };
        [
            rgb[0] as f32 / 255.0,
            rgb[1] as f32 / 255.0,
            rgb[2] as f32 / 255.0,
            self.alpha(is_dark, preset, custom_density),
        ]
    }
}

/// Relative luminance of what lies behind a surface about to open, read once at that moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BackdropLuma {
    /// 25th percentile of the darkest zone: what dark ink on light glass has to survive.
    pub dark: f32,
    /// 75th percentile of the brightest zone: what light ink on dark glass has to survive.
    pub bright: f32,
}

impl BackdropLuma {
    /// Reading of a surface that grew over `more`.
    pub fn joined(self, more: Self) -> Self {
        Self {
            dark: self.dark.min(more.dark),
            bright: self.bright.max(more.bright),
        }
    }
}

/// Light popover glass: a clean, slightly cool white, so it does not grey out over dark windows.
pub const LIGHT_GLASS_RGB: [u8; 3] = [247, 249, 253];
/// White frosted chips and icon wells on light glass, instead of a grey wash.
pub const FROST_LIGHT_ALPHA: f32 = 0.62;
pub const FROST_LIGHT_HOVER_ALPHA: f32 = 0.85;
/// Light glass aims above AA over dark backdrops: at 4.5:1 it still reads as dirty grey.
pub const LIGHT_ADAPTIVE_CONTRAST: f32 = 5.0;

/// Densest popover glass the adaptation may reach; past these it stops reading as glass.
pub const LIGHT_ADAPTIVE_CEILING: f32 = 0.24;
/// Fill of light-theme popovers that turned dark over their backdrop: still clear glass.
pub const FLIPPED_DARK_ALPHA: f32 = 0.30;
/// A light popover also turns dark when any zone behind it is this dark: dark ink would be lost
/// there, however bright the rest is.
pub const FLIP_TO_DARK_ZONE_BELOW: f32 = 0.10;
/// The Dock separator is etched: a dark line beside a light one, so one of the two shows on any
/// backdrop.
pub const DOCK_SEPARATOR_SHADE_ALPHA: f32 = 0.38;
pub const DOCK_SEPARATOR_LIGHT_ALPHA: f32 = 0.34;
pub const DARK_ADAPTIVE_CEILING: f32 = 0.80;
/// Opacity of secondary text, the weakest ink that has to stay readable.
const SECONDARY_INK_ALPHA: f32 = 0.80;
/// Light glass is thinner, so its secondary ink is heavier.
const LIGHT_SECONDARY_INK_ALPHA: f32 = 0.86;

fn linear_to_srgb_channel(l: f32) -> f32 {
    let x = clamp_unit(l, 0.0);
    if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

/// A light theme turns dark when the midpoint of the backdrop luminance is below this.
pub const FLIP_TO_DARK_BELOW: f32 = 0.28;
/// A dark theme over a backdrop whose every zone is lighter than this turns light.
pub const FLIP_TO_LIGHT_ABOVE: f32 = 0.60;

/// Appearance of a glass surface over what lies behind it: text must not fight the backdrop, so
/// a uniformly dark or light one takes the matching appearance. Mixed backdrops keep the theme.
pub fn adaptive_is_dark(theme_dark: bool, backdrop: Option<BackdropLuma>) -> bool {
    match backdrop {
        Some(b) if !theme_dark && (b.dark + b.bright) * 0.5 < FLIP_TO_DARK_BELOW => true,
        Some(b) if theme_dark && b.dark > FLIP_TO_LIGHT_ABOVE => false,
        _ => theme_dark,
    }
}

/// Tooltip fill: a small label must read at a glance over anything, so it is nearly solid.
pub const TOOLTIP_ALPHA_DARK: f32 = 0.90;
pub const TOOLTIP_ALPHA_LIGHT: f32 = 0.94;

/// Glass alpha for a popover: `role_alpha`, raised only as far as secondary text needs to reach
/// WCAG AA (4.5:1) over this backdrop, and never past the theme's ceiling. An unread backdrop
/// keeps the role value.
pub fn adaptive_popover_alpha(
    is_dark: bool,
    role_alpha: f32,
    backdrop: Option<BackdropLuma>,
) -> f32 {
    let Some(backdrop) = backdrop else {
        return role_alpha;
    };
    let (base, ink, luma, ceiling, target) = if is_dark {
        (
            DARK_BASE_RGB,
            [255, 255, 255],
            backdrop.bright,
            DARK_ADAPTIVE_CEILING,
            4.5,
        )
    } else {
        (
            LIGHT_GLASS_RGB,
            LIGHT_INK_RGB,
            backdrop.dark,
            LIGHT_ADAPTIVE_CEILING,
            LIGHT_ADAPTIVE_CONTRAST,
        )
    };
    let behind = linear_to_srgb_channel(luma);
    let ink_alpha = if is_dark {
        SECONDARY_INK_ALPHA
    } else {
        LIGHT_SECONDARY_INK_ALPHA
    };
    let readable = |alpha: f32| {
        let glass = |c: u8| c as f32 / 255.0 * alpha + behind * (1.0 - alpha);
        let surface = [glass(base[0]), glass(base[1]), glass(base[2]), 1.0];
        let over = |c: u8, under: f32| c as f32 / 255.0 * ink_alpha + under * (1.0 - ink_alpha);
        let text = [
            over(ink[0], surface[0]),
            over(ink[1], surface[1]),
            over(ink[2], surface[2]),
            1.0,
        ];
        wcag_contrast_ratio(text, surface) >= target
    };
    let mut alpha = role_alpha;
    while alpha < ceiling && !readable(alpha) {
        alpha = (alpha + 0.005).min(ceiling);
    }
    alpha
}

/// Neutral greys of an opaque window (Settings and its sheets), laid out like macOS System
/// Settings: the sidebar is one step off the pane and cards are one step above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SolidWindowGreys {
    pub sidebar: u8,
    pub pane: u8,
    pub card: u8,
    pub sheet: u8,
}

pub const SOLID_WINDOW_DARK: SolidWindowGreys = SolidWindowGreys {
    sidebar: 43,
    pane: 32,
    card: 43,
    sheet: 48,
};
pub const SOLID_WINDOW_LIGHT: SolidWindowGreys = SolidWindowGreys {
    sidebar: 232,
    pane: 243,
    card: 255,
    sheet: 246,
};

/// Miniature desktop wallpaper behind the live previews in Settings, top left to bottom right.
pub const PREVIEW_WALLPAPER_DARK: [[u8; 3]; 3] = [[34, 48, 96], [92, 62, 128], [186, 98, 96]];
pub const PREVIEW_WALLPAPER_LIGHT: [[u8; 3]; 3] =
    [[126, 178, 236], [180, 170, 232], [246, 196, 176]];

/// Fills of the small icon tiles in the Settings sidebar. White glyphs sit on them.
pub mod icon_tile {
    pub const GRAY: [u8; 3] = [118, 118, 124];
    pub const BLUE: [u8; 3] = [10, 120, 245];
    pub const INDIGO: [u8; 3] = [88, 86, 214];
    pub const PURPLE: [u8; 3] = [165, 75, 210];
    pub const PINK: [u8; 3] = [235, 62, 105];
    pub const RED: [u8; 3] = [230, 66, 56];
    pub const ORANGE: [u8; 3] = [232, 122, 10];
    pub const GREEN: [u8; 3] = [40, 165, 74];
    pub const TEAL: [u8; 3] = [24, 150, 172];
}

/// Parent backdrop dimming scrim behind `SurfaceRole::ModalSheet` (`DESIGN.md` §2).
#[inline]
pub fn modal_scrim_rgba(is_dark: bool) -> [f32; 4] {
    if is_dark {
        [0.0, 0.0, 0.0, 0.45]
    } else {
        [
            LIGHT_INK_RGB[0] as f32 / 255.0,
            LIGHT_INK_RGB[1] as f32 / 255.0,
            LIGHT_INK_RGB[2] as f32 / 255.0,
            0.28,
        ]
    }
}

/// 6-tier window z-order & focus taxonomy (`MOTION.md` §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WindowLayer {
    L1Desktop = 1,
    L2ShellChrome = 2,
    L3Popover = 3,
    L4CommandOverlay = 4,
    L5UtilityWindow = 5,
    L6ClickThroughHud = 6,
}

/// Semantic micro-badge tone ladder (`DESIGN.md` §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SemanticBadgeTone {
    /// Blue (`NEW`).
    Accent,
    /// Amber (`BETA`, `Legacy detected`).
    Amber,
    /// Green (`Active`, sizes, charging).
    Success,
    /// Neutral (`Required`, `Optional`, `Not present`).
    Neutral,
    /// Crimson destructive action or error state.
    Destructive,
}

/// Adaptive hardware/form-factor classification (`ARCHITECTURE.md` §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceClass {
    DesktopPc,
    Laptop,
    Handheld,
    LowEnd,
}

/// Pure device classifier used to pick hardware-appropriate defaults and visible controls.
pub fn classify_device(
    has_battery: bool,
    screen_diag_inches: Option<f32>,
    has_touch_digitizer: bool,
    total_ram_mb: u64,
    logical_cores: usize,
    is_software_warp: bool,
) -> DeviceClass {
    let low_ram = total_ram_mb > 0 && total_ram_mb < 8_192;
    let low_cpu = logical_cores > 0 && logical_cores <= 4;
    if is_software_warp || low_ram || low_cpu {
        DeviceClass::LowEnd
    } else if has_battery
        && has_touch_digitizer
        && screen_diag_inches.is_some_and(|d| d.is_finite() && d > 0.0 && d <= 9.0)
    {
        DeviceClass::Handheld
    } else if has_battery {
        DeviceClass::Laptop
    } else {
        DeviceClass::DesktopPc
    }
}

#[inline]
fn srgb_channel_to_linear(c: f32) -> f32 {
    let x = clamp_unit(c, 0.0);
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG 2.1 relative luminance for normalized sRGB `[r, g, b, a]`.
#[inline]
pub fn wcag_relative_luminance(rgba: [f32; 4]) -> f32 {
    0.2126 * srgb_channel_to_linear(rgba[0])
        + 0.7152 * srgb_channel_to_linear(rgba[1])
        + 0.0722 * srgb_channel_to_linear(rgba[2])
}

/// WCAG 2.1 contrast ratio in `[1.0, 21.0]`.
#[inline]
pub fn wcag_contrast_ratio(a: [f32; 4], b: [f32; 4]) -> f32 {
    let la = wcag_relative_luminance(a);
    let lb = wcag_relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn rgb_to_hsl(rgb: [f32; 3]) -> (f32, f32, f32) {
    let r = clamp_unit(rgb[0], 0.0);
    let g = clamp_unit(rgb[1], 0.0);
    let b = clamp_unit(rgb[2], 0.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let delta = max - min;
    if delta <= 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        delta / (2.0 - max - min)
    } else {
        delta / (max + min)
    };
    let h = if (max - r).abs() <= 1e-6 {
        ((g - b) / delta).rem_euclid(6.0)
    } else if (max - g).abs() <= 1e-6 {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    } / 6.0;
    (h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.0);
    let s = clamp_unit(s, 0.0);
    let l = clamp_unit(l, 0.0);
    if s <= 1e-6 {
        return [l, l, l];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue_to_rgb = |t_raw: f32| -> f32 {
        let t = t_raw.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [
        hue_to_rgb(h + 1.0 / 3.0),
        hue_to_rgb(h),
        hue_to_rgb(h - 1.0 / 3.0),
    ]
}

/// Complete accent color derivation generated from a single RGB seed (`DESIGN.md` §4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccentPalette {
    pub primary: [f32; 4],
    /// Lightness shifted `+12%`.
    pub hover: [f32; 4],
    /// Lightness shifted `-10%`.
    pub pressed: [f32; 4],
    /// Soft tint (`22%` dark / `15%` light).
    pub soft_fill: [f32; 4],
    /// Selection rim (`50%` dark / `36%` light).
    pub rim: [f32; 4],
    /// Highest-contrast foreground ink (`#FFFFFF` or `#0C0E12`) per WCAG 2.1 luminance.
    pub ink: [f32; 4],
}

impl AccentPalette {
    /// Derives a complete [`AccentPalette`] from an 8-bit sRGB seed `[r, g, b]`.
    pub fn from_seed(seed: [u8; 3], is_dark: bool) -> Self {
        let primary_rgb = [
            seed[0] as f32 / 255.0,
            seed[1] as f32 / 255.0,
            seed[2] as f32 / 255.0,
        ];
        Self::from_normalized(primary_rgb, is_dark)
    }

    /// Derives a complete [`AccentPalette`] from normalized sRGB `[r, g, b]`.
    pub fn from_normalized(primary_rgb: [f32; 3], is_dark: bool) -> Self {
        let rgb = [
            clamp_unit(primary_rgb[0], 0.0),
            clamp_unit(primary_rgb[1], 0.0),
            clamp_unit(primary_rgb[2], 0.0),
        ];
        let (h, s, l) = rgb_to_hsl(rgb);
        let hover_rgb = hsl_to_rgb(h, s, (l + 0.12).clamp(0.0, 1.0));
        let pressed_rgb = hsl_to_rgb(h, s, (l - 0.10).clamp(0.0, 1.0));
        let primary = [rgb[0], rgb[1], rgb[2], 1.0];
        let white = [1.0, 1.0, 1.0, 1.0];
        let dark_ink = [
            LIGHT_INK_RGB[0] as f32 / 255.0,
            LIGHT_INK_RGB[1] as f32 / 255.0,
            LIGHT_INK_RGB[2] as f32 / 255.0,
            1.0,
        ];
        let ink = if wcag_contrast_ratio(primary, dark_ink) > wcag_contrast_ratio(primary, white) {
            dark_ink
        } else {
            white
        };
        Self {
            primary,
            hover: [hover_rgb[0], hover_rgb[1], hover_rgb[2], 1.0],
            pressed: [pressed_rgb[0], pressed_rgb[1], pressed_rgb[2], 1.0],
            soft_fill: [rgb[0], rgb[1], rgb[2], if is_dark { 0.22 } else { 0.15 }],
            rim: [rgb[0], rgb[1], rgb[2], if is_dark { 0.50 } else { 0.36 }],
            ink,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_role_alphas_enforce_contrast_floors_and_monotonicity() {
        for role in [
            SurfaceRole::DesktopChrome,
            SurfaceRole::DesktopWidget,
            SurfaceRole::FloatingPopover,
            SurfaceRole::WindowSidebar,
            SurfaceRole::ReadingPane,
            SurfaceRole::ModalSheet,
        ] {
            for is_dark in [true, false] {
                let c = role.alpha(is_dark, GlassPreset::Clear, 0.0);
                let b = role.alpha(is_dark, GlassPreset::Balanced, 0.5);
                let t = role.alpha(is_dark, GlassPreset::Tinted, 1.0);
                assert!(c <= b && b <= t, "{role:?} dark={is_dark}: {c} {b} {t}");
                let nan_val = role.alpha(is_dark, GlassPreset::Custom, f32::NAN);
                assert!((nan_val - b).abs() < 1e-5);
            }
        }
        // Dark keeps per-role floors; light is one clear glass for every shell role.
        assert!(SurfaceRole::DesktopWidget.alpha(true, GlassPreset::Clear, 0.0) >= 0.36);
        assert!(SurfaceRole::ModalSheet.alpha(true, GlassPreset::Clear, 0.0) >= 0.84);
        for role in [
            SurfaceRole::DesktopChrome,
            SurfaceRole::DesktopWidget,
            SurfaceRole::FloatingPopover,
        ] {
            assert_eq!(role.alpha(false, GlassPreset::Balanced, 0.5), 0.12);
        }
        assert_eq!(
            SurfaceRole::FloatingPopover.alpha(true, GlassPreset::Balanced, 0.5),
            0.58
        );
        assert_eq!(SurfaceRole::ModalSheet.blur_dip(), 44.0);
    }

    #[test]
    fn light_windows_keep_ink_readable_over_a_black_backdrop() {
        for role in [
            SurfaceRole::WindowSidebar,
            SurfaceRole::ReadingPane,
            SurfaceRole::ModalSheet,
        ] {
            for (preset, d) in [
                (GlassPreset::Clear, 0.0),
                (GlassPreset::Balanced, 0.5),
                (GlassPreset::Tinted, 1.0),
            ] {
                let [r, g, b, a] = role.base_rgba(false, preset, d);
                let over_black = [r * a, g * a, b * a, 1.0];
                // Secondary ink of light glass is .96 (`DesignTokens::muted`).
                let ink = |i: usize| {
                    LIGHT_INK_RGB[i] as f32 / 255.0 * 0.96 + over_black[i] * (1.0 - 0.96)
                };
                let cr = wcag_contrast_ratio([ink(0), ink(1), ink(2), 1.0], over_black);
                assert!(cr >= 4.5, "{role:?} {preset:?}: {cr:.2}");
            }
        }
    }

    #[test]
    fn light_popover_adapts_until_both_inks_reach_aa() {
        let blend = |fg: [f32; 4], bg: [f32; 4]| -> [f32; 4] {
            let a = fg[3].clamp(0.0, 1.0);
            [
                fg[0] * a + bg[0] * (1.0 - a),
                fg[1] * a + bg[1] * (1.0 - a),
                fg[2] * a + bg[2] * (1.0 - a),
                1.0,
            ]
        };
        let dark_win = [16.0 / 255.0, 16.0 / 255.0, 16.0 / 255.0, 1.0]; // #101010
        let pure_black = [0.0, 0.0, 0.0, 1.0];
        let pure_white = [1.0, 1.0, 1.0, 1.0];
        let ink = [
            LIGHT_INK_RGB[0] as f32 / 255.0,
            LIGHT_INK_RGB[1] as f32 / 255.0,
            LIGHT_INK_RGB[2] as f32 / 255.0,
            1.0,
        ];
        let sec_ink = [ink[0], ink[1], ink[2], 0.80];

        for d in [0.0_f32, 0.15] {
            // Dark backdrops flip the appearance; where it stays light, both inks keep AA.
            let pop_rgba = SurfaceRole::FloatingPopover.base_rgba(false, GlassPreset::Custom, d);
            for bg in [pure_black, pure_white, dark_win] {
                let luma = wcag_relative_luminance(bg);
                let backdrop = BackdropLuma {
                    dark: luma,
                    bright: luma,
                };
                if adaptive_is_dark(false, Some(backdrop)) {
                    continue;
                }
                let mut adapted = pop_rgba;
                adapted[3] = adaptive_popover_alpha(false, pop_rgba[3], Some(backdrop));
                let comp = blend(adapted, bg);
                let primary_cr = wcag_contrast_ratio(ink, comp);
                let sec_cr = wcag_contrast_ratio(blend(sec_ink, comp), comp);
                assert!(
                    primary_cr >= 4.5 && sec_cr >= 4.5,
                    "FloatingPopover Light contrast failed at d={d} bg={bg:?}: primary={primary_cr:.2}, secondary={sec_cr:.2}"
                );
            }
        }
    }

    #[test]
    fn appearance_follows_a_uniform_backdrop_and_keeps_the_theme_otherwise() {
        let over = |dark, bright| Some(BackdropLuma { dark, bright });
        // Light theme: a dark window turns it dark; white or mixed does not.
        assert!(adaptive_is_dark(false, over(0.01, 0.03)));
        assert!(!adaptive_is_dark(false, over(0.9, 1.0)));
        assert!(!adaptive_is_dark(false, over(0.01, 0.9)));
        // Dark theme mirrors it.
        assert!(!adaptive_is_dark(true, over(0.8, 0.95)));
        assert!(adaptive_is_dark(true, over(0.01, 0.95)));
        assert!(adaptive_is_dark(true, over(0.3, 0.5)));
        assert!(adaptive_is_dark(true, None) && !adaptive_is_dark(false, None));
    }

    #[test]
    fn popover_density_rises_only_over_a_backdrop_that_needs_it() {
        let black = BackdropLuma {
            dark: 0.0,
            bright: 0.0,
        };
        let white = BackdropLuma {
            dark: 1.0,
            bright: 1.0,
        };
        // Light glass: clear over white, denser over black, within the ceiling.
        assert_eq!(adaptive_popover_alpha(false, 0.40, Some(white)), 0.40);
        assert_eq!(
            adaptive_popover_alpha(false, 0.12, Some(black)),
            LIGHT_ADAPTIVE_CEILING
        );
        // A role already denser than the ceiling is never thinned.
        assert_eq!(adaptive_popover_alpha(false, 0.40, Some(black)), 0.40);
        // Dark glass mirrors it.
        assert_eq!(adaptive_popover_alpha(true, 0.58, Some(black)), 0.58);
        let over_white = adaptive_popover_alpha(true, 0.58, Some(white));
        assert!(
            (0.64..=DARK_ADAPTIVE_CEILING).contains(&over_white),
            "{over_white}"
        );
        // A flipped popover starts clear and still has to be readable where part of it lies on white.
        let mixed = black.joined(white);
        assert_eq!((mixed.dark, mixed.bright), (0.0, 1.0));
        assert_eq!(
            adaptive_popover_alpha(true, FLIPPED_DARK_ALPHA, Some(black)),
            FLIPPED_DARK_ALPHA
        );
        let flipped = adaptive_popover_alpha(true, FLIPPED_DARK_ALPHA, Some(mixed));
        let grey = |c: u8| c as f32 / 255.0 * flipped + (1.0 - flipped);
        let glass = [
            grey(DARK_BASE_RGB[0]),
            grey(DARK_BASE_RGB[1]),
            grey(DARK_BASE_RGB[2]),
            1.0,
        ];
        let ink = glass.map(|c| SECONDARY_INK_ALPHA + c * (1.0 - SECONDARY_INK_ALPHA));
        assert!(wcag_contrast_ratio(ink, glass) >= 4.5, "{flipped}");
        // Never thinner than the user's preset, and untouched without a reading.
        assert_eq!(adaptive_popover_alpha(false, 0.70, Some(black)), 0.70);
        assert_eq!(adaptive_popover_alpha(false, 0.36, None), 0.36);
    }

    #[test]
    fn main_shells_nest_their_children_concentrically() {
        // (shell, padding) -> child, so that shell = child + padding.
        for (shell, padding, child) in [
            (R_HERO, 12.0, 16.0), // Control Center tiles
            (R_HERO, 14.0, 14.0), // Calendar notification cards
            (R_HERO, 16.0, 12.0), // Island cards, rows and quick actions
            (13.0, 2.0, 11.0),    // segmented pill in its track
        ] {
            assert_eq!(concentric_radius(shell, padding), child);
            assert_eq!(child + padding, shell);
        }
    }

    #[test]
    fn concentric_radii_and_preset_multipliers_match_v22_spec() {
        assert_eq!(concentric_radius(R_HERO, 12.0), 16.0);
        assert_eq!(concentric_radius(R_POPOVER, 12.0), 12.0);
        assert_eq!(concentric_radius(R_WIDGET, 12.0), 10.0);
        assert_eq!(concentric_radius(R_WINDOW, 10.0), 10.0);
        assert_eq!(concentric_radius(R_COMPACT, 8.0), 10.0);
        assert_eq!(concentric_radius(10.0, 20.0), 6.0);
        assert_eq!(concentric_radius(f32::NAN, 8.0), 6.0);

        assert_eq!(corner_preset_multiplier(CornerPreset::Sharp), 0.35);
        assert_eq!(corner_preset_multiplier(CornerPreset::Balanced), 0.72);
        assert_eq!(corner_preset_multiplier(CornerPreset::MacOS), 1.00);
        assert_eq!(corner_preset_multiplier(CornerPreset::Liquid), 1.18);
    }

    #[test]
    fn accent_palette_derives_variants_and_wcag_ink_across_canonical_seeds() {
        let white = [1.0, 1.0, 1.0, 1.0];
        let dark_ink = [
            LIGHT_INK_RGB[0] as f32 / 255.0,
            LIGHT_INK_RGB[1] as f32 / 255.0,
            LIGHT_INK_RGB[2] as f32 / 255.0,
            1.0,
        ];

        // Blue, Rose, Emerald, Amber, Graphite
        let cases = [
            ("Blue", [0x0A, 0x84, 0xFF]),
            ("Rose", ROSE_PINK_RGB),
            ("Emerald", [0x30, 0xD1, 0x58]),
            ("Amber", [0xFF, 0x9F, 0x0A]),
            ("Graphite", [0x61, 0x6B, 0x7D]),
        ];
        for (name, seed) in cases {
            let dark_p = AccentPalette::from_seed(seed, true);
            let light_p = AccentPalette::from_seed(seed, false);
            assert_eq!(dark_p.soft_fill[3], 0.22);
            assert_eq!(light_p.soft_fill[3], 0.15);
            assert_eq!(dark_p.rim[3], 0.50);
            assert_eq!(light_p.rim[3], 0.36);

            let best = wcag_contrast_ratio(dark_p.primary, dark_p.ink);
            let other = if dark_p.ink == white {
                wcag_contrast_ratio(dark_p.primary, dark_ink)
            } else {
                wcag_contrast_ratio(dark_p.primary, white)
            };
            assert!(
                best >= other && best >= 4.5,
                "{name} ink contrast too low: best={best:.2}, other={other:.2}"
            );
            // Hover must be lighter than primary, pressed must be darker than primary.
            assert!(
                wcag_relative_luminance(dark_p.hover) > wcag_relative_luminance(dark_p.primary)
            );
            assert!(
                wcag_relative_luminance(dark_p.pressed) < wcag_relative_luminance(dark_p.primary)
            );
        }

        // Emerald & Amber are bright enough that dark ink must be selected.
        assert_eq!(
            AccentPalette::from_seed([0x30, 0xD1, 0x58], true).ink,
            dark_ink
        );
        assert_eq!(
            AccentPalette::from_seed([0xFF, 0x9F, 0x0A], true).ink,
            dark_ink
        );
        // Rose #FF375F has 5.52:1 with #0C0E12 vs 3.52:1 with white.
        assert_eq!(AccentPalette::from_seed(ROSE_PINK_RGB, true).ink, dark_ink);
        // Graphite selects crisp white ink.
        assert_eq!(
            AccentPalette::from_seed([0x61, 0x6B, 0x7D], true).ink,
            white
        );
    }

    #[test]
    fn classify_device_handles_desktop_laptop_handheld_and_low_end() {
        assert_eq!(
            classify_device(false, Some(27.0), false, 32_768, 16, false),
            DeviceClass::DesktopPc
        );
        assert_eq!(
            classify_device(true, Some(15.6), false, 16_384, 12, false),
            DeviceClass::Laptop
        );
        assert_eq!(
            classify_device(true, Some(7.0), true, 16_384, 8, false),
            DeviceClass::Handheld
        );
        // Handheld without touch stays Laptop.
        assert_eq!(
            classify_device(true, Some(8.5), false, 16_384, 8, false),
            DeviceClass::Laptop
        );
        assert_eq!(
            classify_device(true, Some(14.0), false, 4_096, 8, false),
            DeviceClass::LowEnd
        );
        assert_eq!(
            classify_device(false, Some(24.0), false, 16_384, 4, false),
            DeviceClass::LowEnd
        );
        assert_eq!(
            classify_device(false, Some(24.0), false, 32_768, 16, true),
            DeviceClass::LowEnd
        );
    }
}
