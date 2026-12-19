use crate::settings_modal::clean_size_short_name;
use glass_core::{
    Spring, ThemeConfig, UiLang, WidgetCapacityStatus, WidgetKind, WidgetSize, WidgetsConfig,
};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, contrasting_text_on, dpi_from_wm_dpichanged,
    draw_liquid_glass_card, draw_specular_rim, force_foreground_window, is_windows_11_or_newer,
    monitor_from_cursor, monitor_from_point, show_macos_confirm_dialog, ActiveModalGuard,
    ConfirmDialogIcon, ConfirmDialogOptions, DesignTokens, FontWeight, GfxSurface,
    GlassBackdropWindow, PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetWindowRect,
    LoadCursorW, PeekMessageW, PostQuitMessage, RegisterClassExW, SetCursor, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, WaitMessage, HMENU, HTCLIENT, HWND_TOPMOST,
    IDC_ARROW, IDC_SIZEALL, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_SHOW, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_SETCURSOR, WM_WINDOWPOSCHANGED,
    WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const GAL_W: f32 = 668.0;
const GAL_H: f32 = 556.0;
const SIDEBAR_W: f32 = 186.0;

#[derive(Debug, Clone, Default)]
pub struct WidgetGalleryOutcome {
    pub added: Vec<(WidgetKind, WidgetSize)>,
    pub updated_config: Option<WidgetsConfig>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GalHit {
    CloseBtn,
    Kind(usize),
    Size(usize),
    AddBtn,
    ToggleLock,
    ToggleHideFullscreen,
    ToggleSnapGrid,
    ToggleGridGuides,
    ClearAll,
    DoneBtn,
}

enum GalBackdrop {
    Win11(RoundedBlurBackdrop),
    Win10(GlassBackdropWindow),
    None,
}

struct GalleryState {
    hwnd: HWND,
    surface: GfxSurface,
    backdrop: GalBackdrop,
    tokens: DesignTokens,
    theme: ThemeConfig,
    confirm_destructive: bool,
    lang: UiLang,
    dpi: f32,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    work_w_dip: f32,
    work_h_dip: f32,
    cfg: WidgetsConfig,
    initial_cfg: WidgetsConfig,
    selected_kind: WidgetKind,
    selected_size: WidgetSize,
    added: Vec<(WidgetKind, WidgetSize)>,
    hovered: Option<GalHit>,
    pressed: Option<GalHit>,
    tracking_mouse: bool,
    dragging: bool,
    drag_start_cursor: POINT,
    drag_start_win: POINT,
    open_spring: Spring,
    press_spring: Spring,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    closed: bool,
    destroyed: bool,
}

thread_local! {
    static GAL_STATE: RefCell<Option<GalleryState>> = const { RefCell::new(None) };
    static GAL_REG: RefCell<bool> = const { RefCell::new(false) };
}
static GAL_OPEN: AtomicBool = AtomicBool::new(false);

pub fn widget_kind_label(kind: WidgetKind, lang: UiLang) -> &'static str {
    match kind {
        WidgetKind::Clock => lang.t("widgets.kind_clock"),
        WidgetKind::Calendar => lang.t("widgets.kind_calendar"),
        WidgetKind::Weather => lang.t("widgets.kind_weather"),
        WidgetKind::Battery => lang.t("widgets.kind_battery"),
        WidgetKind::Notes => lang.t("widgets.kind_notes"),
        WidgetKind::Photos => lang.t("widgets.kind_photos"),
        WidgetKind::Notifications => lang.t("widgets.kind_notifications"),
        WidgetKind::Media => lang.t("widgets.kind_media"),
        WidgetKind::Stack => lang.t("widgets.kind_stack"),
        WidgetKind::Calculator => lang.t("widgets.kind_calculator"),
        WidgetKind::PinnedWindow => lang.t("widgets.kind_pinned_window"),
    }
}

pub fn widget_size_label(size: WidgetSize, lang: UiLang) -> &'static str {
    match size {
        WidgetSize::Mini => lang.t("widgets.size_mini"),
        WidgetSize::Small => lang.t("widgets.size_small"),
        WidgetSize::MediumHorizontal => lang.t("widgets.size_horizontal"),
        WidgetSize::MediumVertical => lang.t("widgets.size_vertical"),
        WidgetSize::Large => lang.t("widgets.size_large"),
        WidgetSize::ExtraLarge => lang.t("widgets.size_xl"),
    }
}

