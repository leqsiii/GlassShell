use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    Clock,
    Calendar,
    Weather,
    Battery,
    Notes,
    Photos,
    Notifications,
    Media,
    Stack,
    Calculator,
    PinnedWindow,
}

impl WidgetKind {
    pub const ALL: &'static [WidgetKind] = &[
        Self::Clock,
        Self::Calendar,
        Self::Weather,
        Self::Battery,
        Self::Notes,
        Self::Photos,
        Self::Notifications,
        Self::Media,
        Self::Stack,
        Self::Calculator,
        Self::PinnedWindow,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Clock => "clock",
            Self::Calendar => "calendar",
            Self::Weather => "weather",
            Self::Battery => "battery",
            Self::Notes => "notes",
            Self::Photos => "photos",
            Self::Notifications => "notifications",
            Self::Media => "media",
            Self::Stack => "stack",
            Self::Calculator => "calculator",
            Self::PinnedWindow => "pinned_window",
        }
    }

    pub fn default_size(self) -> WidgetSize {
        match self {
            Self::Clock => WidgetSize::Small,
            Self::Calendar => WidgetSize::Small,
            Self::Weather => WidgetSize::MediumHorizontal,
            Self::Battery => WidgetSize::Small,
            Self::Notes => WidgetSize::MediumHorizontal,
            Self::Photos => WidgetSize::Large,
            Self::Notifications => WidgetSize::MediumVertical,
            Self::Media => WidgetSize::MediumHorizontal,
            Self::Stack => WidgetSize::Small,
            Self::Calculator => WidgetSize::MediumVertical,
            Self::PinnedWindow => WidgetSize::MediumHorizontal,
        }
    }

    /// Sensible per-kind desktop quota (e.g. singleton telemetry cards vs multi-city Weather/Notes).
    pub fn max_instances(self) -> usize {
        match self {
            Self::Battery => 1,
            Self::Notifications => 1,
            Self::Media => 1,
            Self::Calculator => 2,
            Self::Calendar => 2,
            Self::Stack => 2,
            Self::Clock => 3,
            Self::PinnedWindow => 3,
            Self::Weather => 4,
            Self::Photos => 4,
            Self::Notes => 6,
        }
    }
}

/// Visual face theme for desktop Clock widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ClockTheme {
    #[default]
    LiquidGlass,
    ClassicDark,
    MinimalDigital,
    MidnightBlue,
    WarmSunset,
}

impl ClockTheme {
    pub const ALL: &'static [ClockTheme] = &[
        Self::LiquidGlass,
        Self::ClassicDark,
        Self::MinimalDigital,
        Self::MidnightBlue,
        Self::WarmSunset,
    ];

    pub fn next(self) -> Self {
        match self {
            Self::LiquidGlass => Self::ClassicDark,
            Self::ClassicDark => Self::MinimalDigital,
            Self::MinimalDigital => Self::MidnightBlue,
            Self::MidnightBlue => Self::WarmSunset,
            Self::WarmSunset => Self::LiquidGlass,
        }
    }
}

/// Header accent palette for desktop Notes widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoteAccent {
    #[default]
    Amber,
    Sky,
    Rose,
    Mint,
    Graphite,
}

impl NoteAccent {
    pub const ALL: &'static [NoteAccent] = &[
        Self::Amber,
        Self::Sky,
        Self::Rose,
        Self::Mint,
        Self::Graphite,
    ];

    pub fn next(self) -> Self {
        match self {
            Self::Amber => Self::Sky,
            Self::Sky => Self::Rose,
            Self::Rose => Self::Mint,
            Self::Mint => Self::Graphite,
            Self::Graphite => Self::Amber,
        }
    }
}

/// Result of smart screen-budget & per-kind quota verification before adding a desktop widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetCapacityStatus {
    Allowed,
    KindLimitReached { current: usize, max: usize },
    DesktopSpaceFull { used_percent: u8, max_percent: u8 },
}

