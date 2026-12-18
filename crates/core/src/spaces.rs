//! Lightweight Biomes-inspired App Grid Layouts (`Data/spaces.json`).
//! Each Space stores normalized window rects (`0.0..=1.0` of a monitor's work area) so layouts
//! stay accurate across DPI scaling and resolution changes.

use crate::paths;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpaceWindowSlot {
    pub exe_path: String,
    #[serde(default)]
    pub title_hint: String,
    #[serde(default)]
    pub monitor_index: usize,
    /// Normalized `[0.0..=1.0]` position and size relative to monitor `work_rect`.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl SpaceWindowSlot {
    pub fn clamp_normalized(&mut self) {
        let clamp01 = |v: f32, d: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { d };
        self.x = clamp01(self.x, 0.0);
        self.y = clamp01(self.y, 0.0);
        self.w = clamp01(self.w, 0.5).max(0.10).min(1.0 - self.x);
        self.h = clamp01(self.h, 1.0).max(0.10).min(1.0 - self.y);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpaceProfile {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub slots: Vec<SpaceWindowSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceGridPreset {
    Split5050,
    ThreeColumns,
    MainAndSide,
}

impl SpaceProfile {
    /// Applies a simple visual grid preset evenly across all slots in this Space.
    pub fn apply_preset(&mut self, preset: SpaceGridPreset) {
        let n = self.slots.len();
        if n == 0 {
            return;
        }
        for (i, slot) in self.slots.iter_mut().enumerate() {
            match preset {
                SpaceGridPreset::Split5050 => {
                    slot.x = if i % 2 == 0 { 0.0 } else { 0.5 };
                    slot.y = 0.0;
                    slot.w = 0.5;
                    slot.h = 1.0;
                }
                SpaceGridPreset::ThreeColumns => {
                    let col = (i % 3) as f32;
                    slot.x = col / 3.0;
                    slot.y = 0.0;
                    slot.w = 1.0 / 3.0;
                    slot.h = 1.0;
                }
                SpaceGridPreset::MainAndSide => {
                    if i == 0 {
                        slot.x = 0.0;
                        slot.y = 0.0;
                        slot.w = 0.65;
                        slot.h = 1.0;
                    } else {
                        let side_count = (n - 1).max(1) as f32;
                        let side_idx = (i - 1) as f32;
                        slot.x = 0.65;
                        slot.y = side_idx / side_count;
                        slot.w = 0.35;
                        slot.h = 1.0 / side_count;
                    }
                }
            }
            slot.clamp_normalized();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpacesStore {
    #[serde(default = "default_next_space_id")]
    pub next_id: u64,
    #[serde(default)]
    pub spaces: Vec<SpaceProfile>,
}

fn default_next_space_id() -> u64 {
    1
}

impl Default for SpacesStore {
    fn default() -> Self {
        Self {
            next_id: 1,
            spaces: Vec::new(),
        }
    }
}

impl SpacesStore {
    pub fn file_path() -> PathBuf {
        paths::data_dir().join("spaces.toml")
    }

    pub fn load() -> Self {
        let path = Self::file_path();
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut store: Self = serde_json_minimal_parse(&raw).unwrap_or_default();
        store.sanitize();
        store
    }

    pub fn save_atomic(&self) -> Result<(), String> {
        let path = Self::file_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, body).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn add_space(&mut self, name: String, mut slots: Vec<SpaceWindowSlot>) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        for s in &mut slots {
            s.clamp_normalized();
        }
        slots.truncate(12);
        self.spaces.push(SpaceProfile { id, name, slots });
        if self.spaces.len() > 24 {
            self.spaces.truncate(24);
        }
        id
    }

    pub fn remove_space(&mut self, id: u64) -> bool {
        let before = self.spaces.len();
        self.spaces.retain(|s| s.id != id);
        self.spaces.len() != before
    }

    fn sanitize(&mut self) {
        self.spaces.truncate(24);
        let mut max_id = 1u64;
        for sp in &mut self.spaces {
            sp.slots.truncate(12);
            for sl in &mut sp.slots {
                sl.clamp_normalized();
            }
            max_id = max_id.max(sp.id.saturating_add(1));
        }
        if self.next_id < max_id {
            self.next_id = max_id;
        }
    }
}

fn serde_json_minimal_parse(raw: &str) -> Option<SpacesStore> {
    toml::from_str::<SpacesStore>(raw).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_presets_produce_valid_normalized_rects() {
        let mut store = SpacesStore::default();
        let id = store.add_space(
            "Focus".into(),
            vec![
                SpaceWindowSlot {
                    exe_path: "code.exe".into(),
                    title_hint: String::new(),
                    monitor_index: 0,
                    x: 0.0,
                    y: 0.0,
                    w: 1.0,
                    h: 1.0,
                },
                SpaceWindowSlot {
                    exe_path: "chrome.exe".into(),
                    title_hint: String::new(),
                    monitor_index: 0,
                    x: f32::NAN,
                    y: 0.0,
                    w: 2.0,
                    h: 1.0,
                },
                SpaceWindowSlot {
                    exe_path: "discord.exe".into(),
                    title_hint: String::new(),
                    monitor_index: 0,
                    x: 0.0,
                    y: 0.0,
                    w: 0.5,
                    h: 0.5,
                },
            ],
        );
        let sp = store.spaces.iter_mut().find(|s| s.id == id).unwrap();
        sp.apply_preset(SpaceGridPreset::MainAndSide);
        assert!((sp.slots[0].w - 0.65).abs() < 1e-4);
        assert!((sp.slots[1].x - 0.65).abs() < 1e-4);
        assert!((sp.slots[1].h - 0.5).abs() < 1e-4);
        assert!((sp.slots[2].y - 0.5).abs() < 1e-4);

        let serialized = toml::to_string(&store).unwrap();
        let parsed: SpacesStore = toml::from_str(&serialized).unwrap();
        assert_eq!(parsed.spaces.len(), 1);
        assert_eq!(parsed.spaces[0].slots.len(), 3);
    }
}
