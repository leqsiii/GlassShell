use crate::backdrop::GlassBackdropWindow;
use crate::components::{draw_button, ButtonVariant, ControlState};
use crate::icons_vec::{
    draw_vec_lock, draw_vec_moon, draw_vec_power, draw_vec_refresh, draw_vec_restart_arrow,
    draw_vec_sign_out,
};
use crate::monitor::{
    clamp_popup_rect_in_work_area, dpi_from_wm_dpichanged, monitor_from_cursor, PopupAlignX,
    PopupAlignY,
};
use crate::popover::{force_foreground_window, ActiveModalGuard};
use crate::surface::{FontWeight, GfxSurface, TextAlign};
use crate::theme::{color_with_alpha, DesignTokens};
use glass_core::{Spring, ThemeConfig};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, LoadCursorW, PeekMessageW,
    PostQuitMessage, RegisterClassExW, SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage,
    WaitMessage, HMENU, HWND_TOPMOST, IDC_ARROW, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SW_SHOW, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCACTIVATE, WM_QUIT, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmDialogIcon {
    Power,
    Restart,
    SignOut,
    Sleep,
    Hibernate,
    Lock,
    AppRestart,
    AppQuit,
}

pub struct ConfirmDialogOptions<'a> {
    pub icon: ConfirmDialogIcon,
    pub title: &'a str,
    pub message: &'a str,
    pub confirm_label: &'a str,
    pub cancel_label: &'a str,
    pub danger: bool,
    pub rtl: bool,
    pub theme: &'a ThemeConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfirmBtn {
    Cancel = 0,
    Confirm = 1,
}

const DIALOG_WIDTH_DIP: f32 = 328.0;

pub fn compute_confirm_dialog_height(title: &str, message: &str) -> f32 {
    let title_lines = ((title.chars().count() as f32) / 26.0)
        .ceil()
        .clamp(1.0, 2.0);
    let msg_lines = ((message.chars().count() as f32) / 36.0)
        .ceil()
        .clamp(1.0, 3.0);
    (168.0 + title_lines * 20.0 + msg_lines * 17.0).clamp(226.0, 264.0)
}

struct ConfirmDialogState {
    hwnd: HWND,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    tokens: DesignTokens,
    icon: ConfirmDialogIcon,
    title: String,
    message: String,
    confirm_label: String,
    cancel_label: String,
    danger: bool,
    rtl: bool,
    tracking_mouse: bool,
    dpi: f32,
    width_dip: f32,
    height_dip: f32,
    x_px: i32,
    target_y_px: i32,
    last_win_x_px: i32,
    last_win_y_px: i32,
    w_px: i32,
    h_px: i32,
    hovered_btn: Option<ConfirmBtn>,
    pressed_btn: Option<ConfirmBtn>,
    focused_btn: ConfirmBtn,
    kb_nav: bool,
    cancel_hover_anim: f32,
    confirm_hover_anim: f32,
    shake_t: f32,
    open_spring: Spring,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    confirmed: bool,
    closed: bool,
}

thread_local! {
    static CONFIRM_DLG: RefCell<Option<ConfirmDialogState>> = const { RefCell::new(None) };
    static CONFIRM_REG: RefCell<bool> = const { RefCell::new(false) };
}
static CONFIRM_OPEN: AtomicBool = AtomicBool::new(false);

/// Computes `(cancel_rect, confirm_rect)` in DIPs, mirroring horizontally for RTL layouts.
pub fn compute_confirm_button_rects(
    width_dip: f32,
    height_dip: f32,
    rtl: bool,
) -> (D2D_RECT_F, D2D_RECT_F) {
    let pad_x = 20.0_f32;
    let gap = 10.0_f32;
    let btn_h = 34.0_f32;
    let bottom_pad = 18.0_f32;
    let btn_w = (width_dip - pad_x * 2.0 - gap) * 0.5;
    let top = height_dip - bottom_pad - btn_h;
    let left_r = D2D_RECT_F {
        left: pad_x,
        top,
        right: pad_x + btn_w,
        bottom: top + btn_h,
    };
    let right_r = D2D_RECT_F {
        left: pad_x + btn_w + gap,
        top,
        right: width_dip - pad_x,
        bottom: top + btn_h,
    };
    if rtl {
        (right_r, left_r)
    } else {
        (left_r, right_r)
    }
}

