use crate::gallery::{widget_kind_label, widget_size_label};
use crate::preview::draw_widget_preview;
use crate::state::{format_timer_hms, parse_timer_duration_secs};
use glass_core::{
    ClockTheme, ClockWidgetMode, NoteAccent, SavedWeatherCity, Spring, ThemeConfig, UiLang,
    WeatherConfig, WidgetInstance, WidgetKind, WidgetSize,
};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, contrasting_text_on, dpi_from_wm_dpichanged,
    draw_button, draw_inset_group, draw_inset_row_divider, draw_section_header,
    draw_segmented_control_animated, draw_settings_row, draw_toggle, force_foreground_window,
    monitor_from_cursor, monitor_from_point, ActiveModalGuard, ButtonVariant, ControlState,
    DesignTokens, FontWeight, GfxSurface, PopupAlignX, PopupAlignY, TextAlign,
};
use glass_win_shell::{
    open_battery_settings, open_control_panel_power_options, open_windows_notification_center,
    search_weather_locations, WeatherLocation,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_DELETE,
    VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowRect, IsWindow,
    LoadCursorW, PostMessageW, RegisterClassExW, SetCursor, SetWindowPos, SetWindowTextW,
    ShowWindow, HMENU, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZEALL,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOW, WM_APP, WM_CAPTURECHANGED, WM_CHAR,
    WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_EXITSIZEMOVE, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SETCURSOR, WM_WINDOWPOSCHANGED,
    WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const MODAL_W: f32 = 464.0;
const HEADER_H: f32 = glass_gfx::DIALOG_HEADER_H;
const FOOTER_H: f32 = 48.0;
/// The live widget on top of the sheet; a short screen goes without it.
const PREVIEW_H: f32 = 188.0;
const PAD: f32 = 24.0;
const WM_APP_WS_SEARCH_DONE: u32 = WM_APP + 151;
const PHOTO_INTERVALS: [u32; 5] = [0, 5, 15, 30, 60];
const STACKABLE_KINDS: [WidgetKind; 9] = [
    WidgetKind::Clock,
    WidgetKind::Calendar,
    WidgetKind::Weather,
    WidgetKind::Battery,
    WidgetKind::Notes,
    WidgetKind::Photos,
    WidgetKind::Notifications,
    WidgetKind::Media,
    WidgetKind::Calculator,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetSettingsFollowUp {
    None,
    RemoveWidget,
    EditNote,
    PickPhoto,
}

#[derive(Debug, Clone)]
pub struct WidgetSettingsOutcome {
    pub instance: WidgetInstance,
    pub changed: bool,
    pub added_city: Option<SavedWeatherCity>,
    pub follow_up: WidgetSettingsFollowUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WsHit {
    Size(usize),
    ClockTheme(usize),
    ClockMode(usize),
    ClockToggleSeconds,
    ClockFormat(u8), // 0 Auto, 1 24h, 2 12h
    TimerCustomInput,
    TimerStepMinus,
    TimerStepPlus,
    CalFirstDay(bool),
    CalHighlightWeekends,
    WeatherMode(bool), // false single, true multi-city
    WeatherCityFollowTopBar,
    WeatherCitySaved(usize),
    WeatherUnit(u8), // 0 Auto, 1 C, 2 F
    WeatherSearchInput,
    WeatherSearchBtn,
    WeatherSearchResult(usize),
    BatShowPowerMode,
    BatShowTime,
    BatOpenWinSettings,
    BatOpenControlPanel,
    NoteAccent(usize),
    NoteEditAction,
    PhotoFit(bool), // true cover, false fit
    PhotoInterval(usize),
    PhotoPickAction,
    NotifToggleFocus,
    NotifToggleMedia,
    NotifToggleBattery,
    NotifToggleWeather,
    NotifOpenCenter,
    StackToggleKind(WidgetKind),
    RemoveBtn,
    DoneBtn,
}

struct WsFonts {
    gfx_gen: u64,
    rtl: bool,
    h1: IDWriteTextFormat,
    h_sub: IDWriteTextFormat,
    sec: IDWriteTextFormat,
    body: IDWriteTextFormat,
    ctr: IDWriteTextFormat,
    ctr_bold: IDWriteTextFormat,
    micro: IDWriteTextFormat,
}

/// Scoped re-entrancy-safe wrapper for the optional live-update callback.
struct ScopedLiveCb {
    data: *mut (),
    call: unsafe fn(*mut (), &WidgetInstance),
}

impl ScopedLiveCb {
    /// SAFETY: `slot` must outlive this `ScopedLiveCb` (enforced by the RAII `Guard` in
    /// `show_widget_settings_modal_live` which clears `WS_LIVE_CB` before `slot` is dropped).
    fn from_slot(slot: &mut Option<&mut dyn FnMut(&WidgetInstance)>) -> Self {
        unsafe fn trampoline(ptr: *mut (), inst: &WidgetInstance) {
            let slot_ref = &mut *(ptr as *mut Option<&mut dyn FnMut(&WidgetInstance)>);
            if let Some(cb) = slot_ref.as_mut() {
                cb(inst);
            }
        }
        Self {
            data: (slot as *mut Option<&mut dyn FnMut(&WidgetInstance)>) as *mut (),
            call: trampoline,
        }
    }

    unsafe fn invoke(&self, inst: &WidgetInstance) {
        (self.call)(self.data, inst);
    }
}

fn matrix_scale_around(scale: f32, cx: f32, cy: f32, dy: f32) -> Matrix3x2 {
    Matrix3x2 {
        M11: scale,
        M12: 0.0,
        M21: 0.0,
        M22: scale,
        M31: cx * (1.0 - scale),
        M32: cy * (1.0 - scale) + dy,
    }
}

struct SettingsModalState {
    hwnd: HWND,
    surface: GfxSurface,
    fonts: Option<WsFonts>,
    tokens: DesignTokens,
    lang: UiLang,
    dpi: f32,
    h_dip: f32,
    /// Height of the preview, zero when the screen is too short for it.
    preview_h: f32,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    inst: WidgetInstance,
    initial_inst: WidgetInstance,
    weather_cfg: WeatherConfig,
    added_city: Option<SavedWeatherCity>,
    // Text inputs
    search_query: String,
    search_results: Vec<WeatherLocation>,
    searching: bool,
    search_error: Option<String>,
    timer_input: String,
    timer_input_focused: bool,
    timer_input_select_all: bool,
    weather_input_focused: bool,
    // Scroll (for compact displays)
    scroll_y: f32,
    scroll_target: f32,
    // Pointer & drag
    hovered: Option<WsHit>,
    pressed: Option<WsHit>,
    tracking_mouse: bool,
    dragging: bool,
    drag_start_cursor: POINT,
    drag_start_win: POINT,
    // Springs & motion
    open_spring: Spring,
    press_spring: Spring,
    seg_clock_mode: Spring,
    seg_clock_format: Spring,
    seg_cal_first_day: Spring,
    seg_weather_mode: Spring,
    seg_weather_unit: Spring,
    seg_photo_fit: Spring,
    seg_photo_interval: Spring,
    tog_clock_sec: Spring,
    tog_cal_weekends: Spring,
    tog_weather_follow: Spring,
    /// Following was switched off and no city is pinned yet.
    weather_picking: bool,
    tog_bat_power: Spring,
    tog_bat_time: Spring,
    tog_notif_focus: Spring,
    tog_notif_media: Spring,
    tog_notif_bat: Spring,
    tog_notif_weather: Spring,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    // Lifecycle
    follow_up: WidgetSettingsFollowUp,
    closed: bool,
    destroyed: bool,
    alive: Arc<AtomicBool>,
}

static WS_OPEN: AtomicBool = AtomicBool::new(false);
static PENDING_CITY_SEARCH: Mutex<Option<(u64, Result<Vec<WeatherLocation>, String>)>> =
    Mutex::new(None);
static WS_SEARCH_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

thread_local! {
    static WS_STATE: RefCell<Option<SettingsModalState>> = const { RefCell::new(None) };
    static WS_LIVE_CB: RefCell<Option<ScopedLiveCb>> = const { RefCell::new(None) };
    static WS_REG: RefCell<bool> = const { RefCell::new(false) };
}

fn contains(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn scale_rect(r: D2D_RECT_F, factor: f32) -> D2D_RECT_F {
    let cx = (r.left + r.right) * 0.5;
    let cy = (r.top + r.bottom) * 0.5;
    let hw = (r.right - r.left) * 0.5 * factor;
    let hh = (r.bottom - r.top) * 0.5 * factor;
    D2D_RECT_F {
        left: cx - hw,
        top: cy - hh,
        right: cx + hw,
        bottom: cy + hh,
    }
}

/// Strips redundant parenthetical grid suffix like `" (1×1)"` from `widget_size_label`
/// so size cards display crisp non-duplicated name + grid badge.
pub fn clean_size_short_name(size: WidgetSize, lang: UiLang) -> String {
    let raw = widget_size_label(size, lang);
    if let Some(idx) = raw.find(" (") {
        raw[..idx].trim().to_string()
    } else if let Some(idx) = raw.find('(') {
        raw[..idx].trim().to_string()
    } else {
        raw.trim().to_string()
    }
}

pub fn clock_theme_label(theme: ClockTheme, lang: UiLang) -> &'static str {
    match theme {
        ClockTheme::LiquidGlass => lang.t("widgets.clock_theme_glass"),
        ClockTheme::ClassicDark => lang.t("widgets.clock_theme_classic"),
        ClockTheme::MinimalDigital => lang.t("widgets.clock_theme_digital"),
        ClockTheme::MidnightBlue => lang.t("widgets.clock_theme_midnight"),
        ClockTheme::WarmSunset => lang.t("widgets.clock_theme_sunset"),
    }
}

fn clock_theme_swatch(theme: ClockTheme, dark: bool) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    match theme {
        ClockTheme::LiquidGlass => (
            if dark {
                D2D1_COLOR_F {
                    r: 0.48,
                    g: 0.54,
                    b: 0.64,
                    a: 0.88,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.88,
                    g: 0.91,
                    b: 0.96,
                    a: 0.96,
                }
            },
            D2D1_COLOR_F {
                r: 1.0,
                g: 0.58,
                b: 0.14,
                a: 1.0,
            },
        ),
        ClockTheme::ClassicDark => (
            D2D1_COLOR_F {
                r: 0.10,
                g: 0.11,
                b: 0.14,
                a: 1.0,
            },
            D2D1_COLOR_F {
                r: 1.0,
                g: 0.32,
                b: 0.24,
                a: 1.0,
            },
        ),
        ClockTheme::MinimalDigital => (
            D2D1_COLOR_F {
                r: 0.24,
                g: 0.27,
                b: 0.34,
                a: 0.95,
            },
            D2D1_COLOR_F {
                r: 0.95,
                g: 0.97,
                b: 1.0,
                a: 1.0,
            },
        ),
        ClockTheme::MidnightBlue => (
            D2D1_COLOR_F {
                r: 0.08,
                g: 0.18,
                b: 0.42,
                a: 1.0,
            },
            D2D1_COLOR_F {
                r: 0.30,
                g: 0.82,
                b: 1.0,
                a: 1.0,
            },
        ),
        ClockTheme::WarmSunset => (
            D2D1_COLOR_F {
                r: 0.46,
                g: 0.18,
                b: 0.14,
                a: 1.0,
            },
            D2D1_COLOR_F {
                r: 1.0,
                g: 0.76,
                b: 0.22,
                a: 1.0,
            },
        ),
    }
}

pub fn note_accent_color(accent: NoteAccent) -> D2D1_COLOR_F {
    match accent {
        NoteAccent::Amber => D2D1_COLOR_F {
            r: 0.96,
            g: 0.72,
            b: 0.16,
            a: 1.0,
        },
        NoteAccent::Sky => D2D1_COLOR_F {
            r: 0.24,
            g: 0.66,
            b: 0.98,
            a: 1.0,
        },
        NoteAccent::Rose => D2D1_COLOR_F {
            r: 0.96,
            g: 0.36,
            b: 0.52,
            a: 1.0,
        },
        NoteAccent::Mint => D2D1_COLOR_F {
            r: 0.20,
            g: 0.82,
            b: 0.56,
            a: 1.0,
        },
        NoteAccent::Graphite => D2D1_COLOR_F {
            r: 0.56,
            g: 0.60,
            b: 0.68,
            a: 1.0,
        },
    }
}

fn photo_interval_index(mins: u32) -> usize {
    PHOTO_INTERVALS.iter().position(|&m| m == mins).unwrap_or(2)
}

fn clock_mode_index(mode: ClockWidgetMode) -> usize {
    match mode {
        ClockWidgetMode::Clock => 0,
        ClockWidgetMode::Timer => 1,
        ClockWidgetMode::Stopwatch => 2,
    }
}

fn clock_format_index(override_24h: Option<bool>) -> usize {
    match override_24h {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    }
}

fn weather_unit_index(use_f: Option<bool>) -> usize {
    match use_f {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    }
}

fn notify_live_change(inst: &WidgetInstance) {
    let cb = WS_LIVE_CB.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(scoped) = cb {
        // SAFETY: `scoped` was taken out of `WS_LIVE_CB`, preventing re-entrant mutable aliasing,
        // and its underlying stack slot outlives the modal loop.
        unsafe {
            scoped.invoke(inst);
        }
        WS_LIVE_CB.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(scoped);
            }
        });
    }
}

