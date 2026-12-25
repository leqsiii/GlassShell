use glass_core::{ClockWidgetMode, UiLang, WidgetInstance, WidgetKind};
use glass_win_shell::{
    get_battery_details, is_focus_dnd_active, latest_notifications_snapshot, BatteryDetails,
    LocalDateTime, MediaTrackInfo, PowerMode, WeatherSnapshot,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::UI::Shell::SHCreateStreamOnFileW;

/// Interactive click actions inside desktop widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetHitAction {
    OpenSettings,
    ClockMode(ClockWidgetMode),
    TimerToggle,
    TimerReset,
    TimerEditCustom,
    /// One of the ready durations, in seconds.
    TimerPreset(u16),
    StopwatchToggle,
    StopwatchLap,
    StopwatchReset,
    NotesEdit,
    NoteNext,
    PhotoPick,
    PhotoPrev,
    PhotoNext,
    WeatherRefresh,
    BatteryOpenSettings,
    NotificationsOpenCenter,
    NotificationsClear,
    /// The row in this place: open it to its full text, or close it.
    NotificationToggle(u8),
    NotificationDismiss(u8),
    NoteToggleCheck(usize),
    CalendarPrevMonth,
    CalendarNextMonth,
    CalendarToday,
    /// A cell of the month grid, 0..42: shows how far that day is.
    CalendarCell(u8),
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaShuffle,
    MediaRepeat,
    /// The progress bar: press or drag to move inside the track.
    MediaSeek,
    /// Cover art and title: bring the player to the front.
    MediaOpenApp,
    /// The switch between the cover and the lyrics.
    StackPrev,
    StackNext,
    CalcKey(u8),
    CalcCopyResult,
    PinPickWindow,
    PinFocusWindow,
    PinToggleTopmost,
    PinUnpin,
    PinRefresh,
    ResizeNext,
    /// The "−" badge shown on every widget in Desktop Edit Mode.
    EditRemove,
}

/// Canonical 5×4 keypad matching Dark & Light Widget Parity (`07.html` Card 7F).
/// Row 5 uses a double-wide `0` followed by `.` and `=`.
pub const CALC_KEYS: [&str; 19] = [
    "C", "⌫", "%", "÷", "7", "8", "9", "×", "4", "5", "6", "−", "1", "2", "3", "+", "0", ".", "=",
];

/// Compact 4×4 key subset (indices into `CALC_KEYS`) so `Mini (1×1)` Calculator stays fully usable.
pub const CALC_MINI_INDICES: [u8; 16] = [
    4, 5, 6, 3, // 7 8 9 ÷
    8, 9, 10, 7, // 4 5 6 ×
    12, 13, 14, 11, // 1 2 3 −
    0, 16, 18, 15, // C 0 = +
];

#[derive(Debug, Clone)]
pub struct CalcRuntimeState {
    pub expr: String,
    pub display: String,
    pub history: String,
    pub just_evaluated: bool,
    pub is_error: bool,
    pub copied_at: Option<Instant>,
}

impl Default for CalcRuntimeState {
    fn default() -> Self {
        Self {
            expr: String::new(),
            display: "0".to_string(),
            history: String::new(),
            just_evaluated: false,
            is_error: false,
            copied_at: None,
        }
    }
}

/// Splits an expression into `(prefix_ending_with_op, trailing_number)`.
fn split_trailing_number(expr: &str) -> (&str, &str) {
    let mut split_idx = 0usize;
    for (idx, ch) in expr.char_indices() {
        if matches!(ch, '+' | '−' | '×' | '÷' | '*' | '/' | '-') {
            // Preserve a leading unary minus or unary minus right after another operator.
            if idx == 0 {
                continue;
            }
            let prev = expr[..idx].chars().last();
            if matches!(
                prev,
                Some('+' | '−' | '×' | '÷' | '*' | '/' | '-' | 'e' | 'E')
            ) {
                continue;
            }
            split_idx = idx + ch.len_utf8();
        }
    }
    (&expr[..split_idx], &expr[split_idx..])
}

impl CalcRuntimeState {
    pub fn press_key(&mut self, key: &str) {
        self.copied_at = None;
        match key {
            "C" => {
                self.expr.clear();
                self.display = "0".to_string();
                self.history.clear();
                self.just_evaluated = false;
                self.is_error = false;
            }
            "⌫" => {
                if self.just_evaluated || self.is_error {
                    self.expr.clear();
                    self.display = "0".to_string();
                    self.just_evaluated = false;
                    self.is_error = false;
                } else {
                    self.expr.pop();
                    self.display = if self.expr.is_empty() {
                        "0".to_string()
                    } else {
                        self.expr.clone()
                    };
                }
            }
            "=" => {
                if self.is_error {
                    return;
                }
                let candidate = if self.expr.is_empty() {
                    self.display.clone()
                } else {
                    self.expr.clone()
                };
                if let Some(val) = glass_core::eval_calc_input(&candidate) {
                    let fmt = glass_core::format_calc_number(val);
                    self.history = format!("{candidate} =");
                    self.display = fmt.clone();
                    self.expr = fmt;
                    self.just_evaluated = true;
                    self.is_error = false;
                } else {
                    self.display = UiLang::En.t("widgets.error").to_string();
                    self.expr.clear();
                    self.just_evaluated = true;
                    self.is_error = true;
                }
            }
            "%" => {
                if self.is_error {
                    return;
                }
                let source = if self.expr.is_empty() {
                    self.display.clone()
                } else {
                    self.expr.clone()
                };
                let (prefix, tail) = split_trailing_number(&source);
                if let Some(val) = glass_core::eval_calc_input(tail) {
                    let fmt = glass_core::format_calc_number(val * 0.01);
                    self.expr = format!("{prefix}{fmt}");
                    self.display = self.expr.clone();
                    if prefix.is_empty() {
                        self.just_evaluated = true;
                    }
                }
            }
            "±" => {
                if self.is_error {
                    return;
                }
                let source = if self.expr.is_empty() {
                    self.display.clone()
                } else {
                    self.expr.clone()
                };
                let (prefix, tail) = split_trailing_number(&source);
                if tail.is_empty() {
                    return;
                }
                if let Some(val) = glass_core::eval_calc_input(tail) {
                    let negated = -val;
                    if let Some(before_plus) = prefix.strip_suffix('+') {
                        if negated < 0.0 {
                            let fmt = glass_core::format_calc_number(-negated);
                            self.expr = format!("{before_plus}−{fmt}");
                        } else {
                            let fmt = glass_core::format_calc_number(negated);
                            self.expr = format!("{prefix}{fmt}");
                        }
                    } else if let Some(before_minus) = prefix.strip_suffix('−') {
                        let fmt = glass_core::format_calc_number(negated.abs());
                        self.expr = format!("{before_minus}+{fmt}");
                    } else {
                        let fmt = glass_core::format_calc_number(negated);
                        self.expr = format!("{prefix}{fmt}");
                    }
                    self.display = self.expr.clone();
                }
            }
            op @ ("+" | "−" | "×" | "÷") => {
                if self.is_error {
                    self.is_error = false;
                    self.expr = "0".to_string();
                }
                self.just_evaluated = false;
                if self.expr.is_empty() {
                    self.expr = self.display.clone();
                }
                if self.expr.ends_with(['+', '−', '×', '÷', '*', '/', '-']) {
                    self.expr.pop();
                }
                self.expr.push_str(op);
                self.display = self.expr.clone();
            }
            "." => {
                if self.just_evaluated || self.is_error {
                    self.expr.clear();
                    self.just_evaluated = false;
                    self.is_error = false;
                }
                let (_, tail) = split_trailing_number(&self.expr);
                if tail.contains('.') {
                    return;
                }
                if self.expr.chars().count() < 48 {
                    if tail.is_empty() {
                        self.expr.push_str("0.");
                    } else {
                        self.expr.push('.');
                    }
                    self.display = self.expr.clone();
                }
            }
            digit => {
                if self.just_evaluated || self.is_error {
                    self.expr.clear();
                    self.just_evaluated = false;
                    self.is_error = false;
                }
                let (prefix, tail) = split_trailing_number(&self.expr);
                if tail == "0" {
                    if digit == "0" {
                        return;
                    }
                    self.expr = format!("{prefix}{digit}");
                    self.display = self.expr.clone();
                    return;
                }
                if self.expr.chars().count() < 48 {
                    self.expr.push_str(digit);
                    self.display = self.expr.clone();
                }
            }
        }
    }
}

/// The month grid always has six rows, so it never jumps when the month changes.
pub const CALENDAR_ROWS: usize = 6;

/// Where the month grid lies, and whether it uses the large type.
pub fn calendar_grid_area(size: glass_core::WidgetSize, w: f32, h: f32) -> (D2D_RECT_F, bool) {
    use glass_core::WidgetSize as S;
    let pad = 14.0;
    let r = |left: f32, top: f32, right: f32, bottom: f32| D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    };
    match size {
        S::Mini | S::Small => (
            r(pad - 2.0, pad + 18.0, w - pad + 2.0, h - pad + 2.0),
            false,
        ),
        S::MediumHorizontal => (
            r(pad + 138.0, pad + 18.0, w - pad + 2.0, h - pad + 2.0),
            false,
        ),
        S::MediumVertical => (r(pad - 2.0, pad + 88.0, w - pad + 2.0, h - pad), false),
        S::Large | S::ExtraLarge => (r(pad, pad + 32.0, w - pad, h - pad), true),
    }
}

/// One cell of the month grid, shared by drawing and hit testing.
pub fn calendar_cell(area: D2D_RECT_F, large: bool, idx: usize) -> D2D_RECT_F {
    let rows_top = area.top + if large { 24.0 } else { 18.0 };
    let col_w = (area.right - area.left) / 7.0;
    let row_h = (area.bottom - rows_top) / CALENDAR_ROWS as f32;
    let (col, row) = ((idx % 7) as f32, (idx / 7) as f32);
    D2D_RECT_F {
        left: area.left + col * col_w,
        top: rows_top + row * row_h,
        right: area.left + (col + 1.0) * col_w,
        bottom: rows_top + (row + 1.0) * row_h,
    }
}