impl ConfirmDialogState {
    fn button_rects(&self) -> (D2D_RECT_F, D2D_RECT_F) {
        compute_confirm_button_rects(self.width_dip, self.height_dip, self.rtl)
    }

    fn hit_test_btn(&self, x: f32, y: f32) -> Option<ConfirmBtn> {
        let (cr, okr) = self.button_rects();
        if x >= cr.left && x <= cr.right && y >= cr.top && y <= cr.bottom {
            Some(ConfirmBtn::Cancel)
        } else if x >= okr.left && x <= okr.right && y >= okr.top && y <= okr.bottom {
            Some(ConfirmBtn::Confirm)
        } else {
            None
        }
    }

    fn request_close(&mut self, confirmed: bool) {
        if !self.closing {
            self.confirmed = confirmed;
            self.closing = true;
            self.pressed_btn = None;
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
            if !self.animating {
                self.last_frame = Instant::now();
            }
            self.animating = true;
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0005, 0.018);
        self.last_frame = now;

        let spring_still = self.tokens.motion.step_spring(&mut self.open_spring, dt);
        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }

        let c_tgt = if self.hovered_btn == Some(ConfirmBtn::Cancel) {
            1.0
        } else {
            0.0
        };
        let o_tgt = if self.hovered_btn == Some(ConfirmBtn::Confirm) {
            1.0
        } else {
            0.0
        };
        let (next_c, c_moving) = self.tokens.motion.approach(
            self.cancel_hover_anim,
            c_tgt,
            dt,
            self.tokens.motion.fast_ms,
        );
        let (next_o, o_moving) = self.tokens.motion.approach(
            self.confirm_hover_anim,
            o_tgt,
            dt,
            self.tokens.motion.fast_ms,
        );
        self.cancel_hover_anim = next_c;
        self.confirm_hover_anim = next_o;

        if self.shake_t > 0.0 {
            if !self.tokens.motion.enabled {
                self.shake_t = 0.0;
            } else {
                self.shake_t = (self.shake_t - dt * 3.4).max(0.0);
            }
        }

        let hover_still = c_moving || o_moving;
        let shake_still = self.shake_t > 0.001;

