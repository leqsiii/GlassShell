use glass_core::backup::{BackupCategory, LocalBackupEntry};
use glass_core::cache::BoundedLruCache;
use glass_core::footprint::InstallationManifest;
use glass_core::updater::{ReleaseInfo, UpdateCheckResult, UpdateHistoryEntry};
use glass_core::WinKeyTarget;
use glass_core::{
    AppConfig, BatteryDisplayMode, BeatRimIntensity, ChromaticEdgeMode, ClockDateStyle,
    CornerPreset, DockConfig, DockGlintStyle, DockMonitorMode, GlassIslandMode, GlassPreset,
    LogLevel, ModuleVisibility, NotificationBannerPosition, SpacesStore, SplitCenter, Spring,
    ThemeMode, TopBarConfig, TopBarModulesConfig, TopBarMonitorMode, UiDensity, UiLang,
    UpdateChannel, VisualizerPalette, WallpaperFit, WallpaperMode,
};
use glass_gfx::{FontWeight, GfxSurface, IconBitmap, MotionTokens, TextAlign};
use glass_win_shell::{
    BatteryDetails, CurrentWallpaperState, HardwareProfile, PowerMode, StagedUpdate,
    WallpaperCatalogItem, WallpaperColorAnalysis, WallpaperMonitorInfo, WallpaperSource,
    WindowsTaskbarSettings,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Dock,
    StartMenu,
    Previews,
    TopBar,
    Island,
    Displays,
    Spaces,
    Appearance,
    Wallpaper,
    Animations,
    Music,
    Performance,
    Battery,
    PowerTools,
    NotificationsPrivacy,
    BackupRestore,
    FootprintCleanup,
    UpdatesAbout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarGroup {
    Look,
    Shell,
    System,
    Maintenance,
}

impl SidebarGroup {
    pub const ALL: &'static [SidebarGroup] =
        &[Self::Look, Self::Shell, Self::System, Self::Maintenance];

    pub fn tabs(self) -> &'static [SettingsTab] {
        match self {
            Self::Look => &[
                SettingsTab::General,
                SettingsTab::Appearance,
                SettingsTab::Wallpaper,
                SettingsTab::Animations,
                SettingsTab::Music,
            ],
            Self::Shell => &[
                SettingsTab::Dock,
                SettingsTab::StartMenu,
                SettingsTab::Previews,
                SettingsTab::TopBar,
                SettingsTab::Island,
                SettingsTab::Spaces,
                SettingsTab::PowerTools,
            ],
            Self::System => &[
                SettingsTab::Displays,
                SettingsTab::NotificationsPrivacy,
                SettingsTab::Battery,
                SettingsTab::Performance,
            ],
            Self::Maintenance => &[
                SettingsTab::BackupRestore,
                SettingsTab::FootprintCleanup,
                SettingsTab::UpdatesAbout,
            ],
        }
    }
}

impl SettingsTab {
    pub const ALL: &'static [SettingsTab] = &[
        Self::General,
        Self::Appearance,
        Self::Wallpaper,
        Self::Animations,
        Self::Music,
        Self::Dock,
        Self::StartMenu,
        Self::Previews,
        Self::TopBar,
        Self::Island,
        Self::Spaces,
        Self::PowerTools,
        Self::Displays,
        Self::NotificationsPrivacy,
        Self::Battery,
        Self::Performance,
        Self::BackupRestore,
        Self::FootprintCleanup,
        Self::UpdatesAbout,
    ];

    pub fn label(self, lang: UiLang) -> &'static str {
        match self {
            Self::General => lang.t("tab.general"),
            Self::Dock => lang.t("tab.dock"),
            Self::StartMenu => lang.t("tab.start_menu"),
            Self::Previews => lang.t("tab.previews"),
            Self::TopBar => lang.t("tab.topbar"),
            Self::Island => lang.t("island.sec_title"),
            Self::Displays => lang.t("disp.title"),
            Self::Spaces => lang.t("tab.spaces"),
            Self::Appearance => lang.t("tab.appearance"),
            Self::Wallpaper => lang.t("tab.wallpaper"),
            Self::Animations => lang.t("tab.animations"),
            Self::Music => lang.t("app.sec_music"),
            Self::Performance => lang.t("tab.performance"),
            Self::Battery => lang.t("tab.battery"),
            Self::PowerTools => lang.t("tab.powertools"),
            Self::NotificationsPrivacy => lang.t("tab.notifications"),
            Self::BackupRestore => lang.t("tab.backup"),
            Self::FootprintCleanup => lang.t("tab.footprint"),
            Self::UpdatesAbout => lang.t("tab.updates"),
        }
    }

    pub fn description(self, lang: UiLang) -> &'static str {
        match self {
            Self::General => lang.t("tab.general_desc"),
            Self::Dock => lang.t("tab.dock_desc"),
            Self::StartMenu => lang.t("tab.start_menu_desc"),
            Self::Previews => lang.t("tab.previews_desc"),
            Self::TopBar => lang.t("tab.topbar_desc"),
            Self::Island => lang.t("island.sec_title"),
            Self::Displays => lang.t("disp.title"),
            Self::Spaces => lang.t("spaces.title"),
            Self::Appearance => lang.t("tab.appearance_desc"),
            Self::Wallpaper => lang.t("tab.wallpaper_desc"),
            Self::Animations => lang.t("tab.animations_desc"),
            Self::Music => lang.t("app.sec_music"),
            Self::Performance => lang.t("tab.performance_desc"),
            Self::Battery => lang.t("tab.battery_desc"),
            Self::PowerTools => lang.t("tab.powertools_desc"),
            Self::NotificationsPrivacy => lang.t("tab.notifications_desc"),
            Self::BackupRestore => lang.t("tab.backup_desc"),
            Self::FootprintCleanup => lang.t("tab.footprint_desc"),
            Self::UpdatesAbout => lang.t("tab.updates_desc"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum SettingsOutcome {
    Closed(AppConfig),
    EnterTopBarEditMode(AppConfig),
    OpenWidgetGallery(AppConfig),
    OpenSpacesEditor {
        config: AppConfig,
        template_id: Option<u64>,
    },
    CleanUninstall {
        delete_exe: bool,
    },
    InstallStagedUpdate(StagedUpdate),
}

/// Lossless 3-state Dock visibility mapped onto legacy `auto_hide` & `auto_hide_maximized`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockVisibility {
    AlwaysShow,
    HideOverMaximized,
    AutoHide,
}

impl DockVisibility {
    pub fn from_config(dock: &DockConfig) -> Self {
        if dock.auto_hide {
            Self::AutoHide
        } else if dock.auto_hide_maximized {
            Self::HideOverMaximized
        } else {
            Self::AlwaysShow
        }
    }

    pub fn apply_to_config(self, dock: &mut DockConfig) {
        match self {
            Self::AlwaysShow => {
                dock.auto_hide = false;
                dock.auto_hide_maximized = false;
            }
            Self::HideOverMaximized => {
                dock.auto_hide = false;
                dock.auto_hide_maximized = true;
            }
            Self::AutoHide => {
                dock.auto_hide = true;
                dock.auto_hide_maximized = true;
            }
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::AlwaysShow => 0,
            Self::HideOverMaximized => 1,
            Self::AutoHide => 2,
        }
    }

    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::HideOverMaximized,
            2 => Self::AutoHide,
            _ => Self::AlwaysShow,
        }
    }

    /// `Reserve bottom screen space` is only meaningful when the Dock stays permanently visible.
    pub fn reserve_work_area_enabled(self) -> bool {
        self == Self::AlwaysShow
    }
}

/// Lossless 3-state Top Bar style mapped onto legacy `adaptive_color` & `adaptive_disable_glass`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopBarStyle {
    Glass,
    AdaptiveGlass,
    SolidSeamless,
}

impl TopBarStyle {
    pub fn from_config(tb: &TopBarConfig) -> Self {
        if !tb.adaptive_color {
            Self::Glass
        } else if tb.adaptive_disable_glass {
            Self::SolidSeamless
        } else {
            Self::AdaptiveGlass
        }
    }

    pub fn apply_to_config(self, tb: &mut TopBarConfig) {
        match self {
            Self::Glass => {
                tb.adaptive_color = false;
                tb.adaptive_disable_glass = false;
            }
            Self::AdaptiveGlass => {
                tb.adaptive_color = true;
                tb.adaptive_disable_glass = false;
            }
            Self::SolidSeamless => {
                tb.adaptive_color = true;
                tb.adaptive_disable_glass = true;
            }
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Glass => 0,
            Self::AdaptiveGlass => 1,
            Self::SolidSeamless => 2,
        }
    }

    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::AdaptiveGlass,
            2 => Self::SolidSeamless,
            _ => Self::Glass,
        }
    }
}

