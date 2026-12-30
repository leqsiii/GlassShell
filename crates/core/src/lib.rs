pub mod atomic_file;
pub mod backup;
pub mod battery_history;
pub mod cache;
pub mod calc;
pub mod coalesce;
pub mod config;
pub mod design;
pub mod device_names;
pub mod diagnostics;
pub mod ear_pause;
pub mod footprint;
pub mod i18n;
pub mod i18n_catalog;
pub(crate) mod i18n_catalog_extra;
pub(crate) mod i18n_catalog_startmenu;
pub mod json;
pub mod logging;
pub mod lyrics;
pub mod meta;
pub mod paths;
pub mod pods;
pub mod preset;
pub mod semver;
pub mod spaces;
pub mod spring;
pub mod startmenu_prefs;
pub mod topbar_modules;
pub mod updater;
pub mod weather;
pub mod whats_new;
pub mod widgets;
pub mod zip_store;

pub use battery_history::{
    battery_time_left, bt_battery_key, format_remaining_duration, hid_battery_key, record_battery,
};
pub use cache::BoundedLruCache;
pub use calc::{eval_calc_input, eval_math_expression, format_calc_number};
pub use coalesce::{should_allow_event, EventThrottle, LatestValueWorker};
pub use config::{
    resolve_dock_monitor_index, resolve_topbar_primary_index, topbar_effective_width,
    topbar_split_screens, topbar_usable_rect, topbar_usable_width_key,
    topbar_uses_secondary_monitors, topbar_zone_mask, AnimationConfig, AppConfig, BackupConfig,
    BatteryConfig, BatteryDisplayMode, BeatRimIntensity, ChromaticEdgeMode, ClockDateStyle,
    ConfigChangeSet, ControlCenterAppTile, ControlCenterConfig, CornerPreset, DockConfig,
    DockGlintStyle, DockMonitorMode, GeneralConfig, GlassIslandConfig, GlassIslandMode,
    GlassPreset, IslandScreen, LogLevel, LyricsPrefs, MediaConfig, MemoryBudget, MigrationReport,
    NotificationBannerPosition, NotificationConfig, PerformanceConfig, PerformanceProfile,
    PinnedApp, PowerToolsConfig, PrivacyConfig, SavedWeatherCity, SplitCenter, StartMenuConfig,
    ThemeConfig, ThemeMode, TopBarConfig, TopBarMonitorMode, TopBarUsableWidth, UiDensity,
    UpdateChannel, UpdateConfig, VisualizerPalette, WallpaperConfig, WallpaperFit, WallpaperMode,
    WeatherConfig, WinKeyTarget, ZoneMask, CONFIG_SCHEMA_VERSION, DEFAULT_CONTROL_CENTER_TILES,
    LYRICS_OFFSET_MAX_MS, MAX_RECENT_ACCENTS, MAX_WALLPAPER_SLIDESHOW_FOLDERS,
    REVEAL_WIDTH_MIN_PERCENT, START_MENU_MAX_HEIGHT, START_MENU_MAX_WIDTH, START_MENU_MIN_HEIGHT,
    START_MENU_MIN_WIDTH, TOPBAR_USABLE_WIDTH_DEFAULT, TOPBAR_USABLE_WIDTH_MAX,
    TOPBAR_USABLE_WIDTH_MIN, WALLPAPER_SLIDESHOW_INTERVALS,
};
pub use design::{
    adaptive_is_dark, adaptive_popover_alpha, concentric_radius, corner_preset_multiplier,
    icon_tile, modal_scrim_rgba, wcag_contrast_ratio, wcag_relative_luminance, AccentPalette,
    BackdropLuma, SemanticBadgeTone, SolidWindowGreys, SurfaceRole, CURSOR_LIGHT_ALPHA,
    CURSOR_LIGHT_REACH_DIP, DARK_BASE_RGB, DOCK_SEPARATOR_LIGHT_ALPHA, DOCK_SEPARATOR_SHADE_ALPHA,
    FLIPPED_DARK_ALPHA, FLIP_TO_DARK_ZONE_BELOW, FROST_LIGHT_ALPHA, FROST_LIGHT_HOVER_ALPHA,
    HAIRLINE_DARK_ALPHA, HAIRLINE_LIGHT_ALPHA, LIGHT_BASE_RGB, LIGHT_INK_RGB,
    PREVIEW_WALLPAPER_DARK, PREVIEW_WALLPAPER_LIGHT, ROSE_PINK_RGB, R_CAPSULE, R_COMPACT, R_HERO,
    R_KEYCAP, R_POPOVER, R_WIDGET, R_WINDOW, SOLID_WINDOW_DARK, SOLID_WINDOW_LIGHT,
    SPLIT_DARK_ALPHA, SPLIT_LIGHT_ALPHA, STATE_MARK_ALPHA, STATE_MARK_KEYLINE,
    STATE_MARK_KEYLINE_ALPHA, STATE_MARK_MIN_ALPHA, STATE_MARK_MIN_R, STATE_MARK_SCALE,
    TOOLTIP_ALPHA_DARK, TOOLTIP_ALPHA_LIGHT, T_BODY, T_CAPTION, T_DISPLAY, T_PAGE, T_SECONDARY,
    T_TITLE,
};
pub use device_names::{
    device_name_override, device_names_generation, set_device_name, MAX_DEVICE_NAME_CHARS,
};
pub use ear_pause::EarPause;
pub use i18n::{format_temperature, weekday_mon0_from_iso, UiLang};
pub use meta::{
    build_bug_report_url, has_release_signing_public_key, APP_EXE_NAME, APP_NAME, APP_VERSION,
    DEFAULT_REPO_NAME, DEFAULT_REPO_OWNER, DONATE_URL, GITHUB_CHANGELOG_URL,
    GITHUB_DISCUSSIONS_URL, GITHUB_FEATURE_REQUEST_URL, GITHUB_ISSUES_URL, GITHUB_RELEASES_URL,
    GITHUB_REPO_URL, PORTABLE_ARCH, PORTABLE_MARKER_FILE, RELEASE_SIGNING_PUBLIC_KEY_B64,
};
pub use pods::{low_battery_due, probe_cadence, ProbeCadence, ProbeContext, PODS_SCAN_WINDOW};
pub use pods::{DeviceGlyph, PartBattery, PodsBattery, LOW_BATTERY_PCT};
pub use preset::{
    apply_first_run_preset, new_user_config, new_user_modules, DeviceKind, DevicePresetInput,
    FirstRunPresetSelection,
};
pub use semver::SemVer;
pub use spaces::{
    default_space_templates, SpaceGridPreset, SpaceGridTemplate, SpaceProfile, SpaceWindowSlot,
    SpaceZoneRect, SpacesStore, MAX_SLOTS_PER_SPACE, MAX_SPACES, MAX_SPACE_TEMPLATES,
    MAX_ZONES_PER_TEMPLATE, MIN_ZONE_SPAN,
};
pub use spring::{Spring, SpringConfig};
pub use startmenu_prefs::{
    sanitize_start_menu_launch_path, sanitize_start_menu_name, StartMenuGroup, StartMenuGroupApp,
    StartMenuPage, StartMenuPrefs, BASE_START_MENU_PAGE_ID, MAX_START_MENU_APP_NAME_CHARS,
    MAX_START_MENU_GROUPS, MAX_START_MENU_GROUP_APPS, MAX_START_MENU_GROUP_NAME_CHARS,
    MAX_START_MENU_LAUNCH_PATH_CHARS, MAX_START_MENU_PAGES, MAX_START_MENU_PAGE_NAME_CHARS,
    MAX_START_MENU_PINNED, START_MENU_SCHEMA_VERSION,
};
pub use topbar_modules::{
    ModuleVisibility, TopBarModuleEntry, TopBarModuleId, TopBarModulesConfig, TopBarZone,
    TOPBAR_MODULES_SCHEMA_VERSION,
};
pub use whats_new::{should_show_whats_new_popup, FeatureHighlight, CURRENT_HIGHLIGHTS};
pub use widgets::{
    can_merge_into_stack, toggle_note_checklist_line, ClockTheme, ClockWidgetMode, NoteAccent,
    WidgetCapacityStatus, WidgetInstance, WidgetKind, WidgetNote, WidgetSize, WidgetsConfig,
    MAX_NOTES,
};
