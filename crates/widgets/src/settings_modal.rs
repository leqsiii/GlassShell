use crate::gallery::{widget_kind_label, widget_size_label};
use crate::state::{format_timer_hms, parse_timer_duration_secs};
use glass_core::{
    ClockTheme, ClockWidgetMode, NoteAccent, SavedWeatherCity, Spring, ThemeConfig, UiLang,
    WeatherConfig, WidgetInstance, WidgetKind, WidgetSize,
};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, contrasting_text_on, dpi_from_wm_dpichanged,
    draw_inset_group, draw_inset_row_divider, draw_liquid_glass_card,
    draw_segmented_control_animated, draw_specular_rim, draw_toggle, force_foreground_window,
    is_windows_11_or_newer, monitor_from_cursor, monitor_from_point, wait_for_vblank_or_fallback,
    ActiveModalGuard, ControlState, DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow,
    PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign,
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
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetWindowRect,
    IsWindow, LoadCursorW, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW,
    SetCursor, SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, WaitMessage, HMENU,
    HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, MSG, PM_REMOVE,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOW, WM_APP, WM_CAPTURECHANGED,
    WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_SETCURSOR, WM_WINDOWPOSCHANGED, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const MODAL_W: f32 = 464.0;
const HEADER_H: f32 = 58.0;
const FOOTER_H: f32 = 60.0;
const PAD: f32 = 18.0;
const WM_APP_WS_SEARCH_DONE: u32 = WM_APP + 151;
const PHOTO_INTERVALS: [u32; 5] = [0, 5, 15, 30, 60];
const TIMER_PRESETS: [u32; 5] = [60, 300, 600, 1500, 2700];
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
    CloseBtn,
    Size(usize),
    ClockTheme(usize),
    ClockMode(usize),
    ClockToggleSeconds,
    ClockFormat(u8), // 0 Auto, 1 24h, 2 12h
    TimerPreset(u32),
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

