use glass_core::backup::{BackupCategory, LocalBackupEntry};
use glass_core::footprint::InstallationManifest;
use glass_core::updater::{ReleaseInfo, UpdateCheckResult, UpdateHistoryEntry};
use glass_core::{
    AppConfig, BatteryDisplayMode, CornerPreset, DockMonitorMode, LogLevel, ModuleVisibility,
    NotificationBannerPosition, PerformanceProfile, SpaceGridPreset, SpacesStore, Spring,
    ThemeMode, TopBarModuleId, TopBarModulesConfig, TopBarMonitorMode, TopBarZone, UiDensity,
    UiLang, UpdateChannel,
};
use glass_gfx::{FontWeight, GfxSurface, GlassBackdropWindow, MotionTokens, TextAlign};
use glass_win_shell::{
    BatteryDetails, HardwareProfile, PowerMode, StagedUpdate, WindowsTaskbarSettings,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Dock,
    Previews,
    TopBar,
    Spaces,
    Appearance,
    Animations,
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
    Workspace,
    Appearance,
    System,
    Maintenance,
}

impl SidebarGroup {
    pub const ALL: &'static [SidebarGroup] = &[
        Self::Workspace,
        Self::Appearance,
        Self::System,
        Self::Maintenance,
    ];

    pub fn label(self, lang: UiLang) -> &'static str {
        match self {
            Self::Workspace => lang.t("set.group_workspace"),
            Self::Appearance => lang.t("set.group_appearance"),
            Self::System => lang.t("set.group_system"),
            Self::Maintenance => lang.t("set.group_maintenance"),
        }
    }

    pub fn tabs(self) -> &'static [SettingsTab] {
        match self {
            Self::Workspace => &[
                SettingsTab::General,
                SettingsTab::Dock,
                SettingsTab::Previews,
                SettingsTab::TopBar,
                SettingsTab::Spaces,
            ],
            Self::Appearance => &[SettingsTab::Appearance, SettingsTab::Animations],
            Self::System => &[
                SettingsTab::Performance,
                SettingsTab::Battery,
                SettingsTab::PowerTools,
                SettingsTab::NotificationsPrivacy,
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
        Self::Dock,
        Self::Previews,
        Self::TopBar,
        Self::Spaces,
        Self::Appearance,
        Self::Animations,
        Self::Performance,
        Self::Battery,
        Self::PowerTools,
        Self::NotificationsPrivacy,
        Self::BackupRestore,
        Self::FootprintCleanup,
        Self::UpdatesAbout,
    ];

    pub fn label(self, lang: UiLang) -> &'static str {
        match self {
            Self::General => lang.t("tab.general"),
            Self::Dock => lang.t("tab.dock"),
            Self::Previews => lang.t("tab.previews"),
            Self::TopBar => lang.t("tab.topbar"),
            Self::Spaces => lang.t("tab.spaces"),
            Self::Appearance => lang.t("tab.appearance"),
            Self::Animations => lang.t("tab.animations"),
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
            Self::Previews => lang.t("tab.previews_desc"),
            Self::TopBar => lang.t("tab.topbar_desc"),
            Self::Spaces => lang.t("spaces.title"),
            Self::Appearance => lang.t("tab.appearance_desc"),
            Self::Animations => lang.t("tab.animations_desc"),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderKind {
    DockIconSize,
    DockMaxIconSize,
    DockMagnifyRange,
    DockIconSpacing,
    DockSlideSpeed,
    DockAutoHideDelay,
    DockRevealDelay,
    PreviewCardSize,
    PreviewMaxVisible,
    PreviewShowDelay,
    PreviewHideDelay,
    TopBarHeight,
    GlassOpacity,
    RadiusScale,
    DockCornerRadius,
    TextScale,
    AnimIntensity,
    CacheLimitMb,
    BackupRetention,
    BatteryScreenTimeout,
    BatterySleepTimeout,
    BatterySaverThreshold,
    LowBatteryAlertPct,
}

impl SliderKind {
    pub fn range(self) -> (f32, f32) {
        match self {
            Self::DockIconSize => (36.0, 76.0),
            Self::DockMaxIconSize => (44.0, 128.0),
            Self::DockMagnifyRange => (90.0, 280.0),
            Self::DockIconSpacing => (2.0, 20.0),
            Self::DockSlideSpeed => (0.4, 2.5),
            Self::DockAutoHideDelay => (50.0, 1000.0),
            Self::DockRevealDelay => (0.0, 400.0),
            Self::PreviewCardSize => (140.0, 320.0),
            Self::PreviewMaxVisible => (2.0, 8.0),
            Self::PreviewShowDelay => (0.0, 1500.0),
            Self::PreviewHideDelay => (60.0, 800.0),
            Self::TopBarHeight => (22.0, 44.0),
            Self::GlassOpacity => (0.15, 0.95),
            Self::RadiusScale => (0.40, 1.50),
            Self::DockCornerRadius => (8.0, 32.0),
            Self::TextScale => (0.85, 1.25),
            Self::AnimIntensity => (0.25, 1.5),
            Self::CacheLimitMb => (16.0, 256.0),
            Self::BackupRetention => (3.0, 30.0),
            Self::BatteryScreenTimeout => (0.0, 60.0),
            Self::BatterySleepTimeout => (0.0, 120.0),
            Self::BatterySaverThreshold => (0.0, 50.0),
            Self::LowBatteryAlertPct => (0.0, 40.0),
        }
    }

    pub fn read(self, cfg: &AppConfig, bat: &BatteryDetails) -> f32 {
        match self {
            Self::DockIconSize => cfg.dock.icon_size,
            Self::DockMaxIconSize => cfg.dock.max_icon_size,
            Self::DockMagnifyRange => cfg.dock.magnification_range,
            Self::DockIconSpacing => cfg.dock.icon_spacing,
            Self::DockSlideSpeed => cfg.dock.slide_speed,
            Self::DockAutoHideDelay => cfg.dock.auto_hide_delay_ms as f32,
            Self::DockRevealDelay => cfg.dock.reveal_delay_ms as f32,
            Self::PreviewCardSize => cfg.dock.preview_card_size,
            Self::PreviewMaxVisible => cfg.dock.preview_max_visible as f32,
            Self::PreviewShowDelay => cfg.dock.preview_show_delay_ms as f32,
            Self::PreviewHideDelay => cfg.dock.preview_hide_delay_ms as f32,
            Self::TopBarHeight => cfg.topbar.height,
            Self::GlassOpacity => cfg.theme.glass_opacity,
            Self::RadiusScale => cfg.theme.effective_radius_scale(),
            Self::DockCornerRadius => cfg.dock.corner_radius,
            Self::TextScale => cfg.theme.text_scale,
            Self::AnimIntensity => cfg.animations.intensity,
            Self::CacheLimitMb => cfg.performance.cache_limit_mb as f32,
            Self::BackupRetention => cfg.backup.max_backups as f32,
            Self::BatteryScreenTimeout => bat.screen_timeout_dc_min as f32,
            Self::BatterySleepTimeout => bat.sleep_timeout_dc_min as f32,
            Self::BatterySaverThreshold => bat.battery_saver_threshold as f32,
            Self::LowBatteryAlertPct => cfg.battery.low_battery_alert_pct as f32,
        }
    }

    pub fn write(self, cfg: &mut AppConfig, bat: &mut BatteryDetails, raw: f32) {
        let (min, max) = self.range();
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
            Self::PreviewCardSize => cfg.dock.preview_card_size = (v / 5.0).round() * 5.0,
            Self::PreviewMaxVisible => cfg.dock.preview_max_visible = v.round() as usize,
            Self::PreviewShowDelay => {
                cfg.dock.preview_show_delay_ms = ((v / 25.0).round() * 25.0) as u32
            }
            Self::PreviewHideDelay => {
                cfg.dock.preview_hide_delay_ms = ((v / 10.0).round() * 10.0) as u32
            }
            Self::TopBarHeight => cfg.topbar.height = v.round(),
            Self::GlassOpacity => cfg.theme.glass_opacity = (v * 20.0).round() / 20.0,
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
            Self::DockRevealDelay => format!("{} ms", cfg.dock.reveal_delay_ms),
            Self::PreviewCardSize => format!("{:.0} px", cfg.dock.preview_card_size),
            Self::PreviewMaxVisible => format!("{}", cfg.dock.preview_max_visible),
            Self::PreviewShowDelay => format!("{} ms", cfg.dock.preview_show_delay_ms),
            Self::PreviewHideDelay => format!("{} ms", cfg.dock.preview_hide_delay_ms),
            Self::TopBarHeight => format!("{:.0} px", cfg.topbar.height),
            Self::GlassOpacity => format!("{:.0}%", cfg.theme.glass_opacity * 100.0),
            Self::RadiusScale => format!("{:.0}%", cfg.theme.effective_radius_scale() * 100.0),
            Self::DockCornerRadius => format!("{:.0} px", cfg.dock.corner_radius),
            Self::TextScale => format!("{:.0}%", cfg.theme.text_scale * 100.0),
            Self::AnimIntensity => format!("{:.2}x", cfg.animations.intensity),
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
        }
    }
}

#[derive(Debug, Clone)]
pub enum ControlAction {
    SelectTab(SettingsTab),
    JumpToSetting(SettingsTab, &'static str),
    FocusSearch,
    Close,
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
    ToggleDesktopContextMenu,
    ToggleWatchdog,
    // Monitor targets
    SetDockMonitor(DockMonitorMode, usize),
    SetTopBarMonitor(TopBarMonitorMode, usize),
    ToggleSpotlight,
    ToggleLaunchpad,
    ToggleConfirmDestructive,
    ToggleWidgetsEnabled,
    ToggleWidgetsLocked,
    ToggleWidgetsHideFullscreen,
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
    ToggleAutoHide,
    ToggleAutoHideMax,
    ToggleAlwaysOnDesktop,
    ToggleAutoHideFs,
    ToggleDockReserveWorkArea,
    ToggleStartBtn,
    ToggleLaunchpadBtn,
    ToggleCalendarAndMin,
    // Previews
    TogglePreviews,
    TogglePreviewCompact,
    TogglePreviewMedia,
    // TopBar
    ToggleTopBar,
    ToggleReserveWorkArea,
    ToggleAdaptiveBar,
    ToggleAdaptiveSolid,
    ToggleDisplayIcon,
    ToggleBluetoothIcon,
    ToggleMicrophoneIcon,
    ToggleDesktopStrip,
    ToggleMediaInTopBar,
    ToggleMediaToast,
    ToggleGlobalMenu,
    ToggleGlassIsland,
    ToggleSystemTray,
    ToggleClock,
    ToggleClockCentered,
    ToggleClock24h,
    ToggleClockSeconds,
    ToggleClockShowDate,
    ToggleWeatherWidget,
    ToggleWeatherFahrenheit,
    ToggleDockSearchButton,
    ToggleKbLayout,
    ToggleShowBattery,
    SetTopBarModuleMode(usize, ModuleVisibility),
    CycleTopBarModuleZone(usize),
    MoveTopBarModuleUp(usize),
    MoveTopBarModuleDown(usize),
    SelectTopBarModule(usize),
    ResetTopBarModulesDefault,
    EnterTopBarEditMode,
    // Appearance
    SetThemeMode(ThemeMode),
    SetAccentColor([f32; 4]),
    SetUiDensity(UiDensity),
    SetCornerPreset(CornerPreset),
    ToggleDockSyncRadius,
    ToggleBlur,
    // Animations
    ToggleAnimations,
    ToggleReducedMotion,
    ToggleRespectOsMotion,
    ToggleHaptics,
    // Performance
    SetPerfProfile(PerformanceProfile),
    ToggleHardwareAccel,
    TogglePauseHidden,
    // Battery
    SetBatDisplayMode(BatteryDisplayMode),
    ToggleBatColorize,
    ToggleBatReduceEffects,
    SetPowerMode(PowerMode),
    GenerateBatteryReport,
    OpenWinPowerSettings,
    // PowerTools
    TogglePtAlwaysOnTop,
    TogglePtAwake,
    TogglePtColorPicker,
    TogglePtWindowHopper,
    TogglePtPlainPaste,
    TogglePtLightSwitch,
    TogglePtScreenRuler,
    TogglePtFancyZones,
    TogglePtPowerDisplay,
    TogglePtGrabMove,
    TogglePtClipboardHistory,
    TogglePtQuickLook,
    TogglePtCenterWindow,
    ClearClipboardHistory,
    // Notifications & Privacy
    ToggleNotifications,
    ToggleUpdateNotifs,
    ToggleBatteryAlerts,
    ToggleSounds,
    ToggleWinNotifBridge,
    ToggleWinNotifBanners,
    OpenNotifBannerPosPicker,
    SetNotifBannerPosition(NotificationBannerPosition),
    ToggleLayoutFlash,
    ToggleLayoutAlwaysOnTop,
    RegisterNotifIdentity,
    UnregisterNotifIdentity,
    OpenWinNotifSettings,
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
    CreateSpaceFromPreset(SpaceGridPreset),
    ApplySpacePreset(u64, SpaceGridPreset),
    DeleteSpace(u64),
    SetLogLevel(LogLevel),
    ToggleDiagnosticMode,
    ExportDiagnostics,
    // Backup & Restore
    SetRestoreCategory(BackupCategory),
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
    OpenChangelog,
    ReportBug,
    RequestFeature,
    OpenDiscussions,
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
    PreviewChip(TopBarModuleId),
}

#[derive(Debug, Clone)]
pub struct PreviewModuleDrag {
    pub id: TopBarModuleId,
    pub start_x: f32,
    pub start_y: f32,
    pub cur_x: f32,
    pub cur_y: f32,
    pub grab_offset_x: f32,
    pub chip_w: f32,
    pub active: bool,
    pub target_zone: TopBarZone,
    pub insert_before: Option<TopBarModuleId>,
    pub insert_x: f32,
}

pub struct SettingsState {
    pub hwnd: HWND,
    pub backdrop: Option<GlassBackdropWindow>,
    pub surface: GfxSurface,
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
    pub last_anim_tick: Option<Instant>,
    pub config: AppConfig,
    pub autostart_enabled: bool,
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
    pub selected_module_idx: Option<usize>,
    pub dragging_module: Option<(usize, f32)>,
    pub module_row_rects: Vec<(usize, D2D_RECT_F)>,
    pub preview_zone_rects: [(TopBarZone, D2D_RECT_F); 3],
    pub preview_chip_rects: Vec<(TopBarModuleId, TopBarZone, D2D_RECT_F)>,
    pub dragging_preview_module: Option<PreviewModuleDrag>,
    pub status_msg: String,
    pub enter_topbar_edit_requested: bool,
    pub open_widget_gallery_requested: bool,
    pub open_spaces_editor_requested: Option<Option<u64>>,
    pub uninstall_requested: bool,
    pub staged_install: Option<StagedUpdate>,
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
        false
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_groups_partition_all_13_tabs_without_duplicates() {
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
    fn all_tabs_have_non_empty_labels_and_descriptions_in_25_languages() {
        for &lang in UiLang::ALL {
            for &g in SidebarGroup::ALL {
                assert!(!g.label(lang).trim().is_empty());
            }
            for &t in SettingsTab::ALL {
                assert!(!t.label(lang).trim().is_empty());
                assert!(!t.description(lang).trim().is_empty());
            }
        }
    }
}
