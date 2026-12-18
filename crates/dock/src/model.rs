use glass_core::{AppConfig, PinnedApp, Spring, SpringConfig};
use glass_win_shell::WindowInfo;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockItemKind {
    StartMenu,
    Launchpad,
    Search,
    Pinned { path: String, args: String },
    RunningApp { exe_path: String },
    Calendar,
    MinimizedWindow { hwnd: isize, exe_path: String },
    Separator,
    UserSeparator { pinned_idx: usize },
    RecycleBin,
}

#[derive(Debug, Clone)]
pub struct DockItem {
    pub id: String,
    pub label: String,
    pub kind: DockItemKind,
    pub icon_key: String,
    pub windows: Vec<WindowInfo>,
    pub size_spring: Spring,
    pub bounce_spring: Spring,
    pub layout_cx: f32,
    pub layout_bottom: f32,
    pub layout_size: f32,
}

impl DockItem {
    pub fn is_running(&self) -> bool {
        !self.windows.is_empty()
    }

    pub fn is_active(&self) -> bool {
        self.windows.iter().any(|w| w.is_active)
    }

    pub fn is_separator(&self) -> bool {
        matches!(
            self.kind,
            DockItemKind::Separator | DockItemKind::UserSeparator { .. }
        )
    }

    pub fn primary_hwnd(&self) -> Option<isize> {
        self.windows
            .iter()
            .find(|w| w.is_active)
            .or_else(|| self.windows.iter().find(|w| !w.is_minimized))
            .or_else(|| self.windows.first())
            .map(|w| w.hwnd)
    }
}

pub struct DockLayoutMetrics {
    pub pill_left: f32,
    pub pill_top: f32,
    pub pill_width: f32,
    pub pill_height: f32,
}

/// Computes the concentric inner icon corner radius from the outer Dock pill radius,
/// edge padding, and icon size (`R_outer = R_inner + padding`, clamped to `[4.0, icon_size * 0.36]`).
pub fn concentric_inner_radius(outer_radius: f32, edge_padding: f32, icon_size: f32) -> f32 {
    (outer_radius - edge_padding).clamp(4.0, (icon_size * 0.36).max(4.0))
}

pub struct DockModel {
    pub config: AppConfig,
    pub items: Vec<DockItem>,
    pub hovered_index: Option<usize>,
    pub pressed_index: Option<usize>,
    pub mouse_x: Option<f32>,
    pub drop_hover_x: Option<f32>,
    pub dragging_pinned_idx: Option<usize>,
    pub drag_cursor_x: Option<f32>,
    pub preview_visible: bool,
    pub tooltip_alpha: Spring,
    pub tooltip_index: Option<usize>,
    pub visible_slide: Spring,
    pub is_fullscreen_hidden: bool,
    initial_sync_done: bool,
}

fn normalize_app_key(path: &str) -> String {
    let lower = path.trim().to_ascii_lowercase();
    if lower.ends_with(".exe") {
        Path::new(&lower)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&lower)
            .to_string()
    } else {
        lower
    }
}

fn normalize_exe_key(path: &str) -> String {
    normalize_app_key(path)
}