/// Resets strictly the fields owned by `tab` back to their default values.
pub fn reset_section_to_defaults(
    cfg: &mut AppConfig,
    mods: &mut TopBarModulesConfig,
    tab: SettingsTab,
) {
    let def = glass_core::new_user_config();
    match tab {
        SettingsTab::General => {
            cfg.general.spotlight_enabled = def.general.spotlight_enabled;
            cfg.general.launchpad_enabled = def.general.launchpad_enabled;
            cfg.general.win_key_opens_menu = def.general.win_key_opens_menu;
            cfg.general.win_key_target = def.general.win_key_target;
            cfg.general.confirm_destructive_actions = def.general.confirm_destructive_actions;
            cfg.general.layout_switch_assist = def.general.layout_switch_assist;
            cfg.widgets.enabled = def.widgets.enabled;
            cfg.widgets.locked = def.widgets.locked;
            cfg.widgets.hide_in_fullscreen = def.widgets.hide_in_fullscreen;
        }
        SettingsTab::Dock => {
            let old = std::mem::replace(&mut cfg.dock, def.dock);
            cfg.dock.pinned_apps = old.pinned_apps;
            // Which screen it sits on belongs to Displays.
            cfg.dock.monitor_mode = old.monitor_mode;
            cfg.dock.monitor_index = old.monitor_index;
            // The glow to the beat is on the Music page.
            cfg.dock.visualizer_beat_border = old.visualizer_beat_border;
        }
        SettingsTab::StartMenu => {
            cfg.start_menu.show_recent = def.start_menu.show_recent;
            cfg.start_menu.size_locked = def.start_menu.size_locked;
            cfg.start_menu.always_show_dock = def.start_menu.always_show_dock;
        }
        SettingsTab::Previews => {
            cfg.dock.show_window_previews = def.dock.show_window_previews;
            cfg.dock.preview_card_size = def.dock.preview_card_size;
            cfg.dock.preview_compact_mode = def.dock.preview_compact_mode;
            cfg.dock.preview_max_visible = def.dock.preview_max_visible;
            cfg.dock.preview_show_delay_ms = def.dock.preview_show_delay_ms;
            cfg.dock.preview_hide_delay_ms = def.dock.preview_hide_delay_ms;
            cfg.dock.preview_media_controls = def.dock.preview_media_controls;
        }
        SettingsTab::TopBar => {
            let old = std::mem::replace(&mut cfg.topbar, def.topbar);
            // These have pages of their own.
            cfg.topbar.glass_island_enabled = old.glass_island_enabled;
            cfg.topbar.glass_island = old.glass_island;
            cfg.topbar.monitor_mode = old.monitor_mode;
            cfg.topbar.monitor_index = old.monitor_index;
            cfg.topbar.split_left = old.split_left;
            cfg.topbar.split_right = old.split_right;
            cfg.topbar.split_center = old.split_center;
            // Only the battery icon is on this page, not the battery rules.
            cfg.battery.show_percentage = def.battery.show_percentage;
            cfg.battery.display_mode = def.battery.display_mode;
            cfg.battery.colorize_icon = def.battery.colorize_icon;
            cfg.media.show_in_topbar = def.media.show_in_topbar;
            *mods = glass_core::new_user_modules();
        }
        SettingsTab::Island => {
            let screen = cfg.topbar.glass_island.screen;
            cfg.topbar.glass_island_enabled = def.topbar.glass_island_enabled;
            cfg.topbar.glass_island = def.topbar.glass_island;
            cfg.topbar.glass_island.screen = screen;
        }
        SettingsTab::Displays => {
            cfg.dock.monitor_mode = def.dock.monitor_mode;
            cfg.dock.monitor_index = def.dock.monitor_index;
            cfg.topbar.monitor_mode = def.topbar.monitor_mode;
            cfg.topbar.monitor_index = def.topbar.monitor_index;
            cfg.topbar.split_left = def.topbar.split_left;
            cfg.topbar.split_right = def.topbar.split_right;
            cfg.topbar.split_center = def.topbar.split_center;
            cfg.topbar.glass_island.screen = def.topbar.glass_island.screen;
        }
        SettingsTab::Spaces => {}
        SettingsTab::Appearance => {
            cfg.theme = def.theme;
            cfg.wallpaper.auto_accent_from_wallpaper = def.wallpaper.auto_accent_from_wallpaper;
        }
        SettingsTab::Music => {
            cfg.media.visualizer_beat_border = def.media.visualizer_beat_border;
            cfg.media.beat_border_in_island = def.media.beat_border_in_island;
            cfg.media.beat_border_in_widget = def.media.beat_border_in_widget;
            cfg.media.beat_rim_intensity = def.media.beat_rim_intensity;
            cfg.media.visualizer_palette = def.media.visualizer_palette;
            cfg.media.visualizer_duo = def.media.visualizer_duo;
            cfg.media.visualizer_in_player = def.media.visualizer_in_player;
            cfg.media.visualizer_in_topbar = def.media.visualizer_in_topbar;
            cfg.media.visualizer_in_island = def.media.visualizer_in_island;
            cfg.media.visualizer_in_widget = def.media.visualizer_in_widget;
            cfg.media.visualizer_in_banner = def.media.visualizer_in_banner;
            cfg.media.lyrics_enabled = def.media.lyrics_enabled;
            cfg.media.lyrics_words = def.media.lyrics_words;
            cfg.media.lyrics_offset_ms = def.media.lyrics_offset_ms;
            cfg.dock.visualizer_beat_border = def.dock.visualizer_beat_border;
            cfg.notifications.pause_on_ear_removal = def.notifications.pause_on_ear_removal;
        }
        SettingsTab::Wallpaper => {
            let prev_wp = cfg.wallpaper.previous_windows_wallpaper.clone();
            let prev_col = cfg.wallpaper.previous_windows_solid_color;
            // The accent is on the Appearance page.
            let auto_accent = cfg.wallpaper.auto_accent_from_wallpaper;
            cfg.wallpaper = def.wallpaper;
            cfg.wallpaper.auto_accent_from_wallpaper = auto_accent;
            cfg.wallpaper.previous_windows_wallpaper = prev_wp;
            cfg.wallpaper.previous_windows_solid_color = prev_col;
        }
        SettingsTab::Animations => {
            cfg.animations = def.animations;
            cfg.general.haptics_enabled = def.general.haptics_enabled;
        }
        SettingsTab::Performance => {
            cfg.performance = def.performance;
        }
        SettingsTab::Battery => {
            cfg.battery.low_battery_alert_pct = def.battery.low_battery_alert_pct;
        }
        SettingsTab::PowerTools => {
            cfg.powertools = def.powertools;
        }
        SettingsTab::NotificationsPrivacy => {
            let ear_pause = cfg.notifications.pause_on_ear_removal;
            cfg.notifications = def.notifications;
            // It is on the Music page.
            cfg.notifications.pause_on_ear_removal = ear_pause;
        }
        SettingsTab::BackupRestore => {
            cfg.backup = def.backup;
        }
        SettingsTab::FootprintCleanup => {
            cfg.privacy = def.privacy;
        }
        SettingsTab::UpdatesAbout => {
            cfg.updates.channel = def.updates.channel;
            cfg.updates.auto_check = def.updates.auto_check;
        }
    }
}

/// Resolution key of the screen the Top Bar is on, for the per-resolution usable width map.
pub fn current_usable_width_key(cfg: &AppConfig) -> String {
    let rect = glass_win_shell::main_topbar_monitor(&cfg.topbar).rect;
    glass_core::topbar_usable_width_key(rect.right - rect.left, rect.bottom - rect.top)
}

fn usable_width_for_key(cfg: &AppConfig, key: &str) -> f32 {
    cfg.topbar
        .usable_widths
        .get(key)
        .map(|entry| entry.width)
        .unwrap_or(glass_core::TOPBAR_USABLE_WIDTH_DEFAULT)
}

