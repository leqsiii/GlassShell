//! Hardware-aware first-run preset selection (pure Rust, unit-testable without Win32).

use crate::config::{AppConfig, PerformanceProfile, ThemeMode};
use crate::topbar_modules::{ModuleVisibility, TopBarModuleId, TopBarModulesConfig};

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
        self.is_software_warp_only
            || (self.total_ram_mb > 0 && self.total_ram_mb <= 6_144)
            || self.logical_cores <= 2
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

    pub fn recommended_perf_profile(&self) -> PerformanceProfile {
        if self.is_low_spec() {
            PerformanceProfile::LowResource
        } else {
            PerformanceProfile::Balanced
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

/// Stable user-reviewable preset applied on first run (or when re-running Setup).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstRunPresetSelection {
    pub dock_enabled: bool,
    pub topbar_enabled: bool,
    pub show_battery: bool,
    pub show_wifi: bool,
    pub show_bluetooth: bool,
    pub show_keyboard_layout: bool,
    pub glass_island_enabled: bool,
    pub autostart: bool,
    pub perf_profile: PerformanceProfile,
}

impl FirstRunPresetSelection {
    pub fn from_device(input: &DevicePresetInput) -> Self {
        Self {
            dock_enabled: true,
            topbar_enabled: true,
            show_battery: input.has_battery,
            // TopBar's Network module renders both Wi-Fi and wired Ethernet indicators.
            show_wifi: input.has_wifi || input.has_ethernet,
            show_bluetooth: input.has_bluetooth,
            show_keyboard_layout: input.keyboard_layout_count >= 2,
            glass_island_enabled: false,
            autostart: true,
            perf_profile: input.recommended_perf_profile(),
        }
    }
}

/// Applies the selected first-run preset onto `cfg` and `mods` without leaving mismatched flags.
pub fn apply_first_run_preset(
    cfg: &mut AppConfig,
    mods: &mut TopBarModulesConfig,
    sel: &FirstRunPresetSelection,
    input: &DevicePresetInput,
) {
    cfg.dock.enabled = sel.dock_enabled;
    cfg.topbar.enabled = sel.topbar_enabled;
    // Never leave the user with zero entry points to Settings if both Dock and TopBar are disabled.
    if !sel.dock_enabled && !sel.topbar_enabled {
        cfg.general.spotlight_enabled = true;
    }
    cfg.topbar.glass_island_enabled = sel.glass_island_enabled;
    cfg.general.autostart = sel.autostart;
    cfg.topbar.show_battery = sel.show_battery;
    cfg.topbar.show_bluetooth = sel.show_bluetooth;
    cfg.topbar.show_keyboard_layout = sel.show_keyboard_layout;

    let vis = |on: bool| {
        if on {
            ModuleVisibility::Show
        } else {
            ModuleVisibility::Hidden
        }
    };
    mods.set_mode(TopBarModuleId::Battery.as_str(), vis(sel.show_battery));
    mods.set_mode(TopBarModuleId::Wifi.as_str(), vis(sel.show_wifi));
    mods.set_mode(TopBarModuleId::Bluetooth.as_str(), vis(sel.show_bluetooth));
    mods.set_mode(
        TopBarModuleId::KeyboardLayout.as_str(),
        vis(sel.show_keyboard_layout),
    );

    cfg.performance.profile = sel.perf_profile;
    if input.is_software_warp_only {
        cfg.theme.blur_enabled = false;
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
        let sel = FirstRunPresetSelection::from_device(&pc);
        assert!(sel.dock_enabled && sel.topbar_enabled);
        assert!(!sel.show_battery);
        assert!(!sel.show_wifi);
        assert!(!sel.show_bluetooth);
        assert!(!sel.show_keyboard_layout);
        assert!(!sel.glass_island_enabled);
        assert_eq!(sel.perf_profile, PerformanceProfile::Balanced);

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
        let mut sel = FirstRunPresetSelection::from_device(&pc);
        assert!(sel.show_wifi);
        assert!(sel.show_keyboard_layout);
        assert!(!sel.show_battery);

        // Simulate re-run when user already chose explicit Dark theme & disables both bars
        sel.dock_enabled = false;
        sel.topbar_enabled = false;
        let mut cfg = AppConfig::default();
        cfg.general.first_run_preset_applied = true;
        cfg.general.spotlight_enabled = false;
        cfg.theme.mode = Some(ThemeMode::Dark);
        cfg.theme.dark_mode = true;
        let mut mods = TopBarModulesConfig::default_minimal();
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
        let sel = FirstRunPresetSelection::from_device(&laptop);
        assert!(
            sel.show_battery && sel.show_wifi && sel.show_bluetooth && sel.show_keyboard_layout
        );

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
    fn low_spec_warp_selects_low_resource_and_disables_blur() {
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
        let sel = FirstRunPresetSelection::from_device(&vm);
        assert_eq!(sel.perf_profile, PerformanceProfile::LowResource);
        let mut cfg = AppConfig::default();
        let mut mods = TopBarModulesConfig::default_minimal();
        apply_first_run_preset(&mut cfg, &mut mods, &sel, &vm);
        assert_eq!(cfg.performance.profile, PerformanceProfile::LowResource);
        assert!(!cfg.theme.blur_enabled);
    }
}
