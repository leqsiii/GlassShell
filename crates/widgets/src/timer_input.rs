use crate::state::{format_timer_hms, parse_timer_duration_secs};
use glass_core::{Spring, ThemeConfig, UiLang};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, contrasting_text_on, dpi_from_wm_dpichanged,
    draw_liquid_glass_card, draw_specular_rim, force_foreground_window, is_windows_11_or_newer,
    monitor_from_cursor, monitor_from_point, wait_for_vblank_or_fallback, ActiveModalGuard,
    DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, PopupAlignX, PopupAlignY,
    RoundedBlurBackdrop, TextAlign,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_DELETE,
    VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetWindowRect,
    IsWindow, LoadCursorW, PeekMessageW, PostQuitMessage, RegisterClassExW, SetCursor,
    SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, WaitMessage, HMENU, HTCLIENT,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, MSG, PM_REMOVE, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOW, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE,
    WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_QUIT, WM_SETCURSOR, WM_WINDOWPOSCHANGED, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const DIALOG_W: f32 = 344.0;
const DIALOG_H: f32 = 272.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerInputOutcome {
    pub secs: u32,
    pub auto_start: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TiHit {
    CloseBtn,
    InputField,
    StepMinus(u8), // 0 = H, 1 = M, 2 = S
    StepPlus(u8),  // 0 = H, 1 = M, 2 = S
    AddDelta(u32),
    SetBtn,
    StartBtn,
}

enum TiBackdrop {
    Win11(RoundedBlurBackdrop),
    Win10(GlassBackdropWindow),
    None,
}

struct TimerInputFonts {
    gfx_gen: u64,
    rtl: bool,
    h1: IDWriteTextFormat,
    input: IDWriteTextFormat,
    val: IDWriteTextFormat,
    btn: IDWriteTextFormat,
    sub: IDWriteTextFormat,
    micro: IDWriteTextFormat,
}

struct TimerInputState {
    hwnd: HWND,
    surface: GfxSurface,
    backdrop: TiBackdrop,
    fonts: Option<TimerInputFonts>,
    tokens: DesignTokens,
    lang: UiLang,
    dpi: f32,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    input_text: String,
    select_all: bool,
    hovered: Option<TiHit>,
    pressed: Option<TiHit>,
    tracking_mouse: bool,
    dragging: bool,
    drag_start_cursor: POINT,
    drag_start_win: POINT,
    open_spring: Spring,
    press_spring: Spring,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    outcome: Option<TimerInputOutcome>,
    closed: bool,
    destroyed: bool,
}

static TI_OPEN: AtomicBool = AtomicBool::new(false);

thread_local! {
    static TI_STATE: RefCell<Option<TimerInputState>> = const { RefCell::new(None) };
    static TI_REG: RefCell<bool> = const { RefCell::new(false) };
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

impl TimerInputState {
    fn ensure_fonts(&mut self) -> Option<TimerInputFonts> {
        let rtl = self.lang.is_rtl();
        let gen = self.surface.generation();
        let need = self
            .fonts
            .as_ref()
            .map(|f| f.gfx_gen != gen || f.rtl != rtl)
            .unwrap_or(true);
        if need {
            let f = TimerInputFonts {
                gfx_gen: gen,
                rtl,
                h1: self
                    .surface
                    .create_font_ex(15.0, FontWeight::Bold, TextAlign::Leading, rtl)
                    .ok()?,
                input: self
                    .surface
                    .create_font_ex(18.0, FontWeight::SemiBold, TextAlign::Leading, rtl)
                    .ok()?,
                val: self
                    .surface
                    .create_font_ex(15.0, FontWeight::Bold, TextAlign::Center, rtl)
                    .ok()?,
                btn: self
                    .surface
                    .create_font_ex(12.2, FontWeight::SemiBold, TextAlign::Center, rtl)
                    .ok()?,
                sub: self
                    .surface
                    .create_font_ex(10.8, FontWeight::Medium, TextAlign::Leading, rtl)
                    .ok()?,
                micro: self
                    .surface
                    .create_font_ex(10.8, FontWeight::SemiBold, TextAlign::Center, rtl)
                    .ok()?,
            };
            self.fonts = Some(f);
        }
        self.fonts.as_ref().map(|f| TimerInputFonts {
            gfx_gen: f.gfx_gen,
            rtl: f.rtl,
            h1: f.h1.clone(),
            input: f.input.clone(),
            val: f.val.clone(),
            btn: f.btn.clone(),
            sub: f.sub.clone(),
            micro: f.micro.clone(),
        })
    }

    fn parsed_secs(&self) -> Option<u32> {
        parse_timer_duration_secs(&self.input_text)
    }

    fn current_hms(&self) -> (u32, u32, u32) {
        let s = self.parsed_secs().unwrap_or(0);
        (s / 3600, (s % 3600) / 60, s % 60)
    }

    fn set_secs(&mut self, secs: u32) {
        let clamped = secs.clamp(1, 86_400);
        self.input_text = format_timer_hms(clamped);
        self.select_all = false;
    }

    fn adjust_unit(&mut self, unit: u8, delta: i32) {
        let cur = self.parsed_secs().unwrap_or(0) as i64;
        let step: i64 = match unit {
            0 => 3600,
            1 => 60,
            _ => 1,
        };
        let next = (cur + delta as i64 * step).clamp(1, 86_400) as u32;
        self.set_secs(next);
    }

    fn sync_backdrop(&mut self, visible: bool) {
        let rad_px = (self.tokens.radius_window * self.dpi / 96.0).round();
        match &mut self.backdrop {
            TiBackdrop::Win11(rb) => {
                if visible {
                    rb.update_pill(0.0, 0.0, self.w_px as f32, self.h_px as f32, rad_px);
                } else {
                    rb.set_visible(false);
                }
            }
            TiBackdrop::Win10(bd) => {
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
            TiBackdrop::None => {}
        }
    }

    fn hit_rects(&self) -> Vec<(TiHit, D2D_RECT_F)> {
        let mut out = Vec::with_capacity(14);
        let pad = 18.0_f32;
        let inner_w = DIALOG_W - pad * 2.0;

        // Close button top-right
        out.push((
            TiHit::CloseBtn,
            D2D_RECT_F {
                left: DIALOG_W - pad - 24.0,
                top: 14.0,
                right: DIALOG_W - pad,
                bottom: 38.0,
            },
        ));

        // Direct text input field
        out.push((
            TiHit::InputField,
            D2D_RECT_F {
                left: pad,
                top: 52.0,
                right: DIALOG_W - pad,
                bottom: 92.0,
            },
        ));

        // 3 H / M / S stepper cards (y = 116..160)
        let gap = 8.0_f32;
        let card_w = (inner_w - gap * 2.0) / 3.0;
        let sy = 116.0_f32;
        let sh = 42.0_f32;
        for u in 0..3u8 {
            let x0 = pad + u as f32 * (card_w + gap);
            let btn_w = 26.0_f32;
            out.push((
                TiHit::StepMinus(u),
                D2D_RECT_F {
                    left: x0 + 3.0,
                    top: sy + 4.0,
                    right: x0 + 3.0 + btn_w,
                    bottom: sy + sh - 4.0,
                },
            ));
            out.push((
                TiHit::StepPlus(u),
                D2D_RECT_F {
                    left: x0 + card_w - 3.0 - btn_w,
                    top: sy + 4.0,
                    right: x0 + card_w - 3.0,
                    bottom: sy + sh - 4.0,
                },
            ));
        }

        // Quick +delta chips (y = 170..196)
        let deltas = [30u32, 60, 300, 900];
        let chip_g = 6.0_f32;
        let chip_w = (inner_w - chip_g * 3.0) / 4.0;
        for (i, &d) in deltas.iter().enumerate() {
            let x0 = pad + i as f32 * (chip_w + chip_g);
            out.push((
                TiHit::AddDelta(d),
                D2D_RECT_F {
                    left: x0,
                    top: 170.0,
                    right: x0 + chip_w,
                    bottom: 196.0,
                },
            ));
        }

        // Footer buttons (y = 220..254)
        let fy = DIALOG_H - 52.0;
        let half = (inner_w - 10.0) * 0.5;
        out.push((
            TiHit::SetBtn,
            D2D_RECT_F {
                left: pad,
                top: fy,
                right: pad + half,
                bottom: fy + 34.0,
            },
        ));
        out.push((
            TiHit::StartBtn,
            D2D_RECT_F {
                left: pad + half + 10.0,
                top: fy,
                right: DIALOG_W - pad,
                bottom: fy + 34.0,
            },
        ));

        out
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<TiHit> {
        for (h, r) in self.hit_rects() {
            if contains(r, x, y) {
                return Some(h);
            }
        }
        None
    }

    fn stepper_index_at(&self, x: f32, y: f32) -> Option<u8> {
        if !(116.0..=158.0).contains(&y) {
            return None;
        }
        let pad = 18.0_f32;
        let inner_w = DIALOG_W - pad * 2.0;
        let gap = 8.0_f32;
        let card_w = (inner_w - gap * 2.0) / 3.0;
        for u in 0..3u8 {
            let x0 = pad + u as f32 * (card_w + gap);
            if x >= x0 && x <= x0 + card_w {
                return Some(u);
            }
        }
        None
    }

    fn request_close(&mut self, outcome: Option<TimerInputOutcome>) {
        if self.closing {
            return;
        }
        self.outcome = outcome;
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
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
    }

    fn kick_anim(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
            self.animating = true;
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.025);
        self.last_frame = now;

        let open_still = self.tokens.motion.step_spring(&mut self.open_spring, dt);
        let press_still = self.tokens.motion.step_spring(&mut self.press_spring, dt);
        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.05 {
            self.closed = true;
            self.animating = false;
            self.sync_backdrop(false);
            return;
        }
        self.animating = open_still || press_still;
        self.render();
    }

    fn render(&mut self) {
        let Some(fonts) = self.ensure_fonts() else {
            return;
        };
        let t = self.tokens;
        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        let press_scale = self.press_spring.value.clamp(0.94, 1.0);
        let pad = 18.0_f32;
        let inner_w = DIALOG_W - pad * 2.0;
        let parsed = self.parsed_secs();
        let (hh, mm, ss) = self.current_hms();
        let hits = self.hit_rects();

        let frame = self.surface.begin_frame_guard();
        unsafe {
            let ctx = &self.surface.d2d_ctx;
            let scale = 0.94 + 0.06 * open_t;
            let dy = (1.0 - open_t) * 8.0;
            let cx = DIALOG_W * 0.5;
            let cy = DIALOG_H * 0.5;
            let mat = Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: cx * (1.0 - scale),
                M32: cy * (1.0 - scale) + dy,
            };
            ctx.SetTransform(&mat);

            let full = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: DIALOG_W - 0.5,
                bottom: DIALOG_H - 0.5,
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
            // Extra readable frost scrim so text stays crystal clear over bright wallpapers
            let scrim = if t.dark {
                D2D1_COLOR_F {
                    r: 0.07,
                    g: 0.08,
                    b: 0.11,
                    a: 0.42 * open_t,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.99,
                    b: 1.0,
                    a: 0.46 * open_t,
                }
            };
            if let Ok(sb) = self.surface.get_or_create_brush(scrim) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: full,
                        radiusX: t.radius_window,
                        radiusY: t.radius_window,
                    },
                    &sb,
                );
            }
            draw_specular_rim(&self.surface, full, t.radius_window, &t, 0.92 * open_t);

            // Top-center subtle drag grabber pill
            if let Ok(gb) = self
                .surface
                .get_or_create_brush(color_with_alpha(t.text_secondary, 0.38 * open_t))
            {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: DIALOG_W * 0.5 - 18.0,
                            top: 7.0,
                            right: DIALOG_W * 0.5 + 18.0,
                            bottom: 10.5,
                        },
                        radiusX: 1.75,
                        radiusY: 1.75,
                    },
                    &gb,
                );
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

            // Title
            draw_txt(
                self.lang.t("widgets.timer_set_title"),
                &fonts.h1,
                D2D_RECT_F {
                    left: pad,
                    top: 16.0,
                    right: DIALOG_W - pad - 30.0,
                    bottom: 40.0,
                },
                color_with_alpha(t.text, open_t),
            );

            // Close button (×)
            if let Some((_, cr)) = hits.iter().find(|(h, _)| *h == TiHit::CloseBtn) {
                let hov = self.hovered == Some(TiHit::CloseBtn);
                let pr = self.pressed == Some(TiHit::CloseBtn);
                let rr = if pr {
                    scale_rect(*cr, press_scale)
                } else {
                    *cr
                };
                let bg = if hov {
                    color_with_alpha(t.surface_hover, 0.95 * open_t)
                } else {
                    color_with_alpha(t.pill_glass_bg, 0.72 * open_t)
                };
                if let Ok(b) = self.surface.get_or_create_brush(bg) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: rr,
                            radiusX: 12.0,
                            radiusY: 12.0,
                        },
                        &b,
                    );
                }
                let x_cx = (rr.left + rr.right) * 0.5;
                let x_cy = (rr.top + rr.bottom) * 0.5;
                if let Ok(xb) = self.surface.get_or_create_brush(color_with_alpha(
                    if hov { t.text } else { t.text_secondary },
                    open_t,
                )) {
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: x_cx - 4.0,
                            y: x_cy - 4.0,
                        },
                        D2D_POINT_2F {
                            x: x_cx + 4.0,
                            y: x_cy + 4.0,
                        },
                        &xb,
                        1.5,
                        None,
                    );
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: x_cx + 4.0,
                            y: x_cy - 4.0,
                        },
                        D2D_POINT_2F {
                            x: x_cx - 4.0,
                            y: x_cy + 4.0,
                        },
                        &xb,
                        1.5,
                        None,
                    );
                }
            }

            // Input field box
            let ir = D2D_RECT_F {
                left: pad,
                top: 52.0,
                right: DIALOG_W - pad,
                bottom: 92.0,
            };
            let input_bg = if t.dark {
                D2D1_COLOR_F {
                    r: 0.04,
                    g: 0.05,
                    b: 0.07,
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
            if let Ok(ib) = self.surface.get_or_create_brush(input_bg) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: ir,
                        radiusX: t.radii.lg,
                        radiusY: t.radii.lg,
                    },
                    &ib,
                );
            }
            let border_col = if parsed.is_some() {
                color_with_alpha(t.accent, 0.88 * open_t)
            } else if self.input_text.trim().is_empty() {
                color_with_alpha(t.border, 0.80 * open_t)
            } else {
                color_with_alpha(t.danger, 0.88 * open_t)
            };
            if let Ok(bb) = self.surface.get_or_create_brush(border_col) {
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: ir,
                        radiusX: t.radii.lg,
                        radiusY: t.radii.lg,
                    },
                    &bb,
                    1.5,
                    None,
                );
            }

            // Selection highlight if initial prefilled value is still selected
            if self.select_all && !self.input_text.is_empty() {
                let sel_w = (self.input_text.chars().count() as f32 * 10.5 + 8.0)
                    .min(ir.right - ir.left - 96.0);
                if let Ok(sb) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.accent, 0.28 * open_t))
                {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: ir.left + 10.0,
                                top: ir.top + 7.0,
                                right: ir.left + 10.0 + sel_w,
                                bottom: ir.bottom - 7.0,
                            },
                            radiusX: 5.0,
                            radiusY: 5.0,
                        },
                        &sb,
                    );
                }
            }
            let disp = if self.input_text.is_empty() {
                "05:00".to_string()
            } else if self.select_all {
                self.input_text.clone()
            } else {
                format!("{}|", self.input_text)
            };
            draw_txt(
                &disp,
                &fonts.input,
                D2D_RECT_F {
                    left: ir.left + 12.0,
                    top: ir.top + 8.0,
                    right: ir.right - 88.0,
                    bottom: ir.bottom - 6.0,
                },
                if self.input_text.is_empty() {
                    color_with_alpha(t.text_secondary, 0.55 * open_t)
                } else {
                    color_with_alpha(t.text, open_t)
                },
            );

            // Live parsed badge inside right side of input field
            if let Some(secs) = parsed {
                let badge_r = D2D_RECT_F {
                    left: ir.right - 82.0,
                    top: ir.top + 8.0,
                    right: ir.right - 8.0,
                    bottom: ir.bottom - 8.0,
                };
                if let Ok(bg) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.accent, 0.22 * open_t))
                {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: badge_r,
                            radiusX: 7.0,
                            radiusY: 7.0,
                        },
                        &bg,
                    );
                }
                draw_txt(
                    &format_timer_hms(secs),
                    &fonts.micro,
                    badge_r,
                    color_with_alpha(t.text, 0.96 * open_t),
                );
            }

            // Hint text under input
            draw_txt(
                self.lang.t("widgets.timer_input_hint"),
                &fonts.sub,
                D2D_RECT_F {
                    left: pad + 2.0,
                    top: 96.0,
                    right: DIALOG_W - pad,
                    bottom: 112.0,
                },
                color_with_alpha(t.text_secondary, 0.85 * open_t),
            );

            // 3 H / M / S stepper cards
            let gap = 8.0_f32;
            let card_w = (inner_w - gap * 2.0) / 3.0;
            let sy = 116.0_f32;
            let sh = 42.0_f32;
            let (hu, mu, su) = match self.lang {
                UiLang::Uk => ("г", "хв", "с"),
                UiLang::Ru => ("ч", "м", "с"),
                _ => ("h", "m", "s"),
            };
            let vals = [
                format!("{hh:02}{hu}"),
                format!("{mm:02}{mu}"),
                format!("{ss:02}{su}"),
            ];
            for (u, val_str) in vals.iter().enumerate() {
                let x0 = pad + u as f32 * (card_w + gap);
                let cr = D2D_RECT_F {
                    left: x0,
                    top: sy,
                    right: x0 + card_w,
                    bottom: sy + sh,
                };
                if let Ok(cb) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.pill_glass_bg, 0.86 * open_t))
                {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: cr,
                            radiusX: 10.0,
                            radiusY: 10.0,
                        },
                        &cb,
                    );
                }
                draw_specular_rim(&self.surface, cr, 10.0, &t, 0.55 * open_t);
                draw_txt(
                    val_str,
                    &fonts.val,
                    D2D_RECT_F {
                        left: x0 + 28.0,
                        top: sy + 9.0,
                        right: x0 + card_w - 28.0,
                        bottom: sy + sh - 6.0,
                    },
                    color_with_alpha(t.text, open_t),
                );
            }

            // Stepper -/+ buttons, quick delta chips, and footer buttons
            let delta_labels = |d: u32| -> String {
                match self.lang {
                    UiLang::Uk => {
                        if d < 60 {
                            format!("+{d}с")
                        } else {
                            format!("+{}хв", d / 60)
                        }
                    }
                    UiLang::Ru => {
                        if d < 60 {
                            format!("+{d}с")
                        } else {
                            format!("+{}м", d / 60)
                        }
                    }
                    _ => {
                        if d < 60 {
                            format!("+{d}s")
                        } else {
                            format!("+{}m", d / 60)
                        }
                    }
                }
            };

            for (hit, raw_r) in &hits {
                let hov = self.hovered == Some(*hit);
                let pr = self.pressed == Some(*hit);
                let r = if pr {
                    scale_rect(*raw_r, press_scale)
                } else {
                    *raw_r
                };
                match *hit {
                    TiHit::StepMinus(_) | TiHit::StepPlus(_) => {
                        let lbl = if matches!(hit, TiHit::StepMinus(_)) {
                            "−"
                        } else {
                            "+"
                        };
                        let bg = if hov {
                            color_with_alpha(t.surface_hover, 0.95 * open_t)
                        } else {
                            color_with_alpha(t.surface_idle, 0.55 * open_t)
                        };
                        if let Ok(b) = self.surface.get_or_create_brush(bg) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: r,
                                    radiusX: 7.0,
                                    radiusY: 7.0,
                                },
                                &b,
                            );
                        }
                        draw_txt(lbl, &fonts.btn, r, color_with_alpha(t.text, open_t));
                    }
                    TiHit::AddDelta(d) => {
                        let bg = if hov {
                            color_with_alpha(t.surface_hover, 0.95 * open_t)
                        } else {
                            color_with_alpha(t.pill_glass_bg, 0.85 * open_t)
                        };
                        if let Ok(b) = self.surface.get_or_create_brush(bg) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: r,
                                    radiusX: 8.0,
                                    radiusY: 8.0,
                                },
                                &b,
                            );
                        }
                        draw_specular_rim(&self.surface, r, 8.0, &t, 0.50 * open_t);
                        draw_txt(
                            &delta_labels(d),
                            &fonts.micro,
                            r,
                            color_with_alpha(t.text, 0.94 * open_t),
                        );
                    }
                    TiHit::SetBtn | TiHit::StartBtn => {
                        let is_primary = *hit == TiHit::StartBtn;
                        let valid = parsed.is_some();
                        let bg = if is_primary {
                            if !valid {
                                color_with_alpha(t.surface_idle, 0.45 * open_t)
                            } else if hov {
                                color_with_alpha(t.accent_hover, 0.96 * open_t)
                            } else {
                                color_with_alpha(t.accent, 0.94 * open_t)
                            }
                        } else if !valid {
                            color_with_alpha(t.surface_idle, 0.35 * open_t)
                        } else if hov {
                            color_with_alpha(t.surface_hover, 0.96 * open_t)
                        } else {
                            color_with_alpha(t.pill_glass_bg, 0.90 * open_t)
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
                        let txt_c = if is_primary && valid {
                            color_with_alpha(contrasting_text_on(t.accent), open_t)
                        } else if !valid {
                            color_with_alpha(t.text_secondary, 0.50 * open_t)
                        } else {
                            color_with_alpha(t.text, open_t)
                        };
                        let lbl = if is_primary {
                            self.lang.t("widgets.clock_start")
                        } else {
                            self.lang.t("widgets.timer_set_btn")
                        };
                        draw_txt(lbl, &fonts.btn, r, txt_c);
                    }
                    _ => {}
                }
            }

            // Hairline divider above footer
            if let Ok(db) = self
                .surface
                .get_or_create_brush(color_with_alpha(t.hairline_divider, 0.9 * open_t))
            {
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: pad,
                        y: DIALOG_H - 64.0,
                    },
                    D2D_POINT_2F {
                        x: DIALOG_W - pad,
                        y: DIALOG_H - 64.0,
                    },
                    &db,
                    1.0,
                    None,
                );
            }

            ctx.SetTransform(&Matrix3x2::identity());
        }
        if let Err(e) = frame.finish_immediate(&self.surface) {
            self.fonts = None;
            let _ = self.surface.recover_after_error(self.hwnd, e.code().0);
        }
    }
}