/// Days from 1970-01-01 to a date of the Gregorian calendar.
pub fn day_number(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Checked and total items of a note's checklist.
pub fn checklist_progress(text: &str) -> (usize, usize) {
    text.lines()
        .filter_map(parse_note_checklist_line)
        .fold((0, 0), |(done, all), (checked, _)| {
            (done + usize::from(checked), all + 1)
        })
}

/// Shifts `(year, month)` by `delta_months` (handles year wrap cleanly).
pub fn shift_year_month(year: i32, month: u32, delta_months: i32) -> (i32, u32) {
    let total = year * 12 + (month.clamp(1, 12) as i32 - 1) + delta_months;
    let ny = total.div_euclid(12);
    let nm = (total.rem_euclid(12) + 1) as u32;
    (ny, nm)
}

/// Parses a Markdown-style checklist line (`[ ] `, `[x] `, `- [ ] `, `- [x] `).
/// Returns `Some((checked, label))` if the line is a checklist item.
pub fn parse_note_checklist_line(line: &str) -> Option<(bool, &str)> {
    let rest = line.trim_start();
    if let Some(after) = rest.strip_prefix("- [ ] ") {
        Some((false, after))
    } else if let Some(after) = rest
        .strip_prefix("- [x] ")
        .or_else(|| rest.strip_prefix("- [X] "))
    {
        Some((true, after))
    } else if let Some(after) = rest.strip_prefix("[ ] ") {
        Some((false, after))
    } else if let Some(after) = rest
        .strip_prefix("[x] ")
        .or_else(|| rest.strip_prefix("[X] "))
    {
        Some((true, after))
    } else if rest == "- [ ]" || rest == "[ ]" {
        Some((false, ""))
    } else if rest == "- [x]" || rest == "- [X]" || rest == "[x]" || rest == "[X]" {
        Some((true, ""))
    } else {
        None
    }
}

#[derive(Debug, Clone)]
pub struct ClockRuntimeState {
    pub timer_total_secs: u32,
    pub timer_remaining_ms: u64,
    pub timer_running: bool,
    pub timer_finished: bool,
    pub timer_deadline: Option<Instant>,
    pub sw_elapsed_ms: u64,
    pub sw_running: bool,
    pub sw_laps_ms: Vec<u64>,
    pub last_tick: Instant,
}

impl ClockRuntimeState {
    pub fn new(preset_secs: u32) -> Self {
        let secs = preset_secs.clamp(1, 86_400);
        Self {
            timer_total_secs: secs,
            timer_remaining_ms: (secs as u64) * 1000,
            timer_running: false,
            timer_finished: false,
            timer_deadline: None,
            sw_elapsed_ms: 0,
            sw_running: false,
            sw_laps_ms: Vec::new(),
            last_tick: Instant::now(),
        }
    }

    /// Returns `true` whenever either the Timer or Stopwatch is running — even if the user
    /// switched the Clock widget to another tab or the widget is hidden in fullscreen.
    pub fn is_actively_ticking(&self, _mode: ClockWidgetMode) -> bool {
        self.timer_running || self.sw_running
    }

    pub fn has_background_activity(&self) -> bool {
        self.timer_running || self.sw_running
    }

    pub fn toggle_timer(&mut self) {
        let now = Instant::now();
        if self.timer_finished || self.timer_remaining_ms == 0 {
            self.timer_remaining_ms = (self.timer_total_secs as u64) * 1000;
            self.timer_finished = false;
            self.timer_running = true;
            self.timer_deadline = Some(now + Duration::from_millis(self.timer_remaining_ms));
            self.last_tick = now;
        } else if self.timer_running {
            if let Some(dl) = self.timer_deadline.take() {
                self.timer_remaining_ms = dl.saturating_duration_since(now).as_millis() as u64;
            }
            self.timer_running = false;
            self.last_tick = now;
        } else {
            self.timer_running = true;
            self.timer_deadline = Some(now + Duration::from_millis(self.timer_remaining_ms));
            self.last_tick = now;
        }
    }

    pub fn reset_timer(&mut self) {
        self.timer_running = false;
        self.timer_finished = false;
        self.timer_deadline = None;
        self.timer_remaining_ms = (self.timer_total_secs as u64) * 1000;
        self.last_tick = Instant::now();
    }

    pub fn set_timer_preset(&mut self, secs: u32) {
        self.set_timer_custom(secs, false);
    }

    pub fn set_timer_custom(&mut self, secs: u32, auto_start: bool) {
        let clamped = secs.clamp(1, 86_400);
        let now = Instant::now();
        self.timer_total_secs = clamped;
        self.timer_remaining_ms = (clamped as u64) * 1000;
        self.timer_finished = false;
        self.timer_running = auto_start;
        self.timer_deadline = if auto_start {
            Some(now + Duration::from_millis(self.timer_remaining_ms))
        } else {
            None
        };
        self.last_tick = now;
    }

    pub fn toggle_stopwatch(&mut self) {
        self.sw_running = !self.sw_running;
        self.last_tick = Instant::now();
    }

    pub fn lap_stopwatch(&mut self) {
        if self.sw_elapsed_ms > 0 {
            self.sw_laps_ms.insert(0, self.sw_elapsed_ms);
            if self.sw_laps_ms.len() > 8 {
                self.sw_laps_ms.truncate(8);
            }
        }
    }

    pub fn reset_stopwatch(&mut self) {
        self.sw_running = false;
        self.sw_elapsed_ms = 0;
        self.sw_laps_ms.clear();
        self.last_tick = Instant::now();
    }

    /// Advances active timer/stopwatch and returns `(visual_changed, timer_just_finished)`.
    pub fn tick(&mut self, now: Instant) -> (bool, bool) {
        let elapsed = now.saturating_duration_since(self.last_tick);
        let dt_ms = elapsed.as_millis() as u64;
        if dt_ms == 0 && !self.timer_running {
            return (false, false);
        }
        self.last_tick = now;
        let mut changed = false;
        let mut finished_now = false;
        if self.timer_running {
            let prev_sec = self.timer_remaining_ms.div_ceil(1000);
            let next_rem = if let Some(dl) = self.timer_deadline {
                dl.saturating_duration_since(now).as_millis() as u64
            } else {
                self.timer_remaining_ms.saturating_sub(dt_ms)
            };
            if next_rem == 0 {
                self.timer_remaining_ms = 0;
                self.timer_running = false;
                self.timer_deadline = None;
                self.timer_finished = true;
                finished_now = true;
                changed = true;
            } else {
                self.timer_remaining_ms = next_rem;
                if self.timer_remaining_ms.div_ceil(1000) != prev_sec {
                    changed = true;
                }
            }
        }
        if self.sw_running && dt_ms > 0 {
            let prev_tenth = self.sw_elapsed_ms / 100;
            self.sw_elapsed_ms = self.sw_elapsed_ms.saturating_add(dt_ms);
            if self.sw_elapsed_ms / 100 != prev_tenth {
                changed = true;
            }
        }
        (changed, finished_now)
    }

    pub fn timer_progress(&self) -> f32 {
        let total = (self.timer_total_secs as f32 * 1000.0).max(1.0);
        (self.timer_remaining_ms as f32 / total).clamp(0.0, 1.0)
    }

    pub fn format_timer(&self) -> String {
        let total_secs = self.timer_remaining_ms.div_ceil(1000);
        let h = total_secs / 3600;
        let m = (total_secs % 3600) / 60;
        let s = total_secs % 60;
        if h > 0 {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{m:02}:{s:02}")
        }
    }

    pub fn format_stopwatch(&self) -> String {
        format_ms_stopwatch(self.sw_elapsed_ms)
    }
}

pub fn format_ms_stopwatch(ms: u64) -> String {
    let total_secs = ms / 1000;
    let m = total_secs / 60;
    let s = total_secs % 60;
    let tenths = (ms % 1000) / 100;
    format!("{m:02}:{s:02}.{tenths}")
}

/// Parses human-entered timer durations into seconds (`1..=86_400`):
/// - `MM:SS` (e.g. `05:30`, `0:45`)
/// - `HH:MM:SS` (e.g. `1:15:00`)
/// - Bare numbers treated as minutes (e.g. `7` -> 420s, `1.5` -> 90s)
/// - Unit / compound strings in EN/UK/RU (e.g. `45s`, `45с`, `15хв`, `1h 30m`, `1г 20хв 10с`)
pub fn parse_timer_duration_secs(input: &str) -> Option<u32> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let norm: String = trimmed
        .chars()
        .map(|c| match c {
            '：' => ':',
            ',' => '.',
            _ => c,
        })
        .collect();

    if norm.contains(':') {
        let parts: Vec<&str> = norm.split(':').map(|p| p.trim()).collect();
        if parts.len() == 2 {
            let m: u64 = parts[0].parse().ok()?;
            let s: u64 = parts[1].parse().ok()?;
            let total = m.saturating_mul(60).saturating_add(s);
            return (total >= 1).then(|| total.min(86_400) as u32);
        } else if parts.len() == 3 {
            let h: u64 = parts[0].parse().ok()?;
            let m: u64 = parts[1].parse().ok()?;
            let s: u64 = parts[2].parse().ok()?;
            let total = h
                .saturating_mul(3600)
                .saturating_add(m.saturating_mul(60))
                .saturating_add(s);
            return (total >= 1).then(|| total.min(86_400) as u32);
        }
        return None;
    }

    // Parse compound `number [unit]` chunks (e.g. "1h 30m", "45s", "15хв 30с", or plain "12")
    let mut chars = norm.chars().peekable();
    let mut total_secs = 0.0_f64;
    let mut count = 0usize;
    while chars.peek().is_some() {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        if chars.peek().is_none() {
            break;
        }
        let mut num_buf = String::new();
        while chars
            .peek()
            .is_some_and(|c| c.is_ascii_digit() || *c == '.')
        {
            num_buf.push(chars.next()?);
        }
        if num_buf.is_empty() {
            return None;
        }
        let val: f64 = num_buf.parse().ok()?;
        if !val.is_finite() || val < 0.0 {
            return None;
        }
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let mut unit_buf = String::new();
        while chars.peek().is_some_and(|c| c.is_alphabetic()) {
            unit_buf.push(chars.next()?);
        }
        let unit = unit_buf.to_lowercase();
        let mult = match unit.as_str() {
            "" => {
                // Bare number without unit -> minutes (only allowed as a single token)
                if count > 0 {
                    return None;
                }
                60.0
            }
            "h" | "hr" | "hrs" | "hour" | "hours" | "г" | "год" | "ч" | "час" | "часа"
            | "часов" => 3600.0,
            "m" | "min" | "mins" | "minute" | "minutes" | "хв" | "хвил" | "м" | "мин" | "минут" => {
                60.0
            }
            "s" | "sec" | "secs" | "second" | "seconds" | "с" | "сек" | "секунд" => 1.0,
            _ => return None,
        };
        total_secs += val * mult;
        count += 1;
    }

    if count == 0 || !total_secs.is_finite() {
        return None;
    }
    let rounded = total_secs.round() as u64;
    (rounded >= 1).then(|| rounded.min(86_400) as u32)
}

