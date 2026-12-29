//! Hardware-aware first-run preset selection (pure Rust, unit-testable without Win32).

use crate::config::{
    AppConfig, BatteryDisplayMode, NotificationBannerPosition, PerformanceProfile, ThemeMode,
};
use crate::topbar_modules::{ModuleVisibility, TopBarModuleId, TopBarModulesConfig};
use crate::widgets::WidgetKind;

/// Snapshot of physical device capabilities gathered on startup (or re-detection).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevicePresetInput {
    pub has_battery: bool,
    pub has_wifi: bool,
    pub has_ethernet: bool,
    pub has_bluetooth: bool,
    pub keyboard_layout_count: usize,
    pub monitor_count: usize,
    pub logical_cores: usize,
    pub total_ram_mb: u64,
    pub is_software_warp_only: bool,
    pub os_dark_theme: bool,
    pub os_reduced_motion: bool,
    pub gpu_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    DesktopPc,
    Laptop,
    LowResource,
}

impl DevicePresetInput {
    pub fn is_low_spec(&self) -> bool {
        PerformanceProfile::for_hardware(
            self.logical_cores,
            self.total_ram_mb,
            self.is_software_warp_only,
        ) == PerformanceProfile::LowResource
    }

    pub fn kind(&self) -> DeviceKind {
        if self.is_low_spec() {
            DeviceKind::LowResource
        } else if self.has_battery {
            DeviceKind::Laptop
        } else {
            DeviceKind::DesktopPc
        }
    }

    pub fn kind_i18n_key(&self) -> &'static str {
        match self.kind() {
            DeviceKind::DesktopPc => "setup.device_desktop",
            DeviceKind::Laptop => "setup.device_laptop",
            DeviceKind::LowResource => "setup.device_low",
        }
    }
}

/// What the first-run window asks. The indicators of the Top Bar are not asked: they follow the
/// device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstRunPresetSelection {
    pub dock_enabled: bool,
    pub topbar_enabled: bool,
    pub start_menu: bool,
    pub alt_tab: bool,
    pub glass_island_enabled: bool,
    pub widgets: bool,
    pub windows_notifications: bool,
    pub autostart: bool,
}

/// The recommended answers. Reading the notifications of Windows and starting with Windows need
/// a clear yes, so they are off.
impl Default for FirstRunPresetSelection {
    fn default() -> Self {
        Self {
            dock_enabled: true,
            topbar_enabled: true,
            start_menu: true,
            alt_tab: true,
            glass_island_enabled: false,
            widgets: false,
            windows_notifications: false,
            autostart: false,
        }
    }
}

impl FirstRunPresetSelection {
    /// What is on now, for a setup that is opened again from Settings.
    pub fn from_config(cfg: &AppConfig, autostart: bool) -> Self {
        Self {
            dock_enabled: cfg.dock.enabled,
            topbar_enabled: cfg.topbar.enabled,
            start_menu: cfg.general.win_key_opens_menu,
            alt_tab: cfg.powertools.alt_tab_switcher,
            glass_island_enabled: cfg.topbar.glass_island_enabled,
            widgets: cfg.widgets.enabled,
            windows_notifications: cfg.notifications.windows_bridge_enabled,
            autostart,
        }
    }
}

/// How GlassShell looks for a new user, and what "Reset" in Settings returns to. Not in
/// `AppConfig::default()`: that also fills the gaps in the settings of earlier versions, whose
/// look must not change.
pub fn new_user_config() -> AppConfig {
    let mut cfg = AppConfig::default();
    set_new_user_look(&mut cfg);
    cfg
}

pub fn new_user_modules() -> TopBarModulesConfig {
    let mut mods = TopBarModulesConfig::default_minimal();
    mods.sync_clock_centered(true);
    mods
}

fn set_new_user_look(cfg: &mut AppConfig) {
    cfg.topbar.clock_centered = true;
    cfg.battery.set_display_mode(BatteryDisplayMode::IconOnly);
    cfg.battery.low_battery_alert_pct = 25;
    cfg.dock.reveal_width_percent = 80;
    cfg.media.beat_border_in_widget = false;
    cfg.notifications.sounds_enabled = true;
    cfg.notifications.banner_position = NotificationBannerPosition::TopCenter;
}

