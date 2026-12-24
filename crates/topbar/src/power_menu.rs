use glass_core::{concentric_radius, Spring, SurfaceRole, ThemeConfig, UiLang, R_POPOVER};
use glass_gfx::ControlLight;
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_from_rgba, color_with_alpha, dpi_from_wm_dpichanged,
    draw_specular_rim, draw_tile_plate, draw_vec_lock, draw_vec_moon, draw_vec_power,
    draw_vec_restart_arrow, draw_vec_sign_out, monitor_from_cursor, monitor_from_point,
    os_backdrop_tier, ActiveModalGuard, DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow,
    OsBackdropTier, PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign,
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
    VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, RegisterClassExW, SetWindowPos,
    SetWindowTextW, HMENU, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
    WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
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
    comp_blur: Option<RoundedBlurBackdrop>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PowerEscAction {
    CancelConfirm,
    Close,
}

fn power_escape_action(armed: bool) -> PowerEscAction {
    if armed {
        PowerEscAction::CancelConfirm
    } else {
        PowerEscAction::Close
    }
}

fn next_power_focus_idx(
    current: Option<usize>,
    count: usize,
    vk: u16,
    shift: bool,
    rtl: bool,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let next_key = if rtl { VK_LEFT.0 } else { VK_RIGHT.0 };
    let prev_key = if rtl { VK_RIGHT.0 } else { VK_LEFT.0 };
    if vk == next_key || (vk == VK_TAB.0 && !shift) || vk == VK_DOWN.0 {
        Some(match current {
            Some(i) => (i + 1) % count,
            None => 0,
        })
    } else if vk == prev_key || (vk == VK_TAB.0 && shift) || vk == VK_UP.0 {
        Some(match current {
            Some(i) => (i + count - 1) % count,
            None => count - 1,
        })
    } else {
        current
    }
}

