use glass_core::paths::redact_sensitive_text;
use glass_core::{
    format_temperature, weekday_mon0_from_iso, SavedWeatherCity, Spring, ThemeConfig, UiLang,
    WeatherConfig,
};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged, draw_icon_button,
    draw_inset_group, draw_inset_row_divider, draw_search_field, draw_segmented_control_animated,
    draw_specular_rim, draw_vec_check, draw_vec_chevron_left, draw_vec_chevron_right,
    draw_vec_moon, draw_vec_refresh, draw_vec_search, draw_vec_spinner_ring, draw_vec_sun,
    force_foreground_window, monitor_from_point, sky_gradient, temperature_color, ActiveModalGuard,
    ControlState, DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, PopupAlignX,
    PopupAlignY, SkyTone, TextAlign, WEATHER_BOLT, WEATHER_RAIN, WEATHER_SUN,
};
use glass_win_shell::{
    fetch_weather_forecast, get_cached_weather, localize_city, search_weather_locations,
    store_cached_weather, wmo_code_to_icon, WeatherIconKind, WeatherLocation, WeatherSnapshot,
};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_READING_DIRECTION_LEFT_TO_RIGHT, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, IsWindow, KillTimer,
    LoadCursorW, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW, SetTimer,
    SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, WaitMessage, HMENU, HWND_TOPMOST,
    IDC_ARROW, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOW, WA_INACTIVE,
    WM_ACTIVATE, WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_TIMER, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_WEATHER_DATA: u32 = WM_APP + 141;
const WM_APP_WEATHER_SEARCH: u32 = WM_APP + 142;
const WM_APP_WEATHER_LOCALIZE: u32 = WM_APP + 143;
const TIMER_SEARCH_DEBOUNCE_ID: usize = 0x5751;
const SEARCH_DEBOUNCE_MS: u32 = 380;
const FLYOUT_W_DIP: f32 = 340.0;
const PAD: f32 = 16.0;

type LocalizeBatch = Vec<(f64, f64, Result<Option<WeatherLocation>, String>)>;

static WEATHER_OPEN: AtomicBool = AtomicBool::new(false);
static PENDING_FORECAST: Mutex<Option<(u64, Result<WeatherSnapshot, String>)>> = Mutex::new(None);
static PENDING_SEARCH: Mutex<Option<(u64, Result<Vec<WeatherLocation>, String>)>> =
    Mutex::new(None);
static PENDING_LOCALIZE: Mutex<Option<LocalizeBatch>> = Mutex::new(None);

/// Draws a crisp minimalist vector weather glyph for TopBar & Weather Flyout.
pub fn draw_weather_glyph(
    surface: &GfxSurface,
    kind: WeatherIconKind,
    cx: f32,
    cy: f32,
    sz: f32,
    color: D2D1_COLOR_F,
    _accent: D2D1_COLOR_F,
) {
    let ctx = &surface.d2d_ctx;
    unsafe {
        match kind {
            WeatherIconKind::ClearDay => {
                let sun_c = color_with_alpha(WEATHER_SUN, color.a);
                let _ = draw_vec_sun(surface, cx, cy, sz, sun_c);
            }
            WeatherIconKind::ClearNight => {
                let _ = draw_vec_moon(surface, cx, cy, sz * 0.92, color);
            }
            WeatherIconKind::PartlyCloudy => {
                let sun_c = color_with_alpha(WEATHER_SUN, color.a);
                let _ = draw_vec_sun(surface, cx + sz * 0.16, cy - sz * 0.18, sz * 0.58, sun_c);
                draw_cloud_shape(surface, cx - sz * 0.06, cy + sz * 0.12, sz * 0.78, color);
            }
            WeatherIconKind::Cloudy | WeatherIconKind::Fog => {
                draw_cloud_shape(surface, cx, cy, sz * 0.86, color);
                if kind == WeatherIconKind::Fog {
                    if let Ok(b) = surface.get_or_create_brush(color_with_alpha(color, 0.7)) {
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: cx - sz * 0.32,
                                y: cy + sz * 0.34,
                            },
                            D2D_POINT_2F {
                                x: cx + sz * 0.32,
                                y: cy + sz * 0.34,
                            },
                            &b,
                            1.2,
                            None,
                        );
                    }
                }
            }
            WeatherIconKind::Rain => {
                draw_cloud_shape(surface, cx, cy - sz * 0.10, sz * 0.78, color);
                if let Ok(b) = surface.get_or_create_brush(color_with_alpha(WEATHER_RAIN, color.a))
                {
                    for dx in [-0.22_f32, 0.0, 0.22] {
                        let rx = cx + dx * sz;
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: rx,
                                y: cy + sz * 0.18,
                            },
                            D2D_POINT_2F {
                                x: rx - sz * 0.06,
                                y: cy + sz * 0.38,
                            },
                            &b,
                            1.35,
                            None,
                        );
                    }
                }
            }
            WeatherIconKind::Snow => {
                draw_cloud_shape(surface, cx, cy - sz * 0.10, sz * 0.78, color);
                if let Ok(b) = surface.get_or_create_brush(color) {
                    for dx in [-0.22_f32, 0.0, 0.22] {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: cx + dx * sz,
                                    y: cy + sz * 0.30,
                                },
                                radiusX: (sz * 0.07).max(1.2),
                                radiusY: (sz * 0.07).max(1.2),
                            },
                            &b,
                        );
                    }
                }
            }
            WeatherIconKind::Storm => {
                draw_cloud_shape(surface, cx, cy - sz * 0.12, sz * 0.78, color);
                let bolt_c = color_with_alpha(WEATHER_BOLT, color.a);
                if let Ok(b) = surface.get_or_create_brush(bolt_c) {
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx + sz * 0.04,
                            y: cy + sz * 0.10,
                        },
                        D2D_POINT_2F {
                            x: cx - sz * 0.08,
                            y: cy + sz * 0.26,
                        },
                        &b,
                        1.5,
                        None,
                    );
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx - sz * 0.08,
                            y: cy + sz * 0.26,
                        },
                        D2D_POINT_2F {
                            x: cx + sz * 0.06,
                            y: cy + sz * 0.42,
                        },
                        &b,
                        1.5,
                        None,
                    );
                }
            }
        }
    }
}

fn draw_cloud_shape(surface: &GfxSurface, cx: f32, cy: f32, sz: f32, color: D2D1_COLOR_F) {
    unsafe {
        let Ok(b) = surface.get_or_create_brush(color) else {
            return;
        };
        let ctx = &surface.d2d_ctx;
        let r_main = sz * 0.26;
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx - sz * 0.16,
                    y: cy + sz * 0.05,
                },
                radiusX: sz * 0.20,
                radiusY: sz * 0.18,
            },
            &b,
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx + sz * 0.02,
                    y: cy - sz * 0.04,
                },
                radiusX: r_main,
                radiusY: r_main * 0.92,
            },
            &b,
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx + sz * 0.22,
                    y: cy + sz * 0.07,
                },
                radiusX: sz * 0.17,
                radiusY: sz * 0.15,
            },
            &b,
        );
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - sz * 0.34,
                    top: cy + sz * 0.04,
                    right: cx + sz * 0.38,
                    bottom: cy + sz * 0.22,
                },
                radiusX: sz * 0.09,
                radiusY: sz * 0.09,
            },
            &b,
        );
    }
}