/// Formats seconds as `MM:SS` or `H:MM:SS` for timer inputs & badges.
pub fn format_timer_hms(secs: u32) -> String {
    let clamped = secs.clamp(1, 86_400);
    let h = clamped / 3600;
    let m = (clamped % 3600) / 60;
    let s = clamped % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Compact human-readable timer summary (e.g. `45s`, `5m`, `1h 30m`, `2:30`).
pub fn format_timer_short(secs: u32, lang: UiLang) -> String {
    let s = secs.clamp(1, 86_400);
    let (su, mu, hu) = match lang {
        UiLang::Uk => ("с", "хв", "г"),
        UiLang::Ru => ("с", "м", "ч"),
        _ => ("s", "m", "h"),
    };
    if s < 60 {
        format!("{s}{su}")
    } else if s.is_multiple_of(3600) {
        format!("{}{hu}", s / 3600)
    } else if s.is_multiple_of(60) {
        let h = s / 3600;
        let m = (s % 3600) / 60;
        if h > 0 {
            format!("{h}{hu} {m}{mu}")
        } else {
            format!("{m}{mu}")
        }
    } else {
        format_timer_hms(s)
    }
}

#[derive(Debug, Clone)]
pub struct CalendarGrid {
    pub year: i32,
    pub month: u32,
    pub today: Option<u32>,
    pub weekday_mon0: usize,
    pub days_in_month: u32,
    /// 42 cells (6 rows x 7 cols, Monday-first or Sunday-first). `Some(day)` for days inside current month.
    pub cells: [Option<u32>; 42],
    /// Adjacent-month spillover dates `(day, month_delta)` where `-1` = previous month, `+1` = next month.
    pub spillover: [Option<(u32, i8)>; 42],
    pub used_rows: usize,
}

pub fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Sakamoto's algorithm returning 0 = Monday .. 6 = Sunday.
pub fn weekday_mon0(year: i32, month: u32, day: u32) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let m = (month as usize).clamp(1, 12) - 1;
    let sun0 = (y + y / 4 - y / 100 + y / 400 + T[m] + day as i32).rem_euclid(7) as usize;
    (sun0 + 6) % 7
}

impl CalendarGrid {
    pub fn from_local(dt: &LocalDateTime) -> Self {
        Self::new_with_start(dt.year as i32, dt.month as u32, Some(dt.day as u32), false)
    }

    pub fn from_local_with_start(dt: &LocalDateTime, sunday_first: bool) -> Self {
        Self::new_with_start(
            dt.year as i32,
            dt.month as u32,
            Some(dt.day as u32),
            sunday_first,
        )
    }

    pub fn new(year: i32, month: u32, today: u32) -> Self {
        Self::new_with_start(
            year,
            month,
            if today == 0 { None } else { Some(today) },
            false,
        )
    }

    pub fn new_with_start(year: i32, month: u32, today: Option<u32>, sunday_first: bool) -> Self {
        let m = month.clamp(1, 12);
        let dim = days_in_month(year, m);
        let first_mon0 = weekday_mon0(year, m, 1);
        let first_col = if sunday_first {
            (first_mon0 + 1) % 7
        } else {
            first_mon0
        };
        let mut cells = [None; 42];
        let mut spillover = [None; 42];
        let (prev_y, prev_m) = shift_year_month(year, m, -1);
        let prev_dim = days_in_month(prev_y, prev_m);
        for (c, slot) in spillover.iter_mut().enumerate().take(first_col) {
            let day = prev_dim.saturating_sub((first_col - 1 - c) as u32);
            *slot = Some((day, -1));
        }
        for d in 1..=dim {
            let idx = first_col + (d as usize - 1);
            if idx < 42 {
                cells[idx] = Some(d);
            }
        }
        let last_idx = first_col + dim as usize;
        let used_rows = last_idx.div_ceil(7).clamp(4, 6);
        let shown_cells = (used_rows * 7).min(42);
        for (next_d, slot) in (1u32..).zip(spillover.iter_mut().take(shown_cells).skip(last_idx)) {
            *slot = Some((next_d, 1));
        }
        let td = today.filter(|&d| d >= 1 && d <= dim);
        Self {
            year,
            month: m,
            today: td,
            weekday_mon0: weekday_mon0(year, m, td.unwrap_or(1)),
            days_in_month: dim,
            cells,
            spillover,
            used_rows,
        }
    }
}

pub fn month_name(month: u32, lang: UiLang) -> String {
    glass_win_shell::localized_month_name(month.clamp(1, 12) as u16, lang).to_string()
}

pub fn weekday_name_mon0(idx: usize, lang: UiLang) -> &'static str {
    let i = idx % 7;
    match lang {
        UiLang::Ru => [
            "Понедельник",
            "Вторник",
            "Среда",
            "Четверг",
            "Пятница",
            "Суббота",
            "Воскресенье",
        ][i],
        UiLang::Uk => [
            "Понеділок",
            "Вівторок",
            "Середа",
            "Четвер",
            "Пʼятниця",
            "Субота",
            "Неділя",
        ][i],
        UiLang::En => [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ][i],
        _ => lang.weekday_short(i),
    }
}

pub fn weekday_initials(lang: UiLang, sunday_first: bool) -> [String; 7] {
    let mut mon_first: [String; 7] = std::array::from_fn(|i| {
        let s = lang.weekday_short(i);
        s.chars()
            .next()
            .map(|c| c.to_uppercase().collect::<String>())
            .unwrap_or_else(|| "?".to_string())
    });
    if sunday_first {
        mon_first.rotate_right(1);
    }
    mon_first
}

pub fn is_weekend_col(col: usize, sunday_first: bool) -> bool {
    if sunday_first {
        col == 0 || col == 6
    } else {
        col >= 5
    }
}

pub fn short_weekday_from_iso(iso_date: &str, lang: UiLang) -> &'static str {
    glass_core::weekday_mon0_from_iso(iso_date)
        .map(|mon0| lang.weekday_short(mon0))
        .unwrap_or("—")
}

#[derive(Debug, Clone)]
pub struct NotificationCardItem {
    pub source: String,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub accent_tone: u8, // 0 = neutral, 1 = accent, 2 = warning, 3 = success
    pub is_placeholder: bool,
    /// What a cleared card is remembered by.
    pub key: String,
    pub bridge_id: Option<u32>,
}

pub fn collect_notification_items(
    inst: &WidgetInstance,
    lang: UiLang,
    bat: &BatteryDetails,
    weather: Option<&WeatherSnapshot>,
    city: &str,
    media: Option<&MediaTrackInfo>,
) -> Vec<NotificationCardItem> {
    let mut items = Vec::with_capacity(8);
    // Real intercepted Windows notifications (populated only when opt-in bridge is active)
    for n in latest_notifications_snapshot().into_iter().take(4) {
        items.push(NotificationCardItem {
            source: n.app_name,
            title: n.title,
            subtitle: n.body,
            badge: "Win".to_string(),
            accent_tone: 1,
            is_placeholder: false,
            key: format!("win:{}", n.id),
            bridge_id: Some(n.id),
        });
    }
    if inst.notif_show_focus && is_focus_dnd_active() {
        items.push(NotificationCardItem {
            source: lang.t("cc.focus_dnd").to_string(),
            title: lang.t("widgets.notif_focus_on").to_string(),
            subtitle: lang.t("widgets.notif_focus_sub").to_string(),
            badge: "DND".to_string(),
            accent_tone: 1,
            is_placeholder: false,
            key: "focus".to_string(),
            bridge_id: None,
        });
    }
    if inst.notif_show_media {
        if let Some(media) = media.filter(|m| m.has_track()) {
            let title = if media.title.trim().is_empty() {
                media.pretty_source_app()
            } else {
                media.title.clone()
            };
            let sub = if media.artist.trim().is_empty() {
                media.pretty_source_app()
            } else {
                format!("{} · {}", media.artist, media.pretty_source_app())
            };
            items.push(NotificationCardItem {
                source: lang.t("widgets.notif_now_playing").to_string(),
                title,
                subtitle: sub,
                badge: if media.is_playing { "▶" } else { "❚❚" }.to_string(),
                accent_tone: 1,
                is_placeholder: false,
                key: format!("media:{}", media.title),
                bridge_id: None,
            });
        }
    }
    if inst.notif_show_battery && bat.present {
        if bat.is_charging {
            items.push(NotificationCardItem {
                source: lang.t("widgets.kind_battery").to_string(),
                title: format!("{}% · {}", bat.percent, lang.t("bat.charging")),
                subtitle: match bat.power_mode {
                    PowerMode::PowerSaver => lang.t("bat.mode_efficiency").to_string(),
                    PowerMode::HighPerformance => lang.t("bat.mode_performance").to_string(),
                    PowerMode::Balanced => lang.t("bat.mode_balanced").to_string(),
                },
                badge: format!("{}%", bat.percent),
                accent_tone: 3,
                is_placeholder: false,
                key: "battery".to_string(),
                bridge_id: None,
            });
        } else if bat.percent <= 25 || bat.battery_saver {
            items.push(NotificationCardItem {
                source: lang.t("widgets.kind_battery").to_string(),
                title: format!("{}% · {}", bat.percent, lang.t("cc.energy_saver")),
                subtitle: format_remaining_duration(bat.remaining_secs, lang),
                badge: format!("{}%", bat.percent),
                accent_tone: 2,
                is_placeholder: false,
                key: "battery".to_string(),
                bridge_id: None,
            });
        }
    }
    if inst.notif_show_weather {
        if let Some(w) = weather {
            let unit = if w.use_fahrenheit { "F" } else { "C" };
            let temp_fmt = glass_core::format_temperature(w.temp);
            let feels_fmt = glass_core::format_temperature(w.feels_like);
            items.push(NotificationCardItem {
                source: if city.trim().is_empty() {
                    lang.t("widgets.kind_weather").to_string()
                } else {
                    city.to_string()
                },
                title: format!("{temp_fmt}{unit} · {}", w.condition_label(lang)),
                subtitle: format!("{} {feels_fmt}{unit}", lang.t("weather.feels_like")),
                badge: temp_fmt,
                accent_tone: 0,
                is_placeholder: false,
                key: "weather".to_string(),
                bridge_id: None,
            });
        }
    }
    if items.is_empty() {
        items.push(NotificationCardItem {
            source: "Windows".to_string(),
            title: lang.t("widgets.notif_all_caught_up").to_string(),
            subtitle: lang.t("widgets.notif_win_n_hint").to_string(),
            badge: "Win+N".to_string(),
            accent_tone: 0,
            is_placeholder: true,
            key: String::new(),
            bridge_id: None,
        });
    }
    items
}

