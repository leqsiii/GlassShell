use glass_core::{Spring, ThemeConfig, UiLang};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged, draw_specular_rim,
    draw_vec_lock, draw_vec_moon, draw_vec_power, draw_vec_restart_arrow, draw_vec_sign_out,
    force_foreground_window, monitor_from_cursor, monitor_from_point, ActiveModalGuard,
    DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, PopupAlignX, PopupAlignY, TextAlign,
};
use glass_win_shell::{execute_hibernate, execute_sign_out, is_hibernate_supported, WinXAction};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, LoadCursorW, PeekMessageW,
    PostQuitMessage, RegisterClassExW, SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage,
    WaitMessage, HMENU, HWND_TOPMOST, IDC_ARROW, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerChoice {
    Lock,
    Sleep,
    Hibernate,
    SignOut,
    Restart,
    ShutDown,
}

impl PowerChoice {
    fn needs_confirm(self) -> bool {
        matches!(self, Self::SignOut | Self::Restart | Self::ShutDown)
    }

    fn is_danger(self) -> bool {
        matches!(self, Self::ShutDown)
    }

    fn label(self, lang: UiLang) -> &'static str {
        match self {
            Self::Lock => lang.t("power.lock"),
            Self::Sleep => lang.t("power.sleep"),
            Self::Hibernate => lang.t("power.hibernate"),
            Self::SignOut => lang.t("power.sign_out"),
            Self::Restart => lang.t("power.restart"),
            Self::ShutDown => lang.t("power.shut_down"),
        }
    }

    fn confirm_hint(self, lang: UiLang) -> &'static str {
        match self {
            Self::SignOut => lang.t("power.confirm_sign_out"),
            Self::Restart => lang.t("power.confirm_restart"),
            Self::ShutDown => lang.t("power.confirm_shut_down"),
            _ => "",
        }
    }

    fn execute(self) {
        match self {
            Self::Lock => WinXAction::LockScreen.execute(),
            Self::Sleep => WinXAction::Sleep.execute(),
            Self::Hibernate => {
                let _ = execute_hibernate();
            }
            Self::SignOut => {
                let _ = execute_sign_out();
            }
            Self::Restart => WinXAction::Restart.execute(),
            Self::ShutDown => WinXAction::Shutdown.execute(),
        }
    }
}

struct PowerMenuState {
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    tokens: DesignTokens,
    lang: UiLang,
    dpi: f32,
    w_dip: f32,
    h_dip: f32,
    items: Vec<PowerChoice>,
    rects: Vec<D2D_RECT_F>,
    hovered: Option<usize>,
    tracking_mouse: bool,
    pressed: Option<usize>,
    armed: Option<(usize, Instant)>,
    kb_idx: Option<usize>,
    open_spring: Spring,
    hover_anims: Vec<f32>,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    activated: bool,
    opened_at: Instant,
    chosen: Option<PowerChoice>,
    closed: bool,
}

static POWER_OPEN: AtomicBool = AtomicBool::new(false);

thread_local! {
    static POWER_ST: RefCell<Option<PowerMenuState>> = const { RefCell::new(None) };
    static POWER_REG: RefCell<bool> = const { RefCell::new(false) };
}

fn build_power_items(can_hibernate: bool) -> Vec<PowerChoice> {
    let mut v = vec![PowerChoice::Lock, PowerChoice::Sleep];
    if can_hibernate {
        v.push(PowerChoice::Hibernate);
    }
    v.push(PowerChoice::SignOut);
    v.push(PowerChoice::Restart);
    v.push(PowerChoice::ShutDown);
    v
}