fn kind_desc(kind: WidgetKind, lang: UiLang) -> &'static str {
    match kind {
        WidgetKind::Clock => lang.t("widgets.desc_clock"),
        WidgetKind::Calendar => lang.t("widgets.desc_calendar"),
        WidgetKind::Weather => lang.t("widgets.desc_weather"),
        WidgetKind::Battery => lang.t("widgets.desc_battery"),
        WidgetKind::Notes => lang.t("widgets.desc_notes"),
        WidgetKind::Photos => lang.t("widgets.desc_photos"),
        WidgetKind::Notifications => lang.t("widgets.desc_notifications"),
        WidgetKind::Media => lang.t("widgets.desc_media"),
        WidgetKind::Stack => lang.t("widgets.desc_stack"),
        WidgetKind::Calculator => lang.t("widgets.desc_calculator"),
        WidgetKind::PinnedWindow => lang.t("widgets.desc_pinned_window"),
    }
}

fn gallery_hit_rects() -> Vec<(GalHit, D2D_RECT_F)> {
    let mut out = Vec::new();
    // Circular close button in top-right header
    out.push((
        GalHit::CloseBtn,
        D2D_RECT_F {
            left: GAL_W - 42.0,
            top: 16.0,
            right: GAL_W - 16.0,
            bottom: 42.0,
        },
    ));

    // Left sidebar kind buttons (all 11 widget kinds)
    let mut y = 58.0;
    for (idx, _) in WidgetKind::ALL.iter().enumerate() {
        out.push((
            GalHit::Kind(idx),
            D2D_RECT_F {
                left: 16.0,
                top: y,
                right: SIDEBAR_W - 10.0,
                bottom: y + 32.0,
            },
        ));
        y += 36.0;
    }

    // Right 3x2 grid of all 6 size/orientation cards
    let gx = SIDEBAR_W + 16.0;
    let gy = 108.0;
    let gw = GAL_W - gx - 20.0;
    let gap = 10.0;
    let col_w = (gw - gap * 2.0) / 3.0;
    let card_h = 106.0;
    for (idx, _) in WidgetSize::ALL.iter().enumerate() {
        let r = idx / 3;
        let c = idx % 3;
        let x0 = gx + c as f32 * (col_w + gap);
        let y0 = gy + r as f32 * (card_h + gap);
        out.push((
            GalHit::Size(idx),
            D2D_RECT_F {
                left: x0,
                top: y0,
                right: x0 + col_w,
                bottom: y0 + card_h,
            },
        ));
    }

    // Primary "+ Add Widget" button
    out.push((
        GalHit::AddBtn,
        D2D_RECT_F {
            left: gx,
            top: gy + card_h * 2.0 + gap + 18.0,
            right: GAL_W - 20.0,
            bottom: gy + card_h * 2.0 + gap + 56.0,
        },
    ));

    // Grid snapping & alignment guide management pills above footer
    let gy_mgmt = GAL_H - 86.0;
    out.push((
        GalHit::ToggleSnapGrid,
        D2D_RECT_F {
            left: gx,
            top: gy_mgmt,
            right: gx + 172.0,
            bottom: gy_mgmt + 28.0,
        },
    ));
    out.push((
        GalHit::ToggleGridGuides,
        D2D_RECT_F {
            left: gx + 182.0,
            top: gy_mgmt,
            right: gx + 362.0,
            bottom: gy_mgmt + 28.0,
        },
    ));

    // Bottom footer controls
    let fy = GAL_H - 48.0;
    out.push((
        GalHit::ToggleLock,
        D2D_RECT_F {
            left: 16.0,
            top: fy,
            right: 176.0,
            bottom: fy + 30.0,
        },
    ));
    out.push((
        GalHit::ToggleHideFullscreen,
        D2D_RECT_F {
            left: 186.0,
            top: fy,
            right: 354.0,
            bottom: fy + 30.0,
        },
    ));
    out.push((
        GalHit::ClearAll,
        D2D_RECT_F {
            left: 366.0,
            top: fy,
            right: 492.0,
            bottom: fy + 30.0,
        },
    ));
    out.push((
        GalHit::DoneBtn,
        D2D_RECT_F {
            left: GAL_W - 116.0,
            top: fy,
            right: GAL_W - 20.0,
            bottom: fy + 30.0,
        },
    ));
    out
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

impl GalleryState {
    fn hit_test(&self, x: f32, y: f32) -> Option<GalHit> {
        for (h, r) in gallery_hit_rects() {
            if contains(r, x, y) {
                return Some(h);
            }
        }
        None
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
        if !self.tokens.motion.enabled {
            self.closed = true;
            self.animating = false;
            return;
        }
        self.open_spring.config = self.tokens.motion.close_spring;
        self.open_spring.set_target(0.0);
        self.kick_anim();
    }

    fn sync_backdrop(&mut self, show: bool) {
        let rad_px = (self.tokens.radius_window * self.dpi / 96.0).round();
        match &mut self.backdrop {
            GalBackdrop::Win11(bd) => {
                if show && self.tokens.effects.blur_enabled {
                    bd.update_pill(0.0, 0.0, self.w_px as f32, self.h_px as f32, rad_px);
                } else {
                    bd.set_visible(false);
                }
            }
            GalBackdrop::Win10(bd) => {
                if show && self.tokens.effects.blur_enabled {
                    bd.sync_pair_rounded(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.x_px,
                        self.y_px,
                        self.w_px,
                        self.h_px,
                        rad_px as i32,
                        SWP_NOACTIVATE,
                        true,
                    );
                } else {
                    bd.hide();
                }
            }
            GalBackdrop::None => {}
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.05);
        self.last_frame = now;
        let m = self.tokens.motion;
        let a1 = m.step_spring(&mut self.open_spring, dt);
        let a2 = m.step_spring(&mut self.press_spring, dt);
        if self.closing && self.open_spring.value <= 0.04 {
            self.closed = true;
            self.animating = false;
            self.sync_backdrop(false);
            return;
        }
        self.animating = a1 || a2 || self.closing;
        self.render();
    }

    fn render(&mut self) {
        let t = &self.tokens;
        let rtl = self.lang.is_rtl();
        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        let press_scale = self.press_spring.value.clamp(0.94, 1.0);

        let frame = self.surface.begin_frame_guard();
        let draw_res = (|| -> Option<()> {
            unsafe {
                let ctx = &self.surface.d2d_ctx;
                let scale = 0.95 + 0.05 * open_t;
                let lift_y = (1.0 - open_t) * 10.0;
                let cx = GAL_W * 0.5;
                let cy = GAL_H * 0.5;
                let root_mat = Matrix3x2 {
                    M11: scale,
                    M12: 0.0,
                    M21: 0.0,
                    M22: scale,
                    M31: cx * (1.0 - scale),
                    M32: cy * (1.0 - scale) + lift_y,
                };
                ctx.SetTransform(&root_mat);

                let full = D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: GAL_W - 0.5,
                    bottom: GAL_H - 0.5,
                };
                draw_liquid_glass_card(
                    &self.surface,
                    full,
                    t.radius_window,
                    t,
                    self.dragging,
                    false,
                    open_t,
                );

                // Adaptive frost scrim for crisp readability over vivid wallpapers
                let scrim_col = if t.dark {
                    D2D1_COLOR_F {
                        r: 0.07,
                        g: 0.08,
                        b: 0.12,
                        a: 0.46 * open_t,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 0.97,
                        g: 0.98,
                        b: 1.0,
                        a: 0.52 * open_t,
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
                draw_specular_rim(&self.surface, full, t.radius_window, t, 0.85 * open_t);

                // Top-center macOS drag grabber pill
                let pill_r = D2D_RECT_F {
                    left: GAL_W * 0.5 - 20.0,
                    top: 6.0,
                    right: GAL_W * 0.5 + 20.0,
                    bottom: 9.5,
                };
                if let Ok(gb) = self.surface.get_or_create_brush(color_with_alpha(
                    t.text_secondary,
                    if self.dragging { 0.72 } else { 0.38 } * open_t,
                )) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: pill_r,
                            radiusX: 1.75,
                            radiusY: 1.75,
                        },
                        &gb,
                    );
                }

                let f_h1 = self
                    .surface
                    .create_font_ex(17.5, FontWeight::Bold, TextAlign::Leading, rtl)
                    .ok()?;
                let f_title = self
                    .surface
                    .create_font_ex(13.5, FontWeight::SemiBold, TextAlign::Leading, rtl)
                    .ok()?;
                let f_body = self
                    .surface
                    .create_font_ex(11.8, FontWeight::Regular, TextAlign::Leading, rtl)
                    .ok()?;
                let f_center = self
                    .surface
                    .create_font_ex(12.2, FontWeight::SemiBold, TextAlign::Center, rtl)
                    .ok()?;
                let f_micro = self
                    .surface
                    .create_font_ex(10.5, FontWeight::Medium, TextAlign::Center, rtl)
                    .ok()?;

                let tb = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.text, open_t))
                    .ok()?;
                let sb = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.text_secondary, open_t))
                    .ok()?;
                let ab = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.accent, open_t))
                    .ok()?;
                let on_acc = self
                    .surface
                    .get_or_create_brush(color_with_alpha(contrasting_text_on(t.accent), open_t))
                    .ok()?;

                // Header
                let hdr_w: Vec<u16> = self
                    .lang
                    .t("widgets.gallery_title")
                    .encode_utf16()
                    .collect();
                ctx.DrawText(
                    &hdr_w,
                    &f_h1,
                    &D2D_RECT_F {
                        left: 20.0,
                        top: 18.0,
                        right: GAL_W - 220.0,
                        bottom: 46.0,
                    },
                    &tb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                let active_count = self.cfg.items.len() + self.added.len();
                let used_pct = self
                    .cfg
                    .desktop_usage_percent(self.work_w_dip, self.work_h_dip);
                let count_txt = format!(
                    "{} {active_count} · {used_pct}%/{}%",
                    self.lang.t("widgets.active_count"),
                    WidgetsConfig::MAX_DESKTOP_COVERAGE_PCT
                );
                let cw: Vec<u16> = count_txt.encode_utf16().collect();
                ctx.DrawText(
                    &cw,
                    &f_micro,
                    &D2D_RECT_F {
                        left: GAL_W - 224.0,
                        top: 20.0,
                        right: GAL_W - 50.0,
                        bottom: 40.0,
                    },
                    &sb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                // Right stage title + description
                let stage_l = SIDEBAR_W + 16.0;
                let k_lbl = widget_kind_label(self.selected_kind, self.lang);
                let kw: Vec<u16> = k_lbl.encode_utf16().collect();
                ctx.DrawText(
                    &kw,
                    &f_title,
                    &D2D_RECT_F {
                        left: stage_l,
                        top: 60.0,
                        right: GAL_W - 20.0,
                        bottom: 80.0,
                    },
                    &tb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                let desc_w: Vec<u16> = kind_desc(self.selected_kind, self.lang)
                    .encode_utf16()
                    .collect();
                ctx.DrawText(
                    &desc_w,
                    &f_body,
                    &D2D_RECT_F {
                        left: stage_l,
                        top: 80.0,
                        right: GAL_W - 20.0,
                        bottom: 102.0,
                    },
                    &sb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                // Render all controls
                for (hit, raw_r) in gallery_hit_rects() {
                    let hov = self.hovered == Some(hit);
                    let pr = self.pressed == Some(hit);
                    let r = if pr {
                        scale_rect(raw_r, press_scale)
                    } else {
                        raw_r
                    };
                    match hit {
                        GalHit::CloseBtn => {
                            let bg = if hov {
                                color_with_alpha(t.surface_hover, 0.96 * open_t)
                            } else {
                                color_with_alpha(t.pill_glass_bg, 0.72 * open_t)
                            };
                            if let Ok(cb) = self.surface.get_or_create_brush(bg) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: r,
                                        radiusX: 13.0,
                                        radiusY: 13.0,
                                    },
                                    &cb,
                                );
                            }
                            let xw: Vec<u16> = "×".encode_utf16().collect();
                            ctx.DrawText(
                                &xw,
                                &f_center,
                                &r,
                                if hov { &tb } else { &sb },
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        GalHit::Kind(idx) => {
                            let kind = WidgetKind::ALL[idx];
                            let sel = kind == self.selected_kind;
                            let bg = if sel {
                                color_with_alpha(t.accent, 0.92 * open_t)
                            } else if hov {
                                color_with_alpha(t.surface_hover, open_t)
                            } else {
                                color_with_alpha(t.pill_glass_bg, open_t)
                            };
                            if let Ok(bb) = self.surface.get_or_create_brush(bg) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: r,
                                        radiusX: t.radii.control,
                                        radiusY: t.radii.control,
                                    },
                                    &bb,
                                );
                            }
                            if sel || hov {
                                draw_specular_rim(
                                    &self.surface,
                                    r,
                                    t.radii.control,
                                    t,
                                    0.75 * open_t,
                                );
                            }
                            let lw: Vec<u16> =
                                widget_kind_label(kind, self.lang).encode_utf16().collect();
                            ctx.DrawText(
                                &lw,
                                &f_title,
                                &D2D_RECT_F {
                                    left: r.left + 12.0,
                                    top: r.top + 8.0,
                                    right: r.right - 8.0,
                                    bottom: r.bottom - 6.0,
                                },
                                if sel { &on_acc } else { &tb },
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        GalHit::Size(idx) => {
                            let sz = WidgetSize::ALL[idx];
                            let sel = sz == self.selected_size;
                            draw_liquid_glass_card(
                                &self.surface,
                                r,
                                t.radii.card,
                                t,
                                hov,
                                false,
                                open_t,
                            );
                            if sel {
                                ctx.DrawRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: r,
                                        radiusX: t.radii.card,
                                        radiusY: t.radii.card,
                                    },
                                    &ab,
                                    2.0,
                                    None,
                                );
                            }
                            // Proportional mini glass shape preview inside the card
                            let (dw, dh) = sz.dimensions_dip();
                            let sc = (74.0 / dw).min(48.0 / dh);
                            let pw = dw * sc;
                            let ph = dh * sc;
                            let pcx = (r.left + r.right) * 0.5;
                            let pcy = r.top + 38.0;
                            let prev_r = D2D_RECT_F {
                                left: pcx - pw * 0.5,
                                top: pcy - ph * 0.5,
                                right: pcx + pw * 0.5,
                                bottom: pcy + ph * 0.5,
                            };
                            let preview_col = if sel {
                                color_with_alpha(t.accent, 0.42 * open_t)
                            } else {
                                color_with_alpha(t.surface_hover, 0.92 * open_t)
                            };
                            if let Ok(pb) = self.surface.get_or_create_brush(preview_col) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: prev_r,
                                        radiusX: 6.0,
                                        radiusY: 6.0,
                                    },
                                    &pb,
                                );
                            }
                            draw_specular_rim(&self.surface, prev_r, 6.0, t, 0.85 * open_t);
                            let grid_w: Vec<u16> = sz.short_grid_label().encode_utf16().collect();
                            ctx.DrawText(
                                &grid_w,
                                &f_micro,
                                &prev_r,
                                &tb,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );

                            let short_name = clean_size_short_name(sz, self.lang);
                            let sl_w: Vec<u16> = short_name.encode_utf16().collect();
                            ctx.DrawText(
                                &sl_w,
                                &f_center,
                                &D2D_RECT_F {
                                    left: r.left + 6.0,
                                    top: r.bottom - 28.0,
                                    right: r.right - 6.0,
                                    bottom: r.bottom - 6.0,
                                },
                                if sel { &tb } else { &sb },
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        GalHit::AddBtn => {
                            let cap = self.cfg.check_can_add(
                                self.selected_kind,
                                self.selected_size,
                                self.work_w_dip,
                                self.work_h_dip,
                            );
                            let allowed = cap.is_allowed();
                            let bg = if !allowed {
                                color_with_alpha(t.surface_idle, open_t)
                            } else if hov {
                                color_with_alpha(t.accent, open_t)
                            } else {
                                color_with_alpha(t.accent, 0.90 * open_t)
                            };
                            if let Ok(bb) = self.surface.get_or_create_brush(bg) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: r,
                                        radiusX: t.radii.card,
                                        radiusY: t.radii.card,
                                    },
                                    &bb,
                                );
                            }
                            let txt = match cap {
                                WidgetCapacityStatus::Allowed => format!(
                                    "+  {} ({} · {})",
                                    self.lang.t("widgets.add_to_desktop"),
                                    widget_kind_label(self.selected_kind, self.lang),
                                    self.selected_size.short_grid_label()
                                ),
                                WidgetCapacityStatus::KindLimitReached { current, max } => format!(
                                    "{} ({current}/{max})",
                                    self.lang.t("widgets.limit_kind_reached")
                                ),
                                WidgetCapacityStatus::DesktopSpaceFull {
                                    used_percent,
                                    max_percent,
                                } => format!(
                                    "{} ({used_percent}%/{max_percent}%)",
                                    self.lang.t("widgets.limit_space_full")
                                ),
                            };
                            let tw: Vec<u16> = txt.encode_utf16().collect();
                            ctx.DrawText(
                                &tw,
                                &f_center,
                                &r,
                                if allowed { &on_acc } else { &sb },
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        GalHit::ToggleLock
                        | GalHit::ToggleHideFullscreen
                        | GalHit::ToggleSnapGrid
                        | GalHit::ToggleGridGuides
                        | GalHit::ClearAll
                        | GalHit::DoneBtn => {
                            let active = match hit {
                                GalHit::ToggleLock => self.cfg.locked,
                                GalHit::ToggleHideFullscreen => self.cfg.hide_in_fullscreen,
                                GalHit::ToggleSnapGrid => self.cfg.snap_to_grid,
                                GalHit::ToggleGridGuides => self.cfg.show_grid_overlay,
                                _ => false,
                            };
                            let danger = hit == GalHit::ClearAll;
                            let bg = if active {
                                color_with_alpha(t.accent, 0.28 * open_t)
                            } else if danger && hov {
                                color_with_alpha(t.danger_glass_hover, open_t)
                            } else if hov {
                                color_with_alpha(t.surface_hover, open_t)
                            } else {
                                color_with_alpha(t.pill_glass_bg, open_t)
                            };
                            if let Ok(bb) = self.surface.get_or_create_brush(bg) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: r,
                                        radiusX: t.radii.control,
                                        radiusY: t.radii.control,
                                    },
                                    &bb,
                                );
                            }
                            draw_specular_rim(&self.surface, r, t.radii.control, t, 0.75 * open_t);
                            let lbl = match hit {
                                GalHit::ToggleLock => {
                                    if self.cfg.locked {
                                        format!("✓ {}", self.lang.t("widgets.lock_positions"))
                                    } else {
                                        self.lang.t("widgets.lock_positions").to_string()
                                    }
                                }
                                GalHit::ToggleHideFullscreen => {
                                    if self.cfg.hide_in_fullscreen {
                                        format!("✓ {}", self.lang.t("widgets.hide_fullscreen"))
                                    } else {
                                        self.lang.t("widgets.hide_fullscreen").to_string()
                                    }
                                }
                                GalHit::ToggleSnapGrid => {
                                    if self.cfg.snap_to_grid {
                                        format!("✓ {}", self.lang.t("widgets.snap_grid"))
                                    } else {
                                        self.lang.t("widgets.snap_grid").to_string()
                                    }
                                }
                                GalHit::ToggleGridGuides => {
                                    if self.cfg.show_grid_overlay {
                                        format!("✓ {}", self.lang.t("widgets.grid_guides"))
                                    } else {
                                        self.lang.t("widgets.grid_guides").to_string()
                                    }
                                }
                                GalHit::ClearAll => self.lang.t("widgets.clear_all").to_string(),
                                _ => self.lang.t("common.done").to_string(),
                            };
                            let lw: Vec<u16> = lbl.encode_utf16().collect();
                            let col = if danger {
                                color_with_alpha(t.danger_text, open_t)
                            } else if active || hov || hit == GalHit::DoneBtn {
                                color_with_alpha(t.text, open_t)
                            } else {
                                color_with_alpha(t.text_secondary, open_t)
                            };
                            if let Ok(cb) = self.surface.get_or_create_brush(col) {
                                ctx.DrawText(
                                    &lw,
                                    &f_micro,
                                    &r,
                                    &cb,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                    DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                        }
                    }
                }

                ctx.SetTransform(&Matrix3x2::identity());
            }
            Some(())
        })();
        let _ = draw_res;
        if let Err(e) = frame.finish_immediate(&self.surface) {
            let _ = self.surface.recover_after_error(self.hwnd, e.code().0);
        }
    }
}

