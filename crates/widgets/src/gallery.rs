use crate::preview::draw_widget_preview;
use glass_core::{
    Spring, ThemeConfig, UiLang, WidgetCapacityStatus, WidgetInstance, WidgetKind, WidgetSize,
    WidgetsConfig,
};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, contrasting_text_on, dpi_from_wm_dpichanged,
    draw_liquid_glass_card, draw_traffic_lights, draw_vec_search, force_foreground_window,
    is_windows_11_or_newer, monitor_from_cursor, monitor_from_point, ActiveModalGuard,
    DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, PopupAlignX, PopupAlignY,
    RoundedBlurBackdrop, TextAlign, TrafficLightKind,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_ESCAPE,
    VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowRect, LoadCursorW,
    RegisterClassExW, SetCursor, SetWindowPos, SetWindowTextW, ShowWindow, HMENU, HTCLIENT,
    HWND_TOPMOST, IDC_ARROW, IDC_SIZEALL, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_SHOW, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_SETCURSOR, WM_WINDOWPOSCHANGED, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const GAL_W: f32 = 640.0;
const GAL_H: f32 = 500.0;
const SIDEBAR_W: f32 = 186.0;

#[derive(Debug, Clone, Default)]
pub struct WidgetGalleryOutcome {
    pub added: Vec<(WidgetKind, WidgetSize)>,
    pub updated_config: Option<WidgetsConfig>,
    pub enter_edit_mode: bool,
    pub drop_pos_px: Option<(i32, i32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GalHit {
    CloseBtn,
    SearchBox,
    EditDesktop,
    Kind(usize),
    PreviewCard,
    Size(usize),
    AddBtn,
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
    lang: UiLang,
    dpi: f32,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    work_w_dip: f32,
    work_h_dip: f32,
    monitor_index: usize,
    cfg: WidgetsConfig,
    initial_cfg: WidgetsConfig,
    selected_kind: WidgetKind,
    selected_size: WidgetSize,
    search_query: String,
    search_focused: bool,
    enter_edit_mode: bool,
    drop_pos_px: Option<(i32, i32)>,
    dragging_preview: bool,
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

fn gallery_filtered_kinds(query: &str, lang: UiLang) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..WidgetKind::ALL.len()).collect();
    }
    WidgetKind::ALL
        .iter()
        .enumerate()
        .filter(|(_, &k)| {
            widget_kind_label(k, lang).to_lowercase().contains(&q) || k.id().contains(&q)
        })
        .map(|(i, _)| i)
        .collect()
}

fn gallery_hit_rects_for(kind: WidgetKind, query: &str, lang: UiLang) -> Vec<(GalHit, D2D_RECT_F)> {
    let mut out = Vec::new();
    // FixedUtility red macOS traffic-light dot top-left inside sidebar (Card 7A)
    out.push((
        GalHit::CloseBtn,
        D2D_RECT_F {
            left: 14.0,
            top: 12.0,
            right: 36.0,
            bottom: 34.0,
        },
    ));
    // Sidebar search pill
    out.push((
        GalHit::SearchBox,
        D2D_RECT_F {
            left: 14.0,
            top: 44.0,
            right: SIDEBAR_W - 14.0,
            bottom: 72.0,
        },
    ));
    // Left sidebar category list (all 11 or filtered by search)
    let mut y = 84.0;
    for idx in gallery_filtered_kinds(query, lang) {
        out.push((
            GalHit::Kind(idx),
            D2D_RECT_F {
                left: 14.0,
                top: y,
                right: SIDEBAR_W - 14.0,
                bottom: y + 29.0,
            },
        ));
        y += 32.0;
    }

    // Right pane top-right circular frosted `✎` button (Enter Desktop Edit Mode)
    out.push((
        GalHit::EditDesktop,
        D2D_RECT_F {
            left: GAL_W - 48.0,
            top: 20.0,
            right: GAL_W - 18.0,
            bottom: 50.0,
        },
    ));

    // Live mini-preview card stage (draggable onto desktop!)
    let gx = SIDEBAR_W + 20.0;
    let gw = GAL_W - gx - 20.0;
    out.push((
        GalHit::PreviewCard,
        D2D_RECT_F {
            left: gx,
            top: 72.0,
            right: gx + gw,
            bottom: 312.0,
        },
    ));

    // Supported-sizes-only calm segmented pill (no useless 6×4 where unsupported!)
    let supported = kind.supported_sizes();
    let count = supported.len().max(1);
    let seg_top = 336.0;
    let seg_h = 34.0;
    let slot_w = gw / count as f32;
    for i in 0..count {
        out.push((
            GalHit::Size(i),
            D2D_RECT_F {
                left: gx + i as f32 * slot_w,
                top: seg_top,
                right: gx + (i + 1) as f32 * slot_w,
                bottom: seg_top + seg_h,
            },
        ));
    }

    // ONE solid Primary CTA button (`+ Add to Desktop`)
    out.push((
        GalHit::AddBtn,
        D2D_RECT_F {
            left: gx,
            top: 398.0,
            right: gx + gw,
            bottom: 438.0,
        },
    ));
    out
}

