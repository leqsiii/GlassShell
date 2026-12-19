pub mod backup;
pub mod cache;
pub mod calc;
pub mod coalesce;
pub mod config;
pub mod diagnostics;
pub mod footprint;
pub mod i18n;
pub mod i18n_catalog;
pub(crate) mod i18n_catalog_extra;
pub mod json;
pub mod logging;
pub mod meta;
pub mod paths;
pub mod preset;
pub mod semver;
pub mod spaces;
pub mod spring;
pub mod topbar_modules;
pub mod updater;
pub mod whats_new;
pub mod widgets;
pub mod zip_store;

pub use cache::BoundedLruCache;
pub use calc::{eval_calc_input, eval_math_expression, format_calc_number};
pub use coalesce::{should_allow_event, EventThrottle, LatestValueWorker};
pub use config::{
    resolve_dock_monitor_index, resolve_topbar_primary_index, topbar_uses_secondary_monitors,
    AnimationConfig, AppConfig, BackupConfig, BatteryConfig, BatteryDisplayMode, ConfigChangeSet,
    ControlCenterAppTile, ControlCenterConfig, CornerPreset, DockConfig, DockMonitorMode,
    GeneralConfig, LogLevel, MediaConfig, MemoryBudget, MigrationReport,
    NotificationBannerPosition, NotificationConfig, PerformanceConfig, PerformanceProfile,
    PinnedApp, PowerToolsConfig, PrivacyConfig, SavedWeatherCity, ThemeConfig, ThemeMode,
    TopBarConfig, TopBarMonitorMode, UiDensity, UpdateChannel, UpdateConfig, WeatherConfig,
    CONFIG_SCHEMA_VERSION, DEFAULT_CONTROL_CENTER_TILES,
};
pub use i18n::{format_temperature, weekday_mon0_from_iso, UiLang};
pub use meta::{
    build_bug_report_url, has_release_signing_public_key, APP_EXE_NAME, APP_NAME, APP_VERSION,
    DEFAULT_REPO_NAME, DEFAULT_REPO_OWNER, GITHUB_CHANGELOG_URL, GITHUB_DISCUSSIONS_URL,
    GITHUB_FEATURE_REQUEST_URL, GITHUB_ISSUES_URL, GITHUB_RELEASES_URL, GITHUB_REPO_URL,
    PORTABLE_ARCH, PORTABLE_MARKER_FILE, RELEASE_SIGNING_PUBLIC_KEY_B64,
};
pub use preset::{apply_first_run_preset, DeviceKind, DevicePresetInput, FirstRunPresetSelection};
pub use semver::SemVer;
pub use spaces::{
    default_space_templates, SpaceGridPreset, SpaceGridTemplate, SpaceProfile, SpaceWindowSlot,
    SpaceZoneRect, SpacesStore, MAX_SLOTS_PER_SPACE, MAX_SPACES, MAX_SPACE_TEMPLATES,
    MAX_ZONES_PER_TEMPLATE, MIN_ZONE_SPAN,
};
pub use spring::{Spring, SpringConfig};
pub use topbar_modules::{
    ModuleVisibility, TopBarModuleEntry, TopBarModuleId, TopBarModulesConfig, TopBarZone,
    TOPBAR_MODULES_SCHEMA_VERSION,
};
pub use whats_new::{should_show_whats_new_popup, FeatureHighlight, CURRENT_HIGHLIGHTS};
pub use widgets::{
    toggle_note_checklist_line, ClockTheme, ClockWidgetMode, NoteAccent, WidgetCapacityStatus,
    WidgetInstance, WidgetKind, WidgetSize, WidgetsConfig,
};