pub fn format_remaining_duration(secs: Option<u32>, lang: UiLang) -> String {
    match secs {
        Some(s) if s > 60 => {
            let h = s / 3600;
            let m = (s % 3600) / 60;
            match lang {
                UiLang::Ru => {
                    if h > 0 {
                        format!("{h} ч {m} мин")
                    } else {
                        format!("{m} мин")
                    }
                }
                UiLang::Uk => {
                    if h > 0 {
                        format!("{h} год {m} хв")
                    } else {
                        format!("{m} хв")
                    }
                }
                _ => {
                    if h > 0 {
                        format!("{h}h {m}m")
                    } else {
                        format!("{m}m")
                    }
                }
            }
        }
        _ => String::new(),
    }
}

pub fn collect_sibling_images(path_str: &str) -> (Vec<PathBuf>, usize) {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return (Vec::new(), 0);
    }
    let p = Path::new(trimmed);
    let (dir, target_file) = if p.is_dir() {
        (p, None)
    } else if let Some(parent) = p.parent() {
        (parent, Some(p))
    } else {
        return (Vec::new(), 0);
    };
    let mut files = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let ep = entry.path();
            if !ep.is_file() {
                continue;
            }
            if is_supported_image_ext(&ep) {
                files.push(ep);
                if files.len() >= 256 {
                    break;
                }
            }
        }
    }
    files.sort();
    if files.is_empty() && p.is_file() && is_supported_image_ext(p) {
        files.push(p.to_path_buf());
    }
    let idx = target_file
        .and_then(|tf| files.iter().position(|f| f == tf))
        .unwrap_or(0);
    (files, idx)
}

fn is_supported_image_ext(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "bmp" | "webp" | "gif"
    )
}

/// Decodes a local image via Win32 WIC scaled down to `max_dim` on its longest edge
/// into premultiplied 32-bit BGRA so Photos widgets stay sharp while keeping RAM <= ~1 MB.
pub fn decode_image_bounded(path: &Path, max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    const MAX_IMAGE_FILE_BYTES: u64 = 32 * 1024 * 1024;
    const MAX_IMAGE_DIM: u32 = 16_384;
    const MAX_IMAGE_PIXELS: u64 = 64_000_000;
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_IMAGE_FILE_BYTES {
        return None;
    }
    let _com = glass_win_shell::ComApartmentGuard::ensure_any().ok()?;
    let max_d = max_dim.clamp(64, 768);
    let path_h = HSTRING::from(path.as_os_str());
    // SAFETY: COM apartment is initialized on this thread via `_com`; all WIC interfaces are
    // owned RAII smart pointers and dimensions are validated before scaling/copying pixels.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = SHCreateStreamOnFileW(&path_h, STGM_READ.0).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0
            || src_h == 0
            || src_w.max(src_h) > MAX_IMAGE_DIM
            || (src_w as u64).saturating_mul(src_h as u64) > MAX_IMAGE_PIXELS
        {
            return None;
        }
        let (dst_w, dst_h) = if src_w.max(src_h) > max_d {
            let scale = max_d as f32 / src_w.max(src_h) as f32;
            (
                (src_w as f32 * scale).round().max(1.0) as u32,
                (src_h as f32 * scale).round().max(1.0) as u32,
            )
        } else {
            (src_w, src_h)
        };
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let stride = dst_w.checked_mul(4)?;
        let total_bytes = (stride as usize).checked_mul(dst_h as usize)?;
        let mut buf = vec![0u8; total_bytes];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut buf)
            .ok()?;
        Some((dst_w, dst_h, buf))
    }
}

/// Returns the unified top-right hover Settings Gear button rect for any desktop widget.
pub fn widget_settings_gear_rect(inst: &WidgetInstance, w: f32) -> D2D_RECT_F {
    if inst.size.is_compact() {
        D2D_RECT_F {
            left: w - 26.0,
            top: 6.0,
            right: w - 6.0,
            bottom: 26.0,
        }
    } else {
        D2D_RECT_F {
            left: w - 34.0,
            top: 10.0,
            right: w - 10.0,
            bottom: 34.0,
        }
    }
}

/// A click anywhere on the Batteries card opens the battery settings. The corners stay free for
/// the gear and the resize handle; a drag from here still moves the widget.
pub fn battery_settings_rect(_inst: &WidgetInstance, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: 6.0,
        top: 6.0,
        right: w - 36.0,
        bottom: h - 18.0,
    }
}

/// Places of everything on a Now Playing card, shared by drawing and hit testing. Cover art is
/// given in its left-to-right place; the renderer mirrors it. Buttons and the progress bar are
/// symmetric or direction-free (a timeline always runs left to right).
pub struct MediaCardLayout {
    pub art: D2D_RECT_F,
    pub art_radius: f32,
    pub title: D2D_RECT_F,
    pub artist: D2D_RECT_F,
    pub album: Option<D2D_RECT_F>,
    /// Title and artist sit centred under the cover.
    pub centered: bool,
    /// Line of the progress bar.
    pub track: D2D_RECT_F,
    /// Row of the elapsed and remaining times; `None` when the card is too small for them.
    pub times: Option<D2D_RECT_F>,
    pub prev: (f32, f32),
    pub play: (f32, f32),
    pub next: (f32, f32),
    /// Shuffle and repeat, on cards that have room for them.
    pub modes: Option<((f32, f32), (f32, f32))>,
    pub play_r: f32,
    pub side_r: f32,
    pub viz: Option<(D2D_RECT_F, usize)>,
}

pub fn media_card_layout(size: glass_core::WidgetSize, w: f32, h: f32) -> MediaCardLayout {
    use glass_core::WidgetSize as S;
    let r = |left: f32, top: f32, right: f32, bottom: f32| D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    };
    let row = |cy: f32, step: f32| {
        let cx = w * 0.5;
        ((cx - step, cy), (cx, cy), (cx + step, cy))
    };
    let modes = |cy: f32, step: f32| Some(((w * 0.5 - step * 2.0, cy), (w * 0.5 + step * 2.0, cy)));
    match size {
        S::Mini => {
            let (prev, play, next) = row(h - 22.0, 28.0);
            MediaCardLayout {
                art: r(12.0, 12.0, 48.0, 48.0),
                art_radius: 8.0,
                title: r(56.0, 14.0, w - 10.0, 30.0),
                artist: r(56.0, 30.0, w - 10.0, 46.0),
                album: None,
                centered: false,
                track: r(12.0, 60.0, w - 12.0, 64.0),
                times: None,
                prev,
                play,
                next,
                modes: None,
                play_r: 14.0,
                side_r: 12.0,
                viz: None,
            }
        }
        S::Small => {
            let (prev, play, next) = row(h - 28.0, 42.0);
            MediaCardLayout {
                art: r(14.0, 14.0, 70.0, 70.0),
                art_radius: 10.0,
                title: r(14.0, 78.0, w - 14.0, 98.0),
                artist: r(14.0, 97.0, w - 14.0, 114.0),
                album: None,
                centered: false,
                track: r(14.0, 122.0, w - 14.0, 126.0),
                times: None,
                prev,
                play,
                next,
                modes: None,
                play_r: 17.0,
                side_r: 14.0,
                viz: Some((r(w - 54.0, 46.0, w - 14.0, 64.0), 5)),
            }
        }
        S::MediumHorizontal => {
            let cy = h - 27.0;
            let (prev, play, next) = row(cy, 50.0);
            MediaCardLayout {
                art: r(16.0, 16.0, 88.0, 88.0),
                art_radius: 12.0,
                title: r(102.0, 31.0, w - 64.0, 53.0),
                artist: r(102.0, 53.0, w - 64.0, 73.0),
                album: None,
                centered: false,
                track: r(16.0, 101.0, w - 16.0, 105.0),
                times: Some(r(16.0, 109.0, w - 16.0, 124.0)),
                prev,
                play,
                next,
                modes: modes(cy, 48.0),
                play_r: 18.0,
                side_r: 15.0,
                viz: Some((r(w - 52.0, 44.0, w - 16.0, 62.0), 5)),
            }
        }
        S::MediumVertical => {
            let cy = 282.0;
            let (prev, play, next) = row(cy, 33.0);
            MediaCardLayout {
                art: r(16.0, 16.0, w - 16.0, w - 16.0),
                art_radius: 12.0,
                title: r(16.0, 172.0, w - 16.0, 194.0),
                artist: r(16.0, 193.0, w - 16.0, 212.0),
                album: None,
                centered: false,
                track: r(16.0, 228.0, w - 16.0, 232.0),
                times: Some(r(16.0, 237.0, w - 16.0, 252.0)),
                prev,
                play,
                next,
                modes: modes(cy, 32.0),
                play_r: 18.0,
                side_r: 14.0,
                viz: Some((r(20.0, h - 48.0, w - 20.0, h - 18.0), 16)),
            }
        }
        S::Large => {
            let cy = 304.0;
            let (prev, play, next) = row(cy, 54.0);
            let art = 160.0;
            MediaCardLayout {
                art: r((w - art) * 0.5, 18.0, (w + art) * 0.5, 18.0 + art),
                art_radius: 16.0,
                title: r(16.0, 188.0, w - 16.0, 210.0),
                artist: r(16.0, 209.0, w - 16.0, 228.0),
                album: None,
                centered: true,
                track: r(24.0, 244.0, w - 24.0, 248.0),
                times: Some(r(24.0, 253.0, w - 24.0, 268.0)),
                prev,
                play,
                next,
                modes: modes(cy, 54.0),
                play_r: 22.0,
                side_r: 17.0,
                viz: Some((r(40.0, h - 34.0, w - 40.0, h - 12.0), 24)),
            }
        }
        S::ExtraLarge => {
            let cy = h - 46.0;
            let (prev, play, next) = row(cy, 62.0);
            MediaCardLayout {
                art: r(24.0, 24.0, 224.0, 224.0),
                art_radius: 18.0,
                title: r(248.0, 56.0, w - 40.0, 86.0),
                artist: r(248.0, 88.0, w - 24.0, 110.0),
                album: Some(r(248.0, 112.0, w - 24.0, 132.0)),
                centered: false,
                track: r(24.0, 256.0, w - 24.0, 260.0),
                times: Some(r(24.0, 266.0, w - 24.0, 282.0)),
                prev,
                play,
                next,
                modes: modes(cy, 62.0),
                play_r: 24.0,
                side_r: 18.0,
                viz: Some((r(248.0, 168.0, w - 28.0, 212.0), 24)),
            }
        }
    }
}