fn alnum_lower(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn exe_stem_from_key(key: &str) -> String {
    let fname = Path::new(key)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(key);
    fname.strip_suffix(".exe").unwrap_or(fname).to_string()
}

/// Extracts `<target>.exe` from Squirrel/launcher args like `--processStart Discord.exe`.
fn extract_process_start_exe(args: &str) -> Option<String> {
    let mut parts = args.split_whitespace();
    while let Some(tok) = parts.next() {
        let low = tok.to_ascii_lowercase();
        if low == "--processstart" || low == "--process-start" {
            if let Some(next) = parts.next() {
                let exe = next.trim_matches('"').trim().to_ascii_lowercase();
                if exe.ends_with(".exe") {
                    return Some(normalize_exe_key(&exe));
                }
            }
        } else if let Some(val) = low
            .strip_prefix("--processstart=")
            .or_else(|| low.strip_prefix("--process-start="))
        {
            let exe = val.trim_matches('"').trim();
            if exe.ends_with(".exe") {
                return Some(normalize_exe_key(exe));
            }
        }
    }
    None
}

/// Resolves whether a live window group matches an existing `PinnedApp` entry —
/// handles `.exe`, Squirrel `Update.exe --processStart`, `.lnk` shortcuts, and
/// `shell:AppsFolder\` UWP/Store AUMIDs without merging unrelated apps.
fn pinned_matches_group(pinned: &PinnedApp, group_key: &str, sample: &WindowInfo) -> bool {
    let norm_path = normalize_exe_key(&pinned.path);
    if norm_path == group_key {
        return true;
    }
    if let Some(target_exe) = extract_process_start_exe(&pinned.args) {
        if target_exe == group_key {
            return true;
        }
    }
    if let Some(ref ic) = pinned.icon_path {
        let ic_low = ic.trim().to_ascii_lowercase();
        if ic_low.ends_with(".exe") && normalize_exe_key(&ic_low) == group_key {
            return true;
        }
    }

    let low_path = pinned.path.trim().to_ascii_lowercase();
    let is_shortcut_or_aumid = low_path.ends_with(".lnk")
        || low_path.ends_with(".appref-ms")
        || low_path.starts_with("shell:appsfolder\\");
    if is_shortcut_or_aumid {
        let g_stem = alnum_lower(&exe_stem_from_key(group_key));
        let w_name = alnum_lower(&sample.exe_name);
        let p_name = alnum_lower(&pinned.name);
        if g_stem.len() >= 3 && (p_name == g_stem || (!w_name.is_empty() && p_name == w_name)) {
            return true;
        }
        if low_path.ends_with(".lnk") {
            let l_stem = Path::new(&low_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(alnum_lower)
                .unwrap_or_default();
            if g_stem.len() >= 3 && l_stem == g_stem {
                return true;
            }
        }
        if low_path.starts_with("shell:appsfolder\\") && g_stem.len() >= 4 {
            let aumid_alnum = alnum_lower(&low_path["shell:appsfolder\\".len()..]);
            if aumid_alnum.contains(&g_stem) {
                return true;
            }
        }
    }
    false
}

impl DockModel {
    pub fn new(config: AppConfig) -> Self {
        let slide_cfg = SpringConfig::scaled_slide(config.dock.slide_speed);
        let mut model = Self {
            config,
            items: Vec::new(),
            hovered_index: None,
            pressed_index: None,
            mouse_x: None,
            drop_hover_x: None,
            dragging_pinned_idx: None,
            drag_cursor_x: None,
            preview_visible: false,
            tooltip_alpha: Spring::new(0.0, SpringConfig::MACOS_FADE),
            tooltip_index: None,
            visible_slide: Spring::new(0.0, slide_cfg),
            is_fullscreen_hidden: false,
            initial_sync_done: false,
        };
        model.sync_windows(&[]);
        model.initial_sync_done = true;
        model
    }

    /// Synchronizes live Windows apps into Dock items with **stable horizontal ordering**
    /// (never reshuffling unpinned icons when Z-order/focus changes).
    /// Returns `true` only if visible items, running/active state, or window counts changed.
    pub fn sync_windows(&mut self, live_windows: &[WindowInfo]) -> bool {
        let prev_sig: Vec<(String, String, bool, bool, usize)> = self
            .items
            .iter()
            .map(|it| {
                (
                    it.id.clone(),
                    it.label.clone(),
                    it.is_running(),
                    it.is_active(),
                    it.windows.len(),
                )
            })
            .collect();

        // Remember previous visual order for unpinned running apps & minimized tiles so
        // EnumWindows Z-order fluctuations never cause icons to jump or twitch!
        let prev_run_order: Vec<String> = self
            .items
            .iter()
            .filter_map(|it| it.id.strip_prefix("run:").map(|s| s.to_string()))
            .collect();
        let prev_min_order: Vec<isize> = self
            .items
            .iter()
            .filter_map(|it| match it.kind {
                DockItemKind::MinimizedWindow { hwnd, .. } => Some(hwnd),
                _ => None,
            })
            .collect();

        let old_springs: HashMap<String, (Spring, Spring)> = self
            .items
            .iter()
            .map(|item| (item.id.clone(), (item.size_spring, item.bounce_spring)))
            .collect();

        let base_size = self.config.dock.icon_size;

        let mut groups: HashMap<String, Vec<WindowInfo>> = HashMap::new();
        let mut live_group_order: Vec<String> = Vec::new();

        for w in live_windows {
            let key = if !w.exe_path.is_empty() {
                normalize_exe_key(&w.exe_path)
            } else {
                format!("hwnd:{}", w.hwnd)
            };
            if !groups.contains_key(&key) {
                live_group_order.push(key.clone());
            }
            groups.entry(key).or_default().push(w.clone());
        }

        // Preserve existing order first, append genuinely new apps at the end
        let mut group_order: Vec<String> = Vec::with_capacity(live_group_order.len());
        for old_k in &prev_run_order {
            if groups.contains_key(old_k) && !group_order.contains(old_k) {
                group_order.push(old_k.clone());
            }
        }
        for k in live_group_order {
            if !group_order.contains(&k) {
                group_order.push(k);
            }
        }

        let mut new_items: Vec<DockItem> = Vec::new();
        let mut consumed_keys: HashMap<String, bool> = HashMap::new();

        let animate_new = self.initial_sync_done;
        let make_springs = |id: &str| -> (Spring, Spring) {
            if let Some(&(s, b)) = old_springs.get(id) {
                (s, b)
            } else {
                let mut sz = Spring::new(
                    if animate_new {
                        base_size * 0.45
                    } else {
                        base_size
                    },
                    SpringConfig::MACOS_MAGNIFY,
                );
                sz.set_target(base_size);
                (sz, Spring::new(0.0, SpringConfig::MACOS_BOUNCE))
            }
        };

        // 0a. Start Menu button (leftmost, matching user's screenshot)
        if self.config.dock.show_start_button {
            let (s, b) = make_springs("sys:start");
            new_items.push(DockItem {
                id: "sys:start".to_string(),
                label: "Start Menu".to_string(),
                kind: DockItemKind::StartMenu,
                icon_key: String::new(),
                windows: Vec::new(),
                size_spring: s,
                bounce_spring: b,
                layout_cx: 0.0,
                layout_bottom: 0.0,
                layout_size: base_size,
            });
        }

        // 0b. Launchpad button (second from left, matching user's screenshot)
        if self.config.dock.show_launchpad_button {
            let (s, b) = make_springs("sys:launchpad");
            new_items.push(DockItem {
                id: "sys:launchpad".to_string(),
                label: "Launchpad".to_string(),
                kind: DockItemKind::Launchpad,
                icon_key: String::new(),
                windows: Vec::new(),
                size_spring: s,
                bounce_spring: b,
                layout_cx: 0.0,
                layout_bottom: 0.0,
                layout_size: base_size,
            });
        }

        // 0c. Spotlight Search button (instant Start-like search right in the Dock)
        if self.config.dock.show_search_button && self.config.general.spotlight_enabled {
            let (s, b) = make_springs("sys:search");
            new_items.push(DockItem {
                id: "sys:search".to_string(),
                label: "Search".to_string(),
                kind: DockItemKind::Search,
                icon_key: String::new(),
                windows: Vec::new(),
                size_spring: s,
                bounce_spring: b,
                layout_cx: 0.0,
                layout_bottom: 0.0,
                layout_size: base_size,
            });
        }

        // 1. Pinned apps & user-inserted custom separators
        for (pinned_idx, pinned) in self.config.dock.pinned_apps.iter().enumerate() {
            if pinned.is_separator() {
                new_items.push(DockItem {
                    id: format!("usep:{pinned_idx}"),
                    label: String::new(),
                    kind: DockItemKind::UserSeparator { pinned_idx },
                    icon_key: String::new(),
                    windows: Vec::new(),
                    size_spring: Spring::new(14.0, SpringConfig::MACOS_MAGNIFY),
                    bounce_spring: Spring::new(0.0, SpringConfig::MACOS_BOUNCE),
                    layout_cx: 0.0,
                    layout_bottom: 0.0,
                    layout_size: 14.0,
                });
                continue;
            }
            let norm = extract_process_start_exe(&pinned.args)
                .unwrap_or_else(|| normalize_exe_key(&pinned.path));
            let id = format!("pinned:{}", norm);
            let mut windows = Vec::new();
            if let Some(ws) = groups.get(&norm) {
                windows = ws.clone();
                consumed_keys.insert(norm.clone(), true);
            } else {
                // Match legacy/Launchpad .lnk, Squirrel Update.exe, or Store shell:AppsFolder\ pins
                let matched_key = group_order.iter().find(|k| {
                    !consumed_keys.contains_key(*k)
                        && groups
                            .get(*k)
                            .and_then(|ws| ws.first())
                            .map(|sample| pinned_matches_group(pinned, k, sample))
                            .unwrap_or(false)
                });
                if let Some(mk) = matched_key {
                    if let Some(ws) = groups.get(mk) {
                        windows = ws.clone();
                        consumed_keys.insert(mk.clone(), true);
                    }
                }
            }

            let (size_spring, bounce_spring) = make_springs(&id);
            new_items.push(DockItem {
                id,
                label: pinned.name.clone(),
                kind: DockItemKind::Pinned {
                    path: pinned.path.clone(),
                    args: pinned.args.clone(),
                },
                icon_key: pinned
                    .icon_path
                    .clone()
                    .unwrap_or_else(|| pinned.path.clone()),
                windows,
                size_spring,
                bounce_spring,
                layout_cx: 0.0,
                layout_bottom: 0.0,
                layout_size: base_size,
            });
        }

        // 2. Unpinned running apps
        let mut unpinned_running = Vec::new();
        for key in group_order {
            if consumed_keys.contains_key(&key) {
                continue;
            }
            if let Some(wins) = groups.remove(&key) {
                if let Some(first) = wins.first() {
                    let id = format!("run:{}", key);
                    let (size_spring, bounce_spring) = make_springs(&id);
                    let icon_key = if !first.exe_path.is_empty() {
                        first.exe_path.clone()
                    } else {
                        format!("hwnd:{}", first.hwnd)
                    };
                    unpinned_running.push(DockItem {
                        id,
                        label: first.exe_name.clone(),
                        kind: DockItemKind::RunningApp {
                            exe_path: first.exe_path.clone(),
                        },
                        icon_key,
                        windows: wins,
                        size_spring,
                        bounce_spring,
                        layout_cx: 0.0,
                        layout_bottom: 0.0,
                        layout_size: base_size,
                    });
                }
            }
        }

        if !unpinned_running.is_empty() && !new_items.is_empty() {
            new_items.push(Self::make_separator("sep:running"));
            new_items.extend(unpinned_running);
        }

        // 3. Optional Right Utility Section (hidden by default for a clean, minimal macOS-style Dock)
        if self.config.dock.show_right_section {
            let minimized_list: Vec<&WindowInfo> = if self.config.dock.show_minimized_windows {
                let mut ordered: Vec<&WindowInfo> = Vec::new();
                for old_h in &prev_min_order {
                    if let Some(w) = live_windows
                        .iter()
                        .find(|w| w.is_minimized && w.hwnd == *old_h)
                    {
                        ordered.push(w);
                    }
                }
                for w in live_windows.iter().filter(|w| w.is_minimized) {
                    if !ordered.iter().any(|e| e.hwnd == w.hwnd) {
                        ordered.push(w);
                    }
                }
                ordered.into_iter().take(6).collect()
            } else {
                Vec::new()
            };

            let has_right_section = self.config.dock.show_calendar_tile
                || !minimized_list.is_empty()
                || self.config.dock.show_recycle_bin;
            if has_right_section && !new_items.is_empty() {
                new_items.push(Self::make_separator("sep:right"));
            }

            if self.config.dock.show_calendar_tile {
                let (s, b) = make_springs("sys:calendar");
                new_items.push(DockItem {
                    id: "sys:calendar".to_string(),
                    label: "Calendar".to_string(),
                    kind: DockItemKind::Calendar,
                    icon_key: String::new(),
                    windows: Vec::new(),
                    size_spring: s,
                    bounce_spring: b,
                    layout_cx: 0.0,
                    layout_bottom: 0.0,
                    layout_size: base_size,
                });
            }

            for min_w in minimized_list {
                let id = format!("min:{}", min_w.hwnd);
                let (s, b) = make_springs(&id);
                let icon_key = if !min_w.exe_path.is_empty() {
                    min_w.exe_path.clone()
                } else {
                    format!("hwnd:{}", min_w.hwnd)
                };
                new_items.push(DockItem {
                    id,
                    label: min_w.title.clone(),
                    kind: DockItemKind::MinimizedWindow {
                        hwnd: min_w.hwnd,
                        exe_path: min_w.exe_path.clone(),
                    },
                    icon_key,
                    windows: vec![min_w.clone()],
                    size_spring: s,
                    bounce_spring: b,
                    layout_cx: 0.0,
                    layout_bottom: 0.0,
                    layout_size: base_size,
                });
            }

            if self.config.dock.show_recycle_bin {
                let (trash_size, trash_bounce) = make_springs("sys:recycle_bin");
                new_items.push(DockItem {
                    id: "sys:recycle_bin".to_string(),
                    label: "Recycle Bin".to_string(),
                    kind: DockItemKind::RecycleBin,
                    icon_key: "sys:recycle_bin".to_string(),
                    windows: Vec::new(),
                    size_spring: trash_size,
                    bounce_spring: trash_bounce,
                    layout_cx: 0.0,
                    layout_bottom: 0.0,
                    layout_size: base_size,
                });
            }
        }

        let changed = prev_sig.len() != new_items.len()
            || prev_sig.iter().zip(new_items.iter()).any(|(old, cur)| {
                old.0 != cur.id
                    || old.1 != cur.label
                    || old.2 != cur.is_running()
                    || old.3 != cur.is_active()
                    || old.4 != cur.windows.len()
            });

        self.items = new_items;
        if let Some(idx) = self.hovered_index {
            if idx >= self.items.len() {
                self.hovered_index = None;
            }
        }
        changed
    }

    fn make_separator(id: &str) -> DockItem {
        DockItem {
            id: id.to_string(),
            label: String::new(),
            kind: DockItemKind::Separator,
            icon_key: String::new(),
            windows: Vec::new(),
            size_spring: Spring::new(14.0, SpringConfig::MACOS_MAGNIFY),
            bounce_spring: Spring::new(0.0, SpringConfig::MACOS_BOUNCE),
            layout_cx: 0.0,
            layout_bottom: 0.0,
            layout_size: 14.0,
        }
    }

    pub fn set_mouse_position(&mut self, x: Option<f32>) {
        self.mouse_x = x;
        if x.is_none() {
            self.hovered_index = None;
            self.tooltip_alpha.set_target(0.0);
        }
    }

    pub fn trigger_bounce(&mut self, index: usize) {
        if let Some(item) = self.items.get_mut(index) {
            item.bounce_spring.impulse(-680.0);
        }
    }

    pub fn pin_app(&mut self, name: String, path: String) {
        let _ = self.pin_app_entry(
            PinnedApp {
                name,
                path,
                args: String::new(),
                icon_path: None,
            },
            None,
        );
    }

    /// Pins an app (from Desktop drag-drop, Launchpad, or context menu) at an optional index.
    /// Returns `Some(pinned_index)` if newly inserted (or moved), `None` if already pinned at the same spot.
    pub fn pin_app_entry(&mut self, entry: PinnedApp, insert_at: Option<usize>) -> Option<usize> {
        let norm = normalize_exe_key(&entry.path);
        if let Some(existing_idx) = self
            .config
            .dock
            .pinned_apps
            .iter()
            .position(|p| normalize_exe_key(&p.path) == norm)
        {
            if let Some(target_idx) = insert_at {
                let clamped = target_idx.min(self.config.dock.pinned_apps.len().saturating_sub(1));
                if clamped != existing_idx {
                    let moved = self.config.dock.pinned_apps.remove(existing_idx);
                    self.config.dock.pinned_apps.insert(clamped, moved);
                    #[cfg(not(test))]
                    let _ = self.config.save();
                    return Some(clamped);
                }
            }
            return None;
        }
        let idx = insert_at
            .map(|i| i.min(self.config.dock.pinned_apps.len()))
            .unwrap_or(self.config.dock.pinned_apps.len());
        self.config.dock.pinned_apps.insert(idx, entry);
        #[cfg(not(test))]
        let _ = self.config.save();
        Some(idx)
    }

    /// Computes which index in `config.dock.pinned_apps` corresponds to a horizontal drop coordinate.
    pub fn drop_insert_pinned_index(&self, x_dip: f32) -> usize {
        let mut pinned_seen = 0usize;
        for item in &self.items {
            if matches!(
                item.kind,
                DockItemKind::Pinned { .. } | DockItemKind::UserSeparator { .. }
            ) {
                if x_dip < item.layout_cx {
                    return pinned_seen;
                }
                pinned_seen += 1;
            }
        }
        pinned_seen
    }

    pub fn add_separator(&mut self, insert_at: Option<usize>) {
        let idx = insert_at
            .map(|i| i.min(self.config.dock.pinned_apps.len()))
            .unwrap_or(self.config.dock.pinned_apps.len());
        self.config
            .dock
            .pinned_apps
            .insert(idx, PinnedApp::separator());
        #[cfg(not(test))]
        let _ = self.config.save();
    }

    pub fn remove_separator(&mut self, pinned_idx: usize) {
        if let Some(p) = self.config.dock.pinned_apps.get(pinned_idx) {
            if p.is_separator() {
                self.config.dock.pinned_apps.remove(pinned_idx);
                #[cfg(not(test))]
                let _ = self.config.save();
            }
        }
    }

    /// Hit-tests icons AND user-added separators (used for right-click context menu).
    pub fn hit_test_context_item(&self, x: f32, y: f32) -> Option<usize> {
        if let Some(i) = self.hit_test_icon(x, y) {
            return Some(i);
        }
        for (i, item) in self.items.iter().enumerate() {
            if matches!(item.kind, DockItemKind::UserSeparator { .. })
                && (x - item.layout_cx).abs() <= 10.0
                && y >= item.layout_bottom - self.config.dock.icon_size - 8.0
                && y <= item.layout_bottom + 10.0
            {
                return Some(i);
            }
        }
        None
    }

    /// Returns the horizontal DIP coordinate for the glowing insertion indicator during drag-and-drop.
    pub fn drop_indicator_x(&self) -> Option<f32> {
        let x_dip = self.drop_hover_x?;
        let spacing = self.config.dock.icon_spacing;
        let pinned_items: Vec<&DockItem> = self
            .items
            .iter()
            .filter(|it| matches!(it.kind, DockItemKind::Pinned { .. }))
            .collect();
        if pinned_items.is_empty() {
            // Place right after Start/Launchpad if no pinned apps exist
            if let Some(last_sys) = self.items.iter().rev().find(|it| {
                matches!(
                    it.kind,
                    DockItemKind::StartMenu | DockItemKind::Launchpad | DockItemKind::Search
                )
            }) {
                return Some(last_sys.layout_cx + last_sys.layout_size * 0.5 + spacing * 0.5);
            }
            return Some(x_dip);
        }
        for it in &pinned_items {
            if x_dip < it.layout_cx {
                return Some(it.layout_cx - it.layout_size * 0.5 - spacing * 0.5);
            }
        }
        let last = pinned_items.last().unwrap();
        Some(last.layout_cx + last.layout_size * 0.5 + spacing * 0.5)
    }

    pub fn unpin_app(&mut self, path: &str) {
        let norm = normalize_exe_key(path);
        self.config
            .dock
            .pinned_apps
            .retain(|p| normalize_exe_key(&p.path) != norm);
        #[cfg(not(test))]
        let _ = self.config.save();
    }

    pub fn pinned_index_for_item(&self, item_idx: usize) -> Option<usize> {
        let item = self.items.get(item_idx)?;
        if let DockItemKind::UserSeparator { pinned_idx } = item.kind {
            return (pinned_idx < self.config.dock.pinned_apps.len()).then_some(pinned_idx);
        }
        if !matches!(item.kind, DockItemKind::Pinned { .. }) {
            return None;
        }
        let pinned_pos = self.items[..=item_idx]
            .iter()
            .filter(|it| {
                matches!(
                    it.kind,
                    DockItemKind::Pinned { .. } | DockItemKind::UserSeparator { .. }
                )
            })
            .count()
            .checked_sub(1)?;
        (pinned_pos < self.config.dock.pinned_apps.len()).then_some(pinned_pos)
    }

    pub fn item_index_for_pinned(&self, pinned_idx: usize) -> Option<usize> {
        let mut cur = 0usize;
        for (i, it) in self.items.iter().enumerate() {
            if matches!(
                it.kind,
                DockItemKind::Pinned { .. } | DockItemKind::UserSeparator { .. }
            ) {
                if cur == pinned_idx {
                    return Some(i);
                }
                cur += 1;
            }
        }
        None
    }

    /// Reorders a pinned app or user separator inside the Dock in-place, preserving
    /// its spring animation state and attached running windows.
    pub fn move_pinned_item(&mut self, from: usize, to: usize) -> bool {
        let len = self.config.dock.pinned_apps.len();
        if from >= len || to >= len || from == to {
            return false;
        }
        let Some(from_item_idx) = self.item_index_for_pinned(from) else {
            return false;
        };
        let Some(to_item_idx) = self.item_index_for_pinned(to) else {
            return false;
        };

        let entry = self.config.dock.pinned_apps.remove(from);
        self.config.dock.pinned_apps.insert(to, entry);

        let item = self.items.remove(from_item_idx);
        self.items.insert(to_item_idx, item);

        let mut cur = 0usize;
        for it in &mut self.items {
            if matches!(
                it.kind,
                DockItemKind::Pinned { .. } | DockItemKind::UserSeparator { .. }
            ) {
                if let DockItemKind::UserSeparator { pinned_idx } = &mut it.kind {
                    *pinned_idx = cur;
                    it.id = format!("usep:{cur}");
                }
                cur += 1;
            }
        }
        true
    }

    pub fn reorder_target_for_x(&self, x_dip: f32, cur_pinned_idx: usize) -> usize {
        if cur_pinned_idx > 0 {
            if let Some(left_i) = self.item_index_for_pinned(cur_pinned_idx - 1) {
                if let Some(left_it) = self.items.get(left_i) {
                    if x_dip < left_it.layout_cx - 4.0 {
                        return cur_pinned_idx - 1;
                    }
                }
            }
        }
        if cur_pinned_idx + 1 < self.config.dock.pinned_apps.len() {
            if let Some(right_i) = self.item_index_for_pinned(cur_pinned_idx + 1) {
                if let Some(right_it) = self.items.get(right_i) {
                    if x_dip > right_it.layout_cx + 4.0 {
                        return cur_pinned_idx + 1;
                    }
                }
            }
        }
        cur_pinned_idx
    }

    pub fn update_and_layout(
        &mut self,
        dt: f32,
        canvas_width: f32,
        canvas_height: f32,
    ) -> (bool, DockLayoutMetrics) {
        let cfg = &self.config.dock;
        let base_size = cfg.icon_size;
        let max_size = cfg.max_icon_size.max(base_size);
        let anim_cfg = &self.config.animations;
        let motion = glass_gfx::global_motion();
        let anim_off = !anim_cfg.enabled || !motion.enabled;
        let reduced = anim_cfg.reduced_motion || motion.reduced_motion;
        let eff_max = if reduced {
            base_size + (max_size - base_size) * 0.28
        } else {
            max_size
        };
        let range = cfg.magnification_range.max(1.0);
        let spacing = cfg.icon_spacing;
        let pad_x = cfg.padding_x;
        let pad_y = cfg.padding_y;

        let resting_total: f32 = self
            .items
            .iter()
            .map(|it| if it.is_separator() { 14.0 } else { base_size })
            .sum::<f32>()
            + spacing * (self.items.len().saturating_sub(1) as f32);

        let resting_start_x = (canvas_width - resting_total) * 0.5;
        let mut cursor_x = resting_start_x;
        let active_mx = self.drop_hover_x.or(self.mouse_x);

        for item in &mut self.items {
            if item.is_separator() {
                cursor_x += 14.0 + spacing;
                continue;
            }

            let rest_cx = cursor_x + base_size * 0.5;
            cursor_x += base_size + spacing;

            if let Some(mx) = active_mx {
                let dist = (mx - rest_cx).abs();
                if dist < range {
                    let factor = 0.5 * (1.0 + (std::f32::consts::PI * dist / range).cos());
                    let target = base_size + (eff_max - base_size) * factor;
                    item.size_spring.set_target(target);
                } else {
                    item.size_spring.set_target(base_size);
                }
            } else {
                item.size_spring.set_target(base_size);
            }
        }

        let eff_dt = dt
            * anim_cfg
                .effective_intensity()
                .min(motion.intensity.max(0.25));
        let mut animating = false;
        for item in &mut self.items {
            if !item.is_separator() {
                if anim_off {
                    item.size_spring.snap(item.size_spring.target);
                    item.bounce_spring.snap(item.bounce_spring.target);
                } else {
                    if item.size_spring.step(eff_dt) {
                        animating = true;
                    }
                    if reduced {
                        item.bounce_spring.snap(0.0);
                    } else if item.bounce_spring.step(eff_dt) {
                        animating = true;
                    }
                }
            }
        }
        if anim_off {
            self.visible_slide.snap(self.visible_slide.target);
        } else if self.visible_slide.step(eff_dt) {
            animating = true;
        }

        let content_width: f32 = self
            .items
            .iter()
            .map(|it| {
                if it.is_separator() {
                    14.0
                } else {
                    it.size_spring.value
                }
            })
            .sum::<f32>()
            + spacing * (self.items.len().saturating_sub(1) as f32);

        let pill_width = (content_width + pad_x * 2.0).max(80.0);
        let pill_height = base_size + pad_y * 2.0 + 4.0;
        let pill_left = (canvas_width - pill_width) * 0.5;
        let pill_top = canvas_height - cfg.bottom_margin - pill_height + self.visible_slide.value;
        let icon_baseline_y = pill_top + pill_height - pad_y - 4.0;

        let mut x = pill_left + pad_x;
        let mut new_hovered = None;
        let mut best_dist = f32::MAX;
        for (i, item) in self.items.iter_mut().enumerate() {
            if item.is_separator() {
                item.layout_size = 14.0;
                item.layout_cx = x + 7.0;
                item.layout_bottom = icon_baseline_y;
                x += 14.0 + spacing;
            } else {
                let sz = item.size_spring.value;
                item.layout_size = sz;
                item.layout_cx = x + sz * 0.5;
                let bounce_y = item.bounce_spring.value.min(0.0);
                item.layout_bottom = icon_baseline_y + bounce_y;
                x += sz + spacing;

                // Hit-test hovered icon using ACTUAL magnified layout coordinates (zero drift!)
                if let Some(mx) = self.mouse_x {
                    let dist = (mx - item.layout_cx).abs();
                    if dist <= sz * 0.5 + spacing * 0.55 && dist < best_dist {
                        best_dist = dist;
                        new_hovered = Some(i);
                    }
                }
            }
        }

        self.hovered_index = new_hovered;
        if let Some(idx) = new_hovered {
            self.tooltip_index = Some(idx);
            self.tooltip_alpha.set_target(1.0);
        } else {
            self.tooltip_alpha.set_target(0.0);
        }
        if anim_off {
            self.tooltip_alpha.snap(self.tooltip_alpha.target);
        } else if self.tooltip_alpha.step(eff_dt) {
            animating = true;
        }

        (
            animating,
            DockLayoutMetrics {
                pill_left,
                pill_top,
                pill_width,
                pill_height,
            },
        )
    }

    pub fn hit_test_icon(&self, x: f32, y: f32) -> Option<usize> {
        for (i, item) in self.items.iter().enumerate() {
            if item.is_separator() {
                continue;
            }
            let half = item.layout_size * 0.5;
            let left = item.layout_cx - half - 2.0;
            let right = item.layout_cx + half + 2.0;
            let top = item.layout_bottom - item.layout_size - 4.0;
            let bottom = item.layout_bottom + 10.0;
            if x >= left && x <= right && y >= top && y <= bottom {
                return Some(i);
            }
        }
        None
    }

    pub fn resting_pill_width(&self) -> f32 {
        let cfg = &self.config.dock;
        let content: f32 = self
            .items
            .iter()
            .map(|it| {
                if it.is_separator() {
                    14.0
                } else {
                    cfg.icon_size
                }
            })
            .sum::<f32>()
            + cfg.icon_spacing * (self.items.len().saturating_sub(1) as f32);
        (content + cfg.padding_x * 2.0).max(80.0)
    }

    pub fn max_possible_pill_width(&self) -> f32 {
        let cfg = &self.config.dock;
        self.resting_pill_width() + (cfg.max_icon_size - cfg.icon_size) * 2.6 + 28.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_layout_places_start_launchpad_and_custom_separators_without_right_clutter() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Explorer".into(),
                path: r"C:\Windows\explorer.exe".into(),
                args: String::new(),
                icon_path: None,
            },
            PinnedApp::separator(),
            PinnedApp {
                name: "Notepad".into(),
                path: r"C:\Windows\System32\notepad.exe".into(),
                args: String::new(),
                icon_path: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        let (_anim, metrics) = model.update_and_layout(0.016, 1200.0, 140.0);

        assert!(metrics.pill_width > 160.0);
        assert!(matches!(model.items[0].kind, DockItemKind::StartMenu));
        assert!(matches!(model.items[1].kind, DockItemKind::Launchpad));
        assert!(model
            .items
            .iter()
            .any(|it| matches!(it.kind, DockItemKind::UserSeparator { pinned_idx: 1 })));
        assert!(!model
            .items
            .iter()
            .any(|it| matches!(it.kind, DockItemKind::RecycleBin | DockItemKind::Calendar)));
    }

    #[test]
    fn dock_handles_15_windows_cleanly_without_right_section() {
        let cfg = AppConfig::default();
        let mut model = DockModel::new(cfg);

        let mut live = Vec::new();
        for i in 0..15 {
            live.push(WindowInfo {
                hwnd: 1000 + i as isize,
                title: format!("App Window {i}"),
                exe_path: format!(r"C:\Apps\app_{i}.exe"),
                exe_name: format!("app_{i}"),
                is_minimized: i < 8,
                is_active: i == 10,
            });
        }
        model.sync_windows(&live);
        model.set_mouse_position(Some(600.0));
        let (_anim, metrics) = model.update_and_layout(0.016, 1400.0, 140.0);

        let min_count = model
            .items
            .iter()
            .filter(|it| matches!(it.kind, DockItemKind::MinimizedWindow { .. }))
            .count();
        assert_eq!(min_count, 0);
        assert!(metrics.pill_width.is_finite() && metrics.pill_width > 400.0);

        // Verify strictly increasing horizontal centers with no NaN or overlap glitches
        let mut prev_x = f32::NEG_INFINITY;
        for it in &model.items {
            assert!(it.layout_cx.is_finite() && it.layout_cx > prev_x);
            prev_x = it.layout_cx;
        }
    }

    #[test]
    fn desktop_drop_inserts_at_exact_slot_and_deduplicates() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Explorer".into(),
                path: r"C:\Windows\explorer.exe".into(),
                args: String::new(),
                icon_path: None,
            },
            PinnedApp {
                name: "Notepad".into(),
                path: r"C:\Windows\System32\notepad.exe".into(),
                args: String::new(),
                icon_path: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        let _ = model.update_and_layout(0.016, 1200.0, 140.0);

        let inserted = model.pin_app_entry(
            PinnedApp {
                name: "Calc".into(),
                path: r"C:\Windows\System32\calc.exe".into(),
                args: String::new(),
                icon_path: None,
            },
            Some(1),
        );
        assert_eq!(inserted, Some(1));
        assert_eq!(model.config.dock.pinned_apps.len(), 3);
        assert_eq!(model.config.dock.pinned_apps[1].name, "Calc");

        // Dropping the exact same app at the exact same spot is a no-op
        let dup = model.pin_app_entry(
            PinnedApp {
                name: "Calc".into(),
                path: r"C:\Windows\System32\calc.exe".into(),
                args: String::new(),
                icon_path: None,
            },
            Some(1),
        );
        assert_eq!(dup, None);
        assert_eq!(model.config.dock.pinned_apps.len(), 3);
    }

    #[test]
    fn z_order_shuffle_keeps_unpinned_icons_stable_and_returns_no_diff() {
        let cfg = AppConfig::default();
        let mut model = DockModel::new(cfg);

        let w_a = WindowInfo {
            hwnd: 1,
            title: "Alpha".into(),
            exe_path: r"C:\Apps\alpha.exe".into(),
            exe_name: "alpha".into(),
            is_minimized: false,
            is_active: true,
        };
        let w_b = WindowInfo {
            hwnd: 2,
            title: "Beta".into(),
            exe_path: r"C:\Apps\beta.exe".into(),
            exe_name: "beta".into(),
            is_minimized: false,
            is_active: false,
        };
        assert!(model.sync_windows(&[w_a.clone(), w_b.clone()]));
        let order_before: Vec<String> = model
            .items
            .iter()
            .filter(|i| i.id.starts_with("run:"))
            .map(|i| i.id.clone())
            .collect();
        assert_eq!(order_before, vec!["run:alpha.exe", "run:beta.exe"]);

        // Same windows in reversed Z-order -> visual order must remain identical & return no diff!
        let changed = model.sync_windows(&[w_b, w_a]);
        assert!(!changed);
        let order_after: Vec<String> = model
            .items
            .iter()
            .filter(|i| i.id.starts_with("run:"))
            .map(|i| i.id.clone())
            .collect();
        assert_eq!(order_after, order_before);
    }

    #[test]
    fn primary_hwnd_prefers_open_window_over_earlier_minimized_window() {
        let item = DockItem {
            id: "test".into(),
            label: "Browser".into(),
            icon_key: String::new(),
            kind: DockItemKind::RunningApp {
                exe_path: String::new(),
            },
            windows: vec![
                WindowInfo {
                    hwnd: 101,
                    title: "Minimized".into(),
                    exe_path: String::new(),
                    exe_name: "browser".into(),
                    is_minimized: true,
                    is_active: false,
                },
                WindowInfo {
                    hwnd: 202,
                    title: "Visible".into(),
                    exe_path: String::new(),
                    exe_name: "browser".into(),
                    is_minimized: false,
                    is_active: false,
                },
            ],
            size_spring: Spring::new(54.0, SpringConfig::MACOS_MAGNIFY),
            bounce_spring: Spring::new(0.0, SpringConfig::MACOS_BOUNCE),
            layout_cx: 0.0,
            layout_bottom: 0.0,
            layout_size: 54.0,
        };
        assert_eq!(item.primary_hwnd(), Some(202));
    }

    #[test]
    fn dock_concentric_inner_radius_matches_outer_minus_padding() {
        assert!((concentric_inner_radius(22.0, 10.0, 54.0) - 12.0).abs() < 1e-5);
        assert!((concentric_inner_radius(18.0, 8.0, 54.0) - 10.0).abs() < 1e-5);
        assert_eq!(concentric_inner_radius(8.0, 10.0, 54.0), 4.0);
        assert!((concentric_inner_radius(40.0, 6.0, 54.0) - 54.0 * 0.36).abs() < 1e-5);
    }

    #[test]
    fn pinned_items_reorder_in_place_and_preserve_windows_and_separators() {
        let mut cfg = AppConfig::default();
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Edge".into(),
                path: r"C:\Apps\msedge.exe".into(),
                args: String::new(),
                icon_path: None,
            },
            PinnedApp::separator(),
            PinnedApp {
                name: "Steam".into(),
                path: r"C:\Apps\steam.exe".into(),
                args: String::new(),
                icon_path: None,
            },
            PinnedApp {
                name: "Spotify".into(),
                path: r"C:\Apps\spotify.exe".into(),
                args: String::new(),
                icon_path: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        model.sync_windows(&[WindowInfo {
            hwnd: 55,
            title: "Steam".into(),
            exe_path: r"C:\Apps\steam.exe".into(),
            exe_name: "steam".into(),
            is_minimized: false,
            is_active: true,
        }]);

        let steam_item_idx = model
            .items
            .iter()
            .position(|it| it.label == "Steam")
            .expect("Steam item expected");
        assert_eq!(model.pinned_index_for_item(steam_item_idx), Some(2));
        assert_eq!(model.item_index_for_pinned(2), Some(steam_item_idx));
        // System buttons before pinned apps are not reorderable pinned indices
        assert_eq!(model.pinned_index_for_item(0), None);

        // Move Steam (pinned 2) to pinned 0 (left of Edge and separator)
        assert!(model.move_pinned_item(2, 0));
        let names: Vec<&str> = model
            .config
            .dock
            .pinned_apps
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, vec!["Steam", "Edge", "", "Spotify"]);
        assert!(model.config.dock.pinned_apps[2].is_separator());
        // Steam's running window stayed attached after move
        let moved_steam_item = model.item_index_for_pinned(0).unwrap();
        assert_eq!(model.items[moved_steam_item].label, "Steam");
        assert_eq!(model.items[moved_steam_item].primary_hwnd(), Some(55));
        // Separator moved from pinned_idx 1 -> 2 and got re-indexed
        let sep_item = model.item_index_for_pinned(2).unwrap();
        assert!(matches!(
            model.items[sep_item].kind,
            DockItemKind::UserSeparator { pinned_idx: 2 }
        ));
    }

    #[test]
    fn hiding_start_button_recalculates_capsule_hitboxes_and_reorder() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = true;
        cfg.dock.show_launchpad_button = true;
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Edge".into(),
                path: r"C:\Apps\edge.exe".into(),
                args: String::new(),
                icon_path: None,
            },
            PinnedApp {
                name: "Steam".into(),
                path: r"C:\Apps\steam.exe".into(),
                args: String::new(),
                icon_path: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        model.sync_windows(&[]);
        let (_, metrics_with_start) = model.update_and_layout(0.016, 1400.0, 140.0);
        assert!(matches!(model.items[0].kind, DockItemKind::StartMenu));
        assert_eq!(model.pinned_index_for_item(0), None);

        // Hide Start button live (no restart)
        model.config.dock.show_start_button = false;
        model.sync_windows(&[]);
        let (_, metrics_without_start) = model.update_and_layout(0.016, 1400.0, 140.0);

        assert!(!model
            .items
            .iter()
            .any(|it| matches!(it.kind, DockItemKind::StartMenu)));
        assert!(matches!(model.items[0].kind, DockItemKind::Launchpad));
        assert!(
            metrics_without_start.pill_width < metrics_with_start.pill_width - 20.0,
            "hiding Start button must shrink capsule width ({} vs {})",
            metrics_without_start.pill_width,
            metrics_with_start.pill_width
        );

        // Hitbox for first pinned app (Edge) matches its updated layout coordinates
        let edge_idx = model.item_index_for_pinned(0).expect("Edge item expected");
        let edge = &model.items[edge_idx];
        assert_eq!(
            model.hit_test_icon(edge.layout_cx, edge.layout_bottom - edge.layout_size * 0.5),
            Some(edge_idx)
        );
        // Drag-reorder still maps pinned indices accurately without Start button
        assert!(model.move_pinned_item(1, 0));
        assert_eq!(model.config.dock.pinned_apps[0].name, "Steam");
        assert_eq!(model.config.dock.pinned_apps[1].name, "Edge");
    }

    #[test]
    fn pinned_shortcuts_aumids_and_squirrel_merge_without_duplicates() {
        let mut cfg = AppConfig::default();
        cfg.dock.show_start_button = false;
        cfg.dock.show_launchpad_button = false;
        cfg.dock.show_search_button = false;
        cfg.dock.show_right_section = false;
        cfg.dock.pinned_apps = vec![
            PinnedApp {
                name: "Telegram".into(),
                path: r"C:\Users\u\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Telegram Desktop\Telegram.lnk".into(),
                args: String::new(),
                icon_path: None,
            },
            PinnedApp {
                name: "Antigravity".into(),
                path: r"shell:AppsFolder\Google.Antigravity_abc!Antigravity.App".into(),
                args: String::new(),
                icon_path: None,
            },
            PinnedApp {
                name: "Discord".into(),
                path: r"C:\Users\u\AppData\Local\Discord\Update.exe".into(),
                args: "--processStart Discord.exe".into(),
                icon_path: None,
            },
            PinnedApp {
                name: "Code".into(),
                path: r"C:\Apps\Code.exe".into(),
                args: String::new(),
                icon_path: None,
            },
        ];
        let mut model = DockModel::new(cfg);
        let live = vec![
            WindowInfo {
                hwnd: 1,
                title: "Telegram".into(),
                exe_path: r"C:\Users\u\AppData\Roaming\Telegram Desktop\Telegram.exe".into(),
                exe_name: "Telegram".into(),
                is_minimized: false,
                is_active: false,
            },
            WindowInfo {
                hwnd: 2,
                title: "Antigravity".into(),
                exe_path: r"C:\Program Files\Antigravity\Antigravity.exe".into(),
                exe_name: "Antigravity".into(),
                is_minimized: false,
                is_active: true,
            },
            WindowInfo {
                hwnd: 3,
                title: "Discord".into(),
                exe_path: r"C:\Users\u\AppData\Local\Discord\app-1.0.9\Discord.exe".into(),
                exe_name: "Discord".into(),
                is_minimized: false,
                is_active: false,
            },
            // Must NOT merge with pinned Code.exe!
            WindowInfo {
                hwnd: 4,
                title: "Codex".into(),
                exe_path: r"C:\Apps\Codex.exe".into(),
                exe_name: "Codex".into(),
                is_minimized: false,
                is_active: false,
            },
        ];
        model.sync_windows(&live);

        let tg = model.items.iter().find(|it| it.label == "Telegram").unwrap();
        let ag = model.items.iter().find(|it| it.label == "Antigravity").unwrap();
        let dc = model.items.iter().find(|it| it.label == "Discord").unwrap();
        let cd = model.items.iter().find(|it| it.label == "Code").unwrap();
        assert_eq!(tg.windows.len(), 1);
        assert_eq!(ag.windows.len(), 1);
        assert_eq!(dc.windows.len(), 1);
        assert!(cd.windows.is_empty());
        // Only Codex should sit in unpinned running section!
        let running: Vec<_> = model
            .items
            .iter()
            .filter(|it| matches!(it.kind, DockItemKind::RunningApp { .. }))
            .collect();
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].label, "Codex");
    }
}