unsafe extern "system" fn gal_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        gal_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn gal_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let dragging = GAL_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| s.dragging))
                        .unwrap_or(false)
                });
                let cursor_id = if dragging { IDC_SIZEALL } else { IDC_ARROW };
                let _ = SetCursor(LoadCursorW(None, cursor_id).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                GAL_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.dpi = new_dpi;
                            st.x_px = r.left;
                            st.y_px = r.top;
                            st.w_px = (GAL_W * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (GAL_H * new_dpi / 96.0).round().max(1.0) as i32;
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
            GAL_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let mut rc = RECT::default();
                        if GetWindowRect(hwnd, &mut rc).is_ok() {
                            st.x_px = rc.left;
                            st.y_px = rc.top;
                            if let GalBackdrop::Win10(ref bd) = st.backdrop {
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
        WM_CAPTURECHANGED => {
            GAL_STATE.with(|c| {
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
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut move_pos: Option<(i32, i32)> = None;
            GAL_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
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
            GAL_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.tracking_mouse = false;
                        if st.hovered.is_some() || st.pressed.is_some() {
                            st.hovered = None;
                            st.pressed = None;
                            st.press_spring.set_target(1.0);
                            st.kick_anim();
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
            let mut start_drag = false;
            GAL_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        if let Some(hit) = st.hit_test(x, y) {
                            st.pressed = Some(hit);
                            if st.tokens.motion.enabled {
                                st.press_spring.set_target(0.96);
                                st.kick_anim();
                            }
                            st.render();
                        } else {
                            let mut cur = POINT::default();
                            let _ = GetCursorPos(&mut cur);
                            st.dragging = true;
                            st.drag_start_cursor = cur;
                            st.drag_start_win = POINT {
                                x: st.x_px,
                                y: st.y_px,
                            };
                            start_drag = true;
                            st.render();
                        }
                    }
                }
            });
            if start_drag {
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut was_dragging = false;
            let mut pending_confirm_clear: Option<(UiLang, ThemeConfig)> = None;
            GAL_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.dragging {
                            st.dragging = false;
                            was_dragging = true;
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
                        if let Some(hit) = st.hit_test(x, y).filter(|&h| pressed == Some(h)) {
                            match hit {
                                GalHit::CloseBtn | GalHit::DoneBtn => {
                                    st.request_close();
                                }
                                GalHit::Kind(idx) => {
                                    st.selected_kind = WidgetKind::ALL[idx];
                                    st.selected_size = st.selected_kind.default_size();
                                    st.render();
                                }
                                GalHit::Size(idx) => {
                                    st.selected_size = WidgetSize::ALL[idx];
                                    st.render();
                                }
                                GalHit::AddBtn => {
                                    if st
                                        .cfg
                                        .check_can_add(
                                            st.selected_kind,
                                            st.selected_size,
                                            st.work_w_dip,
                                            st.work_h_dip,
                                        )
                                        .is_allowed()
                                    {
                                        st.cfg.enabled = true;
                                        st.added.push((st.selected_kind, st.selected_size));
                                        st.request_close();
                                    }
                                }
                                GalHit::ToggleLock => {
                                    st.cfg.locked = !st.cfg.locked;
                                    st.render();
                                }
                                GalHit::ToggleHideFullscreen => {
                                    st.cfg.hide_in_fullscreen = !st.cfg.hide_in_fullscreen;
                                    st.render();
                                }
                                GalHit::ToggleSnapGrid => {
                                    st.cfg.snap_to_grid = !st.cfg.snap_to_grid;
                                    st.render();
                                }
                                GalHit::ToggleGridGuides => {
                                    st.cfg.show_grid_overlay = !st.cfg.show_grid_overlay;
                                    st.render();
                                }
                                GalHit::ClearAll => {
                                    if st.cfg.items.is_empty() && st.added.is_empty() {
                                        st.render();
                                    } else if st.confirm_destructive {
                                        pending_confirm_clear = Some((st.lang, st.theme.clone()));
                                    } else {
                                        st.cfg.items.clear();
                                        st.added.clear();
                                        st.render();
                                    }
                                }
                            }
                        } else {
                            st.render();
                        }
                    }
                }
            });
            if was_dragging {
                let _ = ReleaseCapture();
            }
            if let Some((lang, theme)) = pending_confirm_clear {
                let ok = show_macos_confirm_dialog(&ConfirmDialogOptions {
                    title: lang.t("widgets.clear_all"),
                    message: lang.t("widgets.clear_all_confirm"),
                    confirm_label: lang.t("widgets.clear_all"),
                    cancel_label: lang.t("common.cancel"),
                    danger: true,
                    icon: ConfirmDialogIcon::AppQuit,
                    theme: &theme,
                    rtl: lang.is_rtl(),
                });
                if ok {
                    GAL_STATE.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                st.cfg.items.clear();
                                st.added.clear();
                                st.render();
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            GAL_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            st.request_close();
                        } else if vk == VK_RETURN.0
                            && st
                                .cfg
                                .check_can_add(
                                    st.selected_kind,
                                    st.selected_size,
                                    st.work_w_dip,
                                    st.work_h_dip,
                                )
                                .is_allowed()
                        {
                            st.cfg.enabled = true;
                            st.added.push((st.selected_kind, st.selected_size));
                            st.request_close();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            GAL_STATE.with(|c| {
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

/// Opens the native macOS Liquid Glass Widget Gallery modal (draggable, spring-animated).
pub fn show_widget_gallery(
    current: &WidgetsConfig,
    lang: UiLang,
    theme: &ThemeConfig,
) -> WidgetGalleryOutcome {
    show_widget_gallery_ex(current, lang, theme, true)
}

/// Opens the Widget Gallery modal with explicit `confirm_destructive` control for Clear All.
pub fn show_widget_gallery_ex(
    current: &WidgetsConfig,
    lang: UiLang,
    theme: &ThemeConfig,
    confirm_destructive: bool,
) -> WidgetGalleryOutcome {
    if GAL_OPEN.swap(true, Ordering::SeqCst) {
        return WidgetGalleryOutcome::default();
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            let taken = GAL_STATE.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()));
            if let Some(st) = taken {
                let hwnd = st.hwnd;
                drop(st);
                unsafe {
                    if windows::Win32::UI::WindowsAndMessaging::IsWindow(hwnd).as_bool() {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
            GAL_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return WidgetGalleryOutcome::default();
        };
        GAL_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(gal_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellWidgetGallery"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let w_px = (GAL_W * dpi / 96.0).round() as i32;
        let h_px = (GAL_H * dpi / 96.0).round() as i32;
        let cx = (mon.work_rect.left + mon.work_rect.right) / 2;
        let cy = (mon.work_rect.top + mon.work_rect.bottom) / 2;
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            cx,
            cy,
            w_px,
            h_px,
            mon.work_rect,
            16,
            PopupAlignX::CenterInWorkArea,
            PopupAlignY::CenterInWorkArea,
        );

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellWidgetGallery"),
            w!("Widget Gallery"),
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
            return WidgetGalleryOutcome::default();
        };

        let tokens = DesignTokens::from_theme(theme);
        let backdrop = if tokens.effects.blur_enabled {
            if is_windows_11_or_newer() {
                match RoundedBlurBackdrop::new(hwnd, tokens.effects.blur_sigma) {
                    Ok(bd) => GalBackdrop::Win11(bd),
                    Err(_) => GlassBackdropWindow::new_with_blur(tokens.dark, true)
                        .map(GalBackdrop::Win10)
                        .unwrap_or(GalBackdrop::None),
                }
            } else {
                GlassBackdropWindow::new_with_blur(tokens.dark, true)
                    .map(GalBackdrop::Win10)
                    .unwrap_or(GalBackdrop::None)
            }
        } else {
            GalBackdrop::None
        };
        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
            drop(backdrop);
            let _ = DestroyWindow(hwnd);
            return WidgetGalleryOutcome::default();
        };

        let motion_on = tokens.motion.enabled;
        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if motion_on {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let press_spring = Spring::new(1.0, tokens.motion.snappy_spring);

        let work_w_dip =
            ((mon.work_rect.right - mon.work_rect.left) as f32 * 96.0 / dpi).max(640.0);
        let work_h_dip =
            ((mon.work_rect.bottom - mon.work_rect.top) as f32 * 96.0 / dpi).max(400.0);
        let mut st = GalleryState {
            hwnd,
            surface,
            backdrop,
            tokens,
            theme: theme.clone(),
            confirm_destructive,
            lang,
            dpi,
            x_px,
            y_px,
            w_px,
            h_px,
            work_w_dip,
            work_h_dip,
            cfg: current.clone(),
            initial_cfg: current.clone(),
            selected_kind: WidgetKind::Clock,
            selected_size: WidgetKind::Clock.default_size(),
            added: Vec::new(),
            hovered: None,
            pressed: None,
            tracking_mouse: false,
            dragging: false,
            drag_start_cursor: POINT::default(),
            drag_start_win: POINT::default(),
            open_spring,
            press_spring,
            closing: false,
            animating: motion_on,
            last_frame: Instant::now(),
            closed: false,
            destroyed: false,
        };
        st.sync_backdrop(true);
        st.render();
        GAL_STATE.with(|c| *c.borrow_mut() = Some(st));
        let _modal = ActiveModalGuard::register_transient(hwnd);
        let _ = SetWindowTextW(hwnd, w!("GlassShell Widget Gallery"));
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

        let mut msg = MSG::default();
        let mut quit_received = false;
        loop {
            let (closed, animating) = GAL_STATE.with(|c| {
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
                let still = GAL_STATE.with(|c| {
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
                }
                if quit_received {
                    break;
                }
            }
        }

        let (outcome, already_destroyed) = GAL_STATE.with(|c| {
            if let Some(s) = c.borrow_mut().take() {
                let updated_config = (s.cfg != s.initial_cfg).then_some(s.cfg);
                (
                    WidgetGalleryOutcome {
                        added: s.added,
                        updated_config,
                    },
                    s.destroyed,
                )
            } else {
                (WidgetGalleryOutcome::default(), false)
            }
        });
        drop(_modal);
        if !already_destroyed {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_covers_all_9_kinds_and_all_6_sizes() {
        let rects = gallery_hit_rects();
        let kind_count = rects
            .iter()
            .filter(|(h, _)| matches!(h, GalHit::Kind(_)))
            .count();
        let size_count = rects
            .iter()
            .filter(|(h, _)| matches!(h, GalHit::Size(_)))
            .count();
        assert_eq!(kind_count, WidgetKind::ALL.len());
        assert_eq!(size_count, WidgetSize::ALL.len());
        assert!(rects.iter().any(|(h, _)| *h == GalHit::ToggleSnapGrid));
        assert!(rects.iter().any(|(h, _)| *h == GalHit::ToggleGridGuides));
    }
}
