//! Lightweight native App Grid Layouts (`Data/spaces.toml`).
//! Each Space stores normalized window rects (`0.0..=1.0` of a monitor's work area) so layouts
//! stay accurate across DPI scaling and resolution changes.

use crate::config::LogLevel;
use crate::logging::log_msg;
use crate::paths;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const MAX_SPACES: usize = 24;
pub const MAX_SLOTS_PER_SPACE: usize = 12;
pub const MAX_SPACE_TEMPLATES: usize = 12;
pub const MAX_ZONES_PER_TEMPLATE: usize = 12;
pub const MIN_ZONE_SPAN: f32 = 0.12;

/// Normalized `[0.0..=1.0]` rectangle inside a monitor's work area, used by customizable
/// Spaces Grid templates and native window-drag snapping.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpaceZoneRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl SpaceZoneRect {
    pub fn clamp_normalized(&mut self) {
        let max_origin = (1.0 - MIN_ZONE_SPAN).max(0.0);
        let clamp_origin = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, max_origin)
            } else {
                0.0
            }
        };
        let clamp_size = |v: f32, fallback: f32, max_span: f32| {
            let span = max_span.max(MIN_ZONE_SPAN);
            if v.is_finite() {
                v.clamp(MIN_ZONE_SPAN, span)
            } else {
                fallback.clamp(MIN_ZONE_SPAN, span)
            }
        };
        self.x = clamp_origin(self.x);
        self.y = clamp_origin(self.y);
        self.w = clamp_size(self.w, 0.5, 1.0 - self.x);
        self.h = clamp_size(self.h, 1.0, 1.0 - self.y);
    }

    /// Converts this normalized zone to physical pixels `(x, y, w, h)` inset by `gap_px`
    /// inside `work = (left, top, right, bottom)`. Supports negative secondary-monitor origins.
    pub fn to_work_area_rect(
        &self,
        work: (i32, i32, i32, i32),
        gap_px: i32,
    ) -> (i32, i32, i32, i32) {
        let mut z = *self;
        z.clamp_normalized();
        let (wl, wt, wr, wb) = work;
        let ww = (wr - wl).max(100);
        let wh = (wb - wt).max(100);
        let g = gap_px.max(0);
        let left = wl + (z.x * ww as f32).round() as i32 + g;
        let top = wt + (z.y * wh as f32).round() as i32 + g;
        let right = wl + ((z.x + z.w) * ww as f32).round() as i32 - g;
        let bottom = wt + ((z.y + z.h) * wh as f32).round() as i32 - g;
        let clamped_l = left.clamp(wl, wr - 1);
        let clamped_t = top.clamp(wt, wb - 1);
        let w = (right - clamped_l).max(64).min(wr - clamped_l);
        let h = (bottom - clamped_t).max(64).min(wb - clamped_t);
        (clamped_l, clamped_t, w, h)
    }

    pub fn contains_norm(&self, nx: f32, ny: f32) -> bool {
        nx.is_finite()
            && ny.is_finite()
            && nx >= self.x
            && nx <= self.x + self.w
            && ny >= self.y
            && ny <= self.y + self.h
    }
}

/// Customizable, replaceable, and deletable Spaces Grid template stored in `Data/spaces.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpaceGridTemplate {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub zones: Vec<SpaceZoneRect>,
}

impl SpaceGridTemplate {
    pub fn sanitize(&mut self) {
        let trimmed = self.name.trim();
        self.name = if trimmed.is_empty() {
            "Grid".to_string()
        } else {
            trimmed.chars().take(40).collect()
        };
        self.zones.truncate(MAX_ZONES_PER_TEMPLATE);
        for z in &mut self.zones {
            z.clamp_normalized();
        }
        if self.zones.is_empty() {
            self.zones.push(SpaceZoneRect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            });
        }
    }
}