/// Applies the answers of the first-run window. The look and the indicators are set only the
/// first time: later they are the user's own.
pub fn apply_first_run_preset(
    cfg: &mut AppConfig,
    mods: &mut TopBarModulesConfig,
    sel: &FirstRunPresetSelection,
    input: &DevicePresetInput,
) {
    cfg.dock.enabled = sel.dock_enabled;
    cfg.topbar.enabled = sel.topbar_enabled;
    cfg.general.win_key_opens_menu = sel.start_menu;
    cfg.powertools.alt_tab_switcher = sel.alt_tab;
    // Never leave the user with zero entry points to Settings if both Dock and TopBar are disabled.
    if !sel.dock_enabled && !sel.topbar_enabled {
        cfg.general.spotlight_enabled = true;
    }
    cfg.topbar.glass_island_enabled = sel.glass_island_enabled;
    cfg.widgets.enabled = sel.widgets;
    // An empty desktop would look as if the switch did nothing.
    if sel.widgets && cfg.widgets.items.is_empty() {
        for kind in [WidgetKind::Clock, WidgetKind::Weather, WidgetKind::Media] {
            cfg.widgets.add_widget(kind, kind.default_size());
        }
    }
    cfg.notifications.windows_bridge_enabled = sel.windows_notifications;
    cfg.general.autostart = sel.autostart;

    if !cfg.general.first_run_preset_applied {
        set_new_user_look(cfg);
        mods.sync_clock_centered(true);

        // TopBar's Network module renders both Wi-Fi and wired Ethernet indicators.
        let network = input.has_wifi || input.has_ethernet;
        let layouts = input.keyboard_layout_count >= 2;
        cfg.topbar.show_battery = input.has_battery;
        cfg.topbar.show_bluetooth = input.has_bluetooth;
        cfg.topbar.show_keyboard_layout = layouts;
        for (module, on) in [
            (TopBarModuleId::Battery, input.has_battery),
            (TopBarModuleId::Wifi, network),
            (TopBarModuleId::Bluetooth, input.has_bluetooth),
            (TopBarModuleId::KeyboardLayout, layouts),
        ] {
            let mode = if on {
                ModuleVisibility::Show
            } else {
                ModuleVisibility::Hidden
            };
            mods.set_mode(module.as_str(), mode);
        }
    }

    // Sync OS theme on initial setup or when following System; preserve explicit Dark/Light on re-run.
    if !cfg.general.first_run_preset_applied
        || matches!(cfg.theme.mode, None | Some(ThemeMode::System))
    {
        cfg.theme.mode = Some(ThemeMode::System);
        cfg.theme.dark_mode = input.os_dark_theme;
    }
    cfg.animations.respect_os_reduced_motion = true;
    cfg.general.first_run_preset_applied = true;
    cfg.validate_and_clamp();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_pc_hides_battery_wifi_bt_and_single_layout() {
        let pc = DevicePresetInput {
            has_battery: false,
            has_wifi: false,
            has_ethernet: false,
            has_bluetooth: false,
            keyboard_layout_count: 1,
            monitor_count: 2,
            logical_cores: 16,
            total_ram_mb: 32_768,
            is_software_warp_only: false,
            os_dark_theme: true,
            os_reduced_motion: false,
            gpu_name: "RTX 4080".into(),
        };
        assert_eq!(pc.kind(), DeviceKind::DesktopPc);
        let sel = FirstRunPresetSelection::default();

        let mut cfg = AppConfig::default();
        let mut mods = TopBarModulesConfig::default_minimal();
        apply_first_run_preset(&mut cfg, &mut mods, &sel, &pc);
        assert!(!cfg.topbar.show_battery);
        assert_eq!(
            mods.mode_of(TopBarModuleId::Battery),
            ModuleVisibility::Hidden
        );
        assert_eq!(mods.mode_of(TopBarModuleId::Wifi), ModuleVisibility::Hidden);
        assert_eq!(
            mods.mode_of(TopBarModuleId::Bluetooth),
            ModuleVisibility::Hidden
        );
        assert_eq!(
            mods.mode_of(TopBarModuleId::KeyboardLayout),
            ModuleVisibility::Hidden
        );
        assert!(cfg.general.first_run_preset_applied);
    }

    #[test]
    fn wired_desktop_pc_keeps_network_module_and_preserves_explicit_theme_on_rerun() {
        let pc = DevicePresetInput {
            has_battery: false,
            has_wifi: false,
            has_ethernet: true,
            has_bluetooth: false,
            keyboard_layout_count: 2,
            monitor_count: 1,
            logical_cores: 8,
            total_ram_mb: 16_384,
            is_software_warp_only: false,
            os_dark_theme: false,
            os_reduced_motion: false,
            gpu_name: "RX 7800 XT".into(),
        };
        let mut cfg = AppConfig::default();
        let mut mods = TopBarModulesConfig::default_minimal();
        apply_first_run_preset(&mut cfg, &mut mods, &Default::default(), &pc);
        assert_eq!(mods.mode_of(TopBarModuleId::Wifi), ModuleVisibility::Show);
        assert_eq!(
            mods.mode_of(TopBarModuleId::Battery),
            ModuleVisibility::Hidden
        );

        // Simulate re-run when user already chose explicit Dark theme & disables both bars
        let sel = FirstRunPresetSelection {
            dock_enabled: false,
            topbar_enabled: false,
            ..Default::default()
        };
        cfg.general.first_run_preset_applied = true;
        cfg.general.spotlight_enabled = false;
        cfg.theme.mode = Some(ThemeMode::Dark);
        cfg.theme.dark_mode = true;
        apply_first_run_preset(&mut cfg, &mut mods, &sel, &pc);

        assert_eq!(cfg.theme.mode, Some(ThemeMode::Dark));
        assert!(cfg.theme.dark_mode);
        assert!(cfg.general.spotlight_enabled);
        assert_eq!(mods.mode_of(TopBarModuleId::Wifi), ModuleVisibility::Show);
    }

    #[test]
    fn laptop_enables_battery_wifi_bt_and_multiple_layouts() {
        let laptop = DevicePresetInput {
            has_battery: true,
            has_wifi: true,
            has_ethernet: false,
            has_bluetooth: true,
            keyboard_layout_count: 3,
            monitor_count: 1,
            logical_cores: 12,
            total_ram_mb: 16_384,
            is_software_warp_only: false,
            os_dark_theme: false,
            os_reduced_motion: false,
            gpu_name: "Intel Iris Xe".into(),
        };
        assert_eq!(laptop.kind(), DeviceKind::Laptop);
        let sel = FirstRunPresetSelection::default();
        let mut cfg = AppConfig::default();
        let mut mods = TopBarModulesConfig::default_minimal();
        apply_first_run_preset(&mut cfg, &mut mods, &sel, &laptop);
        assert!(cfg.topbar.show_battery);
        assert_eq!(
            mods.mode_of(TopBarModuleId::Battery),
            ModuleVisibility::Show
        );
        assert_eq!(mods.mode_of(TopBarModuleId::Wifi), ModuleVisibility::Show);
        assert_eq!(
            mods.mode_of(TopBarModuleId::Bluetooth),
            ModuleVisibility::Show
        );
        assert_eq!(
            mods.mode_of(TopBarModuleId::KeyboardLayout),
            ModuleVisibility::Show
        );
        assert!(!cfg.theme.dark_mode);
    }

    #[test]
    fn a_new_user_gets_the_new_look_and_a_later_setup_keeps_their_own() {
        let device = DevicePresetInput {
            has_battery: true,
            has_wifi: true,
            has_ethernet: false,
            has_bluetooth: true,
            keyboard_layout_count: 2,
            monitor_count: 1,
            logical_cores: 8,
            total_ram_mb: 16_384,
            is_software_warp_only: false,
            os_dark_theme: true,
            os_reduced_motion: false,
            gpu_name: "GPU".into(),
        };
        let mut cfg = AppConfig::default();
        let mut mods = TopBarModulesConfig::default_minimal();
        let sel = FirstRunPresetSelection {
            widgets: true,
            ..Default::default()
        };
        apply_first_run_preset(&mut cfg, &mut mods, &sel, &device);
        assert!(cfg.topbar.clock_centered && mods.is_clock_centered());
        assert_eq!(
            cfg.battery.effective_display_mode(),
            BatteryDisplayMode::IconOnly
        );
        assert!(!cfg.notifications.windows_bridge_enabled && !cfg.general.autostart);
        assert_eq!(cfg.widgets.items.len(), 3);
        assert_eq!(FirstRunPresetSelection::from_config(&cfg, false), sel);

        // The user makes it their own and opens the setup again.
        cfg.topbar.clock_centered = false;
        mods.sync_clock_centered(false);
        cfg.battery.low_battery_alert_pct = 10;
        mods.set_mode(TopBarModuleId::Battery.as_str(), ModuleVisibility::Hidden);
        apply_first_run_preset(&mut cfg, &mut mods, &sel, &device);
        assert!(!cfg.topbar.clock_centered && !mods.is_clock_centered());
        assert_eq!(cfg.battery.low_battery_alert_pct, 10);
        assert_eq!(
            mods.mode_of(TopBarModuleId::Battery),
            ModuleVisibility::Hidden
        );
        assert_eq!(cfg.widgets.items.len(), 3);
    }

    #[test]
    fn low_spec_warp_is_a_low_resource_device() {
        let vm = DevicePresetInput {
            has_battery: false,
            has_wifi: false,
            has_ethernet: false,
            has_bluetooth: false,
            keyboard_layout_count: 1,
            monitor_count: 1,
            logical_cores: 2,
            total_ram_mb: 4_096,
            is_software_warp_only: true,
            os_dark_theme: true,
            os_reduced_motion: true,
            gpu_name: "WARP".into(),
        };
        assert_eq!(vm.kind(), DeviceKind::LowResource);
    }
}