        let slide_y = ((1.0 - t) * -10.0 * self.dpi / 96.0).round() as i32;
        let shake_x = if self.shake_t > 0.0 {
            ((self.shake_t * std::f32::consts::PI * 6.0).sin() * 5.0 * self.shake_t * self.dpi
                / 96.0)
                .round() as i32
        } else {
            0
        };
        let new_x_px = self.x_px + shake_x;
        let new_y_px = self.target_y_px + slide_y;
        let moved = new_x_px != self.last_win_x_px || new_y_px != self.last_win_y_px;
        if self.closing && t <= 0.25 {
            if let Some(ref bd) = self.backdrop {
                bd.hide();
            }
            if moved {
                self.last_win_x_px = new_x_px;
                self.last_win_y_px = new_y_px;
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        new_x_px,
                        new_y_px,
                        self.w_px,
                        self.h_px,
                        SWP_NOACTIVATE,
                    );
                }
            }
        } else if moved {
            self.last_win_x_px = new_x_px;
            self.last_win_y_px = new_y_px;
            if let Some(ref bd) = self.backdrop {
                bd.move_pair_behind(
                    self.hwnd,
                    HWND_TOPMOST,
                    new_x_px,
                    new_y_px,
                    self.w_px,
                    self.h_px,
                    SWP_NOACTIVATE,
                );
            } else {
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        new_x_px,
                        new_y_px,
                        self.w_px,
                        self.h_px,
                        SWP_NOACTIVATE,
                    );
                }
            }
        }

        self.render();
        self.animating = spring_still || hover_still || shake_still || self.closing;
    }

    fn draw_centered_wrapped_text(
        &self,
        text: &str,
        font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
        rect: D2D_RECT_F,
        brush: &ID2D1Brush,
    ) {
        if text.is_empty() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let max_w = (rect.right - rect.left).max(1.0);
        let max_h = (rect.bottom - rect.top).max(1.0);
        unsafe {
            if let Ok(layout) = self
                .surface
                .dwrite_factory
                .CreateTextLayout(&wide, font, max_w, max_h)
            {
                let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                if self.rtl {
                    let _ = layout.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT);
                }
                if let Some(sign) = self.surface.get_or_create_trimming_sign(font) {
                    let trimming = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    let _ = layout.SetTrimming(&trimming, Some(&sign));
                }
                self.surface.d2d_ctx.DrawTextLayout(
                    D2D_POINT_2F {
                        x: rect.left,
                        y: rect.top,
                    },
                    &layout,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
        }
    }

    fn render(&self) {
        let ctx = &self.surface.d2d_ctx;
        let t = &self.tokens;
        let a = self.open_spring.value.clamp(0.0, 1.0);
        let scale = if self.closing {
            0.94 + 0.06 * a
        } else {
            0.90 + 0.10 * a
        };
        let cx = self.width_dip * 0.5;
        let cy = self.height_dip * 0.5;
        let radius = t.radii.window;

        let frame = self.surface.begin_frame_guard();
        unsafe {
            let xform = Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: cx * (1.0 - scale),
                M32: cy * (1.0 - scale),
            };
            ctx.SetTransform(&xform);

            let _opacity_layer = self.surface.push_opacity_layer(
                a,
                D2D_RECT_F {
                    left: -8.0,
                    top: -8.0,
                    right: self.width_dip + 8.0,
                    bottom: self.height_dip + 8.0,
                },
            );

            let top_c = t.surface_elevated;
            let bot_c = t.surface_glass;
            let border_c = t.border;
            let rim_c = t.rim;
            let text_c = color_with_alpha(t.text, 0.98);
            let muted_c = t.muted;

            let Ok(bg_b) =
                self.surface
                    .get_or_create_vertical_gradient(top_c, bot_c, 0.0, self.height_dip)
            else {
                drop(_opacity_layer);
                ctx.SetTransform(&Matrix3x2::identity());
                return;
            };

            let Ok(border_b) = self.surface.get_or_create_brush(border_c) else {
                drop(_opacity_layer);
                ctx.SetTransform(&Matrix3x2::identity());
                return;
            };
            let Ok(rim_b) = self.surface.get_or_create_brush(rim_c) else {
                drop(_opacity_layer);
                ctx.SetTransform(&Matrix3x2::identity());
                return;
            };
            let Ok(text_b) = self.surface.get_or_create_brush(text_c) else {
                drop(_opacity_layer);
                ctx.SetTransform(&Matrix3x2::identity());
                return;
            };
            let Ok(muted_b) = self.surface.get_or_create_brush(muted_c) else {
                drop(_opacity_layer);
                ctx.SetTransform(&Matrix3x2::identity());
                return;
            };

            let Ok(font_title) = self.surface.create_font_ex(
                t.typography.section_heading + 1.5,
                FontWeight::Bold,
                TextAlign::Center,
                self.rtl,
            ) else {
                drop(_opacity_layer);
                ctx.SetTransform(&Matrix3x2::identity());
                return;
            };
            let Ok(font_msg) = self.surface.create_font_ex(
                t.typography.secondary + 0.5,
                FontWeight::Regular,
                TextAlign::Center,
                self.rtl,
            ) else {
                drop(_opacity_layer);
                ctx.SetTransform(&Matrix3x2::identity());
                return;
            };

            let body_rect = D2D_RECT_F {
                left: 1.0,
                top: 1.0,
                right: self.width_dip - 1.0,
                bottom: self.height_dip - 1.0,
            };
            let full_rr = D2D1_ROUNDED_RECT {
                rect: body_rect,
                radiusX: radius,
                radiusY: radius,
            };

            // Outer shadow + frosted glass fill
            if let Ok(sh_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: t.effects.shadow_opacity,
            }) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 0.0,
                            top: 2.0,
                            right: self.width_dip,
                            bottom: self.height_dip,
                        },
                        radiusX: radius,
                        radiusY: radius,
                    },
                    &sh_b,
                );
            }
            ctx.FillRoundedRectangle(&full_rr, &bg_b);

            // Top macOS-style 56x56 icon medallion
            let med_sz = 56.0_f32;
            let med_top = 24.0_f32;
            let med_rect = D2D_RECT_F {
                left: cx - med_sz * 0.5,
                top: med_top,
                right: cx + med_sz * 0.5,
                bottom: med_top + med_sz,
            };
            let med_rr = D2D1_ROUNDED_RECT {
                rect: med_rect,
                radiusX: 16.0,
                radiusY: 16.0,
            };
            let (badge_top, badge_bot, icon_col) = if self.danger {
                (
                    D2D1_COLOR_F {
                        r: 0.96,
                        g: 0.30,
                        b: 0.32,
                        a: 0.24,
                    },
                    D2D1_COLOR_F {
                        r: 0.86,
                        g: 0.16,
                        b: 0.20,
                        a: 0.34,
                    },
                    t.danger,
                )
            } else {
                match self.icon {
                    ConfirmDialogIcon::Restart
                    | ConfirmDialogIcon::SignOut
                    | ConfirmDialogIcon::AppRestart => (
                        D2D1_COLOR_F {
                            r: 0.96,
                            g: 0.66,
                            b: 0.18,
                            a: 0.22,
                        },
                        D2D1_COLOR_F {
                            r: 0.88,
                            g: 0.52,
                            b: 0.10,
                            a: 0.30,
                        },
                        t.warning,
                    ),
                    _ => (
                        color_with_alpha(t.accent, 0.22),
                        color_with_alpha(t.accent, 0.32),
                        t.accent,
                    ),
                }
            };
            if let Ok(mb) = self.surface.get_or_create_vertical_gradient(
                badge_top,
                badge_bot,
                med_rect.top,
                med_rect.bottom,
            ) {
                ctx.FillRoundedRectangle(&med_rr, &mb);
            }
            if let Ok(mb_border) = self
                .surface
                .get_or_create_brush(color_with_alpha(icon_col, 0.38))
            {
                ctx.DrawRoundedRectangle(&med_rr, &mb_border, 1.0, None);
            }

            let icy = med_top + med_sz * 0.5;
            match self.icon {
                ConfirmDialogIcon::Power | ConfirmDialogIcon::AppQuit => {
                    let _ = draw_vec_power(&self.surface, cx, icy, 28.0, icon_col);
                }
                ConfirmDialogIcon::Restart => {
                    let _ = draw_vec_restart_arrow(&self.surface, cx, icy, 26.0, icon_col);
                }
                ConfirmDialogIcon::AppRestart => {
                    let _ = draw_vec_refresh(&self.surface, cx, icy, 26.0, icon_col, 0.0);
                }
                ConfirmDialogIcon::SignOut => {
                    let _ = draw_vec_sign_out(&self.surface, cx, icy, 26.0, icon_col);
                }
                ConfirmDialogIcon::Sleep | ConfirmDialogIcon::Hibernate => {
                    let _ = draw_vec_moon(&self.surface, cx, icy, 26.0, icon_col);
                }
                ConfirmDialogIcon::Lock => {
                    let _ = draw_vec_lock(&self.surface, cx, icy, 26.0, icon_col);
                }
            }

            // Title & descriptive message
            let title_top = med_top + med_sz + 14.0;
            let (cancel_r, confirm_r) = self.button_rects();
            let text_base: ID2D1Brush = text_b.clone().into();
            let muted_base: ID2D1Brush = muted_b.clone().into();
            self.draw_centered_wrapped_text(
                &self.title,
                &font_title,
                D2D_RECT_F {
                    left: 22.0,
                    top: title_top,
                    right: self.width_dip - 22.0,
                    bottom: title_top + 44.0,
                },
                &text_base,
            );
            let title_est_lines = ((self.title.chars().count() as f32) / 26.0)
                .ceil()
                .clamp(1.0, 2.0);
            let msg_top = title_top + title_est_lines * 21.0 + 4.0;
            self.draw_centered_wrapped_text(
                &self.message,
                &font_msg,
                D2D_RECT_F {
                    left: 22.0,
                    top: msg_top,
                    right: self.width_dip - 22.0,
                    bottom: cancel_r.top - 12.0,
                },
                &muted_base,
            );

            // Unified Cancel & Confirm buttons using DesignTokens & WCAG contrast
            let cancel_state = ControlState {
                hovered: self.hovered_btn == Some(ConfirmBtn::Cancel)
                    || self.cancel_hover_anim > 0.3,
                pressed: self.pressed_btn == Some(ConfirmBtn::Cancel),
                focused: self.kb_nav && self.focused_btn == ConfirmBtn::Cancel,
                disabled: false,
            };
            draw_button(
                &self.surface,
                cancel_r,
                &self.cancel_label,
                ButtonVariant::Secondary,
                cancel_state,
                t,
                1.0,
                self.rtl,
            );

            let confirm_state = ControlState {
                hovered: self.hovered_btn == Some(ConfirmBtn::Confirm)
                    || self.confirm_hover_anim > 0.3,
                pressed: self.pressed_btn == Some(ConfirmBtn::Confirm),
                focused: self.kb_nav && self.focused_btn == ConfirmBtn::Confirm,
                disabled: false,
            };
            draw_button(
                &self.surface,
                confirm_r,
                &self.confirm_label,
                if self.danger {
                    ButtonVariant::Danger
                } else {
                    ButtonVariant::Primary
                },
                confirm_state,
                t,
                1.0,
                self.rtl,
            );

            // Outer border & top glass rim highlight
            ctx.DrawRoundedRectangle(&full_rr, &border_b, 1.0, None);
            ctx.DrawLine(
                D2D_POINT_2F { x: radius, y: 1.6 },
                D2D_POINT_2F {
                    x: self.width_dip - radius,
                    y: 1.6,
                },
                &rim_b,
                1.0,
                None,
            );

            drop(_opacity_layer);
            ctx.SetTransform(&Matrix3x2::identity());
        }
        let _ = frame.finish_immediate(&self.surface);
    }
}