/// Toggles the usable width for one resolution key, creating it enabled with the default width.
pub fn toggle_topbar_usable_width_for_key(cfg: &mut AppConfig, key: &str) -> bool {
    use std::collections::btree_map::Entry;
    let max = SliderKind::TopBarUsableWidth.effective_range(cfg).1;
    match cfg.topbar.usable_widths.entry(key.to_string()) {
        Entry::Vacant(slot) => {
            let width = glass_core::TOPBAR_USABLE_WIDTH_DEFAULT
                .clamp(glass_core::TOPBAR_USABLE_WIDTH_MIN, max);
            slot.insert(glass_core::TopBarUsableWidth {
                enabled: true,
                width,
            });
            true
        }
        Entry::Occupied(mut entry) => {
            let entry = entry.get_mut();
            entry.enabled = !entry.enabled;
            entry.enabled
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderKind {
    DockIconSize,
    DockMaxIconSize,
    DockMagnifyRange,
    DockIconSpacing,
    DockSlideSpeed,
    DockAutoHideDelay,
    DockRevealDelay,
    DockRevealWidth,
    LyricsOffset,
    PreviewCardSize,
    PreviewMaxVisible,
    PreviewShowDelay,
    PreviewHideDelay,
    TopBarHeight,
    TopBarUsableWidth,
    IslandStandaloneOffsetY,
    IslandStandaloneScale,
    GlassOpacity,
    GlassTintStrength,
    RadiusScale,
    DockCornerRadius,
    TextScale,
    AnimIntensity,
    CursorBlurLength,
    CursorBlurStrength,
    CursorBlurMinSpeed,
    CacheLimitMb,
    BackupRetention,
    BatteryScreenTimeout,
    BatterySleepTimeout,
    BatterySaverThreshold,
    LowBatteryAlertPct,
    WallpaperDim,
    WallpaperBlur,
}

impl SliderKind {
    pub fn range(self, cfg: &AppConfig) -> (f32, f32) {
        match self {
            Self::DockIconSize => (36.0, 76.0),
            Self::DockMaxIconSize => (44.0, 128.0),
            Self::DockMagnifyRange => (90.0, 280.0),
            Self::DockIconSpacing => (2.0, 20.0),
            Self::DockSlideSpeed => (0.4, 2.5),
            Self::DockAutoHideDelay => (50.0, 1000.0),
            Self::DockRevealDelay => (cfg.dock.reveal_delay_min_ms() as f32, 400.0),
            Self::DockRevealWidth => (glass_core::REVEAL_WIDTH_MIN_PERCENT as f32, 100.0),
            Self::LyricsOffset => {
                let max = glass_core::LYRICS_OFFSET_MAX_MS as f32;
                (-max, max)
            }
            Self::PreviewCardSize => (140.0, 320.0),
            Self::PreviewMaxVisible => (2.0, 8.0),
            Self::PreviewShowDelay => (0.0, 1500.0),
            Self::PreviewHideDelay => (60.0, 800.0),
            Self::TopBarHeight => (22.0, 44.0),
            Self::TopBarUsableWidth => (
                glass_core::TOPBAR_USABLE_WIDTH_MIN,
                glass_core::TOPBAR_USABLE_WIDTH_MAX,
            ),
            Self::IslandStandaloneOffsetY => (0.0, 64.0),
            Self::IslandStandaloneScale => (0.80, 1.35),
            Self::GlassOpacity => (0.15, 0.95),
            Self::GlassTintStrength => (0.0, 0.15),
            Self::RadiusScale => (0.40, 1.50),
            Self::DockCornerRadius => (8.0, 32.0),
            Self::TextScale => (0.85, 1.25),
            Self::AnimIntensity => (0.25, 1.5),
            Self::CursorBlurLength => (10.0, 100.0),
            Self::CursorBlurStrength => (10.0, 90.0),
            Self::CursorBlurMinSpeed => (0.0, 60.0),
            Self::CacheLimitMb => (16.0, 256.0),
            Self::BackupRetention => (3.0, 30.0),
            Self::BatteryScreenTimeout => (0.0, 60.0),
            Self::BatterySleepTimeout => (0.0, 120.0),
            Self::BatterySaverThreshold => (0.0, 50.0),
            Self::LowBatteryAlertPct => (0.0, 40.0),
            Self::WallpaperDim => (0.0, 40.0),
            Self::WallpaperBlur => (0.0, 100.0),
        }
    }

    /// Range clamped to the width of the Top Bar's screen for the usable-width setting.
    pub fn effective_range(self, cfg: &AppConfig) -> (f32, f32) {
        let (min, max) = self.range(cfg);
        if matches!(self, Self::TopBarUsableWidth) {
            let mon = glass_win_shell::main_topbar_monitor(&cfg.topbar);
            let screen_w = (mon.rect.right - mon.rect.left) as f32 * 96.0 / mon.dpi.max(96) as f32;
            return (min, screen_w.clamp(min, max));
        }
        (min, max)
    }

    pub fn read(self, cfg: &AppConfig, bat: &BatteryDetails) -> f32 {
        match self {
            Self::DockIconSize => cfg.dock.icon_size,
            Self::DockMaxIconSize => cfg.dock.max_icon_size,
            Self::DockMagnifyRange => cfg.dock.magnification_range,
            Self::DockIconSpacing => cfg.dock.icon_spacing,
            Self::DockSlideSpeed => cfg.dock.slide_speed,
            Self::DockAutoHideDelay => cfg.dock.auto_hide_delay_ms as f32,
            Self::DockRevealDelay => cfg.dock.effective_reveal_delay_ms() as f32,
            Self::DockRevealWidth => cfg.dock.reveal_width_percent as f32,
            Self::LyricsOffset => cfg.media.lyrics_offset_ms as f32,
            Self::PreviewCardSize => cfg.dock.preview_card_size,
            Self::PreviewMaxVisible => cfg.dock.preview_max_visible as f32,
            Self::PreviewShowDelay => cfg.dock.preview_show_delay_ms as f32,
            Self::PreviewHideDelay => cfg.dock.preview_hide_delay_ms as f32,
            Self::TopBarHeight => cfg.topbar.height,
            Self::TopBarUsableWidth => {
                let key = current_usable_width_key(cfg);
                usable_width_for_key(cfg, &key)
            }
            Self::IslandStandaloneOffsetY => cfg.topbar.glass_island.standalone_offset_y,
            Self::IslandStandaloneScale => cfg.topbar.glass_island.standalone_scale,
            Self::GlassOpacity => cfg.theme.glass_opacity,
            Self::GlassTintStrength => cfg.theme.effective_glass_tint_strength(),
            Self::RadiusScale => cfg.theme.effective_radius_scale(),
            Self::DockCornerRadius => cfg.dock.corner_radius,
            Self::TextScale => cfg.theme.text_scale,
            Self::AnimIntensity => cfg.animations.intensity,
            Self::CursorBlurLength => cfg.animations.cursor_blur_length_ms as f32,
            Self::CursorBlurStrength => cfg.animations.cursor_blur_strength_pct as f32,
            Self::CursorBlurMinSpeed => cfg.animations.cursor_blur_min_speed as f32,
            Self::CacheLimitMb => cfg.performance.cache_limit_mb as f32,
            Self::BackupRetention => cfg.backup.max_backups as f32,
            Self::BatteryScreenTimeout => bat.screen_timeout_dc_min as f32,
            Self::BatterySleepTimeout => bat.sleep_timeout_dc_min as f32,
            Self::BatterySaverThreshold => bat.battery_saver_threshold as f32,
            Self::LowBatteryAlertPct => cfg.battery.low_battery_alert_pct as f32,
            Self::WallpaperDim => cfg.wallpaper.dim_pct as f32,
            Self::WallpaperBlur => cfg.wallpaper.blur_pct as f32,
        }
    }

    pub fn write(self, cfg: &mut AppConfig, bat: &mut BatteryDetails, raw: f32) {
        let (min, max) = self.range(cfg);
        let v = raw.clamp(min, max);
        match self {
            Self::DockIconSize => {
                cfg.dock.icon_size = v.round();
                if cfg.dock.max_icon_size < cfg.dock.icon_size {
                    cfg.dock.max_icon_size = cfg.dock.icon_size;
                }
            }
            Self::DockMaxIconSize => {
                cfg.dock.max_icon_size = v.round().max(cfg.dock.icon_size);
            }
            Self::DockMagnifyRange => cfg.dock.magnification_range = (v / 5.0).round() * 5.0,
            Self::DockIconSpacing => cfg.dock.icon_spacing = v.round(),
            Self::DockSlideSpeed => cfg.dock.slide_speed = (v * 10.0).round() / 10.0,
            Self::DockAutoHideDelay => {
                cfg.dock.auto_hide_delay_ms = ((v / 10.0).round() * 10.0) as u32
            }
            Self::DockRevealDelay => cfg.dock.reveal_delay_ms = ((v / 10.0).round() * 10.0) as u32,
            Self::LyricsOffset => cfg.media.lyrics_offset_ms = ((v / 50.0).round() * 50.0) as i32,
            Self::DockRevealWidth => {
                cfg.dock.reveal_width_percent = ((v / 5.0).round() * 5.0) as u32
            }
            Self::PreviewCardSize => cfg.dock.preview_card_size = (v / 5.0).round() * 5.0,
            Self::PreviewMaxVisible => cfg.dock.preview_max_visible = v.round() as usize,
            Self::PreviewShowDelay => {
                cfg.dock.preview_show_delay_ms = ((v / 25.0).round() * 25.0) as u32
            }
            Self::PreviewHideDelay => {
                cfg.dock.preview_hide_delay_ms = ((v / 10.0).round() * 10.0) as u32
            }
            Self::TopBarHeight => cfg.topbar.height = v.round(),
            Self::TopBarUsableWidth => {
                let key = current_usable_width_key(cfg);
                let entry = cfg.topbar.usable_widths.entry(key).or_insert_with(|| {
                    glass_core::TopBarUsableWidth {
                        enabled: true,
                        width: glass_core::TOPBAR_USABLE_WIDTH_DEFAULT,
                    }
                });
                entry.width = v.round().clamp(
                    glass_core::TOPBAR_USABLE_WIDTH_MIN,
                    glass_core::TOPBAR_USABLE_WIDTH_MAX,
                );
            }
            Self::IslandStandaloneOffsetY => {
                cfg.topbar.glass_island.standalone_offset_y = v.round()
            }
            Self::IslandStandaloneScale => {
                cfg.topbar.glass_island.standalone_scale = (v * 20.0).round() / 20.0
            }
            Self::GlassOpacity => {
                cfg.theme.glass_opacity = (v * 20.0).round() / 20.0;
                cfg.theme.glass_preset = GlassPreset::Custom;
            }
            Self::GlassTintStrength => {
                cfg.theme.glass_tint_strength = ((v * 100.0).round() / 100.0).clamp(0.0, 0.15);
            }
            Self::RadiusScale => {
                let s = (v * 20.0).round() / 20.0;
                cfg.theme.radius_scale = s;
                if let Some(p) = CornerPreset::from_scale(s) {
                    cfg.theme.corner_preset = p;
                }
            }
            Self::DockCornerRadius => cfg.dock.corner_radius = v.round(),
            Self::TextScale => cfg.theme.text_scale = (v * 20.0).round() / 20.0,
            Self::AnimIntensity => cfg.animations.intensity = (v * 20.0).round() / 20.0,
            Self::CursorBlurLength => {
                cfg.animations.cursor_blur_length_ms = ((v / 5.0).round() * 5.0) as u32
            }
            Self::CursorBlurStrength => {
                cfg.animations.cursor_blur_strength_pct = ((v / 5.0).round() * 5.0) as u32
            }
            Self::CursorBlurMinSpeed => {
                cfg.animations.cursor_blur_min_speed = ((v / 5.0).round() * 5.0) as u32
            }
            Self::CacheLimitMb => {
                cfg.performance.cache_limit_mb = ((v / 16.0).round() * 16.0) as u32
            }
            Self::BackupRetention => cfg.backup.max_backups = v.round() as usize,
            Self::BatteryScreenTimeout => bat.screen_timeout_dc_min = v.round() as u32,
            Self::BatterySleepTimeout => bat.sleep_timeout_dc_min = (v / 5.0).round() as u32 * 5,
            Self::BatterySaverThreshold => {
                bat.battery_saver_threshold = ((v / 5.0).round() * 5.0) as u8
            }
            Self::LowBatteryAlertPct => {
                cfg.battery.low_battery_alert_pct = ((v / 5.0).round() * 5.0) as u8
            }
            Self::WallpaperDim => cfg.wallpaper.dim_pct = v.round().clamp(0.0, 40.0) as u8,
            Self::WallpaperBlur => cfg.wallpaper.blur_pct = v.round().clamp(0.0, 100.0) as u8,
        }
    }

    pub fn format_value(self, cfg: &AppConfig, bat: &BatteryDetails, lang: UiLang) -> String {
        let never = lang.t("common.never");
        let off = lang.t("sound.spatial_off");
        let min_lbl = lang.t("common.min_short");
        match self {
            Self::DockIconSize => format!("{:.0} px", cfg.dock.icon_size),
            Self::DockMaxIconSize => format!("{:.0} px", cfg.dock.max_icon_size),
            Self::DockMagnifyRange => format!("{:.0} px", cfg.dock.magnification_range),
            Self::DockIconSpacing => format!("{:.0} px", cfg.dock.icon_spacing),
            Self::DockSlideSpeed => format!("{:.1}x", cfg.dock.slide_speed),
            Self::DockAutoHideDelay => format!("{} ms", cfg.dock.auto_hide_delay_ms),
            Self::DockRevealDelay => format!("{} ms", cfg.dock.effective_reveal_delay_ms()),
            Self::LyricsOffset => format!("{:+} ms", cfg.media.lyrics_offset_ms),
            Self::DockRevealWidth => format!("{}%", cfg.dock.reveal_width_percent),
            Self::PreviewCardSize => format!("{:.0} px", cfg.dock.preview_card_size),
            Self::PreviewMaxVisible => format!("{}", cfg.dock.preview_max_visible),
            Self::PreviewShowDelay => format!("{} ms", cfg.dock.preview_show_delay_ms),
            Self::PreviewHideDelay => format!("{} ms", cfg.dock.preview_hide_delay_ms),
            Self::TopBarHeight => format!("{:.0} px", cfg.topbar.height),
            Self::TopBarUsableWidth => {
                let key = current_usable_width_key(cfg);
                format!("{:.0} px", usable_width_for_key(cfg, &key))
            }
            Self::IslandStandaloneOffsetY => {
                format!("{:.0} px", cfg.topbar.glass_island.standalone_offset_y)
            }
            Self::IslandStandaloneScale => {
                format!("{:.0}%", cfg.topbar.glass_island.standalone_scale * 100.0)
            }
            Self::GlassOpacity => format!("{:.0}%", cfg.theme.glass_opacity * 100.0),
            Self::GlassTintStrength => {
                format!("{:.0}%", cfg.theme.effective_glass_tint_strength() * 100.0)
            }
            Self::RadiusScale => format!("{:.0}%", cfg.theme.effective_radius_scale() * 100.0),
            Self::DockCornerRadius => format!("{:.0} px", cfg.dock.corner_radius),
            Self::TextScale => format!("{:.0}%", cfg.theme.text_scale * 100.0),
            Self::AnimIntensity => format!("{:.2}x", cfg.animations.intensity),
            Self::CursorBlurLength => format!("{} ms", cfg.animations.cursor_blur_length_ms),
            Self::CursorBlurStrength => format!("{}%", cfg.animations.cursor_blur_strength_pct),
            Self::CursorBlurMinSpeed => format!("{} cm/s", cfg.animations.cursor_blur_min_speed),
            Self::CacheLimitMb => format!("{} MB", cfg.performance.cache_limit_mb),
            Self::BackupRetention => format!("{}", cfg.backup.max_backups),
            Self::BatteryScreenTimeout => {
                if bat.screen_timeout_dc_min == 0 {
                    never.into()
                } else {
                    format!("{} {min_lbl}", bat.screen_timeout_dc_min)
                }
            }
            Self::BatterySleepTimeout => {
                if bat.sleep_timeout_dc_min == 0 {
                    never.into()
                } else {
                    format!("{} {min_lbl}", bat.sleep_timeout_dc_min)
                }
            }
            Self::BatterySaverThreshold => {
                if bat.battery_saver_threshold == 0 {
                    off.into()
                } else {
                    format!("{}%", bat.battery_saver_threshold)
                }
            }
            Self::LowBatteryAlertPct => {
                if cfg.battery.low_battery_alert_pct == 0 {
                    off.into()
                } else {
                    format!("{}%", cfg.battery.low_battery_alert_pct)
                }
            }
            Self::WallpaperDim => {
                if cfg.wallpaper.dim_pct == 0 {
                    off.into()
                } else {
                    format!("{}%", cfg.wallpaper.dim_pct)
                }
            }
            Self::WallpaperBlur => {
                if cfg.wallpaper.blur_pct == 0 {
                    off.into()
                } else {
                    format!("{}%", cfg.wallpaper.blur_pct)
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum ControlAction {
    /// A choice that is already in force.
    Nothing,
    ToggleFootprintList,
    SelectTab(SettingsTab),
    JumpToSetting(SettingsTab, &'static str),
    FocusSearch,
    Close,
    Minimize,
    ToggleMaximize,
    ResetSection(SettingsTab),
    ClearSearch,
    ApplyChanges,
    DiscardChanges,
    ToggleReviewChanges,
    CloseReviewChanges,
    ApplyAndClose,
    DiscardAndClose,
    CancelClose,
    // General
    SetLanguage(String),
    ToggleLangDropdown,
    ToggleAutostart,
    SetSplitLeft(Option<usize>),
    SetSplitRight(Option<usize>),
    SetSplitCenter(SplitCenter),
    ToggleSystemTransparency,
    ToggleSystemAnimations,
    /// A Windows settings page or tool where a requirement is switched on.
    OpenSystemPage(&'static str),
    ToggleDesktopContextMenu,
    // Monitor targets
    SetDockMonitor(DockMonitorMode, usize),
    SetTopBarMonitor(TopBarMonitorMode, usize),
    SetStartMenuMonitor(DockMonitorMode, usize),
    ToggleSpotlight,
    ToggleLaunchpad,
    /// `None` leaves the key to Windows.
    SetWinKeyTarget(Option<WinKeyTarget>),
    ToggleConfirmDestructive,
    ToggleLayoutSwitchAssist,
    ToggleWidgetsEnabled,
    OpenWidgetGallery,
    OpenDataDir,
    RunFirstRunSetup,
    ResetDefaults,
    // Dock
    ToggleDockEnabled,
    ToggleHideTaskbar,
    ToggleWinTaskbarAutoHide,
    SetWinTaskbarAlignment(bool),
    SetWinTaskbarSearchMode(u32),
    ToggleWinTaskbarTaskView,
    ToggleWinTaskbarWidgets,
    ToggleWinTaskbarSmallIcons,
    ToggleWinTaskbarBadges,
    OpenWindowsTaskbarSettings,
    SetDockVisibility(DockVisibility),
    SetDockGlint(DockGlintStyle),
    SetClockDateStyle(ClockDateStyle),
    ToggleAlwaysOnDesktop,
    ToggleAutoHideFs,
    ToggleDockReserveWorkArea,
    ToggleStartMenuSizeLock,
    ToggleStartMenuRecent,
    ToggleStartMenuDock,
    ToggleStartBtn,
    ToggleLaunchpadBtn,
    ToggleCalendarAndMin,
    // Previews
    TogglePreviews,
    TogglePreviewCompact,
    TogglePreviewMedia,
    // TopBar
    ToggleTopBar,
    ToggleTopBarUsableWidth,
    FocusTopBarUsableWidth,
    ToggleReserveWorkArea,
    SetTopBarStyle(TopBarStyle),
    ToggleDesktopStrip,
    ToggleCursorLight,
    ToggleAdaptivePreserveBrightDark,
    ReplayAnimationPreview,
    ToggleMediaToast,
    TogglePlayerVisualizer,
    ToggleTopbarVisualizer,
    ToggleIslandVisualizer,
    ToggleWidgetVisualizer,
    ToggleBannerVisualizer,
    ToggleVisualizerBeatBorder,
    ToggleIslandBeatGlow,
    ToggleWidgetBeatGlow,
    SetBeatRimIntensity(BeatRimIntensity),
    ToggleDockBeatBorder,
    ToggleGlobalMenu,
    ToggleGlassIsland,
    SetGlassIslandMode(GlassIslandMode),
    SetIslandScreen(glass_core::IslandScreen),
    ToggleIslandClickOnlyExpand,
    ToggleIslandShowMedia,
    ToggleIslandShowNotifications,
    ToggleIslandShowLayoutFlash,
    ToggleIslandShowTimers,
    ToggleIslandShowCameraMic,
    ToggleIslandShowTransfers,
    ToggleIslandShowDevices,
    ToggleIslandShowShelf,
    ToggleLyrics,
    ToggleLyricsWords,
    ToggleClockCentered,
    ToggleClock24h,
    ToggleClockSeconds,
    ToggleClockShowDate,
    ToggleWeatherWidget,
    ToggleWeatherFahrenheit,
    ToggleDockSearchButton,
    ToggleShowBattery,
    SetTopBarModuleMode(usize, ModuleVisibility),
    CycleTopBarModuleZone(usize),
    SelectTopBarModule(usize),
    ResetTopBarModulesDefault,
    EnterTopBarEditMode,
    // Appearance
    SetThemeMode(ThemeMode),
    AdjustScheduleDayHour(i8),
    AdjustScheduleNightHour(i8),
    SetAccentColor([f32; 4]),
    OpenColorEditor,
    SetGlassPreset(GlassPreset),
    SetChromaticEdge(ChromaticEdgeMode),
    SetVisualizerPalette(VisualizerPalette),
    ToggleAdvancedGeometry,
    SetUiDensity(UiDensity),
    SetCornerPreset(CornerPreset),
    ToggleDockSyncRadius,
    ToggleBlur,
    // Wallpaper Studio
    SetWallpaperMode(WallpaperMode),
    SetWallpaperFit(WallpaperFit),
    SetWallpaperMonitor(usize),
    SetWallpaperFilter(WallpaperFilter),
    SelectWallpaperThumb(PathBuf),
    ExtractWallpaperAccent,
    RestorePreviousWallpaper,
    OpenWallpaperSolidColorEditor,
    ImportWallpaperImages,
    ChooseSlideshowFolder,
    AddSlideshowFolder,
    SetSlideshowInterval(u32),
    ToggleSlideshowShuffle,
    ToggleSlideshowPauseBattery,
    SlideshowPrevWallpaper,
    SlideshowNextWallpaper,
    ToggleWallpaperAutoAccent,
    ClearDayWallpaper,
    ClearNightWallpaper,
    ClearWallpaperFxCache,
    // Animations
    ToggleAnimations,
    ToggleReducedMotion,
    ToggleRespectOsMotion,
    ToggleCursorBlur,
    ToggleCursorBlurFullscreen,
    ToggleHaptics,
    // Performance
    ToggleHardwareAccel,
    // Battery
    SetBatDisplayMode(BatteryDisplayMode),
    ToggleBatColorize,
    SetPowerMode(PowerMode),
    GenerateBatteryReport,
    OpenWinPowerSettings,
    // PowerTools
    TogglePtAlwaysOnTop,
    TogglePtAwake,
    TogglePtColorPicker,
    TogglePtWindowHopper,
    TogglePtPlainPaste,
    TogglePtScreenRuler,
    TogglePtFancyZones,
    TogglePtPowerDisplay,
    TogglePtGrabMove,
    TogglePtClipboardHistory,
    TogglePtQuickLook,
    TogglePtCenterWindow,
    TogglePtAltTab,
    TogglePauseClipboard5m,
    OpenThemeScheduleLink,
    ClearClipboardHistory,
    // Notifications & Privacy
    ToggleDevDiagnostics,
    ToggleNotifications,
    ToggleUpdateNotifs,
    ToggleBatteryAlerts,
    ToggleEarPause,
    ToggleSounds,
    ToggleWinNotifBridge,
    ToggleWinNotifBanners,
    /// Opens the choices of a row as a list under `anchor` and runs the picked one.
    OpenChoices {
        anchor: D2D_RECT_F,
        items: Vec<(String, bool, ControlAction)>,
    },
    SetNotifBannerPosition(NotificationBannerPosition),
    ToggleLayoutFlash,
    ToggleLayoutAlwaysOnTop,
    OpenWinNotifSettings,
    SendTestNotification,
    // Spaces Grid
    ToggleSpacesInfo,
    OpenWhatsNewPopup,
    OpenSpacesEditor(Option<u64>),
    ToggleSpacesDragSnap,
    SelectActiveSnapTemplate(u64),
    CreateSpaceFromTemplate(u64),
    ApplySpaceTemplate(u64, u64),
    DeleteSpaceTemplate(u64),
    ResetSpaceTemplates,
    CaptureSpace,
    RestoreSpace(u64),
    DeleteSpace(u64),
    SetLogLevel(LogLevel),
    ToggleDiagnosticMode,
    ExportDiagnostics,
    // Backup & Restore
    CreateQuickBackup,
    ToggleAutoBackupBeforeUpdate,
    ExportBackupZip,
    ImportBackupFile,
    OpenBackupsDir,
    RestoreLocalBackup(PathBuf),
    DeleteLocalBackup(PathBuf),
    // Footprint & Cleanup
    OpenFootprintPath(PathBuf),
    ExportManifest,
    RemoveAutostartIntegration,
    MigrateLegacyAppData,
    ClearCache,
    ClearLogs,
    ClearUpdates,
    CleanUninstall,
    // Updates & About
    SetUpdateChannel(UpdateChannel),
    ToggleAutoCheckUpdates,
    CheckForUpdates,
    DownloadAndStageUpdate,
    SkipLatestVersion,
    OpenGitHubReleases,
    OpenStoreUpdates,
    OpenChangelog,
    ReportBug,
    RequestFeature,
    OpenDiscussions,
    OpenDonate,
}

#[derive(Debug, Clone)]
pub struct HitControl {
    pub rect: D2D_RECT_F,
    pub action: ControlAction,
    pub focusable: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct SliderTrack {
    pub hit_rect: D2D_RECT_F,
    pub track_left: f32,
    pub track_right: f32,
    pub kind: SliderKind,
}

#[derive(Debug, Clone, Copy)]
pub enum FocusTarget {
    Control(usize),
    Slider(usize),
}

#[derive(Debug, Clone)]
pub enum UpdateUiStatus {
    Idle,
    Checking,
    Result(UpdateCheckResult),
    Downloading { downloaded: u64, total: u64 },
    ReadyToInstall(StagedUpdate),
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HoverTarget {
    #[default]
    None,
    Control(usize),
    Slider(usize),
    Scrollbar,
    ModuleRow(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WallpaperFilter {
    #[default]
    All,
    BundledPack,
    Custom,
    DayNight,
}

pub const MAX_WALLPAPER_THUMB_BITMAPS: usize = 32;

/// Bounded LRU cache holding decoded `280x158` wallpaper thumbnail bitmaps strictly while the
/// `Wallpaper` tab is open. Evicts completely when leaving the tab or closing Settings.
pub struct WallpaperThumbCache<T> {
    inner: BoundedLruCache<String, T>,
}

impl<T> WallpaperThumbCache<T> {
    pub fn new(capacity: usize) -> Self {
        Self {
            // Cap both entry count (32) and total decoded bytes (~8 MiB max for 32 x 280x158x4).
            inner: BoundedLruCache::new(capacity.max(1), 8 * 1024 * 1024, None),
        }
    }

    pub fn insert(&mut self, key: String, val: T) {
        self.inner.insert(key, val, 176_960);
    }

    pub fn get(&mut self, key: &str) -> Option<&T> {
        self.inner.get(&key.to_string())
    }

    pub fn peek(&self, key: &str) -> Option<&T> {
        self.inner.peek(&key.to_string())
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.inner.peek(&key.to_string()).is_some()
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub fn evict_all(&mut self) {
        self.inner.clear();
    }
}

pub struct WallpaperUiState {
    pub catalog: Vec<WallpaperCatalogItem>,
    pub monitors: Vec<WallpaperMonitorInfo>,
    pub current_os: CurrentWallpaperState,
    /// `0` = All Monitors, `1..` = index `i - 1` into `monitors`.
    pub selected_monitor_idx: usize,
    pub selected_path: String,
    pub filter: WallpaperFilter,
    pub thumbs: WallpaperThumbCache<IconBitmap>,
    pub thumb_analysis: HashMap<String, WallpaperColorAnalysis>,
    pub hero_bitmap: Option<(String, u8, u8, IconBitmap)>,
    pub pending_thumbs: HashSet<String>,
    pub tab_gen: u64,
    pub thumb_hit_rects: RefCell<Vec<(D2D_RECT_F, PathBuf, WallpaperSource)>>,
    pub last_click_thumb: Option<(PathBuf, Instant)>,
    pub fx_cache_bytes: u64,
    pub busy: bool,
    pub shuffle_seed: u64,
}

impl Default for WallpaperUiState {
    fn default() -> Self {
        Self {
            catalog: Vec::new(),
            monitors: Vec::new(),
            current_os: CurrentWallpaperState::default(),
            selected_monitor_idx: 0,
            selected_path: String::new(),
            filter: WallpaperFilter::All,
            thumbs: WallpaperThumbCache::new(MAX_WALLPAPER_THUMB_BITMAPS),
            thumb_analysis: HashMap::new(),
            hero_bitmap: None,
            pending_thumbs: HashSet::new(),
            tab_gen: 1,
            thumb_hit_rects: RefCell::new(Vec::new()),
            last_click_thumb: None,
            fx_cache_bytes: 0,
            busy: false,
            shuffle_seed: 0x51A7_BEEF,
        }
    }
}

impl WallpaperUiState {
    pub fn evict_bitmaps(&mut self) {
        self.thumbs.evict_all();
        self.hero_bitmap = None;
        self.pending_thumbs.clear();
        self.tab_gen = self.tab_gen.wrapping_add(1).max(1);
        if let Ok(mut g) = self.thumb_hit_rects.try_borrow_mut() {
            g.clear();
        }
    }
}

pub struct SettingsState {
    pub hwnd: HWND,
    pub surface: GfxSurface,
    pub window_focused: bool,
    pub maximized: bool,
    pub restore_rect_px: Option<(i32, i32, i32, i32)>,
    pub advanced_geometry_open: bool,
    pub dev_diag_open: bool,
    pub footprint_open: bool,
    pub last_perf_poll: Option<Instant>,
    pub tl_group_rect: D2D_RECT_F,
    pub tl_close_rect: D2D_RECT_F,
    pub tl_min_rect: D2D_RECT_F,
    pub tl_max_rect: D2D_RECT_F,
    pub font_cache: RefCell<(u64, HashMap<(u16, u8, u8, bool, bool), IDWriteTextFormat>)>,
    pub sidebar_pill_y: Spring,
    pub sidebar_pill_initialized: bool,
    pub open_spring: Spring,
    pub tab_transition_spring: Spring,
    pub tab_transition_dir: f32,
    pub scroll_spring: Spring,
    pub sidebar_scroll_spring: Spring,
    pub footer_actions_spring: Spring,
    pub upd_spinner_phase: f32,
    pub upd_progress_spring: Spring,
    pub upd_card_enter_spring: Spring,
    pub seg_springs: RefCell<HashMap<&'static str, Spring>>,
    pub toggle_springs: RefCell<HashMap<&'static str, Spring>>,
    pub anim_preview_springs: [Spring; 3],
    pub anim_preview_dir: f32,
    pub last_anim_tick: Option<Instant>,
    pub config: AppConfig,
    pub autostart_enabled: bool,
    /// Runs from the Microsoft Store package: no own updates, no desktop menu entry.
    pub store_package: bool,
    pub desktop_context_menu_enabled: bool,
    pub win_taskbar: WindowsTaskbarSettings,
    pub battery: BatteryDetails,
    pub draft_mgr: crate::draft::SettingsDraftManager,
    pub battery_report_busy: bool,
    pub hardware: HardwareProfile,
    pub manifest: InstallationManifest,
    pub local_backups: Vec<LocalBackupEntry>,
    pub update_history: Vec<UpdateHistoryEntry>,
    pub restore_category: BackupCategory,
    pub update_status: UpdateUiStatus,
    pub latest_release: Option<ReleaseInfo>,
    pub tab: SettingsTab,
    pub search_query: String,
    pub search_focused: bool,
    pub usable_width_edit: Option<String>,
    pub search_selected_idx: usize,
    pub search_cache: RefCell<Option<(String, UiLang, Vec<crate::search::SearchMatch>)>>,
    pub highlighted_setting: Option<&'static str>,
    pub pending_scroll_to_setting: Option<&'static str>,
    pub lang_dropdown_open: bool,
    pub spaces_info_open: bool,
    pub dpi: f32,
    pub w: f32,
    pub h: f32,
    pub scroll_y: f32,
    pub max_scroll: f32,
    pub sidebar_scroll_y: f32,
    pub sidebar_max_scroll: f32,
    pub scrollbar_rect: Option<D2D_RECT_F>,
    pub dragging_scrollbar: Option<(f32, f32)>,
    pub hover_pos: Option<(f32, f32)>,
    pub pressed_pos: Option<(f32, f32)>,
    pub hovered_target: HoverTarget,
    pub tracking_mouse: bool,
    pub controls: Vec<HitControl>,
    pub sliders: Vec<SliderTrack>,
    pub focus_targets: Vec<FocusTarget>,
    pub focus_idx: Option<usize>,
    pub kb_nav: bool,
    pub dragging_slider: Option<(SliderKind, f32, f32)>,
    pub topbar_modules: TopBarModulesConfig,
    pub spaces_store: SpacesStore,
    /// `spaces.toml` was replaced and the running shell has not been told yet.
    pub spaces_reloaded: bool,
    pub selected_module_idx: Option<usize>,
    pub dragging_module: Option<(usize, f32)>,
    pub module_row_rects: Vec<(usize, D2D_RECT_F)>,
    pub status_msg: String,
    pub enter_topbar_edit_requested: bool,
    /// A tab the shell asked for while the question about unsaved edits was open.
    pub(crate) pending_tab: Option<SettingsTab>,
    pub open_widget_gallery_requested: bool,
    pub open_spaces_editor_requested: Option<Option<u64>>,
    pub uninstall_requested: bool,
    pub staged_install: Option<StagedUpdate>,
    pub wp: WallpaperUiState,
    pub alive: Arc<AtomicBool>,
    pub session_gen: u64,
    pub closed: bool,
}

impl SettingsState {
    /// Returns cached search matches for the current `(search_query, lang)`, recomputing
    /// only when the query string or UI language actually changes (zero per-frame rescans).
    pub fn cached_search_matches(&self, lang: UiLang) -> Vec<crate::search::SearchMatch> {
        if let Ok(guard) = self.search_cache.try_borrow() {
            if let Some((ref q, cached_lang, ref hits)) = *guard {
                if *q == self.search_query && cached_lang == lang {
                    return hits.clone();
                }
            }
        }
        let hits = crate::search::search_settings(&self.search_query, lang);
        if let Ok(mut guard) = self.search_cache.try_borrow_mut() {
            *guard = Some((self.search_query.clone(), lang, hits.clone()));
        }
        hits
    }

    /// Returns a cached `IDWriteTextFormat` tied to this `SettingsState`, automatically
    /// refreshing if the underlying `SharedGfxContext` generation changes.
    pub fn cached_font(
        &self,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        rtl: bool,
    ) -> Option<IDWriteTextFormat> {
        self.cached_font_inner(size, weight, align, rtl, false)
    }

    /// Returns a cached monospace `IDWriteTextFormat` (Cascadia Mono -> Consolas -> Courier New).
    pub fn cached_mono_font(
        &self,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        rtl: bool,
    ) -> Option<IDWriteTextFormat> {
        self.cached_font_inner(size, weight, align, rtl, true)
    }

    fn cached_font_inner(
        &self,
        size: f32,
        weight: FontWeight,
        align: TextAlign,
        rtl: bool,
        mono: bool,
    ) -> Option<IDWriteTextFormat> {
        let size_q = (size.max(6.0) * 10.0).round().clamp(60.0, u16::MAX as f32) as u16;
        let key = (size_q, weight as u8, align as u8, rtl, mono);
        let gen = self.surface.generation();
        if let Ok(mut cache) = self.font_cache.try_borrow_mut() {
            if cache.0 != gen {
                cache.1.clear();
                cache.0 = gen;
            }
            if let Some(existing) = cache.1.get(&key) {
                return Some(existing.clone());
            }
            let fmt = if mono {
                self.surface
                    .create_mono_font(size, weight, align, rtl)
                    .ok()?
            } else {
                self.surface.create_font_ex(size, weight, align, rtl).ok()?
            };
            if cache.1.len() < 64 {
                cache.1.insert(key, fmt.clone());
            }
            return Some(fmt);
        }
        if mono {
            self.surface.create_mono_font(size, weight, align, rtl).ok()
        } else {
            self.surface.create_font_ex(size, weight, align, rtl).ok()
        }
    }

    pub fn motion_tokens(&self) -> MotionTokens {
        MotionTokens::from_config(&self.config.animations, self.hardware.os_reduced_motion)
    }

    pub fn tab_visual_index(tab: SettingsTab) -> usize {
        let mut idx = 0usize;
        for &group in SidebarGroup::ALL {
            for &t in group.tabs() {
                if t == tab {
                    return idx;
                }
                idx += 1;
            }
        }
        0
    }

    /// Triggers a crisp macOS Sequoia crossfade + directional glide when switching tabs.
    pub fn start_tab_transition(&mut self, from: SettingsTab, to: SettingsTab) {
        if from == to {
            return;
        }
        let motion = self.motion_tokens();
        let from_i = Self::tab_visual_index(from);
        let to_i = Self::tab_visual_index(to);
        self.tab_transition_dir = if to_i >= from_i { 1.0 } else { -1.0 };
        if !motion.enabled {
            self.tab_transition_spring.snap(1.0);
        } else {
            self.tab_transition_spring.config = motion.tab_spring;
            self.tab_transition_spring.snap(0.0);
            self.tab_transition_spring.set_target(1.0);
        }
    }

    /// Immediately sets the main scroll position and settles `scroll_spring` (for drags/jumps/tab changes).
    pub fn snap_scroll(&mut self, y: f32) {
        let clamped = y.clamp(0.0, self.max_scroll.max(0.0));
        self.scroll_y = clamped;
        self.scroll_spring.snap(clamped);
    }

    /// Animates the main content viewport toward `target` (snapping immediately under Reduced Motion).
    pub fn set_scroll_target(&mut self, target: f32) {
        let clamped = target.clamp(0.0, self.max_scroll.max(0.0));
        let motion = self.motion_tokens();
        if !motion.enabled {
            self.scroll_y = clamped;
            self.scroll_spring.snap(clamped);
        } else {
            self.scroll_spring.config = motion.layout_spring;
            self.scroll_spring.set_target(clamped);
        }
    }

    /// Animates the sidebar viewport toward `target` (snapping immediately under Reduced Motion).
    pub fn set_sidebar_scroll_target(&mut self, target: f32) {
        let clamped = target.clamp(0.0, self.sidebar_max_scroll.max(0.0));
        let motion = self.motion_tokens();
        if !motion.enabled {
            self.sidebar_scroll_y = clamped;
            self.sidebar_scroll_spring.snap(clamped);
        } else {
            self.sidebar_scroll_spring.config = motion.layout_spring;
            self.sidebar_scroll_spring.set_target(clamped);
        }
    }

    /// Synchronizes a segmented-control pill spring keyed by `id` and returns the current
    /// interpolated segment position (`0.0..(count - 1)`). Initializes settled on first sight.
    pub fn sync_seg_spring(&self, id: &'static str, selected: usize) -> f32 {
        let target = selected as f32;
        let motion = self.motion_tokens();
        let Ok(mut map) = self.seg_springs.try_borrow_mut() else {
            return target;
        };
        if let Some(sp) = map.get_mut(id) {
            sp.config = motion.toggle_spring;
            if !motion.enabled {
                sp.snap(target);
            } else {
                sp.set_target(target);
            }
            sp.value
        } else {
            map.insert(id, Spring::new(target, motion.toggle_spring));
            target
        }
    }

    /// Synchronizes a toggle knob spring keyed by `id` and returns the current progress (`0.0..=1.0`).
    /// Initializes settled on first sight so switching tabs never causes phantom flips.
    pub fn sync_toggle_spring(&self, id: &'static str, on: bool) -> f32 {
        let target = if on { 1.0 } else { 0.0 };
        let motion = self.motion_tokens();
        let Ok(mut map) = self.toggle_springs.try_borrow_mut() else {
            return target;
        };
        if let Some(sp) = map.get_mut(id) {
            sp.config = motion.toggle_spring;
            if !motion.enabled {
                sp.snap(target);
            } else {
                sp.set_target(target);
            }
            sp.value.clamp(0.0, 1.0)
        } else {
            map.insert(id, Spring::new(target, motion.toggle_spring));
            target
        }
    }

    /// Returns `true` if any Settings Center spring animation is actively moving.
    pub fn has_active_animations(&self) -> bool {
        if !self.motion_tokens().enabled {
            return false;
        }
        if !self.open_spring.is_settled() {
            return true;
        }
        if !self.tab_transition_spring.is_settled() {
            return true;
        }
        if !self.scroll_spring.is_settled() {
            return true;
        }
        if !self.sidebar_scroll_spring.is_settled() {
            return true;
        }
        if self.sidebar_pill_initialized && !self.sidebar_pill_y.is_settled() {
            return true;
        }
        if !self.footer_actions_spring.is_settled() {
            return true;
        }
        if matches!(self.update_status, UpdateUiStatus::Checking) {
            return true;
        }
        if let UpdateUiStatus::Downloading { total, .. } = &self.update_status {
            if *total == 0 || !self.upd_progress_spring.is_settled() {
                return true;
            }
        }
        if !self.upd_card_enter_spring.is_settled() {
            return true;
        }
        if let Ok(map) = self.seg_springs.try_borrow() {
            if map.values().any(|s| !s.is_settled()) {
                return true;
            }
        }
        if let Ok(map) = self.toggle_springs.try_borrow() {
            if map.values().any(|s| !s.is_settled()) {
                return true;
            }
        }
        self.tab == SettingsTab::Animations
            && self.search_query.is_empty()
            && self.anim_preview_springs.iter().any(|s| !s.is_settled())
    }

    /// Steps all active Settings Center springs by `dt` seconds. Returns `true` if any spring
    /// moved or remains active. Snaps immediately when animations / Reduced Motion disable motion.
    pub fn step_animations(&mut self, dt: f32) -> bool {
        let motion = self.motion_tokens();
        let mut active = false;
        self.open_spring.config = motion.open_spring;
        if motion.step_spring(&mut self.open_spring, dt) {
            active = true;
        }
        self.tab_transition_spring.config = motion.tab_spring;
        if motion.step_spring(&mut self.tab_transition_spring, dt) {
            active = true;
        }
        if !self.scroll_spring.is_settled() {
            self.scroll_spring.config = motion.layout_spring;
            if motion.step_spring(&mut self.scroll_spring, dt) {
                active = true;
            }
            self.scroll_y = self
                .scroll_spring
                .value
                .clamp(0.0, self.max_scroll.max(0.0));
        }
        if !self.sidebar_scroll_spring.is_settled() {
            self.sidebar_scroll_spring.config = motion.layout_spring;
            if motion.step_spring(&mut self.sidebar_scroll_spring, dt) {
                active = true;
            }
            self.sidebar_scroll_y = self
                .sidebar_scroll_spring
                .value
                .clamp(0.0, self.sidebar_max_scroll.max(0.0));
        }
        if self.sidebar_pill_initialized {
            self.sidebar_pill_y.config = motion.pill_spring;
            if motion.step_spring(&mut self.sidebar_pill_y, dt) {
                active = true;
            }
        }
        self.footer_actions_spring.config = motion.snappy_spring;
        if motion.step_spring(&mut self.footer_actions_spring, dt) {
            active = true;
        }
        if matches!(self.update_status, UpdateUiStatus::Checking) {
            if motion.enabled {
                self.upd_spinner_phase =
                    (self.upd_spinner_phase + dt * 5.2).rem_euclid(std::f32::consts::TAU);
                active = true;
            }
        } else if let UpdateUiStatus::Downloading { total, .. } = &self.update_status {
            if *total == 0 {
                if motion.enabled {
                    self.upd_spinner_phase =
                        (self.upd_spinner_phase + dt * 4.2).rem_euclid(std::f32::consts::TAU);
                    active = true;
                }
            } else {
                self.upd_progress_spring.config = motion.layout_spring;
                if motion.step_spring(&mut self.upd_progress_spring, dt) {
                    active = true;
                }
            }
        }
        self.upd_card_enter_spring.config = motion.snappy_spring;
        if motion.step_spring(&mut self.upd_card_enter_spring, dt) {
            active = true;
        }
        if self.tab == SettingsTab::Animations && self.search_query.is_empty() {
            for sp in &mut self.anim_preview_springs {
                if !sp.is_settled() && motion.step_spring(sp, dt) {
                    active = true;
                }
            }
        }
        if let Ok(mut map) = self.seg_springs.try_borrow_mut() {
            for sp in map.values_mut() {
                sp.config = motion.toggle_spring;
                if motion.step_spring(sp, dt) {
                    active = true;
                }
            }
        }
        if let Ok(mut map) = self.toggle_springs.try_borrow_mut() {
            for sp in map.values_mut() {
                sp.config = motion.toggle_spring;
                if motion.step_spring(sp, dt) {
                    active = true;
                }
            }
        }
        active
    }

    /// Clears per-tab control springs when navigating between tabs so controls start settled.
    pub fn reset_tab_control_springs(&self) {
        if let Ok(mut map) = self.seg_springs.try_borrow_mut() {
            map.clear();
        }
        if let Ok(mut map) = self.toggle_springs.try_borrow_mut() {
            map.clear();
        }
    }

    /// Drops all decoded wallpaper thumbnails and the hero preview bitmap immediately and trims GPU memory.
    pub fn evict_wallpaper_bitmaps(&mut self) {
        let had_any = !self.wp.thumbs.is_empty() || self.wp.hero_bitmap.is_some();
        self.wp.evict_bitmaps();
        if had_any {
            glass_gfx::trim_gpu_memory();
            glass_gfx::trim_process_working_set();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_battery() -> BatteryDetails {
        BatteryDetails {
            present: true,
            percent: 80,
            is_charging: false,
            ac_online: false,
            battery_saver: false,
            remaining_secs: None,
            time_to_full_secs: None,
            power_rate_mw: None,
            remaining_capacity_mwh: None,
            max_capacity_mwh: None,
            power_mode: PowerMode::Balanced,
            screen_timeout_dc_min: 10,
            sleep_timeout_dc_min: 30,
            battery_saver_threshold: 20,
        }
    }

    #[test]
    fn reveal_delay_starts_where_it_has_an_effect() {
        let mut cfg = AppConfig::default();
        let mut bat = test_battery();
        cfg.dock.reveal_delay_ms = 40;
        cfg.dock.monitor_mode = glass_core::DockMonitorMode::Follow;
        let slider = SliderKind::DockRevealDelay;
        assert_eq!(slider.range(&cfg).0, 120.0);
        assert_eq!(slider.read(&cfg, &bat), 120.0);
        cfg.dock.monitor_mode = glass_core::DockMonitorMode::Primary;
        assert_eq!(slider.range(&cfg).0, 0.0);
        assert_eq!(slider.read(&cfg, &bat), 40.0, "the saved value is back");
        slider.write(&mut cfg, &mut bat, 0.0);
        assert_eq!(cfg.dock.reveal_delay_ms, 0);
    }

    #[test]
    fn sidebar_groups_partition_all_tabs_without_duplicates() {
        let mut grouped = Vec::new();
        for &g in SidebarGroup::ALL {
            for &t in g.tabs() {
                assert!(!grouped.contains(&t), "duplicate tab {t:?} in SidebarGroup");
                grouped.push(t);
            }
        }
        assert_eq!(grouped.len(), SettingsTab::ALL.len());
        for &t in SettingsTab::ALL {
            assert!(grouped.contains(&t), "missing tab {t:?} in SidebarGroup");
        }
    }

    #[test]
    fn a_page_resets_only_its_own_settings() {
        let changed = || {
            let mut cfg = AppConfig::default();
            cfg.battery.low_battery_alert_pct = 35;
            cfg.battery.colorize_icon = !cfg.battery.colorize_icon;
            cfg.media.visualizer_in_player = !cfg.media.visualizer_in_player;
            cfg.dock.visualizer_beat_border = !cfg.dock.visualizer_beat_border;
            cfg.notifications.pause_on_ear_removal = !cfg.notifications.pause_on_ear_removal;
            cfg.topbar.monitor_index = 1;
            cfg.dock.monitor_index = 1;
            cfg.topbar.height = 36.0;
            cfg.topbar.glass_island_enabled = !cfg.topbar.glass_island_enabled;
            cfg
        };
        let reset = |tab| {
            let mut cfg = changed();
            let mut mods = TopBarModulesConfig::default_minimal();
            reset_section_to_defaults(&mut cfg, &mut mods, tab);
            cfg
        };
        let (def, was) = (glass_core::new_user_config(), changed());

        let bar = reset(SettingsTab::TopBar);
        assert_eq!(bar.topbar.height, def.topbar.height);
        assert_eq!(bar.battery.colorize_icon, def.battery.colorize_icon);
        assert_eq!(bar.battery.low_battery_alert_pct, 35);
        assert_eq!(
            bar.media.visualizer_in_player,
            was.media.visualizer_in_player
        );
        assert_eq!(bar.topbar.monitor_index, was.topbar.monitor_index);
        assert_eq!(
            bar.topbar.glass_island_enabled,
            was.topbar.glass_island_enabled
        );

        let on_music_page = |cfg: &AppConfig| {
            (
                cfg.media.visualizer_in_player,
                cfg.dock.visualizer_beat_border,
                cfg.notifications.pause_on_ear_removal,
            )
        };
        assert_eq!(
            on_music_page(&reset(SettingsTab::Music)),
            on_music_page(&def)
        );
        for tab in [
            SettingsTab::Appearance,
            SettingsTab::Dock,
            SettingsTab::NotificationsPrivacy,
        ] {
            assert_eq!(on_music_page(&reset(tab)), on_music_page(&was), "{tab:?}");
        }

        let screens = reset(SettingsTab::Displays);
        assert_eq!(screens.topbar.monitor_index, def.topbar.monitor_index);
        assert_eq!(screens.dock.monitor_index, def.dock.monitor_index);
        assert_eq!(screens.topbar.height, was.topbar.height);

        let island = reset(SettingsTab::Island);
        assert_eq!(
            island.topbar.glass_island_enabled,
            def.topbar.glass_island_enabled
        );
        assert_eq!(island.topbar.height, was.topbar.height);

        let battery = reset(SettingsTab::Battery);
        assert_eq!(
            battery.battery.low_battery_alert_pct,
            def.battery.low_battery_alert_pct
        );
        assert_eq!(battery.battery.colorize_icon, was.battery.colorize_icon);
    }

    #[test]
    fn all_tabs_have_non_empty_labels_and_descriptions_in_25_languages() {
        for &lang in UiLang::ALL {
            for &t in SettingsTab::ALL {
                assert!(!t.label(lang).trim().is_empty());
                assert!(!t.description(lang).trim().is_empty());
            }
        }
    }

    #[test]
    fn topbar_usable_width_slider_reads_writes_and_clamps() {
        let mut cfg = AppConfig::default();
        let mut bat = test_battery();
        let key = current_usable_width_key(&cfg);
        cfg.topbar.usable_widths.insert(
            key.clone(),
            glass_core::TopBarUsableWidth {
                enabled: true,
                width: 2500.0,
            },
        );
        assert_eq!(SliderKind::TopBarUsableWidth.read(&cfg, &bat), 2500.0);
        assert_eq!(
            SliderKind::TopBarUsableWidth.format_value(&cfg, &bat, UiLang::En),
            "2500 px"
        );
        SliderKind::TopBarUsableWidth.write(&mut cfg, &mut bat, 99999.0);
        assert_eq!(
            cfg.topbar.usable_widths[&key].width,
            glass_core::TOPBAR_USABLE_WIDTH_MAX
        );
        SliderKind::TopBarUsableWidth.write(&mut cfg, &mut bat, 10.0);
        assert_eq!(
            cfg.topbar.usable_widths[&key].width,
            glass_core::TOPBAR_USABLE_WIDTH_MIN
        );
    }

    #[test]
    fn topbar_usable_width_write_only_touches_current_resolution() {
        let mut cfg = AppConfig::default();
        let mut bat = test_battery();
        let key = current_usable_width_key(&cfg);
        cfg.topbar.usable_widths.insert(
            "9999x9999".to_string(),
            glass_core::TopBarUsableWidth {
                enabled: true,
                width: 777.0,
            },
        );
        SliderKind::TopBarUsableWidth.write(&mut cfg, &mut bat, 500.0);
        assert_eq!(cfg.topbar.usable_widths[&key].width, 500.0);
        assert_eq!(cfg.topbar.usable_widths["9999x9999"].width, 777.0);
        assert_eq!(SliderKind::TopBarUsableWidth.read(&cfg, &bat), 500.0);
    }

    #[test]
    fn topbar_usable_width_toggles_per_resolution() {
        let mut cfg = AppConfig::default();
        let max = SliderKind::TopBarUsableWidth.effective_range(&cfg).1;
        let expected =
            glass_core::TOPBAR_USABLE_WIDTH_DEFAULT.clamp(glass_core::TOPBAR_USABLE_WIDTH_MIN, max);
        assert!(toggle_topbar_usable_width_for_key(&mut cfg, "5760x1080"));
        let entry = cfg.topbar.usable_widths["5760x1080"].clone();
        assert!(entry.enabled);
        assert_eq!(entry.width, expected);
        assert!(toggle_topbar_usable_width_for_key(&mut cfg, "1920x1080"));
        assert!(!toggle_topbar_usable_width_for_key(&mut cfg, "5760x1080"));
        assert!(!cfg.topbar.usable_widths["5760x1080"].enabled);
        assert_eq!(cfg.topbar.usable_widths["5760x1080"].width, expected);
        assert!(cfg.topbar.usable_widths["1920x1080"].enabled);
    }

    #[test]
    fn resetting_topbar_clears_usable_widths() {
        let mut cfg = AppConfig::default();
        cfg.topbar.usable_widths.insert(
            "5760x1080".to_string(),
            glass_core::TopBarUsableWidth {
                enabled: true,
                width: 500.0,
            },
        );
        let mut mods = glass_core::TopBarModulesConfig::default_minimal();
        reset_section_to_defaults(&mut cfg, &mut mods, SettingsTab::TopBar);
        assert!(cfg.topbar.usable_widths.is_empty());
    }

    #[test]
    fn glass_preset_and_opacity_slider_are_bidirectionally_coupled() {
        let mut cfg = AppConfig::default();
        let mut bat = test_battery();

        cfg.theme.set_glass_preset(GlassPreset::Clear);
        assert_eq!(cfg.theme.glass_preset, GlassPreset::Clear);
        assert_eq!(
            Some(cfg.theme.glass_opacity),
            GlassPreset::Clear.glass_opacity_value()
        );

        cfg.theme.set_glass_preset(GlassPreset::Tinted);
        assert_eq!(cfg.theme.glass_preset, GlassPreset::Tinted);
        assert_eq!(
            Some(cfg.theme.glass_opacity),
            GlassPreset::Tinted.glass_opacity_value()
        );

        // Dragging GlassOpacity slider directly switches preset to Custom (snapped to 5% step)
        SliderKind::GlassOpacity.write(&mut cfg, &mut bat, 0.63);
        assert_eq!(cfg.theme.glass_preset, GlassPreset::Custom);
        assert!((cfg.theme.glass_opacity - 0.65).abs() < 1e-4);
    }

    #[test]
    fn dock_visibility_lossless_mapping_and_reserve_work_area_disable_rule() {
        let mut dock = DockConfig::default();

        DockVisibility::AlwaysShow.apply_to_config(&mut dock);
        assert_eq!(
            DockVisibility::from_config(&dock),
            DockVisibility::AlwaysShow
        );
        assert!(DockVisibility::AlwaysShow.reserve_work_area_enabled());

        DockVisibility::HideOverMaximized.apply_to_config(&mut dock);
        assert_eq!(
            DockVisibility::from_config(&dock),
            DockVisibility::HideOverMaximized
        );
        assert!(!DockVisibility::HideOverMaximized.reserve_work_area_enabled());

        DockVisibility::AutoHide.apply_to_config(&mut dock);
        assert_eq!(DockVisibility::from_config(&dock), DockVisibility::AutoHide);
        assert!(!DockVisibility::AutoHide.reserve_work_area_enabled());
    }

    #[test]
    fn top_bar_style_lossless_mapping() {
        let mut tb = TopBarConfig::default();

        for style in [
            TopBarStyle::Glass,
            TopBarStyle::AdaptiveGlass,
            TopBarStyle::SolidSeamless,
        ] {
            style.apply_to_config(&mut tb);
            assert_eq!(TopBarStyle::from_config(&tb), style);
        }
    }

    #[test]
    fn wallpaper_thumb_cache_bounds_at_32_and_evicts_completely() {
        let mut cache = WallpaperThumbCache::new(MAX_WALLPAPER_THUMB_BITMAPS);
        assert_eq!(MAX_WALLPAPER_THUMB_BITMAPS, 32);
        for i in 0..48usize {
            cache.insert(format!("wp-{i:02}.jpg"), i);
        }
        assert_eq!(cache.len(), 32);
        assert!(!cache.contains_key("wp-00.jpg"));
        assert!(cache.contains_key("wp-47.jpg"));
        cache.evict_all();
        assert!(cache.is_empty());
        assert_eq!(cache.len(), 0);
    }
}
