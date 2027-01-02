//! Draft / Review / Apply / Discard transaction model for Settings Center.

use crate::model::{current_usable_width_key, SettingsTab, SliderKind};
use glass_core::WinKeyTarget;
use glass_core::{
    AppConfig, ConfigChangeSet, DockGlintStyle, DockMonitorMode, GlassIslandMode, LogLevel,
    NotificationBannerPosition, SplitCenter, ThemeMode, TopBarModulesConfig, TopBarMonitorMode,
    UiDensity, UiLang, UpdateChannel, VisualizerPalette, WallpaperConfig, WallpaperFit,
    WallpaperMode,
};
use glass_gfx::ApplyBarState;
use glass_win_shell::{BatteryDetails, PowerMode, WindowsTaskbarSettings};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemDraft {
    pub autostart_enabled: bool,
    pub desktop_context_menu_enabled: bool,
    pub win_taskbar: WindowsTaskbarSettings,
    pub power_mode: PowerMode,
    pub screen_timeout_dc_min: u32,
    pub sleep_timeout_dc_min: u32,
    pub battery_saver_threshold: u8,
}

impl SystemDraft {
    pub fn from_state(autostart_enabled: bool, bat: &BatteryDetails) -> Self {
        Self::from_full_state(
            autostart_enabled,
            false,
            WindowsTaskbarSettings::default(),
            bat,
        )
    }

    pub fn from_full_state(
        autostart_enabled: bool,
        desktop_context_menu_enabled: bool,
        win_taskbar: WindowsTaskbarSettings,
        bat: &BatteryDetails,
    ) -> Self {
        Self {
            autostart_enabled,
            desktop_context_menu_enabled,
            win_taskbar,
            power_mode: bat.power_mode,
            screen_timeout_dc_min: bat.screen_timeout_dc_min,
            sleep_timeout_dc_min: bat.sleep_timeout_dc_min,
            battery_saver_threshold: bat.battery_saver_threshold,
        }
    }

