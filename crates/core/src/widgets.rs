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

    /// Supported widget sizes for clean Studio & context-menu presentation (omits unhelpful sizes).
    pub fn supported_sizes(self) -> &'static [WidgetSize] {
        match self {
            Self::Clock => &[
                WidgetSize::Mini,
                WidgetSize::Small,
                WidgetSize::MediumHorizontal,
                WidgetSize::MediumVertical,
                WidgetSize::Large,
            ],
            Self::Calendar => &[
                WidgetSize::Mini,
                WidgetSize::Small,
                WidgetSize::MediumHorizontal,
                WidgetSize::MediumVertical,
                WidgetSize::Large,
            ],
            Self::Weather => &[
                WidgetSize::Small,
                WidgetSize::MediumHorizontal,
                WidgetSize::Large,
            ],
            Self::Battery => &[
                WidgetSize::Mini,
                WidgetSize::Small,
                WidgetSize::MediumHorizontal,
                WidgetSize::MediumVertical,
            ],
            Self::Notes => &[
                WidgetSize::Small,
                WidgetSize::MediumHorizontal,
                WidgetSize::MediumVertical,
                WidgetSize::Large,
                WidgetSize::ExtraLarge,
            ],
            Self::Photos => &[
                WidgetSize::Small,
                WidgetSize::MediumHorizontal,
                WidgetSize::MediumVertical,
                WidgetSize::Large,
                WidgetSize::ExtraLarge,
            ],
            Self::Notifications => &[
                WidgetSize::MediumHorizontal,
                WidgetSize::MediumVertical,
                WidgetSize::Large,
            ],
            Self::Media => &[
                WidgetSize::Small,
                WidgetSize::MediumHorizontal,
                WidgetSize::MediumVertical,
                WidgetSize::Large,
            ],
            Self::Stack => &[
                WidgetSize::Small,
                WidgetSize::MediumHorizontal,
                WidgetSize::MediumVertical,
                WidgetSize::Large,
            ],
            Self::Calculator => &[
                WidgetSize::Small,
                WidgetSize::MediumHorizontal,
                WidgetSize::MediumVertical,
                WidgetSize::Large,
            ],
            Self::PinnedWindow => &[
                WidgetSize::MediumHorizontal,
                WidgetSize::MediumVertical,
                WidgetSize::Large,
                WidgetSize::ExtraLarge,
            ],
        }
    }

    pub fn supports_size(self, size: WidgetSize) -> bool {
        self.supported_sizes().contains(&size)
    }

    /// Cycles cleanly to the next supported size for this widget kind.
    pub fn next_supported_size(self, current: WidgetSize) -> WidgetSize {
        let supported = self.supported_sizes();
        if supported.is_empty() {
            return self.default_size();
        }
        let pos = supported.iter().position(|&s| s == current).unwrap_or(0);
        supported[(pos + 1) % supported.len()]
    }

    /// The supported size whose footprint is closest to `w × h` DIP (corner-drag resizing).
    pub fn nearest_supported_size(self, w_dip: f32, h_dip: f32) -> WidgetSize {
        let err = |s: WidgetSize| {
            let (w, h) = s.dimensions_dip();
            (w - w_dip).powi(2) + (h - h_dip).powi(2)
        };
        self.supported_sizes()
            .iter()
            .copied()
            .min_by(|a, b| err(*a).total_cmp(&err(*b)))
            .unwrap_or_default()
    }

    /// Returns `true` when this widget needs periodic `15 s` telemetry/time refresh while visible.
    /// Static widgets (`Notes`, `Calculator`, `Photos`, `Calendar`, `PinnedWindow`) wake 0 idle timers.
    pub fn is_dynamic_live_widget(self) -> bool {
        matches!(
            self,
            Self::Clock | Self::Weather | Self::Battery | Self::Media | Self::Notifications
        )
    }
}