fn layout_power_cards(items_len: usize, rtl: bool) -> (f32, f32, Vec<D2D_RECT_F>) {
    let cols = 3usize;
    let rows = items_len.div_ceil(cols).max(1);
    let pad = 16.0_f32;
    let gap = 10.0_f32;
    let card_w = 104.0_f32;
    let card_h = 88.0_f32;
    let header_h = 34.0_f32;
    let footer_h = 26.0_f32;

    let w = pad * 2.0 + card_w * cols as f32 + gap * (cols as f32 - 1.0);
    let h = pad
        + header_h
        + rows as f32 * card_h
        + (rows.saturating_sub(1)) as f32 * gap
        + footer_h
        + pad * 0.5;

    let mut rects = Vec::with_capacity(items_len);
    for idx in 0..items_len {
        let r = idx / cols;
        let c = idx % cols;
        // Center incomplete bottom row gracefully (e.g. 5 items when hibernate is disabled)
        let items_in_row = if r + 1 == rows {
            items_len - r * cols
        } else {
            cols
        };
        let row_w = items_in_row as f32 * card_w + (items_in_row.saturating_sub(1)) as f32 * gap;
        let row_left = (w - row_w) * 0.5;
        let visual_c = if rtl {
            items_in_row.saturating_sub(1) - c
        } else {
            c
        };
        let x = row_left + visual_c as f32 * (card_w + gap);
        let y = pad + header_h + r as f32 * (card_h + gap);
        rects.push(D2D_RECT_F {
            left: x,
            top: y,
            right: x + card_w,
            bottom: y + card_h,
        });
    }
    (w, h, rects)
}