    pub fn apply_to_battery(&self, bat: &mut BatteryDetails) {
        bat.power_mode = self.power_mode;
        bat.screen_timeout_dc_min = self.screen_timeout_dc_min;
        bat.sleep_timeout_dc_min = self.sleep_timeout_dc_min;
        bat.battery_saver_threshold = self.battery_saver_threshold;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsSnapshot {
    pub config: AppConfig,
    pub topbar_modules: TopBarModulesConfig,
    pub system: SystemDraft,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftChangeItem {
    pub tab: SettingsTab,
    pub setting_id: &'static str,
    pub label_key: &'static str,
    pub old_value: String,
    pub new_value: String,
    pub requires_restart: bool,
}

#[derive(Debug, Clone)]
pub struct ApplyPayload {
    pub committed: SettingsSnapshot,
    pub target: SettingsSnapshot,
    pub diff: ConfigChangeSet,
    pub autostart_changed: bool,
    pub desktop_ctx_changed: bool,
    pub win_taskbar_changed: bool,
    pub power_mode_changed: bool,
    pub screen_timeout_changed: bool,
    pub sleep_timeout_changed: bool,
    pub saver_threshold_changed: bool,
    pub wallpaper_changed: bool,
}

#[derive(Debug, Clone)]
pub struct ApplyWorkerResult {
    pub applied_snapshot: SettingsSnapshot,
    pub diff: ConfigChangeSet,
    pub autostart_changed: bool,
    pub desktop_ctx_changed: bool,
    pub error: Option<String>,
}

/// Abstracts side-effectful persistence & Windows OS mutations so the apply pipeline
/// can be deterministically verified with mock failures and reverse rollback.
pub trait ApplyBackend {
    fn save_config(&mut self, cfg: &AppConfig) -> Result<(), String>;
    fn save_topbar_modules(&mut self, mods: &TopBarModulesConfig) -> Result<(), String>;
    fn set_autostart(&mut self, enabled: bool) -> Result<(), String>;
    fn set_desktop_context_menu(&mut self, enabled: bool) -> Result<(), String> {
        let _ = enabled;
        Ok(())
    }
    fn apply_windows_taskbar(
        &mut self,
        prev: &WindowsTaskbarSettings,
        next: &WindowsTaskbarSettings,
    ) -> Result<(), String> {
        let _ = (prev, next);
        Ok(())
    }
    fn set_power_mode(&mut self, mode: PowerMode) -> Result<(), String>;
    fn set_screen_timeout_dc(&mut self, min: u32) -> Result<(), String>;
    fn set_sleep_timeout_dc(&mut self, min: u32) -> Result<(), String>;
    fn set_battery_saver_threshold(&mut self, pct: u8) -> Result<(), String>;
    /// Sends the wallpaper of `next` to Windows.
    fn apply_wallpaper(
        &mut self,
        prev: &WallpaperConfig,
        next: &WallpaperConfig,
    ) -> Result<(), String> {
        let _ = (prev, next);
        Ok(())
    }
}

/// Validates draft domain ranges and invariants before executing any persistence or OS calls.
pub fn validate_draft(snap: &SettingsSnapshot) -> Result<(), String> {
    let cfg = &snap.config;
    if !cfg.dock.icon_size.is_finite() || !(24.0..=96.0).contains(&cfg.dock.icon_size) {
        return Err("dock.icon_size out of valid range (24..=96)".into());
    }
    if !cfg.dock.max_icon_size.is_finite()
        || cfg.dock.max_icon_size < cfg.dock.icon_size
        || cfg.dock.max_icon_size > 144.0
    {
        return Err("dock.max_icon_size must be between icon_size and 144".into());
    }
    if !cfg.dock.corner_radius.is_finite() || !(0.0..=36.0).contains(&cfg.dock.corner_radius) {
        return Err("dock.corner_radius out of valid range (0..=36)".into());
    }
    if !cfg.dock.icon_spacing.is_finite() || !(1.0..=28.0).contains(&cfg.dock.icon_spacing) {
        return Err("dock.icon_spacing out of valid range (1..=28)".into());
    }
    if !cfg.dock.magnification_range.is_finite()
        || !(60.0..=320.0).contains(&cfg.dock.magnification_range)
    {
        return Err("dock.magnification_range out of valid range (60..=320)".into());
    }
    if !cfg.dock.slide_speed.is_finite() || !(0.25..=3.0).contains(&cfg.dock.slide_speed) {
        return Err("dock.slide_speed out of valid range (0.25..=3.0)".into());
    }
    if !cfg.topbar.height.is_finite() || !(20.0..=48.0).contains(&cfg.topbar.height) {
        return Err("topbar.height out of valid range (20..=48)".into());
    }
    if !cfg.topbar.glass_island.standalone_offset_y.is_finite()
        || !(0.0..=64.0).contains(&cfg.topbar.glass_island.standalone_offset_y)
    {
        return Err("topbar.glass_island.standalone_offset_y out of valid range (0..=64)".into());
    }
    if !cfg.topbar.glass_island.standalone_scale.is_finite()
        || !(0.80..=1.35).contains(&cfg.topbar.glass_island.standalone_scale)
    {
        return Err("topbar.glass_island.standalone_scale out of valid range (0.80..=1.35)".into());
    }
    for (key, entry) in &cfg.topbar.usable_widths {
        if !entry.width.is_finite()
            || !(glass_core::TOPBAR_USABLE_WIDTH_MIN..=glass_core::TOPBAR_USABLE_WIDTH_MAX)
                .contains(&entry.width)
        {
            return Err(format!(
                "topbar.usable_widths.{key} out of valid range (480..=10240)"
            ));
        }
    }
    if !cfg.theme.text_scale.is_finite() || !(0.75..=1.5).contains(&cfg.theme.text_scale) {
        return Err("theme.text_scale out of valid range (0.75..=1.5)".into());
    }
    if !cfg.theme.radius_scale.is_finite() || !(0.40..=1.50).contains(&cfg.theme.radius_scale) {
        return Err("theme.radius_scale out of valid range (0.40..=1.50)".into());
    }
    if !cfg.theme.glass_opacity.is_finite() || !(0.10..=1.0).contains(&cfg.theme.glass_opacity) {
        return Err("theme.glass_opacity out of valid range (0.10..=1.0)".into());
    }
    if !cfg.theme.border_opacity.is_finite() || !(0.0..=1.0).contains(&cfg.theme.border_opacity) {
        return Err("theme.border_opacity out of valid range (0.0..=1.0)".into());
    }
    if !cfg.animations.intensity.is_finite() || !(0.25..=2.0).contains(&cfg.animations.intensity) {
        return Err("animations.intensity out of valid range (0.25..=2.0)".into());
    }
    if !(16..=256).contains(&cfg.performance.cache_limit_mb) {
        return Err("performance.cache_limit_mb out of valid range (16..=256)".into());
    }
    if !(1..=50).contains(&cfg.backup.max_backups) {
        return Err("backup.max_backups out of valid range (1..=50)".into());
    }
    if snap.system.battery_saver_threshold > 100 {
        return Err("system.battery_saver_threshold out of valid range (0..=100)".into());
    }
    if cfg.wallpaper.dim_pct > 40 {
        return Err("wallpaper.dim_pct out of valid range (0..=40)".into());
    }
    if cfg.wallpaper.blur_pct > 100 {
        return Err("wallpaper.blur_pct out of valid range (0..=100)".into());
    }
    if !(1..=1440).contains(&cfg.wallpaper.slideshow_interval_mins) {
        return Err("wallpaper.slideshow_interval_mins out of valid range (1..=1440)".into());
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppliedStep {
    Config,
    TopBarModules,
    Autostart,
    DesktopContextMenu,
    WindowsTaskbar,
    PowerMode,
    ScreenTimeout,
    SleepTimeout,
    SaverThreshold,
    Wallpaper,
}

impl AppliedStep {
    fn label(self) -> &'static str {
        match self {
            Self::Config => "config",
            Self::TopBarModules => "topbar modules",
            Self::Autostart => "autostart",
            Self::DesktopContextMenu => "desktop context menu",
            Self::WindowsTaskbar => "windows taskbar",
            Self::PowerMode => "power mode",
            Self::ScreenTimeout => "screen timeout",
            Self::SleepTimeout => "sleep timeout",
            Self::SaverThreshold => "battery saver threshold",
            Self::Wallpaper => "wallpaper",
        }
    }

    fn execute(
        self,
        prev_snap: &SettingsSnapshot,
        snap: &SettingsSnapshot,
        backend: &mut dyn ApplyBackend,
    ) -> Result<(), String> {
        match self {
            Self::Config => backend.save_config(&snap.config),
            Self::TopBarModules => backend.save_topbar_modules(&snap.topbar_modules),
            Self::Autostart => backend.set_autostart(snap.system.autostart_enabled),
            Self::DesktopContextMenu => {
                backend.set_desktop_context_menu(snap.system.desktop_context_menu_enabled)
            }
            Self::WindowsTaskbar => backend
                .apply_windows_taskbar(&prev_snap.system.win_taskbar, &snap.system.win_taskbar),
            Self::PowerMode => backend.set_power_mode(snap.system.power_mode),
            Self::ScreenTimeout => backend.set_screen_timeout_dc(snap.system.screen_timeout_dc_min),
            Self::SleepTimeout => backend.set_sleep_timeout_dc(snap.system.sleep_timeout_dc_min),
            Self::SaverThreshold => {
                backend.set_battery_saver_threshold(snap.system.battery_saver_threshold)
            }
            Self::Wallpaper => {
                backend.apply_wallpaper(&prev_snap.config.wallpaper, &snap.config.wallpaper)
            }
        }
    }

    fn copy_field(self, from: &SettingsSnapshot, to: &mut SettingsSnapshot) {
        match self {
            Self::Config => to.config = from.config.clone(),
            Self::TopBarModules => to.topbar_modules = from.topbar_modules.clone(),
            Self::Autostart => to.system.autostart_enabled = from.system.autostart_enabled,
            Self::DesktopContextMenu => {
                to.system.desktop_context_menu_enabled = from.system.desktop_context_menu_enabled
            }
            Self::WindowsTaskbar => to.system.win_taskbar = from.system.win_taskbar,
            Self::PowerMode => to.system.power_mode = from.system.power_mode,
            Self::ScreenTimeout => {
                to.system.screen_timeout_dc_min = from.system.screen_timeout_dc_min
            }
            Self::SleepTimeout => to.system.sleep_timeout_dc_min = from.system.sleep_timeout_dc_min,
            Self::SaverThreshold => {
                to.system.battery_saver_threshold = from.system.battery_saver_threshold
            }
            // Its fields are part of `config`.
            Self::Wallpaper => {}
        }
    }
}

fn wallpaper_look_changed(old: &WallpaperConfig, new: &WallpaperConfig) -> bool {
    old.mode != new.mode
        || old.fit != new.fit
        || old.dim_pct != new.dim_pct
        || old.blur_pct != new.blur_pct
}

/// Whether Apply Changes has to send the wallpaper to Windows again.
pub fn wallpaper_picture_changed(old: &WallpaperConfig, new: &WallpaperConfig) -> bool {
    if new.mode == WallpaperMode::SolidColor {
        return old.mode != new.mode || old.solid_color != new.solid_color;
    }
    wallpaper_look_changed(old, new)
        || old.active_wallpaper != new.active_wallpaper
        || old.per_monitor_wallpapers != new.per_monitor_wallpapers
}

/// The pictures to send, in order: `None` is all screens, then the screens with their own one.
pub fn wallpaper_targets(
    old: &WallpaperConfig,
    new: &WallpaperConfig,
) -> Vec<(String, Option<String>)> {
    let all = wallpaper_look_changed(old, new)
        || old.active_wallpaper != new.active_wallpaper
        || old
            .per_monitor_wallpapers
            .keys()
            .any(|id| !new.per_monitor_wallpapers.contains_key(id));
    let mut targets = Vec::new();
    if all {
        targets.push((new.active_wallpaper.clone(), None));
    }
    for (id, path) in &new.per_monitor_wallpapers {
        if all || old.per_monitor_wallpapers.get(id) != Some(path) {
            targets.push((path.clone(), Some(id.clone())));
        }
    }
    targets
}

/// What the user chose, or what reached Windows, written back into the config.
#[derive(Debug, Clone, Default)]
pub struct WallpaperChoice {
    pub picture: Option<String>,
    /// `None` is all screens.
    pub monitor: Option<String>,
    /// Fit, dimming and blur the picture was sent with.
    pub look: Option<(WallpaperFit, u8, u8)>,
    pub solid: Option<[u8; 3]>,
}

impl WallpaperChoice {
    pub fn record(&self, wp: &mut WallpaperConfig) {
        if let Some(rgb) = self.solid {
            wp.mode = WallpaperMode::SolidColor;
            wp.solid_color = rgb;
            return;
        }
        let Some(picture) = self.picture.clone() else {
            return;
        };
        if wp.mode == WallpaperMode::SolidColor {
            wp.mode = WallpaperMode::Picture;
        }
        match self.monitor.clone() {
            Some(id) => {
                wp.per_monitor_wallpapers.insert(id, picture);
            }
            None => {
                wp.active_wallpaper = picture;
                wp.per_monitor_wallpapers.clear();
            }
        }
        if let Some((fit, dim, blur)) = self.look {
            wp.fit = fit;
            wp.dim_pct = dim;
            wp.blur_pct = blur;
        }
    }
}

/// Validates the target draft and executes changed domains in order with reverse rollback
/// if any intermediate step fails.
pub fn execute_apply_transaction<B: ApplyBackend>(
    payload: &ApplyPayload,
    backend: &mut B,
) -> ApplyWorkerResult {
    if let Err(msg) = validate_draft(&payload.target) {
        return ApplyWorkerResult {
            applied_snapshot: payload.committed.clone(),
            diff: ConfigChangeSet::default(),
            autostart_changed: false,
            desktop_ctx_changed: false,
            error: Some(format!("validation: {msg}")),
        };
    }

    let mut plan: Vec<AppliedStep> = Vec::new();
    if payload.target.config != payload.committed.config {
        plan.push(AppliedStep::Config);
    }
    if payload.target.topbar_modules != payload.committed.topbar_modules {
        plan.push(AppliedStep::TopBarModules);
    }
    if payload.autostart_changed {
        plan.push(AppliedStep::Autostart);
    }
    if payload.desktop_ctx_changed {
        plan.push(AppliedStep::DesktopContextMenu);
    }
    if payload.win_taskbar_changed {
        plan.push(AppliedStep::WindowsTaskbar);
    }
    if payload.power_mode_changed {
        plan.push(AppliedStep::PowerMode);
    }
    if payload.screen_timeout_changed {
        plan.push(AppliedStep::ScreenTimeout);
    }
    if payload.sleep_timeout_changed {
        plan.push(AppliedStep::SleepTimeout);
    }
    if payload.saver_threshold_changed {
        plan.push(AppliedStep::SaverThreshold);
    }
    // Last: a picture cannot be taken back reliably, so nothing may fail after it.
    if payload.wallpaper_changed {
        plan.push(AppliedStep::Wallpaper);
    }

    let mut applied_snapshot = payload.committed.clone();
    let mut completed: Vec<AppliedStep> = Vec::new();
    let mut failure: Option<(AppliedStep, String)> = None;

    for step in plan {
        match step.execute(&payload.committed, &payload.target, backend) {
            Ok(()) => {
                step.copy_field(&payload.target, &mut applied_snapshot);
                completed.push(step);
            }
            Err(err) => {
                failure = Some((step, err));
                break;
            }
        }
    }

    let mut error_msg: Option<String> = None;
    if let Some((failed_step, err)) = failure {
        let mut rollback_errors: Vec<String> = Vec::new();
        for prev in completed.into_iter().rev() {
            match prev.execute(&payload.target, &payload.committed, backend) {
                Ok(()) => prev.copy_field(&payload.committed, &mut applied_snapshot),
                Err(rb_err) => {
                    rollback_errors.push(format!("rollback failed for {}: {rb_err}", prev.label()));
                }
            }
        }
        error_msg = Some(if rollback_errors.is_empty() {
            format!("{}: {err} (rolled back)", failed_step.label())
        } else {
            format!(
                "{}: {err}; {}",
                failed_step.label(),
                rollback_errors.join("; ")
            )
        });
    }

    let mut applied_diff = payload.committed.config.diff(&applied_snapshot.config);
    if payload.committed.topbar_modules != applied_snapshot.topbar_modules {
        applied_diff.topbar_modules = true;
    }
    ApplyWorkerResult {
        autostart_changed: payload.committed.system.autostart_enabled
            != applied_snapshot.system.autostart_enabled,
        desktop_ctx_changed: payload.committed.system.desktop_context_menu_enabled
            != applied_snapshot.system.desktop_context_menu_enabled,
        applied_snapshot,
        diff: applied_diff,
        error: error_msg,
    }
}

pub struct SettingsDraftManager {
    pub committed: SettingsSnapshot,
    pub apply_state: ApplyBarState,
    pub last_error: Option<String>,
    pub review_open: bool,
    pub close_confirm_open: bool,
    pub pending_close_after_apply: bool,
}

impl SettingsDraftManager {
    pub fn new(committed: SettingsSnapshot) -> Self {
        Self {
            committed,
            apply_state: ApplyBarState::UpToDate,
            last_error: None,
            review_open: false,
            close_confirm_open: false,
            pending_close_after_apply: false,
        }
    }

    pub fn is_dirty(&self, draft: &SettingsSnapshot) -> bool {
        draft != &self.committed
    }

    pub fn compute_change_set(&self, draft: &SettingsSnapshot) -> ConfigChangeSet {
        let mut diff = self.committed.config.diff(&draft.config);
        if self.committed.topbar_modules != draft.topbar_modules {
            diff.topbar_modules = true;
        }
        diff
    }

    pub fn diff_items(&self, draft: &SettingsSnapshot, lang: UiLang) -> Vec<DraftChangeItem> {
        let mut items = Vec::new();
        let old_c = &self.committed.config;
        let new_c = &draft.config;
        let old_s = &self.committed.system;
        let new_s = &draft.system;

        let bat_old = bat_with_system(old_s);
        let bat_new = bat_with_system(new_s);

        let on_lbl = lang.t("common.on");
        let off_lbl = lang.t("common.off");
        let fmt_bool = |v: bool| -> String { if v { on_lbl } else { off_lbl }.to_string() };

        let push_bool = |items: &mut Vec<DraftChangeItem>,
                         tab: SettingsTab,
                         id: &'static str,
                         key: &'static str,
                         ov: bool,
                         nv: bool| {
            if ov != nv {
                items.push(DraftChangeItem {
                    tab,
                    setting_id: id,
                    label_key: key,
                    old_value: fmt_bool(ov),
                    new_value: fmt_bool(nv),
                    requires_restart: false,
                });
            }
        };

        let push_slider = |items: &mut Vec<DraftChangeItem>,
                           tab: SettingsTab,
                           id: &'static str,
                           key: &'static str,
                           kind: SliderKind,
                           diff_cond: bool| {
            if diff_cond {
                items.push(DraftChangeItem {
                    tab,
                    setting_id: id,
                    label_key: key,
                    old_value: kind.format_value(old_c, &bat_old, lang),
                    new_value: kind.format_value(new_c, &bat_new, lang),
                    requires_restart: false,
                });
            }
        };

        macro_rules! push_bool {
            ($tab:expr, $id:expr, $key:expr, $ov:expr, $nv:expr $(,)?) => {
                push_bool(&mut items, $tab, $id, $key, $ov, $nv)
            };
        }
        macro_rules! push_slider {
            ($tab:expr, $id:expr, $key:expr, $kind:expr, $cond:expr $(,)?) => {
                push_slider(&mut items, $tab, $id, $key, $kind, $cond)
            };
        }

        // General
        if old_c.general.language != new_c.general.language {
            items.push(DraftChangeItem {
                tab: SettingsTab::General,
                setting_id: "general.language",
                label_key: "common.language",
                old_value: fmt_lang_name(&old_c.general.language, lang),
                new_value: fmt_lang_name(&new_c.general.language, lang),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::General,
            "general.autostart",
            "common.autostart",
            old_s.autostart_enabled,
            new_s.autostart_enabled,
        );
        push_bool!(
            SettingsTab::General,
            "general.desktop_context_menu",
            "set.desktop_ctx_title",
            old_s.desktop_context_menu_enabled,
            new_s.desktop_context_menu_enabled,
        );
        push_bool!(
            SettingsTab::FootprintCleanup,
            "general.watchdog",
            "set.watchdog_title",
            old_c.general.enable_watchdog,
            new_c.general.enable_watchdog,
        );
        push_bool!(
            SettingsTab::General,
            "general.spotlight",
            "set.spotlight_title",
            old_c.general.spotlight_enabled,
            new_c.general.spotlight_enabled,
        );
        push_bool!(
            SettingsTab::General,
            "general.launchpad",
            "set.launchpad_title",
            old_c.general.launchpad_enabled,
            new_c.general.launchpad_enabled,
        );
        let screen = |s: Option<usize>| match s {
            Some(i) => format!("#{}", i + 1),
            None => lang.t("disp.auto").to_string(),
        };
        let middle = |c: SplitCenter| {
            lang.t(match c {
                SplitCenter::Left => "disp.left",
                SplitCenter::Right => "disp.right",
                SplitCenter::All => "monitor.all",
                SplitCenter::Seam => "disp.seam",
            })
            .to_string()
        };
        for (label_key, old_value, new_value) in [
            (
                "disp.left_part",
                screen(old_c.topbar.split_left),
                screen(new_c.topbar.split_left),
            ),
            (
                "disp.right_part",
                screen(old_c.topbar.split_right),
                screen(new_c.topbar.split_right),
            ),
            (
                "disp.middle",
                middle(old_c.topbar.split_center),
                middle(new_c.topbar.split_center),
            ),
        ] {
            if old_value != new_value {
                items.push(DraftChangeItem {
                    tab: SettingsTab::Displays,
                    setting_id: "general.displays",
                    label_key,
                    old_value,
                    new_value,
                    requires_restart: false,
                });
            }
        }
        let win_key = |c: &AppConfig| {
            c.general
                .win_key_opens_menu
                .then_some(c.general.win_key_target)
        };
        if win_key(old_c) != win_key(new_c) {
            let name = |c: &AppConfig| {
                match win_key(c) {
                    None => "Windows",
                    Some(WinKeyTarget::Start) => lang.t("start.title"),
                    Some(WinKeyTarget::Launchpad) => "Launchpad",
                    Some(WinKeyTarget::Menu) => lang.t("start.opt_menu"),
                }
                .to_string()
            };
            items.push(DraftChangeItem {
                tab: SettingsTab::General,
                setting_id: "general.win_key_menu",
                label_key: "start.win_key",
                old_value: name(old_c),
                new_value: name(new_c),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::General,
            "general.confirm_destructive",
            "set.confirm_destructive",
            old_c.general.confirm_destructive_actions,
            new_c.general.confirm_destructive_actions,
        );
        push_bool!(
            SettingsTab::General,
            "general.layout_assist",
            "set.layout_assist",
            old_c.general.layout_switch_assist,
            new_c.general.layout_switch_assist,
        );
        push_bool!(
            SettingsTab::General,
            "general.widgets_enabled",
            "set.widgets_enable",
            old_c.widgets.enabled,
            new_c.widgets.enabled,
        );
        push_bool!(
            SettingsTab::General,
            "general.widgets_locked",
            "widgets.lock_positions",
            old_c.widgets.locked,
            new_c.widgets.locked,
        );
        push_bool!(
            SettingsTab::General,
            "general.widgets_hide_fs",
            "widgets.hide_fullscreen",
            old_c.widgets.hide_in_fullscreen,
            new_c.widgets.hide_in_fullscreen,
        );

        // Dock
        push_bool!(
            SettingsTab::Dock,
            "win_tb.auto_hide",
            "win_tb.auto_hide",
            old_s.win_taskbar.auto_hide,
            new_s.win_taskbar.auto_hide,
        );
        if old_s.win_taskbar.alignment_center != new_s.win_taskbar.alignment_center {
            items.push(DraftChangeItem {
                tab: SettingsTab::Dock,
                setting_id: "win_tb.alignment",
                label_key: "win_tb.alignment",
                old_value: lang
                    .t(if old_s.win_taskbar.alignment_center {
                        "win_tb.align_center"
                    } else {
                        "win_tb.align_left"
                    })
                    .to_string(),
                new_value: lang
                    .t(if new_s.win_taskbar.alignment_center {
                        "win_tb.align_center"
                    } else {
                        "win_tb.align_left"
                    })
                    .to_string(),
                requires_restart: false,
            });
        }
        if old_s.win_taskbar.search_mode != new_s.win_taskbar.search_mode {
            let sm_lbl = |m: u32| {
                lang.t(match m {
                    0 => "win_tb.search_hide",
                    2 => "win_tb.search_box",
                    _ => "win_tb.search_icon",
                })
                .to_string()
            };
            items.push(DraftChangeItem {
                tab: SettingsTab::Dock,
                setting_id: "win_tb.search",
                label_key: "win_tb.search",
                old_value: sm_lbl(old_s.win_taskbar.search_mode),
                new_value: sm_lbl(new_s.win_taskbar.search_mode),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::Dock,
            "win_tb.task_view",
            "win_tb.task_view",
            old_s.win_taskbar.show_task_view,
            new_s.win_taskbar.show_task_view,
        );
        push_bool!(
            SettingsTab::Dock,
            "win_tb.widgets",
            "win_tb.widgets",
            old_s.win_taskbar.show_widgets,
            new_s.win_taskbar.show_widgets,
        );
        push_bool!(
            SettingsTab::Dock,
            "win_tb.small_icons",
            "win_tb.small_icons",
            old_s.win_taskbar.small_icons,
            new_s.win_taskbar.small_icons,
        );
        push_bool!(
            SettingsTab::Dock,
            "win_tb.badges",
            "win_tb.badges",
            old_s.win_taskbar.show_badges,
            new_s.win_taskbar.show_badges,
        );
        push_slider!(
            SettingsTab::Dock,
            "dock.icon_size",
            "dock_cfg.icon_size",
            SliderKind::DockIconSize,
            old_c.dock.icon_size != new_c.dock.icon_size,
        );
        push_slider!(
            SettingsTab::Dock,
            "dock.max_icon_size",
            "dock_cfg.magnification",
            SliderKind::DockMaxIconSize,
            old_c.dock.max_icon_size != new_c.dock.max_icon_size,
        );
        push_slider!(
            SettingsTab::Dock,
            "dock.mag_range",
            "dock_cfg.mag_radius",
            SliderKind::DockMagnifyRange,
            old_c.dock.magnification_range != new_c.dock.magnification_range,
        );
        push_slider!(
            SettingsTab::Dock,
            "dock.spacing",
            "dock_cfg.spacing",
            SliderKind::DockIconSpacing,
            old_c.dock.icon_spacing != new_c.dock.icon_spacing,
        );
        push_slider!(
            SettingsTab::Dock,
            "dock.slide_speed",
            "dock_cfg.slide_speed",
            SliderKind::DockSlideSpeed,
            old_c.dock.slide_speed != new_c.dock.slide_speed,
        );
        push_slider!(
            SettingsTab::Dock,
            "dock.auto_hide_delay",
            "dock_cfg.hide_delay",
            SliderKind::DockAutoHideDelay,
            old_c.dock.auto_hide_delay_ms != new_c.dock.auto_hide_delay_ms,
        );
        push_slider!(
            SettingsTab::Dock,
            "dock.reveal_delay",
            "dock_cfg.reveal_delay",
            SliderKind::DockRevealDelay,
            old_c.dock.reveal_delay_ms != new_c.dock.reveal_delay_ms,
        );
        push_slider!(
            SettingsTab::Dock,
            "dock.reveal_width",
            "dock_cfg.reveal_width",
            SliderKind::DockRevealWidth,
            old_c.dock.reveal_width_percent != new_c.dock.reveal_width_percent,
        );
        push_bool!(
            SettingsTab::Dock,
            "dock.enable",
            "dock_cfg.enable",
            old_c.dock.enabled,
            new_c.dock.enabled,
        );
        push_bool!(
            SettingsTab::Dock,
            "dock.auto_hide",
            "dock_cfg.auto_hide",
            old_c.dock.auto_hide,
            new_c.dock.auto_hide,
        );
        push_bool!(
            SettingsTab::Dock,
            "dock.auto_hide_max",
            "dock_cfg.hide_maximized",
            old_c.dock.auto_hide_maximized,
            new_c.dock.auto_hide_maximized,
        );
        push_bool!(
            SettingsTab::Dock,
            "dock.always_desktop",
            "dock_cfg.show_desktop",
            old_c.dock.always_show_on_desktop,
            new_c.dock.always_show_on_desktop,
        );
        push_bool!(
            SettingsTab::Dock,
            "dock.reserve_work_area",
            "dock_cfg.reserve_work_area",
            old_c.dock.reserve_work_area,
            new_c.dock.reserve_work_area,
        );
        push_bool!(
            SettingsTab::Dock,
            "dock.hide_taskbar",
            "dock.hide_taskbar",
            old_c.dock.hide_windows_taskbar,
            new_c.dock.hide_windows_taskbar,
        );
        push_bool!(
            SettingsTab::Dock,
            "dock.auto_hide_fs",
            "dock_cfg.hide_fullscreen",
            old_c.dock.auto_hide_fullscreen,
            new_c.dock.auto_hide_fullscreen,
        );
        push_bool!(
            SettingsTab::Dock,
            "dock.start_btn",
            "dock_cfg.start_btn",
            old_c.dock.show_start_button,
            new_c.dock.show_start_button,
        );
        push_bool!(
            SettingsTab::Dock,
            "dock.launchpad_btn",
            "dock_cfg.launchpad_btn",
            old_c.dock.show_launchpad_button,
            new_c.dock.show_launchpad_button,
        );
        push_bool!(
            SettingsTab::Dock,
            "dock.search_btn",
            "dock_cfg.search_btn",
            old_c.dock.show_search_button,
            new_c.dock.show_search_button,
        );
        push_bool!(
            SettingsTab::StartMenu,
            "start_menu.show_recent",
            "set.start_menu_show_recent_title",
            old_c.start_menu.show_recent,
            new_c.start_menu.show_recent,
        );
        push_bool!(
            SettingsTab::StartMenu,
            "start_menu.always_show_dock",
            "set.start_menu_dock_open_title",
            old_c.start_menu.always_show_dock,
            new_c.start_menu.always_show_dock,
        );
        push_bool!(
            SettingsTab::StartMenu,
            "start_menu.size_locked",
            "set.start_menu_size_lock_title",
            old_c.start_menu.size_locked,
            new_c.start_menu.size_locked,
        );
        if old_c.start_menu.monitor_mode != new_c.start_menu.monitor_mode
            || old_c.start_menu.monitor_index != new_c.start_menu.monitor_index
        {
            items.push(DraftChangeItem {
                tab: SettingsTab::Displays,
                setting_id: "start_menu.monitor",
                label_key: "set.start_menu_monitor_title",
                old_value: fmt_start_menu_monitor(
                    old_c.start_menu.monitor_mode,
                    old_c.start_menu.monitor_index,
                    lang,
                ),
                new_value: fmt_start_menu_monitor(
                    new_c.start_menu.monitor_mode,
                    new_c.start_menu.monitor_index,
                    lang,
                ),
                requires_restart: false,
            });
        }
        if old_c.dock.monitor_mode != new_c.dock.monitor_mode
            || old_c.dock.monitor_index != new_c.dock.monitor_index
        {
            items.push(DraftChangeItem {
                tab: SettingsTab::Displays,
                setting_id: "dock.monitor",
                label_key: "dock_cfg.monitor",
                old_value: fmt_dock_monitor(
                    old_c.dock.monitor_mode,
                    old_c.dock.monitor_index,
                    lang,
                ),
                new_value: fmt_dock_monitor(
                    new_c.dock.monitor_mode,
                    new_c.dock.monitor_index,
                    lang,
                ),
                requires_restart: false,
            });
        }
        if old_c.dock.cursor_glint != new_c.dock.cursor_glint {
            items.push(DraftChangeItem {
                tab: SettingsTab::Dock,
                setting_id: "dock.glint",
                label_key: "dock.glint_title",
                old_value: fmt_dock_glint(old_c.dock.cursor_glint, lang),
                new_value: fmt_dock_glint(new_c.dock.cursor_glint, lang),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::Dock,
            "dock.cal_minimized",
            "dock_cfg.cal_minimized",
            old_c.dock.show_minimized_windows,
            new_c.dock.show_minimized_windows,
        );

        // Previews
        push_bool!(
            SettingsTab::Previews,
            "prev.enabled",
            "prev.dwm_title",
            old_c.dock.show_window_previews,
            new_c.dock.show_window_previews,
        );
        push_bool!(
            SettingsTab::Previews,
            "prev.compact",
            "prev.compact",
            old_c.dock.preview_compact_mode,
            new_c.dock.preview_compact_mode,
        );
        push_bool!(
            SettingsTab::Previews,
            "prev.media",
            "prev.media_controls",
            old_c.dock.preview_media_controls,
            new_c.dock.preview_media_controls,
        );
        push_slider!(
            SettingsTab::Previews,
            "prev.hover_delay",
            "prev.hover_delay",
            SliderKind::PreviewShowDelay,
            old_c.dock.preview_show_delay_ms != new_c.dock.preview_show_delay_ms,
        );
        push_slider!(
            SettingsTab::Previews,
            "prev.card_width",
            "prev.card_width",
            SliderKind::PreviewCardSize,
            old_c.dock.preview_card_size != new_c.dock.preview_card_size,
        );
        push_slider!(
            SettingsTab::Previews,
            "prev.max_cards",
            "prev.max_cards",
            SliderKind::PreviewMaxVisible,
            old_c.dock.preview_max_visible != new_c.dock.preview_max_visible,
        );
        push_slider!(
            SettingsTab::Previews,
            "prev.hide_delay",
            "prev.hide_delay",
            SliderKind::PreviewHideDelay,
            old_c.dock.preview_hide_delay_ms != new_c.dock.preview_hide_delay_ms,
        );

        // TopBar & Modules
        if self.committed.topbar_modules != draft.topbar_modules {
            let changed_mods =
                count_changed_modules(&self.committed.topbar_modules, &draft.topbar_modules);
            items.push(DraftChangeItem {
                tab: SettingsTab::TopBar,
                setting_id: "topbar.modules",
                label_key: "topbar.modules_title",
                old_value: format!("{} modules", self.committed.topbar_modules.modules.len()),
                new_value: format!("{changed_mods} updated"),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::TopBar,
            "topbar.enable",
            "tb_cfg.enable",
            old_c.topbar.enabled,
            new_c.topbar.enabled,
        );
        push_bool!(
            SettingsTab::TopBar,
            "topbar.corner_strip",
            "tb_cfg.corner_strip",
            old_c.topbar.show_desktop_strip,
            new_c.topbar.show_desktop_strip,
        );
        push_bool!(
            SettingsTab::TopBar,
            "topbar.cursor_light",
            "tb_cfg.cursor_light",
            old_c.topbar.cursor_light,
            new_c.topbar.cursor_light,
        );
        push_bool!(
            SettingsTab::TopBar,
            "topbar.adaptive_color",
            "tb_cfg.adaptive_color",
            old_c.topbar.adaptive_color,
            new_c.topbar.adaptive_color,
        );
        push_bool!(
            SettingsTab::TopBar,
            "topbar.adaptive_solid",
            "tb_cfg.adaptive_solid",
            old_c.topbar.adaptive_disable_glass,
            new_c.topbar.adaptive_disable_glass,
        );
        push_bool!(
            SettingsTab::TopBar,
            "topbar.adaptive_preserve_bright_dark",
            "tb_cfg.adaptive_preserve_bright_dark",
            old_c.topbar.adaptive_preserve_bright_dark,
            new_c.topbar.adaptive_preserve_bright_dark,
        );
        push_bool!(
            SettingsTab::TopBar,
            "topbar.reserve_workarea",
            "tb_cfg.reserve_workarea",
            old_c.topbar.reserve_work_area,
            new_c.topbar.reserve_work_area,
        );
        push_bool!(
            SettingsTab::TopBar,
            "topbar.clock_centered",
            "tb_cfg.center_clock",
            old_c.topbar.clock_centered,
            new_c.topbar.clock_centered,
        );
        push_bool!(
            SettingsTab::TopBar,
            "topbar.clock_24h",
            "clock.24h",
            old_c.topbar.clock_24h,
            new_c.topbar.clock_24h,
        );
        push_bool!(
            SettingsTab::TopBar,
            "topbar.clock_seconds",
            "clock.seconds",
            old_c.topbar.clock_show_seconds,
            new_c.topbar.clock_show_seconds,
        );
        push_bool!(
            SettingsTab::TopBar,
            "topbar.clock_date",
            "clock.show_date",
            old_c.topbar.clock_show_date,
            new_c.topbar.clock_show_date,
        );
        if old_c.topbar.clock_date_style != new_c.topbar.clock_date_style {
            // Each choice is named by what the bar shows for it.
            let sample = |style| {
                glass_win_shell::LocalDateTime::now().format_topbar_configured(
                    lang,
                    true,
                    false,
                    Some(style),
                )
            };
            items.push(DraftChangeItem {
                tab: SettingsTab::TopBar,
                setting_id: "topbar.clock_date_style",
                label_key: "clock.date_format",
                old_value: sample(old_c.topbar.clock_date_style),
                new_value: sample(new_c.topbar.clock_date_style),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::TopBar,
            "topbar.global_menu",
            "tb_cfg.global_menu",
            old_c.topbar.show_global_menu,
            new_c.topbar.show_global_menu,
        );
        push_bool!(
            SettingsTab::Island,
            "island.enable",
            "island.enable",
            old_c.topbar.glass_island_enabled,
            new_c.topbar.glass_island_enabled,
        );
        if old_c.topbar.glass_island.mode != new_c.topbar.glass_island.mode {
            let fmt_mode = |m: GlassIslandMode| match m {
                GlassIslandMode::TopBarNotch => lang.t("island.mode_notch"),
                GlassIslandMode::StandaloneTop => lang.t("island.mode_standalone_top"),
                GlassIslandMode::StandaloneBottom => lang.t("island.mode_standalone_bottom"),
            };
            items.push(DraftChangeItem {
                tab: SettingsTab::Island,
                setting_id: "island.mode",
                label_key: "island.mode",
                old_value: fmt_mode(old_c.topbar.glass_island.mode).to_string(),
                new_value: fmt_mode(new_c.topbar.glass_island.mode).to_string(),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::Island,
            "island.click_only",
            "island.click_only",
            old_c.topbar.glass_island.click_only_expand,
            new_c.topbar.glass_island.click_only_expand,
        );
        push_slider!(
            SettingsTab::Island,
            "island.offset_y",
            "island.offset_y",
            SliderKind::IslandStandaloneOffsetY,
            old_c.topbar.glass_island.standalone_offset_y
                != new_c.topbar.glass_island.standalone_offset_y,
        );
        push_slider!(
            SettingsTab::Island,
            "island.scale",
            "island.scale",
            SliderKind::IslandStandaloneScale,
            old_c.topbar.glass_island.standalone_scale
                != new_c.topbar.glass_island.standalone_scale,
        );
        push_bool!(
            SettingsTab::Island,
            "island.show_media",
            "island.show_media",
            old_c.topbar.glass_island.show_media,
            new_c.topbar.glass_island.show_media,
        );
        push_bool!(
            SettingsTab::Island,
            "island.show_notifs",
            "island.show_notifs",
            old_c.topbar.glass_island.show_notifications,
            new_c.topbar.glass_island.show_notifications,
        );
        push_bool!(
            SettingsTab::Island,
            "island.show_layout",
            "island.show_layout",
            old_c.topbar.glass_island.show_layout_flash,
            new_c.topbar.glass_island.show_layout_flash,
        );
        push_bool!(
            SettingsTab::Island,
            "island.show_timers",
            "island.show_timers",
            old_c.topbar.glass_island.show_timers,
            new_c.topbar.glass_island.show_timers,
        );
        push_bool!(
            SettingsTab::Island,
            "island.show_privacy",
            "island.show_privacy",
            old_c.topbar.glass_island.show_camera_mic,
            new_c.topbar.glass_island.show_camera_mic,
        );
        push_bool!(
            SettingsTab::Island,
            "island.show_transfers",
            "island.show_transfers",
            old_c.topbar.glass_island.show_transfers,
            new_c.topbar.glass_island.show_transfers,
        );
        push_bool!(
            SettingsTab::Island,
            "island.show_devices",
            "island.show_devices",
            old_c.topbar.glass_island.show_devices,
            new_c.topbar.glass_island.show_devices,
        );
        push_bool!(
            SettingsTab::Island,
            "island.show_shelf",
            "island.show_shelf",
            old_c.topbar.glass_island.show_shelf,
            new_c.topbar.glass_island.show_shelf,
        );
        push_bool!(
            SettingsTab::Music,
            "media.lyrics",
            "media.lyrics",
            old_c.media.lyrics_enabled,
            new_c.media.lyrics_enabled,
        );
        push_bool!(
            SettingsTab::Music,
            "media.lyrics_words",
            "media.lyrics_words",
            old_c.media.lyrics_words,
            new_c.media.lyrics_words,
        );
        push_slider!(
            SettingsTab::Music,
            "media.lyrics_offset",
            "media.lyrics_offset",
            SliderKind::LyricsOffset,
            old_c.media.lyrics_offset_ms != new_c.media.lyrics_offset_ms,
        );
        push_bool!(
            SettingsTab::Music,
            "media.player_viz",
            "media.player_viz",
            old_c.media.visualizer_in_player,
            new_c.media.visualizer_in_player,
        );
        push_bool!(
            SettingsTab::Music,
            "media.viz_topbar",
            "media.viz_topbar",
            old_c.media.visualizer_in_topbar,
            new_c.media.visualizer_in_topbar,
        );
        push_bool!(
            SettingsTab::Music,
            "media.viz_island",
            "media.viz_island",
            old_c.media.visualizer_in_island,
            new_c.media.visualizer_in_island,
        );
        push_bool!(
            SettingsTab::Music,
            "media.viz_widget",
            "media.viz_widget",
            old_c.media.visualizer_in_widget,
            new_c.media.visualizer_in_widget,
        );
        push_bool!(
            SettingsTab::Music,
            "media.viz_banner",
            "media.viz_banner",
            old_c.media.visualizer_in_banner,
            new_c.media.visualizer_in_banner,
        );
        push_bool!(
            SettingsTab::Music,
            "media.visualizer_beat_border",
            "media.visualizer_beat_border",
            old_c.media.visualizer_beat_border,
            new_c.media.visualizer_beat_border,
        );
        push_bool!(
            SettingsTab::Music,
            "media.beat_glow_island",
            "media.beat_glow_island",
            old_c.media.beat_border_in_island,
            new_c.media.beat_border_in_island,
        );
        push_bool!(
            SettingsTab::Music,
            "media.beat_glow_widget",
            "media.beat_glow_widget",
            old_c.media.beat_border_in_widget,
            new_c.media.beat_border_in_widget,
        );
        let palette = |p: VisualizerPalette| {
            lang.t(match p {
                VisualizerPalette::AlbumArt => "app.viz_palette_album",
                VisualizerPalette::Accent => "app.viz_palette_accent",
                VisualizerPalette::CustomDuo => "app.viz_palette_duo",
            })
            .to_string()
        };
        if old_c.media.visualizer_palette != new_c.media.visualizer_palette {
            items.push(DraftChangeItem {
                tab: SettingsTab::Music,
                setting_id: "app.viz_palette",
                label_key: "app.viz_palette_title",
                old_value: palette(old_c.media.visualizer_palette),
                new_value: palette(new_c.media.visualizer_palette),
                requires_restart: false,
            });
        }
        if old_c.media.beat_rim_intensity != new_c.media.beat_rim_intensity {
            items.push(DraftChangeItem {
                tab: SettingsTab::Music,
                setting_id: "media.beat_rim_intensity",
                label_key: "media.beat_rim_intensity",
                old_value: format!("{:?}", old_c.media.beat_rim_intensity),
                new_value: format!("{:?}", new_c.media.beat_rim_intensity),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::Music,
            "dock.visualizer_beat_border",
            "media.beat_glow_dock",
            old_c.dock.visualizer_beat_border,
            new_c.dock.visualizer_beat_border,
        );
        push_bool!(
            SettingsTab::TopBar,
            "topbar.weather_enabled",
            "tb_cfg.weather_title",
            old_c.topbar.weather.enabled,
            new_c.topbar.weather.enabled,
        );
        if old_c.topbar.monitor_mode != new_c.topbar.monitor_mode
            || old_c.topbar.monitor_index != new_c.topbar.monitor_index
        {
            items.push(DraftChangeItem {
                tab: SettingsTab::Displays,
                setting_id: "topbar.monitor",
                label_key: "tb_cfg.monitor",
                old_value: fmt_topbar_monitor(
                    old_c.topbar.monitor_mode,
                    old_c.topbar.monitor_index,
                    lang,
                ),
                new_value: fmt_topbar_monitor(
                    new_c.topbar.monitor_mode,
                    new_c.topbar.monitor_index,
                    lang,
                ),
                requires_restart: false,
            });
        }
        push_slider!(
            SettingsTab::TopBar,
            "topbar.height",
            "tb_cfg.height",
            SliderKind::TopBarHeight,
            old_c.topbar.height != new_c.topbar.height,
        );
        let usable_key = current_usable_width_key(new_c);
        let old_usable = old_c.topbar.usable_widths.get(&usable_key);
        let new_usable = new_c.topbar.usable_widths.get(&usable_key);
        let old_usable_enabled = old_usable.is_some_and(|e| e.enabled);
        let new_usable_enabled = new_usable.is_some_and(|e| e.enabled);
        let old_usable_width = old_usable
            .map(|e| e.width)
            .unwrap_or(glass_core::TOPBAR_USABLE_WIDTH_DEFAULT);
        let new_usable_width = new_usable
            .map(|e| e.width)
            .unwrap_or(glass_core::TOPBAR_USABLE_WIDTH_DEFAULT);
        if old_usable_enabled != new_usable_enabled {
            let fmt = |enabled: bool, width: f32| {
                if enabled {
                    format!("{:.0} px", width)
                } else {
                    "—".to_string()
                }
            };
            items.push(DraftChangeItem {
                tab: SettingsTab::TopBar,
                setting_id: "topbar.usable_width",
                label_key: "tb_cfg.usable_width",
                old_value: fmt(old_usable_enabled, old_usable_width),
                new_value: fmt(new_usable_enabled, new_usable_width),
                requires_restart: false,
            });
        } else if new_usable_enabled && (old_usable_width - new_usable_width).abs() > 0.01 {
            items.push(DraftChangeItem {
                tab: SettingsTab::TopBar,
                setting_id: "topbar.usable_width_value",
                label_key: "tb_cfg.usable_width_value",
                old_value: format!("{:.0} px", old_usable_width),
                new_value: format!("{:.0} px", new_usable_width),
                requires_restart: false,
            });
        }

        // Appearance
        let old_tm = old_c.theme.resolved_mode();
        let new_tm = new_c.theme.resolved_mode();
        if old_tm != new_tm {
            items.push(DraftChangeItem {
                tab: SettingsTab::Appearance,
                setting_id: "app.theme_mode",
                label_key: "app_cfg.theme_mode",
                old_value: fmt_theme_mode(old_tm, lang),
                new_value: fmt_theme_mode(new_tm, lang),
                requires_restart: false,
            });
        } else if old_c.theme.dark_mode != new_c.theme.dark_mode {
            items.push(DraftChangeItem {
                tab: SettingsTab::Appearance,
                setting_id: "app.theme_mode",
                label_key: "app_cfg.theme_mode",
                old_value: fmt_theme_mode(
                    if old_c.theme.dark_mode {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    },
                    lang,
                ),
                new_value: fmt_theme_mode(
                    if new_c.theme.dark_mode {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    },
                    lang,
                ),
                requires_restart: false,
            });
        }
        if old_c.theme.accent_color != new_c.theme.accent_color {
            items.push(DraftChangeItem {
                tab: SettingsTab::Appearance,
                setting_id: "app.accent_color",
                label_key: "app_cfg.accent_color",
                old_value: fmt_rgba_hex(old_c.theme.accent_color),
                new_value: fmt_rgba_hex(new_c.theme.accent_color),
                requires_restart: false,
            });
        }
        if old_c.theme.ui_density != new_c.theme.ui_density {
            items.push(DraftChangeItem {
                tab: SettingsTab::Appearance,
                setting_id: "app.density",
                label_key: "app_cfg.density",
                old_value: fmt_density(old_c.theme.ui_density, lang),
                new_value: fmt_density(new_c.theme.ui_density, lang),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::Appearance,
            "app.blur",
            "app_cfg.blur",
            old_c
                .theme
                .blur_choice(glass_core::PerformanceProfile::current()),
            new_c
                .theme
                .blur_choice(glass_core::PerformanceProfile::current()),
        );
        push_slider!(
            SettingsTab::Appearance,
            "app.opacity",
            "app_cfg.opacity",
            SliderKind::GlassOpacity,
            old_c.theme.glass_opacity != new_c.theme.glass_opacity,
        );
        push_slider!(
            SettingsTab::Appearance,
            "app.radius_scale",
            "app_cfg.radius_scale",
            SliderKind::RadiusScale,
            old_c.theme.effective_radius_scale() != new_c.theme.effective_radius_scale(),
        );
        push_bool!(
            SettingsTab::Appearance,
            "app.dock_sync_radius",
            "app_cfg.dock_sync_radius",
            old_c.theme.dock_sync_radius,
            new_c.theme.dock_sync_radius,
        );
        push_slider!(
            SettingsTab::Appearance,
            "app.corner_radius",
            "app_cfg.corner_radius",
            SliderKind::DockCornerRadius,
            old_c.dock.corner_radius != new_c.dock.corner_radius,
        );
        push_slider!(
            SettingsTab::Appearance,
            "app.text_scale",
            "app_cfg.text_scale",
            SliderKind::TextScale,
            old_c.theme.text_scale != new_c.theme.text_scale,
        );
        // Animations
        push_bool!(
            SettingsTab::Animations,
            "anim.enabled",
            "anim.enable",
            old_c.animations.enabled,
            new_c.animations.enabled,
        );
        push_bool!(
            SettingsTab::Animations,
            "anim.reduced_motion",
            "anim.reduced_motion",
            old_c.animations.reduced_motion,
            new_c.animations.reduced_motion,
        );
        push_bool!(
            SettingsTab::Animations,
            "anim.respect_os",
            "anim.respect_os",
            old_c.animations.respect_os_reduced_motion,
            new_c.animations.respect_os_reduced_motion,
        );
        push_bool!(
            SettingsTab::Animations,
            "anim.haptics",
            "anim.haptics",
            old_c.general.haptics_enabled,
            new_c.general.haptics_enabled,
        );
        push_slider!(
            SettingsTab::Animations,
            "anim.speed",
            "anim.speed",
            SliderKind::AnimIntensity,
            old_c.animations.intensity != new_c.animations.intensity,
        );
        push_bool!(
            SettingsTab::Animations,
            "anim.cursor_blur",
            "anim.cursor_blur",
            old_c.animations.cursor_blur,
            new_c.animations.cursor_blur,
        );
        push_slider!(
            SettingsTab::Animations,
            "anim.cursor_blur_length",
            "anim.cursor_blur_length",
            SliderKind::CursorBlurLength,
            old_c.animations.cursor_blur_length_ms != new_c.animations.cursor_blur_length_ms,
        );
        push_slider!(
            SettingsTab::Animations,
            "anim.cursor_blur_strength",
            "anim.cursor_blur_strength",
            SliderKind::CursorBlurStrength,
            old_c.animations.cursor_blur_strength_pct != new_c.animations.cursor_blur_strength_pct,
        );
        push_slider!(
            SettingsTab::Animations,
            "anim.cursor_blur_min_speed",
            "anim.cursor_blur_min_speed",
            SliderKind::CursorBlurMinSpeed,
            old_c.animations.cursor_blur_min_speed != new_c.animations.cursor_blur_min_speed,
        );
        push_bool!(
            SettingsTab::Animations,
            "anim.cursor_blur_fullscreen",
            "anim.cursor_blur_fullscreen",
            old_c.animations.cursor_blur_fullscreen,
            new_c.animations.cursor_blur_fullscreen,
        );

        // Wallpaper Studio
        if old_c.wallpaper.mode != new_c.wallpaper.mode {
            items.push(DraftChangeItem {
                tab: SettingsTab::Wallpaper,
                setting_id: "wp.mode",
                label_key: "wp.mode",
                old_value: format!("{:?}", old_c.wallpaper.mode),
                new_value: format!("{:?}", new_c.wallpaper.mode),
                requires_restart: false,
            });
        }
        if old_c.wallpaper.active_wallpaper != new_c.wallpaper.active_wallpaper
            || old_c.wallpaper.per_monitor_wallpapers != new_c.wallpaper.per_monitor_wallpapers
        {
            // The picture for all screens, or the first screen that got another one.
            let picture = |wp: &WallpaperConfig, other: &WallpaperConfig| {
                let path = wp
                    .per_monitor_wallpapers
                    .iter()
                    .find(|(id, path)| other.per_monitor_wallpapers.get(*id) != Some(*path))
                    .map_or(wp.active_wallpaper.as_str(), |(_, path)| path.as_str());
                std::path::Path::new(path)
                    .file_stem()
                    .map_or_else(|| "-".to_string(), |n| n.to_string_lossy().into_owned())
            };
            items.push(DraftChangeItem {
                tab: SettingsTab::Wallpaper,
                setting_id: "wp.picture",
                label_key: "tab.wallpaper",
                old_value: picture(&old_c.wallpaper, &new_c.wallpaper),
                new_value: picture(&new_c.wallpaper, &old_c.wallpaper),
                requires_restart: false,
            });
        }
        if old_c.wallpaper.fit != new_c.wallpaper.fit {
            items.push(DraftChangeItem {
                tab: SettingsTab::Wallpaper,
                setting_id: "wp.fit",
                label_key: "wp.fit",
                old_value: format!("{:?}", old_c.wallpaper.fit),
                new_value: format!("{:?}", new_c.wallpaper.fit),
                requires_restart: false,
            });
        }
        if old_c.wallpaper.solid_color != new_c.wallpaper.solid_color {
            let fmt_hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
            items.push(DraftChangeItem {
                tab: SettingsTab::Wallpaper,
                setting_id: "wp.solid_color",
                label_key: "wp.solid_color",
                old_value: fmt_hex(old_c.wallpaper.solid_color),
                new_value: fmt_hex(new_c.wallpaper.solid_color),
                requires_restart: false,
            });
        }
        push_slider!(
            SettingsTab::Wallpaper,
            "wp.dim_pct",
            "wp.dim_pct",
            SliderKind::WallpaperDim,
            old_c.wallpaper.dim_pct != new_c.wallpaper.dim_pct,
        );
        push_slider!(
            SettingsTab::Wallpaper,
            "wp.blur_pct",
            "wp.blur_pct",
            SliderKind::WallpaperBlur,
            old_c.wallpaper.blur_pct != new_c.wallpaper.blur_pct,
        );
        push_bool!(
            SettingsTab::Appearance,
            "wp.auto_accent",
            "wp.auto_accent",
            old_c.wallpaper.auto_accent_from_wallpaper,
            new_c.wallpaper.auto_accent_from_wallpaper,
        );
        push_bool!(
            SettingsTab::Wallpaper,
            "wp.slideshow_shuffle",
            "wp.slideshow_shuffle",
            old_c.wallpaper.slideshow_shuffle,
            new_c.wallpaper.slideshow_shuffle,
        );
        push_bool!(
            SettingsTab::Wallpaper,
            "wp.slideshow_pause_on_battery",
            "wp.slideshow_battery",
            old_c.wallpaper.slideshow_pause_on_battery,
            new_c.wallpaper.slideshow_pause_on_battery,
        );
        if old_c.wallpaper.slideshow_interval_mins != new_c.wallpaper.slideshow_interval_mins {
            items.push(DraftChangeItem {
                tab: SettingsTab::Wallpaper,
                setting_id: "wp.slideshow_interval",
                label_key: "wp.slideshow_interval",
                old_value: format!("{}m", old_c.wallpaper.slideshow_interval_mins),
                new_value: format!("{}m", new_c.wallpaper.slideshow_interval_mins),
                requires_restart: false,
            });
        }

        // Performance
        if old_c.performance.hardware_acceleration != new_c.performance.hardware_acceleration {
            items.push(DraftChangeItem {
                tab: SettingsTab::Performance,
                setting_id: "perf.gpu",
                label_key: "perf.gpu_title",
                old_value: fmt_bool(old_c.performance.hardware_acceleration),
                new_value: fmt_bool(new_c.performance.hardware_acceleration),
                requires_restart: true,
            });
        }
        push_slider!(
            SettingsTab::Performance,
            "perf.cache_limit",
            "perf.cache_limit",
            SliderKind::CacheLimitMb,
            old_c.performance.cache_limit_mb != new_c.performance.cache_limit_mb,
        );

        // Battery
        if old_s.power_mode != new_s.power_mode {
            items.push(DraftChangeItem {
                tab: SettingsTab::Battery,
                setting_id: "bat.power_mode",
                label_key: "set.sec_power_mode",
                old_value: fmt_power_mode(old_s.power_mode, lang),
                new_value: fmt_power_mode(new_s.power_mode, lang),
                requires_restart: false,
            });
        }
        push_slider!(
            SettingsTab::Battery,
            "bat.screen_off",
            "bat.screen_off",
            SliderKind::BatteryScreenTimeout,
            old_s.screen_timeout_dc_min != new_s.screen_timeout_dc_min,
        );
        push_slider!(
            SettingsTab::Battery,
            "bat.sleep",
            "bat.sleep",
            SliderKind::BatterySleepTimeout,
            old_s.sleep_timeout_dc_min != new_s.sleep_timeout_dc_min,
        );
        push_slider!(
            SettingsTab::Battery,
            "bat.saver_threshold",
            "bat.saver_threshold",
            SliderKind::BatterySaverThreshold,
            old_s.battery_saver_threshold != new_s.battery_saver_threshold,
        );
        push_slider!(
            SettingsTab::Battery,
            "bat.low_alert",
            "bat.low_alert",
            SliderKind::LowBatteryAlertPct,
            old_c.battery.low_battery_alert_pct != new_c.battery.low_battery_alert_pct,
        );
        push_bool!(
            SettingsTab::TopBar,
            "bat.show_topbar",
            "bat.show_topbar",
            old_c.topbar.show_battery,
            new_c.topbar.show_battery,
        );
        let old_bat_mode = old_c.battery.effective_display_mode();
        let new_bat_mode = new_c.battery.effective_display_mode();
        if old_bat_mode != new_bat_mode {
            let fmt_mode = |m: glass_core::BatteryDisplayMode| match m {
                glass_core::BatteryDisplayMode::IconAndPercent => lang.t("bat.mode_both"),
                glass_core::BatteryDisplayMode::IconOnly => lang.t("bat.mode_icon"),
                glass_core::BatteryDisplayMode::PercentOnly => lang.t("bat.mode_pct"),
            };
            items.push(DraftChangeItem {
                tab: SettingsTab::TopBar,
                setting_id: "bat.display_mode",
                label_key: "bat.display_mode",
                old_value: fmt_mode(old_bat_mode).to_string(),
                new_value: fmt_mode(new_bat_mode).to_string(),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::TopBar,
            "bat.colorize",
            "bat.colorize",
            old_c.battery.colorize_icon,
            new_c.battery.colorize_icon,
        );

        // PowerTools
        push_bool!(
            SettingsTab::PowerTools,
            "pt.always_on_top",
            "pt_cfg.aot_title",
            old_c.powertools.always_on_top,
            new_c.powertools.always_on_top,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.awake",
            "pt_cfg.awake_title",
            old_c.powertools.awake,
            new_c.powertools.awake,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.color_picker",
            "pt_cfg.color_picker_title",
            old_c.powertools.color_picker,
            new_c.powertools.color_picker,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.window_hopper",
            "pt_cfg.hopper_title",
            old_c.powertools.window_hopper,
            new_c.powertools.window_hopper,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.plain_paste",
            "pt_cfg.plain_paste_title",
            old_c.powertools.plain_text_paste,
            new_c.powertools.plain_text_paste,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.light_switch",
            "pt_cfg.light_switch_title",
            old_c.powertools.light_switch,
            new_c.powertools.light_switch,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.screen_ruler",
            "pt_cfg.ruler_title",
            old_c.powertools.screen_ruler,
            new_c.powertools.screen_ruler,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.fancy_zones",
            "pt_cfg.fancy_zones_title",
            old_c.powertools.fancy_zones,
            new_c.powertools.fancy_zones,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.power_display",
            "pt_cfg.ddc_title",
            old_c.powertools.power_display,
            new_c.powertools.power_display,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.grab_move",
            "pt_cfg.alt_drag_title",
            old_c.powertools.grab_and_move,
            new_c.powertools.grab_and_move,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.clipboard_history",
            "pt_cfg.clipboard_history_title",
            old_c.powertools.clipboard_history,
            new_c.powertools.clipboard_history,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.quick_look",
            "pt_cfg.quick_look_title",
            old_c.powertools.quick_look,
            new_c.powertools.quick_look,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.center_window",
            "pt_cfg.center_window_title",
            old_c.powertools.center_window,
            new_c.powertools.center_window,
        );
        push_bool!(
            SettingsTab::PowerTools,
            "pt.alt_tab",
            "pt_cfg.alt_tab_title",
            old_c.powertools.alt_tab_switcher,
            new_c.powertools.alt_tab_switcher,
        );

        // Notifications & Privacy
        push_bool!(
            SettingsTab::NotificationsPrivacy,
            "notif.enabled",
            "notif.enable",
            old_c.notifications.enabled,
            new_c.notifications.enabled,
        );
        push_bool!(
            SettingsTab::NotificationsPrivacy,
            "notif.updates",
            "notif.updates",
            old_c.notifications.update_notifications,
            new_c.notifications.update_notifications,
        );
        push_bool!(
            SettingsTab::NotificationsPrivacy,
            "notif.media",
            "notif.media",
            old_c.notifications.media_toast,
            new_c.notifications.media_toast,
        );
        push_bool!(
            SettingsTab::NotificationsPrivacy,
            "notif.battery",
            "notif.battery",
            old_c.notifications.battery_alerts,
            new_c.notifications.battery_alerts,
        );
        push_bool!(
            SettingsTab::Music,
            "notif.ear_pause",
            "notif.ear_pause",
            old_c.notifications.pause_on_ear_removal,
            new_c.notifications.pause_on_ear_removal,
        );
        push_bool!(
            SettingsTab::NotificationsPrivacy,
            "notif.sounds",
            "notif.sounds",
            old_c.notifications.sounds_enabled,
            new_c.notifications.sounds_enabled,
        );
        push_bool!(
            SettingsTab::NotificationsPrivacy,
            "notif.bridge_enable",
            "notif.bridge_enable",
            old_c.notifications.windows_bridge_enabled,
            new_c.notifications.windows_bridge_enabled,
        );
        push_bool!(
            SettingsTab::NotificationsPrivacy,
            "notif.bridge_banners",
            "notif.bridge_banners",
            old_c.notifications.show_windows_banners,
            new_c.notifications.show_windows_banners,
        );
        if old_c.notifications.banner_position != new_c.notifications.banner_position {
            items.push(DraftChangeItem {
                tab: SettingsTab::NotificationsPrivacy,
                setting_id: "notif.banner_pos",
                label_key: "notif.banner_pos",
                old_value: fmt_banner_pos(old_c.notifications.banner_position, lang),
                new_value: fmt_banner_pos(new_c.notifications.banner_position, lang),
                requires_restart: false,
            });
        }
        if old_c.privacy.log_level != new_c.privacy.log_level {
            items.push(DraftChangeItem {
                tab: SettingsTab::FootprintCleanup,
                setting_id: "priv.log_level",
                label_key: "priv.log_level",
                old_value: fmt_log_level(old_c.privacy.log_level, lang),
                new_value: fmt_log_level(new_c.privacy.log_level, lang),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::FootprintCleanup,
            "priv.diag_mode",
            "priv.diag_mode",
            old_c.privacy.diagnostic_mode,
            new_c.privacy.diagnostic_mode,
        );
        push_bool!(
            SettingsTab::NotificationsPrivacy,
            "layout.flash_enable",
            "layout.flash_enable",
            old_c.notifications.layout_flash_enabled,
            new_c.notifications.layout_flash_enabled,
        );
        push_bool!(
            SettingsTab::NotificationsPrivacy,
            "layout.always_on_top",
            "layout.always_on_top",
            old_c.notifications.layout_always_on_top,
            new_c.notifications.layout_always_on_top,
        );

        // Backup
        push_bool!(
            SettingsTab::BackupRestore,
            "bak.auto_update",
            "bak.auto_before_update",
            old_c.backup.auto_backup_before_update,
            new_c.backup.auto_backup_before_update,
        );
        push_slider!(
            SettingsTab::BackupRestore,
            "bak.retention",
            "bak.retention",
            SliderKind::BackupRetention,
            old_c.backup.max_backups != new_c.backup.max_backups,
        );

        // Updates
        if old_c.updates.channel != new_c.updates.channel {
            items.push(DraftChangeItem {
                tab: SettingsTab::UpdatesAbout,
                setting_id: "upd.channel",
                label_key: "upd.channel",
                old_value: fmt_channel(old_c.updates.channel, lang),
                new_value: fmt_channel(new_c.updates.channel, lang),
                requires_restart: false,
            });
        }
        push_bool!(
            SettingsTab::UpdatesAbout,
            "upd.auto_checks",
            "upd.auto_checks",
            old_c.updates.auto_check,
            new_c.updates.auto_check,
        );

        items
    }

    pub fn sync_dirty_state(&mut self, draft: &SettingsSnapshot, lang: UiLang) -> usize {
        let count = self.diff_items(draft, lang).len();
        if count == 0 && self.is_dirty(draft) {
            // Fallback in case a sub-field outside diff_items was altered
            if self.apply_state != ApplyBarState::Applying {
                self.apply_state = ApplyBarState::Dirty { count: 1 };
            }
            return 1;
        }
        if count == 0 {
            self.review_open = false;
            self.close_confirm_open = false;
            if !matches!(
                self.apply_state,
                ApplyBarState::Applying | ApplyBarState::Applied
            ) {
                self.apply_state = ApplyBarState::UpToDate;
            }
            return 0;
        }
        if self.apply_state != ApplyBarState::Applying {
            self.apply_state = ApplyBarState::Dirty { count };
            self.last_error = None;
        }
        count
    }

    pub fn begin_apply(&mut self, draft: &SettingsSnapshot) -> Option<ApplyPayload> {
        if self.apply_state == ApplyBarState::Applying || !self.is_dirty(draft) {
            return None;
        }
        self.apply_state = ApplyBarState::Applying;
        self.last_error = None;
        self.review_open = false;
        self.close_confirm_open = false;
        let diff = self.compute_change_set(draft);
        Some(ApplyPayload {
            autostart_changed: self.committed.system.autostart_enabled
                != draft.system.autostart_enabled,
            desktop_ctx_changed: self.committed.system.desktop_context_menu_enabled
                != draft.system.desktop_context_menu_enabled,
            win_taskbar_changed: self.committed.system.win_taskbar != draft.system.win_taskbar,
            power_mode_changed: self.committed.system.power_mode != draft.system.power_mode,
            screen_timeout_changed: self.committed.system.screen_timeout_dc_min
                != draft.system.screen_timeout_dc_min,
            sleep_timeout_changed: self.committed.system.sleep_timeout_dc_min
                != draft.system.sleep_timeout_dc_min,
            saver_threshold_changed: self.committed.system.battery_saver_threshold
                != draft.system.battery_saver_threshold,
            wallpaper_changed: wallpaper_picture_changed(
                &self.committed.config.wallpaper,
                &draft.config.wallpaper,
            ),
            committed: self.committed.clone(),
            target: draft.clone(),
            diff,
        })
    }

    pub fn finish_apply(
        &mut self,
        current_draft: &SettingsSnapshot,
        res: ApplyWorkerResult,
        lang: UiLang,
    ) -> bool {
        self.committed = res.applied_snapshot;
        if let Some(err) = res.error {
            self.last_error = Some(err);
            self.apply_state = ApplyBarState::Failed;
            self.pending_close_after_apply = false;
            false
        } else {
            self.last_error = None;
            if current_draft == &self.committed {
                self.apply_state = ApplyBarState::Applied;
            } else {
                let count = self.diff_items(current_draft, lang).len().max(1);
                self.apply_state = ApplyBarState::Dirty { count };
            }
            true
        }
    }

    /// Whether "Apply and close" may close the window now. Asked once per apply: an edit made while
    /// it was running keeps the window open, and a later apply does not close it.
    pub fn take_close_after_apply(&mut self) -> bool {
        std::mem::take(&mut self.pending_close_after_apply)
            && self.apply_state == ApplyBarState::Applied
    }

    pub fn discard(&mut self) -> SettingsSnapshot {
        self.review_open = false;
        self.close_confirm_open = false;
        self.pending_close_after_apply = false;
        self.last_error = None;
        self.apply_state = ApplyBarState::UpToDate;
        self.committed.clone()
    }

    pub fn commit_external(&mut self, snapshot: SettingsSnapshot) {
        self.committed = snapshot;
        self.review_open = false;
        self.close_confirm_open = false;
        self.pending_close_after_apply = false;
        self.last_error = None;
        self.apply_state = ApplyBarState::UpToDate;
    }
}

fn bat_with_system(sys: &SystemDraft) -> BatteryDetails {
    BatteryDetails {
        present: true,
        percent: 100,
        is_charging: false,
        ac_online: true,
        battery_saver: false,
        remaining_secs: None,
        time_to_full_secs: None,
        power_rate_mw: None,
        remaining_capacity_mwh: None,
        max_capacity_mwh: None,
        power_mode: sys.power_mode,
        screen_timeout_dc_min: sys.screen_timeout_dc_min,
        sleep_timeout_dc_min: sys.sleep_timeout_dc_min,
        battery_saver_threshold: sys.battery_saver_threshold,
    }
}

fn count_changed_modules(a: &TopBarModulesConfig, b: &TopBarModulesConfig) -> usize {
    let mut changed = a.modules.len().abs_diff(b.modules.len());
    for (idx, m) in b.modules.iter().enumerate() {
        let same_slot = a
            .modules
            .get(idx)
            .map(|am| am.id == m.id && am.mode == m.mode && am.zone == m.zone)
            .unwrap_or(false);
        if !same_slot {
            changed += 1;
        }
    }
    changed.max(1)
}

fn fmt_lang_name(code: &str, lang: UiLang) -> String {
    if code.eq_ignore_ascii_case("auto") {
        lang.t("common.auto").to_string()
    } else {
        UiLang::from_code(code)
            .map(|l| l.native_name().to_string())
            .unwrap_or_else(|| code.to_string())
    }
}

fn fmt_banner_pos(pos: NotificationBannerPosition, lang: UiLang) -> String {
    lang.t(pos.i18n_key()).to_string()
}

fn fmt_dock_monitor(mode: DockMonitorMode, index: usize, lang: UiLang) -> String {
    match mode {
        DockMonitorMode::Primary => lang.t("monitor.primary").to_string(),
        DockMonitorMode::Specific => format!("#{}", index + 1),
        DockMonitorMode::Follow => lang.t("req.dock_follow").to_string(),
    }
}

fn fmt_start_menu_monitor(mode: DockMonitorMode, index: usize, lang: UiLang) -> String {
    match mode {
        DockMonitorMode::Primary => lang.t("monitor.primary").to_string(),
        DockMonitorMode::Specific => format!("#{}", index + 1),
        DockMonitorMode::Follow => lang.t("island.screen_cursor").to_string(),
    }
}

fn fmt_topbar_monitor(mode: TopBarMonitorMode, index: usize, lang: UiLang) -> String {
    match mode {
        TopBarMonitorMode::Primary => lang.t("monitor.primary").to_string(),
        TopBarMonitorMode::Specific => format!("#{}", index + 1),
        TopBarMonitorMode::All => lang.t("monitor.all").to_string(),
        TopBarMonitorMode::Split => lang.t("disp.split").to_string(),
    }
}

fn fmt_rgba_hex(c: [f32; 4]) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

fn fmt_theme_mode(m: ThemeMode, lang: UiLang) -> String {
    match m {
        ThemeMode::System => lang.t("app_cfg.theme_system"),
        ThemeMode::Dark => lang.t("app_cfg.theme_dark"),
        ThemeMode::Light => lang.t("app_cfg.theme_light"),
        ThemeMode::Schedule => lang.t("pt_cfg.light_switch_title"),
    }
    .to_string()
}

fn fmt_density(d: UiDensity, lang: UiLang) -> String {
    match d {
        UiDensity::Compact => lang.t("app_cfg.compact"),
        UiDensity::Comfortable => lang.t("app_cfg.comfortable"),
        UiDensity::Spacious => lang.t("app_cfg.spacious"),
    }
    .to_string()
}

fn fmt_power_mode(m: PowerMode, lang: UiLang) -> String {
    match m {
        PowerMode::PowerSaver => lang.t("bat.mode_saver"),
        PowerMode::Balanced => lang.t("perf.balanced"),
        PowerMode::HighPerformance => lang.t("bat.mode_perf"),
    }
    .to_string()
}

fn fmt_log_level(l: LogLevel, lang: UiLang) -> String {
    match l {
        LogLevel::Off => lang.t("log.off"),
        LogLevel::Error => lang.t("log.error"),
        LogLevel::Warn => lang.t("log.warn"),
        LogLevel::Info => lang.t("log.info"),
        LogLevel::Debug => lang.t("log.debug"),
    }
    .to_string()
}

fn fmt_dock_glint(style: DockGlintStyle, lang: UiLang) -> String {
    match style {
        DockGlintStyle::Off => lang.t("common.off"),
        DockGlintStyle::Halo => lang.t("dock.glint_halo"),
        DockGlintStyle::Fade => lang.t("dock.glint_fade"),
    }
    .to_string()
}

fn fmt_channel(c: UpdateChannel, lang: UiLang) -> String {
    match c {
        UpdateChannel::Stable => lang.t("set.stable_channel"),
        UpdateChannel::Beta => lang.t("set.beta_channel"),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_core::ModuleVisibility;

    fn sample_snapshot() -> SettingsSnapshot {
        SettingsSnapshot {
            config: AppConfig::default(),
            topbar_modules: TopBarModulesConfig::default_minimal(),
            system: SystemDraft {
                autostart_enabled: false,
                desktop_context_menu_enabled: false,
                win_taskbar: WindowsTaskbarSettings::default(),
                power_mode: PowerMode::Balanced,
                screen_timeout_dc_min: 5,
                sleep_timeout_dc_min: 15,
                battery_saver_threshold: 20,
            },
        }
    }

    #[test]
    fn draft_lifecycle_dirty_review_apply_and_discard() {
        let committed = sample_snapshot();
        let mut mgr = SettingsDraftManager::new(committed.clone());
        let mut draft = committed.clone();

        assert_eq!(mgr.apply_state, ApplyBarState::UpToDate);
        assert_eq!(mgr.sync_dirty_state(&draft, UiLang::En), 0);

        // Mutate draft across multiple domains (including restart-required GPU accel & OS power mode)
        draft.config.dock.icon_size = 64.0;
        draft.config.performance.hardware_acceleration =
            !draft.config.performance.hardware_acceleration;
        draft.system.autostart_enabled = true;
        draft.system.power_mode = PowerMode::PowerSaver;
        draft.topbar_modules.modules[0].mode = ModuleVisibility::Hidden;

        let count = mgr.sync_dirty_state(&draft, UiLang::En);
        assert_eq!(count, 5);
        assert_eq!(mgr.apply_state, ApplyBarState::Dirty { count: 5 });

        let items = mgr.diff_items(&draft, UiLang::En);
        assert_eq!(items.len(), 5);
        assert!(items
            .iter()
            .any(|i| i.setting_id == "perf.gpu" && i.requires_restart));

        // Discard restores committed snapshot cleanly
        draft = mgr.discard();
        assert_eq!(draft, committed);
        assert_eq!(mgr.apply_state, ApplyBarState::UpToDate);

        // Re-edit and simulate async apply transition + error + retry
        draft.config.backup.max_backups = 20;
        assert_eq!(mgr.sync_dirty_state(&draft, UiLang::En), 1);

        let payload = mgr
            .begin_apply(&draft)
            .expect("should enter Applying state");
        assert_eq!(mgr.apply_state, ApplyBarState::Applying);
        assert!(payload.diff.backup);
        assert!(!payload.diff.affects_dock());
        // Double-submit while Applying must be ignored
        assert!(mgr.begin_apply(&draft).is_none());

        // Simulated failure keeps draft intact for retry
        let failed = ApplyWorkerResult {
            applied_snapshot: committed.clone(),
            diff: ConfigChangeSet::default(),
            autostart_changed: false,
            desktop_ctx_changed: false,
            error: Some("disk full".into()),
        };
        assert!(!mgr.finish_apply(&draft, failed, UiLang::En));
        assert_eq!(mgr.apply_state, ApplyBarState::Failed);
        assert_eq!(mgr.last_error.as_deref(), Some("disk full"));
        assert!(mgr.is_dirty(&draft));

        // Retry succeeds
        let payload2 = mgr
            .begin_apply(&draft)
            .expect("retry from Failed should work");
        let ok = ApplyWorkerResult {
            applied_snapshot: payload2.target.clone(),
            diff: payload2.diff,
            autostart_changed: false,
            desktop_ctx_changed: false,
            error: None,
        };
        mgr.pending_close_after_apply = true;
        assert!(mgr.finish_apply(&draft, ok, UiLang::En));
        assert_eq!(mgr.apply_state, ApplyBarState::Applied);
        assert!(!mgr.is_dirty(&draft));
        assert!(mgr.take_close_after_apply());

        // Apply and close, but one more edit arrives before the answer.
        let apply =
            |mgr: &mut SettingsDraftManager, sent: &SettingsSnapshot, now: &SettingsSnapshot| {
                let payload = mgr.begin_apply(sent).unwrap();
                let done = ApplyWorkerResult {
                    applied_snapshot: payload.target.clone(),
                    diff: payload.diff,
                    autostart_changed: false,
                    desktop_ctx_changed: false,
                    error: None,
                };
                assert!(mgr.finish_apply(now, done, UiLang::En));
            };
        let mut first = draft.clone();
        first.config.backup.max_backups = 21;
        let mut later = first.clone();
        later.config.backup.max_backups = 22;
        mgr.pending_close_after_apply = true;
        apply(&mut mgr, &first, &later);
        assert!(!mgr.take_close_after_apply(), "the later edit is not lost");
        assert!(mgr.is_dirty(&later));
        apply(&mut mgr, &later, &later);
        assert!(!mgr.take_close_after_apply(), "the old request is over");
    }

    #[derive(Default)]
    struct MockApplyBackend {
        calls: Vec<String>,
        fail_on: Option<&'static str>,
        fail_rollback_on: Option<&'static str>,
    }

    impl MockApplyBackend {
        fn record(&mut self, op: &'static str, detail: String) -> Result<(), String> {
            self.calls.push(format!("{op}:{detail}"));
            if self.fail_on == Some(op) {
                return Err(format!("simulated failure in {op}"));
            }
            if detail.starts_with("rb:") && self.fail_rollback_on == Some(op) {
                return Err(format!("simulated rollback failure in {op}"));
            }
            Ok(())
        }
    }

    impl ApplyBackend for MockApplyBackend {
        fn save_config(&mut self, cfg: &AppConfig) -> Result<(), String> {
            let tag = if cfg.dock.icon_size == AppConfig::default().dock.icon_size {
                "rb:config"
            } else {
                "apply:config"
            };
            self.record("config", format!("{tag}({})", cfg.dock.icon_size))
        }
        fn save_topbar_modules(&mut self, mods: &TopBarModulesConfig) -> Result<(), String> {
            let tag = if *mods == TopBarModulesConfig::default_minimal() {
                "rb:topbar"
            } else {
                "apply:topbar"
            };
            self.record("topbar", tag.into())
        }
        fn set_autostart(&mut self, enabled: bool) -> Result<(), String> {
            let tag = if !enabled {
                "rb:autostart"
            } else {
                "apply:autostart"
            };
            self.record("autostart", format!("{tag}({enabled})"))
        }
        fn set_power_mode(&mut self, mode: PowerMode) -> Result<(), String> {
            let tag = if mode == PowerMode::Balanced {
                "rb:power_mode"
            } else {
                "apply:power_mode"
            };
            self.record("power_mode", tag.into())
        }
        fn set_screen_timeout_dc(&mut self, min: u32) -> Result<(), String> {
            let tag = if min == 5 {
                "rb:screen"
            } else {
                "apply:screen"
            };
            self.record("screen_timeout", format!("{tag}({min})"))
        }
        fn set_sleep_timeout_dc(&mut self, min: u32) -> Result<(), String> {
            let tag = if min == 15 { "rb:sleep" } else { "apply:sleep" };
            self.record("sleep_timeout", format!("{tag}({min})"))
        }
        fn set_battery_saver_threshold(&mut self, pct: u8) -> Result<(), String> {
            let tag = if pct == 20 { "rb:saver" } else { "apply:saver" };
            self.record("saver_threshold", format!("{tag}({pct})"))
        }
    }

    #[test]
    fn draft_rejects_invalid_topbar_usable_width_entries() {
        let mut snap = sample_snapshot();
        snap.config.topbar.usable_widths.insert(
            "5760x1080".to_string(),
            glass_core::TopBarUsableWidth {
                enabled: true,
                width: 10.0,
            },
        );
        let err = validate_draft(&snap).expect_err("out of range width must fail");
        assert!(err.contains("topbar.usable_widths"), "{err}");
        snap.config.topbar.usable_widths.insert(
            "5760x1080".to_string(),
            glass_core::TopBarUsableWidth {
                enabled: true,
                width: f32::NAN,
            },
        );
        let err = validate_draft(&snap).expect_err("NaN width must fail");
        assert!(err.contains("topbar.usable_widths"), "{err}");
        snap.config.topbar.usable_widths.insert(
            "5760x1080".to_string(),
            glass_core::TopBarUsableWidth {
                enabled: true,
                width: 500.0,
            },
        );
        assert!(validate_draft(&snap).is_ok());
    }

    #[test]
    fn review_ignores_usable_width_of_other_resolutions() {
        let committed = sample_snapshot();
        let mgr = SettingsDraftManager::new(committed.clone());
        let mut draft = committed.clone();
        draft.config.topbar.usable_widths.insert(
            "9999x9999".to_string(),
            glass_core::TopBarUsableWidth {
                enabled: true,
                width: 500.0,
            },
        );
        let items = mgr.diff_items(&draft, UiLang::En);
        assert!(
            !items.iter().any(|it| it.setting_id == "topbar.usable_width"
                || it.setting_id == "topbar.usable_width_value")
        );
    }

    #[test]
    fn transaction_rejects_invalid_draft_without_side_effects() {
        let committed = sample_snapshot();
        let mut mgr = SettingsDraftManager::new(committed.clone());
        let mut draft = committed.clone();
        draft.config.dock.icon_size = 10.0;
        let payload = mgr.begin_apply(&draft).expect("dirty draft");
        let mut backend = MockApplyBackend::default();
        let res = execute_apply_transaction(&payload, &mut backend);
        assert!(
            backend.calls.is_empty(),
            "invalid draft must not call backend"
        );
        assert_eq!(res.applied_snapshot, committed);
        assert!(res
            .error
            .as_deref()
            .unwrap_or("")
            .starts_with("validation:"));
    }

    #[test]
    fn transaction_rolls_back_previous_steps_on_partial_failure() {
        let committed = sample_snapshot();
        let mut mgr = SettingsDraftManager::new(committed.clone());
        let mut draft = committed.clone();
        draft.config.dock.icon_size = 64.0;
        draft.system.autostart_enabled = true;
        draft.system.power_mode = PowerMode::PowerSaver;
        let payload = mgr.begin_apply(&draft).expect("dirty draft");

        let mut backend = MockApplyBackend {
            fail_on: Some("power_mode"),
            ..Default::default()
        };
        let res = execute_apply_transaction(&payload, &mut backend);
        assert_eq!(res.applied_snapshot, committed);
        assert!(!res.autostart_changed);
        assert!(res
            .error
            .as_deref()
            .unwrap_or("")
            .contains("power mode: simulated failure in power_mode (rolled back)"));
        assert!(backend
            .calls
            .iter()
            .any(|c| c.starts_with("autostart:rb:autostart")));
        assert!(backend
            .calls
            .iter()
            .any(|c| c.starts_with("config:rb:config")));
    }

    #[test]
    fn transaction_reports_rollback_failure_honestly() {
        let committed = sample_snapshot();
        let mut mgr = SettingsDraftManager::new(committed.clone());
        let mut draft = committed.clone();
        draft.config.dock.icon_size = 64.0;
        draft.system.autostart_enabled = true;
        draft.system.power_mode = PowerMode::PowerSaver;
        let payload = mgr.begin_apply(&draft).expect("dirty draft");

        let mut backend = MockApplyBackend {
            fail_on: Some("power_mode"),
            fail_rollback_on: Some("autostart"),
            ..Default::default()
        };
        let res = execute_apply_transaction(&payload, &mut backend);
        assert_eq!(res.applied_snapshot.config, committed.config);
        assert!(res.applied_snapshot.system.autostart_enabled);
        assert!(res.autostart_changed);
        let err = res.error.unwrap_or_default();
        assert!(err.contains("rollback failed for autostart"));
    }

    #[test]
    fn transaction_applies_all_changed_steps_cleanly() {
        let committed = sample_snapshot();
        let mut mgr = SettingsDraftManager::new(committed.clone());
        let mut draft = committed;
        draft.config.dock.icon_size = 64.0;
        draft.system.autostart_enabled = true;
        draft.system.screen_timeout_dc_min = 10;
        let payload = mgr.begin_apply(&draft).expect("dirty draft");

        let mut backend = MockApplyBackend::default();
        let res = execute_apply_transaction(&payload, &mut backend);
        assert!(res.error.is_none());
        assert_eq!(res.applied_snapshot, draft);
        assert!(res.autostart_changed);
        assert!(res.diff.dock);
        assert_eq!(backend.calls.len(), 3);
    }

    #[test]
    fn a_chosen_picture_reaches_windows_only_through_apply() {
        let mut old = AppConfig::default().wallpaper;
        old.active_wallpaper = "a.jpg".into();
        let mut new = old.clone();
        assert!(!wallpaper_picture_changed(&old, &new));

        let choice = WallpaperChoice {
            picture: Some("b.jpg".into()),
            monitor: Some("screen-2".into()),
            ..WallpaperChoice::default()
        };
        choice.record(&mut new);
        assert!(wallpaper_picture_changed(&old, &new));
        assert_eq!(
            wallpaper_targets(&old, &new),
            vec![("b.jpg".to_string(), Some("screen-2".to_string()))],
            "one screen changed, the others are left alone"
        );

        let choice = WallpaperChoice {
            picture: Some("a.jpg".into()),
            ..WallpaperChoice::default()
        };
        let before = new.clone();
        choice.record(&mut new);
        assert_eq!(
            wallpaper_targets(&before, &new),
            vec![("a.jpg".to_string(), None)],
            "all screens replaces the picture of the one screen"
        );
    }

    #[test]
    fn a_solid_color_ignores_picture_settings() {
        let mut old = AppConfig::default().wallpaper;
        old.mode = WallpaperMode::SolidColor;
        let mut new = old.clone();
        new.dim_pct = 20;
        assert!(!wallpaper_picture_changed(&old, &new));
        new.solid_color = [1, 2, 3];
        assert!(wallpaper_picture_changed(&old, &new));
    }
}