fn layout_power_cards(items_len: usize, rtl: bool) -> (f32, f32, Vec<D2D_RECT_F>) {
    let cols = 3usize;
    let rows = items_len.div_ceil(cols).max(1);
    let pad = 12.0_f32;
    let gap = 10.0_f32;
    let card_w = 104.0_f32;
    let card_h = 84.0_f32;
    let header_h = 34.0_f32;

    let w = pad * 2.0 + card_w * cols as f32 + gap * (cols as f32 - 1.0);
    let h = pad + header_h + rows as f32 * card_h + (rows.saturating_sub(1)) as f32 * gap + pad;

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

/// Computes concentric radii `(outer, pad, tile)` for the Power popup anchored at
/// `R_POPOVER = 24 DIP`, `pad = 12 DIP`, `tile = 12 DIP` at `1.0×` scale.
pub fn compute_power_menu_radii(radius_scale: f32) -> (f32, f32, f32) {
    let s = if radius_scale.is_finite() {
        radius_scale.clamp(0.35, 1.35)
    } else {
        1.0
    };
    let outer = (R_POPOVER * s).clamp(6.0, R_POPOVER * 1.35);
    let pad = 12.0_f32;
    let tile = concentric_radius(outer, pad);
    (outer, pad, tile)
}

impl PowerMenuState {
    fn mark_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
    }

    fn shell_radius_dip(&self) -> f32 {
        compute_power_menu_radii(self.tokens.radii.scale).0
    }

    fn request_close(&mut self) {
        if !self.closing {
            self.closing = true;
            self.open_spring.config = glass_gfx::popover_spring(false);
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
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;

        let motion = self.tokens.motion;
        let mut still = motion.step_presence(&mut self.open_spring, dt);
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

        if self.closing && t <= 0.25 {
            if let Some(ref mut cb) = self.comp_blur {
                cb.set_visible(false);
            }
            if let Some(ref bd) = self.backdrop {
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
        let scale = t.motion.enter_scale(glass_gfx::WINDOW_ENTER_SCALE, a);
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
                * Matrix3x2::translation(
                    cx_all,
                    cy_all
                        + (1.0 - self.tokens.motion.travel(a))
                            * -glass_gfx::POPOVER_ENTER_SLIDE_DIP,
                );
            ctx.SetTransform(&xf);

            let (shell_rad, _pad_dip, tile_rad) = compute_power_menu_radii(t.radii.scale);
            let density = ((t.effects.glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
            let shell_fill_c = if t.effects.high_contrast {
                t.bg_primary
            } else if !t.effects.blur_enabled {
                color_with_alpha(t.popover_bg, 0.98)
            } else {
                // A shell popover: in light it stays as clear as the Dock, unlike window sheets.
                let role = if t.dark {
                    SurfaceRole::ModalSheet
                } else {
                    SurfaceRole::FloatingPopover
                };
                color_from_rgba(role.base_rgba(t.dark, t.glass_preset, density), None)
            };
            let text_c = color_with_alpha(t.text, 0.96 * a);
            let danger_c = color_with_alpha(t.danger, a);
            let accent_c = color_with_alpha(t.accent, a);

            let Ok(bg_b) = self
                .surface
                .get_or_create_brush(color_with_alpha(shell_fill_c, shell_fill_c.a * a))
            else {
                ctx.SetTransform(&Matrix3x2::identity());
                let _ = frame.finish_immediate(&self.surface);
                return;
            };
            let (Ok(text_b), Ok(font_hdr), Ok(font_lbl)) = (
                self.surface.get_or_create_brush(text_c),
                self.surface.create_font_ex(
                    glass_core::T_BODY * ts,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_SECONDARY * ts,
                    FontWeight::Medium,
                    TextAlign::Center,
                    rtl,
                ),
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
                radiusX: shell_rad,
                radiusY: shell_rad,
            };
            ctx.FillRoundedRectangle(&outer_rr, &bg_b);
            draw_specular_rim(&self.surface, outer_rect, shell_rad, t, 0.85 * a);

            // Header title + circular accent Power badge (Card 3B)
            let icon_cx = if rtl { self.w_dip - 22.0 } else { 22.0 };
            if let Ok(hdr_badge_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                r: accent_c.r,
                g: accent_c.g,
                b: accent_c.b,
                a: 0.20 * a,
            }) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: icon_cx,
                            y: 24.0,
                        },
                        radiusX: t.radii.control,
                        radiusY: t.radii.control,
                    },
                    &hdr_badge_b,
                );
            }
            let _ = draw_vec_power(&self.surface, icon_cx, 24.0, 12.0, accent_c);
            let hdr_txt = self.lang.t("power.title");
            let hw: Vec<u16> = hdr_txt.encode_utf16().collect();
            let hdr_rect = if rtl {
                D2D_RECT_F {
                    left: 14.0,
                    top: 13.0,
                    right: self.w_dip - 38.0,
                    bottom: 35.0,
                }
            } else {
                D2D_RECT_F {
                    left: 38.0,
                    top: 13.0,
                    right: self.w_dip - 14.0,
                    bottom: 35.0,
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

            // Single-layer 3x2 action tiles (`pad 12 -> 12 DIP` concentric tiles)
            for (idx, (&choice, &raw_r)) in self.items.iter().zip(self.rects.iter()).enumerate() {
                let hov = self.hover_anims.get(idx).copied().unwrap_or(0.0);
                let is_armed = self.armed.map(|(ai, _)| ai == idx).unwrap_or(false);
                let is_pressed = self.pressed == Some(idx);
                let light = ControlLight {
                    hover: hov,
                    pressed: is_pressed,
                };
                let r = light.rect(raw_r, t);
                let rr = D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: tile_rad,
                    radiusY: tile_rad,
                };

                let fill_c = if is_armed {
                    Some(if choice.is_danger() {
                        D2D1_COLOR_F {
                            r: t.danger.r,
                            g: t.danger.g,
                            b: t.danger.b,
                            a: 0.90 * a,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: t.accent.r,
                            g: t.accent.g,
                            b: t.accent.b,
                            a: 0.92 * a,
                        }
                    })
                } else if choice.is_danger() {
                    Some(D2D1_COLOR_F {
                        r: t.danger.r,
                        g: t.danger.g,
                        b: t.danger.b,
                        a: (0.16 + 0.12 * hov) * a,
                    })
                } else {
                    None
                };
                match fill_c {
                    Some(color) => {
                        if let Ok(fb) = self.surface.get_or_create_brush(color) {
                            ctx.FillRoundedRectangle(&rr, &fb);
                        }
                    }
                    None => draw_tile_plate(&self.surface, r, tile_rad, t, hov, a),
                }
                if is_pressed {
                    if let Ok(shade) = self.surface.get_or_create_brush(t.press_shade(a)) {
                        ctx.FillRoundedRectangle(&rr, &shade);
                    }
                }
                light.draw_glint(&self.surface, r, tile_rad, t, a);
                if self.kb_idx == Some(idx) {
                    let ring_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: r.left - 2.0,
                            top: r.top - 2.0,
                            right: r.right + 2.0,
                            bottom: r.bottom + 2.0,
                        },
                        radiusX: tile_rad + 2.0,
                        radiusY: tile_rad + 2.0,
                    };
                    if let Ok(kb_b) = self
                        .surface
                        .get_or_create_brush(color_with_alpha(accent_c, 0.75 * a))
                    {
                        ctx.DrawRoundedRectangle(&ring_rr, &kb_b, 2.0, None);
                    }
                }

                // Crisp circular monochrome icon badge (28x28 DIP)
                let icx = (r.left + r.right) * 0.5;
                let icy = r.top + 30.0;
                let badge_c = if is_armed {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.20 * a,
                    }
                } else if choice.is_danger() {
                    D2D1_COLOR_F {
                        r: t.danger.r,
                        g: t.danger.g,
                        b: t.danger.b,
                        a: 0.25 * a,
                    }
                } else if t.dark {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: (0.10 + 0.06 * hov) * a,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 12.0 / 255.0,
                        g: 14.0 / 255.0,
                        b: 18.0 / 255.0,
                        a: (0.07 + 0.05 * hov) * a,
                    }
                };
                if let Ok(bg_circle) = self.surface.get_or_create_brush(badge_c) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: icx, y: icy },
                            radiusX: 14.0,
                            radiusY: 14.0,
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
                        let _ = draw_vec_lock(&self.surface, icx, icy, 13.5, fg_c);
                    }
                    PowerChoice::Sleep => {
                        let _ = draw_vec_moon(&self.surface, icx, icy, 13.0, fg_c);
                    }
                    PowerChoice::Hibernate => {
                        let _ = draw_vec_moon(&self.surface, icx - 1.2, icy + 0.5, 12.0, fg_c);
                        if let Ok(sb) = self.surface.get_or_create_brush(fg_c) {
                            let sx = icx + 4.8;
                            let sy = icy - 4.2;
                            ctx.DrawLine(
                                D2D_POINT_2F { x: sx - 2.0, y: sy },
                                D2D_POINT_2F { x: sx + 2.0, y: sy },
                                &sb,
                                1.3,
                                Some(self.surface.round_stroke_style()),
                            );
                            ctx.DrawLine(
                                D2D_POINT_2F { x: sx, y: sy - 2.0 },
                                D2D_POINT_2F { x: sx, y: sy + 2.0 },
                                &sb,
                                1.3,
                                Some(self.surface.round_stroke_style()),
                            );
                        }
                    }
                    PowerChoice::SignOut => {
                        let _ = draw_vec_sign_out(&self.surface, icx, icy, 13.0, fg_c);
                    }
                    PowerChoice::Restart => {
                        let _ = draw_vec_restart_arrow(&self.surface, icx, icy, 13.0, fg_c);
                    }
                    PowerChoice::ShutDown => {
                        let _ = draw_vec_power(&self.surface, icx, icy, 13.5, fg_c);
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
                            top: r.bottom - 29.0,
                            right: r.right - 4.0,
                            bottom: r.bottom - 10.0,
                        },
                        &lb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                // Symmetrically inset 4 DIP concentric white countdown progress bar (`left/right 12 DIP, bottom 6 DIP`)
                if let Some((ai, armed_at)) = self.armed {
                    if ai == idx {
                        let rem = (1.0 - armed_at.elapsed().as_secs_f32() / 4.0).clamp(0.0, 1.0);
                        let bar_left = r.left + 12.0;
                        let bar_right = (r.right - 12.0).max(bar_left + 1.0);
                        let bar_bot = r.bottom - 6.0;
                        let bar_top = bar_bot - 4.0;
                        if let Ok(trk_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.25 * a,
                        }) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: bar_left,
                                        top: bar_top,
                                        right: bar_right,
                                        bottom: bar_bot,
                                    },
                                    radiusX: 2.0,
                                    radiusY: 2.0,
                                },
                                &trk_b,
                            );
                        }
                        let bar_w = (bar_right - bar_left) * rem;
                        if bar_w > 0.5 {
                            if let Ok(pb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 0.95 * a,
                            }) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: D2D_RECT_F {
                                            left: bar_left,
                                            top: bar_top,
                                            right: bar_left + bar_w,
                                            bottom: bar_bot,
                                        },
                                        radiusX: 2.0,
                                        radiusY: 2.0,
                                    },
                                    &pb,
                                );
                            }
                        }
                    }
                }
            }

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
    if glass_gfx::is_user_input(msg)
        && POWER_ST.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
    match msg {
        windows::Win32::UI::WindowsAndMessaging::WM_MOUSEACTIVATE
            if glass_gfx::is_quiet_popup(hwnd) =>
        {
            LRESULT(windows::Win32::UI::WindowsAndMessaging::MA_NOACTIVATE as isize)
        }
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            POWER_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "power_menu") {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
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
                        let glint = st.surface.move_pointer(Some((x, y)));
                        if next != st.hovered {
                            st.hovered = next;
                            st.kb_idx = None;
                            st.mark_animating();
                        } else if glint {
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
                        let glint = st.surface.move_pointer(None);
                        if st.hovered.is_some() || st.pressed.is_some() || glint {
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
                            let rad_px = (st.shell_radius_dip() * new_dpi / 96.0).round();
                            if let Some(ref mut cb) = st.comp_blur {
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND::default(),
                                    r.left,
                                    r.top,
                                    w_px,
                                    h_px,
                                    SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                                cb.set_dark(st.tokens.dark);
                                cb.update_pill(
                                    0.0,
                                    0.0,
                                    w_px.max(1) as f32,
                                    h_px.max(1) as f32,
                                    rad_px,
                                );
                            } else if let Some(ref bd) = st.backdrop {
                                bd.sync_pair_rounded(
                                    hwnd,
                                    HWND_TOPMOST,
                                    r.left,
                                    r.top,
                                    w_px,
                                    h_px,
                                    rad_px as i32,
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
            let shift_held = glass_gfx::is_key_down(VK_SHIFT.0);
            POWER_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let n = st.items.len();
                        let rtl = st.lang.is_rtl();
                        if vk == VK_ESCAPE.0 {
                            match power_escape_action(st.armed.is_some()) {
                                PowerEscAction::CancelConfirm => {
                                    st.armed = None;
                                    st.render();
                                }
                                PowerEscAction::Close => st.request_close(),
                            }
                        } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                            if let Some(idx) = st.kb_idx.or(st.hovered) {
                                st.trigger_index(idx);
                            }
                        } else {
                            let next = next_power_focus_idx(st.kb_idx, n, vk, shift_held, rtl);
                            if next != st.kb_idx {
                                st.kb_idx = next;
                                st.mark_animating();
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
) -> bool {
    if POWER_OPEN.swap(true, Ordering::SeqCst) {
        return false;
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

    let chosen = unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return false;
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
            return false;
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
                // A button near the bottom edge keeps its menu above it.
                if ay > (work.top + work.bottom) / 2 {
                    PopupAlignY::AboveAnchor
                } else {
                    PopupAlignY::BelowAnchor
                },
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

        // Read while the window is still hidden: ink and glass follow what lies under it.
        let tokens = DesignTokens::sampled(theme, x_px, y_px, w_px, h_px);
        let want_blur = tokens.effects.blur_enabled && !tokens.effects.high_contrast;
        let comp_blur = if want_blur && os_backdrop_tier() == OsBackdropTier::Win11RoundedBlur {
            RoundedBlurBackdrop::new(hwnd, SurfaceRole::ModalSheet.blur_dip()).ok()
        } else {
            None
        };
        let backdrop = if comp_blur.is_none() {
            GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled)
        } else {
            None
        };
        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
            drop(comp_blur);
            if let Some(ref bd) = backdrop {
                bd.hide();
            }
            let _ = DestroyWindow(hwnd);
            return false;
        };

        let mut open_spring = Spring::new(0.0, glass_gfx::popover_spring(true));
        open_spring.set_target(1.0);
        let rad_px = (compute_power_menu_radii(tokens.radii.scale).0 * dpi / 96.0).round();
        let hover_anims = vec![0.0_f32; items.len()];

        let st = PowerMenuState {
            comp_blur,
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
            animating: true,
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
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(st_ref) = g.as_mut() {
                    if let Some(ref mut cb) = st_ref.comp_blur {
                        let _ = SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            x_px,
                            y_px,
                            w_px,
                            h_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        cb.set_dark(tokens.dark);
                        cb.update_pill(0.0, 0.0, w_px.max(1) as f32, h_px.max(1) as f32, rad_px);
                    } else if let Some(ref bd) = st_ref.backdrop {
                        bd.sync_pair_rounded(
                            hwnd,
                            HWND_TOPMOST,
                            x_px,
                            y_px,
                            w_px,
                            h_px,
                            rad_px as i32,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            true,
                        );
                    } else {
                        let _ = SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            x_px,
                            y_px,
                            w_px,
                            h_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                }
            }
        });
        let _quiet = glass_gfx::present_popup(hwnd);

        glass_gfx::run_modal_frame_loop(
            || {
                POWER_ST.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| (s.closed, s.animating)))
                        .unwrap_or((true, false))
                })
            },
            || {
                POWER_ST.with(|c| {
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

        let res = POWER_ST.with(|c| c.borrow_mut().take().and_then(|s| s.chosen));
        drop(_modal_guard);
        let _ = DestroyWindow(hwnd);
        glass_gfx::trim_gpu_memory();
        res
    };

    if let Some(action) = chosen {
        action.execute();
    }
    chosen.is_some()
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

    #[test]
    fn power_menu_shift_tab_cycles_backward_and_esc_cancels_confirm_first() {
        // Tab moves forward; Shift+Tab cycles backward and wraps from 0 -> count-1.
        assert_eq!(
            next_power_focus_idx(None, 6, VK_TAB.0, false, false),
            Some(0)
        );
        assert_eq!(
            next_power_focus_idx(Some(0), 6, VK_TAB.0, false, false),
            Some(1)
        );
        assert_eq!(
            next_power_focus_idx(None, 6, VK_TAB.0, true, false),
            Some(5)
        );
        assert_eq!(
            next_power_focus_idx(Some(0), 6, VK_TAB.0, true, false),
            Some(5)
        );
        assert_eq!(
            next_power_focus_idx(Some(3), 6, VK_TAB.0, true, false),
            Some(2)
        );
        // RTL still cycles Tab forward and Shift+Tab backward.
        assert_eq!(
            next_power_focus_idx(Some(2), 6, VK_TAB.0, true, true),
            Some(1)
        );
        assert_eq!(
            next_power_focus_idx(Some(0), 0, VK_TAB.0, true, false),
            None
        );

        // First Esc cancels inline Confirm?; second Esc closes the Power dialog.
        assert_eq!(power_escape_action(true), PowerEscAction::CancelConfirm);
        assert_eq!(power_escape_action(false), PowerEscAction::Close);
    }

    #[test]
    fn power_menu_radii_stay_concentric_across_corner_presets() {
        let (outer, pad, tile) = compute_power_menu_radii(1.0);
        assert!((outer - 24.0).abs() < 1e-4);
        assert!((pad - 12.0).abs() < 1e-4);
        assert!((tile - 12.0).abs() < 1e-4);

        for s in [0.4_f32, 0.7, 1.0, 1.25] {
            let (o, p, ti) = compute_power_menu_radii(s);
            assert!((p - 12.0).abs() < 1e-4);
            assert!(o >= ti && ti >= 4.0);
            assert!((ti - concentric_radius(o, p)).abs() < 1e-4);
        }
    }
}