/// Checks whether dragging `source` onto `target` can merge them into a Smart Stack.
pub fn can_merge_into_stack(source: &WidgetInstance, target: &WidgetInstance) -> bool {
    source.id != target.id
        && source.monitor_index == target.monitor_index
        && source.size == target.size
        && !matches!(source.kind, WidgetKind::PinnedWindow)
        && !matches!(target.kind, WidgetKind::PinnedWindow)
        && source.size != WidgetSize::Mini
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
            radius_scale.clamp(0.35, 1.50)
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

/// Notes one widget can hold.
pub const MAX_NOTES: usize = 8;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WidgetNote {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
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
    /// The "now playing" card stands on its second page, the lyrics.
    #[serde(default)]
    pub media_lyrics: bool,
    #[serde(default = "default_true_flag")]
    pub calendar_highlight_weekends: bool,
    #[serde(default)]
    pub note_title: String,
    #[serde(default)]
    pub note_text: String,
    /// The widget's other notes. `note_title`/`note_text` are the one it shows.
    #[serde(default)]
    pub note_others: Vec<WidgetNote>,
    /// Where the shown note sits among all of them.
    #[serde(default)]
    pub note_index: usize,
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
    #[serde(default = "default_true_flag")]
    pub stack_smart_rotate: bool,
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
    /// All notes of the widget in order, and which one it shows.
    pub fn note_book(&self) -> (Vec<WidgetNote>, usize) {
        let index = self.note_index.min(self.note_others.len());
        let mut notes = self.note_others.clone();
        notes.insert(
            index,
            WidgetNote {
                title: self.note_title.clone(),
                text: self.note_text.clone(),
            },
        );
        (notes, index)
    }

    /// Stores all notes and shows `current`. Blank ones are dropped.
    pub fn set_note_book(&mut self, mut notes: Vec<WidgetNote>, current: usize) {
        let blank = |n: &WidgetNote| n.title.trim().is_empty() && n.text.trim().is_empty();
        let mut current = current.min(notes.len().saturating_sub(1));
        current -= notes.iter().take(current).filter(|n| blank(n)).count();
        notes.retain(|n| !blank(n));
        notes.truncate(MAX_NOTES);
        current = current.min(notes.len().saturating_sub(1));
        let shown = if notes.is_empty() {
            WidgetNote::default()
        } else {
            notes.remove(current)
        };
        self.note_title = shown.title;
        self.note_text = shown.text;
        self.note_others = notes;
        self.note_index = current;
    }

    pub fn show_next_note(&mut self) {
        let (notes, index) = self.note_book();
        let next = (index + 1) % notes.len();
        self.set_note_book(notes, next);
    }

    /// Every page as (stack card, is the lyrics page). Lyrics are a second page of Music, also
    /// inside a Smart Stack; the smallest size has no room for them.
    fn page_list(&self, lyrics: bool) -> Vec<(usize, bool)> {
        let kinds = if self.kind == WidgetKind::Stack {
            self.stack_items.as_slice()
        } else {
            std::slice::from_ref(&self.kind)
        };
        let lyrics = lyrics && self.size != WidgetSize::Mini;
        kinds
            .iter()
            .enumerate()
            .flat_map(|(i, kind)| {
                let second = (lyrics && *kind == WidgetKind::Media).then_some((i, true));
                std::iter::once((i, false)).chain(second)
            })
            .collect()
    }

    /// The shown page and the number of pages, for the dots on the edge.
    pub fn page(&self, lyrics: bool) -> (usize, usize) {
        let pages = self.page_list(lyrics);
        let card = if self.kind == WidgetKind::Stack {
            self.stack_index % self.stack_items.len().max(1)
        } else {
            0
        };
        let shown = pages
            .iter()
            .position(|p| *p == (card, self.media_lyrics))
            .or_else(|| pages.iter().position(|p| p.0 == card))
            .unwrap_or(0);
        (shown, pages.len().max(1))
    }

    /// Turns to the next or the previous page. `false` when there is only one.
    pub fn turn_page(&mut self, forward: bool, lyrics: bool) -> bool {
        let (shown, len) = self.page(lyrics);
        if len < 2 {
            return false;
        }
        let next = (shown + if forward { 1 } else { len - 1 }) % len;
        let (card, words) = self.page_list(lyrics)[next];
        if self.kind == WidgetKind::Stack {
            self.stack_index = card;
        }
        self.media_lyrics = words;
        true
    }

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
            media_lyrics: false,
            calendar_highlight_weekends: true,
            note_title: String::new(),
            note_text: String::new(),
            note_others: Vec::new(),
            note_index: 0,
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
            stack_smart_rotate: true,
            pinned_exe_path: String::new(),
            pinned_title_hint: String::new(),
            pinned_topmost: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetsConfig {
    #[serde(default)]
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
            enabled: false,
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

    /// The free place closest to `(x, y)` for widget `id` on its monitor: the point itself when
    /// nothing is there, otherwise next to a neighbour with a 12 DIP gutter. `None` when the
    /// monitor has no room left.
    pub fn nearest_free_spot(
        &self,
        id: u64,
        x: f32,
        y: f32,
        work_w_dip: f32,
        work_h_dip: f32,
    ) -> Option<(f32, f32)> {
        const GUTTER: f32 = 12.0;
        let me = self.items.iter().find(|w| w.id == id)?;
        let (w, h) = me.size.dimensions_dip();
        let (max_x, max_y) = ((work_w_dip - w).max(0.0), (work_h_dip - h).max(0.0));
        let (x, y) = (x.clamp(0.0, max_x), y.clamp(0.0, max_y));
        let others: Vec<(f32, f32, f32, f32)> = self
            .items
            .iter()
            .filter(|o| o.id != id && o.monitor_index == me.monitor_index)
            .map(|o| {
                let (ow, oh) = o.size.dimensions_dip();
                (o.x_dip, o.y_dip, o.x_dip + ow, o.y_dip + oh)
            })
            .collect();
        // One DIP of slack: rounding to device pixels must not read as an overlap.
        let free = |cx: f32, cy: f32| {
            others.iter().all(|&(l, t, r, b)| {
                cx + w <= l + 1.0 || cx >= r - 1.0 || cy + h <= t + 1.0 || cy >= b - 1.0
            })
        };
        if free(x, y) {
            return Some((x, y));
        }
        let mut xs = vec![x, 0.0, max_x];
        let mut ys = vec![y, 0.0, max_y];
        for &(l, t, r, b) in &others {
            xs.extend([l - GUTTER - w, r + GUTTER, l, r - w]);
            ys.extend([t - GUTTER - h, b + GUTTER, t, b - h]);
        }
        xs.retain(|v| (0.0..=max_x).contains(v));
        ys.retain(|v| (0.0..=max_y).contains(v));
        let dist = |p: &(f32, f32)| (p.0 - x).powi(2) + (p.1 - y).powi(2);
        xs.iter()
            .flat_map(|&cx| ys.iter().map(move |&cy| (cx, cy)))
            .filter(|&(cx, cy)| free(cx, cy))
            .min_by(|a, b| dist(a).total_cmp(&dist(b)))
    }

    pub fn remove_widget(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|w| w.id != id);
        self.items.len() != before
    }

    /// Merges `source_id` into `target_id` as a Smart Stack (preserving `target`'s position & size).
    /// Returns `Some(target_id)` on success.
    pub fn merge_widgets_into_stack(&mut self, source_id: u64, target_id: u64) -> Option<u64> {
        let src_pos = self.items.iter().position(|w| w.id == source_id)?;
        let tgt_pos = self.items.iter().position(|w| w.id == target_id)?;
        if src_pos == tgt_pos {
            return None;
        }
        if !can_merge_into_stack(&self.items[src_pos], &self.items[tgt_pos]) {
            return None;
        }
        let src = self.items.remove(src_pos);
        let adj_tgt_pos = if src_pos < tgt_pos {
            tgt_pos - 1
        } else {
            tgt_pos
        };
        let tgt = self.items.get_mut(adj_tgt_pos)?;

        let mut merged: Vec<WidgetKind> = Vec::with_capacity(8);
        let push_unique = |list: &mut Vec<WidgetKind>, k: WidgetKind| {
            if !matches!(k, WidgetKind::Stack | WidgetKind::PinnedWindow)
                && !list.contains(&k)
                && list.len() < 8
            {
                list.push(k);
            }
        };
        if tgt.kind == WidgetKind::Stack {
            for &k in &tgt.stack_items {
                push_unique(&mut merged, k);
            }
        } else {
            push_unique(&mut merged, tgt.kind);
        }
        let focus_idx = merged.len();
        if src.kind == WidgetKind::Stack {
            for &k in &src.stack_items {
                push_unique(&mut merged, k);
            }
        } else {
            push_unique(&mut merged, src.kind);
        }
        if merged.is_empty() {
            merged = default_stack_items();
        }
        tgt.kind = WidgetKind::Stack;
        tgt.stack_items = merged;
        tgt.stack_index = focus_idx.min(tgt.stack_items.len().saturating_sub(1));
        tgt.stack_smart_rotate = true;
        // Carry over user-configured fields from `src` when `tgt` left them empty.
        if tgt.note_title.is_empty() && !src.note_title.is_empty() {
            tgt.note_title = src.note_title;
        }
        if tgt.note_text.is_empty() && !src.note_text.is_empty() {
            tgt.note_text = src.note_text;
        }
        if tgt.note_others.is_empty() && !src.note_others.is_empty() {
            tgt.note_others = src.note_others;
        }
        if tgt.photo_path.is_empty() && !src.photo_path.is_empty() {
            tgt.photo_path = src.photo_path;
        }
        if tgt.city_override.is_empty() && !src.city_override.is_empty() {
            tgt.city_override = src.city_override;
            tgt.weather_lat_override = src.weather_lat_override;
            tgt.weather_lon_override = src.weather_lon_override;
        }
        Some(tgt.id)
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
            w.note_others.truncate(MAX_NOTES - 1);
            for note in &mut w.note_others {
                if note.title.chars().count() > 64 {
                    note.title = note.title.chars().take(64).collect();
                }
                if note.text.chars().count() > 1200 {
                    note.text = note.text.chars().take(1200).collect();
                }
            }
            w.note_index = w.note_index.min(w.note_others.len());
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
    #[test]
    fn lyrics_are_a_second_page_of_music_also_inside_a_stack() {
        use super::*;
        let mut one = WidgetInstance::new(1, WidgetKind::Media, WidgetSize::Small, 0.0, 0.0);
        assert_eq!(one.page(true), (0, 2));
        assert!(one.turn_page(true, true) && one.media_lyrics);
        assert!(one.turn_page(true, true) && !one.media_lyrics);
        assert!(!one.turn_page(true, false), "lyrics off: one page");
        one.size = WidgetSize::Mini;
        assert_eq!(one.page(true), (0, 1));

        let mut stack = WidgetInstance::new(2, WidgetKind::Stack, WidgetSize::Large, 0.0, 0.0);
        stack.stack_items = vec![WidgetKind::Clock, WidgetKind::Media];
        stack.stack_index = 0;
        assert_eq!(stack.page(true), (0, 3));
        // Backwards from the first card lands on the lyrics, the last page.
        assert!(stack.turn_page(false, true));
        assert_eq!((stack.stack_index, stack.media_lyrics), (1, true));
        assert_eq!(stack.page(true), (2, 3));
        assert!(stack.turn_page(true, true));
        assert_eq!((stack.stack_index, stack.media_lyrics), (0, false));
    }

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

    #[test]
    fn dropped_widget_never_covers_a_neighbour() {
        let mut cfg = WidgetsConfig::default();
        let a = cfg.add_widget(WidgetKind::Clock, WidgetSize::Small);
        let b = cfg.add_widget(WidgetKind::Calendar, WidgetSize::Small);
        for (id, x, y) in [(a, 100.0, 100.0), (b, 600.0, 600.0)] {
            let w = cfg.items.iter_mut().find(|w| w.id == id).unwrap();
            (w.x_dip, w.y_dip) = (x, y);
        }
        // Free place: exactly where it was dropped.
        assert_eq!(
            cfg.nearest_free_spot(b, 500.0, 300.0, 1920.0, 1040.0),
            Some((500.0, 300.0))
        );
        // On top of a neighbour: beside it, with the gutter.
        assert_eq!(
            cfg.nearest_free_spot(b, 200.0, 110.0, 1920.0, 1040.0),
            Some((288.0, 110.0))
        );
        // Off-screen: pulled back in.
        assert_eq!(
            cfg.nearest_free_spot(b, 5000.0, -40.0, 1920.0, 1040.0),
            Some((1744.0, 0.0))
        );
        // No room at all.
        assert_eq!(cfg.nearest_free_spot(b, 0.0, 0.0, 300.0, 300.0), None);
    }

    #[test]
    fn corner_drag_picks_the_closest_supported_size() {
        assert_eq!(
            WidgetKind::Weather.nearest_supported_size(350.0, 200.0),
            WidgetSize::MediumHorizontal
        );
        // Weather has no vertical layout, so a tall drag lands on a supported one.
        assert!(WidgetKind::Weather
            .supports_size(WidgetKind::Weather.nearest_supported_size(176.0, 364.0)));
    }

    #[test]
    fn supported_sizes_omit_unsupported_layouts_and_cycle_cleanly() {
        assert_eq!(
            WidgetKind::Weather.supported_sizes(),
            &[
                WidgetSize::Small,
                WidgetSize::MediumHorizontal,
                WidgetSize::Large
            ]
        );
        assert!(!WidgetKind::Weather.supports_size(WidgetSize::ExtraLarge));
        assert!(!WidgetKind::Calculator.supports_size(WidgetSize::ExtraLarge));
        assert_eq!(
            WidgetKind::Weather.next_supported_size(WidgetSize::Large),
            WidgetSize::Small
        );
        for &kind in WidgetKind::ALL {
            assert!(
                kind.supports_size(kind.default_size()),
                "{kind:?} default_size must be in supported_sizes"
            );
        }
    }

    #[test]
    fn smart_stack_merge_eligibility_and_deduplication() {
        let mut cfg = WidgetsConfig::default();
        let a = cfg.add_widget(WidgetKind::Clock, WidgetSize::MediumHorizontal);
        let b = cfg.add_widget(WidgetKind::Weather, WidgetSize::MediumHorizontal);
        let c = cfg.add_widget(WidgetKind::Notes, WidgetSize::Small);
        let p = cfg.add_widget(WidgetKind::PinnedWindow, WidgetSize::MediumHorizontal);

        // Same size, non-pinned, same monitor -> eligible.
        assert!(can_merge_into_stack(&cfg.items[0], &cfg.items[1]));
        // Different size -> ineligible.
        assert!(!can_merge_into_stack(&cfg.items[0], &cfg.items[2]));
        // PinnedWindow -> ineligible.
        assert!(!can_merge_into_stack(&cfg.items[3], &cfg.items[0]));
        assert!(!can_merge_into_stack(&cfg.items[0], &cfg.items[3]));
        // Self merge -> ineligible.
        assert!(!can_merge_into_stack(&cfg.items[0], &cfg.items[0]));

        // Merge Clock onto Weather => target Weather becomes Smart Stack [Weather, Clock]
        assert_eq!(cfg.merge_widgets_into_stack(a, b), Some(b));
        assert_eq!(cfg.items.len(), 3);
        let stack = cfg.items.iter().find(|w| w.id == b).unwrap();
        assert_eq!(stack.kind, WidgetKind::Stack);
        assert_eq!(
            stack.stack_items,
            vec![WidgetKind::Weather, WidgetKind::Clock]
        );
        assert_eq!(stack.stack_index, 1);
        assert!(stack.stack_smart_rotate);
        // Unrelated widgets untouched
        assert!(cfg.items.iter().any(|w| w.id == c));
        assert!(cfg.items.iter().any(|w| w.id == p));
    }

    #[test]
    fn dynamic_live_widget_classification_matches_zero_idle_contract() {
        assert!(!WidgetKind::Notes.is_dynamic_live_widget());
        assert!(!WidgetKind::Calculator.is_dynamic_live_widget());
        assert!(!WidgetKind::Photos.is_dynamic_live_widget());
        assert!(!WidgetKind::Calendar.is_dynamic_live_widget());
        assert!(!WidgetKind::PinnedWindow.is_dynamic_live_widget());
        assert!(WidgetKind::Clock.is_dynamic_live_widget());
        assert!(WidgetKind::Weather.is_dynamic_live_widget());
        assert!(WidgetKind::Battery.is_dynamic_live_widget());
        assert!(WidgetKind::Media.is_dynamic_live_widget());
        assert!(WidgetKind::Notifications.is_dynamic_live_widget());
    }
}

#[cfg(test)]
mod note_book_tests {
    use super::*;

    fn note(title: &str) -> WidgetNote {
        WidgetNote {
            title: title.into(),
            text: String::new(),
        }
    }

    #[test]
    fn notes_keep_their_order_while_the_shown_one_changes() {
        let mut w: WidgetInstance =
            toml::from_str("id = 1\nkind = \"notes\"\nnote_title = \"old\"")
                .unwrap_or_else(|e| panic!("old config must still load: {e}"));
        assert_eq!(w.note_book(), (vec![note("old")], 0));
        w.set_note_book(vec![note("a"), note(""), note("b"), note("c")], 2);
        assert_eq!(w.note_book(), (vec![note("a"), note("b"), note("c")], 1));
        w.show_next_note();
        w.show_next_note();
        assert_eq!(w.note_title, "a");
        assert_eq!(w.note_book().0.len(), 3);
    }
}