fn icon_to_sky_tone(kind: WeatherIconKind) -> SkyTone {
    match kind {
        WeatherIconKind::ClearDay => SkyTone::ClearDay,
        WeatherIconKind::ClearNight => SkyTone::ClearNight,
        WeatherIconKind::PartlyCloudy => SkyTone::PartlyCloudy,
        WeatherIconKind::Cloudy => SkyTone::Cloudy,
        WeatherIconKind::Fog => SkyTone::Fog,
        WeatherIconKind::Rain => SkyTone::Rain,
        WeatherIconKind::Snow => SkyTone::Snow,
        WeatherIconKind::Storm => SkyTone::Storm,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WfHit {
    UnitSeg(bool), // false = °C, true = °F
    Refresh,
    ToggleSearch,
    BackBtn,
    SearchClear,
    ResultRow(usize),
    AddCityBtn,
    SavedCityRow(usize),
    SavedCityRemove(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchMsg {
    None,
    MinChars,
    NotFound,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchBody {
    Empty,
    Searching,
    Message,
    Results,
}

#[derive(Debug, Clone, Copy)]
struct WfLayoutInput {
    w: f32,
    rtl: bool,
    search_mode: bool,
    has_back: bool,
    has_snap: bool,
    has_subtitle: bool,
    forecast_days: usize,
    saved_cities: usize,
    can_add_city: bool,
    add_btn_w: f32,
    results: usize,
    search_body: SearchBody,
}

#[derive(Debug, Clone)]
struct WfLayout {
    height: f32,
    // Header
    title: D2D_RECT_F,
    subtitle: Option<D2D_RECT_F>,
    back_btn: Option<D2D_RECT_F>,
    unit_seg: Option<D2D_RECT_F>,
    refresh_btn: Option<D2D_RECT_F>,
    search_btn: Option<D2D_RECT_F>,
    // Main mode
    hero: Option<D2D_RECT_F>,
    stats: Option<D2D_RECT_F>,
    forecast_header: Option<D2D_RECT_F>,
    forecast_group: Option<D2D_RECT_F>,
    forecast_rows: Vec<D2D_RECT_F>,
    status_block: Option<D2D_RECT_F>,
    cities_header: Option<D2D_RECT_F>,
    add_city_btn: Option<D2D_RECT_F>,
    cities_group: Option<D2D_RECT_F>,
    city_rows: Vec<D2D_RECT_F>,
    city_remove_btns: Vec<D2D_RECT_F>,
    footer: Option<D2D_RECT_F>,
    // Search mode
    search_field: Option<D2D_RECT_F>,
    search_clear_btn: Option<D2D_RECT_F>,
    result_group: Option<D2D_RECT_F>,
    result_rows: Vec<D2D_RECT_F>,
    message_block: Option<D2D_RECT_F>,
}

fn mirror(r: D2D_RECT_F, w: f32, rtl: bool) -> D2D_RECT_F {
    if rtl {
        D2D_RECT_F {
            left: w - r.right,
            top: r.top,
            right: w - r.left,
            bottom: r.bottom,
        }
    } else {
        r
    }
}

fn compute_wf_layout(inp: &WfLayoutInput) -> WfLayout {
    let w = inp.w.max(260.0);
    let m = |r: D2D_RECT_F| mirror(r, w, inp.rtl);

    let mut out = WfLayout {
        height: 160.0,
        title: D2D_RECT_F::default(),
        subtitle: None,
        back_btn: None,
        unit_seg: None,
        refresh_btn: None,
        search_btn: None,
        hero: None,
        stats: None,
        forecast_header: None,
        forecast_group: None,
        forecast_rows: Vec::new(),
        status_block: None,
        cities_header: None,
        add_city_btn: None,
        cities_group: None,
        city_rows: Vec::new(),
        city_remove_btns: Vec::new(),
        footer: None,
        search_field: None,
        search_clear_btn: None,
        result_group: None,
        result_rows: Vec::new(),
        message_block: None,
    };

    if inp.search_mode {
        if inp.has_back {
            out.back_btn = Some(m(D2D_RECT_F {
                left: 12.0,
                top: 14.0,
                right: 38.0,
                bottom: 38.0,
            }));
        }
        let title_left = if inp.has_back { 46.0 } else { PAD };
        out.title = m(D2D_RECT_F {
            left: title_left,
            top: 14.0,
            right: w - PAD,
            bottom: 38.0,
        });

        let field_ltr = D2D_RECT_F {
            left: PAD,
            top: 56.0,
            right: w - PAD,
            bottom: 90.0,
        };
        let field_cy = (field_ltr.top + field_ltr.bottom) * 0.5;
        out.search_field = Some(m(field_ltr));
        out.search_clear_btn = Some(m(D2D_RECT_F {
            left: field_ltr.right - 26.0,
            top: field_cy - 11.0,
            right: field_ltr.right - 4.0,
            bottom: field_cy + 11.0,
        }));

        let body_bottom = match inp.search_body {
            SearchBody::Results => {
                let n = inp.results.min(6);
                let top = 102.0_f32;
                let row_h = 46.0_f32;
                for i in 0..n {
                    let rt = top + i as f32 * row_h;
                    out.result_rows.push(m(D2D_RECT_F {
                        left: PAD,
                        top: rt,
                        right: w - PAD,
                        bottom: rt + row_h,
                    }));
                }
                if n > 0 {
                    let bot = top + n as f32 * row_h;
                    out.result_group = Some(m(D2D_RECT_F {
                        left: PAD,
                        top,
                        right: w - PAD,
                        bottom: bot,
                    }));
                    bot
                } else {
                    let bot = 206.0;
                    out.message_block = Some(m(D2D_RECT_F {
                        left: PAD,
                        top: 102.0,
                        right: w - PAD,
                        bottom: bot,
                    }));
                    bot
                }
            }
            SearchBody::Searching => {
                let bot = 140.0;
                out.message_block = Some(m(D2D_RECT_F {
                    left: PAD,
                    top: 102.0,
                    right: w - PAD,
                    bottom: bot,
                }));
                bot
            }
            SearchBody::Empty | SearchBody::Message => {
                let bot = 206.0;
                out.message_block = Some(m(D2D_RECT_F {
                    left: PAD,
                    top: 102.0,
                    right: w - PAD,
                    bottom: bot,
                }));
                bot
            }
        };
        out.height = (body_bottom + 14.0).max(160.0);
        return out;
    }

    // Main mode header
    let search_ltr = D2D_RECT_F {
        left: w - 42.0,
        top: 15.0,
        right: w - PAD,
        bottom: 39.0,
    };
    let refresh_ltr = D2D_RECT_F {
        left: w - 74.0,
        top: 15.0,
        right: w - 48.0,
        bottom: 39.0,
    };
    let unit_ltr = D2D_RECT_F {
        left: w - 146.0,
        top: 15.0,
        right: w - 82.0,
        bottom: 39.0,
    };
    out.search_btn = Some(m(search_ltr));
    out.refresh_btn = Some(m(refresh_ltr));
    out.unit_seg = Some(m(unit_ltr));

    let title_right = (unit_ltr.left - 10.0).max(PAD + 40.0);
    if inp.has_subtitle {
        out.title = m(D2D_RECT_F {
            left: PAD,
            top: 12.0,
            right: title_right,
            bottom: 32.0,
        });
        out.subtitle = Some(m(D2D_RECT_F {
            left: PAD,
            top: 31.0,
            right: title_right,
            bottom: 46.0,
        }));
    } else {
        out.title = m(D2D_RECT_F {
            left: PAD,
            top: 14.0,
            right: title_right,
            bottom: 38.0,
        });
    }

    let mut prev_bottom: f32;
    if inp.has_snap {
        out.hero = Some(m(D2D_RECT_F {
            left: PAD,
            top: 56.0,
            right: w - PAD,
            bottom: 176.0,
        }));
        out.stats = Some(m(D2D_RECT_F {
            left: PAD,
            top: 184.0,
            right: w - PAD,
            bottom: 232.0,
        }));
        prev_bottom = 232.0;

        let days = inp.forecast_days.min(5);
        if days > 0 {
            out.forecast_header = Some(m(D2D_RECT_F {
                left: PAD,
                top: 246.0,
                right: w - PAD,
                bottom: 262.0,
            }));
            let g_top = 266.0_f32;
            let row_h = 32.0_f32;
            for i in 0..days {
                let rt = g_top + i as f32 * row_h;
                out.forecast_rows.push(m(D2D_RECT_F {
                    left: PAD,
                    top: rt,
                    right: w - PAD,
                    bottom: rt + row_h,
                }));
            }
            let g_bot = g_top + days as f32 * row_h;
            out.forecast_group = Some(m(D2D_RECT_F {
                left: PAD,
                top: g_top,
                right: w - PAD,
                bottom: g_bot,
            }));
            prev_bottom = g_bot;
        }
    } else {
        out.status_block = Some(m(D2D_RECT_F {
            left: PAD,
            top: 60.0,
            right: w - PAD,
            bottom: 150.0,
        }));
        prev_bottom = 150.0;
    }

    let n_cities = inp.saved_cities.min(WeatherConfig::MAX_SAVED_CITIES);
    if n_cities > 0 {
        let add_w = inp.add_btn_w.clamp(56.0, 148.0);
        let hdr_right = if inp.can_add_city {
            (w - PAD - add_w - 8.0).max(PAD + 60.0)
        } else {
            w - PAD
        };
        out.cities_header = Some(m(D2D_RECT_F {
            left: PAD,
            top: prev_bottom + 16.0,
            right: hdr_right,
            bottom: prev_bottom + 32.0,
        }));
        if inp.can_add_city {
            out.add_city_btn = Some(m(D2D_RECT_F {
                left: w - PAD - add_w,
                top: prev_bottom + 13.0,
                right: w - PAD,
                bottom: prev_bottom + 35.0,
            }));
        }
        let g_top = prev_bottom + 38.0;
        let row_h = 38.0_f32;
        for i in 0..n_cities {
            let rt = g_top + i as f32 * row_h;
            let rb = rt + row_h;
            let row_ltr = D2D_RECT_F {
                left: PAD,
                top: rt,
                right: w - PAD,
                bottom: rb,
            };
            let cy = (rt + rb) * 0.5;
            let rem_ltr = D2D_RECT_F {
                left: row_ltr.right - 34.0,
                top: cy - 11.0,
                right: row_ltr.right - 12.0,
                bottom: cy + 11.0,
            };
            out.city_rows.push(m(row_ltr));
            out.city_remove_btns.push(m(rem_ltr));
        }
        let g_bot = g_top + n_cities as f32 * row_h;
        out.cities_group = Some(m(D2D_RECT_F {
            left: PAD,
            top: g_top,
            right: w - PAD,
            bottom: g_bot,
        }));
        prev_bottom = g_bot;
    }

    if inp.has_snap {
        let foot = D2D_RECT_F {
            left: PAD,
            top: prev_bottom + 10.0,
            right: w - PAD,
            bottom: prev_bottom + 26.0,
        };
        out.height = (foot.bottom + 10.0).max(160.0);
        out.footer = Some(m(foot));
    } else {
        out.height = (prev_bottom + 14.0).max(160.0);
    }
    out
}

struct CachedWeatherFonts {
    gfx_gen: u64,
    ts_q: u16,
    rtl: bool,
    f_title: IDWriteTextFormat,
    f_subtitle: IDWriteTextFormat,
    f_temp_big: IDWriteTextFormat,
    f_cond: IDWriteTextFormat,
    f_body: IDWriteTextFormat,
    f_body_semi: IDWriteTextFormat,
    f_small: IDWriteTextFormat,
    f_small_semi: IDWriteTextFormat,
    f_small_trail: IDWriteTextFormat,
    f_semi_trail: IDWriteTextFormat,
    f_label_ctr: IDWriteTextFormat,
    f_value_ctr: IDWriteTextFormat,
    f_section: IDWriteTextFormat,
    f_footer: IDWriteTextFormat,
    f_msg_title: IDWriteTextFormat,
    f_msg_sub: IDWriteTextFormat,
}

struct WeatherFlyoutState {
    hwnd: HWND,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    cached_fonts: RefCell<Option<CachedWeatherFonts>>,
    tokens: DesignTokens,
    lang: UiLang,
    dpi: f32,
    monitor_work_rect: RECT,
    anchor_x_px: i32,
    anchor_y_px: i32,
    w_dip: f32,
    h_dip: f32,
    x_px: i32,
    y_px: i32,
    target_y_px: i32,
    last_applied_y_px: i32,
    w_px: i32,
    h_px: i32,
    tracking_mouse: bool,
    cfg: WeatherConfig,
    cfg_dirty: bool,
    snap: Option<WeatherSnapshot>,
    loading: bool,
    fetch_failed: bool,
    searching: bool,
    search_mode: bool,
    fetch_gen: u64,
    search_gen: u64,
    query: String,
    results: Vec<WeatherLocation>,
    search_msg: SearchMsg,
    hovered: Option<WfHit>,
    pressed: Option<WfHit>,
    open_spring: Spring,
    unit_spring: Spring,
    spin_angle: f32,
    add_btn_w: Cell<f32>,
    localizing: bool,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    activated: bool,
    opened_at: Instant,
    closed: bool,
    destroyed: bool,
    alive: Arc<AtomicBool>,
}

thread_local! {
    static WF_ST: RefCell<Option<WeatherFlyoutState>> = const { RefCell::new(None) };
    static WF_REG: RefCell<bool> = const { RefCell::new(false) };
}

fn rect_hit(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn short_day_label(iso_date: &str, idx: usize, lang: UiLang) -> String {
    if idx == 0 {
        return lang.t("weather.today").to_string();
    }
    if let Some(mon0) = weekday_mon0_from_iso(iso_date) {
        return lang.weekday_short(mon0).to_string();
    }
    if let (Some(day), Some(month)) = (iso_date.get(8..10), iso_date.get(5..7)) {
        if day.bytes().all(|b| b.is_ascii_digit()) && month.bytes().all(|b| b.is_ascii_digit()) {
            return format!("{day}.{month}");
        }
    }
    iso_date.to_string()
}

fn draw_dwrite_text(
    surface: &GfxSurface,
    text: &str,
    font: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    if text.is_empty() || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        surface.d2d_ctx.DrawText(
            &wide,
            font,
            &rect,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

fn draw_vec_plus(surface: &GfxSurface, cx: f32, cy: f32, size: f32, color: D2D1_COLOR_F) {
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    let r = size * 0.5;
    unsafe {
        surface.d2d_ctx.DrawLine(
            D2D_POINT_2F { x: cx - r, y: cy },
            D2D_POINT_2F { x: cx + r, y: cy },
            &brush,
            1.4,
            None,
        );
        surface.d2d_ctx.DrawLine(
            D2D_POINT_2F { x: cx, y: cy - r },
            D2D_POINT_2F { x: cx, y: cy + r },
            &brush,
            1.4,
            None,
        );
    }
}

fn draw_vec_close_x(surface: &GfxSurface, cx: f32, cy: f32, size: f32, color: D2D1_COLOR_F) {
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    let r = size * 0.5;
    unsafe {
        surface.d2d_ctx.DrawLine(
            D2D_POINT_2F {
                x: cx - r,
                y: cy - r,
            },
            D2D_POINT_2F {
                x: cx + r,
                y: cy + r,
            },
            &brush,
            1.4,
            None,
        );
        surface.d2d_ctx.DrawLine(
            D2D_POINT_2F {
                x: cx + r,
                y: cy - r,
            },
            D2D_POINT_2F {
                x: cx - r,
                y: cy + r,
            },
            &brush,
            1.4,
            None,
        );
    }
}

fn to_celsius(v: f32, use_fahrenheit: bool) -> f32 {
    if use_fahrenheit {
        (v - 32.0) * (5.0 / 9.0)
    } else {
        v
    }
}

impl WeatherFlyoutState {
    fn search_body_kind(&self) -> SearchBody {
        if !self.results.is_empty() {
            SearchBody::Results
        } else if self.searching {
            SearchBody::Searching
        } else if self.search_msg != SearchMsg::None {
            SearchBody::Message
        } else {
            SearchBody::Empty
        }
    }

    fn layout_input(&self) -> WfLayoutInput {
        WfLayoutInput {
            w: self.w_dip,
            rtl: self.lang.is_rtl(),
            search_mode: self.search_mode,
            has_back: self.cfg.has_coords,
            has_snap: self.snap.is_some(),
            has_subtitle: !self.cfg.city_subtitle.trim().is_empty(),
            forecast_days: self
                .snap
                .as_ref()
                .map(|s| s.daily.len().min(5))
                .unwrap_or(0),
            saved_cities: self
                .cfg
                .saved_cities
                .len()
                .min(WeatherConfig::MAX_SAVED_CITIES),
            can_add_city: self.cfg.saved_cities.len() < WeatherConfig::MAX_SAVED_CITIES,
            add_btn_w: self.add_btn_w.get(),
            results: self.results.len().min(6),
            search_body: self.search_body_kind(),
        }
    }

    fn layout(&self) -> WfLayout {
        compute_wf_layout(&self.layout_input())
    }

    fn sync_height(&mut self) {
        let next_h = self.layout().height;
        if (next_h - self.h_dip).abs() < 0.5 {
            return;
        }
        self.h_dip = next_h;
        let desired_h_px = (self.h_dip * self.dpi / 96.0).round() as i32;
        let margin_px = (8.0 * self.dpi / 96.0).round() as i32;
        let (nx, ny, nw, nh) = clamp_popup_rect_in_work_area(
            self.anchor_x_px,
            self.anchor_y_px,
            self.w_px,
            desired_h_px,
            self.monitor_work_rect,
            margin_px,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );
        self.x_px = nx;
        self.target_y_px = ny;
        let t = self.open_spring.value.clamp(0.0, 1.0);
        let slide_y = ((1.0 - t) * -12.0 * self.dpi / 96.0).round() as i32;
        self.y_px = self.target_y_px + slide_y;
        self.last_applied_y_px = self.y_px;
        self.w_px = nw;
        self.h_px = nh;
        let _ = self
            .surface
            .resize(self.w_px.max(1) as u32, self.h_px.max(1) as u32, self.dpi);
        let rad_px = (self.tokens.radius_popover * self.dpi / 96.0).round() as i32;
        if let Some(ref bd) = self.backdrop {
            bd.sync_pair_rounded(
                self.hwnd,
                HWND_TOPMOST,
                self.x_px,
                self.y_px,
                self.w_px,
                self.h_px,
                rad_px,
                SWP_NOACTIVATE,
                true,
            );
        } else {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.x_px,
                    self.y_px,
                    self.w_px,
                    self.h_px,
                    SWP_NOACTIVATE,
                );
            }
        }
    }

    fn mark_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
    }

    fn request_close(&mut self) {
        if !self.closing {
            self.closing = true;
            if !self.tokens.motion.enabled {
                self.closed = true;
                self.animating = false;
                if let Some(ref bd) = self.backdrop {
                    bd.hide();
                }
                return;
            }
            self.open_spring.config = self.tokens.motion.close_spring;
            self.open_spring.set_target(0.0);
            self.mark_animating();
        }
    }

    fn spawn_fetch(&mut self) {
        if !self.cfg.has_coords {
            return;
        }
        self.fetch_gen = self.fetch_gen.wrapping_add(1);
        let gen = self.fetch_gen;
        self.loading = true;
        self.fetch_failed = false;
        self.mark_animating();
        let hwnd_raw = self.hwnd.0 as isize;
        let alive = Arc::clone(&self.alive);
        let lat = self.cfg.latitude;
        let lon = self.cfg.longitude;
        let fahr = self.cfg.use_fahrenheit;
        std::thread::spawn(move || {
            let res = fetch_weather_forecast(lat, lon, fahr);
            if let Ok(ref s) = res {
                store_cached_weather(lat, lon, s.clone());
            }
            if !alive.load(Ordering::Acquire) {
                return;
            }
            if let Ok(mut g) = PENDING_FORECAST.lock() {
                if g.as_ref().map(|(prev, _)| gen >= *prev).unwrap_or(true) {
                    *g = Some((gen, res));
                }
            }
            unsafe {
                let h = HWND(hwnd_raw as *mut _);
                if alive.load(Ordering::Acquire) && IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_WEATHER_DATA, WPARAM(0), LPARAM(0));
                }
            }
        });
    }

    fn spawn_search(&mut self, show_min_chars: bool) {
        let q = self.query.trim().to_string();
        if q.chars().count() < 2 {
            self.searching = false;
            self.results.clear();
            self.search_msg = if show_min_chars {
                SearchMsg::MinChars
            } else {
                SearchMsg::None
            };
            self.sync_height();
            self.render();
            return;
        }
        self.search_gen = self.search_gen.wrapping_add(1);
        let gen = self.search_gen;
        self.searching = true;
        self.search_msg = SearchMsg::None;
        self.mark_animating();
        self.sync_height();
        self.render();
        let hwnd_raw = self.hwnd.0 as isize;
        let alive = Arc::clone(&self.alive);
        let lang = self.lang;
        std::thread::spawn(move || {
            let res = search_weather_locations(&q, lang);
            if !alive.load(Ordering::Acquire) {
                return;
            }
            if let Ok(mut g) = PENDING_SEARCH.lock() {
                if g.as_ref().map(|(prev, _)| gen >= *prev).unwrap_or(true) {
                    *g = Some((gen, res));
                }
            }
            unsafe {
                let h = HWND(hwnd_raw as *mut _);
                if alive.load(Ordering::Acquire) && IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_WEATHER_SEARCH, WPARAM(0), LPARAM(0));
                }
            }
        });
    }

    fn spawn_localize_if_needed(&mut self) {
        if self.localizing || !self.cfg.has_coords {
            return;
        }
        let pending = self.cfg.cities_needing_localization(self.lang.code());
        if pending.is_empty() {
            return;
        }
        self.localizing = true;
        let hwnd_raw = self.hwnd.0 as isize;
        let alive = Arc::clone(&self.alive);
        let lang = self.lang;
        std::thread::spawn(move || {
            let mut batch: LocalizeBatch = Vec::with_capacity(pending.len());
            for (name, lat, lon) in pending {
                if !alive.load(Ordering::Acquire) {
                    return;
                }
                let res = localize_city(&name, lat, lon, lang);
                batch.push((lat, lon, res));
            }
            if !alive.load(Ordering::Acquire) {
                return;
            }
            if let Ok(mut g) = PENDING_LOCALIZE.lock() {
                *g = Some(batch);
            }
            unsafe {
                let h = HWND(hwnd_raw as *mut _);
                if alive.load(Ordering::Acquire) && IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_WEATHER_LOCALIZE, WPARAM(0), LPARAM(0));
                }
            }
        });
    }

    fn enter_search_mode(&mut self, initial_char: Option<char>) {
        self.search_mode = true;
        self.search_msg = SearchMsg::None;
        self.results.clear();
        self.query.clear();
        self.hovered = None;
        self.pressed = None;
        if let Some(ch) = initial_char {
            self.query.push(ch);
        }
        self.sync_height();
        self.render();
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<WfHit> {
        let layout = self.layout();
        if self.search_mode {
            if let Some(br) = layout.back_btn {
                if rect_hit(br, x, y) {
                    return Some(WfHit::BackBtn);
                }
            }
            if !self.query.is_empty() && !self.searching {
                if let Some(cr) = layout.search_clear_btn {
                    if rect_hit(cr, x, y) {
                        return Some(WfHit::SearchClear);
                    }
                }
            }
            for (i, rr) in layout.result_rows.iter().enumerate() {
                if rect_hit(*rr, x, y) {
                    return Some(WfHit::ResultRow(i));
                }
            }
            return None;
        }

        if let Some(ur) = layout.unit_seg {
            if rect_hit(ur, x, y) {
                let mid = (ur.left + ur.right) * 0.5;
                let right_half = x >= mid;
                let is_fahrenheit = if self.lang.is_rtl() {
                    !right_half
                } else {
                    right_half
                };
                return Some(WfHit::UnitSeg(is_fahrenheit));
            }
        }
        if let Some(rr) = layout.refresh_btn {
            if rect_hit(rr, x, y) {
                return Some(WfHit::Refresh);
            }
        }
        if let Some(sr) = layout.search_btn {
            if rect_hit(sr, x, y) {
                return Some(WfHit::ToggleSearch);
            }
        }
        if let Some(ar) = layout.add_city_btn {
            if rect_hit(ar, x, y) {
                return Some(WfHit::AddCityBtn);
            }
        }
        for (i, row_r) in layout.city_rows.iter().enumerate() {
            if rect_hit(*row_r, x, y) {
                if let Some(rem_r) = layout.city_remove_btns.get(i) {
                    if rect_hit(*rem_r, x, y) {
                        return Some(WfHit::SavedCityRemove(i));
                    }
                }
                return Some(WfHit::SavedCityRow(i));
            }
        }
        None
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.018);
        self.last_frame = now;
        let still_open = self.tokens.motion.step_spring(&mut self.open_spring, dt);
        let still_unit = self.tokens.motion.step_spring(&mut self.unit_spring, dt);
        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }
        let slide_y = ((1.0 - t) * -12.0 * self.dpi / 96.0).round() as i32;
        self.y_px = self.target_y_px + slide_y;
        if self.loading || self.searching {
            self.spin_angle = (self.spin_angle + dt * 6.4) % std::f32::consts::TAU;
        }
        let moved = self.y_px != self.last_applied_y_px;
        if moved {
            self.last_applied_y_px = self.y_px;
            if let Some(ref bd) = self.backdrop {
                if self.closing && t <= 0.25 {
                    bd.hide();
                    unsafe {
                        let _ = SetWindowPos(
                            self.hwnd,
                            HWND_TOPMOST,
                            self.x_px,
                            self.y_px,
                            self.w_px,
                            self.h_px,
                            SWP_NOACTIVATE,
                        );
                    }
                } else {
                    bd.move_pair_behind(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.x_px,
                        self.y_px,
                        self.w_px,
                        self.h_px,
                        SWP_NOACTIVATE,
                    );
                }
            } else {
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.x_px,
                        self.y_px,
                        self.w_px,
                        self.h_px,
                        SWP_NOACTIVATE,
                    );
                }
            }
        } else if let Some(ref bd) = self.backdrop {
            if self.closing && t <= 0.25 {
                bd.hide();
            }
        }
        self.render();
        self.animating = still_open || still_unit || self.loading || self.searching || self.closing;
    }

    fn ensure_fonts(&self) -> Option<std::cell::Ref<'_, CachedWeatherFonts>> {
        let ts = self.tokens.text_scale.clamp(0.85, 1.35);
        let ts_q = (ts * 100.0).round() as u16;
        let rtl = self.lang.is_rtl();
        let gfx_gen = self.surface.generation();

        {
            let mut slot = self.cached_fonts.try_borrow_mut().ok()?;
            let need = slot
                .as_ref()
                .map(|f| f.gfx_gen != gfx_gen || f.ts_q != ts_q || f.rtl != rtl)
                .unwrap_or(true);
            if need {
                let s = &self.surface;
                let f_title = s
                    .create_font_ex(15.0 * ts, FontWeight::SemiBold, TextAlign::Leading, rtl)
                    .ok()?;
                let f_subtitle = s
                    .create_font_ex(11.0 * ts, FontWeight::Regular, TextAlign::Leading, rtl)
                    .ok()?;
                let f_temp_big = s
                    .create_font_ex(46.0 * ts, FontWeight::Light, TextAlign::Leading, rtl)
                    .ok()?;
                let f_cond = s
                    .create_font_ex(13.0 * ts, FontWeight::SemiBold, TextAlign::Leading, rtl)
                    .ok()?;
                let f_body = s
                    .create_font_ex(13.0 * ts, FontWeight::Medium, TextAlign::Leading, rtl)
                    .ok()?;
                let f_body_semi = s
                    .create_font_ex(13.0 * ts, FontWeight::SemiBold, TextAlign::Leading, rtl)
                    .ok()?;
                let f_small = s
                    .create_font_ex(11.0 * ts, FontWeight::Regular, TextAlign::Leading, rtl)
                    .ok()?;
                let f_small_semi = s
                    .create_font_ex(11.0 * ts, FontWeight::SemiBold, TextAlign::Leading, rtl)
                    .ok()?;
                let f_small_trail = s
                    .create_font_ex(12.0 * ts, FontWeight::Medium, TextAlign::Trailing, rtl)
                    .ok()?;
                let f_semi_trail = s
                    .create_font_ex(12.5 * ts, FontWeight::SemiBold, TextAlign::Trailing, rtl)
                    .ok()?;
                let f_label_ctr = s
                    .create_font_ex(10.5 * ts, FontWeight::Medium, TextAlign::Center, rtl)
                    .ok()?;
                let f_value_ctr = s
                    .create_font_ex(14.0 * ts, FontWeight::SemiBold, TextAlign::Center, rtl)
                    .ok()?;
                let f_section = s
                    .create_font_ex(11.5 * ts, FontWeight::SemiBold, TextAlign::Leading, rtl)
                    .ok()?;
                let f_footer = s
                    .create_font_ex(10.0 * ts, FontWeight::Regular, TextAlign::Center, rtl)
                    .ok()?;
                let f_msg_title = s
                    .create_font_ex(13.0 * ts, FontWeight::SemiBold, TextAlign::Center, rtl)
                    .ok()?;
                let f_msg_sub = unsafe {
                    let fam = HSTRING::from("Segoe UI Variable Text");
                    let fmt = s
                        .dwrite_factory
                        .CreateTextFormat(
                            &fam,
                            None,
                            DWRITE_FONT_WEIGHT_NORMAL,
                            DWRITE_FONT_STYLE_NORMAL,
                            DWRITE_FONT_STRETCH_NORMAL,
                            (11.5 * ts).max(6.0),
                            w!(""),
                        )
                        .or_else(|_| {
                            let fb = HSTRING::from("Segoe UI");
                            s.dwrite_factory.CreateTextFormat(
                                &fb,
                                None,
                                DWRITE_FONT_WEIGHT_NORMAL,
                                DWRITE_FONT_STYLE_NORMAL,
                                DWRITE_FONT_STRETCH_NORMAL,
                                (11.5 * ts).max(6.0),
                                w!(""),
                            )
                        })
                        .ok()?;
                    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                    let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                    let _ = fmt.SetReadingDirection(if rtl {
                        DWRITE_READING_DIRECTION_RIGHT_TO_LEFT
                    } else {
                        DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
                    });
                    fmt
                };

                *slot = Some(CachedWeatherFonts {
                    gfx_gen,
                    ts_q,
                    rtl,
                    f_title,
                    f_subtitle,
                    f_temp_big,
                    f_cond,
                    f_body,
                    f_body_semi,
                    f_small,
                    f_small_semi,
                    f_small_trail,
                    f_semi_trail,
                    f_label_ctr,
                    f_value_ctr,
                    f_section,
                    f_footer,
                    f_msg_title,
                    f_msg_sub,
                });
            }
        }
        let borrowed = self.cached_fonts.try_borrow().ok()?;
        std::cell::Ref::filter_map(borrowed, |opt| opt.as_ref()).ok()
    }

    fn render(&self) {
        let Some(fonts) = self.ensure_fonts() else {
            return;
        };

        // Measure dynamic "+ Add" button width before computing layout so render & hit_test stay exact
        let add_txt = self.lang.t("weather.add");
        let measured_add_w = (9.0
            + 6.0
            + self
                .surface
                .measure_text_width(add_txt, &fonts.f_small_semi)
            + 16.0)
            .clamp(56.0, 148.0);
        if (measured_add_w - self.add_btn_w.get()).abs() > 0.5 {
            self.add_btn_w.set(measured_add_w);
        }

        let layout = self.layout();
        let ctx = &self.surface.d2d_ctx;
        let t = &self.tokens;
        let a = self.open_spring.value.clamp(0.0, 1.0);
        let rtl = self.lang.is_rtl();
        let m = |r: D2D_RECT_F| mirror(r, self.w_dip, rtl);
        let white = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };

        let frame = self.surface.begin_frame_guard();
        let bounds = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: self.w_dip,
            bottom: self.h_dip,
        };
        let _opacity_layer = self.surface.push_opacity_layer(a, bounds);

        let draw_result = (|| -> Option<()> {
            unsafe {
                ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

                let bg_b = self
                    .surface
                    .get_or_create_vertical_gradient(
                        t.surface_elevated,
                        t.surface_glass,
                        0.0,
                        self.h_dip,
                    )
                    .ok()?;
                let outer_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 0.5,
                        top: 0.5,
                        right: self.w_dip - 0.5,
                        bottom: self.h_dip - 0.5,
                    },
                    radiusX: t.radius_popover,
                    radiusY: t.radius_popover,
                };
                ctx.FillRoundedRectangle(&outer_rr, &bg_b);
                if t.effects.blur_enabled && !t.effects.high_contrast {
                    let sheen_bot = (self.h_dip * 0.30).clamp(16.0, 92.0);
                    if let Ok(sb) = self.surface.get_or_create_vertical_gradient(
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: if t.dark { 0.065 } else { 0.16 },
                        },
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.0,
                        },
                        0.5,
                        sheen_bot,
                    ) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: 1.0,
                                    top: 0.8,
                                    right: (self.w_dip - 1.0).max(1.0),
                                    bottom: sheen_bot,
                                },
                                radiusX: (t.radius_popover - 1.0).max(0.0),
                                radiusY: (t.radius_popover - 1.0).max(0.0),
                            },
                            &sb,
                        );
                    }
                }
                draw_specular_rim(
                    &self.surface,
                    D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: self.w_dip,
                        bottom: self.h_dip,
                    },
                    t.radius_popover,
                    t,
                    0.80,
                );

                // --- Header ---
                if self.search_mode {
                    if let Some(br) = layout.back_btn {
                        let st = ControlState {
                            hovered: self.hovered == Some(WfHit::BackBtn),
                            pressed: self.pressed == Some(WfHit::BackBtn),
                            ..Default::default()
                        };
                        draw_icon_button(&self.surface, br, false, st, t, 1.0);
                        let cx = (br.left + br.right) * 0.5;
                        let cy = (br.top + br.bottom) * 0.5;
                        if rtl {
                            let _ = draw_vec_chevron_right(&self.surface, cx, cy, 12.0, t.text);
                        } else {
                            let _ = draw_vec_chevron_left(&self.surface, cx, cy, 12.0, t.text);
                        }
                    }
                    let title = if self.cfg.has_coords {
                        self.lang.t("weather.add_city")
                    } else {
                        self.lang.t("weather.choose_city")
                    };
                    draw_dwrite_text(&self.surface, title, &fonts.f_title, layout.title, t.text);
                } else {
                    let title = if self.cfg.city_name.is_empty() {
                        self.lang.t("weather.title")
                    } else {
                        self.cfg.city_name.as_str()
                    };
                    draw_dwrite_text(&self.surface, title, &fonts.f_title, layout.title, t.text);
                    if let Some(sub_r) = layout.subtitle {
                        draw_dwrite_text(
                            &self.surface,
                            &self.cfg.city_subtitle,
                            &fonts.f_subtitle,
                            sub_r,
                            t.text_secondary,
                        );
                    }

                    // Segmented °C / °F control
                    if let Some(ur) = layout.unit_seg {
                        let sel = if self.cfg.use_fahrenheit { 1 } else { 0 };
                        let hov = match self.hovered {
                            Some(WfHit::UnitSeg(false)) => Some(0),
                            Some(WfHit::UnitSeg(true)) => Some(1),
                            _ => None,
                        };
                        draw_segmented_control_animated(
                            &self.surface,
                            ur,
                            &["°C", "°F"],
                            sel,
                            Some(self.unit_spring.value),
                            hov,
                            false,
                            t,
                            1.0,
                            rtl,
                        );
                    }

                    // Refresh button
                    if let Some(rr) = layout.refresh_btn {
                        let st = ControlState {
                            hovered: self.hovered == Some(WfHit::Refresh),
                            pressed: self.pressed == Some(WfHit::Refresh),
                            ..Default::default()
                        };
                        draw_icon_button(&self.surface, rr, false, st, t, 1.0);
                        let cx = (rr.left + rr.right) * 0.5;
                        let cy = (rr.top + rr.bottom) * 0.5;
                        if self.loading {
                            let _ = draw_vec_spinner_ring(
                                &self.surface,
                                cx,
                                cy,
                                12.5,
                                t.accent,
                                self.spin_angle,
                            );
                        } else {
                            let _ = draw_vec_refresh(&self.surface, cx, cy, 12.5, t.text, 0.0);
                        }
                    }

                    // Search toggle button
                    if let Some(sr) = layout.search_btn {
                        let st = ControlState {
                            hovered: self.hovered == Some(WfHit::ToggleSearch),
                            pressed: self.pressed == Some(WfHit::ToggleSearch),
                            ..Default::default()
                        };
                        draw_icon_button(&self.surface, sr, false, st, t, 1.0);
                        let cx = (sr.left + sr.right) * 0.5;
                        let cy = (sr.top + sr.bottom) * 0.5;
                        let _ = draw_vec_search(&self.surface, cx, cy, 12.5, t.text);
                    }
                }

                // --- Search Mode Body ---
                if self.search_mode {
                    if let Some(field_r) = layout.search_field {
                        let st = ControlState {
                            hovered: self.hovered == Some(WfHit::SearchClear),
                            focused: true,
                            ..Default::default()
                        };
                        let show_clear = !self.searching;
                        draw_search_field(
                            &self.surface,
                            field_r,
                            &self.query,
                            self.lang.t("weather.search_placeholder"),
                            true,
                            show_clear,
                            st,
                            t,
                            1.0,
                            rtl,
                        );
                        if self.searching {
                            let sx = if rtl {
                                field_r.left + 15.0
                            } else {
                                field_r.right - 15.0
                            };
                            let sy = (field_r.top + field_r.bottom) * 0.5;
                            let _ = draw_vec_spinner_ring(
                                &self.surface,
                                sx,
                                sy,
                                12.0,
                                t.accent,
                                self.spin_angle,
                            );
                        }
                    }

                    if let Some(group_r) = layout.result_group {
                        draw_inset_group(&self.surface, group_r, t, 1.0);
                        for (i, loc) in self
                            .results
                            .iter()
                            .take(layout.result_rows.len())
                            .enumerate()
                        {
                            let row_r = layout.result_rows[i];
                            if i > 0 {
                                draw_inset_row_divider(
                                    &self.surface,
                                    group_r.left + 12.0,
                                    group_r.right - 12.0,
                                    row_r.top,
                                    t,
                                    1.0,
                                );
                            }
                            let is_hov = self.hovered == Some(WfHit::ResultRow(i));
                            let is_pr = self.pressed == Some(WfHit::ResultRow(i));
                            if is_pr || is_hov {
                                let bg = if is_pr {
                                    t.control_pressed
                                } else {
                                    t.surface_hover
                                };
                                if let Ok(hb) = self.surface.get_or_create_brush(bg) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: row_r.left + 2.0,
                                                top: row_r.top + 2.0,
                                                right: row_r.right - 2.0,
                                                bottom: row_r.bottom - 2.0,
                                            },
                                            radiusX: 8.0,
                                            radiusY: 8.0,
                                        },
                                        &hb,
                                    );
                                }
                            }
                            let name_r = m(D2D_RECT_F {
                                left: PAD + 14.0,
                                top: row_r.top + 6.0,
                                right: self.w_dip - PAD - 34.0,
                                bottom: row_r.top + 24.0,
                            });
                            let sub_r = m(D2D_RECT_F {
                                left: PAD + 14.0,
                                top: row_r.top + 24.0,
                                right: self.w_dip - PAD - 34.0,
                                bottom: row_r.top + 40.0,
                            });
                            draw_dwrite_text(
                                &self.surface,
                                &loc.name,
                                &fonts.f_body_semi,
                                name_r,
                                t.text,
                            );
                            let sub = loc.subtitle();
                            if !sub.is_empty() {
                                draw_dwrite_text(
                                    &self.surface,
                                    &sub,
                                    &fonts.f_small,
                                    sub_r,
                                    t.text_secondary,
                                );
                            }

                            let already_saved = self
                                .cfg
                                .saved_cities
                                .iter()
                                .any(|c| c.matches_coords(loc.latitude, loc.longitude));
                            let icon_cx = if rtl {
                                row_r.left + 18.0
                            } else {
                                row_r.right - 18.0
                            };
                            let icon_cy = (row_r.top + row_r.bottom) * 0.5;
                            if already_saved {
                                let _ =
                                    draw_vec_check(&self.surface, icon_cx, icon_cy, 12.0, t.accent);
                            } else if rtl {
                                let _ = draw_vec_chevron_left(
                                    &self.surface,
                                    icon_cx,
                                    icon_cy,
                                    11.0,
                                    t.text_secondary,
                                );
                            } else {
                                let _ = draw_vec_chevron_right(
                                    &self.surface,
                                    icon_cx,
                                    icon_cy,
                                    11.0,
                                    t.text_secondary,
                                );
                            }
                        }
                    } else if let Some(mb) = layout.message_block {
                        let cx = (mb.left + mb.right) * 0.5;
                        match self.search_body_kind() {
                            SearchBody::Searching => {
                                let msg = self.lang.t("weather.searching");
                                let tw = self.surface.measure_text_width(msg, &fonts.f_body);
                                let cy = (mb.top + mb.bottom) * 0.5;
                                let total_w = 14.0 + 8.0 + tw;
                                let x0 = cx - total_w * 0.5;
                                let (spin_x, text_r) = if rtl {
                                    (
                                        x0 + total_w - 7.0,
                                        D2D_RECT_F {
                                            left: x0,
                                            top: cy - 10.0,
                                            right: x0 + tw + 4.0,
                                            bottom: cy + 10.0,
                                        },
                                    )
                                } else {
                                    (
                                        x0 + 7.0,
                                        D2D_RECT_F {
                                            left: x0 + 22.0,
                                            top: cy - 10.0,
                                            right: x0 + total_w + 4.0,
                                            bottom: cy + 10.0,
                                        },
                                    )
                                };
                                let _ = draw_vec_spinner_ring(
                                    &self.surface,
                                    spin_x,
                                    cy,
                                    13.0,
                                    t.accent,
                                    self.spin_angle,
                                );
                                draw_dwrite_text(
                                    &self.surface,
                                    msg,
                                    &fonts.f_body,
                                    text_r,
                                    t.text_secondary,
                                );
                            }
                            SearchBody::Empty | SearchBody::Message => {
                                let _ = draw_vec_search(
                                    &self.surface,
                                    cx,
                                    mb.top + 22.0,
                                    22.0,
                                    color_with_alpha(t.text_secondary, 0.72),
                                );
                                let (title_k, sub_k) = match self.search_msg {
                                    SearchMsg::NotFound => (
                                        self.lang.t("weather.not_found"),
                                        Some(self.lang.t("weather.not_found_sub")),
                                    ),
                                    SearchMsg::Failed => {
                                        (self.lang.t("weather.search_error"), None)
                                    }
                                    SearchMsg::MinChars => (self.lang.t("weather.min_chars"), None),
                                    SearchMsg::None => (
                                        self.lang.t("weather.search_empty_title"),
                                        Some(self.lang.t("weather.search_empty_sub")),
                                    ),
                                };
                                draw_dwrite_text(
                                    &self.surface,
                                    title_k,
                                    &fonts.f_msg_title,
                                    D2D_RECT_F {
                                        left: mb.left + 10.0,
                                        top: mb.top + 42.0,
                                        right: mb.right - 10.0,
                                        bottom: mb.top + 62.0,
                                    },
                                    t.text,
                                );
                                if let Some(sub) = sub_k {
                                    draw_dwrite_text(
                                        &self.surface,
                                        sub,
                                        &fonts.f_msg_sub,
                                        D2D_RECT_F {
                                            left: mb.left + 12.0,
                                            top: mb.top + 64.0,
                                            right: mb.right - 12.0,
                                            bottom: mb.bottom,
                                        },
                                        t.text_secondary,
                                    );
                                }
                            }
                            SearchBody::Results => {}
                        }
                    }
                    return Some(());
                }

                // --- Main Mode Body ---
                if let Some(ref snap) = self.snap {
                    // Hero sky-gradient card
                    if let Some(hero_r) = layout.hero {
                        let (sky_top, sky_bot) = sky_gradient(icon_to_sky_tone(snap.icon_kind()));
                        if let Ok(hero_b) = self.surface.get_or_create_vertical_gradient(
                            sky_top,
                            sky_bot,
                            hero_r.top,
                            hero_r.bottom,
                        ) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: hero_r,
                                    radiusX: t.radius_card,
                                    radiusY: t.radius_card,
                                },
                                &hero_b,
                            );
                        }
                        draw_specular_rim(&self.surface, hero_r, t.radius_card, t, 0.50);

                        let temp_str = format_temperature(snap.temp);
                        let temp_r = m(D2D_RECT_F {
                            left: hero_r.left + 16.0,
                            top: hero_r.top + 8.0,
                            right: hero_r.right - 90.0,
                            bottom: hero_r.top + 64.0,
                        });
                        draw_dwrite_text(
                            &self.surface,
                            &temp_str,
                            &fonts.f_temp_big,
                            temp_r,
                            white,
                        );

                        let glyph_cx = if rtl {
                            hero_r.left + 44.0
                        } else {
                            hero_r.right - 44.0
                        };
                        draw_weather_glyph(
                            &self.surface,
                            snap.icon_kind(),
                            glyph_cx,
                            hero_r.top + 40.0,
                            46.0,
                            color_with_alpha(white, 0.96),
                            t.accent,
                        );

                        let cond = snap.condition_label(self.lang);
                        let cond_r = m(D2D_RECT_F {
                            left: hero_r.left + 16.0,
                            top: hero_r.top + 66.0,
                            right: hero_r.right - 16.0,
                            bottom: hero_r.top + 84.0,
                        });
                        draw_dwrite_text(
                            &self.surface,
                            cond,
                            &fonts.f_cond,
                            cond_r,
                            color_with_alpha(white, 0.96),
                        );

                        if let Some(today) = snap.daily.first() {
                            let hl_str = format!(
                                "{} {}   {} {}",
                                self.lang.t("weather.high_short"),
                                format_temperature(today.temp_max),
                                self.lang.t("weather.low_short"),
                                format_temperature(today.temp_min),
                            );
                            let hl_r = m(D2D_RECT_F {
                                left: hero_r.left + 16.0,
                                top: hero_r.top + 86.0,
                                right: hero_r.right - 16.0,
                                bottom: hero_r.top + 104.0,
                            });
                            draw_dwrite_text(
                                &self.surface,
                                &hl_str,
                                &fonts.f_small,
                                hl_r,
                                color_with_alpha(white, 0.82),
                            );
                        }
                    }

                    // 3-column metrics strip
                    if let Some(stats_r) = layout.stats {
                        draw_inset_group(&self.surface, stats_r, t, 1.0);
                        let col_w = (stats_r.right - stats_r.left) / 3.0;
                        if let Ok(div_b) = self.surface.get_or_create_brush(t.hairline_divider) {
                            for sep in 1..3 {
                                let sx = stats_r.left + sep as f32 * col_w;
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: sx,
                                        y: stats_r.top + 10.0,
                                    },
                                    D2D_POINT_2F {
                                        x: sx,
                                        y: stats_r.bottom - 10.0,
                                    },
                                    &div_b,
                                    0.85,
                                    None,
                                );
                            }
                        }
                        let feels_v = format_temperature(snap.feels_like);
                        let hum_v = format!("{}%", snap.humidity);
                        let wind_v = format!(
                            "{:.0} {}",
                            snap.wind_kmh.max(0.0),
                            self.lang.t("weather.kmh")
                        );
                        let cols = [
                            (self.lang.t("weather.feels_like"), feels_v.as_str()),
                            (self.lang.t("weather.humidity"), hum_v.as_str()),
                            (self.lang.t("weather.wind"), wind_v.as_str()),
                        ];
                        for (idx, (lbl, val)) in cols.iter().enumerate() {
                            let vis = if rtl { 2 - idx } else { idx };
                            let x0 = stats_r.left + vis as f32 * col_w;
                            let x1 = x0 + col_w;
                            draw_dwrite_text(
                                &self.surface,
                                lbl,
                                &fonts.f_label_ctr,
                                D2D_RECT_F {
                                    left: x0 + 4.0,
                                    top: stats_r.top + 7.0,
                                    right: x1 - 4.0,
                                    bottom: stats_r.top + 21.0,
                                },
                                t.text_secondary,
                            );
                            draw_dwrite_text(
                                &self.surface,
                                val,
                                &fonts.f_value_ctr,
                                D2D_RECT_F {
                                    left: x0 + 4.0,
                                    top: stats_r.top + 21.0,
                                    right: x1 - 4.0,
                                    bottom: stats_r.top + 43.0,
                                },
                                t.text,
                            );
                        }
                    }

                    // 5-Day Forecast rows with Apple Weather range bars
                    if let (Some(fh), Some(fg)) = (layout.forecast_header, layout.forecast_group) {
                        draw_dwrite_text(
                            &self.surface,
                            self.lang.t("weather.forecast_5day"),
                            &fonts.f_section,
                            fh,
                            t.text_secondary,
                        );
                        draw_inset_group(&self.surface, fg, t, 1.0);

                        let days_slice = &snap.daily[..layout.forecast_rows.len()];
                        let global_min = days_slice
                            .iter()
                            .map(|d| d.temp_min)
                            .filter(|v| v.is_finite())
                            .fold(f32::INFINITY, f32::min);
                        let global_max = days_slice
                            .iter()
                            .map(|d| d.temp_max)
                            .filter(|v| v.is_finite())
                            .fold(f32::NEG_INFINITY, f32::max);
                        let (global_min, span) = if global_min.is_finite() && global_max.is_finite()
                        {
                            (global_min, (global_max - global_min).max(1.0))
                        } else {
                            (0.0, 1.0)
                        };

                        for (i, day) in days_slice.iter().enumerate() {
                            let row_r = layout.forecast_rows[i];
                            if i > 0 {
                                draw_inset_row_divider(
                                    &self.surface,
                                    fg.left + 12.0,
                                    fg.right - 12.0,
                                    row_r.top,
                                    t,
                                    1.0,
                                );
                            }
                            let row_cy = (row_r.top + row_r.bottom) * 0.5;
                            let rl = PAD;
                            let rr = self.w_dip - PAD;

                            // Day label
                            let dlbl = short_day_label(&day.date, i, self.lang);
                            let day_r = m(D2D_RECT_F {
                                left: rl + 12.0,
                                top: row_r.top,
                                right: rl + 92.0,
                                bottom: row_r.bottom,
                            });
                            draw_dwrite_text(
                                &self.surface,
                                &dlbl,
                                if i == 0 {
                                    &fonts.f_body_semi
                                } else {
                                    &fonts.f_body
                                },
                                day_r,
                                t.text,
                            );

                            // Weather glyph
                            let glyph_x = if rtl {
                                self.w_dip - (rl + 112.0)
                            } else {
                                rl + 112.0
                            };
                            draw_weather_glyph(
                                &self.surface,
                                wmo_code_to_icon(day.weather_code, true),
                                glyph_x,
                                row_cy,
                                18.0,
                                t.text,
                                t.accent,
                            );

                            // Min temperature
                            let min_s = format_temperature(day.temp_min);
                            let min_r = m(D2D_RECT_F {
                                left: rl + 128.0,
                                top: row_r.top,
                                right: rl + 166.0,
                                bottom: row_r.bottom,
                            });
                            draw_dwrite_text(
                                &self.surface,
                                &min_s,
                                &fonts.f_small_trail,
                                min_r,
                                t.text_secondary,
                            );

                            // Temperature range bar
                            let bar_ltr = D2D_RECT_F {
                                left: rl + 174.0,
                                top: row_cy - 2.5,
                                right: rr - 52.0,
                                bottom: row_cy + 2.5,
                            };
                            let bar_r = m(bar_ltr);
                            if let Ok(tb) = self.surface.get_or_create_brush(t.seg_track_bg) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: bar_r,
                                        radiusX: 2.5,
                                        radiusY: 2.5,
                                    },
                                    &tb,
                                );
                            }
                            let bar_w = (bar_ltr.right - bar_ltr.left).max(1.0);
                            let f0_raw = (day.temp_min - global_min) / span;
                            let f0 = if f0_raw.is_finite() {
                                f0_raw.clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let f1_raw = (day.temp_max - global_min) / span;
                            let f1 = if f1_raw.is_finite() {
                                f1_raw.clamp(f0, 1.0)
                            } else {
                                f0
                            };
                            let mut fill_l = bar_ltr.left + f0 * bar_w;
                            let mut fill_r = bar_ltr.left + f1 * bar_w;
                            if fill_r - fill_l < 6.0 {
                                let mid = (fill_l + fill_r) * 0.5;
                                fill_l = (mid - 3.0).max(bar_ltr.left);
                                fill_r = (fill_l + 6.0).min(bar_ltr.right);
                            }
                            let fill_rect = m(D2D_RECT_F {
                                left: fill_l,
                                top: bar_ltr.top,
                                right: fill_r,
                                bottom: bar_ltr.bottom,
                            });
                            let c_min =
                                temperature_color(to_celsius(day.temp_min, snap.use_fahrenheit));
                            let c_max =
                                temperature_color(to_celsius(day.temp_max, snap.use_fahrenheit));
                            let (grad_l, grad_r) =
                                if rtl { (c_max, c_min) } else { (c_min, c_max) };
                            if let Ok(gb) = self.surface.get_or_create_horizontal_gradient(
                                grad_l,
                                grad_r,
                                fill_rect.left,
                                fill_rect.right,
                            ) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: fill_rect,
                                        radiusX: 2.5,
                                        radiusY: 2.5,
                                    },
                                    &gb,
                                );
                            }

                            // Current temperature indicator dot on Today row
                            if i == 0 {
                                let fc = ((snap.temp - global_min) / span).clamp(0.0, 1.0);
                                let dot_x_ltr = (bar_ltr.left + fc * bar_w)
                                    .clamp(bar_ltr.left + 3.5, bar_ltr.right - 3.5);
                                let dot_x = if rtl {
                                    self.w_dip - dot_x_ltr
                                } else {
                                    dot_x_ltr
                                };
                                let dot = D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: dot_x,
                                        y: row_cy,
                                    },
                                    radiusX: 3.5,
                                    radiusY: 3.5,
                                };
                                if let Ok(wb) = self.surface.get_or_create_brush(white) {
                                    ctx.FillEllipse(&dot, &wb);
                                }
                                if let Ok(rb) = self
                                    .surface
                                    .get_or_create_brush(color_with_alpha(t.shadow_color, 0.55))
                                {
                                    ctx.DrawEllipse(&dot, &rb, 1.0, None);
                                }
                            }

                            // Max temperature
                            let max_s = format_temperature(day.temp_max);
                            let max_r = m(D2D_RECT_F {
                                left: rr - 46.0,
                                top: row_r.top,
                                right: rr - 12.0,
                                bottom: row_r.bottom,
                            });
                            draw_dwrite_text(
                                &self.surface,
                                &max_s,
                                &fonts.f_semi_trail,
                                max_r,
                                t.text,
                            );
                        }
                    }
                } else if let Some(sb) = layout.status_block {
                    let cx = (sb.left + sb.right) * 0.5;
                    let cy = (sb.top + sb.bottom) * 0.5;
                    if self.loading {
                        let msg = self.lang.t("weather.loading");
                        let tw = self.surface.measure_text_width(msg, &fonts.f_body);
                        let total_w = 16.0 + 10.0 + tw;
                        let x0 = cx - total_w * 0.5;
                        let (spin_x, text_r) = if rtl {
                            (
                                x0 + total_w - 8.0,
                                D2D_RECT_F {
                                    left: x0,
                                    top: cy - 10.0,
                                    right: x0 + tw + 4.0,
                                    bottom: cy + 10.0,
                                },
                            )
                        } else {
                            (
                                x0 + 8.0,
                                D2D_RECT_F {
                                    left: x0 + 26.0,
                                    top: cy - 10.0,
                                    right: x0 + total_w + 4.0,
                                    bottom: cy + 10.0,
                                },
                            )
                        };
                        let _ = draw_vec_spinner_ring(
                            &self.surface,
                            spin_x,
                            cy,
                            16.0,
                            t.accent,
                            self.spin_angle,
                        );
                        draw_dwrite_text(
                            &self.surface,
                            msg,
                            &fonts.f_body,
                            text_r,
                            t.text_secondary,
                        );
                    } else {
                        let (title, sub) = if self.fetch_failed {
                            (
                                self.lang.t("weather.error_title"),
                                self.lang.t("weather.error_sub"),
                            )
                        } else {
                            (
                                self.lang.t("weather.choose_city"),
                                self.lang.t("weather.search_empty_sub"),
                            )
                        };
                        draw_dwrite_text(
                            &self.surface,
                            title,
                            &fonts.f_msg_title,
                            D2D_RECT_F {
                                left: sb.left + 8.0,
                                top: sb.top + 18.0,
                                right: sb.right - 8.0,
                                bottom: sb.top + 38.0,
                            },
                            t.text,
                        );
                        draw_dwrite_text(
                            &self.surface,
                            sub,
                            &fonts.f_msg_sub,
                            D2D_RECT_F {
                                left: sb.left + 8.0,
                                top: sb.top + 42.0,
                                right: sb.right - 8.0,
                                bottom: sb.bottom,
                            },
                            t.text_secondary,
                        );
                    }
                }

                // --- Saved Cities Section ---
                if let (Some(ch), Some(cg)) = (layout.cities_header, layout.cities_group) {
                    draw_dwrite_text(
                        &self.surface,
                        self.lang.t("weather.saved_cities"),
                        &fonts.f_section,
                        ch,
                        t.text_secondary,
                    );

                    if let Some(ar) = layout.add_city_btn {
                        let is_hov = self.hovered == Some(WfHit::AddCityBtn);
                        let is_pr = self.pressed == Some(WfHit::AddCityBtn);
                        if is_pr || is_hov {
                            let bg = if is_pr {
                                t.control_pressed
                            } else {
                                t.surface_hover
                            };
                            if let Ok(ab) = self.surface.get_or_create_brush(bg) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: ar,
                                        radiusX: 7.0,
                                        radiusY: 7.0,
                                    },
                                    &ab,
                                );
                            }
                        }
                        let cy = (ar.top + ar.bottom) * 0.5;
                        let (plus_x, txt_r) = if rtl {
                            (
                                ar.right - 12.5,
                                D2D_RECT_F {
                                    left: ar.left + 6.0,
                                    top: ar.top,
                                    right: ar.right - 22.0,
                                    bottom: ar.bottom,
                                },
                            )
                        } else {
                            (
                                ar.left + 12.5,
                                D2D_RECT_F {
                                    left: ar.left + 22.0,
                                    top: ar.top,
                                    right: ar.right - 6.0,
                                    bottom: ar.bottom,
                                },
                            )
                        };
                        draw_vec_plus(&self.surface, plus_x, cy, 9.0, t.accent);
                        draw_dwrite_text(
                            &self.surface,
                            add_txt,
                            &fonts.f_small_semi,
                            txt_r,
                            t.accent,
                        );
                    }

                    draw_inset_group(&self.surface, cg, t, 1.0);

                    for (i, city) in self
                        .cfg
                        .saved_cities
                        .iter()
                        .take(layout.city_rows.len())
                        .enumerate()
                    {
                        let row_r = layout.city_rows[i];
                        if i > 0 {
                            draw_inset_row_divider(
                                &self.surface,
                                cg.left + 12.0,
                                cg.right - 12.0,
                                row_r.top,
                                t,
                                1.0,
                            );
                        }
                        let is_primary = self.cfg.is_primary_city(city);
                        let row_hovered = matches!(
                            self.hovered,
                            Some(WfHit::SavedCityRow(idx)) | Some(WfHit::SavedCityRemove(idx))
                                if idx == i
                        );
                        let rem_hovered = self.hovered == Some(WfHit::SavedCityRemove(i));
                        let row_pressed = self.pressed == Some(WfHit::SavedCityRow(i));

                        if row_pressed || row_hovered {
                            let bg = if row_pressed {
                                t.control_pressed
                            } else {
                                t.surface_hover
                            };
                            if let Ok(rb) = self.surface.get_or_create_brush(bg) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: D2D_RECT_F {
                                            left: row_r.left + 2.0,
                                            top: row_r.top + 2.0,
                                            right: row_r.right - 2.0,
                                            bottom: row_r.bottom - 2.0,
                                        },
                                        radiusX: 8.0,
                                        radiusY: 8.0,
                                    },
                                    &rb,
                                );
                            }
                        }

                        let row_cy = (row_r.top + row_r.bottom) * 0.5;
                        let rl = PAD;
                        let rr = self.w_dip - PAD;

                        if is_primary {
                            let chk_x = if rtl {
                                self.w_dip - (rl + 18.0)
                            } else {
                                rl + 18.0
                            };
                            let _ = draw_vec_check(&self.surface, chk_x, row_cy, 12.0, t.accent);
                        }

                        let name_r = m(D2D_RECT_F {
                            left: rl + 34.0,
                            top: row_r.top,
                            right: rr - 110.0,
                            bottom: row_r.bottom,
                        });
                        draw_dwrite_text(
                            &self.surface,
                            &city.name,
                            if is_primary {
                                &fonts.f_body_semi
                            } else {
                                &fonts.f_body
                            },
                            name_r,
                            t.text,
                        );

                        let cached_city = get_cached_weather(
                            city.latitude,
                            city.longitude,
                            self.cfg.use_fahrenheit,
                        );

                        if row_hovered {
                            if let Some(cs) = cached_city {
                                let t_txt = format_temperature(cs.temp);
                                let tr = m(D2D_RECT_F {
                                    left: rr - 96.0,
                                    top: row_r.top,
                                    right: rr - 42.0,
                                    bottom: row_r.bottom,
                                });
                                draw_dwrite_text(
                                    &self.surface,
                                    &t_txt,
                                    &fonts.f_semi_trail,
                                    tr,
                                    t.text,
                                );
                            }
                            if let Some(&rem_r) = layout.city_remove_btns.get(i) {
                                let rem_bg = if rem_hovered {
                                    t.danger_glass_hover
                                } else {
                                    t.surface_hover
                                };
                                let rad = (rem_r.right - rem_r.left) * 0.5;
                                if let Ok(rb) = self.surface.get_or_create_brush(rem_bg) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: rem_r,
                                            radiusX: rad,
                                            radiusY: rad,
                                        },
                                        &rb,
                                    );
                                }
                                draw_vec_close_x(
                                    &self.surface,
                                    (rem_r.left + rem_r.right) * 0.5,
                                    (rem_r.top + rem_r.bottom) * 0.5,
                                    8.0,
                                    if rem_hovered {
                                        t.danger_text
                                    } else {
                                        t.text_secondary
                                    },
                                );
                            }
                        } else if let Some(cs) = cached_city {
                            let gx = if rtl {
                                self.w_dip - (rr - 80.0)
                            } else {
                                rr - 80.0
                            };
                            draw_weather_glyph(
                                &self.surface,
                                cs.icon_kind(),
                                gx,
                                row_cy,
                                16.0,
                                t.text,
                                t.accent,
                            );
                            let t_txt = format_temperature(cs.temp);
                            let tr = m(D2D_RECT_F {
                                left: rr - 62.0,
                                top: row_r.top,
                                right: rr - 14.0,
                                bottom: row_r.bottom,
                            });
                            draw_dwrite_text(
                                &self.surface,
                                &t_txt,
                                &fonts.f_semi_trail,
                                tr,
                                t.text,
                            );
                        }
                    }
                }

                // --- Footer attribution ---
                if let Some(foot_r) = layout.footer {
                    draw_dwrite_text(
                        &self.surface,
                        self.lang.t("weather.attribution"),
                        &fonts.f_footer,
                        foot_r,
                        color_with_alpha(t.text_secondary, 0.60),
                    );
                }
            }
            Some(())
        })();
        let _ = draw_result;
        drop(_opacity_layer);
        let _ = frame.finish_immediate(&self.surface);
    }
}

