use crate::atomic_file::read_settings_text;
use crate::meta::{DEFAULT_REPO_NAME, DEFAULT_REPO_OWNER};
use crate::paths::{self, expand_portable_path, normalize_portable_path};
use crate::widgets::WidgetsConfig;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static UNINSTALL_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

/// What the last failed save has left undone.
struct SaveState {
    unsaved: Option<Box<AppConfig>>,
    /// The user has not been told yet. Set by the first failure only, not by every next one.
    notice: bool,
}

static SAVE_STATE: std::sync::Mutex<SaveState> = std::sync::Mutex::new(SaveState {
    unsaved: None,
    notice: false,
});

fn save_state() -> std::sync::MutexGuard<'static, SaveState> {
    SAVE_STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub const CONFIG_SCHEMA_VERSION: u32 = 3;

/// How much the shell may spend. Not a setting: it follows the hardware, see [`Self::current`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PerformanceProfile {
    LowResource,
    #[default]
    Balanced,
    HighQuality,
}

static HARDWARE_PROFILE: OnceLock<PerformanceProfile> = OnceLock::new();

impl PerformanceProfile {
    /// 16 GB of RAM, less what an integrated GPU keeps for itself.
    const HIGH_RAM_MB: u64 = 14_000;

    /// The profile for a computer. `ram_mb` is `0` when it is not known.
    pub fn for_hardware(logical_cores: usize, ram_mb: u64, software_gpu: bool) -> Self {
        if software_gpu || logical_cores <= 2 || (1..=6_144).contains(&ram_mb) {
            Self::LowResource
        } else if logical_cores >= 8 && ram_mb >= Self::HIGH_RAM_MB {
            Self::HighQuality
        } else {
            Self::Balanced
        }
    }

    /// Stores the profile of this computer, once at startup.
    pub fn set_current(profile: Self) {
        let _ = HARDWARE_PROFILE.set(profile);
    }

    /// The profile of this computer, `Balanced` until the hardware was looked at.
    pub fn current() -> Self {
        HARDWARE_PROFILE.get().copied().unwrap_or_default()
    }

    pub fn tray_maint_interval_ms(self) -> u32 {
        match self {
            Self::LowResource => 30_000,
            Self::Balanced => 20_000,
            Self::HighQuality => 15_000,
        }
    }

    pub fn max_icon_cache(self) -> usize {
        match self {
            Self::LowResource => 48,
            Self::Balanced => 96,
            Self::HighQuality => 160,
        }
    }

    pub fn allow_live_previews(self, user_enabled: bool) -> bool {
        if !user_enabled {
            return false;
        }
        !matches!(self, Self::LowResource)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    System,
    #[default]
    Dark,
    Light,
    Schedule,
}

/// Material translucency preset mapped cleanly onto `ThemeConfig::glass_opacity` (`DESIGN.md` §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GlassPreset {
    Clear,
    #[default]
    Balanced,
    Tinted,
    Custom,
}

impl GlassPreset {
    pub const ALL: &'static [GlassPreset] =
        &[Self::Clear, Self::Balanced, Self::Tinted, Self::Custom];

    /// Corresponding `ThemeConfig::glass_opacity` for non-custom presets.
    pub fn glass_opacity_value(self) -> Option<f32> {
        match self {
            Self::Clear => Some(0.28),
            Self::Balanced => Some(0.55),
            Self::Tinted => Some(0.80),
            Self::Custom => None,
        }
    }

    pub fn from_glass_opacity(opacity: f32) -> Self {
        let o = clamp_finite_f32(opacity, 0.15, 0.95, 0.55);
        if (o - 0.28).abs() <= 0.04 {
            Self::Clear
        } else if (o - 0.55).abs() <= 0.04 {
            Self::Balanced
        } else if (o - 0.80).abs() <= 0.04 {
            Self::Tinted
        } else {
            Self::Custom
        }
    }
}

/// Optical outer bevel chromatic dispersion mode (`DESIGN.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChromaticEdgeMode {
    Off,
    #[default]
    Subtle,
    Prism,
}

/// Cursor-following catchlight along the Dock pill rim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DockGlintStyle {
    Off,
    #[default]
    Halo,
    Fade,
}

/// What the date before the Top Bar clock is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ClockDateStyle {
    /// Day, month and weekday.
    #[default]
    Full,
    DayMonth,
    Weekday,
    Numeric,
}

/// Color palette driving audio-reactive visualizers and beat rims (`DESIGN.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VisualizerPalette {
    #[default]
    AlbumArt,
    Accent,
    CustomDuo,
}

/// 3-step strength selector for synchronized beat-reactive outer border glow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BeatRimIntensity {
    Subtle,
    #[default]
    Medium,
    Strong,
}