fn rect_hit(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

impl PowerMenuState {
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

    fn trigger_index(&mut self, idx: usize) {
        let Some(&choice) = self.items.get(idx) else {
            return;
        };
        if choice.needs_confirm() {
            if let Some((armed_idx, armed_at)) = self.armed {
                if armed_idx == idx && armed_at.elapsed().as_secs_f32() <= 4.0 {
                    self.chosen = Some(choice);
                    self.closed = true;
                    return;
                }
            }
            self.armed = Some((idx, Instant::now()));
            self.mark_animating();
            self.render();
        } else {
            self.chosen = Some(choice);
            self.closed = true;
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0005, 0.02);
        self.last_frame = now;

        let motion = self.tokens.motion;
        let mut still = motion.step_spring(&mut self.open_spring, dt);
        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.04 {
            self.closed = true;
            self.animating = false;
            return;
        }

        if let Some((_, armed_at)) = self.armed {
            if armed_at.elapsed().as_secs_f32() > 4.0 {
                self.armed = None;
            } else {
                still = true;
            }
        }

        for (i, v) in self.hover_anims.iter_mut().enumerate() {
            let tgt = if self.hovered == Some(i) || self.kb_idx == Some(i) {
                1.0
            } else {
                0.0
            };
            let (nv, mv) = motion.approach(*v, tgt, dt, motion.fast_ms);
            *v = nv;
            if mv {
                still = true;
            }
        }

        if let Some(ref bd) = self.backdrop {
            if self.closing && t <= 0.25 {
                bd.hide();
            }
        }

        self.render();
        self.animating = still || self.closing;
    }

    fn render(&self) {
        let ctx = &self.surface.d2d_ctx;
        let t = &self.tokens;
        let a = self.open_spring.value.clamp(0.0, 1.0);
        let scale = 0.94 + 0.06 * a;
        let cx_all = self.w_dip * 0.5;
        let cy_all = self.h_dip * 0.5;
        let ts = t.text_scale.clamp(0.85, 1.35);
        let rtl = self.lang.is_rtl();

        let frame = self.surface.begin_frame_guard();
        unsafe {
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let xf = Matrix3x2::translation(-cx_all, -cy_all)
                * Matrix3x2 {
                    M11: scale,
                    M12: 0.0,
                    M21: 0.0,
                    M22: scale,
                    M31: 0.0,
                    M32: 0.0,
                }
                * Matrix3x2::translation(cx_all, cy_all + (1.0 - a) * -8.0);
            ctx.SetTransform(&xf);

            let top_c = color_with_alpha(t.surface_elevated, a);
            let bot_c = color_with_alpha(t.surface_glass, a);
            let tile_hairline_c = color_with_alpha(t.border, 0.65 * a);
            let text_c = color_with_alpha(t.text, 0.98 * a);
            let muted_c = color_with_alpha(t.muted, 0.90 * a);
            let danger_c = color_with_alpha(t.danger, a);
            let accent_c = color_with_alpha(t.accent, a);

            let Ok(bg_b) = self
                .surface
                .get_or_create_vertical_gradient(top_c, bot_c, 0.0, self.h_dip)
            else {
                ctx.SetTransform(&Matrix3x2::identity());
                let _ = frame.finish_immediate(&self.surface);
                return;
            };
            let (Ok(text_b), Ok(muted_b), Ok(font_hdr), Ok(font_lbl), Ok(font_sub)) = (
                self.surface.get_or_create_brush(text_c),
                self.surface.get_or_create_brush(muted_c),
                self.surface.create_font_ex(
                    13.0 * ts,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                ),
                self.surface
                    .create_font_ex(11.6 * ts, FontWeight::Medium, TextAlign::Center, rtl),
                self.surface
                    .create_font_ex(10.0 * ts, FontWeight::Regular, TextAlign::Center, rtl),
            ) else {
                ctx.SetTransform(&Matrix3x2::identity());
                let _ = frame.finish_immediate(&self.surface);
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

            // Header title + Power glyph
            let icon_cx = if rtl { self.w_dip - 26.0 } else { 26.0 };
            let _ = draw_vec_power(&self.surface, icon_cx, 29.0, 14.0, accent_c);
            let hdr_txt = self.lang.t("power.title");
            let hw: Vec<u16> = hdr_txt.encode_utf16().collect();
            let hdr_rect = if rtl {
                D2D_RECT_F {
                    left: 18.0,
                    top: 18.0,
                    right: self.w_dip - 40.0,
                    bottom: 40.0,
                }
            } else {
                D2D_RECT_F {
                    left: 40.0,
                    top: 18.0,
                    right: self.w_dip - 18.0,
                    bottom: 40.0,
                }
            };
            ctx.DrawText(
                &hw,
                &font_hdr,
                &hdr_rect,
                &text_b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            // Action cards
            for (idx, (&choice, &raw_r)) in self.items.iter().zip(self.rects.iter()).enumerate() {
                let hov = self.hover_anims.get(idx).copied().unwrap_or(0.0);
                let is_armed = self.armed.map(|(ai, _)| ai == idx).unwrap_or(false);
                let is_pressed = self.pressed == Some(idx);
                let lift = -2.2 * hov + if is_pressed { 1.5 } else { 0.0 };
                let r = D2D_RECT_F {
                    left: raw_r.left,
                    top: raw_r.top + lift,
                    right: raw_r.right,
                    bottom: raw_r.bottom + lift,
                };
                let rr = D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: 11.0,
                    radiusY: 11.0,
                };

                let fill_c = if is_armed {
                    if choice.is_danger() {
                        D2D1_COLOR_F {
                            r: t.danger.r,
                            g: t.danger.g,
                            b: t.danger.b,
                            a: 0.88 * a,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: t.accent.r,
                            g: t.accent.g,
                            b: t.accent.b,
                            a: 0.86 * a,
                        }
                    }
                } else if choice.is_danger() {
                    D2D1_COLOR_F {
                        r: t.danger.r,
                        g: t.danger.g,
                        b: t.danger.b,
                        a: (0.10 + 0.14 * hov) * a,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: t.card.r + (t.card_hover.r - t.card.r) * hov,
                        g: t.card.g + (t.card_hover.g - t.card.g) * hov,
                        b: t.card.b + (t.card_hover.b - t.card.b) * hov,
                        a: (t.card.a + (t.card_hover.a - t.card.a) * hov) * a,
                    }
                };
                if let Ok(fb) = self.surface.get_or_create_brush(fill_c) {
                    ctx.FillRoundedRectangle(&rr, &fb);
                }
                let card_border = if is_armed {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.28 * a,
                    }
                } else if choice.is_danger() {
                    D2D1_COLOR_F {
                        r: t.danger.r,
                        g: t.danger.g,
                        b: t.danger.b,
                        a: (0.20 + 0.24 * hov) * a,
                    }
                } else if hov > 0.05 {
                    color_with_alpha(t.specular_top, (0.55 + 0.35 * hov) * a)
                } else {
                    tile_hairline_c
                };
                if let Ok(bb) = self.surface.get_or_create_brush(card_border) {
                    ctx.DrawRoundedRectangle(&rr, &bb, if is_armed { 1.0 } else { 0.75 }, None);
                }

                // Icon circle badge
                let icx = (r.left + r.right) * 0.5;
                let icy = r.top + 32.0;
                let badge_c = if is_armed {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.22 * a,
                    }
                } else if choice.is_danger() {
                    D2D1_COLOR_F {
                        r: t.danger.r,
                        g: t.danger.g,
                        b: t.danger.b,
                        a: 0.22 * a,
                    }
                } else {
                    color_with_alpha(t.surface_hover, (0.75 + 0.25 * hov) * a)
                };
                if let Ok(bg_circle) = self.surface.get_or_create_brush(badge_c) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: icx, y: icy },
                            radiusX: 18.0,
                            radiusY: 18.0,
                        },
                        &bg_circle,
                    );
                }

                let fg_c = if is_armed {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.98 * a,
                    }
                } else if choice.is_danger() {
                    danger_c
                } else {
                    text_c
                };

                match choice {
                    PowerChoice::Lock => {
                        let _ = draw_vec_lock(&self.surface, icx, icy, 17.0, fg_c);
                    }
                    PowerChoice::Sleep => {
                        let _ = draw_vec_moon(&self.surface, icx, icy, 16.5, fg_c);
                    }
                    PowerChoice::Hibernate => {
                        // Crisp double-moon/pause-sleep glyph
                        let _ = draw_vec_moon(&self.surface, icx - 1.5, icy, 15.5, fg_c);
                        if let Ok(dot_b) = self.surface.get_or_create_brush(fg_c) {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: icx + 6.5,
                                        y: icy - 5.5,
                                    },
                                    radiusX: 2.0,
                                    radiusY: 2.0,
                                },
                                &dot_b,
                            );
                        }
                    }
                    PowerChoice::SignOut => {
                        let _ = draw_vec_sign_out(&self.surface, icx, icy, 16.5, fg_c);
                    }
                    PowerChoice::Restart => {
                        let _ = draw_vec_restart_arrow(&self.surface, icx, icy, 16.5, fg_c);
                    }
                    PowerChoice::ShutDown => {
                        let _ = draw_vec_power(&self.surface, icx, icy, 17.5, fg_c);
                    }
                }

                let lbl_text = if is_armed {
                    choice.confirm_hint(self.lang)
                } else {
                    choice.label(self.lang)
                };
                let lw: Vec<u16> = lbl_text.encode_utf16().collect();
                if let Ok(lb) = self.surface.get_or_create_brush(fg_c) {
                    ctx.DrawText(
                        &lw,
                        &font_lbl,
                        &D2D_RECT_F {
                            left: r.left + 4.0,
                            top: r.bottom - 28.0,
                            right: r.right - 4.0,
                            bottom: r.bottom - 6.0,
                        },
                        &lb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                // Smooth countdown bar when armed for confirmation
                if let Some((ai, armed_at)) = self.armed {
                    if ai == idx {
                        let rem = (1.0 - armed_at.elapsed().as_secs_f32() / 4.0).clamp(0.0, 1.0);
                        let bar_w = (r.right - r.left - 16.0) * rem;
                        if let Ok(pb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.72 * a,
                        }) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: r.left + 8.0,
                                        top: r.bottom - 5.0,
                                        right: r.left + 8.0 + bar_w,
                                        bottom: r.bottom - 2.5,
                                    },
                                    radiusX: 1.2,
                                    radiusY: 1.2,
                                },
                                &pb,
                            );
                        }
                    }
                }
            }

            // Subtle footer hint
            let hint = self.lang.t("power.footer_hint");
            let hint_w: Vec<u16> = hint.encode_utf16().collect();
            ctx.DrawText(
                &hint_w,
                &font_sub,
                &D2D_RECT_F {
                    left: 12.0,
                    top: self.h_dip - 26.0,
                    right: self.w_dip - 12.0,
                    bottom: self.h_dip - 6.0,
                },
                &muted_b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            ctx.SetTransform(&Matrix3x2::identity());
        }
        let _ = frame.finish_immediate(&self.surface);
    }
}

