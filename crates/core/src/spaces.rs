//! Lightweight Biomes-inspired App Grid Layouts (`Data/spaces.toml`).
//! Each Space stores normalized window rects (`0.0..=1.0` of a monitor's work area) so layouts
//! stay accurate across DPI scaling and resolution changes.

use crate::paths;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

pub const MAX_SPACES: usize = 24;
pub const MAX_SLOTS_PER_SPACE: usize = 12;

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
        let clamp_origin = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 0.90)
            } else {
                0.0
            }
        };
        let clamp_size = |v: f32, d: f32, max_span: f32| {
            let span = max_span.max(0.10);
            if v.is_finite() {
                v.clamp(0.10, span)
            } else {
                d.clamp(0.10, span)
            }
        };
        self.x = clamp_origin(self.x);
        self.y = clamp_origin(self.y);
        self.w = clamp_size(self.w, 0.5, 1.0 - self.x);
        self.h = clamp_size(self.h, 1.0, 1.0 - self.y);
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
    /// Applies a visual grid preset partitioned per monitor (`monitor_index`), gracefully
    /// wrapping into multi-row grids when a monitor holds more windows than columns and
    /// filling the full work area when a monitor has a single window.
    pub fn apply_preset(&mut self, preset: SpaceGridPreset) {
        if self.slots.is_empty() {
            return;
        }
        let mut by_monitor: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (idx, slot) in self.slots.iter().enumerate() {
            by_monitor.entry(slot.monitor_index).or_default().push(idx);
        }

        for indices in by_monitor.values() {
            let m = indices.len();
            if m == 1 {
                let slot = &mut self.slots[indices[0]];
                slot.x = 0.0;
                slot.y = 0.0;
                slot.w = 1.0;
                slot.h = 1.0;
                slot.clamp_normalized();
                continue;
            }
            match preset {
                SpaceGridPreset::Split5050 => {
                    let cols = 2usize;
                    let rows = m.div_ceil(cols);
                    let rh = 1.0 / rows as f32;
                    for (local_i, &slot_idx) in indices.iter().enumerate() {
                        let row = local_i / cols;
                        let col = local_i % cols;
                        let items_in_row = if row + 1 == rows {
                            m - row * cols
                        } else {
                            cols
                        };
                        let rw = 1.0 / items_in_row as f32;
                        let slot = &mut self.slots[slot_idx];
                        slot.x = col as f32 * rw;
                        slot.y = row as f32 * rh;
                        slot.w = rw;
                        slot.h = rh;
                        slot.clamp_normalized();
                    }
                }
                SpaceGridPreset::ThreeColumns => {
                    let cols = m.min(3);
                    let rows = m.div_ceil(cols);
                    let rh = 1.0 / rows as f32;
                    for (local_i, &slot_idx) in indices.iter().enumerate() {
                        let row = local_i / cols;
                        let col = local_i % cols;
                        let items_in_row = if row + 1 == rows {
                            m - row * cols
                        } else {
                            cols
                        };
                        let rw = 1.0 / items_in_row as f32;
                        let slot = &mut self.slots[slot_idx];
                        slot.x = col as f32 * rw;
                        slot.y = row as f32 * rh;
                        slot.w = rw;
                        slot.h = rh;
                        slot.clamp_normalized();
                    }
                }
                SpaceGridPreset::MainAndSide => {
                    let side_count = (m - 1).max(1) as f32;
                    for (local_i, &slot_idx) in indices.iter().enumerate() {
                        let slot = &mut self.slots[slot_idx];
                        if local_i == 0 {
                            slot.x = 0.0;
                            slot.y = 0.0;
                            slot.w = 0.65;
                            slot.h = 1.0;
                        } else {
                            let side_idx = (local_i - 1) as f32;
                            slot.x = 0.65;
                            slot.y = side_idx / side_count;
                            slot.w = 0.35;
                            slot.h = 1.0 / side_count;
                        }
                        slot.clamp_normalized();
                    }
                }
            }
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
        let mut store: Self = parse_spaces_toml(&raw).unwrap_or_default();
        store.sanitize();
        store
    }

    pub fn save_atomic(&self) -> Result<(), String> {
        if crate::config::AppConfig::is_uninstalling() {
            return Ok(());
        }
        let path = Self::file_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("tmp");
        {
            let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
            f.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
            let _ = f.sync_all();
        }
        if fs::rename(&tmp, &path).is_err() {
            // Windows AV/indexer can briefly hold the destination; fall back to direct overwrite.
            fs::write(&path, body.as_bytes()).map_err(|e| e.to_string())?;
            let _ = fs::remove_file(&tmp);
        }
        Ok(())
    }

    /// Adds a new Space layout, returning `None` if the `MAX_SPACES` (24) limit is reached.
    pub fn try_add_space(&mut self, name: String, mut slots: Vec<SpaceWindowSlot>) -> Option<u64> {
        if self.spaces.len() >= MAX_SPACES {
            return None;
        }
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        for s in &mut slots {
            s.clamp_normalized();
        }
        slots.truncate(MAX_SLOTS_PER_SPACE);
        self.spaces.push(SpaceProfile { id, name, slots });
        Some(id)
    }

    pub fn add_space(&mut self, name: String, slots: Vec<SpaceWindowSlot>) -> u64 {
        self.try_add_space(name, slots).unwrap_or(0)
    }

    pub fn remove_space(&mut self, id: u64) -> bool {
        let before = self.spaces.len();
        self.spaces.retain(|s| s.id != id);
        self.spaces.len() != before
    }

    fn sanitize(&mut self) {
        self.spaces.truncate(MAX_SPACES);
        let mut max_id = 1u64;
        for sp in &mut self.spaces {
            sp.slots.truncate(MAX_SLOTS_PER_SPACE);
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

fn parse_spaces_toml(raw: &str) -> Option<SpacesStore> {
    toml::from_str::<SpacesStore>(raw).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_slot(exe: &str, mon: usize) -> SpaceWindowSlot {
        SpaceWindowSlot {
            exe_path: exe.into(),
            title_hint: String::new(),
            monitor_index: mon,
            x: 0.0,
            y: 0.0,
            w: 0.5,
            h: 0.5,
        }
    }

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

    #[test]
    fn clamp_normalized_guarantees_minimum_span_even_at_edge_origin() {
        let mut s = SpaceWindowSlot {
            exe_path: "a.exe".into(),
            title_hint: String::new(),
            monitor_index: 0,
            x: 1.0,
            y: 1.5,
            w: 0.01,
            h: f32::INFINITY,
        };
        s.clamp_normalized();
        assert!(s.x <= 0.90 && s.y <= 0.90);
        assert!(s.w >= 0.10 && s.x + s.w <= 1.0 + 1e-5);
        assert!(s.h >= 0.10 && s.y + s.h <= 1.0 + 1e-5);
    }

    #[test]
    fn presets_partition_per_monitor_and_wrap_multi_row() {
        let mut sp = SpaceProfile {
            id: 1,
            name: "Multi".into(),
            slots: vec![
                mk_slot("a.exe", 0),
                mk_slot("b.exe", 0),
                mk_slot("c.exe", 0),
                mk_slot("d.exe", 0),
                mk_slot("e.exe", 1),
            ],
        };
        sp.apply_preset(SpaceGridPreset::Split5050);
        // Monitor 0 has 4 slots -> 2x2 grid without overlap
        assert!((sp.slots[0].x - 0.0).abs() < 1e-4 && (sp.slots[0].y - 0.0).abs() < 1e-4);
        assert!((sp.slots[1].x - 0.5).abs() < 1e-4 && (sp.slots[1].y - 0.0).abs() < 1e-4);
        assert!((sp.slots[2].x - 0.0).abs() < 1e-4 && (sp.slots[2].y - 0.5).abs() < 1e-4);
        assert!((sp.slots[3].x - 0.5).abs() < 1e-4 && (sp.slots[3].y - 0.5).abs() < 1e-4);
        // Monitor 1 has 1 slot -> fills full monitor work area
        assert!((sp.slots[4].w - 1.0).abs() < 1e-4 && (sp.slots[4].h - 1.0).abs() < 1e-4);
    }

    #[test]
    fn try_add_space_enforces_24_space_cap_without_silent_drop() {
        let mut store = SpacesStore::default();
        for i in 0..MAX_SPACES {
            assert!(store
                .try_add_space(format!("S{i}"), vec![mk_slot("a.exe", 0)])
                .is_some());
        }
        assert!(store
            .try_add_space("Overflow".into(), vec![mk_slot("a.exe", 0)])
            .is_none());
        assert_eq!(store.spaces.len(), MAX_SPACES);
    }
}