enum WsBackdrop {
    Win11(RoundedBlurBackdrop),
    Win10(GlassBackdropWindow),
    None,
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

/// Computed section/card/control geometry for a widget settings window (content space `y >= 0`).
struct WsLayout {
    content_h: f32,
    section_headers: Vec<(D2D_RECT_F, &'static str)>,
    groups: Vec<D2D_RECT_F>,
    dividers: Vec<f32>,
    seg_clock_mode: Option<D2D_RECT_F>,
    seg_clock_format: Option<D2D_RECT_F>,
    seg_cal_first_day: Option<D2D_RECT_F>,
    seg_weather_mode: Option<D2D_RECT_F>,
    seg_weather_unit: Option<D2D_RECT_F>,
    seg_photo_fit: Option<D2D_RECT_F>,
    seg_photo_interval: Option<D2D_RECT_F>,
    weather_search_status_y: Option<f32>,
    body_hits: Vec<(WsHit, D2D_RECT_F)>,
}

struct SettingsModalState {
    hwnd: HWND,
    surface: GfxSurface,
    backdrop: WsBackdrop,
    fonts: Option<WsFonts>,
    tokens: DesignTokens,
    lang: UiLang,
    dpi: f32,
    h_dip: f32,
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

/// Computes the exact unified content layout for any widget kind so controls NEVER overlap
/// each other or the footer, mirroring segmented & split rows cleanly in RTL.
fn compute_layout(
    kind: WidgetKind,
    saved_cities_len: usize,
    search_results_len: usize,
    has_search_status: bool,
    rtl: bool,
) -> WsLayout {
    let inner_w = MODAL_W - PAD * 2.0;
    let gap = 8.0_f32;
    let mut section_headers: Vec<(D2D_RECT_F, &'static str)> = Vec::new();
    let mut groups: Vec<D2D_RECT_F> = Vec::new();
    let mut dividers: Vec<f32> = Vec::new();
    let mut body_hits: Vec<(WsHit, D2D_RECT_F)> = Vec::new();

    let mut seg_clock_mode = None;
    let mut seg_clock_format = None;
    let mut seg_cal_first_day = None;
    let mut seg_weather_mode = None;
    let mut seg_weather_unit = None;
    let mut seg_photo_fit = None;
    let mut seg_photo_interval = None;
    let mut weather_search_status_y = None;

    let mut y = 6.0_f32;

    // 1. Common Size Picker (visual aspect-ratio mini-cards, 2 rows × 3 cols)
    section_headers.push((
        D2D_RECT_F {
            left: PAD + 2.0,
            top: y,
            right: MODAL_W - PAD,
            bottom: y + 18.0,
        },
        "widgets.settings_size",
    ));
    y += 22.0;
    let sz_group_top = y;
    let sz_pad = 8.0_f32;
    let sz_col_w = (inner_w - sz_pad * 2.0 - gap * 2.0) / 3.0;
    let sz_card_h = 52.0_f32;
    for i in 0..WidgetSize::ALL.len() {
        let r = i / 3;
        let c = i % 3;
        let x0 = PAD + sz_pad + c as f32 * (sz_col_w + gap);
        let y0 = y + sz_pad + r as f32 * (sz_card_h + gap);
        body_hits.push((
            WsHit::Size(i),
            D2D_RECT_F {
                left: x0,
                top: y0,
                right: x0 + sz_col_w,
                bottom: y0 + sz_card_h,
            },
        ));
    }
    let sz_group_bottom = sz_group_top + sz_pad * 2.0 + sz_card_h * 2.0 + gap;
    groups.push(D2D_RECT_F {
        left: PAD,
        top: sz_group_top,
        right: MODAL_W - PAD,
        bottom: sz_group_bottom,
    });
    y = sz_group_bottom + 14.0;

    // 2. Kind-specific controls
    match kind {
        WidgetKind::Clock => {
            // Clock Theme (5 visual swatch pills in 2 rows: 3 + 2)
            section_headers.push((
                D2D_RECT_F {
                    left: PAD + 2.0,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 18.0,
                },
                "widgets.settings_clock_theme",
            ));
            y += 22.0;
            let th_group_top = y;
            let th_pad = 8.0_f32;
            let th_w = (inner_w - th_pad * 2.0 - gap * 2.0) / 3.0;
            let th_h = 30.0_f32;
            for i in 0..ClockTheme::ALL.len() {
                let row = i / 3;
                let col = i % 3;
                let x0 = PAD + th_pad + col as f32 * (th_w + gap);
                let y0 = y + th_pad + row as f32 * (th_h + 7.0);
                body_hits.push((
                    WsHit::ClockTheme(i),
                    D2D_RECT_F {
                        left: x0,
                        top: y0,
                        right: x0 + th_w,
                        bottom: y0 + th_h,
                    },
                ));
            }
            let th_group_bottom = th_group_top + th_pad * 2.0 + th_h * 2.0 + 7.0;
            groups.push(D2D_RECT_F {
                left: PAD,
                top: th_group_top,
                right: MODAL_W - PAD,
                bottom: th_group_bottom,
            });
            y = th_group_bottom + 14.0;

            // Mode & Display options group
            section_headers.push((
                D2D_RECT_F {
                    left: PAD + 2.0,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 18.0,
                },
                "widgets.settings_clock_mode",
            ));
            y += 22.0;
            let opt_group_top = y;
            // Mode segmented control
            let mode_r = D2D_RECT_F {
                left: PAD + 8.0,
                top: y + 8.0,
                right: MODAL_W - PAD - 8.0,
                bottom: y + 38.0,
            };
            seg_clock_mode = Some(mode_r);
            for i in 0..3 {
                body_hits.push((WsHit::ClockMode(i), seg_slot_rect(mode_r, i, 3, rtl)));
            }
            y += 46.0;
            dividers.push(y);

            // Show seconds toggle row
            body_hits.push((
                WsHit::ClockToggleSeconds,
                D2D_RECT_F {
                    left: PAD,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 38.0,
                },
            ));
            y += 38.0;
            dividers.push(y);

            // Time format row (label leading, 3-option segmented trailing; mirrored in RTL)
            let fmt_r = if rtl {
                D2D_RECT_F {
                    left: PAD + 8.0,
                    top: y + 6.0,
                    right: PAD + 196.0,
                    bottom: y + 34.0,
                }
            } else {
                D2D_RECT_F {
                    left: MODAL_W - PAD - 196.0,
                    top: y + 6.0,
                    right: MODAL_W - PAD - 8.0,
                    bottom: y + 34.0,
                }
            };
            seg_clock_format = Some(fmt_r);
            for i in 0..3u8 {
                body_hits.push((
                    WsHit::ClockFormat(i),
                    seg_slot_rect(fmt_r, i as usize, 3, rtl),
                ));
            }
            y += 42.0;
            groups.push(D2D_RECT_F {
                left: PAD,
                top: opt_group_top,
                right: MODAL_W - PAD,
                bottom: y,
            });
            y += 14.0;

            // Timer Duration section (5 quick presets + custom direct input & steppers!)
            section_headers.push((
                D2D_RECT_F {
                    left: PAD + 2.0,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 18.0,
                },
                "widgets.settings_timer_duration",
            ));
            y += 22.0;
            let tm_group_top = y;
            let tm_pad = 8.0_f32;
            let pw = (inner_w - tm_pad * 2.0 - 6.0 * 4.0) / 5.0;
            for (i, &secs) in TIMER_PRESETS.iter().enumerate() {
                let x0 = PAD + tm_pad + i as f32 * (pw + 6.0);
                body_hits.push((
                    WsHit::TimerPreset(secs),
                    D2D_RECT_F {
                        left: x0,
                        top: y + tm_pad,
                        right: x0 + pw,
                        bottom: y + tm_pad + 28.0,
                    },
                ));
            }
            let input_y = y + tm_pad + 36.0;
            let step_w = 34.0_f32;
            body_hits.push((
                WsHit::TimerCustomInput,
                D2D_RECT_F {
                    left: PAD + tm_pad,
                    top: input_y,
                    right: MODAL_W - PAD - tm_pad - step_w * 2.0 - 12.0,
                    bottom: input_y + 32.0,
                },
            ));
            body_hits.push((
                WsHit::TimerStepMinus,
                D2D_RECT_F {
                    left: MODAL_W - PAD - tm_pad - step_w * 2.0 - 6.0,
                    top: input_y,
                    right: MODAL_W - PAD - tm_pad - step_w - 6.0,
                    bottom: input_y + 32.0,
                },
            ));
            body_hits.push((
                WsHit::TimerStepPlus,
                D2D_RECT_F {
                    left: MODAL_W - PAD - tm_pad - step_w,
                    top: input_y,
                    right: MODAL_W - PAD - tm_pad,
                    bottom: input_y + 32.0,
                },
            ));
            let tm_group_bottom = input_y + 32.0 + tm_pad;
            groups.push(D2D_RECT_F {
                left: PAD,
                top: tm_group_top,
                right: MODAL_W - PAD,
                bottom: tm_group_bottom,
            });
            y = tm_group_bottom + 12.0;
        }
        WidgetKind::Calendar => {
            section_headers.push((
                D2D_RECT_F {
                    left: PAD + 2.0,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 18.0,
                },
                "widgets.settings_cal_first_day",
            ));
            y += 22.0;
            let grp_top = y;
            let seg_r = D2D_RECT_F {
                left: PAD + 8.0,
                top: y + 8.0,
                right: MODAL_W - PAD - 8.0,
                bottom: y + 38.0,
            };
            seg_cal_first_day = Some(seg_r);
            body_hits.push((WsHit::CalFirstDay(false), seg_slot_rect(seg_r, 0, 2, rtl)));
            body_hits.push((WsHit::CalFirstDay(true), seg_slot_rect(seg_r, 1, 2, rtl)));
            y += 46.0;
            dividers.push(y);
            body_hits.push((
                WsHit::CalHighlightWeekends,
                D2D_RECT_F {
                    left: PAD,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 40.0,
                },
            ));
            y += 40.0;
            groups.push(D2D_RECT_F {
                left: PAD,
                top: grp_top,
                right: MODAL_W - PAD,
                bottom: y,
            });
            y += 12.0;
        }
        WidgetKind::Weather => {
            section_headers.push((
                D2D_RECT_F {
                    left: PAD + 2.0,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 18.0,
                },
                "widgets.settings_weather_mode",
            ));
            y += 22.0;
            let mode_grp_top = y;
            let m_r = D2D_RECT_F {
                left: PAD + 8.0,
                top: y + 8.0,
                right: MODAL_W - PAD - 8.0,
                bottom: y + 38.0,
            };
            seg_weather_mode = Some(m_r);
            body_hits.push((WsHit::WeatherMode(false), seg_slot_rect(m_r, 0, 2, rtl)));
            body_hits.push((WsHit::WeatherMode(true), seg_slot_rect(m_r, 1, 2, rtl)));
            y += 46.0;
            dividers.push(y);

            let u_r = D2D_RECT_F {
                left: PAD + 8.0,
                top: y + 8.0,
                right: MODAL_W - PAD - 8.0,
                bottom: y + 36.0,
            };
            seg_weather_unit = Some(u_r);
            for i in 0..3u8 {
                body_hits.push((
                    WsHit::WeatherUnit(i),
                    seg_slot_rect(u_r, i as usize, 3, rtl),
                ));
            }
            y += 44.0;
            groups.push(D2D_RECT_F {
                left: PAD,
                top: mode_grp_top,
                right: MODAL_W - PAD,
                bottom: y,
            });
            y += 14.0;

            section_headers.push((
                D2D_RECT_F {
                    left: PAD + 2.0,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 18.0,
                },
                "widgets.settings_weather_city",
            ));
            y += 22.0;
            let city_grp_top = y;
            let c_pad = 8.0_f32;
            let cw = (inner_w - c_pad * 2.0 - gap) * 0.5;
            let shown_saved = saved_cities_len.min(5);
            let total_slots = 1 + shown_saved;
            let rows = total_slots.div_ceil(2).max(1);
            body_hits.push((
                WsHit::WeatherCityFollowTopBar,
                D2D_RECT_F {
                    left: PAD + c_pad,
                    top: y + c_pad,
                    right: PAD + c_pad + cw,
                    bottom: y + c_pad + 28.0,
                },
            ));
            for i in 0..shown_saved {
                let slot = i + 1;
                let row = slot / 2;
                let col = slot % 2;
                let x0 = PAD + c_pad + col as f32 * (cw + gap);
                let y0 = y + c_pad + row as f32 * 34.0;
                body_hits.push((
                    WsHit::WeatherCitySaved(i),
                    D2D_RECT_F {
                        left: x0,
                        top: y0,
                        right: x0 + cw,
                        bottom: y0 + 28.0,
                    },
                ));
            }
            y += c_pad + rows as f32 * 34.0 + 4.0;

            // Search input + Find button
            body_hits.push((
                WsHit::WeatherSearchInput,
                D2D_RECT_F {
                    left: PAD + c_pad,
                    top: y,
                    right: MODAL_W - PAD - c_pad - 82.0,
                    bottom: y + 30.0,
                },
            ));
            body_hits.push((
                WsHit::WeatherSearchBtn,
                D2D_RECT_F {
                    left: MODAL_W - PAD - c_pad - 76.0,
                    top: y,
                    right: MODAL_W - PAD - c_pad,
                    bottom: y + 30.0,
                },
            ));
            y += 36.0;

            if has_search_status {
                weather_search_status_y = Some(y);
                y += 22.0;
            }
            let shown_results = search_results_len.min(2);
            for i in 0..shown_results {
                body_hits.push((
                    WsHit::WeatherSearchResult(i),
                    D2D_RECT_F {
                        left: PAD + c_pad,
                        top: y,
                        right: MODAL_W - PAD - c_pad,
                        bottom: y + 26.0,
                    },
                ));
                y += 30.0;
            }
            y += 4.0;
            groups.push(D2D_RECT_F {
                left: PAD,
                top: city_grp_top,
                right: MODAL_W - PAD,
                bottom: y,
            });
            y += 12.0;
        }
        WidgetKind::Battery => {
            let grp_top = y;
            body_hits.push((
                WsHit::BatShowPowerMode,
                D2D_RECT_F {
                    left: PAD,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 40.0,
                },
            ));
            y += 40.0;
            dividers.push(y);
            body_hits.push((
                WsHit::BatShowTime,
                D2D_RECT_F {
                    left: PAD,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 40.0,
                },
            ));
            y += 40.0;
            groups.push(D2D_RECT_F {
                left: PAD,
                top: grp_top,
                right: MODAL_W - PAD,
                bottom: y,
            });
            y += 12.0;
            let half = (inner_w - gap) * 0.5;
            body_hits.push((
                WsHit::BatOpenWinSettings,
                D2D_RECT_F {
                    left: PAD,
                    top: y,
                    right: PAD + half,
                    bottom: y + 34.0,
                },
            ));
            body_hits.push((
                WsHit::BatOpenControlPanel,
                D2D_RECT_F {
                    left: PAD + half + gap,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 34.0,
                },
            ));
            y += 46.0;
        }
        WidgetKind::Notes => {
            section_headers.push((
                D2D_RECT_F {
                    left: PAD + 2.0,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 18.0,
                },
                "widgets.settings_note_accent",
            ));
            y += 22.0;
            let grp_top = y;
            let sw_pad = 10.0_f32;
            let sw_w = (inner_w - sw_pad * 2.0 - gap * 4.0) / 5.0;
            for i in 0..NoteAccent::ALL.len() {
                let x0 = PAD + sw_pad + i as f32 * (sw_w + gap);
                body_hits.push((
                    WsHit::NoteAccent(i),
                    D2D_RECT_F {
                        left: x0,
                        top: y + sw_pad,
                        right: x0 + sw_w,
                        bottom: y + sw_pad + 36.0,
                    },
                ));
            }
            let grp_bottom = grp_top + sw_pad * 2.0 + 36.0;
            groups.push(D2D_RECT_F {
                left: PAD,
                top: grp_top,
                right: MODAL_W - PAD,
                bottom: grp_bottom,
            });
            y = grp_bottom + 12.0;
            body_hits.push((
                WsHit::NoteEditAction,
                D2D_RECT_F {
                    left: PAD,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 36.0,
                },
            ));
            y += 48.0;
        }
        WidgetKind::Photos => {
            section_headers.push((
                D2D_RECT_F {
                    left: PAD + 2.0,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 18.0,
                },
                "widgets.settings_photo_fit",
            ));
            y += 22.0;
            let grp_top = y;
            let fit_r = D2D_RECT_F {
                left: PAD + 8.0,
                top: y + 8.0,
                right: MODAL_W - PAD - 8.0,
                bottom: y + 38.0,
            };
            seg_photo_fit = Some(fit_r);
            body_hits.push((WsHit::PhotoFit(true), seg_slot_rect(fit_r, 0, 2, rtl)));
            body_hits.push((WsHit::PhotoFit(false), seg_slot_rect(fit_r, 1, 2, rtl)));
            y += 46.0;
            groups.push(D2D_RECT_F {
                left: PAD,
                top: grp_top,
                right: MODAL_W - PAD,
                bottom: y,
            });
            y += 14.0;

            section_headers.push((
                D2D_RECT_F {
                    left: PAD + 2.0,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 18.0,
                },
                "widgets.settings_photo_interval",
            ));
            y += 22.0;
            let int_top = y;
            let int_r = D2D_RECT_F {
                left: PAD + 8.0,
                top: y + 8.0,
                right: MODAL_W - PAD - 8.0,
                bottom: y + 38.0,
            };
            seg_photo_interval = Some(int_r);
            for i in 0..PHOTO_INTERVALS.len() {
                body_hits.push((
                    WsHit::PhotoInterval(i),
                    seg_slot_rect(int_r, i, PHOTO_INTERVALS.len(), rtl),
                ));
            }
            y += 46.0;
            groups.push(D2D_RECT_F {
                left: PAD,
                top: int_top,
                right: MODAL_W - PAD,
                bottom: y,
            });
            y += 12.0;
            body_hits.push((
                WsHit::PhotoPickAction,
                D2D_RECT_F {
                    left: PAD,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 36.0,
                },
            ));
            y += 48.0;
        }
        WidgetKind::Notifications => {
            let grp_top = y;
            for (idx, hit) in [
                WsHit::NotifToggleFocus,
                WsHit::NotifToggleMedia,
                WsHit::NotifToggleBattery,
                WsHit::NotifToggleWeather,
            ]
            .into_iter()
            .enumerate()
            {
                if idx > 0 {
                    dividers.push(y);
                }
                body_hits.push((
                    hit,
                    D2D_RECT_F {
                        left: PAD,
                        top: y,
                        right: MODAL_W - PAD,
                        bottom: y + 38.0,
                    },
                ));
                y += 38.0;
            }
            groups.push(D2D_RECT_F {
                left: PAD,
                top: grp_top,
                right: MODAL_W - PAD,
                bottom: y,
            });
            y += 12.0;
            body_hits.push((
                WsHit::NotifOpenCenter,
                D2D_RECT_F {
                    left: PAD,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 36.0,
                },
            ));
            y += 48.0;
        }
        WidgetKind::Stack => {
            section_headers.push((
                D2D_RECT_F {
                    left: PAD + 2.0,
                    top: y,
                    right: MODAL_W - PAD,
                    bottom: y + 18.0,
                },
                "widgets.kind_stack",
            ));
            y += 22.0;
            let st_top = y;
            let sp = 8.0_f32;
            let col_w = (inner_w - sp * 2.0 - gap * 2.0) / 3.0;
            let row_h = 30.0_f32;
            for (i, &child_kind) in STACKABLE_KINDS.iter().enumerate() {
                let row = i / 3;
                let col = i % 3;
                let vis_col = if rtl { 2 - col } else { col };
                let x0 = PAD + sp + vis_col as f32 * (col_w + gap);
                let y0 = y + sp + row as f32 * (row_h + 7.0);
                body_hits.push((
                    WsHit::StackToggleKind(child_kind),
                    D2D_RECT_F {
                        left: x0,
                        top: y0,
                        right: x0 + col_w,
                        bottom: y0 + row_h,
                    },
                ));
            }
            let st_bot = st_top + sp * 2.0 + row_h * 3.0 + 14.0;
            groups.push(D2D_RECT_F {
                left: PAD,
                top: st_top,
                right: MODAL_W - PAD,
                bottom: st_bot,
            });
            y = st_bot + 12.0;
        }
        WidgetKind::Media | WidgetKind::Calculator | WidgetKind::PinnedWindow => {}
    }

    WsLayout {
        content_h: y,
        section_headers,
        groups,
        dividers,
        seg_clock_mode,
        seg_clock_format,
        seg_cal_first_day,
        seg_weather_mode,
        seg_weather_unit,
        seg_photo_fit,
        seg_photo_interval,
        weather_search_status_y,
        body_hits,
    }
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
                    .create_font_ex(15.5, FontWeight::Bold, TextAlign::Leading, rtl)
                    .ok()?,
                h_sub: self
                    .surface
                    .create_font_ex(11.0, FontWeight::Medium, TextAlign::Leading, rtl)
                    .ok()?,
                sec: self
                    .surface
                    .create_font_ex(11.2, FontWeight::SemiBold, TextAlign::Leading, rtl)
                    .ok()?,
                body: self
                    .surface
                    .create_font_ex(12.4, FontWeight::Medium, TextAlign::Leading, rtl)
                    .ok()?,
                ctr: self
                    .surface
                    .create_font_ex(11.5, FontWeight::Medium, TextAlign::Center, rtl)
                    .ok()?,
                ctr_bold: self
                    .surface
                    .create_font_ex(11.8, FontWeight::SemiBold, TextAlign::Center, rtl)
                    .ok()?,
                micro: self
                    .surface
                    .create_font_ex(10.0, FontWeight::SemiBold, TextAlign::Center, rtl)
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
            self.inst.kind,
            self.weather_cfg.saved_cities.len(),
            self.search_results.len(),
            self.searching || self.search_error.is_some(),
            self.lang.is_rtl(),
        )
    }

