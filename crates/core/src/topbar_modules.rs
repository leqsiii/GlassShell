use crate::config::AppConfig;
use crate::json::{parse_json, to_json_string_pretty, JsonValue};
use crate::paths;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

pub const TOPBAR_MODULES_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModuleVisibility {
    Show,
    Contextual,
    Hidden,
}

impl ModuleVisibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Show => "show",
            Self::Contextual => "contextual",
            Self::Hidden => "hidden",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "show" | "always" => Some(Self::Show),
            "contextual" | "auto" => Some(Self::Contextual),
            "hidden" | "off" => Some(Self::Hidden),
            _ => None,
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Show => Self::Contextual,
            Self::Contextual => Self::Hidden,
            Self::Hidden => Self::Show,
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Show => "topbar.mode_show",
            Self::Contextual => "topbar.mode_contextual",
            Self::Hidden => "topbar.mode_hidden",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TopBarModuleId {
    Logo,
    ActiveApp,
    MediaPlayer,
    SystemTray,
    Microphone,
    KeepAwake,
    Bluetooth,
    Display,
    Search,
    Wifi,
    Battery,
    Volume,
    KeyboardLayout,
    ControlCenter,
    Clock,
}

impl TopBarModuleId {
    pub const ALL: &'static [TopBarModuleId] = &[
        Self::Logo,
        Self::ActiveApp,
        Self::MediaPlayer,
        Self::SystemTray,
        Self::Microphone,
        Self::KeepAwake,
        Self::Bluetooth,
        Self::Display,
        Self::Search,
        Self::Wifi,
        Self::Battery,
        Self::Volume,
        Self::KeyboardLayout,
        Self::ControlCenter,
        Self::Clock,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Logo => "logo",
            Self::ActiveApp => "active_app",
            Self::MediaPlayer => "media_player",
            Self::SystemTray => "system_tray",
            Self::Microphone => "microphone",
            Self::KeepAwake => "keep_awake",
            Self::Bluetooth => "bluetooth",
            Self::Display => "display",
            Self::Search => "search",
            Self::Wifi => "wifi",
            Self::Battery => "battery",
            Self::Volume => "volume",
            Self::KeyboardLayout => "keyboard_layout",
            Self::ControlCenter => "control_center",
            Self::Clock => "clock",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "logo" => Some(Self::Logo),
            "active_app" => Some(Self::ActiveApp),
            "media_player" => Some(Self::MediaPlayer),
            "system_tray" => Some(Self::SystemTray),
            "microphone" => Some(Self::Microphone),
            "keep_awake" => Some(Self::KeepAwake),
            "bluetooth" => Some(Self::Bluetooth),
            "display" => Some(Self::Display),
            "search" => Some(Self::Search),
            "wifi" => Some(Self::Wifi),
            "battery" => Some(Self::Battery),
            "volume" => Some(Self::Volume),
            "keyboard_layout" => Some(Self::KeyboardLayout),
            "control_center" => Some(Self::ControlCenter),
            "clock" => Some(Self::Clock),
            _ => None,
        }
    }

    pub fn is_left_zone(self) -> bool {
        matches!(self, Self::Logo | Self::ActiveApp)
    }

    pub fn default_mode(self) -> ModuleVisibility {
        match self {
            Self::Logo
            | Self::ActiveApp
            | Self::Wifi
            | Self::Battery
            | Self::Volume
            | Self::KeyboardLayout
            | Self::ControlCenter
            | Self::Clock => ModuleVisibility::Show,
            Self::MediaPlayer
            | Self::SystemTray
            | Self::Microphone
            | Self::KeepAwake
            | Self::Bluetooth => ModuleVisibility::Contextual,
            Self::Display | Self::Search => ModuleVisibility::Hidden,
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Logo => "mod.logo",
            Self::ActiveApp => "mod.active_app",
            Self::MediaPlayer => "mod.media_player",
            Self::SystemTray => "mod.system_tray",
            Self::Microphone => "mod.microphone",
            Self::KeepAwake => "mod.keep_awake",
            Self::Bluetooth => "mod.bluetooth",
            Self::Display => "mod.display",
            Self::Search => "mod.search",
            Self::Wifi => "mod.wifi",
            Self::Battery => "mod.battery",
            Self::Volume => "mod.volume",
            Self::KeyboardLayout => "mod.keyboard_layout",
            Self::ControlCenter => "mod.control_center",
            Self::Clock => "mod.clock",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TopBarModuleEntry {
    pub id: String,
    pub order: usize,
    pub mode: ModuleVisibility,
    pub prefs: Option<JsonValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TopBarModulesConfig {
    pub schema_version: u32,
    pub modules: Vec<TopBarModuleEntry>,
}

impl Default for TopBarModulesConfig {
    fn default() -> Self {
        Self::default_minimal()
    }
}

impl TopBarModulesConfig {
    /// Default minimal TopBar layout (<= 8 always-visible modules + contextual + CC-only hidden).
    pub fn default_minimal() -> Self {
        let modules = TopBarModuleId::ALL
            .iter()
            .enumerate()
            .map(|(order, id)| TopBarModuleEntry {
                id: id.as_str().to_string(),
                order,
                mode: id.default_mode(),
                prefs: None,
            })
            .collect();
        Self {
            schema_version: TOPBAR_MODULES_SCHEMA_VERSION,
            modules,
        }
    }

    pub fn normalize_order(&mut self) {
        self.modules.sort_by_key(|m| m.order);
        for (i, m) in self.modules.iter_mut().enumerate() {
            m.order = i;
        }
    }

    pub fn parse_and_migrate(raw: &str) -> Result<(Self, bool), String> {
        let root = parse_json(raw)?;
        let obj = root
            .as_object()
            .ok_or_else(|| "TopBar modules root must be a JSON object".to_string())?;

        let raw_ver = obj
            .get("schema_version")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        let mut migrated = raw_ver < TOPBAR_MODULES_SCHEMA_VERSION;

        let arr = obj
            .get("modules")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "Missing 'modules' array in topbar_modules.json".to_string())?;

        let mut seen = HashSet::new();
        let mut entries = Vec::with_capacity(arr.len() + TopBarModuleId::ALL.len());
        for (fallback_idx, item) in arr.iter().enumerate() {
            let Some(mobj) = item.as_object() else {
                continue;
            };
            let Some(id_raw) = mobj.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let id = id_raw.trim().to_ascii_lowercase();
            if id.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            let order = mobj
                .get("order")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize)
                .unwrap_or(fallback_idx);
            let default_mode = TopBarModuleId::from_str(&id)
                .map(|m| m.default_mode())
                .unwrap_or(ModuleVisibility::Hidden);
            let mode = mobj
                .get("mode")
                .and_then(|v| v.as_str())
                .and_then(ModuleVisibility::from_str)
                .unwrap_or_else(|| {
                    migrated = true;
                    default_mode
                });
            let prefs = mobj.get("prefs").cloned();
            entries.push(TopBarModuleEntry {
                id,
                order,
                mode,
                prefs,
            });
        }

        // Ensure any newly introduced known modules exist with their default visibility
        let mut next_order = entries.iter().map(|e| e.order + 1).max().unwrap_or(0);
        for known in TopBarModuleId::ALL {
            let key = known.as_str();
            if !seen.contains(key) {
                migrated = true;
                entries.push(TopBarModuleEntry {
                    id: key.to_string(),
                    order: next_order,
                    mode: known.default_mode(),
                    prefs: None,
                });
                next_order += 1;
            }
        }

        let mut cfg = Self {
            schema_version: TOPBAR_MODULES_SCHEMA_VERSION,
            modules: entries,
        };
        cfg.normalize_order();
        Ok((cfg, migrated))
    }

    pub fn to_json_pretty(&self) -> String {
        let modules_arr = self
            .modules
            .iter()
            .map(|m| {
                let mut obj = HashMap::new();
                obj.insert("id".to_string(), JsonValue::String(m.id.clone()));
                obj.insert("order".to_string(), JsonValue::Number(m.order as f64));
                obj.insert(
                    "mode".to_string(),
                    JsonValue::String(m.mode.as_str().to_string()),
                );
                if let Some(ref p) = m.prefs {
                    obj.insert("prefs".to_string(), p.clone());
                }
                JsonValue::Object(obj)
            })
            .collect();

        let mut root = HashMap::new();
        root.insert(
            "schema_version".to_string(),
            JsonValue::Number(self.schema_version as f64),
        );
        root.insert("modules".to_string(), JsonValue::Array(modules_arr));
        to_json_string_pretty(&JsonValue::Object(root))
    }

    pub fn load_from_path(path: &Path) -> Result<(Self, bool), String> {
        let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
        Self::parse_and_migrate(&raw)
    }

    pub fn save_to_path_atomic(&self, path: &Path, bak_path: Option<&Path>) -> Result<(), String> {
        if AppConfig::is_uninstalling() {
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        if let Some(bak) = bak_path {
            if path.exists() {
                let _ = fs::copy(path, bak);
            }
        }
        let json = self.to_json_pretty();
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, &json).map_err(|e| e.to_string())?;
        fs::rename(&tmp, path)
            .or_else(|_| {
                let _ = fs::remove_file(&tmp);
                fs::write(path, &json)
            })
            .map_err(|e| e.to_string())
    }

    pub fn save_atomic(&self) -> Result<(), String> {
        let p = paths::current_paths();
        let path = p.topbar_modules_path();
        let bak = p.topbar_modules_backup_path();
        self.save_to_path_atomic(&path, Some(&bak))
    }

    pub fn load_or_create() -> Self {
        let p = paths::current_paths();
        let path = p.topbar_modules_path();
        let bak = p.topbar_modules_backup_path();
        if path.exists() {
            match Self::load_from_path(&path) {
                Ok((cfg, migrated)) => {
                    if migrated {
                        let _ = cfg.save_to_path_atomic(&path, Some(&bak));
                    }
                    return cfg;
                }
                Err(_) => {
                    let corrupt = path.with_extension("corrupt.json");
                    let _ = fs::copy(&path, &corrupt);
                }
            }
        }
        let def = Self::default_minimal();
        let _ = def.save_to_path_atomic(&path, None);
        def
    }

    pub fn mode_of(&self, id: TopBarModuleId) -> ModuleVisibility {
        let target = id.as_str();
        self.modules
            .iter()
            .find(|m| m.id == target)
            .map(|m| m.mode)
            .unwrap_or_else(|| id.default_mode())
    }

    pub fn is_visible(&self, id: TopBarModuleId, context_active: bool) -> bool {
        match self.mode_of(id) {
            ModuleVisibility::Show => true,
            ModuleVisibility::Contextual => context_active,
            ModuleVisibility::Hidden => false,
        }
    }

    pub fn set_mode(&mut self, id: &str, mode: ModuleVisibility) {
        if let Some(m) = self.modules.iter_mut().find(|m| m.id == id) {
            m.mode = mode;
        }
    }

    pub fn move_module(&mut self, from_idx: usize, to_idx: usize) {
        if from_idx >= self.modules.len() || to_idx >= self.modules.len() || from_idx == to_idx {
            return;
        }
        let item = self.modules.remove(from_idx);
        self.modules.insert(to_idx, item);
        for (i, m) in self.modules.iter_mut().enumerate() {
            m.order = i;
        }
    }

    /// Returns all known right-side / center modules ordered left-to-right by `order`.
    pub fn right_side_ordered(&self) -> Vec<TopBarModuleId> {
        let mut pairs: Vec<(usize, TopBarModuleId)> = self
            .modules
            .iter()
            .filter_map(|m| {
                let id = TopBarModuleId::from_str(&m.id)?;
                if id.is_left_zone() {
                    None
                } else {
                    Some((m.order, id))
                }
            })
            .collect();
        pairs.sort_by_key(|(ord, _)| *ord);
        pairs.into_iter().map(|(_, id)| id).collect()
    }

    pub fn always_visible_count(&self) -> usize {
        self.modules
            .iter()
            .filter(|m| m.mode == ModuleVisibility::Show)
            .count()
    }

    pub fn contextual_count(&self) -> usize {
        self.modules
            .iter()
            .filter(|m| m.mode == ModuleVisibility::Contextual)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_minimal_has_at_most_eight_always_visible_modules() {
        let cfg = TopBarModulesConfig::default_minimal();
        assert_eq!(cfg.always_visible_count(), 8);
        assert!(cfg.is_visible(TopBarModuleId::Logo, false));
        assert!(cfg.is_visible(TopBarModuleId::Clock, false));
        assert!(!cfg.is_visible(TopBarModuleId::Microphone, false));
        assert!(cfg.is_visible(TopBarModuleId::Microphone, true));
        assert!(!cfg.is_visible(TopBarModuleId::Display, true));
    }

    #[test]
    fn roundtrip_preserves_unknown_modules_and_custom_modes() {
        let raw = r#"{
          "schema_version": 0,
          "modules": [
            { "id": "bluetooth", "order": 0, "mode": "show" },
            { "id": "custom_plugin_weather", "order": 1, "mode": "show", "prefs": { "unit": "C" } },
            { "id": "wifi", "order": 2, "mode": "hidden" }
          ]
        }"#;
        let (cfg, migrated) = TopBarModulesConfig::parse_and_migrate(raw).unwrap();
        assert!(migrated);
        assert_eq!(cfg.schema_version, TOPBAR_MODULES_SCHEMA_VERSION);
        assert_eq!(cfg.mode_of(TopBarModuleId::Bluetooth), ModuleVisibility::Show);
        assert!(cfg.is_visible(TopBarModuleId::Bluetooth, false));
        assert!(!cfg.is_visible(TopBarModuleId::Wifi, true));

        let unknown = cfg
            .modules
            .iter()
            .find(|m| m.id == "custom_plugin_weather")
            .unwrap();
        assert_eq!(
            unknown.prefs.as_ref().and_then(|p| p.get("unit")).and_then(|u| u.as_str()),
            Some("C")
        );

        let serialized = cfg.to_json_pretty();
        let (reloaded, migrated2) = TopBarModulesConfig::parse_and_migrate(&serialized).unwrap();
        assert!(!migrated2);
        assert_eq!(cfg, reloaded);
    }

    #[test]
    fn move_module_reorders_cleanly_and_updates_right_side_list() {
        let mut cfg = TopBarModulesConfig::default_minimal();
        let wifi_pos = cfg
            .modules
            .iter()
            .position(|m| m.id == "wifi")
            .unwrap();
        let clock_pos = cfg
            .modules
            .iter()
            .position(|m| m.id == "clock")
            .unwrap();
        cfg.move_module(clock_pos, wifi_pos);
        let right = cfg.right_side_ordered();
        let r_clock = right.iter().position(|m| *m == TopBarModuleId::Clock).unwrap();
        let r_wifi = right.iter().position(|m| *m == TopBarModuleId::Wifi).unwrap();
        assert!(r_clock < r_wifi);
    }

    #[test]
    fn corrupt_json_recovers_with_backup_and_default() {
        let dir = std::env::temp_dir().join(format!(
            "glass_topbar_mod_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("topbar_modules.json");
        fs::write(&path, "{ invalid json !!!").unwrap();

        assert!(TopBarModulesConfig::load_from_path(&path).is_err());
        let def = TopBarModulesConfig::default_minimal();
        def.save_to_path_atomic(&path, None).unwrap();
        let (loaded, migrated) = TopBarModulesConfig::load_from_path(&path).unwrap();
        assert!(!migrated);
        assert_eq!(loaded.always_visible_count(), 8);
        let _ = fs::remove_dir_all(&dir);
    }
}