/// Computes interactive action hitboxes for a widget at `(w, h)` DIP.
/// Shared by both the Direct2D renderer and mouse hit-testing so controls are pixel-aligned.
/// The second page of Music: a one-row header and the words under it.
pub struct LyricsPage {
    pub art: D2D_RECT_F,
    pub title: D2D_RECT_F,
    pub artist: D2D_RECT_F,
    pub panel: D2D_RECT_F,
}

pub fn media_lyrics_page(w: f32, h: f32) -> LyricsPage {
    let r = |left: f32, top: f32, right: f32, bottom: f32| D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    };
    let (pad, art) = (16.0, 34.0);
    let text = pad + art + 8.0;
    LyricsPage {
        art: r(pad, pad, pad + art, pad + art),
        title: r(text, pad, w - pad, pad + 17.0),
        artist: r(text, pad + 17.0, w - pad, pad + art),
        panel: r(pad, pad + art + 6.0, w - pad, h - 12.0),
    }
}

/// The strips on the right edge that turn a page, over and under the dots.
pub fn page_side_zones(w: f32, h: f32) -> [(WidgetHitAction, D2D_RECT_F); 2] {
    let strip = |top: f32, bottom: f32| D2D_RECT_F {
        left: w - 15.0,
        top,
        right: w - 2.0,
        bottom,
    };
    [
        (
            WidgetHitAction::StackPrev,
            strip((h * 0.5 - 28.0).max(34.0), h * 0.5),
        ),
        (
            WidgetHitAction::StackNext,
            strip(h * 0.5, (h * 0.5 + 28.0).min(h - 20.0)),
        ),
    ]
}

/// Ready durations of the timer, in seconds.
pub const TIMER_PRESETS: [u16; 4] = [60, 300, 600, 1500];

/// Places of everything on a clock card, shared by drawing and hit testing.
pub struct ClockLayout {
    /// Centre and radius of the dial or the timer ring.
    pub face: (f32, f32),
    pub radius: f32,
    /// The clock · timer · stopwatch control.
    pub switcher: D2D_RECT_F,
    /// Left and right round buttons; a mini card is pressed as a whole instead.
    pub buttons: Option<((f32, f32), (f32, f32))>,
    pub button_r: f32,
    /// Where the clock names the day.
    pub side: Option<D2D_RECT_F>,
    /// Ready durations of the timer.
    pub presets: Vec<D2D_RECT_F>,
    /// List of stopwatch laps.
    pub laps: Option<D2D_RECT_F>,
}

pub fn clock_layout(
    size: glass_core::WidgetSize,
    mode: ClockWidgetMode,
    w: f32,
    h: f32,
) -> ClockLayout {
    use glass_core::WidgetSize as S;
    let r = |left: f32, top: f32, right: f32, bottom: f32| D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    };
    let clock = mode == ClockWidgetMode::Clock;
    let chips = |left: f32, right: f32, top: f32| -> Vec<D2D_RECT_F> {
        if mode != ClockWidgetMode::Timer {
            return Vec::new();
        }
        let step = (right - left + 6.0) / 4.0;
        (0..4)
            .map(|i| {
                let x = left + i as f32 * step;
                r(x, top, x + step - 6.0, top + 24.0)
            })
            .collect()
    };
    let laps = |area: D2D_RECT_F| (mode == ClockWidgetMode::Stopwatch).then_some(area);
    let mut l = ClockLayout {
        face: (w * 0.5, h * 0.5),
        radius: w.min(h) * 0.5 - 12.0,
        switcher: r(w * 0.5 - 39.0, h - 34.0, w * 0.5 + 39.0, h - 10.0),
        buttons: None,
        button_r: 17.0,
        side: None,
        presets: Vec::new(),
        laps: None,
    };
    match size {
        S::Mini => {
            l.switcher = r(w * 0.5 - 33.0, h - 28.0, w * 0.5 + 33.0, h - 6.0);
            if !clock {
                l.face.1 = h * 0.5 - 12.0;
                l.radius = 38.0;
            }
        }
        S::Small => {
            if !clock {
                l.face.1 = 66.0;
                l.radius = 54.0;
                l.buttons = Some(((29.0, h - 27.0), (w - 29.0, h - 27.0)));
                l.switcher = r(w * 0.5 - 39.0, h - 39.0, w * 0.5 + 39.0, h - 15.0);
            }
        }
        S::MediumHorizontal => {
            l.face = (h * 0.5, h * 0.5);
            l.radius = h * 0.5 - 14.0;
            let (left, right) = (h + 4.0, w - 16.0);
            let mid = (left + right) * 0.5;
            l.switcher = r(mid - 54.0, h - 40.0, mid + 54.0, h - 14.0);
            if clock {
                l.side = Some(r(left, 16.0, right, h - 36.0));
            } else {
                l.buttons = Some(((left + 18.0, h - 27.0), (right - 18.0, h - 27.0)));
                l.presets = chips(left, right, 66.0);
                l.laps = laps(r(left, 42.0, right, h - 50.0));
                if mode == ClockWidgetMode::Stopwatch {
                    // The dial's place holds the running time.
                    l.radius = h * 0.5 - 22.0;
                }
            }
        }
        S::MediumVertical | S::Large | S::ExtraLarge => {
            let tall = size == S::MediumVertical;
            let radius = if tall { w * 0.5 - 14.0 } else { 108.0 };
            l.switcher = r(w * 0.5 - 54.0, h - 40.0, w * 0.5 + 54.0, h - 14.0);
            l.face = (w * 0.5, radius + 18.0);
            l.radius = radius;
            if clock {
                let top = l.face.1 + radius + 8.0;
                if tall {
                    l.side = Some(r(12.0, top, w - 12.0, h - 44.0));
                } else {
                    l.face = (w * 0.5, h * 0.5 - 12.0);
                    l.radius = w.min(h) * 0.5 - 36.0;
                }
            } else {
                let y = h - 27.0;
                let edge = if tall { 25.0 } else { 36.0 };
                l.buttons = Some(((edge, y), (w - edge, y)));
                if tall {
                    l.switcher = r(w * 0.5 - 39.0, h - 39.0, w * 0.5 + 39.0, h - 15.0);
                }
                let below = l.face.1 + radius;
                if tall {
                    if mode == ClockWidgetMode::Timer {
                        let top = below + 26.0;
                        let mut two = chips(12.0, w - 12.0, top);
                        for (i, c) in two.iter_mut().enumerate() {
                            let x = 14.0 + (i % 2) as f32 * ((w - 28.0 + 8.0) * 0.5);
                            let y = top + (i / 2) as f32 * 32.0;
                            *c = r(x, y, x + (w - 36.0) * 0.5, y + 24.0);
                        }
                        l.presets = two;
                    }
                } else {
                    l.presets = chips(36.0, w - 36.0, below + 16.0);
                }
                if mode == ClockWidgetMode::Stopwatch {
                    let height = if tall { 90.0 } else { 88.0 };
                    l.face.1 = if tall { 84.0 } else { 100.0 };
                    let top = if tall { 130.0 } else { 172.0 };
                    let span = if tall { h - 56.0 - top } else { height + 24.0 };
                    let margin = if tall { 16.0 } else { 48.0 };
                    l.laps = laps(r(margin, top, w - margin, top + span));
                }
            }
        }
    }
    l
}

const NOTIF_TOP: f32 = 46.0;
const NOTIF_ROW: f32 = 60.0;
/// Room under the list for the link to the notification centre.
const NOTIF_BOTTOM: f32 = 40.0;

/// Places of the notification rows, top to bottom.
pub fn notification_rows(w: f32, h: f32) -> Vec<D2D_RECT_F> {
    let fit = ((h - NOTIF_TOP - NOTIF_BOTTOM) / NOTIF_ROW)
        .floor()
        .max(0.0) as usize;
    (0..fit)
        .map(|i| {
            let top = NOTIF_TOP + i as f32 * NOTIF_ROW;
            D2D_RECT_F {
                left: 14.0,
                top,
                right: w - 14.0,
                bottom: top + NOTIF_ROW,
            }
        })
        .collect()
}

/// "Clear all", beside the place of the gear.
pub fn notification_clear_rect(w: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: w - 64.0,
        top: 12.0,
        right: w - 40.0,
        bottom: 36.0,
    }
}

