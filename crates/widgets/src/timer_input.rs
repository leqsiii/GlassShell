use crate::state::{format_timer_hms, parse_timer_duration_secs};
use glass_core::{Spring, SpringConfig, ThemeConfig, UiLang};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, contrasting_text_on, dpi_from_wm_dpichanged,
    force_foreground_window, is_windows_11_or_newer, monitor_from_cursor, monitor_from_point,
    ActiveModalGuard, DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, PopupAlignX,
    PopupAlignY, RoundedBlurBackdrop, SwipeVelocityTracker, TextAlign,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT,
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
    LoadCursorW, RegisterClassExW, SetCursor, SetWindowPos, SetWindowTextW, ShowWindow, HMENU,
    HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZEALL, SWP_NOACTIVATE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOW, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_EXITSIZEMOVE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SETCURSOR, WM_WINDOWPOSCHANGED, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const DIALOG_W: f32 = 320.0;
/// The picker wheel: five rows on a drum, one column per unit; the middle row is selected.
const WHEEL_TOP: f32 = 52.0;
const ROW_H: f32 = 32.0;
const WHEEL_H: f32 = ROW_H * 5.0;
const WHEEL_MID: f32 = WHEEL_TOP + WHEEL_H * 0.5;
/// Angle between neighbouring rows of the drum, in radians.
const ROW_ANGLE: f32 = 0.38;
/// Largest value of each column: hours, minutes, seconds.
const WHEEL_MAX: [f32; 3] = [24.0, 59.0, 59.0];
/// How far a release coasts, in seconds of its speed.
const FLING_SECS: f32 = 0.18;
const DIALOG_H: f32 = 296.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerInputOutcome {
    pub secs: u32,
    pub auto_start: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TiHit {
    Wheel(u8),
    CloseBtn, // 0 = H, 1 = M, 2 = S  // 0 = H, 1 = M, 2 = S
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
    input: IDWriteTextFormat,
    val: IDWriteTextFormat,
    btn: IDWriteTextFormat,
    sub: IDWriteTextFormat,
}

/// A column being dragged by the pointer.
struct WheelDrag {
    column: usize,
    start_y: f32,
    start_value: f32,
    moved: bool,
    velocity: SwipeVelocityTracker,
}

struct TimerInputState {
    wheel: [Spring; 3],
    wheel_drag: Option<WheelDrag>,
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
                input: self
                    .surface
                    .create_font_ex(
                        glass_core::T_DISPLAY,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
                val: self
                    .surface
                    .create_font_ex(
                        glass_core::T_TITLE,
                        FontWeight::Regular,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
                btn: self
                    .surface
                    .create_font_ex(
                        glass_core::T_SECONDARY,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
                sub: self
                    .surface
                    .create_font_ex(
                        glass_core::T_CAPTION,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
            };
            self.fonts = Some(f);
        }
        self.fonts.as_ref().map(|f| TimerInputFonts {
            gfx_gen: f.gfx_gen,
            rtl: f.rtl,
            input: f.input.clone(),
            val: f.val.clone(),
            btn: f.btn.clone(),
            sub: f.sub.clone(),
        })
    }

    fn parsed_secs(&self) -> Option<u32> {
        parse_timer_duration_secs(&self.input_text)
    }

    /// Moves one column by whole rows; no carry into its neighbours, as on a real wheel.
    fn adjust_unit(&mut self, unit: u8, delta: i32) {
        let column = usize::from(unit.min(2));
        let next = (self.wheel[column].target.round() + delta as f32).clamp(0.0, WHEEL_MAX[column]);
        self.wheel[column].set_target(next);
        self.commit_wheel();
    }

    /// Writes the time the wheels are heading to into the input.
    fn commit_wheel(&mut self) {
        let at = |i: usize| self.wheel[i].target.round().clamp(0.0, WHEEL_MAX[i]) as u32;
        let total = (at(0) * 3600 + at(1) * 60 + at(2)).min(86_400);
        self.input_text = if total == 0 {
            "0".to_string()
        } else {
            format_timer_hms(total)
        };
        // The next typed character starts a new value.
        self.select_all = true;
        self.kick_anim();
    }

    /// Turns the wheels toward a time that was typed or picked with a chip.
    fn sync_wheels(&mut self) {
        let Some(secs) = self.parsed_secs() else {
            return;
        };
        let held = self.wheel_drag.as_ref().map(|d| d.column);
        let targets = [secs / 3600, (secs % 3600) / 60, secs % 60];
        let mut moved = false;
        for (i, value) in targets.into_iter().enumerate() {
            let value = value as f32;
            if held == Some(i) || (self.wheel[i].target - value).abs() < 0.01 {
                continue;
            }
            if self.tokens.motion.enabled {
                self.wheel[i].set_target(value);
            } else {
                self.wheel[i].snap(value);
            }
            moved = true;
        }
        if moved {
            self.kick_anim();
        }
    }

    fn drag_wheel(&mut self, y: f32) {
        let Some(drag) = self.wheel_drag.as_mut() else {
            return;
        };
        drag.velocity.push(y, Instant::now());
        drag.moved |= (y - drag.start_y).abs() > 3.0;
        let max = WHEEL_MAX[drag.column];
        let raw = drag.start_value - (y - drag.start_y) / ROW_H;
        // Past either end the drum resists instead of stopping dead.
        let value = if raw < 0.0 {
            raw * 0.35
        } else if raw > max {
            max + (raw - max) * 0.35
        } else {
            raw
        };
        self.wheel[drag.column].snap(value);
    }

    /// Lets go of a dragged column: a fling coasts, a tap picks the row under the pointer.
    fn release_wheel(&mut self, y: f32) {
        let Some(drag) = self.wheel_drag.take() else {
            return;
        };
        let speed = -drag.velocity.velocity_dip_per_sec(Instant::now()) / ROW_H;
        let spring = &mut self.wheel[drag.column];
        let aim = if drag.moved {
            spring.value + speed * FLING_SECS
        } else {
            spring.value + (y - WHEEL_MID) / ROW_H
        };
        spring.set_target(aim.round().clamp(0.0, WHEEL_MAX[drag.column]));
        if drag.moved {
            spring.velocity = speed;
        }
        if !self.tokens.motion.enabled {
            let target = spring.target;
            spring.snap(target);
        }
        self.commit_wheel();
    }

    fn sync_backdrop(&mut self, visible: bool) {
        let rad_px = (self.tokens.radius_window * self.dpi / 96.0).round();
        match &mut self.backdrop {
            TiBackdrop::Win11(rb) => {
                if visible {
                    rb.set_dark(self.tokens.dark);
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
        let pad = glass_gfx::DIALOG_PAD;
        let inner_w = DIALOG_W - pad * 2.0;
        let (cancel_r, set_r) = glass_gfx::dialog_nav_rects(DIALOG_W, self.lang.is_rtl());
        out.push((TiHit::CloseBtn, cancel_r));
        out.push((TiHit::SetBtn, set_r));

        let col_w = inner_w / 3.0;
        for u in 0..3u8 {
            let x0 = pad + f32::from(u) * col_w;
            out.push((
                TiHit::Wheel(u),
                D2D_RECT_F {
                    left: x0,
                    top: WHEEL_TOP,
                    right: x0 + col_w,
                    bottom: WHEEL_TOP + WHEEL_H,
                },
            ));
        }

        out.push((
            TiHit::StartBtn,
            D2D_RECT_F {
                left: pad,
                top: DIALOG_H - pad - 36.0,
                right: DIALOG_W - pad,
                bottom: DIALOG_H - pad,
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

    fn wheel_column_at(&self, x: f32, y: f32) -> Option<u8> {
        let pad = glass_gfx::DIALOG_PAD;
        if !(WHEEL_TOP..=WHEEL_TOP + WHEEL_H).contains(&y) || x < pad || x >= DIALOG_W - pad {
            return None;
        }
        Some(((x - pad) / ((DIALOG_W - pad * 2.0) / 3.0)).min(2.0) as u8)
    }

    fn request_close(&mut self, outcome: Option<TimerInputOutcome>) {
        if self.closing {
            return;
        }
        self.outcome = outcome;
        self.closing = true;
        self.closed = true;
        self.animating = false;
    }

    fn kick_anim(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
            self.animating = true;
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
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
        let mut wheel_still = false;
        for spring in &mut self.wheel {
            wheel_still |= self.tokens.motion.step_spring(spring, dt);
        }
        self.animating = open_still || press_still || wheel_still;
        self.render();
    }

    fn render(&mut self) {
        self.sync_wheels();
        let Some(fonts) = self.ensure_fonts() else {
            return;
        };
        let t = self.tokens;
        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        let press_scale = self.press_spring.value.clamp(0.94, 1.0);
        let pad = 18.0_f32;
        let parsed = self.parsed_secs();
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

            glass_gfx::draw_dialog_frame(&self.surface, DIALOG_W, DIALOG_H, &t, open_t);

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
                DIALOG_W,
                self.lang.t("widgets.timer_set_title"),
                Some((
                    self.lang.t("common.cancel"),
                    self.hovered == Some(TiHit::CloseBtn),
                )),
                Some((
                    self.lang.t("widgets.timer_set_btn"),
                    self.hovered == Some(TiHit::SetBtn),
                )),
                self.lang.is_rtl(),
                &t,
                open_t,
            );

            if let Ok(band) = self
                .surface
                .get_or_create_brush(color_with_alpha(t.seg_track_bg, open_t))
            {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: pad,
                            top: WHEEL_MID - ROW_H * 0.6,
                            right: DIALOG_W - pad,
                            bottom: WHEEL_MID + ROW_H * 0.6,
                        },
                        radiusX: t.radii.lg,
                        radiusY: t.radii.lg,
                    },
                    &band,
                );
            }
            let (hu, mu, su) = match self.lang {
                UiLang::Uk => ("г", "хв", "с"),
                UiLang::Ru => ("ч", "мин", "с"),
                _ => ("h", "min", "s"),
            };
            let col_w = (DIALOG_W - pad * 2.0) / 3.0;
            let mut base = Matrix3x2::identity();
            ctx.GetTransform(&mut base);
            ctx.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: 0.0,
                    top: WHEEL_TOP,
                    right: DIALOG_W,
                    bottom: WHEEL_TOP + WHEEL_H,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
            // Digits always read left to right, hours first.
            for (column, unit) in [hu, mu, su].into_iter().enumerate() {
                let x0 = pad + column as f32 * col_w;
                // Digits sit left of the column's centre, the fixed unit label to their right.
                let digits_x = x0 + col_w * 0.38;
                let position = self.wheel[column].value;
                let nearest = position.round() as i32;
                for value in nearest - 3..=nearest + 3 {
                    if value < 0 || value > WHEEL_MAX[column] as i32 {
                        continue;
                    }
                    let angle = (value as f32 - position) * ROW_ANGLE;
                    if angle.abs() >= std::f32::consts::FRAC_PI_2 * 0.95 {
                        continue;
                    }
                    // A point on the drum: lower rows foreshorten and fade.
                    let y = WHEEL_MID + angle.sin() * ROW_H / ROW_ANGLE;
                    let squash = angle.cos();
                    let near = (1.0 - (value as f32 - position).abs()).clamp(0.0, 1.0);
                    let mut ink = color_with_alpha(t.text, open_t);
                    ink.a *= (squash * squash * squash) * (0.35 + 0.65 * near);
                    ctx.SetTransform(
                        &(Matrix3x2 {
                            M11: 1.0,
                            M12: 0.0,
                            M21: 0.0,
                            M22: squash,
                            M31: 0.0,
                            M32: y * (1.0 - squash),
                        } * base),
                    );
                    draw_txt(
                        &format!("{value:02}"),
                        &fonts.input,
                        D2D_RECT_F {
                            left: digits_x - 24.0,
                            top: y - 14.0,
                            right: digits_x + 24.0,
                            bottom: y + 14.0,
                        },
                        ink,
                    );
                    ctx.SetTransform(&base);
                }
                draw_txt(
                    unit,
                    &fonts.val,
                    D2D_RECT_F {
                        left: digits_x + 14.0,
                        top: WHEEL_MID - 10.0,
                        right: x0 + col_w,
                        bottom: WHEEL_MID + 12.0,
                    },
                    color_with_alpha(t.text_secondary, open_t),
                );
            }
            ctx.PopAxisAlignedClip();

            // One caption line: the hint, or what is being typed and whether it reads as a time.
            let typing = !self.select_all && !self.input_text.is_empty();
            let typed;
            let (caption, caption_c) = if typing {
                typed = format!("{}|", self.input_text);
                (
                    typed.as_str(),
                    if parsed.is_some() { t.accent } else { t.danger },
                )
            } else {
                ("", t.text_secondary)
            };
            draw_txt(
                caption,
                &fonts.sub,
                D2D_RECT_F {
                    left: pad,
                    top: WHEEL_TOP + WHEEL_H + 6.0,
                    right: DIALOG_W - pad,
                    bottom: WHEEL_TOP + WHEEL_H + 22.0,
                },
                color_with_alpha(caption_c, open_t),
            );

            for (hit, r) in &hits {
                let hov = self.hovered == Some(*hit);
                if *hit != TiHit::StartBtn {
                    continue;
                }
                let label = self.lang.t("widgets.clock_start");
                let r = if self.pressed == Some(*hit) {
                    scale_rect(*r, press_scale)
                } else {
                    *r
                };
                let valid = parsed.is_some();
                let bg = if valid {
                    if hov {
                        t.accent_hover
                    } else {
                        t.accent
                    }
                } else if hov {
                    t.surface_hover
                } else {
                    t.surface_idle
                };
                if let Ok(b) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(bg, open_t))
                {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: r,
                            radiusX: t.radii.control,
                            radiusY: t.radii.control,
                        },
                        &b,
                    );
                }
                let ink = if valid {
                    contrasting_text_on(t.accent)
                } else {
                    t.text
                };
                draw_txt(label, &fonts.btn, r, color_with_alpha(ink, open_t));
            }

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
        TI_STATE.with(|c| {
            // Let go before the next message is pumped.
            if let Some(s) = c.try_borrow_mut().ok().as_mut().and_then(|g| g.as_mut()) {
                let (blur, win10) = match &mut s.backdrop {
                    TiBackdrop::Win11(b) => (Some(b), None),
                    TiBackdrop::Win10(b) => (None, Some(&*b)),
                    TiBackdrop::None => (None, None),
                };
                frame(glass_gfx::DialogLayers {
                    surface: Some(&mut s.surface),
                    blur,
                    win10,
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
    let size = TI_STATE.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| (DIALOG_W, DIALOG_H, s.dpi)))
    });
    if let Some((w, h, dpi)) = size {
        glass_gfx::refit_dialog(hwnd, w, h, dpi);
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
    if glass_gfx::is_user_input(msg)
        && TI_STATE.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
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
                TI_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let (new_dpi, r) =
                                glass_gfx::fit_dpi_change(new_dpi, r, DIALOG_W, DIALOG_H);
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
                        if st.wheel_drag.is_some() {
                            st.drag_wheel(y);
                            st.render();
                            return;
                        }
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
                        if !st.dragging {
                            let had_hover = st.hovered.take().is_some();
                            let had_press = st.pressed.take().is_some();
                            if had_press {
                                st.press_spring.set_target(1.0);
                                st.kick_anim();
                            }
                            if had_hover || had_press {
                                st.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let step = glass_gfx::wheel_notches(hwnd.0 as isize, delta);
            if step == 0 {
                return LRESULT(0);
            }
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
                            if let Some(u) = st.wheel_column_at(x, y) {
                                st.adjust_unit(u, -step);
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
                            if let TiHit::Wheel(u) = h {
                                let column = usize::from(u);
                                let value = st.wheel[column].value;
                                // Catch a coasting wheel where it is.
                                st.wheel[column].snap(value);
                                let mut velocity = SwipeVelocityTracker::new();
                                velocity.push(y, Instant::now());
                                st.wheel_drag = Some(WheelDrag {
                                    column,
                                    start_y: y,
                                    start_value: value,
                                    moved: false,
                                    velocity,
                                });
                                start_capture = true;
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
                        if st.wheel_drag.is_some() {
                            release_cap = true;
                            st.release_wheel(y_px as f32 * 96.0 / st.dpi);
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
                                TiHit::Wheel(_) => {}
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
                refit(hwnd);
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
                        // Capture taken away mid-drag: settle on the nearest row.
                        if let Some(drag) = st.wheel_drag.take() {
                            let value = st.wheel[drag.column].value.round();
                            st.wheel[drag.column]
                                .set_target(value.clamp(0.0, WHEEL_MAX[drag.column]));
                            st.commit_wheel();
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
            if let Ok(mut r) = reg.try_borrow_mut() {
                if !*r {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(ti_wnd_proc),
                        hInstance: hinst.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellTimerInput"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        *r = true;
                    }
                }
            }
        });

        let mon = monitor_from_cursor();
        let dpi = glass_gfx::fit_dpi(mon.dpi, DIALOG_W, DIALOG_H, mon.work_rect);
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

        glass_gfx::cloak_dialog(hwnd, true);
        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
            drop(backdrop);
            let _ = DestroyWindow(hwnd);
            return None;
        };

        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        open_spring.snap(1.0);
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
            wheel: {
                let secs = initial_secs.clamp(1, 86_400);
                [secs / 3600, (secs % 3600) / 60, secs % 60].map(|v| {
                    let mut spring = Spring::new(v as f32, SpringConfig::WHEEL);
                    if tokens.motion.enabled {
                        spring.value = v as f32 - 2.0;
                    }
                    spring
                })
            },
            wheel_drag: None,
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
        TI_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(st);
            }
        });
        let _ = SetWindowTextW(hwnd, w!("Custom Timer"));
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);
        fade(hwnd, true);

        glass_gfx::run_modal_frame_loop(
            || {
                TI_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| (s.closed, s.animating)))
                        .unwrap_or((true, false))
                })
            },
            || {
                TI_STATE.with(|c| {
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

        fade(hwnd, false);
        let (outcome, already_destroyed) = TI_STATE.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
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
