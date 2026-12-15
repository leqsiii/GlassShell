use glass_core::{Spring, ThemeConfig, UiLang, WeatherConfig};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged, draw_specular_rim,
    draw_vec_moon, draw_vec_refresh, draw_vec_search, draw_vec_spinner_ring, draw_vec_sun,
    force_foreground_window, monitor_from_point, ActiveModalGuard, DesignTokens, FontWeight,
    GfxSurface, GlassBackdropWindow, PopupAlignX, PopupAlignY, TextAlign,
};
use glass_win_shell::{
    fetch_weather_forecast, get_cached_weather, search_weather_locations, store_cached_weather,
    wmo_code_to_icon, WeatherIconKind, WeatherLocation, WeatherSnapshot,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, IsWindow, LoadCursorW,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW, SetWindowPos, SetWindowTextW,
    ShowWindow, TranslateMessage, WaitMessage, HMENU, HWND_TOPMOST, IDC_ARROW, MSG, PM_REMOVE,
    SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP,
    WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT,
    WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_WEATHER_DATA: u32 = WM_APP + 141;
const WM_APP_WEATHER_SEARCH: u32 = WM_APP + 142;

static WEATHER_OPEN: AtomicBool = AtomicBool::new(false);
static PENDING_FORECAST: Mutex<Option<Result<WeatherSnapshot, String>>> = Mutex::new(None);
static PENDING_SEARCH: Mutex<Option<Result<Vec<WeatherLocation>, String>>> = Mutex::new(None);

/// Draws a crisp minimalist vector weather glyph for TopBar & Weather Flyout.
pub fn draw_weather_glyph(
    surface: &GfxSurface,
    kind: WeatherIconKind,
    cx: f32,
    cy: f32,
    sz: f32,
    color: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
) {
    let ctx = &surface.d2d_ctx;
    unsafe {
        match kind {
            WeatherIconKind::ClearDay => {
                let sun_c = D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.78,
                    b: 0.22,
                    a: color.a,
                };
                let _ = draw_vec_sun(surface, cx, cy, sz, sun_c);
            }
            WeatherIconKind::ClearNight => {
                let _ = draw_vec_moon(surface, cx, cy, sz * 0.92, color);
            }
            WeatherIconKind::PartlyCloudy => {
                let sun_c = D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.78,
                    b: 0.22,
                    a: color.a,
                };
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
                if let Ok(b) = surface.get_or_create_brush(accent) {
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
                let bolt_c = D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.76,
                    b: 0.18,
                    a: color.a,
                };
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WfHit {
    UnitToggle,
    Refresh,
    ToggleSearch,
    SearchBtn,
    ResultRow(usize),
}

struct WeatherFlyoutState {
    hwnd: HWND,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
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
    w_px: i32,
    h_px: i32,
    tracking_mouse: bool,
    cfg: WeatherConfig,
    cfg_dirty: bool,
    snap: Option<WeatherSnapshot>,
    loading: bool,
    searching: bool,
    search_mode: bool,
    query: String,
    results: Vec<WeatherLocation>,
    error_msg: Option<String>,
    hovered: Option<WfHit>,
    open_spring: Spring,
    spin_angle: f32,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    activated: bool,
    opened_at: Instant,
    closed: bool,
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
    if let (Some(day), Some(month)) = (iso_date.get(8..10), iso_date.get(5..7)) {
        // Format DD.MM compactly
        format!("{day}.{month}")
    } else {
        iso_date.to_string()
    }
}

impl WeatherFlyoutState {
    fn target_height(&self) -> f32 {
        if self.search_mode {
            let rows_h = if self.results.is_empty() {
                44.0
            } else {
                (self.results.len().min(5) as f32) * 38.0 + 6.0
            };
            116.0 + rows_h
        } else if self.snap.is_some() {
            286.0
        } else {
            162.0
        }
    }

    fn sync_height(&mut self) {
        let next_h = self.target_height();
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
        self.y_px = ny;
        self.w_px = nw;
        self.h_px = nh;
        let _ = self
            .surface
            .resize(self.w_px.max(1) as u32, self.h_px.max(1) as u32, self.dpi);
        let rad_px = (self.tokens.radius_window * self.dpi / 96.0).round() as i32;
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
        self.loading = true;
        self.error_msg = None;
        self.mark_animating();
        let hwnd_raw = self.hwnd.0 as isize;
        let lat = self.cfg.latitude;
        let lon = self.cfg.longitude;
        let fahr = self.cfg.use_fahrenheit;
        std::thread::spawn(move || {
            let res = fetch_weather_forecast(lat, lon, fahr);
            if let Ok(ref s) = res {
                store_cached_weather(lat, lon, s.clone());
            }
            if let Ok(mut g) = PENDING_FORECAST.lock() {
                *g = Some(res);
            }
            unsafe {
                let h = HWND(hwnd_raw as *mut _);
                if IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_WEATHER_DATA, WPARAM(0), LPARAM(0));
                }
            }
        });
    }

    fn spawn_search(&mut self) {
        let q = self.query.trim().to_string();
        if q.chars().count() < 2 {
            self.error_msg = Some(self.lang.t("weather.min_chars").to_string());
            self.render();
            return;
        }
        self.searching = true;
        self.error_msg = None;
        self.mark_animating();
        self.render();
        let hwnd_raw = self.hwnd.0 as isize;
        let lang = self.lang;
        std::thread::spawn(move || {
            let res = search_weather_locations(&q, lang);
            if let Ok(mut g) = PENDING_SEARCH.lock() {
                *g = Some(res);
            }
            unsafe {
                let h = HWND(hwnd_raw as *mut _);
                if IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_WEATHER_SEARCH, WPARAM(0), LPARAM(0));
                }
            }
        });
    }

    fn unit_btn_rect(&self) -> D2D_RECT_F {
        if self.lang.is_rtl() {
            D2D_RECT_F {
                left: 72.0,
                top: 12.0,
                right: 106.0,
                bottom: 36.0,
            }
        } else {
            D2D_RECT_F {
                left: self.w_dip - 106.0,
                top: 12.0,
                right: self.w_dip - 72.0,
                bottom: 36.0,
            }
        }
    }
    fn refresh_btn_rect(&self) -> D2D_RECT_F {
        if self.lang.is_rtl() {
            D2D_RECT_F {
                left: 42.0,
                top: 12.0,
                right: 68.0,
                bottom: 36.0,
            }
        } else {
            D2D_RECT_F {
                left: self.w_dip - 68.0,
                top: 12.0,
                right: self.w_dip - 42.0,
                bottom: 36.0,
            }
        }
    }
    fn search_toggle_rect(&self) -> D2D_RECT_F {
        if self.lang.is_rtl() {
            D2D_RECT_F {
                left: 12.0,
                top: 12.0,
                right: 38.0,
                bottom: 36.0,
            }
        } else {
            D2D_RECT_F {
                left: self.w_dip - 38.0,
                top: 12.0,
                right: self.w_dip - 12.0,
                bottom: 36.0,
            }
        }
    }
    fn search_go_rect(&self) -> D2D_RECT_F {
        if self.lang.is_rtl() {
            D2D_RECT_F {
                left: 14.0,
                top: 52.0,
                right: 78.0,
                bottom: 84.0,
            }
        } else {
            D2D_RECT_F {
                left: self.w_dip - 78.0,
                top: 52.0,
                right: self.w_dip - 14.0,
                bottom: 84.0,
            }
        }
    }
    fn result_row_rect(&self, idx: usize) -> D2D_RECT_F {
        let top = 96.0 + idx as f32 * 38.0;
        D2D_RECT_F {
            left: 12.0,
            top,
            right: self.w_dip - 12.0,
            bottom: top + 34.0,
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<WfHit> {
        if rect_hit(self.unit_btn_rect(), x, y) {
            return Some(WfHit::UnitToggle);
        }
        if rect_hit(self.refresh_btn_rect(), x, y) {
            return Some(WfHit::Refresh);
        }
        if rect_hit(self.search_toggle_rect(), x, y) {
            return Some(WfHit::ToggleSearch);
        }
        if self.search_mode {
            if rect_hit(self.search_go_rect(), x, y) {
                return Some(WfHit::SearchBtn);
            }
            for i in 0..self.results.len().min(5) {
                if rect_hit(self.result_row_rect(i), x, y) {
                    return Some(WfHit::ResultRow(i));
                }
            }
        }
        None
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0005, 0.02);
        self.last_frame = now;
        let still_open = self.tokens.motion.step_spring(&mut self.open_spring, dt);
        if self.closing && self.open_spring.value <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }
        if self.loading || self.searching {
            self.spin_angle = (self.spin_angle + dt * 5.2) % std::f32::consts::TAU;
        }
        if let Some(ref bd) = self.backdrop {
            if self.closing && self.open_spring.value <= 0.25 {
                bd.hide();
            }
        }
        self.render();
        self.animating = still_open || self.loading || self.searching || self.closing;
    }

    fn render(&self) {
        let ctx = &self.surface.d2d_ctx;
        let t = &self.tokens;
        let a = self.open_spring.value.clamp(0.0, 1.0);
        let ts = t.text_scale.clamp(0.85, 1.35);
        let rtl = self.lang.is_rtl();

        let frame = self.surface.begin_frame_guard();
        unsafe {
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let top_c = color_with_alpha(t.surface_elevated, a);
            let bot_c = color_with_alpha(t.surface_glass, a);
            let card_c = color_with_alpha(t.card, a);
            let idle_c = color_with_alpha(t.surface_idle, a);
            let hov_c = color_with_alpha(t.surface_hover, a);
            let text_c = color_with_alpha(t.text, 0.98 * a);
            let muted_c = color_with_alpha(t.muted, 0.90 * a);
            let accent_c = color_with_alpha(t.accent, a);

            let Ok(bg_b) = self
                .surface
                .get_or_create_vertical_gradient(top_c, bot_c, 0.0, self.h_dip)
            else {
                let _ = frame.finish_immediate(&self.surface);
                return;
            };
            let Ok(card_b) = self.surface.get_or_create_brush(card_c) else {
                return;
            };
            let Ok(idle_b) = self.surface.get_or_create_brush(idle_c) else {
                return;
            };
            let Ok(hov_b) = self.surface.get_or_create_brush(hov_c) else {
                return;
            };
            let Ok(text_b) = self.surface.get_or_create_brush(text_c) else {
                return;
            };
            let Ok(muted_b) = self.surface.get_or_create_brush(muted_c) else {
                return;
            };
            let Ok(accent_b) = self.surface.get_or_create_brush(accent_c) else {
                return;
            };

            let Ok(f_title) = self.surface.create_font_ex(
                13.0 * ts,
                FontWeight::SemiBold,
                TextAlign::Leading,
                rtl,
            ) else {
                return;
            };
            let Ok(f_temp) =
                self.surface
                    .create_font_ex(34.0 * ts, FontWeight::Bold, TextAlign::Leading, rtl)
            else {
                return;
            };
            let Ok(f_reg) =
                self.surface
                    .create_font_ex(12.0 * ts, FontWeight::Medium, TextAlign::Leading, rtl)
            else {
                return;
            };
            let Ok(f_sm) = self.surface.create_font_ex(
                10.8 * ts,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
            ) else {
                return;
            };
            let Ok(f_ctr) = self.surface.create_font_ex(
                11.0 * ts,
                FontWeight::SemiBold,
                TextAlign::Center,
                rtl,
            ) else {
                return;
            };
            let Ok(f_sm_ctr) =
                self.surface
                    .create_font_ex(10.2 * ts, FontWeight::Regular, TextAlign::Center, rtl)
            else {
                return;
            };

            let outer_rect = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: self.w_dip - 0.5,
                bottom: self.h_dip - 0.5,
            };
            let outer_rr = D2D1_ROUNDED_RECT {
                rect: outer_rect,
                radiusX: t.radius_window,
                radiusY: t.radius_window,
            };
            ctx.FillRoundedRectangle(&outer_rr, &bg_b);
            draw_specular_rim(&self.surface, outer_rect, t.radius_window, t, 0.72 * a);

            // Header: City name or "Weather" + Unit (°C/°F) + Refresh + Search buttons
            let hdr_title = if self.cfg.city_name.is_empty() {
                self.lang.t("weather.title")
            } else {
                self.cfg.city_name.as_str()
            };
            let hw: Vec<u16> = hdr_title.encode_utf16().collect();
            let hdr_rect = if rtl {
                D2D_RECT_F {
                    left: 112.0,
                    top: 13.0,
                    right: self.w_dip - 14.0,
                    bottom: 35.0,
                }
            } else {
                D2D_RECT_F {
                    left: 14.0,
                    top: 13.0,
                    right: self.w_dip - 112.0,
                    bottom: 35.0,
                }
            };
            ctx.DrawText(
                &hw,
                &f_title,
                &hdr_rect,
                &text_b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            // °C / °F pill
            let ur = self.unit_btn_rect();
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: ur,
                    radiusX: 6.0,
                    radiusY: 6.0,
                },
                if self.hovered == Some(WfHit::UnitToggle) {
                    &hov_b
                } else {
                    &idle_b
                },
            );
            let unit_txt = if self.cfg.use_fahrenheit {
                "°F"
            } else {
                "°C"
            };
            let uw: Vec<u16> = unit_txt.encode_utf16().collect();
            ctx.DrawText(
                &uw,
                &f_ctr,
                &ur,
                &text_b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            // Refresh button
            let rr = self.refresh_btn_rect();
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: rr,
                    radiusX: 6.0,
                    radiusY: 6.0,
                },
                if self.hovered == Some(WfHit::Refresh) {
                    &hov_b
                } else {
                    &idle_b
                },
            );
            if self.loading {
                let _ = draw_vec_spinner_ring(
                    &self.surface,
                    (rr.left + rr.right) * 0.5,
                    (rr.top + rr.bottom) * 0.5,
                    13.0,
                    accent_c,
                    self.spin_angle,
                );
            } else {
                let _ = draw_vec_refresh(
                    &self.surface,
                    (rr.left + rr.right) * 0.5,
                    (rr.top + rr.bottom) * 0.5,
                    12.5,
                    text_c,
                    0.0,
                );
            }

            // Search / Change city button
            let sr = self.search_toggle_rect();
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: sr,
                    radiusX: 6.0,
                    radiusY: 6.0,
                },
                if self.search_mode {
                    &accent_b
                } else if self.hovered == Some(WfHit::ToggleSearch) {
                    &hov_b
                } else {
                    &idle_b
                },
            );
            let search_ic_col = if self.search_mode {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.98 * a,
                }
            } else {
                text_c
            };
            let _ = draw_vec_search(
                &self.surface,
                (sr.left + sr.right) * 0.5,
                (sr.top + sr.bottom) * 0.5,
                12.5,
                search_ic_col,
            );

            if self.search_mode {
                // Inline city / town / village search bar
                let box_r = if rtl {
                    D2D_RECT_F {
                        left: 84.0,
                        top: 52.0,
                        right: self.w_dip - 14.0,
                        bottom: 84.0,
                    }
                } else {
                    D2D_RECT_F {
                        left: 14.0,
                        top: 52.0,
                        right: self.w_dip - 84.0,
                        bottom: 84.0,
                    }
                };
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: box_r,
                        radiusX: 8.0,
                        radiusY: 8.0,
                    },
                    &idle_b,
                );
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: box_r,
                        radiusX: 8.0,
                        radiusY: 8.0,
                    },
                    &accent_b,
                    1.0,
                    None,
                );

                let placeholder = self.lang.t("weather.search_placeholder");
                let shown = if self.query.is_empty() {
                    placeholder.to_string()
                } else {
                    format!("{}|", self.query)
                };
                let qw: Vec<u16> = shown.encode_utf16().collect();
                ctx.DrawText(
                    &qw,
                    &f_reg,
                    &D2D_RECT_F {
                        left: box_r.left + 10.0,
                        top: box_r.top + 6.0,
                        right: box_r.right - 8.0,
                        bottom: box_r.bottom - 4.0,
                    },
                    if self.query.is_empty() {
                        &muted_b
                    } else {
                        &text_b
                    },
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                // Search submit button
                let go_r = self.search_go_rect();
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: go_r,
                        radiusX: 8.0,
                        radiusY: 8.0,
                    },
                    &accent_b,
                );
                let go_lbl = self.lang.t("weather.find");
                let gw: Vec<u16> = go_lbl.encode_utf16().collect();
                if let Ok(wb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.98 * a,
                }) {
                    ctx.DrawText(
                        &gw,
                        &f_ctr,
                        &go_r,
                        &wb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                if self.searching {
                    let msg = self.lang.t("weather.searching");
                    let mw: Vec<u16> = msg.encode_utf16().collect();
                    ctx.DrawText(
                        &mw,
                        &f_sm,
                        &D2D_RECT_F {
                            left: 16.0,
                            top: 100.0,
                            right: self.w_dip - 16.0,
                            bottom: 130.0,
                        },
                        &muted_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                } else if let Some(ref err) = self.error_msg {
                    let ew: Vec<u16> = err.encode_utf16().collect();
                    ctx.DrawText(
                        &ew,
                        &f_sm,
                        &D2D_RECT_F {
                            left: 16.0,
                            top: 100.0,
                            right: self.w_dip - 16.0,
                            bottom: 132.0,
                        },
                        &muted_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                } else if self.results.is_empty() {
                    let hint = self.lang.t("weather.search_hint");
                    let hw: Vec<u16> = hint.encode_utf16().collect();
                    ctx.DrawText(
                        &hw,
                        &f_sm,
                        &D2D_RECT_F {
                            left: 16.0,
                            top: 100.0,
                            right: self.w_dip - 16.0,
                            bottom: 132.0,
                        },
                        &muted_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                } else {
                    for (i, loc) in self.results.iter().take(5).enumerate() {
                        let r = self.result_row_rect(i);
                        let bg = if self.hovered == Some(WfHit::ResultRow(i)) {
                            &hov_b
                        } else {
                            &idle_b
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: r,
                                radiusX: 7.0,
                                radiusY: 7.0,
                            },
                            bg,
                        );
                        let nw: Vec<u16> = loc.name.encode_utf16().collect();
                        ctx.DrawText(
                            &nw,
                            &f_reg,
                            &D2D_RECT_F {
                                left: r.left + 10.0,
                                top: r.top + 2.0,
                                right: r.right - 10.0,
                                bottom: r.top + 19.0,
                            },
                            &text_b,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                        let sub = loc.subtitle();
                        if !sub.is_empty() {
                            let sw: Vec<u16> = sub.encode_utf16().collect();
                            ctx.DrawText(
                                &sw,
                                &f_sm,
                                &D2D_RECT_F {
                                    left: r.left + 10.0,
                                    top: r.top + 18.0,
                                    right: r.right - 10.0,
                                    bottom: r.bottom - 1.0,
                                },
                                &muted_b,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }
                }
            } else if let Some(ref snap) = self.snap {
                // Hero current weather card
                let hero_r = D2D_RECT_F {
                    left: 12.0,
                    top: 48.0,
                    right: self.w_dip - 12.0,
                    bottom: 158.0,
                };
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: hero_r,
                        radiusX: 11.0,
                        radiusY: 11.0,
                    },
                    &card_b,
                );
                draw_specular_rim(&self.surface, hero_r, 11.0, t, 0.55 * a);

                let unit_sym = if snap.use_fahrenheit { "°F" } else { "°C" };
                let temp_str = format!("{}{}", snap.temp.round() as i32, unit_sym);
                let tw: Vec<u16> = temp_str.encode_utf16().collect();
                let temp_rect = if rtl {
                    D2D_RECT_F {
                        left: hero_r.left + 84.0,
                        top: hero_r.top + 10.0,
                        right: hero_r.right - 14.0,
                        bottom: hero_r.top + 56.0,
                    }
                } else {
                    D2D_RECT_F {
                        left: hero_r.left + 14.0,
                        top: hero_r.top + 10.0,
                        right: hero_r.right - 84.0,
                        bottom: hero_r.top + 56.0,
                    }
                };
                ctx.DrawText(
                    &tw,
                    &f_temp,
                    &temp_rect,
                    &text_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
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
                    hero_r.top + 38.0,
                    44.0,
                    text_c,
                    accent_c,
                );

                let cond = snap.condition_label(self.lang);
                let cond_line = if self.cfg.city_subtitle.is_empty() {
                    cond.to_string()
                } else {
                    format!("{cond}  •  {}", self.cfg.city_subtitle)
                };
                let cw: Vec<u16> = cond_line.encode_utf16().collect();
                ctx.DrawText(
                    &cw,
                    &f_reg,
                    &D2D_RECT_F {
                        left: hero_r.left + 14.0,
                        top: hero_r.top + 56.0,
                        right: hero_r.right - 14.0,
                        bottom: hero_r.top + 76.0,
                    },
                    &text_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                let meta_line = format!(
                    "{} {}°  •  {} {}%  •  {} {:.0} {}",
                    self.lang.t("weather.feels_like"),
                    snap.feels_like.round() as i32,
                    self.lang.t("weather.humidity"),
                    snap.humidity,
                    self.lang.t("weather.wind"),
                    snap.wind_kmh,
                    self.lang.t("weather.kmh"),
                );
                let mw: Vec<u16> = meta_line.encode_utf16().collect();
                ctx.DrawText(
                    &mw,
                    &f_sm,
                    &D2D_RECT_F {
                        left: hero_r.left + 14.0,
                        top: hero_r.top + 80.0,
                        right: hero_r.right - 14.0,
                        bottom: hero_r.bottom - 8.0,
                    },
                    &muted_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                // 5-day forecast strip
                let days = snap.daily.len().min(5);
                if days > 0 {
                    let strip_top = 168.0_f32;
                    let strip_h = 92.0_f32;
                    let gap = 6.0_f32;
                    let col_w = (self.w_dip - 24.0 - gap * (days as f32 - 1.0)) / days as f32;
                    for (i, day) in snap.daily.iter().take(days).enumerate() {
                        let visual_i = if rtl { days - 1 - i } else { i };
                        let x = 12.0 + visual_i as f32 * (col_w + gap);
                        let dr = D2D_RECT_F {
                            left: x,
                            top: strip_top,
                            right: x + col_w,
                            bottom: strip_top + strip_h,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: dr,
                                radiusX: 9.0,
                                radiusY: 9.0,
                            },
                            &idle_b,
                        );
                        let dlbl = short_day_label(&day.date, i, self.lang);
                        let dw: Vec<u16> = dlbl.encode_utf16().collect();
                        ctx.DrawText(
                            &dw,
                            &f_sm_ctr,
                            &D2D_RECT_F {
                                left: dr.left + 2.0,
                                top: dr.top + 6.0,
                                right: dr.right - 2.0,
                                bottom: dr.top + 22.0,
                            },
                            &muted_b,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                        draw_weather_glyph(
                            &self.surface,
                            wmo_code_to_icon(day.weather_code, true),
                            (dr.left + dr.right) * 0.5,
                            dr.top + 44.0,
                            22.0,
                            text_c,
                            accent_c,
                        );
                        let hi_lo = format!(
                            "{}° / {}°",
                            day.temp_max.round() as i32,
                            day.temp_min.round() as i32
                        );
                        let hw: Vec<u16> = hi_lo.encode_utf16().collect();
                        ctx.DrawText(
                            &hw,
                            &f_sm_ctr,
                            &D2D_RECT_F {
                                left: dr.left + 2.0,
                                top: dr.bottom - 24.0,
                                right: dr.right - 2.0,
                                bottom: dr.bottom - 5.0,
                            },
                            &text_b,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }

                // Footer attribution
                let attr = self.lang.t("weather.attribution");
                let aw: Vec<u16> = attr.encode_utf16().collect();
                ctx.DrawText(
                    &aw,
                    &f_sm_ctr,
                    &D2D_RECT_F {
                        left: 12.0,
                        top: self.h_dip - 22.0,
                        right: self.w_dip - 12.0,
                        bottom: self.h_dip - 4.0,
                    },
                    &muted_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            } else {
                let status = if let Some(ref err) = self.error_msg {
                    err.as_str()
                } else if self.loading {
                    self.lang.t("weather.loading")
                } else {
                    self.lang.t("weather.pick_city")
                };
                let sw: Vec<u16> = status.encode_utf16().collect();
                ctx.DrawText(
                    &sw,
                    &f_reg,
                    &D2D_RECT_F {
                        left: 16.0,
                        top: 72.0,
                        right: self.w_dip - 16.0,
                        bottom: 130.0,
                    },
                    &muted_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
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
                        st.loading = false;
                        match res {
                            Some(Ok(snap)) => {
                                st.snap = Some(snap);
                                st.error_msg = None;
                            }
                            Some(Err(e)) => {
                                st.error_msg = Some(e);
                            }
                            None => {}
                        }
                        st.sync_height();
                        st.render();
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
                        st.searching = false;
                        match res {
                            Some(Ok(list)) => {
                                if list.is_empty() {
                                    st.error_msg = Some(st.lang.t("weather.not_found").to_string());
                                } else {
                                    st.error_msg = None;
                                }
                                st.results = list;
                            }
                            Some(Err(e)) => {
                                st.results.clear();
                                st.error_msg = Some(e);
                            }
                            None => {}
                        }
                        st.sync_height();
                        st.render();
                    }
                }
            });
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
                        if st.hovered.is_some() {
                            st.hovered = None;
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
                            st.y_px = r.top;
                            st.w_px = (st.w_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (st.h_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            let rad_px = (st.tokens.radius_window * new_dpi / 96.0).round() as i32;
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
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        match st.hit_test(x, y) {
                            Some(WfHit::UnitToggle) => {
                                st.cfg.use_fahrenheit = !st.cfg.use_fahrenheit;
                                st.cfg_dirty = true;
                                st.spawn_fetch();
                                st.render();
                            }
                            Some(WfHit::Refresh) => {
                                st.spawn_fetch();
                                st.render();
                            }
                            Some(WfHit::ToggleSearch) => {
                                st.search_mode = !st.search_mode;
                                st.error_msg = None;
                                st.sync_height();
                                st.render();
                            }
                            Some(WfHit::SearchBtn) => {
                                st.spawn_search();
                            }
                            Some(WfHit::ResultRow(idx)) => {
                                if let Some(loc) = st.results.get(idx).cloned() {
                                    st.cfg.enabled = true;
                                    st.cfg.city_name = loc.name.clone();
                                    st.cfg.city_subtitle = loc.subtitle();
                                    st.cfg.latitude = loc.latitude;
                                    st.cfg.longitude = loc.longitude;
                                    st.cfg.has_coords = true;
                                    st.cfg_dirty = true;
                                    st.search_mode = false;
                                    st.results.clear();
                                    st.query.clear();
                                    st.snap = None;
                                    st.sync_height();
                                    st.spawn_fetch();
                                    st.render();
                                }
                            }
                            None => {}
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                if !ch.is_control() {
                    WF_ST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                if st.search_mode && st.query.chars().count() < 48 {
                                    st.query.push(ch);
                                    st.render();
                                }
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            st.request_close();
                        } else if vk == VK_BACK.0 && st.search_mode {
                            st.query.pop();
                            st.render();
                        } else if vk == VK_RETURN.0 && st.search_mode {
                            st.spawn_search();
                        }
                    }
                }
            });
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
        WM_CLOSE | WM_DESTROY => {
            WF_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Shows the glass Weather Flyout below the TopBar. Returns `Some(updated_weather_config)` if the user changed city or unit.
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
        let w_dip = 340.0_f32;
        let cached = if cfg.has_coords {
            get_cached_weather(cfg.latitude, cfg.longitude, cfg.use_fahrenheit)
        } else {
            None
        };
        let search_mode = !cfg.has_coords;
        let init_h = if search_mode {
            160.0
        } else if cached.is_some() {
            286.0
        } else {
            162.0
        };
        let w_px = (w_dip * dpi / 96.0).round() as i32;
        let h_px = (init_h * dpi / 96.0).round() as i32;
        let margin_px = (8.0 * dpi / 96.0).round() as i32;
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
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
        let rad_px = (tokens.radius_window * dpi / 96.0).round() as i32;

        let mut st = WeatherFlyoutState {
            hwnd,
            backdrop,
            surface,
            tokens,
            lang,
            dpi,
            monitor_work_rect: mon.work_rect,
            anchor_x_px,
            anchor_y_px,
            w_dip,
            h_dip: init_h,
            x_px,
            y_px,
            w_px,
            h_px,
            tracking_mouse: false,
            cfg: cfg.clone(),
            cfg_dirty: false,
            snap: cached.clone(),
            loading: false,
            searching: false,
            search_mode,
            query: String::new(),
            results: Vec::new(),
            error_msg: None,
            hovered: None,
            open_spring,
            spin_angle: 0.0,
            closing: false,
            animating: motion_on,
            last_frame: Instant::now(),
            activated: false,
            opened_at: Instant::now(),
            closed: false,
        };
        if cfg.has_coords && cached.is_none() {
            st.spawn_fetch();
        }

        let _ = SetWindowTextW(hwnd, w!("GlassShell Weather"));
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_NOACTIVATE);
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
                        y_px,
                        w_px,
                        h_px,
                        rad_px,
                        SWP_SHOWWINDOW,
                        true,
                    );
                } else {
                    let _ =
                        SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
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

        let updated = WF_ST.with(|c| {
            c.borrow_mut()
                .take()
                .and_then(|s| s.cfg_dirty.then_some(s.cfg))
        });
        drop(_modal_guard);
        let _ = DestroyWindow(hwnd);
        glass_gfx::trim_gpu_memory();
        updated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_day_label_handles_valid_short_and_multibyte_utf8_dates_safely() {
        assert_eq!(short_day_label("2026-12-15", 0, UiLang::En), "Today");
        assert_eq!(short_day_label("2026-12-15", 0, UiLang::Ru), "Сегодня");
        assert_eq!(short_day_label("2026-12-15", 1, UiLang::En), "15.12");
        assert_eq!(short_day_label("2026", 2, UiLang::En), "2026");
        // Multi-byte UTF-8 string whose byte length >= 10 with non-char-boundary indices 5/7/8/10
        assert_eq!(
            short_day_label("Дата: пятница", 1, UiLang::Ru),
            "Дата: пятница"
        );
        assert_eq!(short_day_label("2026-аб-вг", 2, UiLang::Ru), "2026-аб-вг");
    }
}