    fn viewport_h(&self) -> f32 {
        (self.h_dip - HEADER_H - FOOTER_H).max(80.0)
    }

    fn max_scroll(&self, layout: &WsLayout) -> f32 {
        (layout.content_h - self.viewport_h()).max(0.0)
    }

    fn close_btn_rect(&self) -> D2D_RECT_F {
        if self.lang.is_rtl() {
            D2D_RECT_F {
                left: PAD,
                top: 16.0,
                right: PAD + 26.0,
                bottom: 42.0,
            }
        } else {
            D2D_RECT_F {
                left: MODAL_W - PAD - 26.0,
                top: 16.0,
                right: MODAL_W - PAD,
                bottom: 42.0,
            }
        }
    }

    fn footer_rects(&self) -> (D2D_RECT_F, D2D_RECT_F) {
        let fy = self.h_dip - FOOTER_H + 14.0;
        let remove_r = D2D_RECT_F {
            left: PAD,
            top: fy,
            right: PAD + 158.0,
            bottom: fy + 34.0,
        };
        let done_r = D2D_RECT_F {
            left: MODAL_W - PAD - 116.0,
            top: fy,
            right: MODAL_W - PAD,
            bottom: fy + 34.0,
        };
        if self.lang.is_rtl() {
            (
                D2D_RECT_F {
                    left: MODAL_W - PAD - 158.0,
                    top: fy,
                    right: MODAL_W - PAD,
                    bottom: fy + 34.0,
                },
                D2D_RECT_F {
                    left: PAD,
                    top: fy,
                    right: PAD + 116.0,
                    bottom: fy + 34.0,
                },
            )
        } else {
            (remove_r, done_r)
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<WsHit> {
        if contains(self.close_btn_rect(), x, y) {
            return Some(WsHit::CloseBtn);
        }
        let (remove_r, done_r) = self.footer_rects();
        if contains(remove_r, x, y) {
            return Some(WsHit::RemoveBtn);
        }
        if contains(done_r, x, y) {
            return Some(WsHit::DoneBtn);
        }
        if y >= HEADER_H && y <= self.h_dip - FOOTER_H {
            let cy = y - HEADER_H + self.scroll_y;
            let layout = self.layout();
            for (hit, r) in layout.body_hits {
                if contains(r, x, cy) {
                    return Some(hit);
                }
            }
        }
        None
    }

    fn sync_backdrop(&mut self, visible: bool) {
        let rad_px = (self.tokens.radius_window * self.dpi / 96.0).round();
        match &mut self.backdrop {
            WsBackdrop::Win11(rb) => {
                if visible {
                    rb.update_pill(0.0, 0.0, self.w_px as f32, self.h_px as f32, rad_px);
                } else {
                    rb.set_visible(false);
                }
            }
            WsBackdrop::Win10(bd) => {
                if visible {
                    bd.sync_pair_rounded(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.x_px,
                        self.y_px,
                        self.w_px,
                        self.h_px,
                        rad_px as i32,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        self.tokens.effects.blur_enabled,
                    );
                } else {
                    bd.hide();
                }
            }
            WsBackdrop::None => {}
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
        self.pressed = None;
        if !self.tokens.motion.enabled {
            self.closed = true;
            self.animating = false;
            self.sync_backdrop(false);
            return;
        }
        self.open_spring.config = self.tokens.motion.close_spring;
        self.open_spring.set_target(0.0);
        self.kick_anim();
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
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.025);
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
            self.sync_backdrop(false);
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
        let close_r = self.close_btn_rect();
        let (remove_r, done_r) = self.footer_rects();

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

            let full = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: MODAL_W - 0.5,
                bottom: self.h_dip - 0.5,
            };
            draw_liquid_glass_card(
                &self.surface,
                full,
                t.radius_window,
                &t,
                self.dragging,
                false,
                open_t,
            );
            // Adaptive frost scrim so text & headers stay crisp over bright/vivid wallpapers
            let scrim_col = if t.dark {
                D2D1_COLOR_F {
                    r: 0.07,
                    g: 0.08,
                    b: 0.12,
                    a: 0.48 * open_t,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.97,
                    g: 0.98,
                    b: 1.0,
                    a: 0.54 * open_t,
                }
            };
            if let Ok(scrim_b) = self.surface.get_or_create_brush(scrim_col) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: full,
                        radiusX: t.radius_window,
                        radiusY: t.radius_window,
                    },
                    &scrim_b,
                );
            }
            if self.dragging {
                if let Ok(ab) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.accent, 0.72 * open_t))
                {
                    ctx.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: 1.0,
                                top: 1.0,
                                right: MODAL_W - 1.0,
                                bottom: self.h_dip - 1.0,
                            },
                            radiusX: t.radius_window,
                            radiusY: t.radius_window,
                        },
                        &ab,
                        1.5,
                        None,
                    );
                }
            } else {
                draw_specular_rim(&self.surface, full, t.radius_window, &t, 0.92 * open_t);
            }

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

            let draw_pill = |raw_r: D2D_RECT_F,
                             label: &str,
                             active: bool,
                             hov: bool,
                             pressed: bool,
                             danger: bool| {
                let r = if pressed {
                    scale_rect(raw_r, press_scale)
                } else {
                    raw_r
                };
                let rad = ((r.bottom - r.top) * 0.5).min(10.0);
                let col = if danger {
                    if hov {
                        D2D1_COLOR_F {
                            r: t.danger.r,
                            g: t.danger.g,
                            b: t.danger.b,
                            a: 0.34 * open_t,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: t.danger.r,
                            g: t.danger.g,
                            b: t.danger.b,
                            a: 0.20 * open_t,
                        }
                    }
                } else if active {
                    color_with_alpha(if hov { t.accent_hover } else { t.accent }, 0.95 * open_t)
                } else if hov {
                    color_with_alpha(t.surface_hover, 0.95 * open_t)
                } else {
                    color_with_alpha(t.pill_glass_bg, 0.88 * open_t)
                };
                if let Ok(bb) = self.surface.get_or_create_brush(col) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: r,
                            radiusX: rad,
                            radiusY: rad,
                        },
                        &bb,
                    );
                }
                if danger {
                    if let Ok(db) = self
                        .surface
                        .get_or_create_brush(color_with_alpha(t.danger, 0.52 * open_t))
                    {
                        ctx.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: r,
                                radiusX: rad,
                                radiusY: rad,
                            },
                            &db,
                            1.0,
                            None,
                        );
                    }
                } else {
                    draw_specular_rim(&self.surface, r, rad, &t, 0.65 * open_t);
                }
                let txt_col = if danger {
                    if t.dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 0.54,
                            b: 0.54,
                            a: open_t,
                        }
                    } else {
                        color_with_alpha(t.danger, open_t)
                    }
                } else if active {
                    color_with_alpha(contrasting_text_on(t.accent), open_t)
                } else {
                    color_with_alpha(t.text, 0.96 * open_t)
                };
                draw_txt(
                    label,
                    if active || danger {
                        &fonts.ctr_bold
                    } else {
                        &fonts.ctr
                    },
                    r,
                    txt_col,
                );
            };

            let draw_toggle_row =
                |r: D2D_RECT_F, label: &str, prog: f32, hov: bool, pressed: bool| {
                    if hov {
                        if let Ok(hb) = self
                            .surface
                            .get_or_create_brush(color_with_alpha(t.surface_hover, 0.52 * open_t))
                        {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: r.left + 4.0,
                                        top: r.top + 3.0,
                                        right: r.right - 4.0,
                                        bottom: r.bottom - 3.0,
                                    },
                                    radiusX: 8.0,
                                    radiusY: 8.0,
                                },
                                &hb,
                            );
                        }
                    }
                    let (lbl_r, sw_r) = if rtl {
                        (
                            D2D_RECT_F {
                                left: r.left + 56.0,
                                top: r.top + 9.0,
                                right: r.right - 12.0,
                                bottom: r.bottom - 6.0,
                            },
                            D2D_RECT_F {
                                left: r.left + 12.0,
                                top: (r.top + r.bottom) * 0.5 - 10.0,
                                right: r.left + 50.0,
                                bottom: (r.top + r.bottom) * 0.5 + 10.0,
                            },
                        )
                    } else {
                        (
                            D2D_RECT_F {
                                left: r.left + 12.0,
                                top: r.top + 9.0,
                                right: r.right - 56.0,
                                bottom: r.bottom - 6.0,
                            },
                            D2D_RECT_F {
                                left: r.right - 50.0,
                                top: (r.top + r.bottom) * 0.5 - 10.0,
                                right: r.right - 12.0,
                                bottom: (r.top + r.bottom) * 0.5 + 10.0,
                            },
                        )
                    };
                    draw_txt(label, &fonts.body, lbl_r, color_with_alpha(t.text, open_t));
                    draw_toggle(
                        &self.surface,
                        sw_r,
                        prog,
                        ControlState {
                            hovered: hov,
                            pressed,
                            focused: false,
                            disabled: false,
                        },
                        &t,
                        open_t,
                    );
                };

            // =================================================================
            // HEADER (Draggable titlebar + subtle drag grabber + close button)
            // =================================================================
            if let Ok(gb) = self
                .surface
                .get_or_create_brush(color_with_alpha(t.text_secondary, 0.42 * open_t))
            {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: MODAL_W * 0.5 - 20.0,
                            top: 7.0,
                            right: MODAL_W * 0.5 + 20.0,
                            bottom: 10.5,
                        },
                        radiusX: 1.75,
                        radiusY: 1.75,
                    },
                    &gb,
                );
            }
            let title_left = if rtl { PAD + 34.0 } else { PAD };
            let title_right = if rtl {
                MODAL_W - PAD
            } else {
                MODAL_W - PAD - 34.0
            };
            draw_txt(
                widget_kind_label(self.inst.kind, self.lang),
                &fonts.h1,
                D2D_RECT_F {
                    left: title_left,
                    top: 15.0,
                    right: title_right,
                    bottom: 35.0,
                },
                color_with_alpha(t.text, open_t),
            );
            draw_txt(
                self.lang.t("widgets.settings_title"),
                &fonts.h_sub,
                D2D_RECT_F {
                    left: title_left,
                    top: 35.0,
                    right: title_right,
                    bottom: 51.0,
                },
                color_with_alpha(t.text_secondary, 0.90 * open_t),
            );

            // Top-right circular glass close button (×)
            {
                let hov = self.hovered == Some(WsHit::CloseBtn);
                let pr = self.pressed == Some(WsHit::CloseBtn);
                let cr = if pr {
                    scale_rect(close_r, press_scale)
                } else {
                    close_r
                };
                let bg = if hov {
                    color_with_alpha(t.surface_hover, 0.96 * open_t)
                } else {
                    color_with_alpha(t.pill_glass_bg, 0.78 * open_t)
                };
                if let Ok(b) = self.surface.get_or_create_brush(bg) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: cr,
                            radiusX: 13.0,
                            radiusY: 13.0,
                        },
                        &b,
                    );
                }
                draw_specular_rim(&self.surface, cr, 13.0, &t, 0.60 * open_t);
                let x_cx = (cr.left + cr.right) * 0.5;
                let x_cy = (cr.top + cr.bottom) * 0.5;
                if let Ok(xb) = self.surface.get_or_create_brush(color_with_alpha(
                    if hov { t.text } else { t.text_secondary },
                    open_t,
                )) {
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: x_cx - 4.2,
                            y: x_cy - 4.2,
                        },
                        D2D_POINT_2F {
                            x: x_cx + 4.2,
                            y: x_cy + 4.2,
                        },
                        &xb,
                        1.5,
                        None,
                    );
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: x_cx + 4.2,
                            y: x_cy - 4.2,
                        },
                        D2D_POINT_2F {
                            x: x_cx - 4.2,
                            y: x_cy + 4.2,
                        },
                        &xb,
                        1.5,
                        None,
                    );
                }
            }

            // Header divider
            if let Ok(hb) = self
                .surface
                .get_or_create_brush(color_with_alpha(t.hairline_divider, 0.95 * open_t))
            {
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: PAD,
                        y: HEADER_H - 1.0,
                    },
                    D2D_POINT_2F {
                        x: MODAL_W - PAD,
                        y: HEADER_H - 1.0,
                    },
                    &hb,
                    1.0,
                    None,
                );
            }

            // =================================================================
            // SCROLLABLE BODY CONTENT (Clipped strictly between Header & Footer)
            // =================================================================
            let clip_r = D2D_RECT_F {
                left: 0.0,
                top: HEADER_H,
                right: MODAL_W,
                bottom: self.h_dip - FOOTER_H,
            };
            ctx.PushAxisAlignedClip(&clip_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let body_mat = Matrix3x2::translation(0.0, HEADER_H - self.scroll_y) * root_mat;
            ctx.SetTransform(&body_mat);

            // Inset glass group backgrounds
            for gr in &layout.groups {
                draw_inset_group(&self.surface, *gr, &t, open_t);
            }
            for &dy in &layout.dividers {
                draw_inset_row_divider(
                    &self.surface,
                    PAD + 12.0,
                    MODAL_W - PAD - 12.0,
                    dy,
                    &t,
                    open_t,
                );
            }

            // Crisp high-contrast section headers
            let sec_col = color_with_alpha(t.text, 0.80 * open_t);
            for (r, key) in &layout.section_headers {
                draw_txt(self.lang.t(key), &fonts.sec, *r, sec_col);
            }

            // Segmented controls (spring-animated sliding glass pills!)
            if let Some(r) = layout.seg_clock_mode {
                let labels = [
                    self.lang.t("widgets.clock_tab_clock"),
                    self.lang.t("widgets.clock_tab_timer"),
                    self.lang.t("widgets.clock_tab_sw"),
                ];
                let hov = match self.hovered {
                    Some(WsHit::ClockMode(i)) => Some(i),
                    _ => None,
                };
                draw_segmented_control_animated(
                    &self.surface,
                    r,
                    &labels,
                    clock_mode_index(self.inst.clock_mode),
                    Some(self.seg_clock_mode.value),
                    hov,
                    false,
                    &t,
                    open_t,
                    rtl,
                );
            }
            if let Some(r) = layout.seg_clock_format {
                // Row label on leading side (mirrored cleanly in RTL)
                let lbl_r = if rtl {
                    D2D_RECT_F {
                        left: r.right + 8.0,
                        top: r.top + 4.0,
                        right: MODAL_W - PAD - 12.0,
                        bottom: r.bottom,
                    }
                } else {
                    D2D_RECT_F {
                        left: PAD + 12.0,
                        top: r.top + 4.0,
                        right: r.left - 8.0,
                        bottom: r.bottom,
                    }
                };
                draw_txt(
                    self.lang.t("widgets.settings_clock_format"),
                    &fonts.body,
                    lbl_r,
                    color_with_alpha(t.text, open_t),
                );
                let labels = [self.lang.t("common.auto"), "24h", "12h"];
                let hov = match self.hovered {
                    Some(WsHit::ClockFormat(i)) => Some(i as usize),
                    _ => None,
                };
                draw_segmented_control_animated(
                    &self.surface,
                    r,
                    &labels,
                    clock_format_index(self.inst.clock_24h_override),
                    Some(self.seg_clock_format.value),
                    hov,
                    false,
                    &t,
                    open_t,
                    rtl,
                );
            }
            if let Some(r) = layout.seg_cal_first_day {
                let labels = [
                    self.lang.t("widgets.settings_cal_monday"),
                    self.lang.t("widgets.settings_cal_sunday"),
                ];
                let hov = match self.hovered {
                    Some(WsHit::CalFirstDay(sun)) => Some(if sun { 1 } else { 0 }),
                    _ => None,
                };
                draw_segmented_control_animated(
                    &self.surface,
                    r,
                    &labels,
                    if self.inst.calendar_sunday_first {
                        1
                    } else {
                        0
                    },
                    Some(self.seg_cal_first_day.value),
                    hov,
                    false,
                    &t,
                    open_t,
                    rtl,
                );
            }
            if let Some(r) = layout.seg_weather_mode {
                let labels = [
                    self.lang.t("widgets.weather_mode_single"),
                    self.lang.t("widgets.weather_mode_multi"),
                ];
                let hov = match self.hovered {
                    Some(WsHit::WeatherMode(m)) => Some(if m { 1 } else { 0 }),
                    _ => None,
                };
                draw_segmented_control_animated(
                    &self.surface,
                    r,
                    &labels,
                    if self.inst.weather_multi_city { 1 } else { 0 },
                    Some(self.seg_weather_mode.value),
                    hov,
                    false,
                    &t,
                    open_t,
                    rtl,
                );
            }
            if let Some(r) = layout.seg_weather_unit {
                let labels = [self.lang.t("common.auto"), "°C", "°F"];
                let hov = match self.hovered {
                    Some(WsHit::WeatherUnit(i)) => Some(i as usize),
                    _ => None,
                };
                draw_segmented_control_animated(
                    &self.surface,
                    r,
                    &labels,
                    weather_unit_index(self.inst.use_fahrenheit),
                    Some(self.seg_weather_unit.value),
                    hov,
                    false,
                    &t,
                    open_t,
                    rtl,
                );
            }
            if let Some(r) = layout.seg_photo_fit {
                let labels = [
                    self.lang.t("widgets.settings_photo_cover"),
                    self.lang.t("widgets.settings_photo_contain"),
                ];
                let hov = match self.hovered {
                    Some(WsHit::PhotoFit(c)) => Some(if c { 0 } else { 1 }),
                    _ => None,
                };
                draw_segmented_control_animated(
                    &self.surface,
                    r,
                    &labels,
                    if self.inst.photo_fit_cover { 0 } else { 1 },
                    Some(self.seg_photo_fit.value),
                    hov,
                    false,
                    &t,
                    open_t,
                    rtl,
                );
            }
            if let Some(r) = layout.seg_photo_interval {
                let off = self.lang.t("common.off");
                let labels = [off, "5m", "15m", "30m", "60m"];
                let hov = match self.hovered {
                    Some(WsHit::PhotoInterval(i)) => Some(i),
                    _ => None,
                };
                draw_segmented_control_animated(
                    &self.surface,
                    r,
                    &labels,
                    photo_interval_index(self.inst.photo_interval_mins),
                    Some(self.seg_photo_interval.value),
                    hov,
                    false,
                    &t,
                    open_t,
                    rtl,
                );
            }

            // Weather search status text (if any)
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
                        left: PAD + 10.0,
                        top: sy,
                        right: MODAL_W - PAD - 10.0,
                        bottom: sy + 18.0,
                    },
                    color_with_alpha(t.text_secondary, open_t),
                );
            }

            // Render remaining individual body controls
            for (hit, raw_r) in &layout.body_hits {
                let hov = self.hovered == Some(*hit);
                let pr = self.pressed == Some(*hit);
                match *hit {
                    WsHit::Size(i) => {
                        let sz = WidgetSize::ALL[i];
                        let active = self.inst.size == sz;
                        let r = if pr {
                            scale_rect(*raw_r, press_scale)
                        } else {
                            *raw_r
                        };
                        let bg = if active {
                            color_with_alpha(
                                if hov { t.accent_hover } else { t.accent },
                                0.94 * open_t,
                            )
                        } else if hov {
                            color_with_alpha(t.surface_hover, 0.95 * open_t)
                        } else {
                            color_with_alpha(t.pill_glass_bg, 0.86 * open_t)
                        };
                        if let Ok(b) = self.surface.get_or_create_brush(bg) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: r,
                                    radiusX: 10.0,
                                    radiusY: 10.0,
                                },
                                &b,
                            );
                        }
                        draw_specular_rim(&self.surface, r, 10.0, &t, 0.65 * open_t);

                        let fg = if active {
                            color_with_alpha(contrasting_text_on(t.accent), open_t)
                        } else {
                            color_with_alpha(t.text, 0.95 * open_t)
                        };
                        let fg_soft =
                            color_with_alpha(fg, if active { 0.85 } else { 0.68 } * open_t);

                        // Miniature proportional aspect-ratio icon at top-center of card
                        let (gw, gh) = match sz {
                            WidgetSize::Mini => (11.0_f32, 11.0_f32),
                            WidgetSize::Small => (15.0, 15.0),
                            WidgetSize::MediumHorizontal => (24.0, 13.0),
                            WidgetSize::MediumVertical => (11.0, 19.0),
                            WidgetSize::Large => (20.0, 18.0),
                            WidgetSize::ExtraLarge => (28.0, 18.0),
                        };
                        let icx = (r.left + r.right) * 0.5;
                        let icy = r.top + 15.5;
                        let icon_r = D2D_RECT_F {
                            left: icx - gw * 0.5,
                            top: icy - gh * 0.5,
                            right: icx + gw * 0.5,
                            bottom: icy + gh * 0.5,
                        };
                        if let Ok(ib) = self
                            .surface
                            .get_or_create_brush(color_with_alpha(fg, 0.24 * open_t))
                        {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: icon_r,
                                    radiusX: 3.0,
                                    radiusY: 3.0,
                                },
                                &ib,
                            );
                        }
                        if let Ok(ob) = self.surface.get_or_create_brush(fg_soft) {
                            ctx.DrawRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: icon_r,
                                    radiusX: 3.0,
                                    radiusY: 3.0,
                                },
                                &ob,
                                1.2,
                                None,
                            );
                        }

                        // Clean name + crisp grid badge (zero duplication!)
                        let short_name = clean_size_short_name(sz, self.lang);
                        let label = format!("{short_name} · {}", sz.short_grid_label());
                        draw_txt(
                            &label,
                            &fonts.micro,
                            D2D_RECT_F {
                                left: r.left + 4.0,
                                top: r.bottom - 20.0,
                                right: r.right - 4.0,
                                bottom: r.bottom - 4.0,
                            },
                            fg,
                        );
                    }
                    WsHit::ClockTheme(i) => {
                        let th = ClockTheme::ALL[i];
                        let active = self.inst.clock_theme == th;
                        let r = if pr {
                            scale_rect(*raw_r, press_scale)
                        } else {
                            *raw_r
                        };
                        let bg = if active {
                            color_with_alpha(
                                if hov { t.accent_hover } else { t.accent },
                                0.94 * open_t,
                            )
                        } else if hov {
                            color_with_alpha(t.surface_hover, 0.95 * open_t)
                        } else {
                            color_with_alpha(t.pill_glass_bg, 0.86 * open_t)
                        };
                        if let Ok(b) = self.surface.get_or_create_brush(bg) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: r,
                                    radiusX: 9.0,
                                    radiusY: 9.0,
                                },
                                &b,
                            );
                        }
                        draw_specular_rim(&self.surface, r, 9.0, &t, 0.62 * open_t);
                        // Miniature live theme swatch dot on the leading side
                        let (sw_bg, sw_dot) = clock_theme_swatch(th, t.dark);
                        let sw_cx = if rtl { r.right - 13.0 } else { r.left + 13.0 };
                        let sw_cy = (r.top + r.bottom) * 0.5;
                        if let Ok(sb) = self
                            .surface
                            .get_or_create_brush(color_with_alpha(sw_bg, open_t))
                        {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: sw_cx, y: sw_cy },
                                    radiusX: 6.0,
                                    radiusY: 6.0,
                                },
                                &sb,
                            );
                        }
                        if let Ok(db) = self
                            .surface
                            .get_or_create_brush(color_with_alpha(sw_dot, open_t))
                        {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: sw_cx, y: sw_cy },
                                    radiusX: 2.3,
                                    radiusY: 2.3,
                                },
                                &db,
                            );
                        }
                        let txt_col = if active {
                            color_with_alpha(contrasting_text_on(t.accent), open_t)
                        } else {
                            color_with_alpha(t.text, 0.95 * open_t)
                        };
                        let tr = if rtl {
                            D2D_RECT_F {
                                left: r.left + 4.0,
                                top: r.top,
                                right: r.right - 22.0,
                                bottom: r.bottom,
                            }
                        } else {
                            D2D_RECT_F {
                                left: r.left + 22.0,
                                top: r.top,
                                right: r.right - 4.0,
                                bottom: r.bottom,
                            }
                        };
                        draw_txt(
                            clock_theme_label(th, self.lang),
                            if active { &fonts.ctr_bold } else { &fonts.ctr },
                            tr,
                            txt_col,
                        );
                    }
                    WsHit::ClockToggleSeconds => {
                        draw_toggle_row(
                            *raw_r,
                            self.lang.t("widgets.settings_clock_seconds"),
                            self.tog_clock_sec.value,
                            hov,
                            pr,
                        );
                    }
                    WsHit::TimerPreset(secs) => {
                        let lbl = format!("{}m", secs / 60);
                        draw_pill(
                            *raw_r,
                            &lbl,
                            self.inst.timer_preset_secs == secs,
                            hov,
                            pr,
                            false,
                        );
                    }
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
                                    radiusX: 9.0,
                                    radiusY: 9.0,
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
                                    radiusX: 9.0,
                                    radiusY: 9.0,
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
                            if let Ok(sb) = self
                                .surface
                                .get_or_create_brush(color_with_alpha(t.accent, 0.28 * open_t))
                            {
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
                        if let Some(secs) = parsed {
                            let badge = D2D_RECT_F {
                                left: r.right - 68.0,
                                top: r.top + 5.0,
                                right: r.right - 6.0,
                                bottom: r.bottom - 5.0,
                            };
                            if let Ok(bg) = self
                                .surface
                                .get_or_create_brush(color_with_alpha(t.accent, 0.22 * open_t))
                            {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: badge,
                                        radiusX: 6.0,
                                        radiusY: 6.0,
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
                    WsHit::TimerStepMinus => {
                        draw_pill(*raw_r, "−1m", false, hov, pr, false);
                    }
                    WsHit::TimerStepPlus => {
                        draw_pill(*raw_r, "+1m", false, hov, pr, false);
                    }
                    WsHit::CalHighlightWeekends => {
                        draw_toggle_row(
                            *raw_r,
                            self.lang.t("widgets.settings_cal_weekends"),
                            self.tog_cal_weekends.value,
                            hov,
                            pr,
                        );
                    }
                    WsHit::WeatherCityFollowTopBar => {
                        let active = !self.inst.weather_multi_city
                            && self.inst.city_override.trim().is_empty();
                        draw_pill(
                            *raw_r,
                            self.lang.t("widgets.weather_follow_topbar"),
                            active,
                            hov,
                            pr,
                            false,
                        );
                    }
                    WsHit::WeatherCitySaved(i) => {
                        if let Some(city) = self.weather_cfg.saved_cities.get(i) {
                            let active = !self.inst.weather_multi_city
                                && self.inst.weather_lat_override.is_some()
                                && city.matches_coords(
                                    self.inst.weather_lat_override.unwrap_or(0.0),
                                    self.inst.weather_lon_override.unwrap_or(0.0),
                                );
                            draw_pill(*raw_r, &city.name, active, hov, pr, false);
                        }
                    }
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
                                    radiusX: 9.0,
                                    radiusY: 9.0,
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
                                    radiusX: 9.0,
                                    radiusY: 9.0,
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
                        draw_pill(*raw_r, self.lang.t("weather.find"), true, hov, pr, false);
                    }
                    WsHit::WeatherSearchResult(i) => {
                        if let Some(loc) = self.search_results.get(i) {
                            draw_pill(*raw_r, &loc.display_label(), false, hov, pr, false);
                        }
                    }
                    WsHit::BatShowPowerMode => {
                        draw_toggle_row(
                            *raw_r,
                            self.lang.t("widgets.bat_power_mode"),
                            self.tog_bat_power.value,
                            hov,
                            pr,
                        );
                    }
                    WsHit::BatShowTime => {
                        draw_toggle_row(
                            *raw_r,
                            self.lang.t("widgets.settings_bat_time"),
                            self.tog_bat_time.value,
                            hov,
                            pr,
                        );
                    }
                    WsHit::BatOpenWinSettings => {
                        draw_pill(
                            *raw_r,
                            self.lang.t("bat.open_win_settings"),
                            false,
                            hov,
                            pr,
                            false,
                        );
                    }
                    WsHit::BatOpenControlPanel => {
                        draw_pill(
                            *raw_r,
                            self.lang.t("bat.open_power_options"),
                            false,
                            hov,
                            pr,
                            false,
                        );
                    }
                    WsHit::NoteAccent(i) => {
                        let acc = NoteAccent::ALL[i];
                        let sel = self.inst.note_accent == acc;
                        let r = if pr {
                            scale_rect(*raw_r, press_scale)
                        } else if hov && !sel {
                            scale_rect(*raw_r, 1.03)
                        } else {
                            *raw_r
                        };
                        let col = note_accent_color(acc);
                        if let Ok(cb) = self.surface.get_or_create_brush(color_with_alpha(
                            col,
                            if sel { 0.96 } else { 0.72 } * open_t,
                        )) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: r,
                                    radiusX: 10.0,
                                    radiusY: 10.0,
                                },
                                &cb,
                            );
                        }
                        if sel {
                            if let Ok(ob) = self
                                .surface
                                .get_or_create_brush(color_with_alpha(t.text, open_t))
                            {
                                ctx.DrawRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: r,
                                        radiusX: 10.0,
                                        radiusY: 10.0,
                                    },
                                    &ob,
                                    2.0,
                                    None,
                                );
                            }
                            draw_txt(
                                "✓",
                                &fonts.ctr_bold,
                                r,
                                color_with_alpha(contrasting_text_on(col), open_t),
                            );
                        }
                    }
                    WsHit::NoteEditAction => {
                        draw_pill(
                            *raw_r,
                            self.lang.t("widgets.notes_edit"),
                            true,
                            hov,
                            pr,
                            false,
                        );
                    }
                    WsHit::PhotoPickAction => {
                        draw_pill(
                            *raw_r,
                            self.lang.t("widgets.photos_pick"),
                            true,
                            hov,
                            pr,
                            false,
                        );
                    }
                    WsHit::NotifToggleFocus => {
                        draw_toggle_row(
                            *raw_r,
                            self.lang.t("cc.focus_dnd"),
                            self.tog_notif_focus.value,
                            hov,
                            pr,
                        );
                    }
                    WsHit::NotifToggleMedia => {
                        draw_toggle_row(
                            *raw_r,
                            self.lang.t("widgets.notif_now_playing"),
                            self.tog_notif_media.value,
                            hov,
                            pr,
                        );
                    }
                    WsHit::NotifToggleBattery => {
                        draw_toggle_row(
                            *raw_r,
                            self.lang.t("widgets.kind_battery"),
                            self.tog_notif_bat.value,
                            hov,
                            pr,
                        );
                    }
                    WsHit::NotifToggleWeather => {
                        draw_toggle_row(
                            *raw_r,
                            self.lang.t("widgets.kind_weather"),
                            self.tog_notif_weather.value,
                            hov,
                            pr,
                        );
                    }
                    WsHit::NotifOpenCenter => {
                        draw_pill(
                            *raw_r,
                            self.lang.t("widgets.notif_open_center"),
                            false,
                            hov,
                            pr,
                            false,
                        );
                    }
                    WsHit::StackToggleKind(child_kind) => {
                        let active = self.inst.stack_items.contains(&child_kind);
                        let lbl = if active {
                            format!("✓ {}", widget_kind_label(child_kind, self.lang))
                        } else {
                            widget_kind_label(child_kind, self.lang).to_string()
                        };
                        draw_pill(*raw_r, &lbl, active, hov, pr, false);
                    }
                    // Handled above via draw_segmented_control_animated or header/footer
                    WsHit::ClockMode(_)
                    | WsHit::ClockFormat(_)
                    | WsHit::CalFirstDay(_)
                    | WsHit::WeatherMode(_)
                    | WsHit::WeatherUnit(_)
                    | WsHit::PhotoFit(_)
                    | WsHit::PhotoInterval(_)
                    | WsHit::CloseBtn
                    | WsHit::RemoveBtn
                    | WsHit::DoneBtn => {}
                }
            }

            ctx.SetTransform(&root_mat);
            ctx.PopAxisAlignedClip();

            // Subtle floating scrollbar thumb when content exceeds viewport height
            if max_scroll > 1.0 {
                let vp = self.viewport_h();
                let thumb_h = ((vp / layout.content_h) * vp).clamp(24.0, vp - 12.0);
                let frac = (self.scroll_y / max_scroll).clamp(0.0, 1.0);
                let ty = HEADER_H + 4.0 + frac * (vp - thumb_h - 8.0);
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
            if let Ok(fb) = self
                .surface
                .get_or_create_brush(color_with_alpha(t.hairline_divider, 0.95 * open_t))
            {
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: PAD,
                        y: self.h_dip - FOOTER_H,
                    },
                    D2D_POINT_2F {
                        x: MODAL_W - PAD,
                        y: self.h_dip - FOOTER_H,
                    },
                    &fb,
                    1.0,
                    None,
                );
            }
            draw_pill(
                remove_r,
                self.lang.t("widgets.remove"),
                false,
                self.hovered == Some(WsHit::RemoveBtn),
                self.pressed == Some(WsHit::RemoveBtn),
                true,
            );
            draw_pill(
                done_r,
                self.lang.t("common.done"),
                true,
                self.hovered == Some(WsHit::DoneBtn),
                self.pressed == Some(WsHit::DoneBtn),
                false,
            );

            ctx.SetTransform(&Matrix3x2::identity());
        }
        if let Err(e) = frame.finish_immediate(&self.surface) {
            self.fonts = None;
            let _ = self.surface.recover_after_error(self.hwnd, e.code().0);
        }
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
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                WS_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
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
                            st.sync_backdrop(true);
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
                            if let WsBackdrop::Win10(ref bd) = st.backdrop {
                                if st.tokens.effects.blur_enabled && !st.closing {
                                    bd.move_behind(
                                        hwnd,
                                        rc.left,
                                        rc.top,
                                        rc.right - rc.left,
                                        rc.bottom - rc.top,
                                    );
                                }
                            }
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
                        if next != st.hovered {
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
                        if !st.dragging && st.hovered.take().is_some() {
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
                            WsHit::CloseBtn | WsHit::DoneBtn => {
                                st.request_close();
                            }
                            WsHit::Size(i) => {
                                st.inst.size = WidgetSize::ALL[i];
                                mutated = true;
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
                            WsHit::TimerPreset(secs) => {
                                st.inst.timer_preset_secs = secs;
                                st.timer_input = format_timer_hms(secs);
                                st.timer_input_select_all = false;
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
                                st.inst.weather_multi_city = false;
                                st.seg_weather_mode.set_target(0.0);
                                st.inst.city_override.clear();
                                st.inst.weather_lat_override = None;
                                st.inst.weather_lon_override = None;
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
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(ws_wnd_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellWidgetSettings"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let mut synced_weather = weather_cfg.clone();
        synced_weather.ensure_synced();

        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let work_h_dip =
            ((mon.work_rect.bottom - mon.work_rect.top) as f32 * 96.0 / dpi).max(400.0);
        let init_layout = compute_layout(
            inst.kind,
            synced_weather.saved_cities.len(),
            0,
            false,
            lang.is_rtl(),
        );
        let desired_h = HEADER_H + init_layout.content_h + FOOTER_H;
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

        let tokens = DesignTokens::from_theme(theme);
        let backdrop = if tokens.effects.blur_enabled {
            if is_windows_11_or_newer() {
                match RoundedBlurBackdrop::new(hwnd, tokens.effects.blur_sigma) {
                    Ok(rb) => WsBackdrop::Win11(rb),
                    Err(_) => GlassBackdropWindow::new_with_blur(tokens.dark, true)
                        .map(WsBackdrop::Win10)
                        .unwrap_or(WsBackdrop::None),
                }
            } else {
                GlassBackdropWindow::new_with_blur(tokens.dark, true)
                    .map(WsBackdrop::Win10)
                    .unwrap_or(WsBackdrop::None)
            }
        } else {
            WsBackdrop::None
        };

        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
            drop(backdrop);
            let _ = DestroyWindow(hwnd);
            return None;
        };

        let m = tokens.motion;
        let mut open_spring = Spring::new(0.0, m.open_spring);
        if m.enabled {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let press_spring = Spring::new(1.0, m.snappy_spring);

        let _ = SetWindowTextW(hwnd, w!("Widget Settings"));
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);
        let alive = Arc::new(AtomicBool::new(true));

        let mut st = SettingsModalState {
            hwnd,
            surface,
            backdrop,
            fonts: None,
            tokens,
            lang,
            dpi,
            h_dip,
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
        st.sync_backdrop(true);
        st.render();
        WS_STATE.with(|c| *c.borrow_mut() = Some(st));
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

        let mut msg = MSG::default();
        let mut quit_received = false;
        loop {
            let (closed, animating) = WS_STATE.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| (s.closed, s.animating)))
                    .unwrap_or((true, false))
            });
            if closed {
                break;
            }
            if animating {
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        quit_received = true;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if quit_received {
                    break;
                }
                let still_anim = WS_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return st.animating && !st.closed;
                        }
                    }
                    false
                });
                if still_anim {
                    wait_for_vblank_or_fallback();
                }
            } else {
                let _ = WaitMessage();
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        quit_received = true;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if quit_received {
                    break;
                }
            }
        }

        alive.store(false, Ordering::Release);
        let (outcome, already_destroyed) = WS_STATE.with(|c| {
            c.borrow_mut()
                .take()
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
        for &kind in WidgetKind::ALL {
            let layout = compute_layout(kind, 5, 2, true, false);
            assert!(
                layout.content_h > 100.0,
                "layout height must be positive for {kind:?}"
            );
            for (hit, r) in &layout.body_hits {
                assert!(
                    r.left >= PAD - 0.5 && r.right <= MODAL_W - PAD + 0.5,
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