fn seg_slot_rect(r: D2D_RECT_F, idx: usize, count: usize, rtl: bool) -> D2D_RECT_F {
    let n = count.max(1);
    let part = (r.right - r.left) / n as f32;
    let vis = if rtl { n - 1 - idx } else { idx };
    D2D_RECT_F {
        left: r.left + vis as f32 * part,
        top: r.top,
        right: r.left + (vis + 1) as f32 * part,
        bottom: r.bottom,
    }
}

/// How one part of the sheet is drawn. What it does on a press is in `body_hits`.
#[derive(Clone, Copy)]
enum WsRow {
    /// Name and switch.
    Toggle(WsHit),
    /// Name and a checkmark on the chosen one.
    Check(WsHit),
    /// Choices, after the name of the setting or across the whole row.
    Segments {
        seg: WsSeg,
        control: D2D_RECT_F,
        title: Option<&'static str>,
    },
    /// A field, a stepper, swatches or a button: the rect is the control itself.
    Control(WsHit),
}

#[derive(Clone, Copy)]
enum WsSeg {
    Size,
    ClockMode,
    ClockFormat,
    FirstDay,
    WeatherMode,
    WeatherUnit,
    PhotoFit,
    PhotoInterval,
}

/// Computed geometry of a widget settings sheet (content space `y >= 0`): the grouped rows of
/// the main Settings.
struct WsLayout {
    content_h: f32,
    section_headers: Vec<(D2D_RECT_F, &'static str)>,
    groups: Vec<D2D_RECT_F>,
    dividers: Vec<f32>,
    rows: Vec<(WsRow, D2D_RECT_F)>,
    weather_search_status_y: Option<f32>,
    body_hits: Vec<(WsHit, D2D_RECT_F)>,
}

const GROUP_X: f32 = 20.0;

/// The row height of the main Settings.
fn row_height(tokens: &DesignTokens) -> f32 {
    (tokens.metrics.row_height + 6.0).clamp(48.0, 58.0)
}

struct WsBuilder {
    out: WsLayout,
    y: f32,
    group_top: Option<f32>,
    row_h: f32,
    rtl: bool,
}

impl WsBuilder {
    fn full(&self, h: f32) -> D2D_RECT_F {
        D2D_RECT_F {
            left: GROUP_X,
            top: self.y,
            right: MODAL_W - GROUP_X,
            bottom: self.y + h,
        }
    }

    /// Closes the open group and starts the next one, under a heading if it has one.
    fn group(&mut self, header: Option<&'static str>) {
        self.end();
        if let Some(key) = header {
            let r = D2D_RECT_F {
                left: GROUP_X + 4.0,
                top: self.y,
                right: MODAL_W - GROUP_X - 4.0,
                bottom: self.y + 18.0,
            };
            self.out.section_headers.push((r, key));
            self.y += 23.0;
        }
        self.group_top = Some(self.y);
    }

    fn end(&mut self) {
        if let Some(top) = self.group_top.take() {
            let mut r = self.full(0.0);
            r.top = top;
            self.out.groups.push(r);
            self.y += 14.0;
        }
    }

    /// The next row of the group, divided from the one above it.
    fn row(&mut self, h: f32) -> D2D_RECT_F {
        if self.group_top.is_some_and(|top| self.y > top) {
            self.out.dividers.push(self.y);
        }
        let r = self.full(h);
        self.y += h;
        r
    }

    fn toggle(&mut self, hit: WsHit) {
        let r = self.row(self.row_h);
        self.out.rows.push((WsRow::Toggle(hit), r));
        self.out.body_hits.push((hit, r));
    }

    fn check(&mut self, hit: WsHit) {
        let r = self.row(self.row_h);
        self.out.rows.push((WsRow::Check(hit), r));
        self.out.body_hits.push((hit, r));
    }

    /// `width` is the control's own width beside the title; without a title it fills the row.
    fn segments(&mut self, seg: WsSeg, title: Option<&'static str>, width: f32, hits: &[WsHit]) {
        let row = self.row(self.row_h);
        let pad = 12.0;
        let (left, right) = match title {
            None => (row.left + pad, row.right - pad),
            Some(_) if self.rtl => (row.left + pad, row.left + pad + width),
            Some(_) => (row.right - pad - width, row.right - pad),
        };
        let mid = (row.top + row.bottom) * 0.5;
        let control = D2D_RECT_F {
            left,
            top: mid - 15.0,
            right,
            bottom: mid + 15.0,
        };
        self.out.rows.push((
            WsRow::Segments {
                seg,
                control,
                title,
            },
            row,
        ));
        for (i, &hit) in hits.iter().enumerate() {
            let slot = seg_slot_rect(control, i, hits.len(), self.rtl);
            self.out.body_hits.push((hit, slot));
        }
    }

    fn control(&mut self, hit: WsHit, r: D2D_RECT_F) {
        self.out.rows.push((WsRow::Control(hit), r));
        self.out.body_hits.push((hit, r));
    }