pub fn notification_dismiss_rect(row: D2D_RECT_F) -> D2D_RECT_F {
    D2D_RECT_F {
        left: row.right - 18.0,
        top: row.top + 5.0,
        right: row.right,
        bottom: row.top + 25.0,
    }
}

pub fn widget_action_rects(
    inst: &WidgetInstance,
    w: f32,
    h: f32,
) -> Vec<(WidgetHitAction, D2D_RECT_F)> {
    widget_action_rects_ex(inst, w, h, true)
}

/// Shared `(prev_rect, today_rect, next_rect)` for Calendar month navigation header,
/// matching the exact month-grid column on all sizes including `MediumHorizontal`.
pub fn calendar_nav_rects(
    inst: &WidgetInstance,
    w: f32,
    hovered: bool,
) -> (D2D_RECT_F, D2D_RECT_F, D2D_RECT_F) {
    let pad = 14.0_f32;
    let x0 = if inst.size == glass_core::WidgetSize::MediumHorizontal {
        pad + 132.0 + 6.0
    } else {
        pad
    };
    let x1 = if hovered { w - 38.0 } else { w - pad };
    let top = pad - 4.0;
    let bot = pad + 16.0;
    let btn_w = 18.0_f32;
    let prev = D2D_RECT_F {
        left: x0,
        top,
        right: (x0 + btn_w).min(x1),
        bottom: bot,
    };
    let next = D2D_RECT_F {
        left: (x1 - btn_w).max(prev.right + 2.0),
        top,
        right: x1,
        bottom: bot,
    };
    let today = D2D_RECT_F {
        left: prev.right + 2.0,
        top,
        right: (next.left - 2.0).max(prev.right + 6.0),
        bottom: bot,
    };
    (prev, today, next)
}

/// Shared centered "Pick Window" pill rect shown on unconfigured, closed, or minimized PinnedWindow cards.
pub fn pin_center_pick_rect(w: f32, h: f32) -> D2D_RECT_F {
    let bw = 104.0_f32.min((w - 28.0).max(76.0));
    let bh = 30.0_f32;
    if w >= 260.0 {
        D2D_RECT_F {
            left: (w - bw - 14.0).max(14.0),
            top: (h - bh) * 0.5,
            right: (w - 14.0).max(14.0 + bw),
            bottom: (h + bh) * 0.5,
        }
    } else {
        let bx = (w - bw) * 0.5;
        let by = (h * 0.5 + 14.0).min(h - bh - 10.0).max(36.0);
        D2D_RECT_F {
            left: bx,
            top: by,
            right: bx + bw,
            bottom: (by + bh).min(h - 8.0),
        }
    }
}

/// "−" badge in the top-left corner while the desktop is being edited.
pub fn edit_remove_rect() -> D2D_RECT_F {
    D2D_RECT_F {
        left: 3.0,
        top: 3.0,
        right: 27.0,
        bottom: 27.0,
    }
}

/// Corner handle that resizes the widget while the desktop is being edited.
pub fn edit_resize_rect(w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: w - 30.0,
        top: h - 30.0,
        right: w,
        bottom: h,
    }
}

/// Hover-aware action hitboxes: hover-only controls (universal Settings Gear, Clock mode pill strip,
/// Weather refresh, Photo chevrons) are active when `hovered == true` so widgets stay clean at rest.
pub fn widget_action_rects_ex(
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    hovered: bool,
) -> Vec<(WidgetHitAction, D2D_RECT_F)> {
    let mut out = Vec::new();

    // Universal subtle Settings Gear in the top-right corner on hover for EVERY widget kind
    if hovered {
        out.push((
            WidgetHitAction::OpenSettings,
            widget_settings_gear_rect(inst, w),
        ));
    }

    if inst.kind == WidgetKind::Stack {
        // Register child interactive actions FIRST so Smart Stack dots never steal clicks
        // from Calculator keys, Calendar navigation, or Notes checklists on the right edge.
        push_kind_actions(inst.active_stack_kind(), inst, w, h, hovered, &mut out);
        if hovered && inst.stack_items.len() > 1 {
            out.extend(page_side_zones(w, h));
        }
    } else {
        push_kind_actions(inst.kind, inst, w, h, hovered, &mut out);
    }

    // Bottom-right subtle resize grip cycles widget sizes smoothly on hover (tucked cleanly clear of keys)
    if hovered && !inst.size.is_compact() {
        out.push((
            WidgetHitAction::ResizeNext,
            D2D_RECT_F {
                left: w - 16.0,
                top: h - 16.0,
                right: w - 2.0,
                bottom: h - 2.0,
            },
        ));
    }
    out
}