#[cfg(test)]
fn gallery_hit_rects() -> Vec<(GalHit, D2D_RECT_F)> {
    gallery_hit_rects_for(WidgetKind::Weather, "", UiLang::En)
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
        for (h, r) in gallery_hit_rects_for(self.selected_kind, &self.search_query, self.lang) {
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
        self.open_spring.config = self.tokens.motion.space_preset(false);
        self.open_spring.set_target(0.0);
        self.kick_anim();
    }

    fn sync_backdrop(&mut self, show: bool) {
        let rad_px = (self.tokens.radius_window * self.dpi / 96.0).round();
        match &mut self.backdrop {
            GalBackdrop::Win11(bd) => {
                if show && self.tokens.effects.blur_enabled {
                    bd.set_dark(self.tokens.dark);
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
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;
        let m = self.tokens.motion;
        let a1 = m.step_presence(&mut self.open_spring, dt);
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
                let scale = self
                    .tokens
                    .motion
                    .enter_scale(glass_gfx::WINDOW_ENTER_SCALE, open_t);
                let lift_y = (1.0 - self.tokens.motion.travel(open_t)) * 10.0;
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

                // Adaptive frost scrim inset 1 DIP so single-pass specular rim stays razor-sharp (zero double-draw!)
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
                            rect: D2D_RECT_F {
                                left: full.left + 1.0,
                                top: full.top + 1.0,
                                right: full.right - 1.0,
                                bottom: full.bottom - 1.0,
                            },
                            radiusX: (t.radius_window - 1.0).max(4.0),
                            radiusY: (t.radius_window - 1.0).max(4.0),
                        },
                        &scrim_b,
                    );
                }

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
                    .create_font_ex(
                        glass_core::T_PAGE,
                        FontWeight::Bold,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?;
                let f_body = self
                    .surface
                    .create_font_ex(
                        glass_core::T_SECONDARY,
                        FontWeight::Regular,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?;
                let f_center = self
                    .surface
                    .create_font_ex(
                        glass_core::T_SECONDARY,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?;
                let f_micro = self
                    .surface
                    .create_font_ex(
                        glass_core::T_CAPTION,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?;

                let tb = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.text, open_t))
                    .ok()?;
                let sb = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.text_secondary, open_t))
                    .ok()?;
                let _ab = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.accent, open_t))
                    .ok()?;
                let on_acc = self
                    .surface
                    .get_or_create_brush(color_with_alpha(contrasting_text_on(t.accent), open_t))
                    .ok()?;

                // Sidebar divider hairline (single-layer Card 7A)
                if let Ok(div_b) = self.surface.get_or_create_brush(color_with_alpha(
                    if t.dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.07,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 12.0 / 255.0,
                            g: 14.0 / 255.0,
                            b: 18.0 / 255.0,
                            a: 0.08,
                        }
                    },
                    open_t,
                )) {
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: SIDEBAR_W,
                            y: 1.0,
                        },
                        D2D_POINT_2F {
                            x: SIDEBAR_W,
                            y: GAL_H - 1.0,
                        },
                        &div_b,
                        1.0,
                        None,
                    );
                }

                // FixedUtility macOS Traffic Lights top-left (1 active red + 2 dimmed glass)
                draw_traffic_lights(
                    &self.surface,
                    D2D_POINT_2F { x: 18.0, y: 18.0 },
                    TrafficLightKind::FixedUtility,
                    true,
                    self.hovered == Some(GalHit::CloseBtn),
                    self.tokens.dark,
                );

                // Right stage title
                let stage_l = SIDEBAR_W + 20.0;
                let k_lbl = widget_kind_label(self.selected_kind, self.lang);
                let kw: Vec<u16> = k_lbl.encode_utf16().collect();
                ctx.DrawText(
                    &kw,
                    &f_h1,
                    &D2D_RECT_F {
                        left: stage_l,
                        top: 20.0,
                        right: GAL_W - 60.0,
                        bottom: 50.0,
                    },
                    &tb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                // Segmented pill track behind supported sizes
                let seg_track = D2D_RECT_F {
                    left: stage_l,
                    top: 336.0,
                    right: GAL_W - 20.0,
                    bottom: 370.0,
                };
                if let Ok(tr_b) = self.surface.get_or_create_brush(color_with_alpha(
                    if t.dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.06,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 12.0 / 255.0,
                            g: 14.0 / 255.0,
                            b: 18.0 / 255.0,
                            a: 0.06,
                        }
                    },
                    open_t,
                )) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: seg_track,
                            radiusX: 17.0,
                            radiusY: 17.0,
                        },
                        &tr_b,
                    );
                }

                // Helper caption below primary CTA: "or drag preview to desktop"
                let hint_w: Vec<u16> = self
                    .lang
                    .t("widgets.or_drag_preview")
                    .encode_utf16()
                    .collect();
                ctx.DrawText(
                    &hint_w,
                    &f_micro,
                    &D2D_RECT_F {
                        left: stage_l,
                        top: 446.0,
                        right: GAL_W - 20.0,
                        bottom: 468.0,
                    },
                    &sb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                let supported = self.selected_kind.supported_sizes();
                for (hit, raw_r) in
                    gallery_hit_rects_for(self.selected_kind, &self.search_query, self.lang)
                {
                    let hov = self.hovered == Some(hit);
                    let pr = self.pressed == Some(hit);
                    let r = if pr {
                        scale_rect(raw_r, press_scale)
                    } else {
                        raw_r
                    };
                    match hit {
                        GalHit::CloseBtn => {}
                        GalHit::SearchBox => {
                            let bg = if self.search_focused {
                                color_with_alpha(t.surface_hover, 0.90 * open_t)
                            } else {
                                color_with_alpha(t.pill_glass_bg, 0.72 * open_t)
                            };
                            if let Ok(sb_b) = self.surface.get_or_create_brush(bg) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: r,
                                        radiusX: 14.0,
                                        radiusY: 14.0,
                                    },
                                    &sb_b,
                                );
                            }
                            let _ = draw_vec_search(
                                &self.surface,
                                r.left + 13.0,
                                (r.top + r.bottom) * 0.5,
                                11.0,
                                color_with_alpha(t.text_secondary, 0.78 * open_t),
                            );
                            let txt = if self.search_query.is_empty() {
                                self.lang.t("widgets.search_placeholder")
                            } else {
                                self.search_query.as_str()
                            };
                            let sw: Vec<u16> = txt.encode_utf16().collect();
                            ctx.DrawText(
                                &sw,
                                &f_body,
                                &D2D_RECT_F {
                                    left: r.left + 26.0,
                                    top: r.top + 5.0,
                                    right: r.right - 8.0,
                                    bottom: r.bottom - 4.0,
                                },
                                if self.search_query.is_empty() {
                                    &sb
                                } else {
                                    &tb
                                },
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        GalHit::EditDesktop => {
                            let bg = if hov {
                                color_with_alpha(t.surface_hover, 0.96 * open_t)
                            } else {
                                color_with_alpha(t.pill_glass_bg, 0.80 * open_t)
                            };
                            if let Ok(eb) = self.surface.get_or_create_brush(bg) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: r,
                                        radiusX: 15.0,
                                        radiusY: 15.0,
                                    },
                                    &eb,
                                );
                            }
                            let _ = glass_gfx::draw_vec_pencil(
                                &self.surface,
                                (r.left + r.right) * 0.5,
                                (r.top + r.bottom) * 0.5,
                                14.0,
                                glass_gfx::brush_ink(if hov { &tb } else { &sb }),
                            );
                        }
                        GalHit::Kind(idx) => {
                            let kind = WidgetKind::ALL[idx];
                            let sel = kind == self.selected_kind;
                            let bg = if sel {
                                color_with_alpha(t.accent, 0.22 * open_t)
                            } else if hov {
                                color_with_alpha(t.surface_hover, 0.72 * open_t)
                            } else {
                                D2D1_COLOR_F {
                                    r: 0.0,
                                    g: 0.0,
                                    b: 0.0,
                                    a: 0.0,
                                }
                            };
                            if bg.a > 0.01 {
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
                            }
                            if sel {
                                if let Ok(rb) = self
                                    .surface
                                    .get_or_create_brush(color_with_alpha(t.accent, 0.34 * open_t))
                                {
                                    ctx.DrawRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: r,
                                            radiusX: t.radii.control,
                                            radiusY: t.radii.control,
                                        },
                                        &rb,
                                        1.0,
                                        None,
                                    );
                                }
                            }
                            let lw: Vec<u16> =
                                widget_kind_label(kind, self.lang).encode_utf16().collect();
                            ctx.DrawText(
                                &lw,
                                &f_body,
                                &D2D_RECT_F {
                                    left: r.left + 12.0,
                                    top: r.top + 6.0,
                                    right: r.right - 8.0,
                                    bottom: r.bottom - 4.0,
                                },
                                if sel || hov { &tb } else { &sb },
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        GalHit::PreviewCard => {
                            let bg_rr = D2D1_ROUNDED_RECT {
                                rect: r,
                                radiusX: 18.0,
                                radiusY: 18.0,
                            };
                            if let Ok(bg_grad) = self.surface.get_or_create_horizontal_gradient(
                                D2D1_COLOR_F {
                                    r: 0.42,
                                    g: 0.14,
                                    b: 0.22,
                                    a: 0.56 * open_t,
                                },
                                D2D1_COLOR_F {
                                    r: 0.78,
                                    g: 0.36,
                                    b: 0.16,
                                    a: 0.44 * open_t,
                                },
                                r.left,
                                r.right,
                            ) {
                                ctx.FillRoundedRectangle(&bg_rr, &bg_grad);
                            }
                            // Soft warm bokeh blooms behind the live miniature widget card.
                            let bokeh_layers = [
                                (
                                    0.24,
                                    0.30,
                                    74.0,
                                    D2D1_COLOR_F {
                                        r: 1.0,
                                        g: 0.48,
                                        b: 0.34,
                                        a: 0.26 * open_t,
                                    },
                                ),
                                (
                                    0.76,
                                    0.28,
                                    66.0,
                                    D2D1_COLOR_F {
                                        r: 1.0,
                                        g: 0.76,
                                        b: 0.38,
                                        a: 0.22 * open_t,
                                    },
                                ),
                                (
                                    0.62,
                                    0.76,
                                    82.0,
                                    D2D1_COLOR_F {
                                        r: 0.94,
                                        g: 0.32,
                                        b: 0.48,
                                        a: 0.22 * open_t,
                                    },
                                ),
                                (
                                    0.28,
                                    0.74,
                                    56.0,
                                    D2D1_COLOR_F {
                                        r: 0.42,
                                        g: 0.58,
                                        b: 0.98,
                                        a: 0.16 * open_t,
                                    },
                                ),
                            ];
                            ctx.PushAxisAlignedClip(&r, windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                            for (fx, fy, rad, col) in bokeh_layers {
                                let bx = r.left + (r.right - r.left) * fx;
                                let by = r.top + (r.bottom - r.top) * fy;
                                if let Ok(bb) = self
                                    .surface
                                    .get_or_create_brush(color_with_alpha(col, col.a * 0.45))
                                {
                                    ctx.FillEllipse(
                                        &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                                            point: D2D_POINT_2F { x: bx, y: by },
                                            radiusX: rad,
                                            radiusY: rad,
                                        },
                                        &bb,
                                    );
                                }
                                if let Ok(bc) = self.surface.get_or_create_brush(col) {
                                    ctx.FillEllipse(
                                        &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                                            point: D2D_POINT_2F { x: bx, y: by },
                                            radiusX: rad * 0.56,
                                            radiusY: rad * 0.56,
                                        },
                                        &bc,
                                    );
                                }
                            }
                            ctx.PopAxisAlignedClip();

                            let (dw, dh) = self.selected_size.dimensions_dip();
                            let sc = ((r.right - r.left - 48.0) / dw)
                                .min((r.bottom - r.top - 52.0) / dh)
                                .clamp(0.32, 0.96);
                            let pw = dw * sc;
                            let ph = dh * sc;
                            let pcx = (r.left + r.right) * 0.5;
                            let pcy = (r.top + r.bottom - 18.0) * 0.5;
                            let pr_left = pcx - pw * 0.5;
                            let pr_top = pcy - ph * 0.5;

                            let mut sample_inst = WidgetInstance::new(
                                0,
                                self.selected_kind,
                                self.selected_size,
                                0.0,
                                0.0,
                            );
                            if self.selected_kind == WidgetKind::Notes {
                                sample_inst.note_text = format!(
                                    "GlassShell v{}\n• Fluid glass UI\n• Zero-idle CPU",
                                    glass_core::meta::APP_VERSION
                                );
                            }
                            let area = D2D_RECT_F {
                                left: pr_left,
                                top: pr_top,
                                right: pr_left + pw,
                                bottom: pr_top + ph,
                            };
                            draw_widget_preview(
                                &self.surface,
                                &sample_inst,
                                *t,
                                self.lang,
                                area,
                                root_mat,
                                open_t,
                            );

                            // One-line description below the live miniature widget.
                            let cap = kind_desc(self.selected_kind, self.lang);
                            let cap_w: Vec<u16> = cap.encode_utf16().collect();
                            ctx.DrawText(
                                &cap_w,
                                &f_micro,
                                &D2D_RECT_F {
                                    left: r.left + 12.0,
                                    top: (r.bottom - 24.0).max(r.top + 8.0),
                                    right: r.right - 12.0,
                                    bottom: r.bottom - 5.0,
                                },
                                &tb,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        GalHit::Size(idx) => {
                            let Some(&sz) = supported.get(idx) else {
                                continue;
                            };
                            let sel = sz == self.selected_size;
                            if sel || hov {
                                let fill = if sel {
                                    color_with_alpha(
                                        if t.dark {
                                            D2D1_COLOR_F {
                                                r: 1.0,
                                                g: 1.0,
                                                b: 1.0,
                                                a: 0.18,
                                            }
                                        } else {
                                            D2D1_COLOR_F {
                                                r: 1.0,
                                                g: 1.0,
                                                b: 1.0,
                                                a: 0.88,
                                            }
                                        },
                                        open_t,
                                    )
                                } else {
                                    color_with_alpha(t.surface_hover, 0.55 * open_t)
                                };
                                if let Ok(pb) = self.surface.get_or_create_brush(fill) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: r.left + 2.0,
                                                top: r.top + 2.0,
                                                right: r.right - 2.0,
                                                bottom: r.bottom - 2.0,
                                            },
                                            radiusX: 15.0,
                                            radiusY: 15.0,
                                        },
                                        &pb,
                                    );
                                }
                            }
                            let sl_w: Vec<u16> = sz.short_grid_label().encode_utf16().collect();
                            ctx.DrawText(
                                &sl_w,
                                if sel { &f_center } else { &f_micro },
                                &r,
                                if sel { &tb } else { &sb },
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        GalHit::AddBtn => {
                            let cap = self.cfg.check_can_add_on_monitor(
                                self.selected_kind,
                                self.selected_size,
                                self.monitor_index,
                                self.work_w_dip,
                                self.work_h_dip,
                            );
                            let allowed = cap.is_allowed();
                            let bg = if !allowed {
                                color_with_alpha(t.surface_idle, open_t)
                            } else if hov {
                                color_with_alpha(t.accent_hover, open_t)
                            } else {
                                color_with_alpha(t.accent, 0.94 * open_t)
                            };
                            if let Ok(bb) = self.surface.get_or_create_brush(bg) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: r,
                                        radiusX: 20.0,
                                        radiusY: 20.0,
                                    },
                                    &bb,
                                );
                            }
                            let txt = match cap {
                                WidgetCapacityStatus::Allowed => {
                                    format!("+ {}", self.lang.t("widgets.add_to_desktop"))
                                }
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
                            let ink = glass_gfx::brush_ink(if allowed { &on_acc } else { &sb });
                            let rtl = self.lang.is_rtl();
                            glass_gfx::draw_symbol_text(
                                &self.surface,
                                &txt,
                                &f_center,
                                r,
                                14.0,
                                ink,
                                true,
                                rtl,
                            );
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
    if glass_gfx::is_user_input(msg)
        && GAL_STATE.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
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
                            st.search_focused = hit == GalHit::SearchBox;
                            if hit == GalHit::PreviewCard {
                                st.dragging_preview = true;
                            }
                            st.pressed = Some(hit);
                            if st.tokens.motion.enabled {
                                st.press_spring.set_target(0.96);
                                st.kick_anim();
                            }
                            st.render();
                        } else {
                            st.search_focused = false;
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
                        let was_preview_drag = st.dragging_preview;
                        st.dragging_preview = false;
                        st.press_spring.set_target(1.0);
                        st.kick_anim();
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        if was_preview_drag && (x < 0.0 || y < 0.0 || x > GAL_W || y > GAL_H) {
                            if st
                                .cfg
                                .check_can_add_on_monitor(
                                    st.selected_kind,
                                    st.selected_size,
                                    st.monitor_index,
                                    st.work_w_dip,
                                    st.work_h_dip,
                                )
                                .is_allowed()
                            {
                                let mut cur = POINT::default();
                                let _ = GetCursorPos(&mut cur);
                                st.cfg.enabled = true;
                                st.added.push((st.selected_kind, st.selected_size));
                                st.drop_pos_px = Some((cur.x, cur.y));
                                st.request_close();
                            }
                            return;
                        }
                        if let Some(hit) = st.hit_test(x, y).filter(|&h| pressed == Some(h)) {
                            match hit {
                                GalHit::CloseBtn => {
                                    st.request_close();
                                }
                                GalHit::SearchBox => {
                                    st.search_focused = true;
                                    st.render();
                                }
                                GalHit::EditDesktop => {
                                    st.enter_edit_mode = true;
                                    st.request_close();
                                }
                                GalHit::PreviewCard => {
                                    st.render();
                                }
                                GalHit::Kind(idx) => {
                                    st.selected_kind = WidgetKind::ALL[idx];
                                    st.selected_size = st.selected_kind.default_size();
                                    st.render();
                                }
                                GalHit::Size(idx) => {
                                    if let Some(&sz) = st.selected_kind.supported_sizes().get(idx) {
                                        st.selected_size = sz;
                                    }
                                    st.render();
                                }
                                GalHit::AddBtn => {
                                    if st
                                        .cfg
                                        .check_can_add_on_monitor(
                                            st.selected_kind,
                                            st.selected_size,
                                            st.monitor_index,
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
                        } else {
                            st.render();
                        }
                    }
                }
            });
            if was_dragging {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                GAL_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.search_focused
                                && !ch.is_control()
                                && st.search_query.chars().count() < 32
                            {
                                st.search_query.push(ch);
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            GAL_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if vk == VK_BACK.0 && st.search_focused {
                            st.search_query.pop();
                            st.render();
                        } else if vk == VK_ESCAPE.0 {
                            st.request_close();
                        } else if vk == VK_RETURN.0
                            && st
                                .cfg
                                .check_can_add_on_monitor(
                                    st.selected_kind,
                                    st.selected_size,
                                    st.monitor_index,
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
    _confirm_destructive: bool,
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
            if let Ok(mut r) = reg.try_borrow_mut() {
                if !*r {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(gal_proc),
                        hInstance: hinst.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellWidgetGallery"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        *r = true;
                    }
                }
            }
        });

        let mon = monitor_from_cursor();
        let monitor_index = glass_win_shell::enumerate_monitors()
            .iter()
            .position(|m| m.hmonitor == mon.hmonitor)
            .unwrap_or(0);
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

        let mut open_spring = Spring::new(0.0, tokens.motion.space_preset(true));
        open_spring.set_target(1.0);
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
            lang,
            dpi,
            x_px,
            y_px,
            w_px,
            h_px,
            work_w_dip,
            work_h_dip,
            monitor_index,
            cfg: current.clone(),
            initial_cfg: current.clone(),
            selected_kind: WidgetKind::Weather,
            selected_size: WidgetKind::Weather.default_size(),
            search_query: String::new(),
            search_focused: false,
            enter_edit_mode: false,
            drop_pos_px: None,
            dragging_preview: false,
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
            animating: true,
            last_frame: Instant::now(),
            closed: false,
            destroyed: false,
        };
        st.sync_backdrop(true);
        st.render();
        GAL_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(st);
            }
        });
        let _modal = ActiveModalGuard::register_transient(hwnd);
        let _ = SetWindowTextW(hwnd, w!("GlassShell Widget Gallery"));
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

        glass_gfx::run_modal_frame_loop(
            || {
                GAL_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| (s.closed, s.animating)))
                        .unwrap_or((true, false))
                })
            },
            || {
                GAL_STATE.with(|c| {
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

        let (outcome, already_destroyed) = GAL_STATE.with(|c| {
            if let Some(s) = c.try_borrow_mut().ok().and_then(|mut g| g.take()) {
                let updated_config = (s.cfg != s.initial_cfg).then_some(s.cfg);
                (
                    WidgetGalleryOutcome {
                        added: s.added,
                        updated_config,
                        enter_edit_mode: s.enter_edit_mode,
                        drop_pos_px: s.drop_pos_px,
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
    fn gallery_covers_all_11_kinds_and_supported_sizes_only() {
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
        assert_eq!(size_count, WidgetKind::Weather.supported_sizes().len());
        assert!(rects.iter().any(|(h, _)| *h == GalHit::EditDesktop));
        assert!(rects.iter().any(|(h, _)| *h == GalHit::SearchBox));
        assert!(rects.iter().any(|(h, _)| *h == GalHit::PreviewCard));
    }
}