    /// Buttons under the groups, side by side.
    fn buttons(&mut self, hits: &[WsHit]) {
        self.end();
        let width = MODAL_W - GROUP_X * 2.0;
        let gap = 8.0;
        let each = (width - gap * (hits.len() as f32 - 1.0)) / hits.len() as f32;
        for (i, &hit) in hits.iter().enumerate() {
            let left = GROUP_X + i as f32 * (each + gap);
            let r = D2D_RECT_F {
                left,
                top: self.y,
                right: left + each,
                bottom: self.y + 34.0,
            };
            self.control(hit, r);
        }
        self.y += 48.0;
    }
}

/// Only the settings that act in the widget's present mode are listed.
fn compute_layout(
    inst: &WidgetInstance,
    row_h: f32,
    saved_cities_len: usize,
    search_results_len: usize,
    has_search_status: bool,
    rtl: bool,
) -> WsLayout {
    let mut b = WsBuilder {
        out: WsLayout {
            content_h: 0.0,
            section_headers: Vec::new(),
            groups: Vec::new(),
            dividers: Vec::new(),
            rows: Vec::new(),
            weather_search_status_y: None,
            body_hits: Vec::new(),
        },
        y: 6.0,
        group_top: None,
        row_h,
        rtl,
    };

    let sizes = inst.kind.supported_sizes().len();
    if sizes > 1 {
        b.group(Some("widgets.settings_size"));
        let hits: Vec<WsHit> = (0..sizes).map(WsHit::Size).collect();
        b.segments(WsSeg::Size, None, 0.0, &hits);
    }

    match inst.kind {
        WidgetKind::Clock => {
            b.group(Some("widgets.settings_clock_mode"));
            let modes = [0, 1, 2].map(WsHit::ClockMode);
            b.segments(WsSeg::ClockMode, None, 0.0, &modes);
            match inst.clock_mode {
                ClockWidgetMode::Clock => {
                    b.toggle(WsHit::ClockToggleSeconds);
                    let formats = [0, 1, 2].map(WsHit::ClockFormat);
                    b.segments(
                        WsSeg::ClockFormat,
                        Some("widgets.settings_clock_format"),
                        196.0,
                        &formats,
                    );
                    b.group(Some("widgets.settings_clock_theme"));
                    for i in 0..ClockTheme::ALL.len() {
                        b.check(WsHit::ClockTheme(i));
                    }
                }
                ClockWidgetMode::Timer => {
                    b.group(Some("widgets.settings_timer_duration"));
                    let row = b.row(b.row_h);
                    let (top, bottom) = (row.top + 8.0, row.bottom - 8.0);
                    let step = 40.0;
                    let at = |left: f32, right: f32| D2D_RECT_F {
                        left,
                        top,
                        right,
                        bottom,
                    };
                    let end = row.right - 12.0;
                    b.control(
                        WsHit::TimerCustomInput,
                        at(row.left + 12.0, end - step * 2.0 - 12.0),
                    );
                    b.control(
                        WsHit::TimerStepMinus,
                        at(end - step * 2.0 - 6.0, end - step - 6.0),
                    );
                    b.control(WsHit::TimerStepPlus, at(end - step, end));
                }
                ClockWidgetMode::Stopwatch => {}
            }
        }
        WidgetKind::Calendar => {
            b.group(Some("widgets.settings_cal_first_day"));
            let days = [false, true].map(WsHit::CalFirstDay);
            b.segments(WsSeg::FirstDay, None, 0.0, &days);
            b.toggle(WsHit::CalHighlightWeekends);
        }
        WidgetKind::Weather => {
            b.group(Some("widgets.settings_weather_mode"));
            let modes = [false, true].map(WsHit::WeatherMode);
            b.segments(WsSeg::WeatherMode, None, 0.0, &modes);
            let units = [0, 1, 2].map(WsHit::WeatherUnit);
            b.segments(WsSeg::WeatherUnit, None, 0.0, &units);

            b.group(Some("widgets.settings_weather_city"));
            b.toggle(WsHit::WeatherCityFollowTopBar);
            for i in 0..saved_cities_len.min(5) {
                b.check(WsHit::WeatherCitySaved(i));
            }
            let row = b.row(b.row_h);
            let (top, bottom) = (row.top + 8.0, row.bottom - 8.0);
            b.control(
                WsHit::WeatherSearchInput,
                D2D_RECT_F {
                    left: row.left + 12.0,
                    top,
                    right: row.right - 96.0,
                    bottom,
                },
            );
            b.control(
                WsHit::WeatherSearchBtn,
                D2D_RECT_F {
                    left: row.right - 88.0,
                    top,
                    right: row.right - 12.0,
                    bottom,
                },
            );
            if has_search_status {
                b.out.weather_search_status_y = Some(b.row(30.0).top + 7.0);
            }
            for i in 0..search_results_len.min(2) {
                b.check(WsHit::WeatherSearchResult(i));
            }
        }
        WidgetKind::Battery => {
            b.group(None);
            b.toggle(WsHit::BatShowPowerMode);
            b.toggle(WsHit::BatShowTime);
            b.buttons(&[WsHit::BatOpenWinSettings, WsHit::BatOpenControlPanel]);
        }
        WidgetKind::Notes => {
            b.group(Some("widgets.settings_note_accent"));
            let row = b.row(b.row_h);
            let count = NoteAccent::ALL.len();
            let each = (row.right - row.left - 24.0) / count as f32;
            for i in 0..count {
                let visual = if rtl { count - 1 - i } else { i };
                let cx = row.left + 12.0 + (visual as f32 + 0.5) * each;
                let cy = (row.top + row.bottom) * 0.5;
                b.control(
                    WsHit::NoteAccent(i),
                    D2D_RECT_F {
                        left: cx - 14.0,
                        top: cy - 14.0,
                        right: cx + 14.0,
                        bottom: cy + 14.0,
                    },
                );
            }
            b.buttons(&[WsHit::NoteEditAction]);
        }
        WidgetKind::Photos => {
            b.group(Some("widgets.settings_photo_fit"));
            let fits = [true, false].map(WsHit::PhotoFit);
            b.segments(WsSeg::PhotoFit, None, 0.0, &fits);
            b.group(Some("widgets.settings_photo_interval"));
            let hits: Vec<WsHit> = (0..PHOTO_INTERVALS.len())
                .map(WsHit::PhotoInterval)
                .collect();
            b.segments(WsSeg::PhotoInterval, None, 0.0, &hits);
            b.buttons(&[WsHit::PhotoPickAction]);
        }
        WidgetKind::Notifications => {
            b.group(None);
            b.toggle(WsHit::NotifToggleFocus);
            b.toggle(WsHit::NotifToggleMedia);
            b.toggle(WsHit::NotifToggleBattery);
            b.toggle(WsHit::NotifToggleWeather);
            b.buttons(&[WsHit::NotifOpenCenter]);
        }
        WidgetKind::Stack => {
            b.group(Some("widgets.kind_stack"));
            for kind in STACKABLE_KINDS {
                b.toggle(WsHit::StackToggleKind(kind));
            }
        }
        WidgetKind::Media | WidgetKind::Calculator | WidgetKind::PinnedWindow => {}
    }
    b.end();
    b.out.content_h = b.y;
    b.out
}

impl SettingsModalState {
    fn ensure_fonts(&mut self) -> Option<WsFonts> {
        let rtl = self.lang.is_rtl();
        let gen = self.surface.generation();
        let need = self
            .fonts
            .as_ref()
            .map(|f| f.gfx_gen != gen || f.rtl != rtl)
            .unwrap_or(true);
        if need {
            let f = WsFonts {
                gfx_gen: gen,
                rtl,
                h1: self
                    .surface
                    .create_font_ex(
                        glass_core::T_TITLE,
                        FontWeight::Bold,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                h_sub: self
                    .surface
                    .create_font_ex(
                        glass_core::T_CAPTION,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                sec: self
                    .surface
                    .create_font_ex(
                        glass_core::T_CAPTION,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                body: self
                    .surface
                    .create_font_ex(
                        glass_core::T_BODY,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                ctr: self
                    .surface
                    .create_font_ex(
                        glass_core::T_SECONDARY,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
                ctr_bold: self
                    .surface
                    .create_font_ex(
                        glass_core::T_SECONDARY,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
                micro: self
                    .surface
                    .create_font_ex(
                        glass_core::T_CAPTION,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
            };
            self.fonts = Some(f);
        }
        self.fonts.as_ref().map(|f| WsFonts {
            gfx_gen: f.gfx_gen,
            rtl: f.rtl,
            h1: f.h1.clone(),
            h_sub: f.h_sub.clone(),
            sec: f.sec.clone(),
            body: f.body.clone(),
            ctr: f.ctr.clone(),
            ctr_bold: f.ctr_bold.clone(),
            micro: f.micro.clone(),
        })
    }

    fn layout(&self) -> WsLayout {
        compute_layout(
            &self.inst,
            row_height(&self.tokens),
            self.weather_cfg.saved_cities.len(),
            self.search_results.len(),
            self.searching || self.search_error.is_some(),
            self.lang.is_rtl(),
        )
    }

    fn body_top(&self) -> f32 {
        HEADER_H + self.preview_h
    }

    fn viewport_h(&self) -> f32 {
        (self.h_dip - self.body_top() - FOOTER_H).max(80.0)
    }

    fn max_scroll(&self, layout: &WsLayout) -> f32 {
        (layout.content_h - self.viewport_h()).max(0.0)
    }

    /// (Remove, Done): a destructive action pinned at the bottom, Done in the navigation bar.
    fn footer_rects(&self) -> (D2D_RECT_F, D2D_RECT_F) {
        let fy = self.h_dip - FOOTER_H + 8.0;
        let remove_r = D2D_RECT_F {
            left: PAD,
            top: fy,
            right: MODAL_W - PAD,
            bottom: fy + 32.0,
        };
        (
            remove_r,
            glass_gfx::dialog_nav_rects(MODAL_W, self.lang.is_rtl()).1,
        )
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<WsHit> {
        let (remove_r, done_r) = self.footer_rects();
        if contains(remove_r, x, y) {
            return Some(WsHit::RemoveBtn);
        }
        if contains(done_r, x, y) {
            return Some(WsHit::DoneBtn);
        }
        if y >= self.body_top() && y <= self.h_dip - FOOTER_H {
            let cy = y - self.body_top() + self.scroll_y;
            let layout = self.layout();
            for (hit, r) in layout.body_hits {
                if contains(r, x, cy) {
                    return Some(hit);
                }
            }
        }
        None
    }

    fn follows_topbar_city(&self) -> bool {
        !self.weather_picking
            && !self.inst.weather_multi_city
            && self.inst.city_override.trim().is_empty()
            && self.inst.weather_lat_override.is_none()
    }

    /// Off keeps the city the widget shows now, so switching it off changes nothing on screen
    /// until another city is picked.
    fn set_follow_topbar_city(&mut self, follow: bool) {
        self.weather_picking = !follow;
        self.inst.weather_multi_city = false;
        self.seg_weather_mode.set_target(0.0);
        let pin = (!follow && self.weather_cfg.has_coords).then(|| {
            (
                self.weather_cfg.city_name.clone(),
                self.weather_cfg.latitude,
                self.weather_cfg.longitude,
            )
        });
        match pin {
            Some((name, latitude, longitude)) => {
                self.inst.city_override = name;
                self.inst.weather_lat_override = Some(latitude);
                self.inst.weather_lon_override = Some(longitude);
            }
            None => {
                self.inst.city_override.clear();
                self.inst.weather_lat_override = None;
                self.inst.weather_lon_override = None;
            }
        }
    }

    fn kick_anim(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
            self.animating = true;
        }
    }

    fn request_close(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.closed = true;
        self.animating = false;
    }

    fn apply_timer_input_if_valid(&mut self) -> bool {
        if let Some(secs) = parse_timer_duration_secs(&self.timer_input) {
            if self.inst.timer_preset_secs != secs {
                self.inst.timer_preset_secs = secs;
                return true;
            }
        }
        false
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;

        let m = self.tokens.motion;
        let mut still = m.step_spring(&mut self.open_spring, dt);
        still |= m.step_spring(&mut self.press_spring, dt);
        still |= m.step_spring(&mut self.seg_clock_mode, dt);
        still |= m.step_spring(&mut self.seg_clock_format, dt);
        still |= m.step_spring(&mut self.seg_cal_first_day, dt);
        still |= m.step_spring(&mut self.seg_weather_mode, dt);
        still |= m.step_spring(&mut self.seg_weather_unit, dt);
        still |= m.step_spring(&mut self.seg_photo_fit, dt);
        still |= m.step_spring(&mut self.seg_photo_interval, dt);
        still |= m.step_spring(&mut self.tog_clock_sec, dt);
        still |= m.step_spring(&mut self.tog_cal_weekends, dt);
        let follow = if self.follows_topbar_city() { 1.0 } else { 0.0 };
        self.tog_weather_follow.set_target(follow);
        still |= m.step_spring(&mut self.tog_weather_follow, dt);
        still |= m.step_spring(&mut self.tog_bat_power, dt);
        still |= m.step_spring(&mut self.tog_bat_time, dt);
        still |= m.step_spring(&mut self.tog_notif_focus, dt);
        still |= m.step_spring(&mut self.tog_notif_media, dt);
        still |= m.step_spring(&mut self.tog_notif_bat, dt);
        still |= m.step_spring(&mut self.tog_notif_weather, dt);

        let (next_scroll, scroll_moving) =
            m.approach(self.scroll_y, self.scroll_target, dt, m.fast_ms);
        self.scroll_y = next_scroll;
        still |= scroll_moving;

        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && open_t <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }
        self.animating = still;
        self.render();
    }

    fn spawn_city_search(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.chars().count() < 2 {
            self.search_error = Some(self.lang.t("weather.min_chars").to_string());
            self.render();
            return;
        }
        let gen = WS_SEARCH_GEN.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        self.searching = true;
        self.search_error = None;
        self.render();
        let hwnd_raw = self.hwnd.0 as isize;
        let alive = Arc::clone(&self.alive);
        let lang = self.lang;
        std::thread::spawn(move || {
            let res = search_weather_locations(&q, lang);
            if !alive.load(Ordering::Acquire) {
                return;
            }
            if let Ok(mut g) = PENDING_CITY_SEARCH.lock() {
                if g.as_ref().map(|(prev, _)| gen >= *prev).unwrap_or(true) {
                    *g = Some((gen, res));
                }
            }
            unsafe {
                let h = HWND(hwnd_raw as *mut _);
                if alive.load(Ordering::Acquire) && IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_WS_SEARCH_DONE, WPARAM(0), LPARAM(0));
                }
            }
        });
    }

    fn render(&mut self) {
        let Some(fonts) = self.ensure_fonts() else {
            return;
        };
        let t = self.tokens;
        let rtl = self.lang.is_rtl();
        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        let press_scale = self.press_spring.value.clamp(0.94, 1.0);
        let layout = self.layout();
        let max_scroll = self.max_scroll(&layout);
        if self.scroll_y > max_scroll {
            self.scroll_y = max_scroll;
        }
        if self.scroll_target > max_scroll {
            self.scroll_target = max_scroll;
        }
        let (remove_r, _) = self.footer_rects();

        let frame = self.surface.begin_frame_guard();
        unsafe {
            let ctx = &self.surface.d2d_ctx;

            // Smooth macOS entrance/exit transform (scale 0.95 -> 1.0 + gentle vertical lift)
            let scale = 0.95 + 0.05 * open_t;
            let lift_y = (1.0 - open_t) * 10.0;
            let cx = MODAL_W * 0.5;
            let cy = self.h_dip * 0.5;
            let root_mat = matrix_scale_around(scale, cx, cy, lift_y);
            ctx.SetTransform(&root_mat);

            glass_gfx::draw_dialog_frame(&self.surface, MODAL_W, self.h_dip, &t, open_t);

            let draw_txt = |s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, col: D2D1_COLOR_F| {
                if let Ok(b) = self.surface.get_or_create_brush(col) {
                    let w: Vec<u16> = s.encode_utf16().collect();
                    ctx.DrawText(
                        &w,
                        f,
                        &r,
                        &b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            };

            glass_gfx::draw_dialog_nav(
                &self.surface,
                MODAL_W,
                widget_kind_label(self.inst.kind, self.lang),
                None,
                Some((
                    self.lang.t("common.done"),
                    self.hovered == Some(WsHit::DoneBtn),
                )),
                rtl,
                &t,
                open_t,
            );

            // =================================================================
            // SCROLLABLE BODY CONTENT (Clipped strictly between Header & Footer)
            // =================================================================
            if self.preview_h > 0.0 {
                let area = D2D_RECT_F {
                    left: PAD,
                    top: HEADER_H + 4.0,
                    right: MODAL_W - PAD,
                    bottom: self.body_top() - 12.0,
                };
                let tokens = self.tokens;
                draw_widget_preview(
                    &self.surface,
                    &self.inst,
                    tokens,
                    self.lang,
                    area,
                    root_mat,
                    open_t,
                );
            }

            let clip_r = D2D_RECT_F {
                left: 0.0,
                top: self.body_top(),
                right: MODAL_W,
                bottom: self.h_dip - FOOTER_H,
            };
            ctx.PushAxisAlignedClip(&clip_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let body_mat = Matrix3x2::translation(0.0, self.body_top() - self.scroll_y) * root_mat;
            ctx.SetTransform(&body_mat);

            let state = |hov: bool, pressed: bool| ControlState {
                hovered: hov,
                pressed,
                focused: false,
                disabled: false,
            };
            let button = |r: D2D_RECT_F, label: &str, hov: bool, pressed: bool| {
                let r = if pressed {
                    scale_rect(r, press_scale)
                } else {
                    r
                };
                draw_button(
                    &self.surface,
                    r,
                    label,
                    ButtonVariant::Secondary,
                    state(hov, pressed),
                    &t,
                    open_t,
                    rtl,
                );
            };
            let settings_row = |r: D2D_RECT_F, title: &str, slot: f32| {
                draw_settings_row(
                    &self.surface,
                    r,
                    title,
                    None,
                    slot,
                    ControlState::normal(),
                    &t,
                    open_t,
                    rtl,
                )
            };
            let highlight = |r: D2D_RECT_F| {
                let wash = D2D_RECT_F {
                    left: r.left + 4.0,
                    top: r.top + 3.0,
                    right: r.right - 4.0,
                    bottom: r.bottom - 3.0,
                };
                if let Ok(hb) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.surface_hover, 0.52 * open_t))
                {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: wash,
                            radiusX: t.radii.control,
                            radiusY: t.radii.control,
                        },
                        &hb,
                    );
                }
            };
            let dot = |x: f32, y: f32, radius: f32, color: D2D1_COLOR_F| {
                if let Ok(b) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(color, open_t))
                {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x, y },
                            radiusX: radius,
                            radiusY: radius,
                        },
                        &b,
                    );
                }
            };

            for &group in &layout.groups {
                draw_inset_group(&self.surface, group, &t, open_t);
            }
            for &dy in &layout.dividers {
                let (left, right) = (GROUP_X + 12.0, MODAL_W - GROUP_X - 12.0);
                draw_inset_row_divider(&self.surface, left, right, dy, &t, open_t);
            }
            for (r, key) in &layout.section_headers {
                draw_section_header(&self.surface, *r, self.lang.t(key), &t, open_t, rtl);
            }

            if let Some(sy) = layout.weather_search_status_y {
                let msg = if self.searching {
                    self.lang.t("weather.searching")
                } else {
                    self.search_error.as_deref().unwrap_or("")
                };
                draw_txt(
                    msg,
                    &fonts.sec,
                    D2D_RECT_F {
                        left: PAD,
                        top: sy,
                        right: MODAL_W - PAD,
                        bottom: sy + 18.0,
                    },
                    color_with_alpha(t.text_secondary, open_t),
                );
            }

            for &(row, r) in &layout.rows {
                match row {
                    WsRow::Toggle(hit) => {
                        let hov = self.hovered == Some(hit);
                        if hov {
                            highlight(r);
                        }
                        let on = |v: bool| if v { 1.0 } else { 0.0 };
                        let (label, progress) = match hit {
                            WsHit::ClockToggleSeconds => (
                                self.lang.t("widgets.settings_clock_seconds"),
                                self.tog_clock_sec.value,
                            ),
                            WsHit::CalHighlightWeekends => (
                                self.lang.t("widgets.settings_cal_weekends"),
                                self.tog_cal_weekends.value,
                            ),
                            WsHit::WeatherCityFollowTopBar => (
                                self.lang.t("widgets.weather_follow_topbar"),
                                self.tog_weather_follow.value,
                            ),
                            WsHit::BatShowPowerMode => (
                                self.lang.t("widgets.bat_power_mode"),
                                self.tog_bat_power.value,
                            ),
                            WsHit::BatShowTime => (
                                self.lang.t("widgets.settings_bat_time"),
                                self.tog_bat_time.value,
                            ),
                            WsHit::NotifToggleFocus => {
                                (self.lang.t("cc.focus_dnd"), self.tog_notif_focus.value)
                            }
                            WsHit::NotifToggleMedia => (
                                self.lang.t("widgets.notif_now_playing"),
                                self.tog_notif_media.value,
                            ),
                            WsHit::NotifToggleBattery => (
                                self.lang.t("widgets.kind_battery"),
                                self.tog_notif_bat.value,
                            ),
                            WsHit::NotifToggleWeather => (
                                self.lang.t("widgets.kind_weather"),
                                self.tog_notif_weather.value,
                            ),
                            WsHit::StackToggleKind(kind) => (
                                widget_kind_label(kind, self.lang),
                                on(self.inst.stack_items.contains(&kind)),
                            ),
                            _ => continue,
                        };
                        let slot = settings_row(r, label, 44.0);
                        draw_toggle(
                            &self.surface,
                            slot,
                            progress,
                            state(hov, self.pressed == Some(hit)),
                            &t,
                            open_t,
                        );
                    }
                    WsRow::Check(hit) => {
                        if self.hovered == Some(hit) {
                            highlight(r);
                        }
                        let mut text_row = r;
                        let (label, chosen) = match hit {
                            WsHit::ClockTheme(i) => {
                                let theme = ClockTheme::ALL[i];
                                let (back, mark) = clock_theme_swatch(theme, t.dark);
                                let x = if rtl {
                                    text_row.right -= 24.0;
                                    r.right - 20.0
                                } else {
                                    text_row.left += 24.0;
                                    r.left + 20.0
                                };
                                let y = (r.top + r.bottom) * 0.5;
                                dot(x, y, 7.0, back);
                                dot(x, y, 2.5, mark);
                                (
                                    clock_theme_label(theme, self.lang).to_string(),
                                    self.inst.clock_theme == theme,
                                )
                            }
                            WsHit::WeatherCitySaved(i) => {
                                let Some(city) = self.weather_cfg.saved_cities.get(i) else {
                                    continue;
                                };
                                let chosen = !self.inst.weather_multi_city
                                    && self.inst.weather_lat_override.is_some()
                                    && city.matches_coords(
                                        self.inst.weather_lat_override.unwrap_or(0.0),
                                        self.inst.weather_lon_override.unwrap_or(0.0),
                                    );
                                (city.name.clone(), chosen)
                            }
                            WsHit::WeatherSearchResult(i) => {
                                let Some(found) = self.search_results.get(i) else {
                                    continue;
                                };
                                (found.display_label(), false)
                            }
                            _ => continue,
                        };
                        let slot = settings_row(text_row, &label, 24.0);
                        if chosen {
                            let _ = glass_gfx::draw_vec_check(
                                &self.surface,
                                (slot.left + slot.right) * 0.5,
                                (slot.top + slot.bottom) * 0.5,
                                14.0,
                                color_with_alpha(t.accent, open_t),
                            );
                        }
                    }
                    WsRow::Segments {
                        seg,
                        control,
                        title,
                    } => {
                        if let Some(key) = title {
                            settings_row(r, self.lang.t(key), control.right - control.left);
                        }
                        let minutes = [5, 15, 30, 60]
                            .map(|m| format!("{m} {}", self.lang.t("common.min_short")));
                        let size_names: Vec<String> = self
                            .inst
                            .kind
                            .supported_sizes()
                            .iter()
                            .map(|&sz| clean_size_short_name(sz, self.lang))
                            .collect();
                        let labels: Vec<&str> = match seg {
                            WsSeg::Size => size_names.iter().map(String::as_str).collect(),
                            WsSeg::ClockMode => vec![
                                self.lang.t("widgets.clock_tab_clock"),
                                self.lang.t("widgets.clock_tab_timer"),
                                self.lang.t("widgets.clock_tab_sw"),
                            ],
                            WsSeg::ClockFormat => vec![self.lang.t("common.auto"), "24h", "12h"],
                            WsSeg::FirstDay => vec![
                                self.lang.t("widgets.settings_cal_monday"),
                                self.lang.t("widgets.settings_cal_sunday"),
                            ],
                            WsSeg::WeatherMode => vec![
                                self.lang.t("widgets.display_single"),
                                self.lang.t("widgets.display_all_saved"),
                            ],
                            WsSeg::WeatherUnit => vec![self.lang.t("common.auto"), "°C", "°F"],
                            WsSeg::PhotoFit => vec![
                                self.lang.t("widgets.settings_photo_cover"),
                                self.lang.t("widgets.settings_photo_contain"),
                            ],
                            WsSeg::PhotoInterval => std::iter::once(self.lang.t("common.off"))
                                .chain(minutes.iter().map(String::as_str))
                                .collect(),
                        };
                        let (selected, spring) = match seg {
                            WsSeg::Size => (
                                self.inst
                                    .kind
                                    .supported_sizes()
                                    .iter()
                                    .position(|&sz| sz == self.inst.size)
                                    .unwrap_or(0),
                                None,
                            ),
                            WsSeg::ClockMode => (
                                clock_mode_index(self.inst.clock_mode),
                                Some(self.seg_clock_mode.value),
                            ),
                            WsSeg::ClockFormat => (
                                clock_format_index(self.inst.clock_24h_override),
                                Some(self.seg_clock_format.value),
                            ),
                            WsSeg::FirstDay => (
                                usize::from(self.inst.calendar_sunday_first),
                                Some(self.seg_cal_first_day.value),
                            ),
                            WsSeg::WeatherMode => (
                                usize::from(self.inst.weather_multi_city),
                                Some(self.seg_weather_mode.value),
                            ),
                            WsSeg::WeatherUnit => (
                                weather_unit_index(self.inst.use_fahrenheit),
                                Some(self.seg_weather_unit.value),
                            ),
                            WsSeg::PhotoFit => (
                                usize::from(!self.inst.photo_fit_cover),
                                Some(self.seg_photo_fit.value),
                            ),
                            WsSeg::PhotoInterval => (
                                photo_interval_index(self.inst.photo_interval_mins),
                                Some(self.seg_photo_interval.value),
                            ),
                        };
                        let hovered = self.hovered.and_then(|h| match (seg, h) {
                            (WsSeg::Size, WsHit::Size(i))
                            | (WsSeg::ClockMode, WsHit::ClockMode(i))
                            | (WsSeg::PhotoInterval, WsHit::PhotoInterval(i)) => Some(i),
                            (WsSeg::ClockFormat, WsHit::ClockFormat(i))
                            | (WsSeg::WeatherUnit, WsHit::WeatherUnit(i)) => Some(usize::from(i)),
                            (WsSeg::FirstDay, WsHit::CalFirstDay(second))
                            | (WsSeg::WeatherMode, WsHit::WeatherMode(second)) => {
                                Some(usize::from(second))
                            }
                            (WsSeg::PhotoFit, WsHit::PhotoFit(cover)) => Some(usize::from(!cover)),
                            _ => None,
                        });
                        draw_segmented_control_animated(
                            &self.surface,
                            control,
                            &labels,
                            selected,
                            spring,
                            hovered,
                            false,
                            &t,
                            open_t,
                            rtl,
                        );
                    }
                    WsRow::Control(hit) => {
                        let raw_r = &r;
                        let hov = self.hovered == Some(hit);
                        let pr = self.pressed == Some(hit);
                        match hit {
                            WsHit::TimerCustomInput => {
                                let r = *raw_r;
                                let parsed = parse_timer_duration_secs(&self.timer_input);
                                let bg = if t.dark {
                                    D2D1_COLOR_F {
                                        r: 0.04,
                                        g: 0.05,
                                        b: 0.08,
                                        a: 0.52 * open_t,
                                    }
                                } else {
                                    D2D1_COLOR_F {
                                        r: 1.0,
                                        g: 1.0,
                                        b: 1.0,
                                        a: 0.72 * open_t,
                                    }
                                };
                                if let Ok(ib) = self.surface.get_or_create_brush(bg) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: r,
                                            radiusX: t.radii.control,
                                            radiusY: t.radii.control,
                                        },
                                        &ib,
                                    );
                                }
                                let border_c = if self.timer_input_focused {
                                    if parsed.is_some() {
                                        color_with_alpha(t.accent, 0.92 * open_t)
                                    } else {
                                        color_with_alpha(t.danger, 0.88 * open_t)
                                    }
                                } else if hov {
                                    color_with_alpha(t.accent, 0.52 * open_t)
                                } else {
                                    color_with_alpha(t.border, 0.72 * open_t)
                                };
                                if let Ok(bb) = self.surface.get_or_create_brush(border_c) {
                                    ctx.DrawRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: r,
                                            radiusX: t.radii.control,
                                            radiusY: t.radii.control,
                                        },
                                        &bb,
                                        if self.timer_input_focused { 1.4 } else { 1.0 },
                                        None,
                                    );
                                }
                                if self.timer_input_focused
                                    && self.timer_input_select_all
                                    && !self.timer_input.is_empty()
                                {
                                    let sw = (self.timer_input.chars().count() as f32 * 7.8 + 6.0)
                                        .min(r.right - r.left - 84.0);
                                    if let Ok(sb) = self.surface.get_or_create_brush(
                                        color_with_alpha(t.accent, 0.28 * open_t),
                                    ) {
                                        ctx.FillRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: D2D_RECT_F {
                                                    left: r.left + 8.0,
                                                    top: r.top + 5.0,
                                                    right: r.left + 8.0 + sw,
                                                    bottom: r.bottom - 5.0,
                                                },
                                                radiusX: 4.0,
                                                radiusY: 4.0,
                                            },
                                            &sb,
                                        );
                                    }
                                }
                                let disp = if self.timer_input.is_empty() {
                                    self.lang.t("widgets.timer_input_hint").to_string()
                                } else if self.timer_input_focused && !self.timer_input_select_all {
                                    format!("{}|", self.timer_input)
                                } else {
                                    self.timer_input.clone()
                                };
                                draw_txt(
                                    &disp,
                                    &fonts.body,
                                    D2D_RECT_F {
                                        left: r.left + 10.0,
                                        top: r.top + 7.0,
                                        right: r.right - 74.0,
                                        bottom: r.bottom - 5.0,
                                    },
                                    if self.timer_input.is_empty() {
                                        color_with_alpha(t.text_secondary, 0.72 * open_t)
                                    } else {
                                        color_with_alpha(t.text, open_t)
                                    },
                                );
                                // The parsed value is news only when it reads differently from the input.
                                if let Some(secs) = parsed
                                    .filter(|&s| format_timer_hms(s) != self.timer_input.trim())
                                {
                                    let badge = D2D_RECT_F {
                                        left: r.right - 68.0,
                                        top: r.top + 5.0,
                                        right: r.right - 6.0,
                                        bottom: r.bottom - 5.0,
                                    };
                                    if let Ok(bg) = self.surface.get_or_create_brush(
                                        color_with_alpha(t.accent, 0.22 * open_t),
                                    ) {
                                        ctx.FillRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: badge,
                                                radiusX: t.radii.sm,
                                                radiusY: t.radii.sm,
                                            },
                                            &bg,
                                        );
                                    }
                                    draw_txt(
                                        &format_timer_hms(secs),
                                        &fonts.micro,
                                        badge,
                                        color_with_alpha(t.text, 0.96 * open_t),
                                    );
                                }
                            }
                            WsHit::TimerStepMinus => button(r, "−1", hov, pr),
                            WsHit::TimerStepPlus => button(r, "+1", hov, pr),
                            WsHit::WeatherSearchInput => {
                                let r = *raw_r;
                                let bg = if t.dark {
                                    D2D1_COLOR_F {
                                        r: 0.04,
                                        g: 0.05,
                                        b: 0.08,
                                        a: 0.52 * open_t,
                                    }
                                } else {
                                    D2D1_COLOR_F {
                                        r: 1.0,
                                        g: 1.0,
                                        b: 1.0,
                                        a: 0.72 * open_t,
                                    }
                                };
                                if let Ok(ib) = self.surface.get_or_create_brush(bg) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: r,
                                            radiusX: t.radii.control,
                                            radiusY: t.radii.control,
                                        },
                                        &ib,
                                    );
                                }
                                let bc = if self.weather_input_focused {
                                    color_with_alpha(t.accent, 0.90 * open_t)
                                } else {
                                    color_with_alpha(t.border, 0.72 * open_t)
                                };
                                if let Ok(bb) = self.surface.get_or_create_brush(bc) {
                                    ctx.DrawRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: r,
                                            radiusX: t.radii.control,
                                            radiusY: t.radii.control,
                                        },
                                        &bb,
                                        1.2,
                                        None,
                                    );
                                }
                                let q_disp = if self.search_query.is_empty() {
                                    self.lang.t("weather.search_placeholder").to_string()
                                } else if self.weather_input_focused {
                                    format!("{}|", self.search_query)
                                } else {
                                    self.search_query.clone()
                                };
                                draw_txt(
                                    &q_disp,
                                    &fonts.body,
                                    D2D_RECT_F {
                                        left: r.left + 9.0,
                                        top: r.top + 6.0,
                                        right: r.right - 6.0,
                                        bottom: r.bottom - 4.0,
                                    },
                                    if self.search_query.is_empty() {
                                        color_with_alpha(t.text_secondary, 0.76 * open_t)
                                    } else {
                                        color_with_alpha(t.text, open_t)
                                    },
                                );
                            }
                            WsHit::WeatherSearchBtn => {
                                button(r, self.lang.t("weather.find"), hov, pr)
                            }
                            WsHit::BatOpenWinSettings => {
                                button(r, self.lang.t("bat.open_win_settings"), hov, pr);
                            }
                            WsHit::BatOpenControlPanel => {
                                button(r, self.lang.t("cc.power_plans"), hov, pr);
                            }
                            WsHit::NoteEditAction => {
                                button(r, self.lang.t("widgets.notes_edit"), hov, pr)
                            }
                            WsHit::PhotoPickAction => {
                                button(r, self.lang.t("widgets.photos_pick"), hov, pr)
                            }
                            WsHit::NotifOpenCenter => {
                                button(r, self.lang.t("widgets.notif_open_center"), hov, pr);
                            }
                            WsHit::NoteAccent(i) => {
                                let accent = NoteAccent::ALL[i];
                                let x = (r.left + r.right) * 0.5;
                                let y = (r.top + r.bottom) * 0.5;
                                let color = note_accent_color(accent);
                                dot(x, y, if hov { 13.0 } else { 12.0 }, color);
                                if self.inst.note_accent == accent {
                                    let _ = glass_gfx::draw_vec_check(
                                        &self.surface,
                                        x,
                                        y,
                                        13.0,
                                        color_with_alpha(contrasting_text_on(color), open_t),
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }

            ctx.SetTransform(&root_mat);
            ctx.PopAxisAlignedClip();

            // Subtle floating scrollbar thumb when content exceeds viewport height
            if max_scroll > 1.0 {
                let vp = self.viewport_h();
                let thumb_h = ((vp / layout.content_h) * vp).clamp(24.0, vp - 12.0);
                let frac = (self.scroll_y / max_scroll).clamp(0.0, 1.0);
                let ty = self.body_top() + 4.0 + frac * (vp - thumb_h - 8.0);
                if let Ok(sb) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.text_secondary, 0.36 * open_t))
                {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: MODAL_W - 6.5,
                                top: ty,
                                right: MODAL_W - 3.0,
                                bottom: ty + thumb_h,
                            },
                            radiusX: 1.75,
                            radiusY: 1.75,
                        },
                        &sb,
                    );
                }
            }

            // =================================================================
            // FOOTER (Hairline divider + Remove danger button + Primary Done)
            // =================================================================
            if self.hovered == Some(WsHit::RemoveBtn) {
                if let Ok(hb) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.danger, 0.14 * open_t))
                {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: remove_r,
                            radiusX: t.radii.control,
                            radiusY: t.radii.control,
                        },
                        &hb,
                    );
                }
            }
            draw_txt(
                self.lang.t("widgets.remove"),
                &fonts.ctr,
                D2D_RECT_F {
                    top: remove_r.top + 7.0,
                    ..remove_r
                },
                color_with_alpha(t.danger, open_t),
            );

            ctx.SetTransform(&Matrix3x2::identity());
        }
        if let Err(e) = frame.finish_immediate(&self.surface) {
            self.fonts = None;
            let _ = self.surface.recover_after_error(self.hwnd, e.code().0);
        }
    }
}