unsafe extern "system" fn wf_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        wf_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn wf_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_APP_WEATHER_DATA => {
            let res = PENDING_FORECAST.lock().ok().and_then(|mut g| g.take());
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if let Some((gen, payload)) = res {
                            if gen != st.fetch_gen {
                                return;
                            }
                            st.loading = false;
                            match payload {
                                Ok(snap) => {
                                    st.snap = Some(snap);
                                    st.fetch_failed = false;
                                }
                                Err(_) => {
                                    st.fetch_failed = true;
                                }
                            }
                            st.sync_height();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_WEATHER_SEARCH => {
            let res = PENDING_SEARCH.lock().ok().and_then(|mut g| g.take());
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if let Some((gen, payload)) = res {
                            if gen != st.search_gen {
                                return;
                            }
                            st.searching = false;
                            match payload {
                                Ok(list) => {
                                    if list.is_empty() {
                                        st.search_msg = SearchMsg::NotFound;
                                    } else {
                                        st.search_msg = SearchMsg::None;
                                    }
                                    st.results = list;
                                }
                                Err(e) => {
                                    let _ = redact_sensitive_text(&e);
                                    st.results.clear();
                                    st.search_msg = SearchMsg::Failed;
                                }
                            }
                            st.sync_height();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_WEATHER_LOCALIZE => {
            let batch = PENDING_LOCALIZE.lock().ok().and_then(|mut g| g.take());
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.localizing = false;
                        if let Some(items) = batch {
                            let code = st.lang.code();
                            let mut any_changed = false;
                            for (lat, lon, res) in items {
                                match res {
                                    Ok(Some(loc)) => {
                                        let sub = loc.subtitle();
                                        if st.cfg.apply_localized_city(
                                            lat,
                                            lon,
                                            Some((&loc.name, &sub)),
                                            code,
                                        ) {
                                            any_changed = true;
                                        }
                                    }
                                    Ok(None) => {
                                        if st.cfg.apply_localized_city(lat, lon, None, code) {
                                            any_changed = true;
                                        }
                                    }
                                    Err(e) => {
                                        let _ = redact_sensitive_text(&e);
                                    }
                                }
                            }
                            if any_changed {
                                st.cfg_dirty = true;
                                st.sync_height();
                                st.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_SEARCH_DEBOUNCE_ID {
                let _ = KillTimer(hwnd, TIMER_SEARCH_DEBOUNCE_ID);
                WF_ST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.search_mode {
                                st.spawn_search(false);
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            WF_ST.with(|c| {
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
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.tracking_mouse = false;
                        if st.hovered.is_some() || st.pressed.is_some() {
                            st.hovered = None;
                            st.pressed = None;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                WF_ST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.dpi = new_dpi;
                            st.x_px = r.left;
                            st.target_y_px = r.top;
                            st.y_px = r.top;
                            st.last_applied_y_px = r.top;
                            st.w_px = (st.w_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (st.h_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            let rad_px = (st.tokens.radius_popover * new_dpi / 96.0).round() as i32;
                            if let Some(ref bd) = st.backdrop {
                                bd.sync_pair_rounded(
                                    hwnd,
                                    HWND_TOPMOST,
                                    st.x_px,
                                    st.y_px,
                                    st.w_px,
                                    st.h_px,
                                    rad_px,
                                    SWP_NOZORDER | SWP_NOACTIVATE,
                                    true,
                                );
                            } else {
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND::default(),
                                    st.x_px,
                                    st.y_px,
                                    st.w_px,
                                    st.h_px,
                                    SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            }
                            let _ = st.surface.resize(st.w_px as u32, st.h_px as u32, new_dpi);
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let hit = st.hit_test(x, y);
                        if st.pressed != hit {
                            st.pressed = hit;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut kill_search_timer = false;
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let was_pressed = st.pressed.take();
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let hit = st.hit_test(x, y);
                        if hit.is_none() || hit != was_pressed {
                            st.render();
                            return;
                        }
                        match hit {
                            Some(WfHit::UnitSeg(want_fahr)) => {
                                if st.cfg.use_fahrenheit != want_fahr {
                                    st.cfg.use_fahrenheit = want_fahr;
                                    st.cfg_dirty = true;
                                    let target = if want_fahr { 1.0 } else { 0.0 };
                                    if st.tokens.motion.enabled {
                                        st.unit_spring.set_target(target);
                                        st.mark_animating();
                                    } else {
                                        st.unit_spring.snap(target);
                                    }
                                    st.spawn_fetch();
                                    st.render();
                                } else {
                                    st.render();
                                }
                            }
                            Some(WfHit::Refresh) => {
                                st.spawn_fetch();
                                st.render();
                            }
                            Some(WfHit::ToggleSearch) | Some(WfHit::AddCityBtn) => {
                                kill_search_timer = true;
                                st.enter_search_mode(None);
                            }
                            Some(WfHit::BackBtn) => {
                                kill_search_timer = true;
                                st.search_mode = false;
                                st.searching = false;
                                st.search_msg = SearchMsg::None;
                                st.hovered = None;
                                st.sync_height();
                                st.render();
                            }
                            Some(WfHit::SearchClear) => {
                                kill_search_timer = true;
                                st.query.clear();
                                st.results.clear();
                                st.searching = false;
                                st.search_msg = SearchMsg::None;
                                st.sync_height();
                                st.render();
                            }
                            Some(WfHit::ResultRow(idx)) => {
                                if let Some(loc) = st.results.get(idx).cloned() {
                                    kill_search_timer = true;
                                    st.cfg.add_or_select_city(
                                        SavedWeatherCity {
                                            name: loc.name.clone(),
                                            subtitle: loc.subtitle(),
                                            latitude: loc.latitude,
                                            longitude: loc.longitude,
                                            name_lang: st.lang.code().to_string(),
                                        },
                                        true,
                                    );
                                    st.cfg_dirty = true;
                                    st.search_mode = false;
                                    st.searching = false;
                                    st.search_msg = SearchMsg::None;
                                    st.results.clear();
                                    st.query.clear();
                                    st.hovered = None;
                                    st.snap = get_cached_weather(
                                        st.cfg.latitude,
                                        st.cfg.longitude,
                                        st.cfg.use_fahrenheit,
                                    );
                                    st.sync_height();
                                    if st.snap.is_none() {
                                        st.spawn_fetch();
                                    }
                                    st.render();
                                }
                            }
                            Some(WfHit::SavedCityRow(idx)) => {
                                if st.cfg.select_saved_city(idx) {
                                    st.cfg_dirty = true;
                                    st.snap = get_cached_weather(
                                        st.cfg.latitude,
                                        st.cfg.longitude,
                                        st.cfg.use_fahrenheit,
                                    );
                                    st.sync_height();
                                    if st.snap.is_none() {
                                        st.spawn_fetch();
                                    }
                                    st.render();
                                } else {
                                    st.render();
                                }
                            }
                            Some(WfHit::SavedCityRemove(idx)) if st.cfg.remove_saved_city(idx) => {
                                st.cfg_dirty = true;
                                st.hovered = None;
                                if st.cfg.has_coords {
                                    st.snap = get_cached_weather(
                                        st.cfg.latitude,
                                        st.cfg.longitude,
                                        st.cfg.use_fahrenheit,
                                    );
                                    if st.snap.is_none() {
                                        st.spawn_fetch();
                                    }
                                } else {
                                    st.snap = None;
                                    st.search_mode = true;
                                }
                                st.sync_height();
                                st.render();
                            }
                            _ => {
                                st.render();
                            }
                        }
                    }
                }
            });
            if kill_search_timer {
                let _ = KillTimer(hwnd, TIMER_SEARCH_DEBOUNCE_ID);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                if !ch.is_control() {
                    let mut arm_debounce = false;
                    WF_ST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                if !st.search_mode {
                                    st.enter_search_mode(Some(ch));
                                    arm_debounce = true;
                                } else if st.query.chars().count() < 48 {
                                    st.query.push(ch);
                                    st.search_msg = SearchMsg::None;
                                    st.render();
                                    arm_debounce = true;
                                }
                            }
                        }
                    });
                    if arm_debounce {
                        let _ = SetTimer(hwnd, TIMER_SEARCH_DEBOUNCE_ID, SEARCH_DEBOUNCE_MS, None);
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let mut arm_debounce = false;
            let mut kill_timer = false;
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            if st.search_mode && st.cfg.has_coords {
                                kill_timer = true;
                                st.search_mode = false;
                                st.searching = false;
                                st.search_msg = SearchMsg::None;
                                st.hovered = None;
                                st.sync_height();
                                st.render();
                            } else {
                                st.request_close();
                            }
                        } else if vk == VK_BACK.0 && st.search_mode {
                            if st.query.pop().is_some() {
                                st.search_msg = SearchMsg::None;
                                if st.query.trim().is_empty() {
                                    kill_timer = true;
                                    st.results.clear();
                                    st.searching = false;
                                    st.sync_height();
                                } else {
                                    arm_debounce = true;
                                }
                                st.render();
                            }
                        } else if vk == VK_RETURN.0 && st.search_mode {
                            kill_timer = true;
                            st.spawn_search(true);
                        }
                    }
                }
            });
            if kill_timer {
                let _ = KillTimer(hwnd, TIMER_SEARCH_DEBOUNCE_ID);
            } else if arm_debounce {
                let _ = SetTimer(hwnd, TIMER_SEARCH_DEBOUNCE_ID, SEARCH_DEBOUNCE_MS, None);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if state != WA_INACTIVE {
                            st.activated = true;
                        } else if st.activated && st.opened_at.elapsed().as_millis() > 150 {
                            st.request_close();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = KillTimer(hwnd, TIMER_SEARCH_DEBOUNCE_ID);
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_SEARCH_DEBOUNCE_ID);
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.closed = true;
                        st.destroyed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Shows the glass Weather Flyout below the TopBar. Returns `Some(updated_weather_config)` if the user changed city, unit, or localized city names.
pub fn show_weather_flyout(
    anchor_x_px: i32,
    anchor_y_px: i32,
    cfg: &WeatherConfig,
    lang: UiLang,
    theme: &ThemeConfig,
) -> Option<WeatherConfig> {
    if WEATHER_OPEN.swap(true, Ordering::SeqCst) {
        return None;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            WEATHER_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return None;
        };
        WF_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(wf_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellWeatherFlyout"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellWeatherFlyout"),
            w!("Weather"),
            WS_POPUP,
            0,
            0,
            10,
            10,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return None;
        };

        let tokens = DesignTokens::from_theme(theme);
        let mon = monitor_from_point(POINT {
            x: anchor_x_px,
            y: anchor_y_px,
        });
        let dpi = mon.dpi;
        let mut synced_cfg = cfg.clone();
        synced_cfg.ensure_synced();
        let w_dip = FLYOUT_W_DIP;
        let cached = if synced_cfg.has_coords {
            get_cached_weather(
                synced_cfg.latitude,
                synced_cfg.longitude,
                synced_cfg.use_fahrenheit,
            )
        } else {
            None
        };
        let search_mode = !synced_cfg.has_coords;
        let init_layout = compute_wf_layout(&WfLayoutInput {
            w: w_dip,
            rtl: lang.is_rtl(),
            search_mode,
            has_back: synced_cfg.has_coords,
            has_snap: cached.is_some(),
            has_subtitle: !synced_cfg.city_subtitle.trim().is_empty(),
            forecast_days: cached.as_ref().map(|s| s.daily.len().min(5)).unwrap_or(0),
            saved_cities: synced_cfg
                .saved_cities
                .len()
                .min(WeatherConfig::MAX_SAVED_CITIES),
            can_add_city: synced_cfg.saved_cities.len() < WeatherConfig::MAX_SAVED_CITIES,
            add_btn_w: 96.0,
            results: 0,
            search_body: SearchBody::Empty,
        });
        let init_h = init_layout.height;
        let w_px = (w_dip * dpi / 96.0).round() as i32;
        let h_px = (init_h * dpi / 96.0).round() as i32;
        let margin_px = (8.0 * dpi / 96.0).round() as i32;
        let (x_px, target_y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            anchor_x_px,
            anchor_y_px,
            w_px,
            h_px,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );

        let backdrop = GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled);
        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
            if let Some(ref bd) = backdrop {
                bd.hide();
            }
            let _ = DestroyWindow(hwnd);
            return None;
        };

        let motion_on = tokens.motion.enabled;
        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if motion_on {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let unit_init = if synced_cfg.use_fahrenheit { 1.0 } else { 0.0 };
        let unit_spring = Spring::new(unit_init, tokens.motion.snappy_spring);

        let rad_px = (tokens.radius_popover * dpi / 96.0).round() as i32;
        let start_y_px = if motion_on {
            target_y_px - (12.0 * dpi / 96.0).round() as i32
        } else {
            target_y_px
        };
        let alive = Arc::new(AtomicBool::new(true));

        let mut st = WeatherFlyoutState {
            hwnd,
            backdrop,
            surface,
            cached_fonts: RefCell::new(None),
            tokens,
            lang,
            dpi,
            monitor_work_rect: mon.work_rect,
            anchor_x_px,
            anchor_y_px,
            w_dip,
            h_dip: init_h,
            x_px,
            y_px: start_y_px,
            target_y_px,
            last_applied_y_px: start_y_px,
            w_px,
            h_px,
            tracking_mouse: false,
            cfg: synced_cfg.clone(),
            cfg_dirty: false,
            snap: cached.clone(),
            loading: false,
            fetch_failed: false,
            searching: false,
            search_mode,
            fetch_gen: 0,
            search_gen: 0,
            query: String::new(),
            results: Vec::new(),
            search_msg: SearchMsg::None,
            hovered: None,
            pressed: None,
            open_spring,
            unit_spring,
            spin_angle: 0.0,
            add_btn_w: Cell::new(96.0),
            localizing: false,
            closing: false,
            animating: motion_on,
            last_frame: Instant::now(),
            activated: false,
            opened_at: Instant::now(),
            closed: false,
            destroyed: false,
            alive: Arc::clone(&alive),
        };
        if synced_cfg.has_coords && cached.is_none() {
            st.spawn_fetch();
        }
        st.spawn_localize_if_needed();

        let _ = SetWindowTextW(hwnd, w!("GlassShell Weather"));
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x_px,
            start_y_px,
            w_px,
            h_px,
            SWP_NOACTIVATE,
        );
        st.render();
        WF_ST.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);

        WF_ST.with(|c| {
            if let Some(ref st_ref) = *c.borrow() {
                if let Some(ref bd) = st_ref.backdrop {
                    bd.sync_pair_rounded(
                        hwnd,
                        HWND_TOPMOST,
                        x_px,
                        start_y_px,
                        w_px,
                        h_px,
                        rad_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        true,
                    );
                } else {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        x_px,
                        start_y_px,
                        w_px,
                        h_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        });
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

        let mut msg = MSG::default();
        let mut quit_received = false;
        loop {
            let (closed, animating) = WF_ST.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|s| (s.closed, s.animating))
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
                    let closed_now = WF_ST.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().map(|s| s.closed))
                            .unwrap_or(true)
                    });
                    if closed_now {
                        break;
                    }
                }
                if quit_received {
                    break;
                }
                let still = WF_ST.with(|c| {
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
                if still {
                    glass_gfx::wait_for_vblank_or_fallback();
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
                    let closed_now = WF_ST.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().map(|s| s.closed))
                            .unwrap_or(true)
                    });
                    if closed_now {
                        break;
                    }
                }
                if quit_received {
                    break;
                }
            }
        }

        alive.store(false, Ordering::Release);
        let (updated, already_destroyed) = WF_ST.with(|c| {
            c.borrow_mut()
                .take()
                .map(|s| (s.cfg_dirty.then_some(s.cfg), s.destroyed))
                .unwrap_or((None, false))
        });
        drop(_modal_guard);
        if !already_destroyed {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();
        updated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects_overlap(a: D2D_RECT_F, b: D2D_RECT_F) -> bool {
        let eps = 0.25;
        a.left + eps < b.right
            && b.left + eps < a.right
            && a.top + eps < b.bottom
            && b.top + eps < a.bottom
    }

    fn assert_in_bounds(r: D2D_RECT_F, w: f32, h: f32) {
        assert!(
            r.left >= -0.01 && r.right <= w + 0.01 && r.top >= -0.01 && r.bottom <= h + 0.01,
            "rect {r:?} out of bounds [0,{w}]x[0,{h}]"
        );
        assert!(
            r.right > r.left && r.bottom > r.top,
            "degenerate rect {r:?}"
        );
    }

    #[test]
    fn short_day_label_handles_valid_short_and_multibyte_utf8_dates_safely() {
        assert_eq!(short_day_label("2026-12-15", 0, UiLang::En), "Today");
        assert_eq!(short_day_label("2026-12-15", 0, UiLang::Ru), "Сегодня");
        assert_eq!(short_day_label("2026-12-15", 1, UiLang::En), "Tue");
        assert_eq!(short_day_label("2026-12-15", 1, UiLang::Uk), "Вт");
        assert_eq!(short_day_label("2026", 2, UiLang::En), "2026");
        // Multi-byte UTF-8 string whose byte length >= 10 with non-char-boundary indices 5/7/8/10
        assert_eq!(
            short_day_label("Дата: пятница", 1, UiLang::Ru),
            "Дата: пятница"
        );
        assert_eq!(short_day_label("2026-аб-вг", 2, UiLang::Ru), "2026-аб-вг");
    }

    #[test]
    fn weather_flyout_layout_main_mode_never_overlaps_and_mirrors_in_rtl() {
        for rtl in [false, true] {
            for has_snap in [false, true] {
                for days in 0..=5 {
                    for cities in 0..=8 {
                        let inp = WfLayoutInput {
                            w: FLYOUT_W_DIP,
                            rtl,
                            search_mode: false,
                            has_back: true,
                            has_snap,
                            has_subtitle: true,
                            forecast_days: if has_snap { days } else { 0 },
                            saved_cities: cities,
                            can_add_city: cities < WeatherConfig::MAX_SAVED_CITIES,
                            add_btn_w: 92.0,
                            results: 0,
                            search_body: SearchBody::Empty,
                        };
                        let layout = compute_wf_layout(&inp);
                        let mut interactives: Vec<D2D_RECT_F> = Vec::new();
                        for r in [
                            layout.unit_seg,
                            layout.refresh_btn,
                            layout.search_btn,
                            layout.add_city_btn,
                        ]
                        .into_iter()
                        .flatten()
                        {
                            assert_in_bounds(r, inp.w, layout.height);
                            interactives.push(r);
                        }
                        for &r in &layout.city_rows {
                            assert_in_bounds(r, inp.w, layout.height);
                            interactives.push(r);
                        }
                        for i in 0..interactives.len() {
                            for j in (i + 1)..interactives.len() {
                                assert!(
                                    !rects_overlap(interactives[i], interactives[j]),
                                    "main overlap rtl={rtl} snap={has_snap} days={days} cities={cities}: {:?} vs {:?}",
                                    interactives[i],
                                    interactives[j]
                                );
                            }
                        }
                    }
                }
            }
        }

        // Verify RTL mirror symmetry
        let sample = D2D_RECT_F {
            left: 16.0,
            top: 15.0,
            right: 80.0,
            bottom: 39.0,
        };
        let mirrored = mirror(sample, FLYOUT_W_DIP, true);
        assert!((mirrored.left - (FLYOUT_W_DIP - 80.0)).abs() < 1e-4);
        assert!((mirrored.right - (FLYOUT_W_DIP - 16.0)).abs() < 1e-4);
    }

    #[test]
    fn weather_flyout_layout_search_mode_never_overlaps() {
        for rtl in [false, true] {
            for body in [
                SearchBody::Empty,
                SearchBody::Searching,
                SearchBody::Message,
                SearchBody::Results,
            ] {
                for results in 0..=6 {
                    let inp = WfLayoutInput {
                        w: FLYOUT_W_DIP,
                        rtl,
                        search_mode: true,
                        has_back: true,
                        has_snap: false,
                        has_subtitle: false,
                        forecast_days: 0,
                        saved_cities: 0,
                        can_add_city: false,
                        add_btn_w: 92.0,
                        results,
                        search_body: body,
                    };
                    let layout = compute_wf_layout(&inp);
                    let mut interactives: Vec<D2D_RECT_F> = Vec::new();
                    for r in [layout.back_btn, layout.search_field].into_iter().flatten() {
                        assert_in_bounds(r, inp.w, layout.height);
                        interactives.push(r);
                    }
                    for &r in &layout.result_rows {
                        assert_in_bounds(r, inp.w, layout.height);
                        interactives.push(r);
                    }
                    for i in 0..interactives.len() {
                        for j in (i + 1)..interactives.len() {
                            assert!(
                                !rects_overlap(interactives[i], interactives[j]),
                                "search overlap rtl={rtl} body={body:?} results={results}: {:?} vs {:?}",
                                interactives[i],
                                interactives[j]
                            );
                        }
                    }
                }
            }
        }
    }
}