unsafe extern "system" fn ti_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        ti_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn ti_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let cursor_id = TI_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            let st = g.as_ref()?;
                            if st.dragging {
                                Some(IDC_SIZEALL)
                            } else {
                                match st.hovered {
                                    Some(TiHit::InputField) => Some(IDC_IBEAM),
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
                TI_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.dpi = new_dpi;
                            st.x_px = r.left;
                            st.y_px = r.top;
                            st.w_px = (DIALOG_W * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (DIALOG_H * new_dpi / 96.0).round().max(1.0) as i32;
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
            TI_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let mut rc = RECT::default();
                        if GetWindowRect(hwnd, &mut rc).is_ok() {
                            st.x_px = rc.left;
                            st.y_px = rc.top;
                            if let TiBackdrop::Win10(ref bd) = st.backdrop {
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
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut move_pos: Option<(i32, i32)> = None;
            TI_STATE.with(|c| {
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
            TI_STATE.with(|c| {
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
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let step = if delta > 0 { 1 } else { -1 };
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            TI_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let mut rc = RECT::default();
                        if GetWindowRect(hwnd, &mut rc).is_ok() {
                            pt.x -= rc.left;
                            pt.y -= rc.top;
                            let x = pt.x as f32 * 96.0 / st.dpi;
                            let y = pt.y as f32 * 96.0 / st.dpi;
                            if let Some(u) = st.stepper_index_at(x, y) {
                                st.adjust_unit(u, step);
                                st.render();
                            }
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
            TI_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let hit = st.hit_test(x, y);
                        if let Some(h) = hit {
                            if h == TiHit::InputField {
                                st.select_all = false;
                            } else {
                                st.pressed = Some(h);
                                st.press_spring.set_target(st.tokens.motion.press_scale);
                                st.kick_anim();
                            }
                            st.render();
                        } else {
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
            TI_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.dragging {
                            st.dragging = false;
                            release_cap = true;
                            // Clamp into monitor work area so window stays reachable
                            let center = POINT {
                                x: st.x_px + st.w_px / 2,
                                y: st.y_px + st.h_px / 2,
                            };
                            let mon = monitor_from_point(center);
                            let min_x = mon.work_rect.left - st.w_px + 80;
                            let max_x = (mon.work_rect.right - 80).max(min_x);
                            let cx = st.x_px.clamp(min_x, max_x);
                            let min_y = mon.work_rect.top;
                            let max_y = (mon.work_rect.bottom - 56).max(min_y);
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
                        let hit = st.hit_test(x, y);
                        if let Some(h) = hit.filter(|&h| pressed == Some(h)) {
                            match h {
                                TiHit::CloseBtn => st.request_close(None),
                                TiHit::InputField => {
                                    st.select_all = false;
                                }
                                TiHit::StepMinus(u) => st.adjust_unit(u, -1),
                                TiHit::StepPlus(u) => st.adjust_unit(u, 1),
                                TiHit::AddDelta(delta) => {
                                    let base = st.parsed_secs().unwrap_or(0);
                                    st.set_secs(base.saturating_add(delta));
                                }
                                TiHit::SetBtn => {
                                    if let Some(secs) = st.parsed_secs() {
                                        st.request_close(Some(TimerInputOutcome {
                                            secs,
                                            auto_start: false,
                                        }));
                                    }
                                }
                                TiHit::StartBtn => {
                                    if let Some(secs) = st.parsed_secs() {
                                        st.request_close(Some(TimerInputOutcome {
                                            secs,
                                            auto_start: true,
                                        }));
                                    }
                                }
                            }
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
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            TI_STATE.with(|c| {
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
                    let allowed = ch.is_ascii_digit()
                        || ch == ':'
                        || ch == '.'
                        || ch == ','
                        || ch == ' '
                        || ch.is_alphabetic();
                    if allowed {
                        TI_STATE.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    if st.select_all {
                                        st.input_text.clear();
                                        st.select_all = false;
                                    }
                                    if st.input_text.chars().count() < 20 {
                                        st.input_text.push(ch);
                                        st.render();
                                    }
                                }
                            }
                        });
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            TI_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            st.request_close(None);
                        } else if vk == VK_BACK.0 || vk == VK_DELETE.0 {
                            if st.select_all {
                                st.input_text.clear();
                                st.select_all = false;
                            } else {
                                st.input_text.pop();
                            }
                            st.render();
                        } else if vk == VK_RETURN.0 {
                            if let Some(secs) = st.parsed_secs() {
                                st.request_close(Some(TimerInputOutcome {
                                    secs,
                                    auto_start: true,
                                }));
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            TI_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.closed = true;
                        if msg == WM_DESTROY {
                            st.destroyed = true;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Opens a draggable, spring-animated Liquid Glass popup for typing or stepping a custom timer duration.
pub fn show_custom_timer_dialog(
    initial_secs: u32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> Option<TimerInputOutcome> {
    if TI_OPEN.swap(true, Ordering::SeqCst) {
        return None;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            let taken = TI_STATE.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()));
            if let Some(st) = taken {
                let hwnd = st.hwnd;
                drop(st);
                unsafe {
                    if IsWindow(hwnd).as_bool() {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
            TI_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return None;
        };
        TI_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(ti_wnd_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellTimerInput"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let w_px = (DIALOG_W * dpi / 96.0).round() as i32;
        let h_px = (DIALOG_H * dpi / 96.0).round() as i32;
        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            cur.x,
            cur.y,
            w_px,
            h_px,
            mon.work_rect,
            14,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::CenterInWorkArea,
        );

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellTimerInput"),
            w!("Custom Timer"),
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
                    Ok(rb) => TiBackdrop::Win11(rb),
                    Err(_) => GlassBackdropWindow::new_with_blur(tokens.dark, true)
                        .map(TiBackdrop::Win10)
                        .unwrap_or(TiBackdrop::None),
                }
            } else {
                GlassBackdropWindow::new_with_blur(tokens.dark, true)
                    .map(TiBackdrop::Win10)
                    .unwrap_or(TiBackdrop::None)
            }
        } else {
            TiBackdrop::None
        };

        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
            drop(backdrop);
            let _ = DestroyWindow(hwnd);
            return None;
        };

        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if tokens.motion.enabled {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let press_spring = Spring::new(1.0, tokens.motion.snappy_spring);

        let mut st = TimerInputState {
            hwnd,
            surface,
            backdrop,
            fonts: None,
            tokens,
            lang,
            dpi,
            x_px,
            y_px,
            w_px,
            h_px,
            input_text: format_timer_hms(initial_secs.clamp(1, 86_400)),
            select_all: true,
            hovered: None,
            pressed: None,
            tracking_mouse: false,
            dragging: false,
            drag_start_cursor: POINT::default(),
            drag_start_win: POINT::default(),
            open_spring,
            press_spring,
            closing: false,
            animating: tokens.motion.enabled,
            last_frame: Instant::now(),
            outcome: None,
            closed: false,
            destroyed: false,
        };
        st.sync_backdrop(true);
        st.render();
        TI_STATE.with(|c| *c.borrow_mut() = Some(st));
        let _ = SetWindowTextW(hwnd, w!("Custom Timer"));
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

        let mut msg = MSG::default();
        let mut quit_received = false;
        loop {
            let (closed, animating) = TI_STATE.with(|c| {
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
                let still_anim = TI_STATE.with(|c| {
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

        let (outcome, already_destroyed) = TI_STATE.with(|c| {
            c.borrow_mut()
                .take()
                .map(|s| (s.outcome, s.destroyed))
                .unwrap_or((None, false))
        });
        drop(_modal_guard);
        if !already_destroyed && IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();
        outcome
    }
}