fn push_kind_actions(
    kind: WidgetKind,
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    hovered: bool,
    out: &mut Vec<(WidgetHitAction, D2D_RECT_F)>,
) {
    let pad = if inst.size.is_compact() { 10.0 } else { 14.0 };
    match kind {
        WidgetKind::Clock => {
            let l = clock_layout(inst.size, inst.clock_mode, w, h);
            let circle = |(cx, cy): (f32, f32), rad: f32| D2D_RECT_F {
                left: cx - rad,
                top: cy - rad,
                right: cx + rad,
                bottom: cy + rad,
            };
            // Over the dial the switcher exists only under the pointer.
            if inst.clock_mode != ClockWidgetMode::Clock || hovered {
                let part = (l.switcher.right - l.switcher.left) / 3.0;
                for (i, mode) in [
                    ClockWidgetMode::Clock,
                    ClockWidgetMode::Timer,
                    ClockWidgetMode::Stopwatch,
                ]
                .into_iter()
                .enumerate()
                {
                    out.push((
                        WidgetHitAction::ClockMode(mode),
                        D2D_RECT_F {
                            left: l.switcher.left + i as f32 * part,
                            right: l.switcher.left + (i + 1) as f32 * part,
                            ..l.switcher
                        },
                    ));
                }
            }
            let (back, go, face) = match inst.clock_mode {
                ClockWidgetMode::Clock => return,
                ClockWidgetMode::Timer => (
                    WidgetHitAction::TimerReset,
                    WidgetHitAction::TimerToggle,
                    WidgetHitAction::TimerEditCustom,
                ),
                ClockWidgetMode::Stopwatch => (
                    WidgetHitAction::StopwatchLap,
                    WidgetHitAction::StopwatchToggle,
                    WidgetHitAction::StopwatchToggle,
                ),
            };
            for (chip, secs) in l.presets.iter().zip(TIMER_PRESETS) {
                out.push((WidgetHitAction::TimerPreset(secs), *chip));
            }
            if let Some((left, right)) = l.buttons {
                out.push((back, circle(left, l.button_r)));
                out.push((go, circle(right, l.button_r)));
                out.push((face, circle(l.face, l.radius * 0.8)));
            } else {
                // A mini card starts and pauses on a press of the face.
                out.push((go, circle(l.face, l.radius)));
            }
        }
        WidgetKind::Notes => {
            if !inst.size.is_compact() {
                out.push((
                    WidgetHitAction::NotesEdit,
                    D2D_RECT_F {
                        left: w - 66.0,
                        top: 10.0,
                        right: w - 42.0,
                        bottom: 34.0,
                    },
                ));
                if !inst.note_others.is_empty() {
                    out.push((
                        WidgetHitAction::NoteNext,
                        D2D_RECT_F {
                            left: w - 110.0,
                            top: 10.0,
                            right: w - 70.0,
                            bottom: 34.0,
                        },
                    ));
                }
                // Interactive checklist line hitboxes directly on the desktop card
                let hdr_h = 36.0;
                let row_h = 22.0;
                let mut y = hdr_h + 8.0;
                for (line_idx, line) in inst.note_text.lines().enumerate() {
                    if y + row_h > h - 10.0 {
                        break;
                    }
                    if parse_note_checklist_line(line).is_some() {
                        out.push((
                            WidgetHitAction::NoteToggleCheck(line_idx),
                            D2D_RECT_F {
                                left: pad,
                                top: y,
                                right: w - pad,
                                bottom: y + row_h,
                            },
                        ));
                    }
                    y += row_h;
                }
            }
        }
        WidgetKind::Photos => {
            if inst.photo_path.trim().is_empty() {
                // Compact centered pick button so the rest of the empty Photo widget is freely draggable!
                let bw = (w - 28.0).clamp(74.0, 146.0);
                let bx = (w - bw) * 0.5;
                let by = (h * 0.5 + 4.0).min(h - 36.0);
                out.push((
                    WidgetHitAction::PhotoPick,
                    D2D_RECT_F {
                        left: bx,
                        top: by,
                        right: bx + bw,
                        bottom: (by + 28.0).min(h - 8.0),
                    },
                ));
            } else if hovered {
                let cy = h * 0.5;
                out.push((
                    WidgetHitAction::PhotoPrev,
                    D2D_RECT_F {
                        left: 8.0,
                        top: cy - 16.0,
                        right: 36.0,
                        bottom: cy + 16.0,
                    },
                ));
                out.push((
                    WidgetHitAction::PhotoNext,
                    D2D_RECT_F {
                        left: w - 36.0,
                        top: cy - 16.0,
                        right: w - 8.0,
                        bottom: cy + 16.0,
                    },
                ));
                out.push((
                    WidgetHitAction::PhotoPick,
                    D2D_RECT_F {
                        left: 10.0,
                        top: 10.0,
                        right: 34.0,
                        bottom: 34.0,
                    },
                ));
            }
        }
        WidgetKind::Weather => {
            if !inst.size.is_compact() && hovered {
                out.push((
                    WidgetHitAction::WeatherRefresh,
                    D2D_RECT_F {
                        left: w - 62.0,
                        top: 10.0,
                        right: w - 38.0,
                        bottom: 34.0,
                    },
                ));
            }
        }
        WidgetKind::Battery => {
            out.push((
                WidgetHitAction::BatteryOpenSettings,
                battery_settings_rect(inst, w, h),
            ));
        }
        WidgetKind::Notifications => {
            if !inst.size.is_compact() {
                out.push((
                    WidgetHitAction::NotificationsClear,
                    notification_clear_rect(w),
                ));
                for (i, row) in notification_rows(w, h).into_iter().enumerate() {
                    let slot = i as u8;
                    out.push((
                        WidgetHitAction::NotificationDismiss(slot),
                        notification_dismiss_rect(row),
                    ));
                    out.push((WidgetHitAction::NotificationToggle(slot), row));
                }
            }
            out.push((
                WidgetHitAction::NotificationsOpenCenter,
                D2D_RECT_F {
                    left: pad,
                    top: h - pad - 26.0,
                    right: w - pad,
                    bottom: h - pad,
                },
            ));
        }
        WidgetKind::Calendar => {
            if !inst.size.is_compact() && hovered {
                let (prev, today, next) = calendar_nav_rects(inst, w, true);
                out.push((WidgetHitAction::CalendarPrevMonth, prev));
                out.push((WidgetHitAction::CalendarNextMonth, next));
                out.push((WidgetHitAction::CalendarToday, today));
            }
            if !inst.size.is_compact() {
                let (area, large) = calendar_grid_area(inst.size, w, h);
                for idx in 0..CALENDAR_ROWS * 7 {
                    out.push((
                        WidgetHitAction::CalendarCell(idx as u8),
                        calendar_cell(area, large, idx),
                    ));
                }
            }
        }
        WidgetKind::Media => {
            let ml = media_card_layout(inst.size, w, h);
            // The lyrics page has only words on it.
            if inst.media_lyrics {
                return;
            }
            let circle = |(cx, cy): (f32, f32), rad: f32| D2D_RECT_F {
                left: cx - rad,
                top: cy - rad,
                right: cx + rad,
                bottom: cy + rad,
            };
            out.push((WidgetHitAction::MediaPrev, circle(ml.prev, ml.side_r)));
            out.push((WidgetHitAction::MediaPlayPause, circle(ml.play, ml.play_r)));
            out.push((WidgetHitAction::MediaNext, circle(ml.next, ml.side_r)));
            if let Some((shuffle, repeat)) = ml.modes {
                out.push((WidgetHitAction::MediaShuffle, circle(shuffle, ml.side_r)));
                out.push((WidgetHitAction::MediaRepeat, circle(repeat, ml.side_r)));
            }
            // A thin bar with a generous grab area.
            out.push((
                WidgetHitAction::MediaSeek,
                D2D_RECT_F {
                    left: ml.track.left - 6.0,
                    top: ml.track.top - 7.0,
                    right: ml.track.right + 6.0,
                    bottom: ml.track.bottom + 7.0,
                },
            ));
            out.push((
                WidgetHitAction::MediaOpenApp,
                D2D_RECT_F {
                    left: ml.art.left,
                    top: ml.art.top,
                    right: w - ml.art.left,
                    bottom: ml.artist.bottom.max(ml.art.bottom).min(ml.track.top - 8.0),
                },
            ));
        }
        WidgetKind::Stack => {}
        WidgetKind::Calculator => {
            if inst.size.is_compact() {
                // Compact Mini 1×1: 24 DIP display + playable 4×4 keypad
                let cpad = 6.0_f32;
                let disp_h = 24.0_f32;
                out.push((
                    WidgetHitAction::CalcCopyResult,
                    D2D_RECT_F {
                        left: cpad,
                        top: cpad,
                        right: w - cpad - if hovered { 22.0 } else { 0.0 },
                        bottom: cpad + disp_h,
                    },
                ));
                let grid_top = cpad + disp_h + 4.0;
                let grid_h = (h - grid_top - cpad).max(32.0);
                let grid_w = (w - cpad * 2.0).max(32.0);
                let gap = 3.0_f32;
                let cell_w = (grid_w - gap * 3.0) / 4.0;
                let cell_h = (grid_h - gap * 3.0) / 4.0;
                for (slot, &key_idx) in CALC_MINI_INDICES.iter().enumerate() {
                    let r = (slot / 4) as f32;
                    let c = (slot % 4) as f32;
                    let x0 = cpad + c * (cell_w + gap);
                    let y0 = grid_top + r * (cell_h + gap);
                    out.push((
                        WidgetHitAction::CalcKey(key_idx),
                        D2D_RECT_F {
                            left: x0,
                            top: y0,
                            right: x0 + cell_w,
                            bottom: y0 + cell_h,
                        },
                    ));
                }
            } else {
                let disp_h = if h >= 260.0 { 70.0 } else { 40.0 };
                out.push((
                    WidgetHitAction::CalcCopyResult,
                    D2D_RECT_F {
                        left: pad,
                        top: pad,
                        right: w - pad - if hovered { 26.0 } else { 0.0 },
                        bottom: pad + disp_h,
                    },
                ));
                let grid_top = pad + disp_h + 6.0;
                // Keep bottom clear of the 14×14 bottom-right ResizeNext grip so `=` never collides!
                let bottom_pad = pad + 4.0;
                let grid_h = (h - grid_top - bottom_pad).max(40.0);
                let grid_w = (w - pad * 2.0).max(40.0);
                let gap = 6.0;
                let cell_w = (grid_w - gap * 3.0) / 4.0;
                let cell_h = (grid_h - gap * 4.0) / 5.0;
                if cell_w >= 14.0 && cell_h >= 12.0 {
                    // Rows 0..4: 4 keys each (indices 0..16)
                    for idx in 0..16usize {
                        let r = (idx / 4) as f32;
                        let c = (idx % 4) as f32;
                        let x0 = pad + c * (cell_w + gap);
                        let y0 = grid_top + r * (cell_h + gap);
                        out.push((
                            WidgetHitAction::CalcKey(idx as u8),
                            D2D_RECT_F {
                                left: x0,
                                top: y0,
                                right: x0 + cell_w,
                                bottom: y0 + cell_h,
                            },
                        ));
                    }
                    // Row 4: double-wide `0` (index 16), `.` (index 17), `=` (index 18)
                    let r4_y = grid_top + 4.0 * (cell_h + gap);
                    out.push((
                        WidgetHitAction::CalcKey(16),
                        D2D_RECT_F {
                            left: pad,
                            top: r4_y,
                            right: pad + cell_w * 2.0 + gap,
                            bottom: r4_y + cell_h,
                        },
                    ));
                    out.push((
                        WidgetHitAction::CalcKey(17),
                        D2D_RECT_F {
                            left: pad + 2.0 * (cell_w + gap),
                            top: r4_y,
                            right: pad + 2.0 * (cell_w + gap) + cell_w,
                            bottom: r4_y + cell_h,
                        },
                    ));
                    out.push((
                        WidgetHitAction::CalcKey(18),
                        D2D_RECT_F {
                            left: pad + 3.0 * (cell_w + gap),
                            top: r4_y,
                            right: pad + 3.0 * (cell_w + gap) + cell_w,
                            bottom: r4_y + cell_h,
                        },
                    ));
                }
            }
        }
        WidgetKind::PinnedWindow => {
            if !inst.pinned_exe_path.trim().is_empty() {
                if hovered {
                    // Hover-only Interact / Unpin / Refresh capsule actions clear of top-right Settings Gear
                    let right_edge = (w - 40.0).max(pad + 60.0);
                    let pill_h = 22.0;
                    let pill_y = 8.0;
                    let refresh_w = 54.0;
                    let unpin_w = 48.0;
                    let interact_w = 56.0;
                    let gap = 5.0;
                    let rx0 = (right_edge - refresh_w).max(pad);
                    let ux0 = (rx0 - gap - unpin_w).max(pad);
                    let ix0 = (ux0 - gap - interact_w).max(pad);
                    if ix0 >= pad && ux0 > ix0 + 20.0 {
                        out.push((
                            WidgetHitAction::PinFocusWindow,
                            D2D_RECT_F {
                                left: ix0,
                                top: pill_y,
                                right: ix0 + interact_w,
                                bottom: pill_y + pill_h,
                            },
                        ));
                    }
                    if ux0 >= pad && rx0 > ux0 + 20.0 {
                        out.push((
                            WidgetHitAction::PinUnpin,
                            D2D_RECT_F {
                                left: ux0,
                                top: pill_y,
                                right: ux0 + unpin_w,
                                bottom: pill_y + pill_h,
                            },
                        ));
                    }
                    out.push((
                        WidgetHitAction::PinRefresh,
                        D2D_RECT_F {
                            left: rx0,
                            top: pill_y,
                            right: right_edge,
                            bottom: pill_y + pill_h,
                        },
                    ));
                }
                out.push((
                    WidgetHitAction::PinFocusWindow,
                    D2D_RECT_F {
                        left: 12.0,
                        top: 36.0,
                        right: (w - 12.0).max(24.0),
                        bottom: (h - 12.0).max(48.0),
                    },
                ));
            } else {
                out.push((WidgetHitAction::PinPickWindow, pin_center_pick_rect(w, h)));
            }
        }
    }
}