unsafe extern "system" fn confirm_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        confirm_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn confirm_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            CONFIRM_DLG.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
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
                        let next = st.hit_test_btn(x, y);
                        if next != st.hovered_btn || st.kb_nav {
                            st.hovered_btn = next;
                            st.kb_nav = false;
                            if !st.animating {
                                st.last_frame = Instant::now();
                                st.animating = true;
                            }
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            CONFIRM_DLG.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        if st.hovered_btn.is_some() {
                            st.hovered_btn = None;
                            if !st.animating {
                                st.last_frame = Instant::now();
                                st.animating = true;
                            }
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, suggested)) = dpi_from_wm_dpichanged(wparam, lparam) {
                CONFIRM_DLG.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dpi = new_dpi;
                            st.w_px = (st.width_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (st.height_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            st.x_px = suggested.left;
                            st.target_y_px = suggested.top;
                            st.last_win_x_px = suggested.left;
                            st.last_win_y_px = suggested.top;
                            let _ = st.surface.resize(st.w_px as u32, st.h_px as u32, new_dpi);
                            let rad_px = (st.tokens.radii.window * new_dpi / 96.0).round() as i32;
                            if let Some(ref bd) = st.backdrop {
                                bd.sync_pair_rounded(
                                    hwnd,
                                    HWND_TOPMOST,
                                    st.x_px,
                                    st.target_y_px,
                                    st.w_px,
                                    st.h_px,
                                    rad_px,
                                    SWP_NOACTIVATE,
                                    true,
                                );
                            } else {
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND_TOPMOST,
                                    st.x_px,
                                    st.target_y_px,
                                    st.w_px,
                                    st.h_px,
                                    SWP_NOACTIVATE,
                                );
                            }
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
            CONFIRM_DLG.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let hit = st.hit_test_btn(x, y);
                        if hit.is_some() {
                            st.pressed_btn = hit;
                            let _ = SetCapture(hwnd);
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
            CONFIRM_DLG.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let was_pressed = st.pressed_btn.take();
                        if was_pressed.is_some() {
                            let _ = ReleaseCapture();
                        }
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let hit = st.hit_test_btn(x, y);
                        if let (Some(p), Some(h)) = (was_pressed, hit) {
                            if p == h {
                                st.request_close(h == ConfirmBtn::Confirm);
                                return;
                            }
                        }
                        st.render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            CONFIRM_DLG.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.pressed_btn = None;
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let _shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            CONFIRM_DLG.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            st.request_close(false);
                        } else if vk == VK_LEFT.0 || vk == VK_RIGHT.0 || vk == VK_TAB.0 {
                            st.focused_btn = match st.focused_btn {
                                ConfirmBtn::Cancel => ConfirmBtn::Confirm,
                                ConfirmBtn::Confirm => ConfirmBtn::Cancel,
                            };
                            st.kb_nav = true;
                            st.render();
                        } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                            let ok = st.focused_btn == ConfirmBtn::Confirm;
                            st.request_close(ok);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_NCACTIVATE => {
            let active = wparam.0 != 0;
            if !active {
                CONFIRM_DLG.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.closing {
                                st.shake_t = 1.0;
                                if !st.animating {
                                    st.last_frame = Instant::now();
                                    st.animating = true;
                                }
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND_TOPMOST,
                                    0,
                                    0,
                                    0,
                                    0,
                                    windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                                        | SWP_NOACTIVATE,
                                );
                            }
                        }
                    }
                });
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE | WM_DESTROY => {
            CONFIRM_DLG.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.confirmed = false;
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Shows an always-on-top, spring-animated macOS-style frosted glass confirmation dialog centered
/// on the primary screen. Returns `true` if the user confirmed, `false` if cancelled/dismissed.
pub fn show_macos_confirm_dialog(opts: &ConfirmDialogOptions<'_>) -> bool {
    if CONFIRM_OPEN.swap(true, Ordering::SeqCst) {
        return false;
    }
    struct OpenGuard;
    impl Drop for OpenGuard {
        fn drop(&mut self) {
            CONFIRM_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _guard = OpenGuard;

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return false;
        };
        CONFIRM_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(confirm_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellConfirmDialog"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellConfirmDialog"),
            w!(""),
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
            return false;
        };

        let tokens = DesignTokens::from_theme(opts.theme);
        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let width_dip = DIALOG_WIDTH_DIP;
        let height_dip = compute_confirm_dialog_height(opts.title, opts.message);
        let raw_w_px = (width_dip * dpi / 96.0).round() as i32;
        let raw_h_px = (height_dip * dpi / 96.0).round() as i32;
        let margin_px = (16.0 * dpi / 96.0).round() as i32;
        let (x_px, target_y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            0,
            0,
            raw_w_px,
            raw_h_px,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterInWorkArea,
            PopupAlignY::UpperFraction(0.38),
        );

        let backdrop = GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled);
        let slide_y0 = if tokens.motion.enabled {
            (-10.0 * dpi / 96.0).round() as i32
        } else {
            0
        };
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x_px,
            target_y_px + slide_y0,
            w_px,
            h_px,
            SWP_NOACTIVATE,
        );

        let Ok(surface) = GfxSurface::new(hwnd, w_px as u32, h_px as u32, dpi) else {
            if let Some(ref bd) = backdrop {
                bd.hide();
            }
            let _ = DestroyWindow(hwnd);
            return false;
        };

        let mut open_spring = Spring::new(0.0, tokens.motion.snappy_spring);
        if tokens.motion.enabled {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let focused_btn = if opts.danger {
            ConfirmBtn::Cancel
        } else {
            ConfirmBtn::Confirm
        };

        let anim_on = tokens.motion.enabled;
        let rad_px = (tokens.radii.window * dpi / 96.0).round() as i32;
        let st = ConfirmDialogState {
            hwnd,
            backdrop,
            surface,
            tokens,
            icon: opts.icon,
            title: opts.title.to_string(),
            message: opts.message.to_string(),
            confirm_label: opts.confirm_label.to_string(),
            cancel_label: opts.cancel_label.to_string(),
            danger: opts.danger,
            rtl: opts.rtl,
            tracking_mouse: false,
            dpi,
            width_dip,
            height_dip,
            x_px,
            target_y_px,
            last_win_x_px: x_px,
            last_win_y_px: target_y_px + slide_y0,
            w_px,
            h_px,
            hovered_btn: None,
            pressed_btn: None,
            focused_btn,
            kb_nav: false,
            cancel_hover_anim: 0.0,
            confirm_hover_anim: 0.0,
            shake_t: 0.0,
            open_spring,
            closing: false,
            animating: anim_on,
            last_frame: Instant::now(),
            confirmed: false,
            closed: false,
        };
        st.render();
        CONFIRM_DLG.with(|c| {
            let mut g = c.borrow_mut();
            *g = Some(st);
        });
        let _modal_guard = ActiveModalGuard::register(hwnd);

        let _ = SetWindowTextW(hwnd, w!("GlassShell Confirm"));
        CONFIRM_DLG.with(|c| {
            if let Some(ref st_ref) = *c.borrow() {
                if let Some(ref bd) = st_ref.backdrop {
                    bd.sync_pair_rounded(
                        hwnd,
                        HWND_TOPMOST,
                        x_px,
                        target_y_px + slide_y0,
                        w_px,
                        h_px,
                        rad_px,
                        SWP_SHOWWINDOW,
                        true,
                    );
                } else {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        x_px,
                        target_y_px + slide_y0,
                        w_px,
                        h_px,
                        SWP_SHOWWINDOW,
                    );
                }
            }
        });
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);
        CONFIRM_DLG.with(|c| {
            if let Some(st) = c.borrow_mut().as_mut() {
                st.last_frame = Instant::now();
            }
        });

        let mut msg = MSG::default();
        let mut quit_received = false;
        loop {
            let (closed, animating) = CONFIRM_DLG.with(|c| {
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
                }
                if quit_received {
                    break;
                }
                let still_anim = CONFIRM_DLG.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return st.animating && !st.closed;
                        }
                    }
                    false
                });
                if still_anim {
                    crate::wait_for_vblank_or_fallback();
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

        let confirmed =
            CONFIRM_DLG.with(|c| c.borrow_mut().take().map(|s| s.confirmed).unwrap_or(false));
        drop(_modal_guard);
        let _ = DestroyWindow(hwnd);
        crate::surface::trim_gpu_memory();
        confirmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirm_dialog_height_adapts_to_message_length() {
        let short = compute_confirm_dialog_height("Sleep?", "Put PC to sleep?");
        let long = compute_confirm_dialog_height(
            "Shut down your computer now?",
            "Shut down Windows now? Unsaved work in open applications may be lost.",
        );
        assert!(short >= 200.0);
        assert!(long >= short);
        assert!(long <= 264.0);
    }

    #[test]
    fn confirm_dialog_buttons_mirror_horizontally_in_rtl() {
        let (cancel_ltr, confirm_ltr) = compute_confirm_button_rects(328.0, 240.0, false);
        let (cancel_rtl, confirm_rtl) = compute_confirm_button_rects(328.0, 240.0, true);
        assert!(cancel_ltr.right < confirm_ltr.left);
        assert!(confirm_rtl.right < cancel_rtl.left);
        assert!((cancel_ltr.left - confirm_rtl.left).abs() < 0.01);
        assert!((confirm_ltr.right - cancel_rtl.right).abs() < 0.01);
    }
}