impl WidgetCapacityStatus {
    pub fn is_allowed(self) -> bool {
        matches!(self, Self::Allowed)
    }
}

/// macOS 27-inspired responsive desktop widget size & orientation presets,
/// spanning from compact `Mini (1×1)` to dashboard `ExtraLarge (6×4)`,
/// including both horizontal (`4×2`) and vertical (`2×4`) orientations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WidgetSize {
    Mini,
    #[default]
    Small,
    MediumHorizontal,
    MediumVertical,
    Large,
    ExtraLarge,
}

impl WidgetSize {
    pub const ALL: &'static [WidgetSize] = &[
        Self::Mini,
        Self::Small,
        Self::MediumHorizontal,
        Self::MediumVertical,
        Self::Large,
        Self::ExtraLarge,
    ];

    /// `(width_dip, height_dip)` aligned to a crisp 176 DIP module + 12 DIP gutter grid.
    pub fn dimensions_dip(self) -> (f32, f32) {
        match self {
            Self::Mini => (112.0, 112.0),
            Self::Small => (176.0, 176.0),
            Self::MediumHorizontal => (364.0, 176.0),
            Self::MediumVertical => (176.0, 364.0),
            Self::Large => (364.0, 364.0),
            Self::ExtraLarge => (552.0, 364.0),
        }
    }

    /// Liquid Glass outer corner radius in DIP matching the macOS 27 widget family.
    pub fn corner_radius_dip(self) -> f32 {
        self.corner_radius_for(1.0)
    }

    /// Ecosystem-scaled outer corner radius in DIP driven by `ThemeConfig::effective_radius_scale`.
    pub fn corner_radius_for(self, radius_scale: f32) -> f32 {
        let s = if radius_scale.is_finite() {
            radius_scale.clamp(0.40, 1.50)
        } else {
            1.0
        };
        let base = match self {
            Self::Mini => 20.0,
            Self::Small | Self::MediumHorizontal | Self::MediumVertical => 22.0,
            Self::Large | Self::ExtraLarge => 24.0,
        };
        (base * s).clamp(6.0, 34.0)
    }

    pub fn short_grid_label(self) -> &'static str {
        match self {
            Self::Mini => "1×1",
            Self::Small => "2×2",
            Self::MediumHorizontal => "4×2",
            Self::MediumVertical => "2×4",
            Self::Large => "4×4",
            Self::ExtraLarge => "6×4",
        }
    }

    pub fn is_compact(self) -> bool {
        matches!(self, Self::Mini)
    }

    pub fn is_wide(self) -> bool {
        matches!(
            self,
            Self::MediumHorizontal | Self::Large | Self::ExtraLarge
        )
    }

    pub fn is_tall(self) -> bool {
        matches!(self, Self::MediumVertical | Self::Large | Self::ExtraLarge)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ClockWidgetMode {
    #[default]
    Clock,
    Timer,
    Stopwatch,
}

impl ClockWidgetMode {
    pub fn next(self) -> Self {
        match self {
            Self::Clock => Self::Timer,
            Self::Timer => Self::Stopwatch,
            Self::Stopwatch => Self::Clock,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetInstance {
    pub id: u64,
    pub kind: WidgetKind,
    #[serde(default)]
    pub size: WidgetSize,
    #[serde(default = "default_widget_x")]
    pub x_dip: f32,
    #[serde(default = "default_widget_y")]
    pub y_dip: f32,
    #[serde(default)]
    pub monitor_index: usize,
    #[serde(default)]
    pub clock_mode: ClockWidgetMode,
    #[serde(default)]
    pub clock_theme: ClockTheme,
    #[serde(default = "default_true_flag")]
    pub clock_show_seconds: bool,
    #[serde(default)]
    pub clock_24h_override: Option<bool>,
    #[serde(default = "default_timer_preset_secs")]
    pub timer_preset_secs: u32,
    #[serde(default)]
    pub calendar_sunday_first: bool,
    #[serde(default = "default_true_flag")]
    pub calendar_highlight_weekends: bool,
    #[serde(default)]
    pub note_title: String,
    #[serde(default)]
    pub note_text: String,
    #[serde(default)]
    pub note_accent: NoteAccent,
    #[serde(default)]
    pub photo_path: String,
    #[serde(default = "default_photo_interval_mins")]
    pub photo_interval_mins: u32,
    #[serde(default = "default_true_flag")]
    pub photo_fit_cover: bool,
    #[serde(default)]
    pub city_override: String,
    #[serde(default)]
    pub weather_lat_override: Option<f64>,
    #[serde(default)]
    pub weather_lon_override: Option<f64>,
    #[serde(default)]
    pub weather_multi_city: bool,
    #[serde(default)]
    pub use_fahrenheit: Option<bool>,
    #[serde(default = "default_true_flag")]
    pub battery_show_power_mode: bool,
    #[serde(default = "default_true_flag")]
    pub battery_show_time: bool,
    #[serde(default = "default_true_flag")]
    pub notif_show_focus: bool,
    #[serde(default = "default_true_flag")]
    pub notif_show_media: bool,
    #[serde(default = "default_true_flag")]
    pub notif_show_battery: bool,
    #[serde(default = "default_true_flag")]
    pub notif_show_weather: bool,
    #[serde(default = "default_stack_items")]
    pub stack_items: Vec<WidgetKind>,
    #[serde(default)]
    pub stack_index: usize,
    #[serde(default)]
    pub pinned_exe_path: String,
    #[serde(default)]
    pub pinned_title_hint: String,
    #[serde(default)]
    pub pinned_topmost: bool,
}

fn default_stack_items() -> Vec<WidgetKind> {
    vec![
        WidgetKind::Clock,
        WidgetKind::Weather,
        WidgetKind::Battery,
        WidgetKind::Calendar,
    ]
}

/// Toggles a Markdown-style checklist prefix (`[ ]` <-> `[x]`, `- [ ]` <-> `- [x]`) on `line_idx`.
pub fn toggle_note_checklist_line(text: &str, line_idx: usize) -> Option<String> {
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    let line = lines.get_mut(line_idx)?;
    let leading_ws_len = line.len() - line.trim_start().len();
    let (indent, rest) = line.split_at(leading_ws_len);
    let updated = if let Some(after) = rest.strip_prefix("- [ ] ") {
        format!("{indent}- [x] {after}")
    } else if let Some(after) = rest
        .strip_prefix("- [x] ")
        .or_else(|| rest.strip_prefix("- [X] "))
    {
        format!("{indent}- [ ] {after}")
    } else if let Some(after) = rest.strip_prefix("[ ] ") {
        format!("{indent}[x] {after}")
    } else if let Some(after) = rest
        .strip_prefix("[x] ")
        .or_else(|| rest.strip_prefix("[X] "))
    {
        format!("{indent}[ ] {after}")
    } else if rest == "- [ ]" {
        format!("{indent}- [x]")
    } else if rest == "- [x]" || rest == "- [X]" {
        format!("{indent}- [ ]")
    } else if rest == "[ ]" {
        format!("{indent}[x]")
    } else if rest == "[x]" || rest == "[X]" {
        format!("{indent}[ ]")
    } else {
        return None;
    };
    *line = updated;
    Some(lines.join("\n"))
}

fn default_true_flag() -> bool {
    true
}
fn default_widget_x() -> f32 {
    24.0
}
fn default_widget_y() -> f32 {
    52.0
}
fn default_timer_preset_secs() -> u32 {
    300
}
fn default_photo_interval_mins() -> u32 {
    15
}

impl WidgetInstance {
    /// Returns the effective active widget kind (resolving Smart Stack's current child).
    pub fn active_stack_kind(&self) -> WidgetKind {
        if self.kind != WidgetKind::Stack {
            return self.kind;
        }
        let len = self.stack_items.len();
        if len == 0 {
            return WidgetKind::Clock;
        }
        let k = self.stack_items[self.stack_index % len];
        if matches!(k, WidgetKind::Stack | WidgetKind::PinnedWindow) {
            WidgetKind::Clock
        } else {
            k
        }
    }

    pub fn new(id: u64, kind: WidgetKind, size: WidgetSize, x_dip: f32, y_dip: f32) -> Self {
        Self {
            id,
            kind,
            size,
            x_dip,
            y_dip,
            monitor_index: 0,
            clock_mode: ClockWidgetMode::Clock,
            clock_theme: ClockTheme::LiquidGlass,
            clock_show_seconds: true,
            clock_24h_override: None,
            timer_preset_secs: default_timer_preset_secs(),
            calendar_sunday_first: false,
            calendar_highlight_weekends: true,
            note_title: String::new(),
            note_text: String::new(),
            note_accent: NoteAccent::Amber,
            photo_path: String::new(),
            photo_interval_mins: default_photo_interval_mins(),
            photo_fit_cover: true,
            city_override: String::new(),
            weather_lat_override: None,
            weather_lon_override: None,
            weather_multi_city: false,
            use_fahrenheit: None,
            battery_show_power_mode: true,
            battery_show_time: true,
            notif_show_focus: true,
            notif_show_media: true,
            notif_show_battery: true,
            notif_show_weather: true,
            stack_items: default_stack_items(),
            stack_index: 0,
            pinned_exe_path: String::new(),
            pinned_title_hint: String::new(),
            pinned_topmost: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetsConfig {
    #[serde(default = "default_widgets_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default = "default_widgets_enabled")]
    pub hide_in_fullscreen: bool,
    #[serde(default = "default_widgets_enabled")]
    pub snap_to_grid: bool,
    #[serde(default = "default_grid_size_dip")]
    pub grid_size_dip: f32,
    #[serde(default = "default_widgets_enabled")]
    pub show_grid_overlay: bool,
    #[serde(default = "default_widget_opacity")]
    pub opacity: f32,
    #[serde(default = "default_next_id")]
    pub next_id: u64,
    #[serde(default)]
    pub items: Vec<WidgetInstance>,
}

fn default_grid_size_dip() -> f32 {
    12.0
}

fn default_widgets_enabled() -> bool {
    true
}
fn default_widget_opacity() -> f32 {
    1.0
}
fn default_next_id() -> u64 {
    1
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            locked: false,
            hide_in_fullscreen: true,
            snap_to_grid: true,
            grid_size_dip: default_grid_size_dip(),
            show_grid_overlay: true,
            opacity: default_widget_opacity(),
            next_id: 1,
            items: Vec::new(),
        }
    }
}

impl WidgetsConfig {
    pub fn allocate_id(&mut self) -> u64 {
        let max_existing = self.items.iter().map(|w| w.id).max().unwrap_or(0);
        if self.next_id <= max_existing {
            self.next_id = max_existing.saturating_add(1);
        }
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        id
    }

    pub fn add_widget(&mut self, kind: WidgetKind, size: WidgetSize) -> u64 {
        self.add_widget_in_bounds(kind, size, 24.0, 48.0, 1560.0, 880.0)
    }

    /// Places a new widget at the first non-overlapping desktop slot within `[min_x..max_x] × [min_y..max_y]`
    /// (in DIPs), preserving every existing widget's position untouched.
    pub fn add_widget_in_bounds(
        &mut self,
        kind: WidgetKind,
        size: WidgetSize,
        min_x_dip: f32,
        min_y_dip: f32,
        max_x_dip: f32,
        max_y_dip: f32,
    ) -> u64 {
        self.add_widget_on_monitor(kind, size, 0, min_x_dip, min_y_dip, max_x_dip, max_y_dip)
    }

    /// Places a new widget on `monitor_index` using monitor-relative DIP coordinates.
    #[allow(clippy::too_many_arguments)]
    pub fn add_widget_on_monitor(
        &mut self,
        kind: WidgetKind,
        size: WidgetSize,
        monitor_index: usize,
        min_x_dip: f32,
        min_y_dip: f32,
        max_x_dip: f32,
        max_y_dip: f32,
    ) -> u64 {
        let id = self.allocate_id();
        let (w_dip, h_dip) = size.dimensions_dip();
        let pad = 16.0_f32;
        let x_start = min_x_dip;
        let y_start = min_y_dip;
        let x_limit = (max_x_dip - w_dip).max(x_start);
        let y_limit = (max_y_dip - h_dip).max(y_start);

        let overlaps_any = |cx: f32, cy: f32| -> bool {
            let l1 = cx - pad;
            let t1 = cy - pad;
            let r1 = cx + w_dip + pad;
            let b1 = cy + h_dip + pad;
            self.items
                .iter()
                .filter(|existing| existing.monitor_index == monitor_index)
                .any(|existing| {
                    let (ew, eh) = existing.size.dimensions_dip();
                    let l2 = existing.x_dip;
                    let t2 = existing.y_dip;
                    let r2 = l2 + ew;
                    let b2 = t2 + eh;
                    l1 < r2 && r1 > l2 && t1 < b2 && b1 > t2
                })
        };

        let mut chosen = None;
        let step = 24.0_f32;
        let mut cy = y_start;
        'search: while cy <= y_limit + 0.5 {
            let mut cx = x_start;
            while cx <= x_limit + 0.5 {
                if !overlaps_any(cx, cy) {
                    chosen = Some((cx, cy));
                    break 'search;
                }
                cx += step;
            }
            cy += step;
        }

        let (x, y) = chosen.unwrap_or_else(|| {
            let idx = self
                .items
                .iter()
                .filter(|w| w.monitor_index == monitor_index)
                .count();
            let dx = ((idx % 6) as f32) * 32.0;
            let dy = ((idx / 6) as f32) * 32.0;
            (
                (x_start + dx).clamp(x_start, x_limit),
                (y_start + dy).clamp(y_start, y_limit),
            )
        });

        let mut inst = WidgetInstance::new(id, kind, size, x, y);
        inst.monitor_index = monitor_index;
        self.items.push(inst);
        id
    }

    /// Maximum percentage of monitor work-area DIPs widgets may occupy (keeps desktop usable & RAM bounded).
    pub const MAX_DESKTOP_COVERAGE_PCT: u8 = 48;

    /// Returns how many widgets of `kind` are currently configured.
    pub fn count_of_kind(&self, kind: WidgetKind) -> usize {
        self.items.iter().filter(|w| w.kind == kind).count()
    }

    /// Computes total desktop area (in DIP^2, including breathing gutters) occupied by current widgets.
    pub fn occupied_area_dip2(&self) -> f32 {
        self.items
            .iter()
            .map(|w| {
                let (dw, dh) = w.size.dimensions_dip();
                (dw + 12.0) * (dh + 12.0)
            })
            .sum()
    }

    /// Computes desktop area occupied by widgets on a specific monitor.
    pub fn occupied_area_on_monitor_dip2(&self, monitor_index: usize) -> f32 {
        self.items
            .iter()
            .filter(|w| w.monitor_index == monitor_index)
            .map(|w| {
                let (dw, dh) = w.size.dimensions_dip();
                (dw + 12.0) * (dh + 12.0)
            })
            .sum()
    }

    /// Percentage of the given monitor work area currently covered by widgets (0..=100).
    pub fn desktop_usage_percent(&self, work_w_dip: f32, work_h_dip: f32) -> u8 {
        let total = (work_w_dip.max(640.0) * work_h_dip.max(400.0)).max(1.0);
        ((self.occupied_area_dip2() / total) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8
    }

    /// Percentage of `monitor_index`'s work area currently covered by widgets on that monitor.
    pub fn desktop_usage_percent_on_monitor(
        &self,
        monitor_index: usize,
        work_w_dip: f32,
        work_h_dip: f32,
    ) -> u8 {
        let total = (work_w_dip.max(640.0) * work_h_dip.max(400.0)).max(1.0);
        ((self.occupied_area_on_monitor_dip2(monitor_index) / total) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8
    }

    /// Smart anti-spam capacity check combining per-kind quotas (e.g. max 1 Battery, up to 4 Weather cities)
    /// and monitor-aware desktop area budget (adapts cleanly from 1366×768 laptops to 4K ultrawides).
    pub fn check_can_add(
        &self,
        kind: WidgetKind,
        size: WidgetSize,
        work_w_dip: f32,
        work_h_dip: f32,
    ) -> WidgetCapacityStatus {
        self.check_can_add_on_monitor(kind, size, 0, work_w_dip, work_h_dip)
    }

    /// Per-monitor capacity check so widgets on Monitor 0 don't block Monitor 1.
    pub fn check_can_add_on_monitor(
        &self,
        kind: WidgetKind,
        size: WidgetSize,
        monitor_index: usize,
        work_w_dip: f32,
        work_h_dip: f32,
    ) -> WidgetCapacityStatus {
        let current_kind = self.count_of_kind(kind);
        let max_kind = kind.max_instances();
        if current_kind >= max_kind {
            return WidgetCapacityStatus::KindLimitReached {
                current: current_kind,
                max: max_kind,
            };
        }
        let total_area = (work_w_dip.max(640.0) * work_h_dip.max(400.0)).max(1.0);
        let (nw, nh) = size.dimensions_dip();
        let next_area =
            self.occupied_area_on_monitor_dip2(monitor_index) + (nw + 12.0) * (nh + 12.0);
        let next_pct = ((next_area / total_area) * 100.0).ceil().clamp(0.0, 100.0) as u8;
        if next_pct > Self::MAX_DESKTOP_COVERAGE_PCT {
            return WidgetCapacityStatus::DesktopSpaceFull {
                used_percent: self.desktop_usage_percent_on_monitor(
                    monitor_index,
                    work_w_dip,
                    work_h_dip,
                ),
                max_percent: Self::MAX_DESKTOP_COVERAGE_PCT,
            };
        }
        WidgetCapacityStatus::Allowed
    }

    pub fn remove_widget(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|w| w.id != id);
        self.items.len() != before
    }

    pub fn validate_and_clamp(&mut self) {
        if !self.grid_size_dip.is_finite() {
            self.grid_size_dip = default_grid_size_dip();
        } else {
            self.grid_size_dip = self.grid_size_dip.clamp(8.0, 32.0);
        }
        if !self.opacity.is_finite() {
            self.opacity = 1.0;
        } else {
            self.opacity = self.opacity.clamp(0.45, 1.0);
        }
        // Cap total desktop widgets to keep RAM/GPU comfortably bounded
        if self.items.len() > 24 {
            self.items.truncate(24);
        }
        let mut seen = std::collections::HashSet::new();
        let mut max_id = self.next_id.max(1);
        for w in &mut self.items {
            if w.id == 0 || !seen.insert(w.id) {
                w.id = max_id;
                seen.insert(w.id);
            }
            max_id = max_id.max(w.id.saturating_add(1));
            if !w.x_dip.is_finite() {
                w.x_dip = default_widget_x();
            } else {
                w.x_dip = w.x_dip.clamp(-8192.0, 16384.0);
            }
            if !w.y_dip.is_finite() {
                w.y_dip = default_widget_y();
            } else {
                w.y_dip = w.y_dip.clamp(-8192.0, 16384.0);
            }
            w.timer_preset_secs = w.timer_preset_secs.clamp(1, 86_400);
            w.photo_interval_mins = w.photo_interval_mins.min(1440);
            if w.note_title.chars().count() > 64 {
                w.note_title = w.note_title.chars().take(64).collect();
            }
            if w.note_text.chars().count() > 1200 {
                w.note_text = w.note_text.chars().take(1200).collect();
            }
            w.weather_lat_override = w
                .weather_lat_override
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(-90.0, 90.0));
            w.weather_lon_override = w
                .weather_lon_override
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(-180.0, 180.0));
            if w.weather_lat_override.is_none() || w.weather_lon_override.is_none() {
                w.weather_lat_override = None;
                w.weather_lon_override = None;
            }
            let mut dedup_stack = Vec::with_capacity(w.stack_items.len().min(8));
            for &k in &w.stack_items {
                if !matches!(k, WidgetKind::Stack | WidgetKind::PinnedWindow)
                    && !dedup_stack.contains(&k)
                {
                    dedup_stack.push(k);
                    if dedup_stack.len() >= 8 {
                        break;
                    }
                }
            }
            if dedup_stack.is_empty() {
                dedup_stack = default_stack_items();
            }
            w.stack_items = dedup_stack;
            w.stack_index %= w.stack_items.len();
            if w.pinned_exe_path.chars().any(|c| c.is_control())
                || w.pinned_exe_path.chars().count() > 512
            {
                w.pinned_exe_path = w
                    .pinned_exe_path
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(512)
                    .collect();
            }
            if w.pinned_title_hint.chars().any(|c| c.is_control())
                || w.pinned_title_hint.chars().count() > 120
            {
                w.pinned_title_hint = w
                    .pinned_title_hint
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(120)
                    .collect();
            }
        }
        self.next_id = max_id;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_sizes_cover_compact_horizontal_vertical_and_large() {
        let (mw, mh) = WidgetSize::Mini.dimensions_dip();
        let (sw, sh) = WidgetSize::Small.dimensions_dip();
        let (hw, hh) = WidgetSize::MediumHorizontal.dimensions_dip();
        let (vw, vh) = WidgetSize::MediumVertical.dimensions_dip();
        let (lw, lh) = WidgetSize::Large.dimensions_dip();
        let (xw, xh) = WidgetSize::ExtraLarge.dimensions_dip();

        assert!(mw < sw && mh < sh);
        assert!(hw > hh && (hh - sh).abs() < 0.01);
        assert!(vh > vw && (vw - sw).abs() < 0.01);
        assert!((lw - hw).abs() < 0.01 && (lh - vh).abs() < 0.01);
        assert!(xw > lw && (xh - lh).abs() < 0.01);
    }

    #[test]
    fn note_checklist_toggles_lines_cleanly() {
        let src = "Shopping\n- [ ] Milk\n[x] Bread\n  - [ ] Eggs";
        let t1 = toggle_note_checklist_line(src, 1).expect("line 1 should toggle");
        assert!(t1.contains("- [x] Milk"));
        let t2 = toggle_note_checklist_line(&t1, 2).expect("line 2 should toggle");
        assert!(t2.contains("[ ] Bread"));
        let t3 = toggle_note_checklist_line(&t2, 3).expect("line 3 should toggle");
        assert!(t3.contains("  - [x] Eggs"));
        assert!(toggle_note_checklist_line(src, 0).is_none());
    }

    #[test]
    fn widgets_config_deduplicates_ids_and_clamps_nan() {
        let mut cfg = WidgetsConfig::default();
        let id1 = cfg.add_widget(WidgetKind::Clock, WidgetSize::Small);
        let id2 = cfg.add_widget(WidgetKind::Notes, WidgetSize::MediumVertical);
        assert_ne!(id1, id2);
        cfg.items[0].x_dip = f32::NAN;
        cfg.items[1].id = cfg.items[0].id;
        cfg.opacity = f32::INFINITY;
        cfg.validate_and_clamp();
        assert!(cfg.items[0].x_dip.is_finite());
        assert_ne!(cfg.items[0].id, cfg.items[1].id);
        assert!((cfg.opacity - 1.0).abs() < 0.001);
    }

    #[test]
    fn adding_widgets_places_them_without_overlap_and_preserves_existing_positions() {
        let mut cfg = WidgetsConfig::default();
        let id1 = cfg.add_widget_in_bounds(
            WidgetKind::Calendar,
            WidgetSize::Large,
            24.0,
            48.0,
            1900.0,
            1000.0,
        );
        // Simulate dragging widget 1 to a custom spot
        cfg.items[0].x_dip = 620.0;
        cfg.items[0].y_dip = 180.0;

        let id2 = cfg.add_widget_in_bounds(
            WidgetKind::Weather,
            WidgetSize::MediumHorizontal,
            24.0,
            48.0,
            1900.0,
            1000.0,
        );
        let id3 = cfg.add_widget_in_bounds(
            WidgetKind::Clock,
            WidgetSize::Small,
            24.0,
            48.0,
            1900.0,
            1000.0,
        );
        assert_ne!(id1, id2);
        assert_ne!(id2, id3);

        // Existing dragged widget must stay exactly where user dropped it
        assert!((cfg.items[0].x_dip - 620.0).abs() < 0.01);
        assert!((cfg.items[0].y_dip - 180.0).abs() < 0.01);

        // Newly added widgets must not overlap each other or widget 1
        for i in 0..cfg.items.len() {
            for j in (i + 1)..cfg.items.len() {
                let a = &cfg.items[i];
                let b = &cfg.items[j];
                let (aw, ah) = a.size.dimensions_dip();
                let (bw, bh) = b.size.dimensions_dip();
                let overlaps = a.x_dip < b.x_dip + bw
                    && a.x_dip + aw > b.x_dip
                    && a.y_dip < b.y_dip + bh
                    && a.y_dip + ah > b.y_dip;
                assert!(
                    !overlaps,
                    "widgets {} and {} overlapped: ({},{}) vs ({},{})",
                    a.id, b.id, a.x_dip, a.y_dip, b.x_dip, b.y_dip
                );
            }
        }
    }

    #[test]
    fn smart_widget_capacity_respects_kind_quotas_and_desktop_area_budget() {
        let mut cfg = WidgetsConfig::default();
        // Battery allows at most 1 instance
        assert_eq!(
            cfg.check_can_add(WidgetKind::Battery, WidgetSize::Small, 1920.0, 1000.0),
            WidgetCapacityStatus::Allowed
        );
        cfg.add_widget(WidgetKind::Battery, WidgetSize::Small);
        assert_eq!(
            cfg.check_can_add(WidgetKind::Battery, WidgetSize::Small, 1920.0, 1000.0),
            WidgetCapacityStatus::KindLimitReached { current: 1, max: 1 }
        );

        // Weather allows up to 4 instances (multi-city dashboards) on a large monitor
        for _ in 0..4 {
            assert_eq!(
                cfg.check_can_add(WidgetKind::Weather, WidgetSize::Small, 1920.0, 1000.0),
                WidgetCapacityStatus::Allowed
            );
            cfg.add_widget(WidgetKind::Weather, WidgetSize::Small);
        }
        assert_eq!(
            cfg.check_can_add(WidgetKind::Weather, WidgetSize::Small, 1920.0, 1000.0),
            WidgetCapacityStatus::KindLimitReached { current: 4, max: 4 }
        );

        // On a compact screen, ExtraLarge widgets hit the 48% desktop coverage budget cleanly
        let mut small_screen = WidgetsConfig::default();
        small_screen.add_widget(WidgetKind::Notes, WidgetSize::ExtraLarge);
        small_screen.add_widget(WidgetKind::Notes, WidgetSize::ExtraLarge);
        assert!(matches!(
            small_screen.check_can_add(WidgetKind::Notes, WidgetSize::ExtraLarge, 1024.0, 720.0),
            WidgetCapacityStatus::DesktopSpaceFull { .. }
        ));
    }
}