pub fn rect_contains(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

pub fn hit_test_widget(
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    x: f32,
    y: f32,
) -> Option<WidgetHitAction> {
    hit_test_widget_ex(inst, w, h, x, y, true)
}

pub fn hit_test_widget_ex(
    inst: &WidgetInstance,
    w: f32,
    h: f32,
    x: f32,
    y: f32,
    hovered: bool,
) -> Option<WidgetHitAction> {
    for (act, r) in widget_action_rects_ex(inst, w, h, hovered) {
        if rect_contains(r, x, y) {
            return Some(act);
        }
    }
    None
}

pub fn query_battery_snapshot() -> BatteryDetails {
    get_battery_details()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lyrics_page_has_no_player_controls_and_fits_every_size() {
        use glass_core::WidgetSize as S;
        for size in [
            S::Small,
            S::MediumHorizontal,
            S::MediumVertical,
            S::Large,
            S::ExtraLarge,
        ] {
            let (w, h) = size.dimensions_dip();
            let page = media_lyrics_page(w, h);
            assert!(
                page.art.bottom <= page.panel.top && page.panel.bottom <= h,
                "{size:?}"
            );
            let rows = (page.panel.bottom - page.panel.top) / glass_gfx::LYRIC_ROW_H;
            assert!(rows >= 3.0, "{size:?}");
            let mut inst = WidgetInstance::new(1, WidgetKind::Media, size, 0.0, 0.0);
            inst.media_lyrics = true;
            let actions = widget_action_rects_ex(&inst, w, h, true);
            assert!(!actions
                .iter()
                .any(|a| a.0 == WidgetHitAction::MediaPlayPause));
        }
    }

    #[test]
    fn day_numbers_and_checklist_progress() {
        assert_eq!(day_number(1970, 1, 1), 0);
        assert_eq!(day_number(2027, 1, 1) - day_number(2026, 12, 23), 9);
        assert_eq!(day_number(2024, 3, 1) - day_number(2024, 2, 28), 2);
        assert_eq!(checklist_progress("title\n[x] a\n[ ] b"), (1, 2));
    }
    use glass_core::WidgetSize;
    use std::time::Duration;

    #[test]
    fn clock_timer_and_stopwatch_state_machine() {
        let mut st = ClockRuntimeState::new(60);
        assert_eq!(st.format_timer(), "01:00");
        assert!(!st.is_actively_ticking(ClockWidgetMode::Timer));

        st.toggle_timer();
        assert!(st.is_actively_ticking(ClockWidgetMode::Timer));
        // Timer MUST keep ticking in the background even when switched to Clock or Stopwatch!
        assert!(st.is_actively_ticking(ClockWidgetMode::Clock));
        assert!(st.is_actively_ticking(ClockWidgetMode::Stopwatch));
        let t0 = st.last_tick;
        let (changed, finished) = st.tick(t0 + Duration::from_secs(10));
        assert!(changed && !finished);
        assert_eq!(st.format_timer(), "00:50");

        let (changed2, finished2) = st.tick(t0 + Duration::from_secs(65));
        assert!(changed2 && finished2);
        assert!(st.timer_finished);
        assert!(!st.timer_running);

        st.set_timer_custom(5, true);
        assert!(st.timer_running);
        assert_eq!(st.format_timer(), "00:05");
        st.set_timer_preset(300);
        assert_eq!(st.format_timer(), "05:00");
        assert!(!st.timer_running);

        st.toggle_stopwatch();
        let sw0 = st.last_tick;
        let (sw_changed, _) = st.tick(sw0 + Duration::from_millis(1250));
        assert!(sw_changed);
        assert_eq!(st.format_stopwatch(), "00:01.2");
        st.lap_stopwatch();
        assert_eq!(st.sw_laps_ms.len(), 1);
        st.reset_stopwatch();
        assert_eq!(st.sw_elapsed_ms, 0);
        assert!(st.sw_laps_ms.is_empty());
    }

    #[test]
    fn calendar_grid_handles_leap_year_and_weekdays() {
        let feb_2024 = CalendarGrid::new(2024, 2, 29);
        assert_eq!(feb_2024.days_in_month, 29);
        assert_eq!(feb_2024.today, Some(29));
        // 2024-02-01 was Thursday (index 3 in Mon=0)
        assert_eq!(feb_2024.cells[3], Some(1));
        assert_eq!(feb_2024.cells[3 + 28], Some(29));

        // Browsing another month (`None`) must NEVER highlight Day 1 as Today!
        let other_month = CalendarGrid::new_with_start(2025, 3, None, false);
        assert_eq!(other_month.today, None);

        let feb_2025 = CalendarGrid::new(2025, 2, 15);
        assert_eq!(feb_2025.days_in_month, 28);
    }

    #[test]
    fn all_widgets_and_sizes_produce_valid_hitboxes() {
        for &kind in WidgetKind::ALL {
            for &size in WidgetSize::ALL {
                let (w, h) = size.dimensions_dip();
                let mut inst = WidgetInstance::new(1, kind, size, 24.0, 52.0);
                inst.clock_mode = ClockWidgetMode::Timer;
                for hovered in [false, true] {
                    let rects = widget_action_rects_ex(&inst, w, h, hovered);
                    if hovered {
                        assert!(
                            rects
                                .iter()
                                .any(|(a, _)| *a == WidgetHitAction::OpenSettings),
                            "missing hover settings gear for {kind:?} {size:?}"
                        );
                    } else {
                        assert!(
                            !rects
                                .iter()
                                .any(|(a, _)| *a == WidgetHitAction::OpenSettings),
                            "settings gear must be hover-only for {kind:?} {size:?}"
                        );
                    }
                    for (_, r) in rects {
                        assert!(r.left >= 0.0 && r.top >= 0.0);
                        assert!(r.right <= w + 4.0 && r.bottom <= h + 4.0);
                        assert!(r.right > r.left && r.bottom > r.top);
                    }
                }
            }
        }
    }

    #[test]
    fn clock_modes_are_hover_only_and_empty_photo_is_draggable() {
        let clock = WidgetInstance::new(1, WidgetKind::Clock, WidgetSize::Small, 0.0, 0.0);
        let (cw, ch) = clock.size.dimensions_dip();
        let rest_rects = widget_action_rects_ex(&clock, cw, ch, false);
        assert!(
            !rest_rects
                .iter()
                .any(|(a, _)| matches!(a, WidgetHitAction::ClockMode(_))),
            "clock mode pills must stay hidden when not hovered"
        );
        let hover_rects = widget_action_rects_ex(&clock, cw, ch, true);
        assert_eq!(
            hover_rects
                .iter()
                .filter(|(a, _)| matches!(a, WidgetHitAction::ClockMode(_)))
                .count(),
            3
        );

        let photo = WidgetInstance::new(2, WidgetKind::Photos, WidgetSize::Small, 0.0, 0.0);
        let (pw, ph) = photo.size.dimensions_dip();
        // Outer corner of an empty Photo widget must NOT be blocked by PhotoPick so dragging works!
        assert_eq!(hit_test_widget_ex(&photo, pw, ph, 12.0, 12.0, false), None);
        // Center pill button below the '+' icon hits PhotoPick
        assert_eq!(
            hit_test_widget_ex(&photo, pw, ph, pw * 0.5, ph * 0.5 + 16.0, false),
            Some(WidgetHitAction::PhotoPick)
        );

        // Sunday-first calendar grid: 2024-02-01 was Thursday (index 4 in Sun=0)
        let feb_sun = CalendarGrid::new_with_start(2024, 2, Some(15), true);
        assert_eq!(feb_sun.cells[4], Some(1));
        assert!(is_weekend_col(0, true) && is_weekend_col(6, true));
        assert!(!is_weekend_col(1, true));

        // Calculator state rejects duplicate decimal points, leading zeros, and negates only trailing operand
        let mut calc = CalcRuntimeState::default();
        for k in ["0", "0", "5", ".", "2", ".", "5"] {
            calc.press_key(k);
        }
        assert_eq!(calc.display, "5.25");
        for k in ["+", "2", "0", "%"] {
            calc.press_key(k);
        }
        assert_eq!(calc.display, "5.25+0.2");
        calc.press_key("±");
        assert_eq!(calc.display, "5.25−0.2");
        calc.press_key("=");
        assert_eq!(calc.display, "5.05");
    }

    #[test]
    fn calculator_5x4_parity_and_31_day_calendar_spillover() {
        assert_eq!(CALC_KEYS.len(), 19);
        assert_eq!(&CALC_KEYS[0..4], &["C", "⌫", "%", "÷"]);
        assert_eq!(&CALC_KEYS[16..19], &["0", ".", "="]);
        let inst = WidgetInstance::new(
            1,
            WidgetKind::Calculator,
            WidgetSize::MediumVertical,
            0.0,
            0.0,
        );
        let (w, h) = inst.size.dimensions_dip();
        let rects = widget_action_rects_ex(&inst, w, h, false);
        let keys: Vec<(u8, D2D_RECT_F)> = rects
            .into_iter()
            .filter_map(|(a, r)| match a {
                WidgetHitAction::CalcKey(i) => Some((i, r)),
                _ => None,
            })
            .collect();
        assert_eq!(keys.len(), 19);
        let zero = keys.iter().find(|(i, _)| *i == 16).unwrap().1;
        let dot = keys.iter().find(|(i, _)| *i == 17).unwrap().1;
        assert!((zero.right - zero.left) > (dot.right - dot.left) * 1.8);

        // Dec 2026 starts Tuesday (col 1 Mon-first), has 31 days -> 5 rows, Mon=30 prev spillover, Fri..Sun=1..3 next
        let dec = CalendarGrid::new_with_start(2026, 12, Some(20), false);
        assert_eq!(dec.days_in_month, 31);
        assert_eq!(dec.used_rows, 5);
        assert_eq!(dec.spillover[0], Some((30, -1)));
        assert_eq!(dec.cells[1], Some(1));
        assert_eq!(dec.cells[31], Some(31));
        assert_eq!(dec.spillover[32], Some((1, 1)));
        assert_eq!(dec.spillover[33], Some((2, 1)));
        assert_eq!(dec.spillover[34], Some((3, 1)));
    }

    #[test]
    fn custom_timer_duration_parser_handles_all_formats() {
        assert_eq!(parse_timer_duration_secs("05:30"), Some(330));
        assert_eq!(parse_timer_duration_secs("0:45"), Some(45));
        assert_eq!(parse_timer_duration_secs("1:30:00"), Some(5400));
        assert_eq!(parse_timer_duration_secs("7"), Some(420));
        assert_eq!(parse_timer_duration_secs("1.5"), Some(90));
        assert_eq!(parse_timer_duration_secs("45s"), Some(45));
        assert_eq!(parse_timer_duration_secs("45с"), Some(45));
        assert_eq!(parse_timer_duration_secs("15хв"), Some(900));
        assert_eq!(parse_timer_duration_secs("1h 20m"), Some(4800));
        assert_eq!(parse_timer_duration_secs("1г 15хв 30с"), Some(4530));
        assert_eq!(parse_timer_duration_secs("2ч 30м"), Some(9000));
        assert_eq!(parse_timer_duration_secs("0"), None);
        assert_eq!(parse_timer_duration_secs(""), None);
        assert_eq!(parse_timer_duration_secs("abc"), None);
        assert_eq!(parse_timer_duration_secs("9999h"), Some(86_400));
    }
}