impl BeatRimIntensity {
    pub const fn multiplier(self) -> f32 {
        match self {
            Self::Subtle => 0.40,
            Self::Medium => 0.85,
            Self::Strong => 1.35,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiDensity {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

impl UiDensity {
    pub fn row_scale(self) -> f32 {
        match self {
            Self::Compact => 0.88,
            Self::Comfortable => 1.0,
            Self::Spacious => 1.12,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LogLevel {
    Off,
    Error,
    #[default]
    Warn,
    Info,
    Debug,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryBudget {
    pub dock_icon_max_entries: usize,
    pub dock_icon_max_bytes: usize,
    pub launchpad_raw_icon_max_entries: usize,
    pub launchpad_raw_icon_max_bytes: usize,
    pub spotlight_icon_max_entries: usize,
    pub icon_extract_px: u32,
    pub media_artwork_max_px: u32,
    pub media_max_cached_sessions: usize,
    pub cache_ttl_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerformanceConfig {
    #[serde(default = "default_true")]
    pub hardware_acceleration: bool,
    #[serde(default = "default_cache_limit_mb")]
    pub cache_limit_mb: u32,
}

fn default_cache_limit_mb() -> u32 {
    64
}

impl Default for PerformanceConfig {
    fn default() -> Self {
        Self {
            hardware_acceleration: true,
            cache_limit_mb: default_cache_limit_mb(),
        }
    }
}

impl PerformanceConfig {
    pub fn memory_budget(&self) -> MemoryBudget {
        self.memory_budget_for(PerformanceProfile::current())
    }

    fn memory_budget_for(&self, profile: PerformanceProfile) -> MemoryBudget {
        let total_limit_bytes = (self.cache_limit_mb.clamp(8, 256) as usize) * 1024 * 1024;
        let dock_bytes_cap = match profile {
            PerformanceProfile::LowResource => 3 * 1024 * 1024,
            PerformanceProfile::Balanced => 8 * 1024 * 1024,
            PerformanceProfile::HighQuality => 16 * 1024 * 1024,
        };
        let lp_bytes_cap = match profile {
            PerformanceProfile::LowResource => 2 * 1024 * 1024,
            PerformanceProfile::Balanced => 4 * 1024 * 1024,
            PerformanceProfile::HighQuality => 8 * 1024 * 1024,
        };
        let (lp_entries, spotlight_entries, icon_px, art_px, media_sessions, ttl_secs) =
            match profile {
                PerformanceProfile::LowResource => (40, 24, 96, 96, 2, 120),
                PerformanceProfile::Balanced => (64, 40, 128, 128, 4, 300),
                PerformanceProfile::HighQuality => (128, 64, 192, 160, 6, 600),
            };
        MemoryBudget {
            dock_icon_max_entries: profile.max_icon_cache(),
            dock_icon_max_bytes: dock_bytes_cap.min(total_limit_bytes / 4),
            launchpad_raw_icon_max_entries: lp_entries,
            launchpad_raw_icon_max_bytes: lp_bytes_cap.min(total_limit_bytes / 4),
            spotlight_icon_max_entries: spotlight_entries,
            icon_extract_px: icon_px,
            media_artwork_max_px: art_px,
            media_max_cached_sessions: media_sessions,
            cache_ttl_secs: ttl_secs,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub reduced_motion: bool,
    #[serde(default = "default_true")]
    pub respect_os_reduced_motion: bool,
    #[serde(default = "default_anim_intensity")]
    pub intensity: f32,
    /// Motion blur behind the mouse pointer. Off by default: it needs a thread of its own.
    #[serde(default)]
    pub cursor_blur: bool,
    #[serde(default = "default_cursor_blur_length_ms")]
    pub cursor_blur_length_ms: u32,
    #[serde(default = "default_cursor_blur_strength_pct")]
    pub cursor_blur_strength_pct: u32,
    /// Slower movement stays sharp; centimeters per second.
    #[serde(default = "default_cursor_blur_min_speed")]
    pub cursor_blur_min_speed: u32,
    /// Also over fullscreen programs and games. Off by default: a window above a game can cost it
    /// frames and add delay.
    #[serde(default)]
    pub cursor_blur_fullscreen: bool,
}

fn clamp_finite_f32(val: f32, min: f32, max: f32, default: f32) -> f32 {
    if val.is_finite() {
        val.clamp(min, max)
    } else {
        default.clamp(min, max)
    }
}

fn default_anim_intensity() -> f32 {
    1.0
}

fn default_cursor_blur_length_ms() -> u32 {
    70
}

fn default_cursor_blur_strength_pct() -> u32 {
    75
}

fn default_cursor_blur_min_speed() -> u32 {
    20
}

impl Default for AnimationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            reduced_motion: false,
            respect_os_reduced_motion: true,
            intensity: default_anim_intensity(),
            cursor_blur: false,
            cursor_blur_length_ms: default_cursor_blur_length_ms(),
            cursor_blur_strength_pct: default_cursor_blur_strength_pct(),
            cursor_blur_min_speed: default_cursor_blur_min_speed(),
            cursor_blur_fullscreen: false,
        }
    }
}

impl AnimationConfig {
    pub fn effective_enabled(&self, os_reduced_motion: bool) -> bool {
        if !self.enabled || self.reduced_motion {
            return false;
        }
        if self.respect_os_reduced_motion && os_reduced_motion {
            return false;
        }
        true
    }

    pub fn effective_intensity(&self) -> f32 {
        clamp_finite_f32(self.intensity, 0.25, 1.5, default_anim_intensity())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotificationBannerPosition {
    #[default]
    TopRight,
    TopCenter,
    BottomRight,
    BottomLeft,
    BottomCenter,
}

impl NotificationBannerPosition {
    pub const ALL: &'static [Self] = &[
        Self::TopRight,
        Self::TopCenter,
        Self::BottomRight,
        Self::BottomLeft,
        Self::BottomCenter,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::TopRight => "notif.pos_top_right",
            Self::TopCenter => "notif.pos_top_center",
            Self::BottomRight => "notif.pos_bottom_right",
            Self::BottomLeft => "notif.pos_bottom_left",
            Self::BottomCenter => "notif.pos_bottom_center",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub update_notifications: bool,
    #[serde(default)]
    pub sounds_enabled: bool,
    #[serde(default = "default_true")]
    pub battery_alerts: bool,
    /// Pause the players when an AirPods or Beats bud comes out. Off by default: it keeps the
    /// Bluetooth scan running while such earphones are connected.
    #[serde(default)]
    pub pause_on_ear_removal: bool,
    #[serde(default = "default_true")]
    pub media_toast: bool,
    /// Opt-in Windows Notification Bridge (portable: reads the Windows notification database).
    #[serde(default)]
    pub windows_bridge_enabled: bool,
    /// Shows incoming bridged Windows notifications as GlassShell Liquid Glass banners.
    #[serde(default = "default_true")]
    pub show_windows_banners: bool,
    #[serde(default)]
    pub banner_position: NotificationBannerPosition,
    /// Shows a brief layout pill (`EN`/`RU`/`UK`) inside Glass Island (or beside banners when Island is off).
    #[serde(default = "default_true")]
    pub layout_flash_enabled: bool,
    /// Keeps a compact click-through (`WS_EX_TRANSPARENT`) layout badge above all normal windows.
    #[serde(default)]
    pub layout_always_on_top: bool,
    #[serde(default = "default_true")]
    pub layout_hide_fullscreen: bool,
    /// Automatically silences floating banners & chimes during fullscreen games while keeping
    /// Notification Center populated.
    #[serde(default = "default_true")]
    pub game_silence: bool,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            update_notifications: true,
            sounds_enabled: false,
            battery_alerts: true,
            pause_on_ear_removal: false,
            media_toast: true,
            windows_bridge_enabled: false,
            show_windows_banners: true,
            banner_position: NotificationBannerPosition::TopRight,
            layout_flash_enabled: true,
            layout_always_on_top: false,
            layout_hide_fullscreen: true,
            game_silence: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivacyConfig {
    /// Telemetry is strictly opt-in and OFF by default; GlassShell collects zero hidden telemetry.
    #[serde(default)]
    pub telemetry_enabled: bool,
    #[serde(default)]
    pub log_level: LogLevel,
    #[serde(default)]
    pub diagnostic_mode: bool,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            telemetry_enabled: false,
            log_level: LogLevel::Warn,
            diagnostic_mode: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateConfig {
    #[serde(default)]
    pub channel: UpdateChannel,
    #[serde(default = "default_true")]
    pub auto_check: bool,
    #[serde(default = "default_true")]
    pub auto_backup_before_update: bool,
    #[serde(default)]
    pub skipped_version: String,
    #[serde(default = "default_repo_owner")]
    pub repo_owner: String,
    #[serde(default = "default_repo_name")]
    pub repo_name: String,
    #[serde(default)]
    pub custom_update_source_enabled: bool,
    #[serde(default = "default_true")]
    pub updates_enabled: bool,
}

fn default_repo_owner() -> String {
    DEFAULT_REPO_OWNER.to_string()
}
fn default_repo_name() -> String {
    DEFAULT_REPO_NAME.to_string()
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            channel: UpdateChannel::Stable,
            auto_check: true,
            auto_backup_before_update: true,
            skipped_version: String::new(),
            repo_owner: default_repo_owner(),
            repo_name: default_repo_name(),
            custom_update_source_enabled: false,
            updates_enabled: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupConfig {
    #[serde(default = "default_true")]
    pub auto_backup_before_update: bool,
    #[serde(default = "default_max_backups")]
    pub max_backups: usize,
    #[serde(default)]
    pub custom_backup_dir: String,
}

fn default_max_backups() -> usize {
    10
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            auto_backup_before_update: true,
            max_backups: default_max_backups(),
            custom_backup_dir: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub general: GeneralConfig,
    #[serde(default)]
    pub dock: DockConfig,
    #[serde(default)]
    pub topbar: TopBarConfig,
    #[serde(default)]
    pub theme: ThemeConfig,
    #[serde(default)]
    pub media: MediaConfig,
    #[serde(default)]
    pub battery: BatteryConfig,
    #[serde(default)]
    pub powertools: PowerToolsConfig,
    #[serde(default)]
    pub performance: PerformanceConfig,
    #[serde(default)]
    pub animations: AnimationConfig,
    #[serde(default)]
    pub notifications: NotificationConfig,
    #[serde(default)]
    pub privacy: PrivacyConfig,
    #[serde(default)]
    pub updates: UpdateConfig,
    #[serde(default)]
    pub backup: BackupConfig,
    #[serde(default)]
    pub control_center: ControlCenterConfig,
    #[serde(default)]
    pub widgets: WidgetsConfig,
    #[serde(default)]
    pub wallpaper: WallpaperConfig,
    #[serde(default)]
    pub start_menu: StartMenuConfig,
}

pub const START_MENU_MIN_WIDTH: f32 = 600.0;
pub const START_MENU_MAX_WIDTH: f32 = 1400.0;
pub const START_MENU_MIN_HEIGHT: f32 = 500.0;
pub const START_MENU_MAX_HEIGHT: f32 = 1000.0;

/// Geometry and size locking for GlassShell's Start Menu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartMenuConfig {
    #[serde(default = "default_start_menu_width")]
    pub width: f32,
    #[serde(default = "default_start_menu_height")]
    pub height: f32,
    #[serde(default)]
    pub size_locked: bool,
    /// Show the Recent files section on the Start Menu home view.
    #[serde(default = "default_true")]
    pub show_recent: bool,
    /// Keep the Dock visible while the Start Menu is open.
    #[serde(default)]
    pub always_show_dock: bool,
    /// Screen where the Start Menu opens; defaults to following the pointer.
    #[serde(default = "default_start_menu_monitor_mode")]
    pub monitor_mode: DockMonitorMode,
    #[serde(default)]
    pub monitor_index: usize,
}

impl Default for StartMenuConfig {
    fn default() -> Self {
        Self {
            width: default_start_menu_width(),
            height: default_start_menu_height(),
            size_locked: false,
            show_recent: true,
            always_show_dock: false,
            monitor_mode: DockMonitorMode::Follow,
            monitor_index: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperMode {
    #[default]
    Picture,
    SolidColor,
    Slideshow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperFit {
    #[default]
    Fill,
    Fit,
    Stretch,
    Tile,
    Center,
    Span,
}

impl WallpaperFit {
    pub const ALL: &'static [Self] = &[
        Self::Fill,
        Self::Fit,
        Self::Stretch,
        Self::Tile,
        Self::Center,
        Self::Span,
    ];

    /// Maps to documented Windows `HKCU\Control Panel\Desktop` `(WallpaperStyle, TileWallpaper)`.
    pub const fn registry_style_and_tile(self) -> (&'static str, &'static str) {
        match self {
            Self::Fill => ("10", "0"),
            Self::Fit => ("6", "0"),
            Self::Stretch => ("2", "0"),
            Self::Tile => ("0", "1"),
            Self::Center => ("0", "0"),
            Self::Span => ("22", "0"),
        }
    }

    pub fn from_registry_style_and_tile(style: &str, tile: &str) -> Self {
        if tile.trim() == "1" {
            return Self::Tile;
        }
        match style.trim() {
            "6" => Self::Fit,
            "2" => Self::Stretch,
            "0" => Self::Center,
            "22" => Self::Span,
            _ => Self::Fill,
        }
    }
}

pub const WALLPAPER_SLIDESHOW_INTERVALS: &[u32] = &[1, 10, 30, 60, 360, 1440];
pub const MAX_WALLPAPER_SLIDESHOW_FOLDERS: usize = 16;

fn default_solid_wallpaper_color() -> [u8; 3] {
    [26, 26, 28]
}

fn default_slideshow_interval_mins() -> u32 {
    30
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperConfig {
    pub mode: WallpaperMode,
    pub fit: WallpaperFit,
    pub solid_color: [u8; 3],
    pub active_wallpaper: String,
    pub auto_accent_from_wallpaper: bool,
    pub day_wallpaper: String,
    pub night_wallpaper: String,
    pub dim_pct: u8,
    pub blur_pct: u8,
    /// Empty string means the bundled GlassShell Pack (`Wallpapers/`).
    pub slideshow_folder: String,
    pub slideshow_extra_folders: Vec<String>,
    pub slideshow_interval_mins: u32,
    pub slideshow_shuffle: bool,
    pub slideshow_pause_on_battery: bool,
    pub previous_windows_wallpaper: String,
    pub previous_windows_solid_color: Option<[u8; 3]>,
    pub per_monitor_wallpapers: BTreeMap<String, String>,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            mode: WallpaperMode::Picture,
            fit: WallpaperFit::Fill,
            solid_color: default_solid_wallpaper_color(),
            active_wallpaper: String::new(),
            auto_accent_from_wallpaper: false,
            day_wallpaper: String::new(),
            night_wallpaper: String::new(),
            dim_pct: 0,
            blur_pct: 0,
            slideshow_folder: String::new(),
            slideshow_extra_folders: Vec::new(),
            slideshow_interval_mins: default_slideshow_interval_mins(),
            slideshow_shuffle: false,
            slideshow_pause_on_battery: true,
            previous_windows_wallpaper: String::new(),
            previous_windows_solid_color: None,
            per_monitor_wallpapers: BTreeMap::new(),
        }
    }
}

impl WallpaperConfig {
    pub fn validate_and_clamp(&mut self) {
        self.dim_pct = self.dim_pct.min(40);
        self.blur_pct = self.blur_pct.min(100);
        self.slideshow_interval_mins = self.slideshow_interval_mins.clamp(1, 1440);
        self.slideshow_extra_folders
            .retain(|s| !s.trim().is_empty() && !s.contains('\0'));
        self.slideshow_extra_folders
            .truncate(MAX_WALLPAPER_SLIDESHOW_FOLDERS);
        self.per_monitor_wallpapers
            .retain(|k, v| !k.trim().is_empty() && !v.trim().is_empty() && !v.contains('\0'));
    }

    /// Resolves the configured Day/Night wallpaper path matching `dark_mode`.
    /// Returns `None` if no pair entry is assigned for the target polarity.
    pub fn resolve_day_night_path(&self, dark_mode: bool) -> Option<&str> {
        let raw = if dark_mode {
            self.night_wallpaper.trim()
        } else {
            self.day_wallpaper.trim()
        };
        if raw.is_empty() {
            None
        } else {
            Some(raw)
        }
    }
}

pub const DEFAULT_CONTROL_CENTER_TILES: &[&str] = &[
    "wifi",
    "bluetooth",
    "focus_dnd",
    "night_light",
    "energy_saver",
    "theme",
    "awake",
    "airplane",
    "hotspot",
    "projection",
    "accessibility",
    "studio",
];

pub const DEFAULT_HIDDEN_CONTROL_CENTER_TILES: &[&str] = &[];

/// Custom application shortcut tile shown inside Control Center (launched directly by `.exe`/`.lnk`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlCenterAppTile {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub args: String,
}

/// User-customizable Control Center layout & quick-launch apps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlCenterConfig {
    #[serde(default = "default_cc_tile_order")]
    pub tile_order: Vec<String>,
    #[serde(default = "default_cc_hidden_tiles")]
    pub hidden_tiles: Vec<String>,
    #[serde(default)]
    pub custom_apps: Vec<ControlCenterAppTile>,
    #[serde(default = "default_true")]
    pub show_media_card: bool,
}

fn default_cc_tile_order() -> Vec<String> {
    DEFAULT_CONTROL_CENTER_TILES
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

fn default_cc_hidden_tiles() -> Vec<String> {
    DEFAULT_HIDDEN_CONTROL_CENTER_TILES
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

impl Default for ControlCenterConfig {
    fn default() -> Self {
        Self {
            tile_order: default_cc_tile_order(),
            hidden_tiles: default_cc_hidden_tiles(),
            custom_apps: Vec::new(),
            show_media_card: true,
        }
    }
}

impl ControlCenterConfig {
    pub fn normalized_tile_order(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(DEFAULT_CONTROL_CENTER_TILES.len());
        for id in &self.tile_order {
            if DEFAULT_CONTROL_CENTER_TILES.contains(&id.as_str())
                && !out.iter().any(|existing: &String| existing == id)
            {
                out.push(id.clone());
            }
        }
        for &id in DEFAULT_CONTROL_CENTER_TILES {
            if !out.iter().any(|existing| existing == id) {
                out.push(id.to_string());
            }
        }
        out
    }

    pub fn visible_tiles(&self) -> Vec<String> {
        self.normalized_tile_order()
            .into_iter()
            .filter(|id| !self.hidden_tiles.iter().any(|h| h == id))
            .collect()
    }

    pub fn is_tile_hidden(&self, id: &str) -> bool {
        self.hidden_tiles.iter().any(|h| h == id)
    }

    pub fn toggle_tile_visibility(&mut self, id: &str) {
        if !DEFAULT_CONTROL_CENTER_TILES.contains(&id) {
            return;
        }
        if let Some(pos) = self.hidden_tiles.iter().position(|h| h == id) {
            self.hidden_tiles.remove(pos);
        } else {
            // Keep at least 1 control visible so the grid is never empty.
            if self.visible_tiles().len() > 1 {
                self.hidden_tiles.push(id.to_string());
            }
        }
    }

    pub fn move_tile(&mut self, id: &str, delta: isize) {
        let mut order = self.normalized_tile_order();
        let Some(idx) = order.iter().position(|t| t == id) else {
            return;
        };
        let next = (idx as isize + delta).clamp(0, order.len().saturating_sub(1) as isize) as usize;
        if next != idx {
            let item = order.remove(idx);
            order.insert(next, item);
            self.tile_order = order;
        }
    }

    pub fn add_custom_app(&mut self, name: String, path: String, args: String) -> bool {
        let clean_path = path.trim();
        if clean_path.is_empty() || self.custom_apps.len() >= 16 {
            return false;
        }
        if self
            .custom_apps
            .iter()
            .any(|a| a.path.eq_ignore_ascii_case(clean_path))
        {
            return false;
        }
        let clean_name = if name.trim().is_empty() {
            Path::new(clean_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("App")
                .to_string()
        } else {
            name.trim().to_string()
        };
        self.custom_apps.push(ControlCenterAppTile {
            name: clean_name,
            path: clean_path.to_string(),
            args,
        });
        true
    }

    pub fn validate_and_clamp(&mut self) {
        self.tile_order = self.normalized_tile_order();
        self.hidden_tiles
            .retain(|id| DEFAULT_CONTROL_CENTER_TILES.contains(&id.as_str()));
        if self.visible_tiles().is_empty() {
            self.hidden_tiles.clear();
        }
        self.custom_apps.retain(|a| !a.path.trim().is_empty());
        if self.custom_apps.len() > 16 {
            self.custom_apps.truncate(16);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatteryDisplayMode {
    IconAndPercent,
    IconOnly,
    PercentOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryConfig {
    #[serde(default = "default_true")]
    pub show_percentage: bool,
    #[serde(default)]
    pub display_mode: Option<BatteryDisplayMode>,
    #[serde(default = "default_true")]
    pub colorize_icon: bool,
    #[serde(default = "default_low_battery_alert_pct")]
    pub low_battery_alert_pct: u8,
}

impl BatteryConfig {
    /// Resolves the active TopBar battery display mode, preserving legacy
    /// `show_percentage = false` configs as `IconOnly`.
    pub fn effective_display_mode(&self) -> BatteryDisplayMode {
        self.display_mode.unwrap_or(if self.show_percentage {
            BatteryDisplayMode::IconAndPercent
        } else {
            BatteryDisplayMode::IconOnly
        })
    }

    pub fn set_display_mode(&mut self, mode: BatteryDisplayMode) {
        self.display_mode = Some(mode);
        self.show_percentage = mode != BatteryDisplayMode::IconOnly;
    }

    /// `true` when the charge has just dropped to the user's warning level. `prev` is the last
    /// known `(on_ac, percent)`. A level of 0 turns the warning off.
    pub fn crossed_low_battery(&self, on_ac: bool, pct: u8, prev: Option<(bool, u8)>) -> bool {
        let level = self.low_battery_alert_pct;
        level > 0
            && !on_ac
            && pct <= level
            && prev.is_some_and(|(was_ac, was_pct)| was_ac || was_pct > level)
    }
}

fn default_low_battery_alert_pct() -> u8 {
    20
}

impl Default for BatteryConfig {
    fn default() -> Self {
        Self {
            show_percentage: true,
            display_mode: Some(BatteryDisplayMode::IconAndPercent),
            colorize_icon: true,
            low_battery_alert_pct: default_low_battery_alert_pct(),
        }
    }
}

/// Largest shift of the lyrics against the music, either way.
pub const LYRICS_OFFSET_MAX_MS: i32 = 3_000;

/// What every surface that shows lyrics follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LyricsPrefs {
    pub enabled: bool,
    pub words: bool,
    pub offset_ms: i32,
}

impl MediaConfig {
    pub fn lyrics(&self) -> LyricsPrefs {
        LyricsPrefs {
            enabled: self.lyrics_enabled,
            words: self.lyrics_words,
            offset_ms: self
                .lyrics_offset_ms
                .clamp(-LYRICS_OFFSET_MAX_MS, LYRICS_OFFSET_MAX_MS),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaConfig {
    #[serde(default = "default_true")]
    pub show_track_toast: bool,
    #[serde(default)]
    pub show_in_topbar: bool,
    /// The sound wave in the opened player of the Top Bar.
    #[serde(default)]
    pub visualizer_in_player: bool,
    /// The small wave next to the track name in the Top Bar.
    #[serde(default)]
    pub visualizer_in_topbar: bool,
    #[serde(default = "default_true")]
    pub visualizer_in_island: bool,
    #[serde(default = "default_true")]
    pub visualizer_in_widget: bool,
    /// The page of the opened player: the lyrics. Remembered between openings.
    #[serde(default)]
    pub lyrics_in_player: bool,
    /// Synced lyrics in the Glass Island, the player and the music widget. Off by default: the
    /// title and the artist of the song are sent to lrclib.net, and to lrcmux.dev if it has none.
    #[serde(default)]
    pub lyrics_enabled: bool,
    /// Fill the line word by word, when the song has word times.
    #[serde(default = "default_true")]
    pub lyrics_words: bool,
    /// Shifts the lyrics against the music: plus shows them earlier.
    #[serde(default)]
    pub lyrics_offset_ms: i32,
    /// The wave in the "now playing" banner.
    #[serde(default)]
    pub visualizer_in_banner: bool,
    /// Pulses the edge of the opened player in the Top Bar on beats.
    #[serde(default = "default_true")]
    pub visualizer_beat_border: bool,
    #[serde(default = "default_true")]
    pub beat_border_in_island: bool,
    #[serde(default = "default_true")]
    pub beat_border_in_widget: bool,
    #[serde(default)]
    pub beat_rim_intensity: BeatRimIntensity,
    #[serde(default)]
    pub visualizer_palette: VisualizerPalette,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visualizer_duo: Option<[[u8; 3]; 2]>,
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            show_track_toast: true,
            show_in_topbar: false,
            visualizer_in_player: false,
            visualizer_in_topbar: false,
            visualizer_in_island: true,
            visualizer_in_widget: true,
            lyrics_in_player: false,
            lyrics_enabled: false,
            lyrics_words: true,
            lyrics_offset_ms: 0,
            visualizer_in_banner: false,
            visualizer_beat_border: true,
            beat_border_in_island: true,
            beat_border_in_widget: true,
            beat_rim_intensity: BeatRimIntensity::Medium,
            visualizer_palette: VisualizerPalette::AlbumArt,
            visualizer_duo: None,
        }
    }
}

/// Optional built-in native PowerTools utilities. Every module is OFF by default (0% overhead until enabled).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PowerToolsConfig {
    #[serde(default)]
    pub always_on_top: bool,
    #[serde(default)]
    pub awake: bool,
    #[serde(default)]
    pub color_picker: bool,
    #[serde(default)]
    pub window_hopper: bool,
    #[serde(default)]
    pub plain_text_paste: bool,
    #[serde(default)]
    pub light_switch: bool,
    #[serde(default = "default_day_hour")]
    pub light_switch_day_hour: u8,
    #[serde(default = "default_night_hour")]
    pub light_switch_night_hour: u8,
    #[serde(default)]
    pub screen_ruler: bool,
    #[serde(default)]
    pub fancy_zones: bool,
    #[serde(default)]
    pub power_display: bool,
    #[serde(default)]
    pub grab_and_move: bool,
    #[serde(default)]
    pub clipboard_history: bool,
    #[serde(default)]
    pub quick_look: bool,
    #[serde(default)]
    pub center_window: bool,
    /// Custom Alt+Tab live DWM window switcher (`true` by default; bypasses exclusive D3D games).
    #[serde(default = "default_true")]
    pub alt_tab_switcher: bool,
}

fn default_day_hour() -> u8 {
    7
}
fn default_night_hour() -> u8 {
    19
}

impl Default for PowerToolsConfig {
    fn default() -> Self {
        Self {
            always_on_top: false,
            awake: false,
            color_picker: false,
            window_hopper: false,
            plain_text_paste: false,
            light_switch: false,
            light_switch_day_hour: default_day_hour(),
            light_switch_night_hour: default_night_hour(),
            screen_ruler: false,
            fancy_zones: false,
            power_display: false,
            grab_and_move: false,
            clipboard_history: false,
            quick_look: false,
            center_window: false,
            alt_tab_switcher: true,
        }
    }
}

/// The GlassShell surface a `Win` tap opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WinKeyTarget {
    /// The logo menu of the Top Bar.
    Menu,
    #[default]
    Start,
    Launchpad,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneralConfig {
    #[serde(default = "default_lang_auto")]
    pub language: String,
    #[serde(default)]
    pub autostart: bool,
    #[serde(default = "default_true")]
    pub enable_watchdog: bool,
    #[serde(default = "default_true")]
    pub auto_hide_fullscreen: bool,
    #[serde(default = "default_true")]
    pub spotlight_enabled: bool,
    #[serde(default = "default_true")]
    pub launchpad_enabled: bool,
    #[serde(default)]
    pub confirm_destructive_actions: bool,
    /// Switches the keyboard layout ourselves when Windows missed its own shortcut.
    /// Off by default: it needs a keyboard hook.
    #[serde(default)]
    pub layout_switch_assist: bool,
    #[serde(default)]
    pub launchpad_pinned_apps: Vec<String>,
    /// Pinned in the GlassShell Start menu; empty means "show the Launchpad and Dock pins".
    #[serde(default)]
    pub start_pinned_apps: Vec<String>,
    /// What a lone `Win` tap opens while `win_key_opens_menu` is on.
    #[serde(default)]
    pub win_key_target: WinKeyTarget,
    #[serde(default)]
    pub first_run_preset_applied: bool,
    #[serde(default)]
    pub last_seen_whats_new_version: String,
    #[serde(default = "default_true")]
    pub haptics_enabled: bool,
    /// When `true`, tapping `Win` alone (with zero chord keys/mouse) opens `win_key_target`
    /// instead of the Windows Start menu.
    #[serde(default = "default_true")]
    pub win_key_opens_menu: bool,
    /// When `true`, the one-time legacy `%APPDATA%\GlassShell` migration prompt has been handled.
    #[serde(default)]
    pub legacy_appdata_prompt_dismissed: bool,
    /// Programs hidden from Launchpad, by name in lower case.
    #[serde(default)]
    pub launchpad_hidden: Vec<String>,
    /// How often each program was started from Launchpad, by name in lower case. Search shows the
    /// ones used most first.
    #[serde(default)]
    pub launchpad_launches: std::collections::BTreeMap<String, u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DockMonitorMode {
    #[default]
    Primary,
    Specific,
    /// Moves to the screen whose bottom edge the pointer rests on.
    Follow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TopBarMonitorMode {
    #[default]
    Primary,
    Specific,
    All,
    /// One bar stretched over two screens: the left part on one, the right part on another.
    Split,
}

/// Where the middle of a split TopBar goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SplitCenter {
    Left,
    Right,
    #[default]
    All,
    /// On the left screen, pushed against the edge the two screens share.
    Seam,
}

/// Which parts of the TopBar one screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoneMask {
    pub left: bool,
    pub center: bool,
    pub right: bool,
}

impl ZoneMask {
    pub const FULL: Self = Self {
        left: true,
        center: true,
        right: true,
    };

    pub fn is_empty(self) -> bool {
        !(self.left || self.center || self.right)
    }
}

/// The screens showing the left and the right part. `xs` are the screens' left edges; a choice
/// that is missing or unplugged falls back to the leftmost / rightmost screen.
pub fn topbar_split_screens(
    xs: &[i32],
    left: Option<usize>,
    right: Option<usize>,
) -> (usize, usize) {
    let edge = |rightmost: bool, skip: Option<usize>| {
        let all = (0..xs.len()).filter(|i| Some(*i) != skip);
        if rightmost {
            all.max_by_key(|&i| xs[i]).unwrap_or(0)
        } else {
            all.min_by_key(|&i| xs[i]).unwrap_or(0)
        }
    };
    let chosen = |c: Option<usize>| c.filter(|&i| i < xs.len());
    let l = chosen(left).unwrap_or_else(|| edge(false, chosen(right)));
    let r = chosen(right)
        .filter(|&i| i != l)
        .unwrap_or_else(|| edge(true, Some(l)));
    (l, r)
}

pub fn topbar_zone_mask(center: SplitCenter, screen: usize, left: usize, right: usize) -> ZoneMask {
    if left == right {
        return ZoneMask::FULL;
    }
    ZoneMask {
        left: screen == left,
        center: match center {
            SplitCenter::Left | SplitCenter::Seam => screen == left,
            SplitCenter::Right => screen == right,
            SplitCenter::All => true,
        },
        right: screen == right,
    }
}

/// Resolves the 0-based monitor index (in `enumerate_monitors()` order, where 0 is primary)
/// for the Dock, falling back to primary (`0`) if a configured specific monitor is disconnected.
pub fn resolve_dock_monitor_index(
    mode: DockMonitorMode,
    index: usize,
    monitor_count: usize,
) -> usize {
    if monitor_count == 0 {
        return 0;
    }
    match mode {
        // The Dock tracks the followed screen itself; this is where it starts.
        DockMonitorMode::Primary | DockMonitorMode::Follow => 0,
        DockMonitorMode::Specific => {
            if index < monitor_count {
                index
            } else {
                0
            }
        }
    }
}

/// Resolves the 0-based monitor index for the primary TopBar instance.
pub fn resolve_topbar_primary_index(
    mode: TopBarMonitorMode,
    index: usize,
    monitor_count: usize,
) -> usize {
    if monitor_count == 0 {
        return 0;
    }
    match mode {
        TopBarMonitorMode::Primary | TopBarMonitorMode::All | TopBarMonitorMode::Split => 0,
        TopBarMonitorMode::Specific => {
            if index < monitor_count {
                index
            } else {
                0
            }
        }
    }
}

/// Returns `true` when secondary TopBar instances should be spawned on non-primary monitors.
pub fn topbar_uses_secondary_monitors(mode: TopBarMonitorMode) -> bool {
    matches!(mode, TopBarMonitorMode::All | TopBarMonitorMode::Split)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DockConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub monitor_mode: DockMonitorMode,
    #[serde(default)]
    pub monitor_index: usize,
    #[serde(default = "default_icon_size")]
    pub icon_size: f32,
    #[serde(default = "default_max_icon_size")]
    pub max_icon_size: f32,
    #[serde(default = "default_magnification_range")]
    pub magnification_range: f32,
    #[serde(default = "default_icon_spacing")]
    pub icon_spacing: f32,
    #[serde(default = "default_padding_x")]
    pub padding_x: f32,
    #[serde(default = "default_padding_y")]
    pub padding_y: f32,
    #[serde(default = "default_bottom_margin")]
    pub bottom_margin: f32,
    #[serde(default = "default_corner_radius")]
    pub corner_radius: f32,
    #[serde(default = "default_true")]
    pub hide_windows_taskbar: bool,
    #[serde(default = "default_true")]
    pub auto_hide_fullscreen: bool,
    #[serde(default = "default_true")]
    pub auto_hide_maximized: bool,
    #[serde(default = "default_true")]
    pub auto_hide: bool,
    #[serde(default = "default_true")]
    pub always_show_on_desktop: bool,
    #[serde(default = "default_true")]
    pub reserve_work_area: bool,
    #[serde(default = "default_slide_speed")]
    pub slide_speed: f32,
    #[serde(default = "default_auto_hide_delay_ms")]
    pub auto_hide_delay_ms: u32,
    #[serde(default = "default_reveal_delay_ms")]
    pub reveal_delay_ms: u32,
    /// Part of the bottom edge, centered on each screen, that brings a hidden Dock back.
    #[serde(default = "default_reveal_width_percent")]
    pub reveal_width_percent: u32,
    #[serde(default = "default_true")]
    pub show_start_button: bool,
    #[serde(default = "default_true")]
    pub show_launchpad_button: bool,
    #[serde(default = "default_true")]
    pub show_search_button: bool,
    #[serde(default)]
    pub show_right_section: bool,
    #[serde(default)]
    pub show_calendar_tile: bool,
    #[serde(default)]
    pub show_recycle_bin: bool,
    #[serde(default = "default_true")]
    pub show_running_indicators: bool,
    #[serde(default = "default_true")]
    pub show_tooltips: bool,
    #[serde(default = "default_true")]
    pub show_window_previews: bool,
    #[serde(default = "default_preview_card_size")]
    pub preview_card_size: f32,
    #[serde(default)]
    pub preview_compact_mode: bool,
    #[serde(default = "default_preview_max_visible")]
    pub preview_max_visible: usize,
    #[serde(default = "default_preview_show_delay_ms")]
    pub preview_show_delay_ms: u32,
    #[serde(default = "default_preview_hide_delay_ms")]
    pub preview_hide_delay_ms: u32,
    #[serde(default = "default_true")]
    pub preview_media_controls: bool,
    #[serde(default)]
    pub show_minimized_windows: bool,
    /// Cursor catchlight drawn along the Dock pill rim.
    #[serde(default)]
    pub cursor_glint: DockGlintStyle,
    /// Opt-in beat-reactive outer border glow on the Dock pill while media plays (0% CPU at idle).
    #[serde(default)]
    pub visualizer_beat_border: bool,
    #[serde(default = "default_pinned_apps")]
    pub pinned_apps: Vec<PinnedApp>,
}

/// A saved city entry shared between TopBar Weather and Desktop Weather widgets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedWeatherCity {
    pub name: String,
    #[serde(default)]
    pub subtitle: String,
    pub latitude: f64,
    pub longitude: f64,
    #[serde(default)]
    pub name_lang: String,
}

impl SavedWeatherCity {
    pub fn matches_coords(&self, lat: f64, lon: f64) -> bool {
        (self.latitude - lat).abs() < 0.05 && (self.longitude - lon).abs() < 0.05
    }
}

/// Optional Weather widget settings (strictly opt-in, OFF by default, zero geolocation).
/// Uses the free Open-Meteo international weather & geocoding API for user-chosen cities/villages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct WeatherConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub city_name: String,
    #[serde(default)]
    pub city_subtitle: String,
    #[serde(default)]
    pub latitude: f64,
    #[serde(default)]
    pub longitude: f64,
    #[serde(default)]
    pub has_coords: bool,
    #[serde(default)]
    pub use_fahrenheit: bool,
    #[serde(default)]
    pub saved_cities: Vec<SavedWeatherCity>,
}

impl WeatherConfig {
    pub const MAX_SAVED_CITIES: usize = 8;

    /// Ensures `saved_cities` and primary TopBar city fields stay valid, deduplicated, and synced.
    pub fn ensure_synced(&mut self) {
        let mut deduped: Vec<SavedWeatherCity> = Vec::with_capacity(self.saved_cities.len());
        for mut city in self.saved_cities.drain(..) {
            city.name = city.name.trim().to_string();
            city.subtitle = city.subtitle.trim().to_string();
            if city.name.is_empty() || !city.latitude.is_finite() || !city.longitude.is_finite() {
                continue;
            }
            city.latitude = city.latitude.clamp(-90.0, 90.0);
            city.longitude = city.longitude.clamp(-180.0, 180.0);
            if city.name.chars().count() > 64 {
                city.name = city.name.chars().take(64).collect();
            }
            if city.subtitle.chars().count() > 96 {
                city.subtitle = city.subtitle.chars().take(96).collect();
            }
            let dup = deduped.iter().any(|c| {
                c.matches_coords(city.latitude, city.longitude)
                    || c.name.eq_ignore_ascii_case(&city.name)
            });
            if !dup {
                deduped.push(city);
                if deduped.len() >= Self::MAX_SAVED_CITIES {
                    break;
                }
            }
        }
        self.saved_cities = deduped;

        let primary_valid = self.has_coords
            && !self.city_name.trim().is_empty()
            && self.latitude.is_finite()
            && self.longitude.is_finite();
        if primary_valid {
            self.city_name = self.city_name.trim().to_string();
            self.city_subtitle = self.city_subtitle.trim().to_string();
            let exists = self
                .saved_cities
                .iter()
                .any(|c| c.matches_coords(self.latitude, self.longitude));
            if !exists {
                if self.saved_cities.len() >= Self::MAX_SAVED_CITIES {
                    self.saved_cities.pop();
                }
                self.saved_cities.insert(
                    0,
                    SavedWeatherCity {
                        name: self.city_name.clone(),
                        subtitle: self.city_subtitle.clone(),
                        latitude: self.latitude,
                        longitude: self.longitude,
                        name_lang: String::new(),
                    },
                );
            }
        } else if let Some(first) = self.saved_cities.first().cloned() {
            self.city_name = first.name;
            self.city_subtitle = first.subtitle;
            self.latitude = first.latitude;
            self.longitude = first.longitude;
            self.has_coords = true;
        }
    }

    pub fn is_primary_city(&self, city: &SavedWeatherCity) -> bool {
        self.has_coords && city.matches_coords(self.latitude, self.longitude)
    }

    /// Adds a city to `saved_cities` (or updates an existing match) and optionally makes it the primary TopBar city.
    pub fn add_or_select_city(&mut self, city: SavedWeatherCity, set_primary: bool) {
        if city.name.trim().is_empty() || !city.latitude.is_finite() || !city.longitude.is_finite()
        {
            return;
        }
        if let Some(existing) = self
            .saved_cities
            .iter_mut()
            .find(|c| c.matches_coords(city.latitude, city.longitude))
        {
            existing.name = city.name.clone();
            existing.subtitle = city.subtitle.clone();
            existing.name_lang = city.name_lang.clone();
        } else {
            if self.saved_cities.len() >= Self::MAX_SAVED_CITIES {
                self.saved_cities.pop();
            }
            self.saved_cities.push(city.clone());
        }
        if set_primary || !self.has_coords {
            self.enabled = true;
            self.city_name = city.name;
            self.city_subtitle = city.subtitle;
            self.latitude = city.latitude;
            self.longitude = city.longitude;
            self.has_coords = true;
        }
        self.ensure_synced();
    }

    /// Switches the primary city displayed in the TopBar to `saved_cities[idx]`.
    pub fn select_saved_city(&mut self, idx: usize) -> bool {
        let Some(city) = self.saved_cities.get(idx).cloned() else {
            return false;
        };
        self.enabled = true;
        self.city_name = city.name;
        self.city_subtitle = city.subtitle;
        self.latitude = city.latitude;
        self.longitude = city.longitude;
        self.has_coords = true;
        true
    }

    /// Removes `saved_cities[idx]`. If it was the primary TopBar city, promotes the first remaining city.
    pub fn remove_saved_city(&mut self, idx: usize) -> bool {
        if idx >= self.saved_cities.len() {
            return false;
        }
        let removed = self.saved_cities.remove(idx);
        if self.is_primary_city(&removed) {
            if let Some(next) = self.saved_cities.first().cloned() {
                self.city_name = next.name;
                self.city_subtitle = next.subtitle;
                self.latitude = next.latitude;
                self.longitude = next.longitude;
                self.has_coords = true;
            } else {
                self.city_name.clear();
                self.city_subtitle.clear();
                self.latitude = 0.0;
                self.longitude = 0.0;
                self.has_coords = false;
            }
        }
        true
    }

    /// Returns `(name, latitude, longitude)` for saved cities whose `name_lang != lang_code`.
    pub fn cities_needing_localization(&self, lang_code: &str) -> Vec<(String, f64, f64)> {
        self.saved_cities
            .iter()
            .filter(|c| c.name_lang != lang_code)
            .map(|c| (c.name.clone(), c.latitude, c.longitude))
            .collect()
    }

    /// Applies a localized city name/subtitle (if found) and records `name_lang = lang_code`.
    /// Returns `true` if any field changed.
    pub fn apply_localized_city(
        &mut self,
        lat: f64,
        lon: f64,
        name: Option<(&str, &str)>,
        lang_code: &str,
    ) -> bool {
        let Some(idx) = self
            .saved_cities
            .iter()
            .position(|c| c.matches_coords(lat, lon))
        else {
            return false;
        };
        let is_primary = self.is_primary_city(&self.saved_cities[idx]);
        let mut changed = false;
        if let Some((new_name, new_sub)) = name {
            let trimmed_name = new_name.trim();
            let trimmed_sub = new_sub.trim();
            if !trimmed_name.is_empty() {
                if self.saved_cities[idx].name != trimmed_name {
                    self.saved_cities[idx].name = trimmed_name.to_string();
                    changed = true;
                }
                if self.saved_cities[idx].subtitle != trimmed_sub {
                    self.saved_cities[idx].subtitle = trimmed_sub.to_string();
                    changed = true;
                }
                if is_primary {
                    if self.city_name != trimmed_name {
                        self.city_name = trimmed_name.to_string();
                        changed = true;
                    }
                    if self.city_subtitle != trimmed_sub {
                        self.city_subtitle = trimmed_sub.to_string();
                        changed = true;
                    }
                }
            }
        }
        if self.saved_cities[idx].name_lang != lang_code {
            self.saved_cities[idx].name_lang = lang_code.to_string();
            changed = true;
        }
        self.ensure_synced();
        changed
    }
}

/// Placement & physics mode for Glass Island.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GlassIslandMode {
    /// Attached seamlessly as a concave notch below the TopBar.
    #[default]
    TopBarNotch,
    /// Standalone floating Dynamic Island pill centered at the top edge (works with TopBar disabled).
    StandaloneTop,
    /// Standalone floating Dynamic Island pill centered at the bottom edge (works with TopBar disabled).
    StandaloneBottom,
}

fn default_island_offset_y() -> f32 {
    10.0
}

fn default_island_scale() -> f32 {
    1.0
}

/// Which screens carry the Glass Island.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandScreen {
    /// Every screen with a Top Bar; a floating Island follows the cursor. Pop-up cards
    /// appear only where the cursor is.
    #[default]
    All,
    /// The main screen only.
    Main,
    /// One screen by its number (0-based, primary first); the main one while it is unplugged.
    Screen(u8),
}

impl IslandScreen {
    /// Screens that get an Island, out of `hosts` (screens able to carry one). Never empty
    /// while `hosts` is not: a choice without a host falls back to `main`, then to any.
    pub fn pick(self, hosts: &[usize], main: usize) -> Vec<usize> {
        let wanted = match self {
            Self::All => return hosts.to_vec(),
            Self::Main => main,
            Self::Screen(n) => n as usize,
        };
        [wanted, main]
            .into_iter()
            .find(|i| hosts.contains(i))
            .or_else(|| hosts.first().copied())
            .into_iter()
            .collect()
    }
}

/// Configuration for Glass Island placement, expansion trigger, and visible content channels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlassIslandConfig {
    pub mode: GlassIslandMode,
    pub screen: IslandScreen,
    /// When `true`, hovering the resting trigger only highlights it; clicking expands directly.
    pub click_only_expand: bool,
    /// Vertical distance (DIPs) from the top/bottom work-area edge in standalone floating modes.
    pub standalone_offset_y: f32,
    /// UI scale multiplier (`0.80..=1.35`) in standalone floating modes.
    pub standalone_scale: f32,
    pub show_media: bool,
    pub show_notifications: bool,
    pub show_layout_flash: bool,
    pub show_timers: bool,
    pub show_camera_mic: bool,
    pub show_transfers: bool,
    pub show_devices: bool,
    pub show_shelf: bool,
}

impl Default for GlassIslandConfig {
    fn default() -> Self {
        Self {
            mode: GlassIslandMode::TopBarNotch,
            screen: IslandScreen::All,
            click_only_expand: false,
            standalone_offset_y: default_island_offset_y(),
            standalone_scale: default_island_scale(),
            show_media: true,
            show_notifications: true,
            show_layout_flash: true,
            show_timers: true,
            show_camera_mic: true,
            show_transfers: true,
            show_devices: true,
            show_shelf: true,
        }
    }
}

/// Per-resolution limit for the centered usable Top Bar width.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopBarUsableWidth {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_topbar_usable_width")]
    pub width: f32,
}

impl Default for TopBarUsableWidth {
    fn default() -> Self {
        Self {
            enabled: false,
            width: TOPBAR_USABLE_WIDTH_DEFAULT,
        }
    }
}

/// Resolution key for the usable width map: physical pixels as `"WIDTHxHEIGHT"`.
pub fn topbar_usable_width_key(width_px: i32, height_px: i32) -> String {
    format!("{}x{}", width_px.max(0), height_px.max(0))
}

impl TopBarConfig {
    /// Centered usable width (DIP) for a monitor resolution, only when enabled.
    pub fn usable_width_for_resolution(&self, width_px: i32, height_px: i32) -> Option<f32> {
        let key = topbar_usable_width_key(width_px, height_px);
        let entry = self.usable_widths.get(&key)?;
        if !entry.enabled {
            return None;
        }
        let width = if entry.width.is_finite() {
            entry
                .width
                .clamp(TOPBAR_USABLE_WIDTH_MIN, TOPBAR_USABLE_WIDTH_MAX)
        } else {
            TOPBAR_USABLE_WIDTH_DEFAULT
        };
        Some(width)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopBarConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub monitor_mode: TopBarMonitorMode,
    #[serde(default)]
    pub monitor_index: usize,
    /// Screens of a split bar; `None` picks the leftmost / rightmost one.
    #[serde(default)]
    pub split_left: Option<usize>,
    #[serde(default)]
    pub split_right: Option<usize>,
    #[serde(default)]
    pub split_center: SplitCenter,
    #[serde(default = "default_topbar_height")]
    pub height: f32,
    #[serde(default = "default_true")]
    pub reserve_work_area: bool,
    #[serde(default = "default_true")]
    pub adaptive_color: bool,
    #[serde(default = "default_true")]
    pub adaptive_disable_glass: bool,
    /// When `true` (default), keeps vivid bright adapted TopBar colors even in Dark Mode
    /// (e.g. bright pink Edge -> pink TopBar with crisp dark WCAG ink). When `false`, clamps
    /// bright adapted titlebars to muted frosted dark graphite in Dark Mode.
    #[serde(default = "default_true")]
    pub adaptive_preserve_bright_dark: bool,
    #[serde(default = "default_true")]
    pub show_global_menu: bool,
    /// Per-resolution usable Top Bar widths, keyed by physical `"WIDTHxHEIGHT"` pixels.
    #[serde(default)]
    pub usable_widths: BTreeMap<String, TopBarUsableWidth>,
    #[serde(default = "default_true")]
    pub show_system_tray: bool,
    #[serde(default = "default_true")]
    pub show_bluetooth: bool,
    #[serde(default = "default_true")]
    pub show_battery: bool,
    #[serde(default = "default_true")]
    pub show_keyboard_layout: bool,
    #[serde(default = "default_true")]
    pub show_search_button: bool,
    #[serde(default = "default_true")]
    pub show_control_center: bool,
    #[serde(default = "default_true")]
    pub show_clock: bool,
    #[serde(default)]
    pub clock_centered: bool,
    /// Opt-in adaptive floating hub ("Glass Island") for media, layout, timers, and notifications.
    #[serde(default)]
    pub glass_island_enabled: bool,
    #[serde(default)]
    pub glass_island: GlassIslandConfig,
    #[serde(default = "default_true")]
    pub show_desktop_strip: bool,
    /// The light on the bar that follows the cursor.
    #[serde(default = "default_true")]
    pub cursor_light: bool,
    #[serde(default = "default_true")]
    pub clock_24h: bool,
    #[serde(default)]
    pub clock_show_seconds: bool,
    #[serde(default = "default_true")]
    pub clock_show_date: bool,
    #[serde(default)]
    pub clock_date_style: ClockDateStyle,
    #[serde(default)]
    pub tray_pin_overrides: HashMap<String, bool>,
    #[serde(default)]
    pub weather: WeatherConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PinnedApp {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub args: String,
    #[serde(default)]
    pub icon_path: Option<String>,
    /// Explicit Windows `AppUserModelId` (from `.lnk` `PKEY_AppUserModel_ID`, `shell:AppsFolder\`,
    /// or packaged process identity). Used as the primary Windows-native window grouping key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aumid: Option<String>,
}

impl PinnedApp {
    pub const SEPARATOR_PATH: &'static str = "__glass_separator__";

    pub fn separator() -> Self {
        Self {
            name: String::new(),
            path: Self::SEPARATOR_PATH.to_string(),
            args: String::new(),
            icon_path: None,
            aumid: None,
        }
    }

    pub fn is_separator(&self) -> bool {
        self.path == Self::SEPARATOR_PATH
    }
}

/// Ecosystem-wide corner radius preset shared across panels, popovers, widgets, menus, and modals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CornerPreset {
    Sharp,
    Balanced,
    #[default]
    MacOS,
    Liquid,
}

impl CornerPreset {
    pub const ALL: &'static [CornerPreset] =
        &[Self::Sharp, Self::Balanced, Self::MacOS, Self::Liquid];

    /// Radius multiplier applied to all semantic `RadiiTokens` values.
    /// Single source of truth: [`crate::design::corner_preset_multiplier`].
    pub fn radius_scale(self) -> f32 {
        crate::design::corner_preset_multiplier(self)
    }

    pub fn from_scale(scale: f32) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|p| (p.radius_scale() - scale).abs() <= 0.03)
    }
}

fn default_radius_scale() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeConfig {
    #[serde(default = "default_true")]
    pub dark_mode: bool,
    #[serde(default)]
    pub mode: Option<ThemeMode>,
    #[serde(default = "default_glass_opacity")]
    pub glass_opacity: f32,
    #[serde(default = "default_border_opacity")]
    pub border_opacity: f32,
    #[serde(default = "default_true")]
    pub blur_enabled: bool,
    /// The same choice on a low-spec computer, where the blur is off until it is asked for. It is
    /// a field of its own because every config made before holds `blur_enabled = true`.
    #[serde(default)]
    pub blur_enabled_low_spec: bool,
    #[serde(default = "default_accent_color")]
    pub accent_color: [f32; 4],
    #[serde(default)]
    pub ui_density: UiDensity,
    #[serde(default = "default_text_scale")]
    pub text_scale: f32,
    #[serde(default)]
    pub corner_preset: CornerPreset,
    #[serde(default = "default_radius_scale")]
    pub radius_scale: f32,
    /// When `true`, the Dock pill radius tracks the ecosystem corner scale;
    /// when `false` (default), `dock.corner_radius` stays independently customizable.
    #[serde(default)]
    pub dock_sync_radius: bool,
    #[serde(default)]
    pub glass_preset: GlassPreset,
    #[serde(default)]
    pub chromatic_edge: ChromaticEdgeMode,
    /// Optional subtle accent tint mixed into neutral glass (`0.0..=0.15`, default `0.0`).
    #[serde(default)]
    pub glass_tint_strength: f32,
    /// Up to 5 most recently chosen custom RGB accent colors.
    #[serde(default)]
    pub custom_recent_accents: Vec<[u8; 3]>,
}

pub const MAX_RECENT_ACCENTS: usize = 5;

impl ThemeConfig {
    /// The blur switch of Settings on a computer with this profile.
    pub fn blur_choice(&self, profile: PerformanceProfile) -> bool {
        match profile {
            PerformanceProfile::LowResource => self.blur_enabled_low_spec,
            _ => self.blur_enabled,
        }
    }

    pub fn toggle_blur_choice(&mut self, profile: PerformanceProfile) {
        let choice = match profile {
            PerformanceProfile::LowResource => &mut self.blur_enabled_low_spec,
            _ => &mut self.blur_enabled,
        };
        *choice = !*choice;
    }

    pub fn effective_radius_scale(&self) -> f32 {
        clamp_finite_f32(self.radius_scale, 0.35, 1.50, default_radius_scale())
    }

    pub fn effective_glass_tint_strength(&self) -> f32 {
        clamp_finite_f32(self.glass_tint_strength, 0.0, 0.15, 0.0)
    }

    pub fn set_glass_preset(&mut self, preset: GlassPreset) {
        self.glass_preset = preset;
        if let Some(op) = preset.glass_opacity_value() {
            self.glass_opacity = op;
        }
    }

    pub fn push_recent_accent(&mut self, rgb: [u8; 3]) {
        self.custom_recent_accents.retain(|c| *c != rgb);
        self.custom_recent_accents.insert(0, rgb);
        self.custom_recent_accents.truncate(MAX_RECENT_ACCENTS);
    }

    pub fn set_corner_preset(&mut self, preset: CornerPreset) {
        self.corner_preset = preset;
        self.radius_scale = preset.radius_scale();
    }

    pub fn resolved_mode(&self) -> ThemeMode {
        self.mode.unwrap_or(if self.dark_mode {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        })
    }

    /// Evaluates whether `hour` (`0..=23`) falls inside the dark schedule interval.
    pub fn scheduled_dark_for_hour(hour: u8, day_hour: u8, night_hour: u8) -> bool {
        let h = hour.min(23);
        let d = day_hour.min(23);
        let n = night_hour.min(23);
        if d == n {
            false
        } else if d < n {
            h < d || h >= n
        } else {
            h >= n && h < d
        }
    }

    pub fn set_mode(&mut self, mode: ThemeMode, os_dark: bool) {
        self.mode = Some(mode);
        self.dark_mode = match mode {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => os_dark,
            ThemeMode::Schedule => self.dark_mode,
        };
    }

    pub fn sync_scheduled_dark_mode(&mut self, hour: u8, day_hour: u8, night_hour: u8) -> bool {
        if self.resolved_mode() != ThemeMode::Schedule {
            return false;
        }
        let target = Self::scheduled_dark_for_hour(hour, day_hour, night_hour);
        if self.dark_mode != target {
            self.dark_mode = target;
            true
        } else {
            false
        }
    }

    pub fn sync_system_dark_mode(&mut self, os_dark: bool) -> bool {
        if self.resolved_mode() == ThemeMode::System && self.dark_mode != os_dark {
            self.dark_mode = os_dark;
            true
        } else {
            false
        }
    }
}

fn default_schema_version() -> u32 {
    CONFIG_SCHEMA_VERSION
}
fn default_lang_auto() -> String {
    "auto".to_string()
}
fn default_true() -> bool {
    true
}
fn default_icon_size() -> f32 {
    54.0
}
fn default_max_icon_size() -> f32 {
    90.0
}
fn default_magnification_range() -> f32 {
    170.0
}
fn default_icon_spacing() -> f32 {
    8.0
}
fn default_padding_x() -> f32 {
    14.0
}
fn default_padding_y() -> f32 {
    8.0
}
fn default_bottom_margin() -> f32 {
    8.0
}
fn default_corner_radius() -> f32 {
    24.0
}
fn default_preview_card_size() -> f32 {
    230.0
}
fn default_preview_max_visible() -> usize {
    5
}
fn default_slide_speed() -> f32 {
    1.0
}
fn default_auto_hide_delay_ms() -> u32 {
    260
}
/// Shortest reveal delay while the Dock follows the pointer, so passing by an edge doesn't drag it.
pub const FOLLOW_REVEAL_DELAY_MIN_MS: u32 = 120;

/// Narrowest strip of the bottom edge that still can be hit with ease.
pub const REVEAL_WIDTH_MIN_PERCENT: u32 = 10;

impl DockConfig {
    /// The strip that brings a hidden Dock back on a screen: its left side and width in pixels.
    pub fn reveal_strip_px(&self, screen_left: i32, screen_width: i32) -> (i32, i32) {
        let percent = self
            .reveal_width_percent
            .clamp(REVEAL_WIDTH_MIN_PERCENT, 100);
        let width = (i64::from(screen_width.max(1)) * i64::from(percent) / 100).max(1) as i32;
        (screen_left + (screen_width - width) / 2, width)
    }

    /// Shortest reveal delay that has an effect in the current monitor mode.
    pub fn reveal_delay_min_ms(&self) -> u32 {
        match self.monitor_mode {
            DockMonitorMode::Follow => FOLLOW_REVEAL_DELAY_MIN_MS,
            _ => 0,
        }
    }

    /// Reveal delay in use. The saved value stays, so it is back when the Dock no longer follows.
    pub fn effective_reveal_delay_ms(&self) -> u32 {
        self.reveal_delay_ms.max(self.reveal_delay_min_ms())
    }
}

fn default_reveal_delay_ms() -> u32 {
    40
}
fn default_reveal_width_percent() -> u32 {
    85
}
fn default_preview_show_delay_ms() -> u32 {
    350
}
fn default_preview_hide_delay_ms() -> u32 {
    200
}
pub const TOPBAR_USABLE_WIDTH_MIN: f32 = 480.0;
pub const TOPBAR_USABLE_WIDTH_MAX: f32 = 10240.0;
pub const TOPBAR_USABLE_WIDTH_DEFAULT: f32 = 1920.0;

fn default_topbar_usable_width() -> f32 {
    TOPBAR_USABLE_WIDTH_DEFAULT
}

/// Effective usable TopBar width (DIP) for a monitor `monitor_w` DIP wide.
/// Disabled or a width at least as wide as the monitor means full monitor width.
pub fn topbar_effective_width(enabled: bool, configured: f32, monitor_w: f32) -> f32 {
    if !monitor_w.is_finite() || monitor_w <= 0.0 {
        return 0.0;
    }
    if !enabled {
        return monitor_w;
    }
    let width = if configured.is_finite() {
        configured.clamp(TOPBAR_USABLE_WIDTH_MIN, TOPBAR_USABLE_WIDTH_MAX)
    } else {
        TOPBAR_USABLE_WIDTH_DEFAULT
    };
    width.min(monitor_w)
}

/// Centered TopBar usable rect in DIP relative to the monitor: `(left_offset, width)`.
pub fn topbar_usable_rect(enabled: bool, configured: f32, monitor_w: f32) -> (f32, f32) {
    let width = topbar_effective_width(enabled, configured, monitor_w);
    ((monitor_w - width) * 0.5, width)
}

fn default_topbar_height() -> f32 {
    28.0
}
fn default_glass_opacity() -> f32 {
    0.56
}
fn default_start_menu_width() -> f32 {
    720.0
}
fn default_start_menu_height() -> f32 {
    680.0
}
fn default_start_menu_monitor_mode() -> DockMonitorMode {
    DockMonitorMode::Follow
}
fn default_border_opacity() -> f32 {
    0.26
}
/// Malina #D61F69: white text on it and the colour itself on light and dark surfaces stay readable.
fn default_accent_color() -> [f32; 4] {
    [0.84, 0.12, 0.41, 1.0]
}
fn default_text_scale() -> f32 {
    1.0
}

/// The Dock of a first start: a few programs that come with Windows, never what the user installed.
fn default_pinned_apps() -> Vec<PinnedApp> {
    let win_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let pf86 = std::env::var("ProgramFiles(x86)")
        .unwrap_or_else(|_| r"C:\Program Files (x86)".to_string());
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();

    let program = |name: &str, path: String| {
        Path::new(&path).exists().then(|| PinnedApp {
            name: name.to_string(),
            path,
            args: String::new(),
            icon_path: None,
            aumid: None,
        })
    };
    // A store app the user removed has no data folder.
    let packaged = |name: &str, family: &str, app: &str| {
        let data = Path::new(&local).join("Packages").join(family);
        data.is_dir().then(|| PinnedApp {
            name: name.to_string(),
            path: format!(r"shell:AppsFolder\{family}!{app}"),
            args: String::new(),
            icon_path: None,
            aumid: Some(format!("{family}!{app}")),
        })
    };

    [
        program("File Explorer", format!(r"{win_root}\explorer.exe")),
        program(
            "Microsoft Edge",
            format!(r"{pf86}\Microsoft\Edge\Application\msedge.exe"),
        ),
        program("Notepad", format!(r"{win_root}\System32\notepad.exe")),
        packaged(
            "Calculator",
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe",
            "App",
        ),
        packaged(
            "Settings",
            "windows.immersivecontrolpanel_cw5n1h2txyewy",
            "microsoft.windows.immersivecontrolpanel",
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            language: default_lang_auto(),
            autostart: false,
            enable_watchdog: true,
            auto_hide_fullscreen: true,
            spotlight_enabled: true,
            launchpad_enabled: true,
            confirm_destructive_actions: true,
            layout_switch_assist: false,
            launchpad_pinned_apps: Vec::new(),
            start_pinned_apps: Vec::new(),
            launchpad_hidden: Vec::new(),
            launchpad_launches: Default::default(),
            win_key_target: WinKeyTarget::default(),
            first_run_preset_applied: false,
            last_seen_whats_new_version: String::new(),
            haptics_enabled: true,
            win_key_opens_menu: true,
            legacy_appdata_prompt_dismissed: false,
        }
    }
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            monitor_mode: DockMonitorMode::Primary,
            monitor_index: 0,
            icon_size: default_icon_size(),
            max_icon_size: default_max_icon_size(),
            magnification_range: default_magnification_range(),
            icon_spacing: default_icon_spacing(),
            padding_x: default_padding_x(),
            padding_y: default_padding_y(),
            bottom_margin: default_bottom_margin(),
            corner_radius: default_corner_radius(),
            hide_windows_taskbar: true,
            auto_hide_fullscreen: true,
            auto_hide_maximized: true,
            auto_hide: true,
            always_show_on_desktop: true,
            reserve_work_area: true,
            slide_speed: default_slide_speed(),
            auto_hide_delay_ms: default_auto_hide_delay_ms(),
            reveal_delay_ms: default_reveal_delay_ms(),
            reveal_width_percent: default_reveal_width_percent(),
            show_start_button: true,
            show_launchpad_button: true,
            show_search_button: true,
            show_right_section: false,
            show_calendar_tile: false,
            show_recycle_bin: false,
            show_running_indicators: true,
            show_tooltips: true,
            show_window_previews: true,
            preview_card_size: default_preview_card_size(),
            preview_compact_mode: false,
            preview_max_visible: default_preview_max_visible(),
            preview_show_delay_ms: default_preview_show_delay_ms(),
            preview_hide_delay_ms: default_preview_hide_delay_ms(),
            preview_media_controls: true,
            show_minimized_windows: false,
            cursor_glint: DockGlintStyle::Halo,
            visualizer_beat_border: false,
            pinned_apps: default_pinned_apps(),
        }
    }
}

impl Default for TopBarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            monitor_mode: TopBarMonitorMode::Primary,
            monitor_index: 0,
            split_left: None,
            split_right: None,
            split_center: SplitCenter::All,
            height: default_topbar_height(),
            usable_widths: BTreeMap::new(),
            reserve_work_area: true,
            adaptive_color: true,
            adaptive_disable_glass: true,
            adaptive_preserve_bright_dark: true,
            show_global_menu: true,
            show_system_tray: true,
            show_bluetooth: true,
            show_battery: true,
            show_keyboard_layout: true,
            show_search_button: true,
            show_control_center: true,
            show_clock: true,
            clock_centered: false,
            glass_island_enabled: false,
            glass_island: GlassIslandConfig::default(),
            show_desktop_strip: true,
            cursor_light: true,
            clock_24h: true,
            clock_show_seconds: false,
            clock_date_style: ClockDateStyle::Full,
            clock_show_date: true,
            tray_pin_overrides: HashMap::new(),
            weather: WeatherConfig::default(),
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            dark_mode: true,
            mode: Some(ThemeMode::Dark),
            glass_opacity: default_glass_opacity(),
            border_opacity: default_border_opacity(),
            blur_enabled: true,
            blur_enabled_low_spec: false,
            accent_color: default_accent_color(),
            ui_density: UiDensity::Comfortable,
            text_scale: default_text_scale(),
            corner_preset: CornerPreset::MacOS,
            radius_scale: default_radius_scale(),
            dock_sync_radius: false,
            glass_preset: GlassPreset::Balanced,
            chromatic_edge: ChromaticEdgeMode::Subtle,
            glass_tint_strength: 0.0,
            custom_recent_accents: Vec::new(),
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            general: GeneralConfig::default(),
            dock: DockConfig::default(),
            topbar: TopBarConfig::default(),
            theme: ThemeConfig::default(),
            media: MediaConfig::default(),
            battery: BatteryConfig::default(),
            powertools: PowerToolsConfig::default(),
            performance: PerformanceConfig::default(),
            animations: AnimationConfig::default(),
            notifications: NotificationConfig::default(),
            privacy: PrivacyConfig::default(),
            updates: UpdateConfig::default(),
            backup: BackupConfig::default(),
            control_center: ControlCenterConfig::default(),
            widgets: WidgetsConfig::default(),
            wallpaper: WallpaperConfig::default(),
            start_menu: StartMenuConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConfigChangeSet {
    pub general: bool,
    pub dock: bool,
    pub topbar: bool,
    pub topbar_modules: bool,
    pub theme: bool,
    pub animations: bool,
    pub performance: bool,
    pub battery: bool,
    pub media: bool,
    pub powertools: bool,
    pub notifications: bool,
    pub privacy: bool,
    pub updates: bool,
    pub backup: bool,
    pub control_center: bool,
    pub widgets: bool,
    pub wallpaper: bool,
    pub start_menu: bool,
    pub restart_required: bool,
}

impl ConfigChangeSet {
    pub fn any(&self) -> bool {
        self.general
            || self.dock
            || self.topbar
            || self.topbar_modules
            || self.theme
            || self.animations
            || self.performance
            || self.battery
            || self.media
            || self.powertools
            || self.notifications
            || self.privacy
            || self.updates
            || self.backup
            || self.control_center
            || self.widgets
            || self.wallpaper
            || self.start_menu
    }

    pub fn affects_dock(&self) -> bool {
        self.dock
            || self.theme
            || self.animations
            || self.performance
            || self.general
            || self.battery
            || self.media
    }

    pub fn affects_topbar(&self) -> bool {
        self.topbar
            || self.topbar_modules
            || self.control_center
            || self.powertools
            || self.theme
            || self.animations
            || self.performance
            || self.general
            || self.battery
            || self.media
            || self.notifications
    }

    pub fn affects_widgets(&self) -> bool {
        self.widgets
            || self.topbar
            || self.theme
            || self.animations
            || self.performance
            || self.general
            || self.battery
            || self.media
    }

    pub fn affects_glass_island(&self) -> bool {
        self.topbar
            || self.theme
            || self.animations
            || self.performance
            || self.media
            || self.general
            || self.notifications
    }
}

#[derive(Debug, Clone)]
pub struct MigrationReport {
    pub from_version: u32,
    pub to_version: u32,
    pub deprecated_keys: Vec<String>,
    pub pre_migration_backup: Option<PathBuf>,
}

impl AppConfig {
    /// Applies a `light_switch` schedule decision **only** when `light_switch` is enabled
    /// **and** `theme.resolved_mode() == ThemeMode::Schedule`. Preserves `ThemeMode::Schedule`
    /// so subsequent daytime/nighttime checks continue working without clobbering explicit
    /// `Dark`/`Light`/`System` user choices.
    pub fn apply_light_switch_if_scheduled(&mut self, desired_dark: bool) -> bool {
        if !self.powertools.light_switch || self.theme.resolved_mode() != ThemeMode::Schedule {
            return false;
        }
        if self.theme.dark_mode == desired_dark {
            return false;
        }
        self.theme.dark_mode = desired_dark;
        self.theme.mode = Some(ThemeMode::Schedule);
        true
    }

    /// Commits an explicit user-chosen `Dark`/`Light` theme and disables `light_switch`
    /// so daytime/nighttime schedules never override the manual choice.
    pub fn apply_explicit_dark_mode(&mut self, dark: bool) {
        self.theme.dark_mode = dark;
        self.theme.mode = Some(if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        });
        self.powertools.light_switch = false;
    }

    /// Start menu pins of version 1.1 that the user chose. Its first change of a pin also saved a copy
    /// of every Dock and Launchpad app, and those are left out.
    pub fn own_start_pins(&self) -> Vec<String> {
        let copied = |path: &String| {
            self.dock
                .pinned_apps
                .iter()
                .map(|p| &p.path)
                .chain(&self.general.launchpad_pinned_apps)
                .any(|p| p.eq_ignore_ascii_case(path))
        };
        self.general
            .start_pinned_apps
            .iter()
            .filter(|p| !copied(p))
            .cloned()
            .collect()
    }

    /// Whether glass blur should be active right now: the choice of the user, unless the energy
    /// saver of Windows is on, which always turns it off.
    pub fn effective_blur(&self, energy_saver_active: bool) -> bool {
        !energy_saver_active && self.theme.blur_choice(PerformanceProfile::current())
    }

    /// This config with what a part of the shell changed in its own copy: every value that differs
    /// between `base` (the copy before) and `changed` (the copy after). A copy can be older than
    /// this config, so taking it whole would undo what others have changed since.
    pub fn with_changes(&self, base: &Self, changed: &Self) -> Self {
        let merged = (|| {
            let mut merged = toml::Table::try_from(self).ok()?;
            merge_changed_keys(
                &mut merged,
                &toml::Table::try_from(base).ok()?,
                &toml::Table::try_from(changed).ok()?,
            );
            merged.try_into().ok()
        })();
        merged.unwrap_or_else(|| {
            crate::logging::log_msg(
                LogLevel::Error,
                "config",
                "A change could not be merged, the whole copy is used",
            );
            changed.clone()
        })
    }

    pub fn diff(&self, other: &AppConfig) -> ConfigChangeSet {
        ConfigChangeSet {
            general: self.general != other.general,
            dock: self.dock != other.dock,
            topbar: self.topbar != other.topbar,
            topbar_modules: false,
            theme: self.theme != other.theme,
            animations: self.animations != other.animations,
            performance: self.performance != other.performance,
            battery: self.battery != other.battery,
            media: self.media != other.media,
            powertools: self.powertools != other.powertools,
            notifications: self.notifications != other.notifications,
            privacy: self.privacy != other.privacy,
            updates: self.updates != other.updates,
            backup: self.backup != other.backup,
            control_center: self.control_center != other.control_center,
            widgets: self.widgets != other.widgets,
            wallpaper: self.wallpaper != other.wallpaper,
            start_menu: self.start_menu != other.start_menu,
            restart_required: self.performance.hardware_acceleration
                != other.performance.hardware_acceleration,
        }
    }

    pub fn app_data_dir() -> PathBuf {
        paths::data_dir()
    }

    pub fn local_data_dir() -> PathBuf {
        paths::cache_dir()
    }

    pub fn config_path() -> PathBuf {
        paths::config_path()
    }

    pub fn backup_path() -> PathBuf {
        paths::backup_path()
    }

    pub fn reset_defaults() -> Self {
        Self::default()
    }

    pub fn validate_and_clamp(&mut self) {
        self.start_menu.width = clamp_finite_f32(
            self.start_menu.width,
            START_MENU_MIN_WIDTH,
            START_MENU_MAX_WIDTH,
            default_start_menu_width(),
        );
        self.start_menu.height = clamp_finite_f32(
            self.start_menu.height,
            START_MENU_MIN_HEIGHT,
            START_MENU_MAX_HEIGHT,
            default_start_menu_height(),
        );
        self.dock.icon_size =
            clamp_finite_f32(self.dock.icon_size, 28.0, 96.0, default_icon_size());
        self.dock.max_icon_size = clamp_finite_f32(
            self.dock.max_icon_size,
            self.dock.icon_size,
            144.0,
            default_max_icon_size(),
        );
        self.dock.magnification_range = clamp_finite_f32(
            self.dock.magnification_range,
            60.0,
            320.0,
            default_magnification_range(),
        );
        self.dock.icon_spacing =
            clamp_finite_f32(self.dock.icon_spacing, 1.0, 28.0, default_icon_spacing());
        self.dock.padding_x = clamp_finite_f32(self.dock.padding_x, 0.0, 64.0, default_padding_x());
        self.dock.padding_y = clamp_finite_f32(self.dock.padding_y, 0.0, 48.0, default_padding_y());
        self.dock.bottom_margin =
            clamp_finite_f32(self.dock.bottom_margin, 0.0, 96.0, default_bottom_margin());
        self.dock.corner_radius =
            clamp_finite_f32(self.dock.corner_radius, 0.0, 36.0, default_corner_radius());
        self.dock.slide_speed =
            clamp_finite_f32(self.dock.slide_speed, 0.25, 3.0, default_slide_speed());
        self.dock.auto_hide_delay_ms = self.dock.auto_hide_delay_ms.clamp(0, 2000);
        self.dock.reveal_delay_ms = self.dock.reveal_delay_ms.clamp(0, 1000);
        self.dock.reveal_width_percent = self
            .dock
            .reveal_width_percent
            .clamp(REVEAL_WIDTH_MIN_PERCENT, 100);
        self.dock.preview_card_size = clamp_finite_f32(
            self.dock.preview_card_size,
            120.0,
            360.0,
            default_preview_card_size(),
        );
        self.dock.preview_max_visible = self.dock.preview_max_visible.clamp(1, 12);
        self.dock.preview_show_delay_ms = self.dock.preview_show_delay_ms.clamp(0, 2500);
        self.dock.preview_hide_delay_ms = self.dock.preview_hide_delay_ms.clamp(40, 1500);
        self.topbar.height =
            clamp_finite_f32(self.topbar.height, 20.0, 48.0, default_topbar_height());
        self.topbar.glass_island.standalone_offset_y = clamp_finite_f32(
            self.topbar.glass_island.standalone_offset_y,
            0.0,
            64.0,
            default_island_offset_y(),
        );
        self.topbar.glass_island.standalone_scale = clamp_finite_f32(
            self.topbar.glass_island.standalone_scale,
            0.80,
            1.35,
            default_island_scale(),
        );
        for entry in self.topbar.usable_widths.values_mut() {
            entry.width = clamp_finite_f32(
                entry.width,
                TOPBAR_USABLE_WIDTH_MIN,
                TOPBAR_USABLE_WIDTH_MAX,
                default_topbar_usable_width(),
            );
        }
        if !self.topbar.weather.latitude.is_finite() || !self.topbar.weather.longitude.is_finite() {
            self.topbar.weather.latitude = 0.0;
            self.topbar.weather.longitude = 0.0;
            self.topbar.weather.has_coords = false;
        } else {
            self.topbar.weather.latitude = self.topbar.weather.latitude.clamp(-90.0, 90.0);
            self.topbar.weather.longitude = self.topbar.weather.longitude.clamp(-180.0, 180.0);
        }
        self.theme.glass_opacity = clamp_finite_f32(
            self.theme.glass_opacity,
            0.10,
            0.98,
            default_glass_opacity(),
        );
        self.theme.border_opacity = clamp_finite_f32(
            self.theme.border_opacity,
            0.0,
            0.80,
            default_border_opacity(),
        );
        self.theme.text_scale =
            clamp_finite_f32(self.theme.text_scale, 0.85, 1.25, default_text_scale());
        self.theme.radius_scale =
            clamp_finite_f32(self.theme.radius_scale, 0.35, 1.50, default_radius_scale());
        self.theme.glass_tint_strength =
            clamp_finite_f32(self.theme.glass_tint_strength, 0.0, 0.15, 0.0);
        let mut dedup_accents = Vec::with_capacity(
            self.theme
                .custom_recent_accents
                .len()
                .min(MAX_RECENT_ACCENTS),
        );
        for rgb in self.theme.custom_recent_accents.drain(..) {
            if !dedup_accents.contains(&rgb) {
                dedup_accents.push(rgb);
                if dedup_accents.len() >= MAX_RECENT_ACCENTS {
                    break;
                }
            }
        }
        self.theme.custom_recent_accents = dedup_accents;
        let def_accent = default_accent_color();
        for (c, def) in self.theme.accent_color.iter_mut().zip(def_accent) {
            *c = clamp_finite_f32(*c, 0.0, 1.0, def);
        }
        // Gently upgrade exact legacy saved Ocean Blue / Rose defaults so primary buttons
        // receive crisp white text meeting WCAG AA contrast (>= 4.5:1).
        let approx_rgb = |actual: [f32; 4], target: [f32; 3]| -> bool {
            (actual[0] - target[0]).abs() <= 0.005
                && (actual[1] - target[1]).abs() <= 0.005
                && (actual[2] - target[2]).abs() <= 0.005
        };
        if approx_rgb(self.theme.accent_color, [0.04, 0.52, 1.0]) {
            self.theme.accent_color = [0.02, 0.42, 0.95, self.theme.accent_color[3]];
        } else if approx_rgb(self.theme.accent_color, [0.92, 0.28, 0.48]) {
            self.theme.accent_color = [0.82, 0.17, 0.38, self.theme.accent_color[3]];
        }
        if self.theme.mode.is_none() {
            self.theme.mode = Some(if self.theme.dark_mode {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            });
        } else {
            match self.theme.mode {
                Some(ThemeMode::Dark) => self.theme.dark_mode = true,
                Some(ThemeMode::Light) => self.theme.dark_mode = false,
                _ => {}
            }
        }
        self.animations.intensity = clamp_finite_f32(
            self.animations.intensity,
            0.25,
            1.5,
            default_anim_intensity(),
        );
        let anim = &mut self.animations;
        anim.cursor_blur_length_ms = anim.cursor_blur_length_ms.clamp(10, 100);
        anim.cursor_blur_strength_pct = anim.cursor_blur_strength_pct.clamp(10, 90);
        anim.cursor_blur_min_speed = anim.cursor_blur_min_speed.min(60);
        self.performance.cache_limit_mb = self.performance.cache_limit_mb.clamp(16, 256);
        self.backup.max_backups = self.backup.max_backups.clamp(1, 50);
        if self.updates.repo_owner.trim().is_empty() {
            self.updates.repo_owner = DEFAULT_REPO_OWNER.to_string();
        }
        if self.updates.repo_name.trim().is_empty() {
            self.updates.repo_name = DEFAULT_REPO_NAME.to_string();
        }
        self.battery.low_battery_alert_pct = self.battery.low_battery_alert_pct.min(50);
        self.powertools.light_switch_day_hour = self.powertools.light_switch_day_hour.min(23);
        self.powertools.light_switch_night_hour = self.powertools.light_switch_night_hour.min(23);
        for p in &mut self.dock.pinned_apps {
            if !p.is_separator() {
                if let Some(ref raw_aumid) = p.aumid {
                    let trimmed = raw_aumid.trim();
                    if trimmed.is_empty()
                        || trimmed.len() > 260
                        || trimmed.chars().any(|c| c.is_control())
                    {
                        p.aumid = None;
                    } else if trimmed.len() != raw_aumid.len() {
                        p.aumid = Some(trimmed.to_string());
                    }
                }
            }
        }
        self.topbar.weather.ensure_synced();
        self.control_center.validate_and_clamp();
        self.widgets.validate_and_clamp();
        self.wallpaper.validate_and_clamp();
    }

    /// Calls `f` for every saved file or folder path that is not empty.
    fn for_each_path_mut(&mut self, mut f: impl FnMut(&mut String)) {
        let mut visit = |s: &mut String| {
            if !s.is_empty() {
                f(s);
            }
        };
        for p in &mut self.dock.pinned_apps {
            if !p.is_separator() {
                visit(&mut p.path);
                if let Some(ic) = &mut p.icon_path {
                    visit(ic);
                }
            }
        }
        self.general
            .launchpad_pinned_apps
            .iter_mut()
            .chain(&mut self.general.start_pinned_apps)
            .for_each(&mut visit);
        for app in &mut self.control_center.custom_apps {
            visit(&mut app.path);
        }
        for w in &mut self.widgets.items {
            visit(&mut w.photo_path);
            visit(&mut w.pinned_exe_path);
        }
        visit(&mut self.backup.custom_backup_dir);
        let wp = &mut self.wallpaper;
        for s in [
            &mut wp.active_wallpaper,
            &mut wp.day_wallpaper,
            &mut wp.night_wallpaper,
            &mut wp.slideshow_folder,
            &mut wp.previous_windows_wallpaper,
        ] {
            visit(s);
        }
        wp.slideshow_extra_folders.iter_mut().for_each(&mut visit);
        wp.per_monitor_wallpapers.values_mut().for_each(&mut visit);
    }

    pub fn normalize_paths_for_export(&self, exe_dir: Option<&Path>) -> Self {
        let mut cloned = self.clone();
        cloned.for_each_path_mut(|s| *s = normalize_portable_path(s, exe_dir));
        cloned
    }

    /// Points saved paths inside `from` at the same place inside `to`, after a data folder move.
    pub fn rebase_paths(&mut self, from: &Path, to: &Path) {
        self.for_each_path_mut(|s| {
            if let Some(moved) = paths::rebase_path_prefix(s, from, to) {
                *s = moved;
            }
        });
    }

    pub fn expand_paths_after_load(&mut self, exe_dir: Option<&Path>) {
        for p in &mut self.dock.pinned_apps {
            if !p.is_separator() {
                p.path = expand_portable_path(&p.path, exe_dir);
                if let Some(ref ic) = p.icon_path {
                    p.icon_path = Some(expand_portable_path(ic, exe_dir));
                }
            }
        }
        for lp in self
            .general
            .launchpad_pinned_apps
            .iter_mut()
            .chain(&mut self.general.start_pinned_apps)
        {
            *lp = expand_portable_path(lp, exe_dir);
        }
        for app in &mut self.control_center.custom_apps {
            app.path = expand_portable_path(&app.path, exe_dir);
        }
        for w in &mut self.widgets.items {
            if !w.photo_path.is_empty() {
                w.photo_path = expand_portable_path(&w.photo_path, exe_dir);
            }
            if !w.pinned_exe_path.is_empty() {
                w.pinned_exe_path = expand_portable_path(&w.pinned_exe_path, exe_dir);
            }
        }
        if !self.backup.custom_backup_dir.is_empty() {
            self.backup.custom_backup_dir =
                expand_portable_path(&self.backup.custom_backup_dir, exe_dir);
        }
        for s in [
            &mut self.wallpaper.active_wallpaper,
            &mut self.wallpaper.day_wallpaper,
            &mut self.wallpaper.night_wallpaper,
            &mut self.wallpaper.slideshow_folder,
            &mut self.wallpaper.previous_windows_wallpaper,
        ] {
            if !s.is_empty() {
                *s = expand_portable_path(s, exe_dir);
            }
        }
        for f in &mut self.wallpaper.slideshow_extra_folders {
            if !f.is_empty() {
                *f = expand_portable_path(f, exe_dir);
            }
        }
        for v in self.wallpaper.per_monitor_wallpapers.values_mut() {
            if !v.is_empty() {
                *v = expand_portable_path(v, exe_dir);
            }
        }
    }

    pub fn load_or_create() -> Self {
        Self::load_or_create_with_status().0
    }

    /// Loads config or creates defaults, returning `(config, is_first_run)`.
    /// `is_first_run` is `true` ONLY when neither `config.toml` nor its backup existed on disk.
    pub fn load_or_create_with_status() -> (Self, bool) {
        let _ = paths::ensure_portable_dirs();
        Self::load_or_create_at(&Self::config_path(), &Self::backup_path())
    }

    /// A missing file may be replaced by the backup or defaults. A file that exists but
    /// cannot be read or parsed is never overwritten here: it may be the user's only copy.
    fn load_or_create_at(path: &Path, bak: &Path) -> (Self, bool) {
        let (missing, error) = match read_settings_text(path) {
            Ok(text) => match Self::parse_and_migrate(&text, Some(path)) {
                Ok((cfg, migration)) => {
                    if migration.is_some() {
                        Self::log_save_error(cfg.save_to(path, bak));
                    }
                    return (cfg, false);
                }
                Err(e) => (false, e),
            },
            Err(e) => (e.kind() == std::io::ErrorKind::NotFound, e.to_string()),
        };
        if is_newer_config(path) {
            // Both files stay as they are for the newer version. `save_to` refuses to write too.
            crate::logging::log_msg(LogLevel::Error, "config", &error);
            let mut cfg = Self::load_from_path(bak).unwrap_or_default();
            cfg.validate_and_clamp();
            return (cfg, false);
        }
        if !missing {
            crate::logging::log_msg(
                LogLevel::Error,
                "config",
                &format!("config.toml is unreadable or invalid: {error}"),
            );
            if preserve_copy(path).is_err() {
                pending_preserve().push(path.to_path_buf());
            }
        }
        // Fallback to the automatic rolling backup.
        if let Ok((cfg, _)) = Self::load_and_migrate_from_path(bak) {
            // An invalid file was copied aside above, so restoring over it is safe.
            // A locked or unreadable one (no copy) makes `save_to` refuse.
            Self::log_save_error(cfg.save_to(path, bak));
            return (cfg, false);
        }
        let mut cfg = Self::default();
        cfg.validate_and_clamp();
        let first_run = missing && !bak.exists();
        if first_run {
            Self::log_save_error(cfg.save_to(path, bak));
        }
        (cfg, first_run)
    }

    fn log_save_error(result: Result<(), String>) {
        if let Err(e) = result {
            crate::logging::log_msg(LogLevel::Error, "config", &format!("save failed: {e}"));
        }
    }

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let (cfg, _) = Self::load_and_migrate_from_path(path)?;
        Ok(cfg)
    }

    pub fn load_and_migrate_from_path(
        path: &Path,
    ) -> Result<(Self, Option<MigrationReport>), String> {
        let contents = read_settings_text(path).map_err(|e| e.to_string())?;
        Self::parse_and_migrate(&contents, Some(path))
    }

    pub fn parse_and_migrate(
        contents: &str,
        source_path: Option<&Path>,
    ) -> Result<(Self, Option<MigrationReport>), String> {
        let raw_val: toml::Value =
            toml::from_str(contents).map_err(|e| toml_error(contents, &e))?;
        let raw_version = schema_version_of(&raw_val);
        if raw_version > i64::from(CONFIG_SCHEMA_VERSION) {
            return Err(format!(
                "The settings are from a newer GlassShell (format {raw_version}, this one knows {CONFIG_SCHEMA_VERSION})"
            ));
        }
        let raw_version = raw_version as u32;

        let mut deprecated_keys = Vec::new();
        if let Some(dock) = raw_val.get("dock").and_then(|v| v.as_table()) {
            for k in [
                "genie_animation",
                "minimize_animation_style",
                "minimize_animation_ms",
            ] {
                if dock.contains_key(k) {
                    deprecated_keys.push(format!("dock.{k}"));
                }
            }
        }

        let mut cfg =
            toml::from_str::<AppConfig>(contents).map_err(|e| toml_error(contents, &e))?;
        let exe_dir = paths::current_paths().exe_dir;
        cfg.expand_paths_after_load(Some(&exe_dir));

        // Up to 1.1.0 one switch covered every place: a place without its own key keeps that choice.
        if let Some(media) = raw_val
            .get("media")
            .and_then(|v| v.as_table())
            .filter(|media| media.contains_key("visualizer_in_player"))
        {
            let shared = cfg.media.visualizer_in_player;
            for (key, place) in [
                ("visualizer_in_topbar", &mut cfg.media.visualizer_in_topbar),
                ("visualizer_in_island", &mut cfg.media.visualizer_in_island),
                ("visualizer_in_widget", &mut cfg.media.visualizer_in_widget),
                ("visualizer_in_banner", &mut cfg.media.visualizer_in_banner),
            ] {
                if !media.contains_key(key) {
                    *place = shared;
                }
            }
        }
        if let Some(media) = raw_val
            .get("media")
            .and_then(|v| v.as_table())
            .filter(|media| media.contains_key("visualizer_beat_border"))
        {
            let shared = cfg.media.visualizer_beat_border;
            for (key, place) in [
                (
                    "beat_border_in_island",
                    &mut cfg.media.beat_border_in_island,
                ),
                (
                    "beat_border_in_widget",
                    &mut cfg.media.beat_border_in_widget,
                ),
            ] {
                if !media.contains_key(key) {
                    *place = shared;
                }
            }
        }

        let mut migration = None;
        if raw_version < CONFIG_SCHEMA_VERSION {
            let mut pre_bak_path = None;
            if let Some(src) = source_path {
                if src.exists() {
                    let bak_name = format!("config.pre-v{CONFIG_SCHEMA_VERSION}.bak.toml");
                    let dest = src.with_file_name(bak_name);
                    if !dest.exists() && fs::copy(src, &dest).is_ok() {
                        pre_bak_path = Some(dest);
                    }
                }
            }
            // Migrate legacy TopBar/Media expectations safely
            cfg.notifications.media_toast = cfg.media.show_track_toast;
            cfg.backup.auto_backup_before_update = cfg.updates.auto_backup_before_update;
            migration = Some(MigrationReport {
                from_version: raw_version,
                to_version: CONFIG_SCHEMA_VERSION,
                deprecated_keys,
                pre_migration_backup: pre_bak_path,
            });
        }

        cfg.schema_version = CONFIG_SCHEMA_VERSION;
        cfg.validate_and_clamp();
        Ok((cfg, migration))
    }

    /// Prevents any background/UI component from writing `config.toml` once Clean Uninstall begins.
    pub fn mark_uninstalling() {
        UNINSTALL_IN_PROGRESS.store(true, Ordering::SeqCst);
    }

    pub fn is_uninstalling() -> bool {
        UNINSTALL_IN_PROGRESS.load(Ordering::SeqCst)
    }

    /// Saves atomically (writes temp file + rolling backup) so a crash during save never corrupts settings.
    pub fn save(&self) -> Result<(), String> {
        if UNINSTALL_IN_PROGRESS.load(Ordering::SeqCst) {
            return Ok(());
        }
        // Held during the write, so an older copy never counts as the newest one.
        let mut state = save_state();
        let result = self.save_and_note(&Self::config_path(), &Self::backup_path(), &mut state);
        // Most callers cannot do anything about a failed save, so it is logged here for all of them.
        if let Err(ref e) = result {
            Self::log_save_error(Err(e.clone()));
        }
        result
    }

    /// [`Self::save`] for changes that take effect only when they are saved, such as the draft of
    /// Settings: a failed write is the caller's to report and is never repeated behind its back.
    pub fn save_transaction(&self) -> Result<(), String> {
        if UNINSTALL_IN_PROGRESS.load(Ordering::SeqCst) {
            return Ok(());
        }
        let mut state = save_state();
        self.save_draft(&Self::config_path(), &Self::backup_path(), &mut state)
    }

    fn save_draft(&self, path: &Path, bak: &Path, state: &mut SaveState) -> Result<(), String> {
        let result = self.save_to(path, bak);
        if let Err(e) = &result {
            Self::log_save_error(Err(e.clone()));
        } else {
            // It holds everything the shell had, so an older copy must not come back over it.
            state.unsaved = None;
            state.notice = false;
        }
        result
    }

    fn save_and_note(&self, path: &Path, bak: &Path, state: &mut SaveState) -> Result<(), String> {
        let result = self.save_to(path, bak);
        if result.is_ok() {
            state.unsaved = None;
            state.notice = false;
        } else {
            state.notice |= state.unsaved.is_none();
            state.unsaved = Some(Box::new(self.clone()));
        }
        result
    }

    /// Cheap enough for every pass of the main loop; never waits for a save on another thread.
    pub fn save_failure_notice_due() -> bool {
        SAVE_STATE.try_lock().is_ok_and(|state| state.notice)
    }

    /// `true` once after saving began to fail: the user has to know the changes may be lost.
    pub fn take_save_failure_notice() -> bool {
        std::mem::take(&mut save_state().notice)
    }

    /// Writes the settings the last failed save has left. Does nothing when all is saved.
    pub fn retry_unsaved() -> Result<(), String> {
        let unsaved = save_state().unsaved.take();
        unsaved.map_or(Ok(()), |cfg| cfg.save())
    }

    fn save_to(&self, path: &Path, bak: &Path) -> Result<(), String> {
        // Settings saves from its own thread; both writers share the temp and backup files.
        static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _saving = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if is_newer_config(path) {
            return Err("config.toml is from a newer GlassShell and is not overwritten".into());
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        {
            // The file could not be copied aside at load time: do it before the first overwrite.
            let mut pending = pending_preserve();
            if let Some(i) = pending.iter().position(|p| p == path) {
                if path.exists() {
                    preserve_copy(path).map_err(|e| format!("cannot preserve config: {e}"))?;
                }
                pending.swap_remove(i);
            }
        }
        // Only a file that still parses may replace the rolling backup.
        let main_is_valid =
            read_settings_text(path).is_ok_and(|text| Self::parse_and_migrate(&text, None).is_ok());
        if main_is_valid {
            // The settings themselves can still be saved.
            if let Err(e) = fs::copy(path, bak) {
                crate::logging::log_msg(
                    LogLevel::Warn,
                    "config",
                    &format!("backup copy failed: {e}"),
                );
            }
        }
        self.export_to_path(path)
    }

    /// Exports portable settings snapshot to any user-chosen path (for reinstall/update/migration).
    pub fn export_to_path(&self, dest: &Path) -> Result<(), String> {
        let exe_dir = paths::current_paths().exe_dir;
        let normalized = self.normalize_paths_for_export(Some(&exe_dir));
        let text = toml::to_string_pretty(&normalized).map_err(|e| e.to_string())?;
        crate::atomic_file::replace_file(dest, text.as_bytes()).map_err(|e| e.to_string())
    }

    /// Imports settings from an exported backup file, validates schema, and saves as active config.
    pub fn import_from_path(src: &Path) -> Result<Self, String> {
        let cfg = Self::load_from_path(src)?;
        cfg.save()?;
        Ok(cfg)
    }
}

/// Lists count as one value: their order matters.
fn merge_changed_keys(into: &mut toml::Table, base: &toml::Table, changed: &toml::Table) {
    for (key, new) in changed {
        let old = base.get(key);
        if old == Some(new) {
            continue;
        }
        match (into.get_mut(key), old, new) {
            (
                Some(toml::Value::Table(into)),
                Some(toml::Value::Table(old)),
                toml::Value::Table(new),
            ) => merge_changed_keys(into, old, new),
            _ => {
                into.insert(key.clone(), new.clone());
            }
        }
    }
    for key in base.keys().filter(|key| !changed.contains_key(*key)) {
        into.remove(key);
    }
}

fn schema_version_of(raw: &toml::Value) -> i64 {
    raw.get("schema_version")
        .and_then(|v| v.as_integer())
        .unwrap_or(1)
}

/// A newer version wrote this file: saving it here would drop the settings unknown to this one.
fn is_newer_config(path: &Path) -> bool {
    read_settings_text(path)
        .ok()
        .and_then(|text| toml::from_str(&text).ok())
        .is_some_and(|raw| schema_version_of(&raw) > i64::from(CONFIG_SCHEMA_VERSION))
}

/// Where a TOML file is wrong. The text of the parser quotes the file, and errors go to the log.
pub(crate) fn toml_error(text: &str, error: &toml::de::Error) -> String {
    let Some(before) = error.span().and_then(|at| text.get(..at.start)) else {
        return "Invalid TOML or a value of the wrong type".into();
    };
    let line = before.matches('\n').count() + 1;
    let column = before.chars().rev().take_while(|c| *c != '\n').count() + 1;
    format!("Invalid TOML or a value of the wrong type at line {line}, column {column}")
}

/// Config files that failed to load and have no `.corrupt` copy yet.
fn pending_preserve() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    static PENDING: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps an unloadable config next to the original as `config.corrupt.toml`.
fn preserve_copy(path: &Path) -> std::io::Result<()> {
    fs::copy(path, path.with_extension("corrupt.toml")).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_dock_has_only_a_few_windows_programs() {
        let apps = default_pinned_apps();
        assert_eq!(apps[0].name, "File Explorer");
        for app in &apps {
            let known = [
                "File Explorer",
                "Microsoft Edge",
                "Notepad",
                "Calculator",
                "Settings",
            ];
            assert!(known.contains(&app.name.as_str()), "{}", app.name);
            let packaged = app.path.strip_prefix(r"shell:AppsFolder\");
            assert_eq!(packaged, app.aumid.as_deref());
        }
    }

    #[test]
    fn start_menu_pins_copied_from_the_dock_are_left_out() {
        let mut config = AppConfig::default();
        assert!(config.own_start_pins().is_empty());
        let dock = config.dock.pinned_apps.first().expect("a default Dock app");
        let copied = dock.path.to_uppercase();
        config.general.launchpad_pinned_apps = vec!["C:\\pad.exe".into()];
        config.general.start_pinned_apps =
            vec![copied, "C:\\pad.exe".into(), "C:\\mine.exe".into()];
        assert_eq!(config.own_start_pins(), ["C:\\mine.exe"]);
    }

    #[test]
    fn low_battery_warning_follows_the_user_level() {
        let mut bat = BatteryConfig {
            low_battery_alert_pct: 10,
            ..Default::default()
        };
        assert!(!bat.crossed_low_battery(false, 20, Some((false, 21))));
        assert!(bat.crossed_low_battery(false, 10, Some((false, 11))));
        assert!(!bat.crossed_low_battery(false, 9, Some((false, 10))));
        assert!(bat.crossed_low_battery(false, 8, Some((true, 8))));
        assert!(!bat.crossed_low_battery(true, 5, Some((false, 11))));
        bat.low_battery_alert_pct = 0;
        assert!(!bat.crossed_low_battery(false, 1, Some((false, 50))));
    }

    #[test]
    fn config_export_import_roundtrip() {
        let mut cfg = AppConfig::default();
        cfg.dock.icon_size = 62.0;
        cfg.topbar.height = 30.0;
        cfg.theme.dark_mode = false;
        cfg.theme.mode = Some(ThemeMode::Light);
        cfg.general.autostart = true;
        cfg.animations.reduced_motion = true;

        let tmp = std::env::temp_dir().join("glass_shell_test_backup.toml");
        cfg.export_to_path(&tmp).expect("export failed");

        let loaded = AppConfig::load_from_path(&tmp).expect("import failed");
        let _ = fs::remove_file(&tmp);

        assert_eq!(loaded.dock.icon_size, 62.0);
        assert_eq!(loaded.topbar.height, 30.0);
        assert!(!loaded.theme.dark_mode);
        assert_eq!(loaded.theme.resolved_mode(), ThemeMode::Light);
        assert!(loaded.general.autostart);
        assert!(loaded.animations.reduced_motion);
        assert_eq!(loaded.schema_version, CONFIG_SCHEMA_VERSION);
    }

    #[test]
    fn start_menu_defaults_backcompat_and_clamp() {
        let def = StartMenuConfig::default();
        assert_eq!(def.width, 720.0);
        assert_eq!(def.height, 680.0);
        assert!(!def.size_locked);
        assert!(def.show_recent);
        assert!(!def.always_show_dock);
        assert_eq!(def.monitor_mode, DockMonitorMode::Follow);
        assert_eq!(def.monitor_index, 0);
        let parsed: AppConfig = toml::from_str("schema_version = 3\n").unwrap();
        assert_eq!(parsed.start_menu, def);
        let legacy_tone: AppConfig =
            toml::from_str("[start_menu]\ntabs_tone = \"light\"\n").unwrap();
        assert_eq!(legacy_tone.start_menu, def);
        let hidden_recent: AppConfig =
            toml::from_str("[start_menu]\nshow_recent = false\nalways_show_dock = true\n").unwrap();
        assert!(!hidden_recent.start_menu.show_recent);
        assert!(hidden_recent.start_menu.always_show_dock);
        let encoded = toml::to_string(&hidden_recent).unwrap();
        let decoded: AppConfig = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded.start_menu, hidden_recent.start_menu);
        let specific: AppConfig =
            toml::from_str("[start_menu]\nmonitor_mode = \"Specific\"\nmonitor_index = 2\n")
                .unwrap();
        assert_eq!(specific.start_menu.monitor_mode, DockMonitorMode::Specific);
        assert_eq!(specific.start_menu.monitor_index, 2);
        let encoded_specific = toml::to_string(&specific).unwrap();
        let decoded_specific: AppConfig = toml::from_str(&encoded_specific).unwrap();
        assert_eq!(decoded_specific.start_menu, specific.start_menu);
        let mut clamped: AppConfig =
            toml::from_str("[start_menu]\nwidth = -50.0\nheight = 9999.0\nsize_locked = true\n")
                .unwrap();
        clamped.validate_and_clamp();
        assert_eq!(clamped.start_menu.width, 600.0);
        assert_eq!(clamped.start_menu.height, START_MENU_MAX_HEIGHT);
        assert!(clamped.start_menu.size_locked);
    }

    #[test]
    fn partial_legacy_config_loads_with_safe_defaults_and_migration() {
        let legacy_toml = r#"
[dock]
icon_size = 48.0
genie_animation = true
minimize_animation_style = "genie"
minimize_animation_ms = 380
[topbar]
clock_centered = true
"#;
        let (parsed, migration) =
            AppConfig::parse_and_migrate(legacy_toml, None).expect("legacy parse failed");
        let mig = migration.expect("migration report expected");
        assert_eq!(mig.from_version, 1);
        assert_eq!(mig.to_version, CONFIG_SCHEMA_VERSION);
        assert!(mig
            .deprecated_keys
            .contains(&"dock.genie_animation".to_string()));
        assert_eq!(parsed.dock.icon_size, 48.0);
        assert!(parsed.dock.auto_hide);
        assert!(parsed.dock.always_show_on_desktop);
        assert_eq!(parsed.dock.slide_speed, 1.0);
        assert_eq!(parsed.dock.auto_hide_delay_ms, 260);
        assert_eq!(parsed.dock.preview_show_delay_ms, 350);
        assert_eq!(parsed.dock.preview_hide_delay_ms, 200);
        assert!(parsed.dock.auto_hide_maximized);
        assert!(parsed.topbar.clock_centered);
        assert!(parsed.topbar.show_system_tray);
        assert!(parsed.battery.show_percentage);
        assert!(parsed.battery.colorize_icon);
        assert_eq!(parsed.battery.low_battery_alert_pct, 20);
        assert!(!parsed.privacy.telemetry_enabled);
        assert_eq!(parsed.updates.repo_owner, "leqsiii");
    }

    #[test]
    fn performance_profile_follows_the_hardware() {
        use PerformanceProfile as P;
        assert_eq!(P::for_hardware(16, 32_768, false), P::HighQuality);
        assert_eq!(P::for_hardware(8, 15_700, false), P::HighQuality);
        assert_eq!(P::for_hardware(16, 8_192, false), P::Balanced);
        assert_eq!(P::for_hardware(4, 32_768, false), P::Balanced);
        assert_eq!(P::for_hardware(16, 0, false), P::Balanced);
        assert_eq!(P::for_hardware(16, 32_768, true), P::LowResource);
        assert_eq!(P::for_hardware(2, 32_768, false), P::LowResource);
        assert_eq!(P::for_hardware(8, 4_096, false), P::LowResource);

        // A saved choice of an older version is ignored.
        let old: PerformanceConfig =
            toml::from_str("profile = \"LowResource\"\ncache_limit_mb = 32").unwrap();
        assert_eq!(old.cache_limit_mb, 32);
    }

    #[test]
    fn low_spec_blur_is_off_until_it_is_asked_for() {
        use PerformanceProfile as P;
        // An older config, with the blur on.
        let mut theme: ThemeConfig = toml::from_str("blur_enabled = true").unwrap();
        assert!(theme.blur_choice(P::Balanced) && theme.blur_choice(P::HighQuality));
        assert!(!theme.blur_choice(P::LowResource));

        theme.toggle_blur_choice(P::LowResource);
        assert!(theme.blur_choice(P::LowResource));
        theme.toggle_blur_choice(P::Balanced);
        assert!(!theme.blur_choice(P::Balanced) && theme.blur_choice(P::LowResource));
    }

    #[test]
    fn performance_profiles_enforce_real_limits() {
        assert!(!PerformanceProfile::LowResource.allow_live_previews(true));
        assert!(PerformanceProfile::Balanced.allow_live_previews(true));
    }

    #[test]
    fn app_config_effective_blur_respects_energy_saver_direction() {
        let mut cfg = AppConfig::default();
        cfg.theme.blur_enabled = true;
        assert!(cfg.effective_blur(false));
        assert!(!cfg.effective_blur(true));

        cfg.theme.blur_enabled = false;
        assert!(!cfg.effective_blur(false));
        assert!(!cfg.effective_blur(true));
    }

    #[test]
    fn memory_budget_scales_with_profile_and_cache_limit() {
        let low = PerformanceConfig::default().memory_budget_for(PerformanceProfile::LowResource);
        let bal = PerformanceConfig::default().memory_budget_for(PerformanceProfile::Balanced);
        let hi = PerformanceConfig::default().memory_budget_for(PerformanceProfile::HighQuality);

        assert!(low.dock_icon_max_entries < bal.dock_icon_max_entries);
        assert!(bal.dock_icon_max_entries < hi.dock_icon_max_entries);
        assert!(low.icon_extract_px < bal.icon_extract_px);
        assert!(bal.icon_extract_px < hi.icon_extract_px);
        assert!(low.media_artwork_max_px < bal.media_artwork_max_px);

        let tight = PerformanceConfig {
            cache_limit_mb: 8,
            ..Default::default()
        }
        .memory_budget_for(PerformanceProfile::HighQuality);
        assert!(tight.dock_icon_max_bytes < hi.dock_icon_max_bytes);
        assert!(tight.launchpad_raw_icon_max_bytes < hi.launchpad_raw_icon_max_bytes);
    }

    #[test]
    fn config_diff_detects_domain_changes_and_restart_requirement() {
        let base = AppConfig::default();
        assert!(!base.diff(&base).any());

        let mut backup_only = base.clone();
        backup_only.backup.max_backups = 18;
        let diff_backup = base.diff(&backup_only);
        assert!(diff_backup.any());
        assert!(diff_backup.backup);
        assert!(!diff_backup.affects_dock());
        assert!(!diff_backup.affects_topbar());
        assert!(!diff_backup.powertools);
        assert!(!diff_backup.restart_required);

        let mut gpu_changed = base.clone();
        gpu_changed.performance.hardware_acceleration = !base.performance.hardware_acceleration;
        let diff_gpu = base.diff(&gpu_changed);
        assert!(diff_gpu.performance);
        assert!(diff_gpu.restart_required);
        assert!(diff_gpu.affects_dock());
        assert!(diff_gpu.affects_topbar());

        let mut pt_changed = base.clone();
        pt_changed.powertools.awake = !base.powertools.awake;
        let diff_pt = base.diff(&pt_changed);
        assert!(diff_pt.powertools);
        assert!(diff_pt.affects_topbar());
        assert!(!diff_pt.restart_required);
    }

    #[test]
    fn atomic_export_and_reload_roundtrip() {
        let mut cfg = AppConfig::default();
        cfg.dock.icon_size = 58.0;
        cfg.theme.text_scale = 1.1;

        let dir = std::env::temp_dir().join("glass_shell_atomic_export_test");
        let _ = fs::create_dir_all(&dir);
        let dest = dir.join("config.toml");
        let _ = fs::remove_file(&dest);

        cfg.export_to_path(&dest).expect("atomic export failed");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no temporary file");
        let loaded = AppConfig::load_from_path(&dest).expect("reload failed");
        assert!((loaded.dock.icon_size - 58.0).abs() < 0.01);
        assert!((loaded.theme.text_scale - 1.1).abs() < 0.01);

        let _ = fs::remove_file(&dest);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn topbar_usable_width_lookup_is_per_resolution() {
        let cfg = AppConfig::default();
        assert!(cfg.topbar.usable_widths.is_empty());
        assert_eq!(cfg.topbar.usable_width_for_resolution(5760, 1080), None);

        let mut cfg = AppConfig::default();
        cfg.topbar.usable_widths.insert(
            "5760x1080".to_string(),
            TopBarUsableWidth {
                enabled: false,
                width: 500.0,
            },
        );
        assert_eq!(cfg.topbar.usable_width_for_resolution(5760, 1080), None);

        cfg.topbar.usable_widths.insert(
            "5760x1080".to_string(),
            TopBarUsableWidth {
                enabled: true,
                width: 500.0,
            },
        );
        cfg.topbar.usable_widths.insert(
            "1920x1080".to_string(),
            TopBarUsableWidth {
                enabled: true,
                width: 900.0,
            },
        );
        assert_eq!(
            cfg.topbar.usable_width_for_resolution(5760, 1080),
            Some(500.0)
        );
        assert_eq!(
            cfg.topbar.usable_width_for_resolution(1920, 1080),
            Some(900.0)
        );
        assert_eq!(cfg.topbar.usable_width_for_resolution(2560, 1440), None);
        assert_eq!(topbar_usable_width_key(5760, 1080), "5760x1080");
    }

    #[test]
    fn topbar_usable_width_clamps_each_entry_independently() {
        let mut cfg = AppConfig::default();
        cfg.topbar.usable_widths.insert(
            "5760x1080".to_string(),
            TopBarUsableWidth {
                enabled: true,
                width: 10.0,
            },
        );
        cfg.topbar.usable_widths.insert(
            "1920x1080".to_string(),
            TopBarUsableWidth {
                enabled: true,
                width: 99999.0,
            },
        );
        cfg.topbar.usable_widths.insert(
            "2560x1440".to_string(),
            TopBarUsableWidth {
                enabled: true,
                width: f32::NAN,
            },
        );
        cfg.topbar.usable_widths.insert(
            "3840x2160".to_string(),
            TopBarUsableWidth {
                enabled: true,
                width: 1200.0,
            },
        );
        cfg.validate_and_clamp();
        assert_eq!(
            cfg.topbar.usable_widths["5760x1080"].width,
            TOPBAR_USABLE_WIDTH_MIN
        );
        assert_eq!(
            cfg.topbar.usable_widths["1920x1080"].width,
            TOPBAR_USABLE_WIDTH_MAX
        );
        assert_eq!(
            cfg.topbar.usable_widths["2560x1440"].width,
            TOPBAR_USABLE_WIDTH_DEFAULT
        );
        assert_eq!(cfg.topbar.usable_widths["3840x2160"].width, 1200.0);
    }

    #[test]
    fn topbar_usable_widths_roundtrip_toml_and_ignore_old_global_keys() {
        let toml_text = r#"
[topbar.usable_widths."5760x1080"]
enabled = true
width = 500.0

[topbar.usable_widths."1920x1080"]
enabled = false
width = 900.0
"#;
        let (cfg, _) = AppConfig::parse_and_migrate(toml_text, None).expect("parse map");
        assert_eq!(
            cfg.topbar.usable_width_for_resolution(5760, 1080),
            Some(500.0)
        );
        assert_eq!(cfg.topbar.usable_width_for_resolution(1920, 1080), None);
        assert_eq!(cfg.topbar.usable_widths["1920x1080"].width, 900.0);

        let old_toml = r#"
[topbar]
usable_width_enabled = true
usable_width = 500.0
"#;
        let (old_cfg, _) =
            AppConfig::parse_and_migrate(old_toml, None).expect("old global keys must be ignored");
        assert!(old_cfg.topbar.usable_widths.is_empty());
        assert_eq!(old_cfg.topbar.usable_width_for_resolution(5760, 1080), None);
    }

    #[test]
    fn topbar_usable_width_helpers_center_and_fall_back() {
        assert_eq!(topbar_effective_width(false, 1000.0, 5000.0), 5000.0);
        assert_eq!(topbar_effective_width(true, 1000.0, 5000.0), 1000.0);
        assert_eq!(topbar_usable_rect(true, 1000.0, 5000.0), (2000.0, 1000.0));
        assert_eq!(topbar_effective_width(true, 1920.0, 1280.0), 1280.0);
        assert_eq!(topbar_usable_rect(true, 1920.0, 1280.0), (0.0, 1280.0));
        assert_eq!(topbar_effective_width(true, 6000.0, 5000.0), 5000.0);
        assert_eq!(topbar_usable_rect(true, f32::NAN, 5000.0), (1540.0, 1920.0));
    }

    #[test]
    fn toml_nan_and_inf_values_fall_back_to_safe_defaults_without_panic() {
        let hostile_toml = r#"
schema_version = 3

[dock]
icon_size = nan
max_icon_size = inf
magnification_range = -inf
icon_spacing = nan
padding_x = -inf
padding_y = inf
bottom_margin = nan
corner_radius = nan
slide_speed = inf
preview_card_size = nan

[topbar]
height = nan

[topbar.weather]
enabled = true
latitude = nan
longitude = inf
has_coords = true

[theme]
glass_opacity = nan
border_opacity = inf
text_scale = -inf
accent_color = [nan, inf, -inf, 0.5]

[animations]
intensity = nan
"#;
        let (cfg, _) = AppConfig::parse_and_migrate(hostile_toml, None)
            .expect("TOML with NaN/Inf should parse and clamp safely without panicking");

        assert_eq!(cfg.dock.icon_size, default_icon_size());
        assert_eq!(cfg.dock.max_icon_size, default_max_icon_size());
        assert_eq!(cfg.dock.magnification_range, default_magnification_range());
        assert_eq!(cfg.dock.icon_spacing, default_icon_spacing());
        assert_eq!(cfg.dock.padding_x, default_padding_x());
        assert_eq!(cfg.dock.padding_y, default_padding_y());
        assert_eq!(cfg.dock.bottom_margin, default_bottom_margin());
        assert_eq!(cfg.dock.corner_radius, default_corner_radius());
        assert_eq!(cfg.dock.slide_speed, default_slide_speed());
        assert_eq!(cfg.dock.preview_card_size, default_preview_card_size());
        assert_eq!(cfg.topbar.height, default_topbar_height());
        assert!(!cfg.topbar.weather.has_coords);
        assert_eq!(cfg.topbar.weather.latitude, 0.0);
        assert_eq!(cfg.topbar.weather.longitude, 0.0);
        assert_eq!(cfg.theme.glass_opacity, default_glass_opacity());
        assert_eq!(cfg.theme.border_opacity, default_border_opacity());
        assert_eq!(cfg.theme.text_scale, default_text_scale());
        let def_acc = default_accent_color();
        assert_eq!(
            cfg.theme.accent_color,
            [def_acc[0], def_acc[1], def_acc[2], 0.5]
        );
        assert_eq!(cfg.animations.intensity, default_anim_intensity());
        assert_eq!(
            cfg.animations.effective_intensity(),
            default_anim_intensity()
        );
    }

    #[test]
    fn monitor_selection_defaults_to_primary_and_falls_back_when_disconnected() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.dock.monitor_mode, DockMonitorMode::Primary);
        assert_eq!(cfg.dock.monitor_index, 0);
        assert_eq!(cfg.topbar.monitor_mode, TopBarMonitorMode::Primary);
        assert_eq!(cfg.topbar.monitor_index, 0);

        assert_eq!(
            resolve_dock_monitor_index(DockMonitorMode::Primary, 2, 3),
            0
        );
        assert_eq!(
            resolve_dock_monitor_index(DockMonitorMode::Specific, 2, 3),
            2
        );
        assert_eq!(
            resolve_dock_monitor_index(DockMonitorMode::Specific, 5, 2),
            0
        );
        assert_eq!(
            resolve_dock_monitor_index(DockMonitorMode::Specific, 1, 0),
            0
        );

        assert_eq!(
            resolve_topbar_primary_index(TopBarMonitorMode::Primary, 2, 3),
            0
        );
        assert_eq!(
            resolve_topbar_primary_index(TopBarMonitorMode::All, 2, 3),
            0
        );
        assert_eq!(
            resolve_topbar_primary_index(TopBarMonitorMode::Specific, 1, 3),
            1
        );
        assert_eq!(
            resolve_topbar_primary_index(TopBarMonitorMode::Specific, 4, 2),
            0
        );

        assert!(!topbar_uses_secondary_monitors(TopBarMonitorMode::Primary));
        assert!(!topbar_uses_secondary_monitors(TopBarMonitorMode::Specific));
        assert!(topbar_uses_secondary_monitors(TopBarMonitorMode::All));
    }

    #[test]
    fn live_system_theme_sync_produces_non_empty_diff_without_mutating_baseline() {
        let mut current = AppConfig::default();
        current.theme.set_mode(ThemeMode::System, true);
        assert!(current.theme.dark_mode);

        let mut next = current.clone();
        assert!(next.theme.sync_system_dark_mode(false));
        assert!(!next.theme.dark_mode);
        assert!(current.theme.dark_mode, "baseline must remain unmutated");

        let diff = current.diff(&next);
        assert!(diff.any());
        assert!(diff.theme);
        assert!(diff.affects_dock());
        assert!(diff.affects_topbar());

        // Explicit Dark/Light modes must ignore OS theme changes
        let mut fixed_dark = AppConfig::default();
        fixed_dark.theme.set_mode(ThemeMode::Dark, true);
        let mut fixed_next = fixed_dark.clone();
        assert!(!fixed_next.theme.sync_system_dark_mode(false));
        assert!(!fixed_dark.diff(&fixed_next).any());
    }

    #[test]
    fn control_center_and_widgets_config_roundtrip_and_diff() {
        let mut cfg = AppConfig::default();
        assert_eq!(
            cfg.control_center.visible_tiles().len(),
            DEFAULT_CONTROL_CENTER_TILES.len()
        );
        assert!(cfg.control_center.hidden_tiles.is_empty());
        cfg.control_center.hidden_tiles = vec!["hotspot".into(), "invalid_tile".into()];
        cfg.control_center.custom_apps.push(ControlCenterAppTile {
            name: "Spotify".into(),
            path: r"C:\Apps\Spotify.exe".into(),
            args: String::new(),
        });
        let id = cfg.widgets.add_widget(
            crate::WidgetKind::Clock,
            crate::WidgetSize::MediumHorizontal,
        );
        assert!(id > 0);
        assert_eq!(cfg.widgets.items[0].kind, crate::WidgetKind::Clock);
        assert_eq!(
            cfg.widgets.items[0].size,
            crate::WidgetSize::MediumHorizontal
        );

        let toml_text = toml::to_string_pretty(&cfg).expect("serialize");
        let (parsed, _) = AppConfig::parse_and_migrate(&toml_text, None).expect("parse");
        assert_eq!(
            parsed.control_center.hidden_tiles,
            vec!["hotspot".to_string()]
        );
        assert_eq!(parsed.control_center.custom_apps.len(), 1);
        assert_eq!(parsed.control_center.custom_apps[0].name, "Spotify");
        assert_eq!(parsed.widgets.items.len(), 1);
        assert_eq!(
            parsed.widgets.items[0].size,
            crate::WidgetSize::MediumHorizontal
        );

        // Explicit empty hidden_tiles stays empty (all 12 tiles visible) after round-trip.
        let (all_shown, _) =
            AppConfig::parse_and_migrate("[control_center]\nhidden_tiles = []\n", None)
                .expect("parse empty hidden_tiles");
        assert!(all_shown.control_center.hidden_tiles.is_empty());
        assert_eq!(all_shown.control_center.visible_tiles().len(), 12);

        let default_cfg = AppConfig::default();
        let diff = default_cfg.diff(&parsed);
        assert!(diff.affects_widgets());
        assert!(diff.affects_topbar());
    }

    #[test]
    fn legacy_accent_defaults_upgrade_for_wcag_primary_buttons() {
        let legacy_blue = "[theme]\naccent_color = [0.04, 0.52, 1.0, 1.0]\n";
        let (blue_cfg, _) = AppConfig::parse_and_migrate(legacy_blue, None).expect("parse");
        assert_eq!(blue_cfg.theme.accent_color, [0.02, 0.42, 0.95, 1.0]);

        let legacy_rose = "[theme]\naccent_color = [0.92, 0.28, 0.48, 1.0]\n";
        let (rose_cfg, _) = AppConfig::parse_and_migrate(legacy_rose, None).expect("parse");
        assert_eq!(rose_cfg.theme.accent_color, [0.82, 0.17, 0.38, 1.0]);
    }

    #[test]
    fn weather_config_multi_city_sync_select_and_remove() {
        let mut wcfg = WeatherConfig {
            enabled: true,
            city_name: "Lviv".into(),
            city_subtitle: "Ukraine".into(),
            latitude: 49.8397,
            longitude: 24.0297,
            has_coords: true,
            use_fahrenheit: false,
            saved_cities: Vec::new(),
        };
        wcfg.ensure_synced();
        assert_eq!(wcfg.saved_cities.len(), 1);
        assert!(wcfg.is_primary_city(&wcfg.saved_cities[0]));

        // Add Kyiv without stealing TopBar active city
        wcfg.add_or_select_city(
            SavedWeatherCity {
                name: "Kyiv".into(),
                subtitle: "Ukraine".into(),
                latitude: 50.4501,
                longitude: 30.5234,
                name_lang: "en".into(),
            },
            false,
        );
        assert_eq!(wcfg.saved_cities.len(), 2);
        assert_eq!(wcfg.city_name, "Lviv");

        // Switch primary to Kyiv
        assert!(wcfg.select_saved_city(1));
        assert_eq!(wcfg.city_name, "Kyiv");
        assert!(wcfg.is_primary_city(&wcfg.saved_cities[1]));

        // Removing the active city automatically promotes the next saved city
        assert!(wcfg.remove_saved_city(1));
        assert_eq!(wcfg.saved_cities.len(), 1);
        assert_eq!(wcfg.city_name, "Lviv");
    }

    #[test]
    fn weather_config_localization_helpers() {
        let mut wcfg = WeatherConfig {
            enabled: true,
            city_name: "Lviv".into(),
            city_subtitle: "Lviv Oblast, Ukraine".into(),
            latitude: 49.8397,
            longitude: 24.0297,
            has_coords: true,
            use_fahrenheit: false,
            saved_cities: vec![
                SavedWeatherCity {
                    name: "Lviv".into(),
                    subtitle: "Lviv Oblast, Ukraine".into(),
                    latitude: 49.8397,
                    longitude: 24.0297,
                    name_lang: String::new(),
                },
                SavedWeatherCity {
                    name: "Умань".into(),
                    subtitle: "Черкаська область, Україна".into(),
                    latitude: 48.7487,
                    longitude: 30.2218,
                    name_lang: "uk".into(),
                },
            ],
        };
        let need = wcfg.cities_needing_localization("uk");
        assert_eq!(need.len(), 1);
        assert_eq!(need[0].0, "Lviv");

        assert!(wcfg.apply_localized_city(
            49.8397,
            24.0297,
            Some(("Львів", "Львівська область, Україна")),
            "uk",
        ));
        assert_eq!(wcfg.city_name, "Львів");
        assert_eq!(wcfg.city_subtitle, "Львівська область, Україна");
        assert_eq!(wcfg.saved_cities[0].name, "Львів");
        assert_eq!(wcfg.saved_cities[0].name_lang, "uk");
        assert!(wcfg.cities_needing_localization("uk").is_empty());

        // Calling again with identical values returns false
        assert!(!wcfg.apply_localized_city(
            49.8397,
            24.0297,
            Some(("Львів", "Львівська область, Україна")),
            "uk",
        ));
    }

    #[test]
    fn layout_switch_assist_is_off_until_the_user_turns_it_on() {
        let parse = |toml: &str| AppConfig::parse_and_migrate(toml, None).expect("parses").0;
        assert!(!AppConfig::default().general.layout_switch_assist);
        assert!(
            !parse("[topbar]\nenabled = true\n")
                .general
                .layout_switch_assist
        );
    }

    #[test]
    fn visualizer_places_inherit_the_old_shared_switch() {
        let parse = |toml: &str| {
            AppConfig::parse_and_migrate(toml, None)
                .expect("parses")
                .0
                .media
        };

        let off = parse("[media]\nvisualizer_in_player = false\n");
        assert!(!off.visualizer_in_topbar && !off.visualizer_in_island);
        assert!(!off.visualizer_in_widget && !off.visualizer_in_banner);

        let mixed = parse("[media]\nvisualizer_in_player = false\nvisualizer_in_widget = true\n");
        assert!(mixed.visualizer_in_widget && !mixed.visualizer_in_island);

        let on = parse("[media]\nvisualizer_in_player = true\n");
        assert!(on.visualizer_in_topbar && on.visualizer_in_banner);

        // Without the old key: on only in Glass Island and the widget.
        for fresh in [
            "[topbar]\nenabled = true\n",
            "[media]\nshow_in_topbar = false\n",
        ] {
            let media = parse(fresh);
            assert_eq!(media, MediaConfig::default());
            assert!(media.visualizer_in_island && media.visualizer_in_widget);
            assert!(!media.visualizer_in_player && !media.visualizer_in_topbar);
            assert!(!media.visualizer_in_banner);
        }
    }

    #[test]
    fn dock_reveal_strip_is_centered_on_every_screen() {
        let mut dock = DockConfig::default();
        assert_eq!(dock.reveal_strip_px(0, 2000), (150, 1700));
        dock.reveal_width_percent = 100;
        assert_eq!(dock.reveal_strip_px(-2560, 2560), (-2560, 2560));
        dock.reveal_width_percent = 20;
        assert_eq!(dock.reveal_strip_px(1920, 1000), (2320, 200));
        // A hand-edited value never leaves the Dock without a way back.
        dock.reveal_width_percent = 0;
        assert_eq!(dock.reveal_strip_px(0, 1000), (450, 100));
    }

    #[test]
    fn beat_glow_places_inherit_the_old_shared_switch() {
        let parse = |toml: &str| {
            AppConfig::parse_and_migrate(toml, None)
                .expect("parses")
                .0
                .media
        };
        let off = parse("[media]\nvisualizer_beat_border = false\n");
        assert!(!off.beat_border_in_island && !off.beat_border_in_widget);

        let mixed = parse(
            "[media]\nvisualizer_beat_border = false\nbeat_border_in_island = true\nbeat_border_in_widget = false\n",
        );
        assert!(mixed.beat_border_in_island && !mixed.beat_border_in_widget);

        let fresh = parse("[media]\nshow_in_topbar = false\n");
        assert!(fresh.beat_border_in_island && fresh.beat_border_in_widget);
    }

    #[test]
    fn glass_island_config_clamps_migrates_and_diffs() {
        // Legacy config without [topbar.glass_island] deserializes with clean defaults.
        let (legacy, _) = AppConfig::parse_and_migrate("[topbar]\nenabled = true\n", None)
            .expect("legacy TOML parses");
        assert_eq!(
            legacy.topbar.glass_island.mode,
            GlassIslandMode::TopBarNotch
        );
        assert!(!legacy.topbar.glass_island.click_only_expand);
        assert!((legacy.topbar.glass_island.standalone_scale - 1.0).abs() < 1e-4);
        assert!(legacy.media.visualizer_beat_border);
        assert!(legacy.topbar.glass_island.show_transfers);
        assert!(legacy.topbar.glass_island.show_devices);
        assert!(legacy.topbar.glass_island.show_shelf);

        // NaN & out-of-range values clamp safely without panicking.
        let mut bad = AppConfig::default();
        bad.topbar.glass_island.standalone_offset_y = f32::NAN;
        bad.topbar.glass_island.standalone_scale = 9.0;
        bad.validate_and_clamp();
        assert!(bad.topbar.glass_island.standalone_offset_y.is_finite());
        assert!((0.0..=64.0).contains(&bad.topbar.glass_island.standalone_offset_y));
        assert_eq!(bad.topbar.glass_island.standalone_scale, 1.35);

        // Diff propagation: media -> affects_widgets(), glass_island -> affects_glass_island().
        let base = AppConfig::default();
        let mut media_changed = base.clone();
        media_changed.media.visualizer_in_player = !base.media.visualizer_in_player;
        let media_diff = base.diff(&media_changed);
        assert!(media_diff.media);
        assert!(media_diff.affects_widgets());

        let mut island_changed = base.clone();
        island_changed.topbar.glass_island.mode = GlassIslandMode::StandaloneBottom;
        let island_diff = base.diff(&island_changed);
        assert!(island_diff.affects_glass_island());

        let mut beat_changed = base.clone();
        beat_changed.media.visualizer_beat_border = false;
        assert!(base.diff(&beat_changed).media);

        let mut shelf_changed = base.clone();
        shelf_changed.topbar.glass_island.show_shelf = false;
        assert!(base.diff(&shelf_changed).affects_glass_island());
    }

    #[test]
    fn launchpad_hidden_and_launches_round_trip() {
        let mut cfg = AppConfig::default();
        cfg.general.launchpad_hidden = vec!["some tool".into()];
        cfg.general
            .launchpad_launches
            .insert("google chrome".into(), 3);
        let encoded = toml::to_string(&cfg).expect("serialize config");
        let (decoded, _) = AppConfig::parse_and_migrate(&encoded, None).expect("parse config");
        assert_eq!(
            decoded.general.launchpad_hidden,
            cfg.general.launchpad_hidden
        );
        assert_eq!(
            decoded.general.launchpad_launches,
            cfg.general.launchpad_launches
        );
    }

    #[test]
    fn dock_cursor_glint_defaults_to_halo_and_round_trips() {
        let legacy = "schema_version = 3\n[dock]\nicon_size = 48.0\n";
        let (cfg, _) = AppConfig::parse_and_migrate(legacy, None).expect("parse legacy v3");
        assert_eq!(cfg.dock.cursor_glint, DockGlintStyle::Halo);

        for style in [
            DockGlintStyle::Off,
            DockGlintStyle::Halo,
            DockGlintStyle::Fade,
        ] {
            let mut changed = cfg.clone();
            changed.dock.cursor_glint = style;
            let encoded = toml::to_string(&changed).expect("serialize config");
            let (decoded, _) = AppConfig::parse_and_migrate(&encoded, None).expect("parse config");
            assert_eq!(decoded.dock.cursor_glint, style);
        }
    }

    #[test]
    fn v22_theme_and_media_fields_default_losslessly_and_clamp() {
        // Legacy v3 TOML missing all new v2.2 keys must parse cleanly with canonical defaults.
        let old_v3 = r#"
schema_version = 3
[theme]
dark_mode = true
glass_opacity = 0.52
[media]
show_track_toast = true
"#;
        let (cfg, _) = AppConfig::parse_and_migrate(old_v3, None).expect("parse legacy v3");
        assert_eq!(cfg.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(cfg.theme.glass_preset, GlassPreset::Balanced);
        assert_eq!(cfg.theme.chromatic_edge, ChromaticEdgeMode::Subtle);
        assert_eq!(cfg.theme.glass_tint_strength, 0.0);
        assert!(cfg.theme.custom_recent_accents.is_empty());
        assert_eq!(cfg.media.visualizer_palette, VisualizerPalette::AlbumArt);
        assert_eq!(cfg.media.visualizer_duo, None);

        // Clamp NaN / out-of-range glass_tint_strength and dedup/cap custom_recent_accents at 5.
        let mut bad = cfg;
        bad.theme.glass_tint_strength = f32::NAN;
        bad.validate_and_clamp();
        assert_eq!(bad.theme.glass_tint_strength, 0.0);
        bad.theme.glass_tint_strength = 0.90;
        bad.validate_and_clamp();
        assert_eq!(bad.theme.glass_tint_strength, 0.15);

        for c in [
            [1, 2, 3],
            [4, 5, 6],
            [1, 2, 3],
            [7, 8, 9],
            [10, 11, 12],
            [13, 14, 15],
            [16, 17, 18],
        ] {
            bad.theme.push_recent_accent(c);
        }
        assert_eq!(bad.theme.custom_recent_accents.len(), 5);
        assert_eq!(bad.theme.custom_recent_accents[0], [16, 17, 18]);
        bad.theme.custom_recent_accents.push([16, 17, 18]);
        bad.theme.custom_recent_accents.push([99, 99, 99]);
        bad.validate_and_clamp();
        assert_eq!(bad.theme.custom_recent_accents.len(), 5);

        // ThemeMode::Schedule round-trip and light_switch_day/night_hour evaluation.
        bad.theme.dark_mode = false;
        bad.theme.set_mode(ThemeMode::Schedule, false);
        assert_eq!(bad.theme.resolved_mode(), ThemeMode::Schedule);
        assert!(ThemeConfig::scheduled_dark_for_hour(22, 7, 20));
        assert!(ThemeConfig::scheduled_dark_for_hour(6, 7, 20));
        assert!(!ThemeConfig::scheduled_dark_for_hour(12, 7, 20));
        assert!(bad.theme.sync_scheduled_dark_mode(23, 7, 20));
        assert!(bad.theme.dark_mode);
        assert!(!bad.theme.sync_scheduled_dark_mode(23, 7, 20));
        assert!(bad.theme.sync_scheduled_dark_mode(12, 7, 20));
        assert!(!bad.theme.dark_mode);
        let toml_out = toml::to_string(&bad).expect("serialize");
        let (reloaded, _) = AppConfig::parse_and_migrate(&toml_out, None).expect("reparse");
        assert_eq!(reloaded.theme.resolved_mode(), ThemeMode::Schedule);
        assert_eq!(reloaded.theme.glass_preset, GlassPreset::Balanced);
    }

    #[test]
    fn theme_mode_4way_indices_and_light_switch_never_override_explicit_dark_at_1054am() {
        // Daytime hour 10:54 AM with default schedule 07:00..19:00 -> schedule wants Light (`false`).
        let desired_dark_at_1054 = ThemeConfig::scheduled_dark_for_hour(10, 7, 19);
        assert!(!desired_dark_at_1054);

        // 0: System, 1: Light, 2: Dark, 3: Schedule
        let modes = [
            (0usize, ThemeMode::System, false, false),
            (1usize, ThemeMode::Light, true, false),
            (2usize, ThemeMode::Dark, false, true),
            (3usize, ThemeMode::Schedule, false, false),
        ];
        for (idx, mode, os_dark, expected_dark_when_applied) in modes {
            let mut cfg = AppConfig::default();
            // Simulate previously enabled Light Switch!
            cfg.powertools.light_switch = true;
            cfg.powertools.light_switch_day_hour = 7;
            cfg.powertools.light_switch_night_hour = 19;
            cfg.theme.set_mode(mode, os_dark);
            cfg.powertools.light_switch = mode == ThemeMode::Schedule;

            if mode == ThemeMode::Dark {
                assert_eq!(idx, 2);
                assert!(!cfg.powertools.light_switch);
                assert_eq!(cfg.theme.resolved_mode(), ThemeMode::Dark);
                assert!(cfg.theme.dark_mode);
                // Even if caller tries applying 10:54 AM schedule result, Dark MUST stay true!
                assert!(!cfg.apply_light_switch_if_scheduled(desired_dark_at_1054));
                assert!(cfg.theme.dark_mode);
            } else if mode == ThemeMode::Light {
                assert_eq!(idx, 1);
                assert!(!cfg.powertools.light_switch);
                assert!(!cfg.theme.dark_mode);
                assert!(!cfg.apply_light_switch_if_scheduled(true));
                assert!(!cfg.theme.dark_mode);
            } else if mode == ThemeMode::System {
                assert_eq!(idx, 0);
                assert!(!cfg.powertools.light_switch);
                assert_eq!(cfg.theme.dark_mode, os_dark);
                assert!(!cfg.apply_light_switch_if_scheduled(true));
                assert_eq!(cfg.theme.dark_mode, os_dark);
            } else {
                assert_eq!(idx, 3);
                assert!(cfg.powertools.light_switch);
                cfg.theme.dark_mode = true;
                assert!(cfg.apply_light_switch_if_scheduled(desired_dark_at_1054));
                assert!(!cfg.theme.dark_mode);
                // Crucially, `ThemeMode::Schedule` must remain preserved!
                assert_eq!(cfg.theme.resolved_mode(), ThemeMode::Schedule);
            }

            if mode != ThemeMode::Schedule {
                assert_eq!(cfg.theme.dark_mode, expected_dark_when_applied);
            }
        }

        // Even if a legacy TOML had `mode = Dark` AND `light_switch = true`,
        // `apply_light_switch_if_scheduled` MUST refuse to flip Dark -> Light at 10:54 AM!
        let mut legacy = AppConfig::default();
        legacy.powertools.light_switch = true;
        legacy.theme.mode = Some(ThemeMode::Dark);
        legacy.theme.dark_mode = true;
        assert!(!legacy.apply_light_switch_if_scheduled(false));
        assert!(legacy.theme.dark_mode);
        assert_eq!(legacy.theme.resolved_mode(), ThemeMode::Dark);

        // Explicit dark mode helper disables `light_switch` cleanly.
        legacy.apply_explicit_dark_mode(false);
        assert!(!legacy.powertools.light_switch);
        assert!(!legacy.theme.dark_mode);
        assert_eq!(legacy.theme.resolved_mode(), ThemeMode::Light);
    }

    #[test]
    fn corner_preset_matches_design_module_and_vivid_chameleon_defaults_true() {
        for preset in CornerPreset::ALL {
            assert_eq!(
                preset.radius_scale(),
                crate::design::corner_preset_multiplier(*preset),
                "CornerPreset::{preset:?} diverged from design.rs"
            );
            let mut theme = ThemeConfig::default();
            theme.set_corner_preset(*preset);
            assert!(
                (theme.effective_radius_scale() - preset.radius_scale()).abs() < 1e-5,
                "effective_radius_scale clipped CornerPreset::{preset:?}"
            );
        }

        let cfg = AppConfig::default();
        assert!(cfg.topbar.adaptive_preserve_bright_dark);
        let toml_str = toml::to_string(&cfg).expect("serialize default config");
        let parsed: AppConfig = toml::from_str(&toml_str).expect("deserialize roundtrip");
        assert!(parsed.topbar.adaptive_preserve_bright_dark);

        let mut muted = cfg.clone();
        muted.topbar.adaptive_preserve_bright_dark = false;
        let diff = cfg.diff(&muted);
        assert!(diff.topbar);
    }

    #[test]
    fn wallpaper_config_backward_compat_roundtrip_and_clamping() {
        // Legacy v3 TOML without `[wallpaper]` section deserializes cleanly to defaults.
        let legacy_toml = "schema_version = 3\n[theme]\ndark_mode = true\n";
        let (parsed_legacy, _) = AppConfig::parse_and_migrate(legacy_toml, None).unwrap();
        assert_eq!(parsed_legacy.wallpaper, WallpaperConfig::default());
        assert_eq!(parsed_legacy.wallpaper.mode, WallpaperMode::Picture);
        assert_eq!(parsed_legacy.wallpaper.fit, WallpaperFit::Fill);
        assert_eq!(parsed_legacy.wallpaper.dim_pct, 0);
        assert_eq!(parsed_legacy.wallpaper.blur_pct, 0);
        assert!(!parsed_legacy.wallpaper.auto_accent_from_wallpaper);
        assert!(parsed_legacy.wallpaper.slideshow_pause_on_battery);

        // Full roundtrip with clamping & diff detection.
        let mut cfg = AppConfig::default();
        cfg.wallpaper.mode = WallpaperMode::Slideshow;
        cfg.wallpaper.fit = WallpaperFit::Span;
        cfg.wallpaper.solid_color = [18, 92, 164];
        cfg.wallpaper.day_wallpaper = r"C:\Wallpapers\day.jpg".into();
        cfg.wallpaper.night_wallpaper = r"C:\Wallpapers\night.jpg".into();
        cfg.wallpaper.dim_pct = 99;
        cfg.wallpaper.blur_pct = 250;
        cfg.wallpaper.slideshow_interval_mins = 0;
        cfg.wallpaper.slideshow_shuffle = true;
        cfg.wallpaper.auto_accent_from_wallpaper = true;
        cfg.wallpaper
            .per_monitor_wallpapers
            .insert("mon-1".into(), r"C:\Wallpapers\m1.png".into());
        cfg.validate_and_clamp();

        assert_eq!(cfg.wallpaper.dim_pct, 40);
        assert_eq!(cfg.wallpaper.blur_pct, 100);
        assert_eq!(cfg.wallpaper.slideshow_interval_mins, 1);

        let serialized = toml::to_string_pretty(&cfg).unwrap();
        let (roundtrip, _) = AppConfig::parse_and_migrate(&serialized, None).unwrap();
        assert_eq!(roundtrip.wallpaper, cfg.wallpaper);

        let diff = AppConfig::default().diff(&roundtrip);
        assert!(diff.wallpaper);
        assert!(diff.any());
    }

    #[test]
    fn wallpaper_fit_registry_mapping_and_day_night_resolution() {
        for &fit in WallpaperFit::ALL {
            let (style, tile) = fit.registry_style_and_tile();
            assert_eq!(WallpaperFit::from_registry_style_and_tile(style, tile), fit);
        }
        assert_eq!(WallpaperFit::Fill.registry_style_and_tile(), ("10", "0"));
        assert_eq!(WallpaperFit::Span.registry_style_and_tile(), ("22", "0"));

        let mut wp = WallpaperConfig::default();
        assert_eq!(wp.resolve_day_night_path(false), None);
        assert_eq!(wp.resolve_day_night_path(true), None);
        wp.day_wallpaper = r"D:\day.jpg".into();
        wp.night_wallpaper = r"D:\night.jpg".into();
        assert_eq!(wp.resolve_day_night_path(false), Some(r"D:\day.jpg"));
        assert_eq!(wp.resolve_day_night_path(true), Some(r"D:\night.jpg"));
    }

    fn scratch_config(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("gs_cfg_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch dir");
        (dir.join("config.toml"), dir.join("config.bak.toml"))
    }

    fn cfg_with_icon(size: f32) -> String {
        format!("schema_version = {CONFIG_SCHEMA_VERSION}\n[dock]\nicon_size = {size:.1}\n")
    }

    #[test]
    fn missing_config_creates_defaults_as_first_run() {
        let (path, bak) = scratch_config("missing");
        let (_, first_run) = AppConfig::load_or_create_at(&path, &bak);
        assert!(first_run);
        assert!(path.exists());
    }

    #[test]
    fn invalid_config_without_backup_is_left_untouched() {
        let (path, bak) = scratch_config("corrupt");
        fs::write(&path, "[dock\nicon_size = ").unwrap();
        let (_, first_run) = AppConfig::load_or_create_at(&path, &bak);
        assert!(!first_run);
        assert_eq!(fs::read_to_string(&path).unwrap(), "[dock\nicon_size = ");
        let copy = path.with_extension("corrupt.toml");
        assert_eq!(fs::read_to_string(copy).unwrap(), "[dock\nicon_size = ");
        assert!(!bak.exists());
    }

    #[test]
    fn a_config_of_a_newer_version_is_never_changed() {
        let (path, bak) = scratch_config("newer");
        let newer = "schema_version = 900\nfuture_setting = 7\n";
        fs::write(&path, newer).unwrap();
        fs::write(&bak, cfg_with_icon(62.0)).unwrap();
        let (cfg, first_run) = AppConfig::load_or_create_at(&path, &bak);
        assert!(!first_run);
        assert_eq!(cfg.dock.icon_size, 62.0, "the backup is only read");
        assert!(cfg.save_to(&path, &bak).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), newer);
        assert_eq!(fs::read_to_string(&bak).unwrap(), cfg_with_icon(62.0));
        assert!(AppConfig::load_from_path(&path)
            .unwrap_err()
            .contains("900"));
    }

    #[test]
    fn a_parse_error_names_the_place_and_not_the_content() {
        for (text, place) in [
            (
                "schema_version = 3\n[general]\nautostart = \"MARK\"\n",
                "line 3, column 13",
            ),
            ("[general]\nlanguage = \"MARK\n", "line 2"),
        ] {
            let error = AppConfig::parse_and_migrate(text, None).unwrap_err();
            assert!(error.contains(place), "{error}");
            assert!(!error.contains("MARK"), "{error}");
        }
    }

    #[test]
    fn invalid_config_never_replaces_a_good_backup() {
        let (path, bak) = scratch_config("good_bak");
        fs::write(&path, "garbage =").unwrap();
        fs::write(&bak, cfg_with_icon(62.0)).unwrap();
        let (cfg, first_run) = AppConfig::load_or_create_at(&path, &bak);
        assert!(!first_run);
        assert_eq!(cfg.dock.icon_size, 62.0);
        assert_eq!(fs::read_to_string(&bak).unwrap(), cfg_with_icon(62.0));
        let restored = AppConfig::load_from_path(&path).expect("restored from backup");
        assert_eq!(restored.dock.icon_size, 62.0);
    }

    #[test]
    fn a_failed_save_is_told_once_and_kept_for_a_retry() {
        let (path, bak) = scratch_config("save_fails");
        let mut state = SaveState {
            unsaved: None,
            notice: false,
        };
        let mut cfg = AppConfig::default();
        // A folder in place of the file cannot be written over.
        fs::create_dir(&path).unwrap();
        assert!(cfg.save_and_note(&path, &bak, &mut state).is_err());
        assert!(std::mem::take(&mut state.notice));
        cfg.dock.icon_size = 62.0;
        assert!(cfg.save_and_note(&path, &bak, &mut state).is_err());
        assert!(!state.notice, "no message for every next failure");

        fs::remove_dir(&path).unwrap();
        // The newest settings are the ones that wait.
        let left = state.unsaved.take().unwrap();
        left.save_and_note(&path, &bak, &mut state).unwrap();
        assert!(state.unsaved.is_none());
        let (again, _) = AppConfig::load_or_create_at(&path, &bak);
        assert_eq!(again.dock.icon_size, 62.0);
    }

    #[test]
    fn a_draft_that_was_not_saved_does_not_come_back_with_the_retry() {
        let (path, bak) = scratch_config("draft_fails");
        let mut state = SaveState {
            unsaved: None,
            notice: false,
        };
        let with_icon = |size| {
            let mut cfg = AppConfig::default();
            cfg.dock.icon_size = size;
            cfg
        };
        fs::create_dir(&path).unwrap();
        assert!(with_icon(62.0).save_draft(&path, &bak, &mut state).is_err());
        assert!(state.unsaved.is_none() && !state.notice);
        // A change that already works in the shell still waits, whatever the draft does.
        assert!(with_icon(50.0)
            .save_and_note(&path, &bak, &mut state)
            .is_err());
        assert!(with_icon(62.0).save_draft(&path, &bak, &mut state).is_err());
        assert_eq!(state.unsaved.as_ref().unwrap().dock.icon_size, 50.0);

        fs::remove_dir(&path).unwrap();
        with_icon(70.0).save_draft(&path, &bak, &mut state).unwrap();
        assert!(state.unsaved.is_none(), "the newer file is not overwritten");
    }

    #[test]
    fn a_failed_backup_copy_does_not_stop_the_save() {
        let (path, bak) = scratch_config("backup_fails");
        fs::write(&path, cfg_with_icon(50.0)).unwrap();
        fs::create_dir(&bak).unwrap();
        let mut cfg = AppConfig::default();
        cfg.dock.icon_size = 62.0;
        cfg.save_to(&path, &bak).unwrap();
        assert_eq!(
            AppConfig::load_from_path(&path).unwrap().dock.icon_size,
            62.0
        );
    }

    #[test]
    fn save_over_invalid_file_keeps_backup() {
        let (path, bak) = scratch_config("save_guard");
        fs::write(&path, "garbage =").unwrap();
        fs::write(&bak, cfg_with_icon(62.0)).unwrap();
        AppConfig::default().save_to(&path, &bak).expect("save");
        assert_eq!(fs::read_to_string(&bak).unwrap(), cfg_with_icon(62.0));
    }

    #[cfg(windows)]
    #[test]
    fn locked_config_is_not_overwritten_and_is_preserved_before_a_later_save() {
        use std::os::windows::fs::OpenOptionsExt;
        let (path, bak) = scratch_config("locked");
        fs::write(&path, cfg_with_icon(62.0)).unwrap();
        // share_mode(0): every other open fails with a sharing violation.
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let (cfg, first_run) = AppConfig::load_or_create_at(&path, &bak);
        assert!(!first_run);
        assert!(cfg.save_to(&path, &bak).is_err());
        drop(lock);
        assert_eq!(fs::read_to_string(&path).unwrap(), cfg_with_icon(62.0));

        cfg.save_to(&path, &bak).expect("save after unlock");
        let copy = path.with_extension("corrupt.toml");
        assert_eq!(fs::read_to_string(copy).unwrap(), cfg_with_icon(62.0));
    }
}

#[cfg(test)]
mod split_bar_tests {
    use super::*;

    #[test]
    fn auto_split_takes_the_outer_screens_and_never_the_same_twice() {
        assert_eq!(topbar_split_screens(&[0, 2560, -1920], None, None), (2, 1));
        assert_eq!(topbar_split_screens(&[0, 2560], Some(1), None), (1, 0));
        assert_eq!(topbar_split_screens(&[0, 2560], Some(9), Some(9)), (0, 1));
        assert_eq!(topbar_split_screens(&[0], None, None), (0, 0));
        assert_eq!(topbar_zone_mask(SplitCenter::All, 0, 0, 0), ZoneMask::FULL);
        assert!(topbar_zone_mask(SplitCenter::Seam, 2, 0, 1).is_empty());
    }
}

#[cfg(test)]
mod island_screen_tests {
    use super::IslandScreen;

    #[test]
    fn island_screen_picks_with_fallbacks() {
        assert_eq!(IslandScreen::All.pick(&[0, 1], 0), vec![0, 1]);
        assert_eq!(IslandScreen::Main.pick(&[0, 1], 1), vec![1]);
        assert_eq!(IslandScreen::Screen(1).pick(&[0, 1], 0), vec![1]);
        assert_eq!(IslandScreen::Screen(3).pick(&[0, 1], 0), vec![0]);
        assert_eq!(IslandScreen::Main.pick(&[1], 0), vec![1]);
        assert!(IslandScreen::All.pick(&[], 0).is_empty());
    }

    #[test]
    fn a_change_of_an_old_copy_keeps_what_others_changed() {
        let mut base = super::AppConfig::default();
        base.topbar
            .tray_pin_overrides
            .insert("left alone".into(), true);
        base.topbar.tray_pin_overrides.insert("gone".into(), true);

        // The bar still has the old copy.
        let mut from_bar = base.clone();
        from_bar.powertools.awake = !base.powertools.awake;
        from_bar.topbar.tray_pin_overrides.remove("gone");

        // Settings have been applied in the meantime.
        let mut live = base.clone();
        live.dock.icon_size = 61.3;
        live.powertools.grab_and_move = !base.powertools.grab_and_move;
        live.general.language = "uk".into();

        let mut expected = live.clone();
        expected.powertools.awake = from_bar.powertools.awake;
        expected.topbar.tray_pin_overrides.remove("gone");
        assert!(live.with_changes(&base, &from_bar) == expected);
        assert!(live.with_changes(&base, &base) == live);
    }
}