unsafe extern "system" fn power_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        power_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn power_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            POWER_ST.with(|c| {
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
                        let next = st.rects.iter().position(|&r| rect_hit(r, x, y));
                        if next != st.hovered {
                            st.hovered = next;
                            st.kb_idx = None;
                            st.mark_animating();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            POWER_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.tracking_mouse = false;
                        if st.hovered.is_some() || st.pressed.is_some() {
                            st.hovered = None;
                            st.pressed = None;
                            st.mark_animating();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                POWER_ST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.dpi = new_dpi;
                            let w_px = (st.w_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            let h_px = (st.h_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            let rad_px = (st.tokens.radius_window * new_dpi / 96.0).round() as i32;
                            if let Some(ref bd) = st.backdrop {
                                bd.sync_pair_rounded(
                                    hwnd,
                                    HWND_TOPMOST,
                                    r.left,
                                    r.top,
                                    w_px,
                                    h_px,
                                    rad_px,
                                    SWP_NOZORDER | SWP_NOACTIVATE,
                                    true,
                                );
                            } else {
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND::default(),
                                    r.left,
                                    r.top,
                                    w_px,
                                    h_px,
                                    SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            }
                            let _ = st.surface.resize(w_px as u32, h_px as u32, new_dpi);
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
            POWER_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        st.pressed = st.rects.iter().position(|&r| rect_hit(r, x, y));
                        st.render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            POWER_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.pressed = None;
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        if let Some(idx) = st.rects.iter().position(|&r| rect_hit(r, x, y)) {
                            st.trigger_index(idx);
                        } else {
                            st.armed = None;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            POWER_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let n = st.items.len();
                        let rtl = st.lang.is_rtl();
                        let next_key = if rtl { VK_LEFT.0 } else { VK_RIGHT.0 };
                        let prev_key = if rtl { VK_RIGHT.0 } else { VK_LEFT.0 };
                        if vk == VK_ESCAPE.0 {
                            st.request_close();
                        } else if vk == next_key || vk == VK_TAB.0 || vk == VK_DOWN.0 {
                            if n > 0 {
                                st.kb_idx = Some(match st.kb_idx {
                                    Some(i) => (i + 1) % n,
                                    None => 0,
                                });
                                st.mark_animating();
                            }
                        } else if vk == prev_key || vk == VK_UP.0 {
                            if n > 0 {
                                st.kb_idx = Some(match st.kb_idx {
                                    Some(i) => (i + n - 1) % n,
                                    None => n - 1,
                                });
                                st.mark_animating();
                            }
                        } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                            if let Some(idx) = st.kb_idx.or(st.hovered) {
                                st.trigger_index(idx);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            POWER_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if state != WA_INACTIVE {
                            st.activated = true;
                        } else if st.activated && st.opened_at.elapsed().as_millis() > 140 {
                            st.request_close();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            POWER_ST.with(|c| {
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

/// Shows the dedicated animated glass Power Menu (Lock, Sleep, Hibernate, Sign Out, Restart, Shut Down)
/// and executes the confirmed action immediately after dismissing the panel cleanly.
pub fn show_power_menu(
    anchor_x_px: Option<i32>,
    anchor_y_px: Option<i32>,
    lang: UiLang,
    theme: &ThemeConfig,
) {
    if POWER_OPEN.swap(true, Ordering::SeqCst) {
        return;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            POWER_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    let items = build_power_items(is_hibernate_supported());
    let (w_dip, h_dip, rects) = layout_power_cards(items.len(), lang.is_rtl());
    let tokens = DesignTokens::from_theme(theme);

    let chosen = unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        POWER_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(power_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellPowerMenu"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellPowerMenu"),
            w!("Power"),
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
            return;
        };

        let mon = match (anchor_x_px, anchor_y_px) {
            (Some(ax), Some(ay)) => monitor_from_point(POINT { x: ax, y: ay }),
            _ => monitor_from_cursor(),
        };
        let dpi = mon.dpi;
        let w_px = (w_dip * dpi / 96.0).round() as i32;
        let h_px = (h_dip * dpi / 96.0).round() as i32;
        let margin_px = (10.0 * dpi / 96.0).round() as i32;
        let work = mon.work_rect;
        let (x_px, y_px, _, _) = match (anchor_x_px, anchor_y_px) {
            (Some(ax), Some(ay)) => clamp_popup_rect_in_work_area(
                ax,
                ay,
                w_px,
                h_px,
                work,
                margin_px,
                PopupAlignX::AlignLeftToAnchor,
                PopupAlignY::BelowAnchor,
            ),
            _ => clamp_popup_rect_in_work_area(
                0,
                0,
                w_px,
                h_px,
                work,
                margin_px,
                PopupAlignX::CenterInWorkArea,
                PopupAlignY::UpperFraction(0.42),
            ),
        };

        let backdrop = GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled);
        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
            if let Some(ref bd) = backdrop {
                bd.hide();
            }
            let _ = DestroyWindow(hwnd);
            return;
        };

        let motion_on = tokens.motion.enabled;
        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if motion_on {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let rad_px = (tokens.radius_window * dpi / 96.0).round() as i32;
        let hover_anims = vec![0.0_f32; items.len()];

        let st = PowerMenuState {
            backdrop,
            surface,
            tokens,
            lang,
            dpi,
            w_dip,
            h_dip,
            items,
            rects,
            hovered: None,
            tracking_mouse: false,
            pressed: None,
            armed: None,
            kb_idx: None,
            open_spring,
            hover_anims,
            closing: false,
            animating: motion_on,
            last_frame: Instant::now(),
            activated: false,
            opened_at: Instant::now(),
            chosen: None,
            closed: false,
        };

        let _ = SetWindowTextW(hwnd, w!("GlassShell Power"));
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_NOACTIVATE);
        st.render();
        POWER_ST.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);

        POWER_ST.with(|c| {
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
            let (closed, animating) = POWER_ST.with(|c| {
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
                    let closed_now = POWER_ST.with(|c| {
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
                let still = POWER_ST.with(|c| {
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
                    let closed_now = POWER_ST.with(|c| {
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

        let res = POWER_ST.with(|c| c.borrow_mut().take().and_then(|s| s.chosen));
        drop(_modal_guard);
        let _ = DestroyWindow(hwnd);
        glass_gfx::trim_gpu_memory();
        res
    };

    if let Some(action) = chosen {
        action.execute();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_menu_layout_centers_incomplete_row_when_hibernate_unavailable() {
        let items_6 = build_power_items(true);
        let items_5 = build_power_items(false);
        assert_eq!(items_6.len(), 6);
        assert_eq!(items_5.len(), 5);
        let (w6, h6, r6) = layout_power_cards(items_6.len(), false);
        let (w5, h5, r5) = layout_power_cards(items_5.len(), false);
        assert_eq!(r6.len(), 6);
        assert_eq!(r5.len(), 5);
        assert!((w6 - w5).abs() < 0.01);
        assert!((h6 - h5).abs() < 0.01);
        // Bottom row of 5-item grid (indices 3 & 4) should be horizontally symmetric
        let left_margin = r5[3].left;
        let right_margin = w5 - r5[4].right;
        assert!((left_margin - right_margin).abs() < 0.5);
    }

    #[test]
    fn power_menu_layout_mirrors_columns_in_rtl() {
        let (_, _, ltr) = layout_power_cards(6, false);
        let (_, _, rtl) = layout_power_cards(6, true);
        assert!(ltr[0].left < ltr[2].left);
        assert!(rtl[0].left > rtl[2].left);
        assert!((ltr[0].left - rtl[2].left).abs() < 0.01);
        assert!((ltr[2].left - rtl[0].left).abs() < 0.01);
    }
}