/// Brings the dialog in, or takes it away, blur and content together.
fn fade(hwnd: HWND, opening: bool) {
    glass_gfx::fade_dialog(hwnd, opening, |frame| {
        WS_STATE.with(|c| {
            // Let go before the next message is pumped.
            if let Some(s) = c.try_borrow_mut().ok().as_mut().and_then(|g| g.as_mut()) {
                frame(glass_gfx::DialogLayers {
                    surface: Some(&mut s.surface),
                    blur: None,
                    win10: None,
                    animate: s.tokens.motion.enabled,
                });
            }
        });
    });
}

/// Fits the dialog again for the monitor it is on now.
///
/// # Safety
/// `hwnd` is this dialog's window and its state must not be borrowed.
unsafe fn refit(hwnd: HWND) {
    let size = WS_STATE.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| (MODAL_W, s.h_dip, s.dpi)))
    });
    if let Some((w, h, dpi)) = size {
        glass_gfx::refit_dialog(hwnd, w, h, dpi);
    }
}

unsafe extern "system" fn ws_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        ws_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn ws_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if glass_gfx::is_user_input(msg)
        && WS_STATE.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
    match msg {
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let cursor_id = WS_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            let st = g.as_ref()?;
                            if st.dragging {
                                Some(IDC_SIZEALL)
                            } else {
                                match st.hovered {
                                    Some(WsHit::TimerCustomInput | WsHit::WeatherSearchInput) => {
                                        Some(IDC_IBEAM)
                                    }
                                    Some(_) => Some(IDC_HAND),
                                    None => Some(IDC_ARROW),
                                }
                            }
                        })
                        .unwrap_or(IDC_ARROW)
                });
                let _ = SetCursor(LoadCursorW(None, cursor_id).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DISPLAYCHANGE | WM_EXITSIZEMOVE => {
            refit(hwnd);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                WS_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let (new_dpi, r) =
                                glass_gfx::fit_dpi_change(new_dpi, r, MODAL_W, st.h_dip);
                            st.dpi = new_dpi;
                            st.x_px = r.left;
                            st.y_px = r.top;
                            st.w_px = (MODAL_W * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (st.h_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            let _ = SetWindowPos(
                                hwnd,
                                HWND_TOPMOST,
                                st.x_px,
                                st.y_px,
                                st.w_px,
                                st.h_px,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                            let _ = st.surface.resize(st.w_px as u32, st.h_px as u32, new_dpi);
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGED => {
            WS_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let mut rc = RECT::default();
                        if GetWindowRect(hwnd, &mut rc).is_ok() {
                            st.x_px = rc.left;
                            st.y_px = rc.top;
                        }
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_APP_WS_SEARCH_DONE => {
            let res = PENDING_CITY_SEARCH.lock().ok().and_then(|mut g| g.take());
            let current_gen = WS_SEARCH_GEN.load(Ordering::SeqCst);
            WS_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let Some((gen, payload)) = res else {
                            return;
                        };
                        if gen != current_gen {
                            return;
                        }
                        st.searching = false;
                        match payload {
                            Ok(list) => {
                                if list.is_empty() {
                                    st.search_error =
                                        Some(st.lang.t("weather.not_found").to_string());
                                } else {
                                    st.search_error = None;
                                }
                                st.search_results = list;
                            }
                            Err(e) => {
                                st.search_results.clear();
                                st.search_error = Some(e);
                            }
                        }
                        let layout = st.layout();
                        let max_s = st.max_scroll(&layout);
                        if max_s > 0.0 {
                            st.scroll_target = max_s;
                            st.kick_anim();
                        }
                        st.render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            WS_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let layout = st.layout();
                        let max_s = st.max_scroll(&layout);
                        if max_s > 0.5 {
                            let step = -(delta as f32 / 120.0) * 44.0;
                            st.scroll_target = (st.scroll_target + step).clamp(0.0, max_s);
                            st.kick_anim();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut move_pos: Option<(i32, i32)> = None;
            WS_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if !st.tracking_mouse {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            st.tracking_mouse = true;
                        }
                        if st.dragging {
                            let mut cur = POINT::default();
                            if GetCursorPos(&mut cur).is_ok() {
                                let nx = st.drag_start_win.x + (cur.x - st.drag_start_cursor.x);
                                let ny = st.drag_start_win.y + (cur.y - st.drag_start_cursor.y);
                                if nx != st.x_px || ny != st.y_px {
                                    st.x_px = nx;
                                    st.y_px = ny;
                                    move_pos = Some((nx, ny));
                                }
                            }
                            return;
                        }
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let next = st.hit_test(x, y);
                        let glint = st.surface.move_pointer(Some((x, y)));
                        if next != st.hovered || glint {
                            st.hovered = next;
                            st.render();
                        }
                    }
                }
            });
            if let Some((nx, ny)) = move_pos {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    nx,
                    ny,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            WS_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.tracking_mouse = false;
                        let glint = st.surface.move_pointer(None);
                        if !st.dragging && (st.hovered.take().is_some() || glint) {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut start_capture = false;
            WS_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let hit = st.hit_test(x, y);
                        if let Some(h) = hit {
                            st.timer_input_focused = h == WsHit::TimerCustomInput;
                            st.weather_input_focused = h == WsHit::WeatherSearchInput;
                            if h == WsHit::TimerCustomInput {
                                st.timer_input_select_all = true;
                            } else {
                                st.timer_input_select_all = false;
                                st.pressed = Some(h);
                                st.press_spring.set_target(st.tokens.motion.press_scale);
                                st.kick_anim();
                            }
                            st.render();
                        } else {
                            // Drag window smoothly from header OR any empty background area
                            st.timer_input_focused = false;
                            st.weather_input_focused = false;
                            let mut cur = POINT::default();
                            let mut wr = RECT::default();
                            let _ = GetCursorPos(&mut cur);
                            let _ = GetWindowRect(hwnd, &mut wr);
                            st.dragging = true;
                            st.drag_start_cursor = cur;
                            st.drag_start_win = POINT {
                                x: wr.left,
                                y: wr.top,
                            };
                            start_capture = true;
                            st.render();
                        }
                    }
                }
            });
            if start_capture {
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut release_cap = false;
            let mut ext_action = 0u8;
            let mut live_snapshot: Option<WidgetInstance> = None;
            WS_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.dragging {
                            st.dragging = false;
                            release_cap = true;
                            // Keep header reachable inside the current monitor's work area
                            let center = POINT {
                                x: st.x_px + st.w_px / 2,
                                y: st.y_px + st.h_px / 2,
                            };
                            let mon = monitor_from_point(center);
                            let min_x = mon.work_rect.left - st.w_px + 96;
                            let max_x = (mon.work_rect.right - 96).max(min_x);
                            let cx = st.x_px.clamp(min_x, max_x);
                            let min_y = mon.work_rect.top;
                            let max_y = (mon.work_rect.bottom - 64).max(min_y);
                            let cy = st.y_px.clamp(min_y, max_y);
                            if cx != st.x_px || cy != st.y_px {
                                st.x_px = cx;
                                st.y_px = cy;
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND_TOPMOST,
                                    cx,
                                    cy,
                                    0,
                                    0,
                                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            }
                            st.render();
                            return;
                        }
                        let pressed = st.pressed.take();
                        st.press_spring.set_target(1.0);
                        st.kick_anim();
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let Some(hit) = st.hit_test(x, y) else {
                            st.render();
                            return;
                        };
                        if pressed.is_some() && pressed != Some(hit) {
                            st.render();
                            return;
                        }
                        let mut mutated = false;
                        match hit {
                            WsHit::DoneBtn => {
                                st.request_close();
                            }
                            WsHit::Size(i) => {
                                if let Some(&sz) = st.inst.kind.supported_sizes().get(i) {
                                    st.inst.size = sz;
                                    mutated = true;
                                }
                            }
                            WsHit::ClockTheme(i) => {
                                st.inst.clock_theme = ClockTheme::ALL[i];
                                mutated = true;
                            }
                            WsHit::ClockMode(i) => {
                                st.inst.clock_mode = [
                                    ClockWidgetMode::Clock,
                                    ClockWidgetMode::Timer,
                                    ClockWidgetMode::Stopwatch,
                                ][i];
                                st.seg_clock_mode.set_target(i as f32);
                                mutated = true;
                            }
                            WsHit::ClockToggleSeconds => {
                                st.inst.clock_show_seconds = !st.inst.clock_show_seconds;
                                st.tog_clock_sec.set_target(if st.inst.clock_show_seconds {
                                    1.0
                                } else {
                                    0.0
                                });
                                mutated = true;
                            }
                            WsHit::ClockFormat(i) => {
                                st.inst.clock_24h_override = match i {
                                    1 => Some(true),
                                    2 => Some(false),
                                    _ => None,
                                };
                                st.seg_clock_format.set_target(i as f32);
                                mutated = true;
                            }
                            WsHit::TimerCustomInput => {
                                st.timer_input_focused = true;
                            }
                            WsHit::TimerStepMinus => {
                                let cur = st.inst.timer_preset_secs;
                                let next = if cur > 60 {
                                    cur.saturating_sub(60)
                                } else {
                                    cur.saturating_sub(10).max(1)
                                };
                                st.inst.timer_preset_secs = next;
                                st.timer_input = format_timer_hms(next);
                                st.timer_input_select_all = false;
                                mutated = true;
                            }
                            WsHit::TimerStepPlus => {
                                let cur = st.inst.timer_preset_secs;
                                let next = (cur.saturating_add(60)).min(86_400);
                                st.inst.timer_preset_secs = next;
                                st.timer_input = format_timer_hms(next);
                                st.timer_input_select_all = false;
                                mutated = true;
                            }
                            WsHit::CalFirstDay(sun) => {
                                st.inst.calendar_sunday_first = sun;
                                st.seg_cal_first_day.set_target(if sun { 1.0 } else { 0.0 });
                                mutated = true;
                            }
                            WsHit::CalHighlightWeekends => {
                                st.inst.calendar_highlight_weekends =
                                    !st.inst.calendar_highlight_weekends;
                                st.tog_cal_weekends.set_target(
                                    if st.inst.calendar_highlight_weekends {
                                        1.0
                                    } else {
                                        0.0
                                    },
                                );
                                mutated = true;
                            }
                            WsHit::WeatherMode(multi) => {
                                st.inst.weather_multi_city = multi;
                                st.seg_weather_mode
                                    .set_target(if multi { 1.0 } else { 0.0 });
                                mutated = true;
                            }
                            WsHit::WeatherUnit(i) => {
                                st.inst.use_fahrenheit = match i {
                                    1 => Some(false),
                                    2 => Some(true),
                                    _ => None,
                                };
                                st.seg_weather_unit.set_target(i as f32);
                                mutated = true;
                            }
                            WsHit::WeatherCityFollowTopBar => {
                                let follow = !st.follows_topbar_city();
                                st.set_follow_topbar_city(follow);
                                mutated = true;
                            }
                            WsHit::WeatherCitySaved(i) => {
                                if let Some(city) = st.weather_cfg.saved_cities.get(i).cloned() {
                                    st.inst.weather_multi_city = false;
                                    st.seg_weather_mode.set_target(0.0);
                                    st.inst.city_override = city.name;
                                    st.inst.weather_lat_override = Some(city.latitude);
                                    st.inst.weather_lon_override = Some(city.longitude);
                                    mutated = true;
                                }
                            }
                            WsHit::WeatherSearchInput => {
                                st.weather_input_focused = true;
                            }
                            WsHit::WeatherSearchBtn => {
                                st.spawn_city_search();
                                return;
                            }
                            WsHit::WeatherSearchResult(i) => {
                                if let Some(loc) = st.search_results.get(i).cloned() {
                                    let saved = SavedWeatherCity {
                                        name: loc.name.clone(),
                                        subtitle: loc.subtitle(),
                                        latitude: loc.latitude,
                                        longitude: loc.longitude,
                                        name_lang: st.lang.code().to_string(),
                                    };
                                    st.weather_cfg.add_or_select_city(saved.clone(), false);
                                    st.added_city = Some(saved);
                                    st.inst.weather_multi_city = false;
                                    st.seg_weather_mode.set_target(0.0);
                                    st.inst.city_override = loc.name;
                                    st.inst.weather_lat_override = Some(loc.latitude);
                                    st.inst.weather_lon_override = Some(loc.longitude);
                                    st.search_query.clear();
                                    st.search_results.clear();
                                    st.search_error = None;
                                    mutated = true;
                                }
                            }
                            WsHit::BatShowPowerMode => {
                                st.inst.battery_show_power_mode = !st.inst.battery_show_power_mode;
                                st.tog_bat_power
                                    .set_target(if st.inst.battery_show_power_mode {
                                        1.0
                                    } else {
                                        0.0
                                    });
                                mutated = true;
                            }
                            WsHit::BatShowTime => {
                                st.inst.battery_show_time = !st.inst.battery_show_time;
                                st.tog_bat_time.set_target(if st.inst.battery_show_time {
                                    1.0
                                } else {
                                    0.0
                                });
                                mutated = true;
                            }
                            WsHit::BatOpenWinSettings => {
                                ext_action = 1;
                                st.request_close();
                            }
                            WsHit::BatOpenControlPanel => {
                                ext_action = 2;
                                st.request_close();
                            }
                            WsHit::NoteAccent(i) => {
                                st.inst.note_accent = NoteAccent::ALL[i];
                                mutated = true;
                            }
                            WsHit::NoteEditAction => {
                                st.follow_up = WidgetSettingsFollowUp::EditNote;
                                st.request_close();
                            }
                            WsHit::PhotoFit(cover) => {
                                st.inst.photo_fit_cover = cover;
                                st.seg_photo_fit.set_target(if cover { 0.0 } else { 1.0 });
                                mutated = true;
                            }
                            WsHit::PhotoInterval(idx) => {
                                if let Some(&mins) = PHOTO_INTERVALS.get(idx) {
                                    st.inst.photo_interval_mins = mins;
                                    st.seg_photo_interval.set_target(idx as f32);
                                    mutated = true;
                                }
                            }
                            WsHit::PhotoPickAction => {
                                st.follow_up = WidgetSettingsFollowUp::PickPhoto;
                                st.request_close();
                            }
                            WsHit::NotifToggleFocus => {
                                st.inst.notif_show_focus = !st.inst.notif_show_focus;
                                st.tog_notif_focus.set_target(if st.inst.notif_show_focus {
                                    1.0
                                } else {
                                    0.0
                                });
                                mutated = true;
                            }
                            WsHit::NotifToggleMedia => {
                                st.inst.notif_show_media = !st.inst.notif_show_media;
                                st.tog_notif_media.set_target(if st.inst.notif_show_media {
                                    1.0
                                } else {
                                    0.0
                                });
                                mutated = true;
                            }
                            WsHit::NotifToggleBattery => {
                                st.inst.notif_show_battery = !st.inst.notif_show_battery;
                                st.tog_notif_bat.set_target(if st.inst.notif_show_battery {
                                    1.0
                                } else {
                                    0.0
                                });
                                mutated = true;
                            }
                            WsHit::NotifToggleWeather => {
                                st.inst.notif_show_weather = !st.inst.notif_show_weather;
                                st.tog_notif_weather
                                    .set_target(if st.inst.notif_show_weather { 1.0 } else { 0.0 });
                                mutated = true;
                            }
                            WsHit::NotifOpenCenter => {
                                ext_action = 3;
                                st.request_close();
                            }
                            WsHit::StackToggleKind(child_kind) => {
                                if let Some(pos) =
                                    st.inst.stack_items.iter().position(|k| *k == child_kind)
                                {
                                    if st.inst.stack_items.len() > 1 {
                                        st.inst.stack_items.remove(pos);
                                        st.inst.stack_index %= st.inst.stack_items.len();
                                        mutated = true;
                                    }
                                } else if st.inst.stack_items.len() < 8 {
                                    st.inst.stack_items.push(child_kind);
                                    mutated = true;
                                }
                            }
                            WsHit::RemoveBtn => {
                                st.follow_up = WidgetSettingsFollowUp::RemoveWidget;
                                st.request_close();
                            }
                        }
                        if mutated {
                            live_snapshot = Some(st.inst.clone());
                            st.kick_anim();
                        }
                        if !st.closed {
                            st.render();
                        }
                    }
                }
            });
            if release_cap {
                let _ = ReleaseCapture();
                refit(hwnd);
            }
            if let Some(inst_snap) = live_snapshot {
                notify_live_change(&inst_snap);
            }
            match ext_action {
                1 => open_battery_settings(),
                2 => open_control_panel_power_options(),
                3 => open_windows_notification_center(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            WS_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.dragging {
                            st.dragging = false;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                if !ch.is_control() {
                    let mut live_snapshot: Option<WidgetInstance> = None;
                    WS_STATE.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                if st.inst.kind == WidgetKind::Clock
                                    && (st.timer_input_focused || ch.is_ascii_digit() || ch == ':')
                                {
                                    let allowed = ch.is_ascii_digit()
                                        || ch == ':'
                                        || ch == '.'
                                        || ch == ','
                                        || ch == ' '
                                        || ch.is_alphabetic();
                                    if allowed {
                                        st.timer_input_focused = true;
                                        if st.timer_input_select_all {
                                            st.timer_input.clear();
                                            st.timer_input_select_all = false;
                                        }
                                        if st.timer_input.chars().count() < 20 {
                                            st.timer_input.push(ch);
                                            if st.apply_timer_input_if_valid() {
                                                live_snapshot = Some(st.inst.clone());
                                            }
                                            st.render();
                                        }
                                    }
                                } else if st.inst.kind == WidgetKind::Weather
                                    && st.search_query.chars().count() < 42
                                {
                                    st.weather_input_focused = true;
                                    st.search_query.push(ch);
                                    st.render();
                                }
                            }
                        }
                    });
                    if let Some(snap) = live_snapshot {
                        notify_live_change(&snap);
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let mut live_snapshot: Option<WidgetInstance> = None;
            WS_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            st.request_close();
                        } else if vk == VK_BACK.0 || vk == VK_DELETE.0 {
                            if st.inst.kind == WidgetKind::Clock && st.timer_input_focused {
                                if st.timer_input_select_all {
                                    st.timer_input.clear();
                                    st.timer_input_select_all = false;
                                } else {
                                    st.timer_input.pop();
                                }
                                if st.apply_timer_input_if_valid() {
                                    live_snapshot = Some(st.inst.clone());
                                }
                                st.render();
                            } else if st.inst.kind == WidgetKind::Weather {
                                st.search_query.pop();
                                st.render();
                            }
                        } else if vk == VK_RETURN.0 {
                            if st.inst.kind == WidgetKind::Weather
                                && !st.search_query.trim().is_empty()
                            {
                                st.spawn_city_search();
                            } else {
                                if st.inst.kind == WidgetKind::Clock
                                    && st.apply_timer_input_if_valid()
                                {
                                    live_snapshot = Some(st.inst.clone());
                                }
                                st.request_close();
                            }
                        }
                    }
                }
            });
            if let Some(snap) = live_snapshot {
                notify_live_change(&snap);
            }
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            WS_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.closed = true;
                        if msg == WM_DESTROY {
                            st.destroyed = true;
                            st.alive.store(false, Ordering::Release);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Opens the native Liquid Glass per-widget Settings inspector modal for the given widget instance.
pub fn show_widget_settings_modal(
    inst: &WidgetInstance,
    weather_cfg: &WeatherConfig,
    lang: UiLang,
    theme: &ThemeConfig,
) -> Option<WidgetSettingsOutcome> {
    show_widget_settings_modal_live(inst, weather_cfg, lang, theme, None)
}

/// Opens the draggable, spring-animated Liquid Glass per-widget Settings inspector modal with
/// optional live desktop widget preview callback.
pub fn show_widget_settings_modal_live(
    inst: &WidgetInstance,
    weather_cfg: &WeatherConfig,
    lang: UiLang,
    theme: &ThemeConfig,
    on_live_change: Option<&mut dyn FnMut(&WidgetInstance)>,
) -> Option<WidgetSettingsOutcome> {
    if WS_OPEN.swap(true, Ordering::SeqCst) {
        return None;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            let taken = WS_STATE.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()));
            if let Some(st) = taken {
                st.alive.store(false, Ordering::Release);
                let hwnd = st.hwnd;
                drop(st);
                unsafe {
                    if IsWindow(hwnd).as_bool() {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
            WS_LIVE_CB.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    *g = None;
                }
            });
            WS_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let mut live_cb_slot = on_live_change;
    let _g = Guard;

    if live_cb_slot.is_some() {
        WS_LIVE_CB.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(ScopedLiveCb::from_slot(&mut live_cb_slot));
            }
        });
    }

    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return None;
        };
        WS_REG.with(|reg| {
            if let Ok(mut r) = reg.try_borrow_mut() {
                if !*r {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(ws_wnd_proc),
                        hInstance: hinst.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellWidgetSettings"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        *r = true;
                    }
                }
            }
        });

        let mut synced_weather = weather_cfg.clone();
        synced_weather.ensure_synced();

        let mon = monitor_from_cursor();
        let dpi = glass_gfx::fit_dpi(mon.dpi, MODAL_W, 360.0, mon.work_rect);
        let work_h_dip =
            ((mon.work_rect.bottom - mon.work_rect.top) as f32 * 96.0 / dpi).max(400.0);
        // The clock's own mode lists the most, so the window fits every mode.
        let mut tallest = inst.clone();
        tallest.clock_mode = ClockWidgetMode::Clock;
        let init_layout = compute_layout(
            &tallest,
            row_height(&DesignTokens::solid_window(theme)),
            synced_weather.saved_cities.len(),
            0,
            false,
            lang.is_rtl(),
        );
        let preview_h = if work_h_dip >= 700.0 { PREVIEW_H } else { 0.0 };
        let desired_h = HEADER_H + preview_h + init_layout.content_h + FOOTER_H;
        let h_dip = desired_h.min((work_h_dip - 36.0).max(360.0));
        let w_px = (MODAL_W * dpi / 96.0).round() as i32;
        let h_px = (h_dip * dpi / 96.0).round() as i32;
        let cx = (mon.work_rect.left + mon.work_rect.right) / 2;
        let cy = (mon.work_rect.top + mon.work_rect.bottom) / 2;
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            cx,
            cy,
            w_px,
            h_px,
            mon.work_rect,
            12,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::CenterInWorkArea,
        );

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellWidgetSettings"),
            w!("Widget Settings"),
            WS_POPUP,
            x_px,
            y_px,
            w_px,
            h_px,
            HWND::default(),
            HMENU::default(),
            hinst,
            None,
        ) else {
            return None;
        };

        // Opaque, like Settings: the preview is the only card on the sheet.
        let tokens = DesignTokens::solid_window(theme);

        glass_gfx::cloak_dialog(hwnd, true);
        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
            let _ = DestroyWindow(hwnd);
            return None;
        };

        let m = tokens.motion;
        let mut open_spring = Spring::new(0.0, m.open_spring);
        open_spring.snap(1.0);
        let press_spring = Spring::new(1.0, m.snappy_spring);

        let _ = SetWindowTextW(hwnd, w!("Widget Settings"));
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);
        let alive = Arc::new(AtomicBool::new(true));

        let mut st = SettingsModalState {
            hwnd,
            surface,
            fonts: None,
            tokens,
            lang,
            dpi,
            h_dip,
            preview_h,
            x_px,
            y_px,
            w_px,
            h_px,
            inst: inst.clone(),
            initial_inst: inst.clone(),
            weather_cfg: synced_weather,
            added_city: None,
            search_query: String::new(),
            search_results: Vec::new(),
            searching: false,
            search_error: None,
            timer_input: format_timer_hms(inst.timer_preset_secs),
            timer_input_focused: false,
            timer_input_select_all: false,
            weather_input_focused: false,
            scroll_y: 0.0,
            scroll_target: 0.0,
            hovered: None,
            pressed: None,
            tracking_mouse: false,
            dragging: false,
            drag_start_cursor: POINT::default(),
            drag_start_win: POINT::default(),
            open_spring,
            press_spring,
            seg_clock_mode: Spring::new(clock_mode_index(inst.clock_mode) as f32, m.snappy_spring),
            seg_clock_format: Spring::new(
                clock_format_index(inst.clock_24h_override) as f32,
                m.snappy_spring,
            ),
            seg_cal_first_day: Spring::new(
                if inst.calendar_sunday_first { 1.0 } else { 0.0 },
                m.snappy_spring,
            ),
            seg_weather_mode: Spring::new(
                if inst.weather_multi_city { 1.0 } else { 0.0 },
                m.snappy_spring,
            ),
            seg_weather_unit: Spring::new(
                weather_unit_index(inst.use_fahrenheit) as f32,
                m.snappy_spring,
            ),
            seg_photo_fit: Spring::new(
                if inst.photo_fit_cover { 0.0 } else { 1.0 },
                m.snappy_spring,
            ),
            seg_photo_interval: Spring::new(
                photo_interval_index(inst.photo_interval_mins) as f32,
                m.snappy_spring,
            ),
            tog_clock_sec: Spring::new(
                if inst.clock_show_seconds { 1.0 } else { 0.0 },
                m.toggle_spring,
            ),
            tog_cal_weekends: Spring::new(
                if inst.calendar_highlight_weekends {
                    1.0
                } else {
                    0.0
                },
                m.toggle_spring,
            ),
            tog_weather_follow: Spring::new(
                if !inst.weather_multi_city
                    && inst.city_override.trim().is_empty()
                    && inst.weather_lat_override.is_none()
                {
                    1.0
                } else {
                    0.0
                },
                m.toggle_spring,
            ),
            weather_picking: false,
            tog_bat_power: Spring::new(
                if inst.battery_show_power_mode {
                    1.0
                } else {
                    0.0
                },
                m.toggle_spring,
            ),
            tog_bat_time: Spring::new(
                if inst.battery_show_time { 1.0 } else { 0.0 },
                m.toggle_spring,
            ),
            tog_notif_focus: Spring::new(
                if inst.notif_show_focus { 1.0 } else { 0.0 },
                m.toggle_spring,
            ),
            tog_notif_media: Spring::new(
                if inst.notif_show_media { 1.0 } else { 0.0 },
                m.toggle_spring,
            ),
            tog_notif_bat: Spring::new(
                if inst.notif_show_battery { 1.0 } else { 0.0 },
                m.toggle_spring,
            ),
            tog_notif_weather: Spring::new(
                if inst.notif_show_weather { 1.0 } else { 0.0 },
                m.toggle_spring,
            ),
            closing: false,
            animating: m.enabled,
            last_frame: Instant::now(),
            follow_up: WidgetSettingsFollowUp::None,
            closed: false,
            destroyed: false,
            alive: Arc::clone(&alive),
        };
        st.render();
        WS_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(st);
            }
        });
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);
        fade(hwnd, true);

        glass_gfx::run_modal_frame_loop(
            || {
                WS_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| (s.closed, s.animating)))
                        .unwrap_or((true, false))
                })
            },
            || {
                WS_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return st.animating && !st.closed;
                        }
                    }
                    false
                })
            },
        );

        alive.store(false, Ordering::Release);
        fade(hwnd, false);
        let (outcome, already_destroyed) = WS_STATE.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
                .map(|s| {
                    let changed = s.inst != s.initial_inst || s.added_city.is_some();
                    (
                        WidgetSettingsOutcome {
                            instance: s.inst,
                            changed,
                            added_city: s.added_city,
                            follow_up: s.follow_up,
                        },
                        s.destroyed,
                    )
                })
                .unwrap_or_else(|| {
                    (
                        WidgetSettingsOutcome {
                            instance: inst.clone(),
                            changed: false,
                            added_city: None,
                            follow_up: WidgetSettingsFollowUp::None,
                        },
                        false,
                    )
                })
        });
        drop(_modal_guard);
        if !already_destroyed && IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();
        Some(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_layout_never_overlaps_controls_or_footer_for_any_widget_kind() {
        let modes = [
            ClockWidgetMode::Clock,
            ClockWidgetMode::Timer,
            ClockWidgetMode::Stopwatch,
        ];
        let cases = WidgetKind::ALL
            .iter()
            .flat_map(|&kind| modes.map(|mode| (kind, mode)));
        for (kind, mode) in cases {
            let mut inst = WidgetInstance::new(1, kind, kind.supported_sizes()[0], 0.0, 0.0);
            inst.clock_mode = mode;
            let layout = compute_layout(&inst, 48.0, 5, 2, true, false);
            assert!(
                layout.content_h >= 6.0,
                "layout height must be positive for {kind:?}"
            );
            for (hit, r) in &layout.body_hits {
                assert!(
                    r.left >= GROUP_X - 0.5 && r.right <= MODAL_W - GROUP_X + 0.5,
                    "{kind:?} {hit:?} horizontal out of bounds"
                );
                assert!(
                    r.top >= 0.0 && r.bottom <= layout.content_h + 0.5,
                    "{kind:?} {hit:?} vertical exceeds content_h"
                );
                assert!(
                    r.right > r.left && r.bottom > r.top,
                    "{kind:?} {hit:?} degenerate rect"
                );
            }
            // Verify pairs of distinct interactive hits do not overlap
            for i in 0..layout.body_hits.len() {
                for j in (i + 1)..layout.body_hits.len() {
                    let (h1, a) = layout.body_hits[i];
                    let (h2, b) = layout.body_hits[j];
                    let overlaps = a.left < b.right - 0.5
                        && a.right > b.left + 0.5
                        && a.top < b.bottom - 0.5
                        && a.bottom > b.top + 0.5;
                    assert!(
                        !overlaps,
                        "overlapping controls in {kind:?}: {h1:?} ({a:?}) vs {h2:?} ({b:?})"
                    );
                }
            }
        }
    }

    #[test]
    fn clean_size_short_name_strips_duplicate_grid_suffix() {
        for &sz in WidgetSize::ALL {
            for lang in [UiLang::En, UiLang::Uk, UiLang::Ru] {
                let short = clean_size_short_name(sz, lang);
                assert!(!short.is_empty());
                assert!(
                    !short.contains(sz.short_grid_label()),
                    "clean_size_short_name should strip duplicate grid label from '{short}'"
                );
            }
        }
    }
}