/// Default built-in grid templates seeded into new or legacy `spaces.toml` files.
pub fn default_space_templates() -> Vec<SpaceGridTemplate> {
    vec![
        SpaceGridTemplate {
            id: 1,
            name: "50 / 50".into(),
            zones: vec![
                SpaceZoneRect {
                    x: 0.0,
                    y: 0.0,
                    w: 0.5,
                    h: 1.0,
                },
                SpaceZoneRect {
                    x: 0.5,
                    y: 0.0,
                    w: 0.5,
                    h: 1.0,
                },
            ],
        },
        SpaceGridTemplate {
            id: 2,
            name: "3×".into(),
            zones: vec![
                SpaceZoneRect {
                    x: 0.0,
                    y: 0.0,
                    w: 1.0 / 3.0,
                    h: 1.0,
                },
                SpaceZoneRect {
                    x: 1.0 / 3.0,
                    y: 0.0,
                    w: 1.0 / 3.0,
                    h: 1.0,
                },
                SpaceZoneRect {
                    x: 2.0 / 3.0,
                    y: 0.0,
                    w: 1.0 / 3.0,
                    h: 1.0,
                },
            ],
        },
        SpaceGridTemplate {
            id: 3,
            name: "65 / 35".into(),
            zones: vec![
                SpaceZoneRect {
                    x: 0.0,
                    y: 0.0,
                    w: 0.65,
                    h: 1.0,
                },
                SpaceZoneRect {
                    x: 0.65,
                    y: 0.0,
                    w: 0.35,
                    h: 0.5,
                },
                SpaceZoneRect {
                    x: 0.65,
                    y: 0.5,
                    w: 0.35,
                    h: 0.5,
                },
            ],
        },
    ]
}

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

    /// Applies a customizable `SpaceGridTemplate` partitioned per monitor (`monitor_index`),
    /// filling the full work area when a monitor has a single window.
    pub fn apply_template(&mut self, tpl: &SpaceGridTemplate) {
        if self.slots.is_empty() || tpl.zones.is_empty() {
            return;
        }
        let mut by_monitor: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (idx, slot) in self.slots.iter().enumerate() {
            by_monitor.entry(slot.monitor_index).or_default().push(idx);
        }

        for indices in by_monitor.values() {
            if indices.len() == 1 {
                let slot = &mut self.slots[indices[0]];
                slot.x = 0.0;
                slot.y = 0.0;
                slot.w = 1.0;
                slot.h = 1.0;
                slot.clamp_normalized();
                continue;
            }
            for (local_i, &slot_idx) in indices.iter().enumerate() {
                let mut z = tpl.zones[local_i % tpl.zones.len()];
                z.clamp_normalized();
                let slot = &mut self.slots[slot_idx];
                slot.x = z.x;
                slot.y = z.y;
                slot.w = z.w;
                slot.h = z.h;
                slot.clamp_normalized();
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
    #[serde(default = "default_next_template_id")]
    pub next_template_id: u64,
    #[serde(default = "default_space_templates")]
    pub templates: Vec<SpaceGridTemplate>,
    #[serde(default = "default_active_snap_template_id")]
    pub active_snap_template_id: Option<u64>,
    #[serde(default = "default_drag_snap_enabled")]
    pub drag_snap_enabled: bool,
}

fn default_next_space_id() -> u64 {
    1
}

fn default_next_template_id() -> u64 {
    4
}

fn default_active_snap_template_id() -> Option<u64> {
    Some(1)
}

fn default_drag_snap_enabled() -> bool {
    false
}

impl Default for SpacesStore {
    fn default() -> Self {
        Self {
            next_id: 1,
            spaces: Vec::new(),
            next_template_id: default_next_template_id(),
            templates: default_space_templates(),
            active_snap_template_id: default_active_snap_template_id(),
            drag_snap_enabled: default_drag_snap_enabled(),
        }
    }
}

impl SpacesStore {
    pub fn file_path() -> PathBuf {
        paths::current_paths().spaces_path()
    }

    pub fn load() -> Self {
        Self::load_for(&paths::current_paths())
    }

    fn load_for(p: &paths::ResolvedPaths) -> Self {
        let raw = fs::read_to_string(p.spaces_path())
            .or_else(|_| fs::read_to_string(p.misplaced_spaces_path()));
        let Ok(raw) = raw else {
            return Self::default();
        };
        let mut store: Self = parse_spaces_toml(&raw).unwrap_or_else(|| {
            // The next save would overwrite the broken file: keep a copy first.
            let copy = p.spaces_path().with_extension("corrupt.toml");
            let outcome = match fs::write(&copy, &raw) {
                Ok(()) => format!("copy kept as {}", copy.display()),
                Err(e) => format!("copy failed: {e}"),
            };
            log_msg(
                LogLevel::Warn,
                "spaces",
                &format!("spaces.toml is damaged, using defaults; {outcome}"),
            );
            Self::default()
        });
        store.sanitize();
        store
    }

    /// Parses a backed-up `spaces.toml`; unlike `load`, a broken file is an error.
    pub(crate) fn parse(raw: &str) -> Result<Self, String> {
        let mut store = toml::from_str::<Self>(raw).map_err(|e| e.to_string())?;
        store.sanitize();
        Ok(store)
    }

    pub fn save_atomic(&self) -> Result<(), String> {
        self.save_to_path(&Self::file_path())
    }

    pub(crate) fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if crate::config::AppConfig::is_uninstalling() {
            return Ok(());
        }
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
        if fs::rename(&tmp, path).is_err() {
            // Windows AV/indexer can briefly hold the destination; fall back to direct overwrite.
            fs::write(path, body.as_bytes()).map_err(|e| e.to_string())?;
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

    pub fn active_snap_template(&self) -> Option<&SpaceGridTemplate> {
        self.active_snap_template_id
            .and_then(|id| self.templates.iter().find(|t| t.id == id))
            .or_else(|| self.templates.first())
    }

    pub fn set_active_snap_template(&mut self, id: u64) -> bool {
        if self.templates.iter().any(|t| t.id == id) {
            self.active_snap_template_id = Some(id);
            true
        } else {
            false
        }
    }

    pub fn try_add_template(&mut self, name: String, zones: Vec<SpaceZoneRect>) -> Option<u64> {
        if self.templates.len() >= MAX_SPACE_TEMPLATES {
            return None;
        }
        let id = self.next_template_id.max(1);
        self.next_template_id = id.saturating_add(1);
        let mut tpl = SpaceGridTemplate { id, name, zones };
        tpl.sanitize();
        self.templates.push(tpl);
        self.active_snap_template_id = Some(id);
        Some(id)
    }

    pub fn replace_template(&mut self, id: u64, name: String, zones: Vec<SpaceZoneRect>) -> bool {
        if let Some(existing) = self.templates.iter_mut().find(|t| t.id == id) {
            existing.name = name;
            existing.zones = zones;
            existing.sanitize();
            true
        } else {
            false
        }
    }

    /// Removes a template while preserving at least one template in the store.
    pub fn remove_template(&mut self, id: u64) -> bool {
        if self.templates.len() <= 1 {
            return false;
        }
        let before = self.templates.len();
        self.templates.retain(|t| t.id != id);
        if self.templates.len() == before {
            return false;
        }
        if self.active_snap_template_id == Some(id) {
            self.active_snap_template_id = self.templates.first().map(|t| t.id);
        }
        true
    }

    pub fn reset_default_templates(&mut self) {
        self.templates = default_space_templates();
        self.next_template_id = default_next_template_id();
        self.active_snap_template_id = default_active_snap_template_id();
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

        if self.templates.is_empty() {
            self.templates = default_space_templates();
        }
        self.templates.truncate(MAX_SPACE_TEMPLATES);
        let mut max_tpl_id = 1u64;
        for tpl in &mut self.templates {
            tpl.sanitize();
            max_tpl_id = max_tpl_id.max(tpl.id.saturating_add(1));
        }
        if self.next_template_id < max_tpl_id {
            self.next_template_id = max_tpl_id;
        }
        let active_valid = self
            .active_snap_template_id
            .map(|id| self.templates.iter().any(|t| t.id == id))
            .unwrap_or(false);
        if !active_valid {
            self.active_snap_template_id = self.templates.first().map(|t| t.id);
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

    #[test]
    fn legacy_spaces_toml_loads_default_templates_and_drag_snap() {
        let legacy = r#"
next_id = 2

[[spaces]]
id = 1
name = "Legacy"

[[spaces.slots]]
exe_path = "code.exe"
monitor_index = 0
x = 0.0
y = 0.0
w = 0.5
h = 1.0
"#;
        let mut store: SpacesStore = toml::from_str(legacy).unwrap();
        store.sanitize();
        assert_eq!(store.spaces.len(), 1);
        assert_eq!(store.templates.len(), 3);
        assert!(!store.drag_snap_enabled);
        assert_eq!(store.active_snap_template_id, Some(1));
        assert_eq!(store.active_snap_template().unwrap().name, "50 / 50");
        assert!(store.next_template_id >= 4);
    }

    #[test]
    fn spaces_grid_drag_snap_is_disabled_by_default() {
        let store = SpacesStore::default();
        assert!(!store.drag_snap_enabled);
    }

    #[test]
    fn template_crud_enforces_cap_and_keeps_at_least_one_template() {
        let mut store = SpacesStore::default();
        assert_eq!(store.templates.len(), 3);

        // Replace built-in template
        let custom_zones = vec![
            SpaceZoneRect {
                x: 0.0,
                y: 0.0,
                w: 0.7,
                h: 1.0,
            },
            SpaceZoneRect {
                x: 0.7,
                y: 0.0,
                w: 0.3,
                h: 1.0,
            },
        ];
        assert!(store.replace_template(1, "70 / 30".into(), custom_zones.clone()));
        assert_eq!(store.active_snap_template().unwrap().name, "70 / 30");

        // Cap enforcement
        while store.templates.len() < MAX_SPACE_TEMPLATES {
            assert!(store
                .try_add_template("Extra".into(), custom_zones.clone())
                .is_some());
        }
        assert!(store
            .try_add_template("TooMany".into(), custom_zones)
            .is_none());

        // Deleting active falls back; deleting last remaining is refused
        let all_ids: Vec<u64> = store.templates.iter().map(|t| t.id).collect();
        for id in &all_ids[..all_ids.len() - 1] {
            assert!(store.remove_template(*id));
        }
        assert_eq!(store.templates.len(), 1);
        assert!(!store.remove_template(all_ids[all_ids.len() - 1]));
        assert!(store.active_snap_template().is_some());

        store.reset_default_templates();
        assert_eq!(store.templates.len(), 3);
        assert_eq!(store.active_snap_template_id, Some(1));
    }

    #[test]
    fn apply_template_and_work_area_rect_support_negative_monitor_origins() {
        let tpl = SpaceGridTemplate {
            id: 9,
            name: "Main+Stack".into(),
            zones: vec![
                SpaceZoneRect {
                    x: 0.0,
                    y: 0.0,
                    w: 0.6,
                    h: 1.0,
                },
                SpaceZoneRect {
                    x: 0.6,
                    y: 0.0,
                    w: 0.4,
                    h: 0.5,
                },
            ],
        };
        let mut sp = SpaceProfile {
            id: 1,
            name: "Work".into(),
            slots: vec![
                mk_slot("a.exe", 0),
                mk_slot("b.exe", 0),
                mk_slot("c.exe", 1),
            ],
        };
        sp.apply_template(&tpl);
        assert!((sp.slots[0].w - 0.6).abs() < 1e-4);
        assert!((sp.slots[1].x - 0.6).abs() < 1e-4);
        assert!((sp.slots[1].h - 0.5).abs() < 1e-4);
        assert!((sp.slots[2].w - 1.0).abs() < 1e-4);

        let neg_work = (-1920, 32, 0, 1080);
        let (x, y, w, h) = tpl.zones[0].to_work_area_rect(neg_work, 6);
        assert!(x >= neg_work.0 && y >= neg_work.1);
        assert!(x + w <= neg_work.2 && y + h <= neg_work.3);
        assert!(w > 1000 && h > 900);
    }
}
