use glass_core::diagnostics::export_diagnostics_zip;
use glass_core::meta::{build_bug_report_url, GITHUB_DISCUSSIONS_URL, GITHUB_FEATURE_REQUEST_URL};
use glass_core::{paths, AppConfig, SurfaceRole, ThemeConfig, UiLang, R_WINDOW};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_from_rgba, color_with_alpha, dpi_from_wm_dpichanged,
    draw_button, draw_specular_rim, draw_traffic_lights, draw_vec_desktop, draw_vec_laptop,
    force_foreground_window, monitor_from_cursor, os_backdrop_tier, ActiveModalGuard,
    ButtonVariant, ControlState, DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow,
    OsBackdropTier, PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign, TrafficLightKind,
    HAIRLINE_DARK, HAIRLINE_LIGHT,
};
use glass_win_shell::{
    copy_text_to_clipboard, get_detailed_spec_report, get_system_specs, is_autostart_enabled,
    open_url_in_browser, pick_export_zip_path, reveal_file_in_explorer, SystemSpecs, WinXAction,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_TEXT_METRICS};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowRect,
    LoadCursorW, LoadIconW, PostQuitMessage, RegisterClassExW, SendMessageW, SetWindowPos,
    ShowWindow, TranslateMessage, HMENU, HTCAPTION, HWND_TOPMOST, IDC_ARROW, MSG, SWP_NOACTIVATE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOW, WM_ACTIVATE, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_EXITSIZEMOVE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_NCLBUTTONDOWN,
    WM_WINDOWPOSCHANGED, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

static ABOUT_OPEN: AtomicBool = AtomicBool::new(false);
static ABOUT_HWND: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static ABOUT_REG: RefCell<bool> = const { RefCell::new(false) };
    static ABOUT_ST: RefCell<Option<AboutState>> = const { RefCell::new(None) };
}

struct AboutRow {
    label: &'static str,
    lines: Vec<(String, bool)>, // (text, is_muted_subline)
}

struct MeasuredRow {
    label: &'static str,
    lines: Vec<(String, bool, f32)>,
    total_h: f32,
}

struct AboutState {
    win11_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    specs: SystemSpecs,
    rows: Vec<MeasuredRow>,
    card_rect: D2D_RECT_F,
    tokens: DesignTokens,
    lang: UiLang,
    dpi: f32,
    w: f32,
    h: f32,
    window_focused: bool,
    tracking_mouse: bool,
    close_center: (f32, f32),
    tl_group_rect: D2D_RECT_F,
    copy_rect: D2D_RECT_F,
    btn_rect: D2D_RECT_F,
    bug_rect: D2D_RECT_F,
    diag_rect: D2D_RECT_F,
    feat_rect: D2D_RECT_F,
    disc_rect: D2D_RECT_F,
    hover_close: bool,
    hover_copy: bool,
    hover_btn: bool,
    hover_bug: bool,
    hover_diag: bool,
    hover_feat: bool,
    hover_disc: bool,
    copied_at: Option<Instant>,
    closed: bool,
}

/// The window names the hardware and nothing else: clocks, memory sizes of the
/// graphics card and the like belong to the "Copy Specs" report.
fn short_spec(text: &str) -> String {
    let head = text.split(" · ").next().unwrap_or(text);
    let head = head.split(" (").next().unwrap_or(head);
    head.trim().trim_end_matches(" Laptop GPU").to_string()
}

fn build_about_rows(specs: &SystemSpecs, lang: UiLang) -> Vec<AboutRow> {
    let cpu_lines = vec![(specs.processor.clone(), false)];

    let gpu_lines: Vec<(String, bool)> = if specs.graphics.is_empty() {
        vec![("Integrated Graphics".to_string(), false)]
    } else {
        specs
            .graphics
            .iter()
            .enumerate()
            .map(|(i, g)| (short_spec(g), i > 0))
            .collect()
    };

    let mut os_lines = Vec::new();
    if !specs.os_name.trim().is_empty() {
        os_lines.push((specs.os_name.trim().to_string(), false));
    }
    if os_lines.is_empty() {
        os_lines.push(("Windows".to_string(), false));
    }

    let mut rows = vec![
        AboutRow {
            label: lang.t("about.processor"),
            lines: cpu_lines,
        },
        AboutRow {
            label: lang.t("about.graphics"),
            lines: gpu_lines,
        },
        AboutRow {
            label: lang.t("about.memory"),
            lines: vec![(short_spec(&specs.memory), false)],
        },
    ];

    if !specs.display.trim().is_empty() {
        rows.push(AboutRow {
            label: lang.t("about.display"),
            lines: vec![(specs.display.clone(), false)],
        });
    }

    rows.push(AboutRow {
        label: lang.t("about.os"),
        lines: os_lines,
    });
    rows
}

fn measure_wrapped_text_height(
    surface: &GfxSurface,
    text: &str,
    font: &IDWriteTextFormat,
    max_w: f32,
) -> f32 {
    if text.trim().is_empty() {
        return 17.0;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        if let Ok(layout) =
            surface
                .dwrite_factory
                .CreateTextLayout(&wide, font, max_w.max(40.0), 300.0)
        {
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                return metrics.height.ceil().max(16.0);
            }
        }
    }
    17.0
}

fn rect_hit(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn dist_sq(ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = ax - bx;
    let dy = ay - by;
    dx * dx + dy * dy
}

impl AboutState {
    fn compute_layout(&mut self) {
        let card_pad_x = 18.0_f32;
        let label_col_w = 104.0_f32;
        let val_w = self.w - card_pad_x * 2.0 - label_col_w - 28.0;
        let row_pad_y = 9.0_f32;
        let line_gap = 2.5_f32;
        let ts = self.tokens.text_scale.clamp(0.85, 1.35);
        let rtl = self.lang.is_rtl();
        let Ok(val_font) = self.surface.create_font_ex(
            glass_core::T_SECONDARY * ts,
            FontWeight::Medium,
            TextAlign::Leading,
            rtl,
        ) else {
            return;
        };
        let Ok(sub_font) = self.surface.create_font_ex(
            glass_core::T_CAPTION * ts,
            FontWeight::Regular,
            TextAlign::Leading,
            rtl,
        ) else {
            return;
        };

        let raw_rows = build_about_rows(&self.specs, self.lang);
        let mut measured = Vec::with_capacity(raw_rows.len());
        let mut inner_h = 6.0_f32;

        for (idx, row) in raw_rows.into_iter().enumerate() {
            let mut lines_with_h = Vec::with_capacity(row.lines.len());
            let mut row_h = 0.0_f32;
            for (l_idx, (text, is_sub)) in row.lines.into_iter().enumerate() {
                let f = if is_sub { &sub_font } else { &val_font };
                let h = measure_wrapped_text_height(&self.surface, &text, f, val_w);
                if l_idx > 0 {
                    row_h += line_gap;
                }
                row_h += h;
                lines_with_h.push((text, is_sub, h));
            }
            let total_row_h = row_h.max(18.0);
            if idx > 0 {
                inner_h += row_pad_y * 2.0;
            } else {
                inner_h += row_pad_y;
            }
            inner_h += total_row_h;
            measured.push(MeasuredRow {
                label: row.label,
                lines: lines_with_h,
                total_h: total_row_h,
            });
        }
        inner_h += row_pad_y + 4.0;
        self.rows = measured;

        let card_top = if self.specs.model_line.trim().is_empty() {
            192.0
        } else {
            208.0
        };
        self.card_rect = D2D_RECT_F {
            left: card_pad_x,
            top: card_top,
            right: self.w - card_pad_x,
            bottom: card_top + inner_h,
        };

        let btn_top = self.card_rect.bottom + 14.0;
        let btn_w = 192.0_f32;
        let btn_h = 28.0_f32;
        let btn_gap_x = 10.0_f32;
        let btn_gap_y = 8.0_f32;
        let pair_w = btn_w * 2.0 + btn_gap_x;
        let pair_left = (self.w - pair_w) * 0.5;
        let mk_pair = |top: f32| {
            let l = D2D_RECT_F {
                left: pair_left,
                top,
                right: pair_left + btn_w,
                bottom: top + btn_h,
            };
            let r = D2D_RECT_F {
                left: pair_left + btn_w + btn_gap_x,
                top,
                right: pair_left + pair_w,
                bottom: top + btn_h,
            };
            if rtl {
                (r, l)
            } else {
                (l, r)
            }
        };
        let (copy_r, more_r) = mk_pair(btn_top);
        let row2_top = btn_top + btn_h + btn_gap_y;
        let (bug_r, diag_r) = mk_pair(row2_top);
        let row3_top = row2_top + btn_h + btn_gap_y;
        let (feat_r, disc_r) = mk_pair(row3_top);

        self.close_center = if rtl {
            (self.w - 22.0, 22.0)
        } else {
            (22.0, 22.0)
        };
        self.tl_group_rect = if rtl {
            D2D_RECT_F {
                left: self.w - 72.0,
                top: 12.0,
                right: self.w - 12.0,
                bottom: 32.0,
            }
        } else {
            D2D_RECT_F {
                left: 12.0,
                top: 12.0,
                right: 72.0,
                bottom: 32.0,
            }
        };
        self.copy_rect = copy_r;
        self.btn_rect = more_r;
        self.bug_rect = bug_r;
        self.diag_rect = diag_r;
        self.feat_rect = feat_r;
        self.disc_rect = disc_r;
        self.h = (row3_top + btn_h + 36.0).ceil();
    }

    fn render(&self) {
        let tokens = &self.tokens;
        let d = tokens.dark;
        let ts = tokens.text_scale.clamp(0.85, 1.35);
        let rtl = self.lang.is_rtl();
        let w = self.w;
        let h = self.h;

        let density = ((tokens.effects.glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
        let pane_rgba = SurfaceRole::ReadingPane.base_rgba(d, tokens.glass_preset, density);
        let bg_c = color_from_rgba(pane_rgba, Some(pane_rgba[3]));
        let hair_c = if d { HAIRLINE_DARK } else { HAIRLINE_LIGHT };
        let title_c = tokens.text;
        let muted_c = tokens.muted;
        let label_c = tokens.text_secondary;
        let val_c = tokens.text;

        let ctx = &self.surface.d2d_ctx;
        let frame = self.surface.begin_frame_guard();
        unsafe {
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            if let (
                Ok(bg_b),
                Ok(sep_b),
                Ok(title_b),
                Ok(muted_b),
                Ok(label_b),
                Ok(val_b),
                Ok(title_font),
                Ok(_sub_center_font),
                Ok(lbl_font),
                Ok(val_font),
                Ok(sub_val_font),
            ) = (
                self.surface.get_or_create_brush(bg_c),
                self.surface.get_or_create_brush(hair_c),
                self.surface.get_or_create_brush(title_c),
                self.surface.get_or_create_brush(muted_c),
                self.surface.get_or_create_brush(label_c),
                self.surface.get_or_create_brush(val_c),
                self.surface.create_font_ex(
                    glass_core::T_PAGE * ts,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_SECONDARY * ts,
                    FontWeight::Regular,
                    TextAlign::Center,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_SECONDARY * ts,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_SECONDARY * ts,
                    FontWeight::Medium,
                    TextAlign::Trailing,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_CAPTION * ts,
                    FontWeight::Regular,
                    TextAlign::Trailing,
                    rtl,
                ),
            ) {
                let outer_r = D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: w - 0.5,
                    bottom: h - 0.5,
                };
                let win_r = tokens.radii.window.clamp(6.0, R_WINDOW + 8.0);
                let outer = D2D1_ROUNDED_RECT {
                    rect: outer_r,
                    radiusX: win_r,
                    radiusY: win_r,
                };
                ctx.FillRoundedRectangle(&outer, &bg_b);
                draw_specular_rim(&self.surface, outer_r, win_r, tokens, 0.92);

                // Fixed-Utility macOS traffic lights (1 red + 2 dimmed glass dots)
                let tl_origin = if rtl {
                    D2D_POINT_2F {
                        x: w - 16.0 - 52.0,
                        y: 16.0,
                    }
                } else {
                    D2D_POINT_2F { x: 16.0, y: 16.0 }
                };
                draw_traffic_lights(
                    &self.surface,
                    tl_origin,
                    TrafficLightKind::FixedUtility,
                    self.window_focused,
                    self.hover_close,
                    d,
                );

                // Device vector illustration (laptop or desktop)
                if self.specs.is_laptop {
                    let _ = draw_vec_laptop(&self.surface, w * 0.5, 86.0, 148.0, 82.0, d);
                } else {
                    let _ = draw_vec_desktop(&self.surface, w * 0.5, 86.0, 142.0, 82.0, d);
                }

                // Computer name & model (mono model badge below title)
                let name_w: Vec<u16> = self.specs.computer_name.encode_utf16().collect();
                ctx.DrawText(
                    &name_w,
                    &title_font,
                    &D2D_RECT_F {
                        left: 18.0,
                        top: 148.0,
                        right: w - 18.0,
                        bottom: 176.0,
                    },
                    &title_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );

                if !self.specs.model_line.trim().is_empty() {
                    if let Ok(mono_f) = self.surface.create_mono_font(
                        glass_core::T_CAPTION * ts,
                        FontWeight::Medium,
                        TextAlign::Center,
                        false,
                    ) {
                        let model_w: Vec<u16> = self.specs.model_line.encode_utf16().collect();
                        ctx.DrawText(
                            &model_w,
                            &mono_f,
                            &D2D_RECT_F {
                                left: 18.0,
                                top: 176.0,
                                right: w - 18.0,
                                bottom: 198.0,
                            },
                            &muted_b,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }

                // Borderless 1 DIP hairline specs table (single-layer discipline, Card 5G)
                let (lbl_left, lbl_right, val_left, val_right) = if rtl {
                    let lr = self.card_rect.right - 6.0;
                    let ll = lr - 98.0;
                    (ll, lr, self.card_rect.left + 6.0, ll - 10.0)
                } else {
                    let ll = self.card_rect.left + 6.0;
                    let lr = ll + 98.0;
                    (ll, lr, lr + 10.0, self.card_rect.right - 6.0)
                };
                let val_base: windows::Win32::Graphics::Direct2D::ID2D1Brush = val_b.clone().into();
                let muted_base: windows::Win32::Graphics::Direct2D::ID2D1Brush =
                    muted_b.clone().into();

                let mut row_y = self.card_rect.top + 8.0;
                let row_pad_y = 9.0_f32;
                for row in self.rows.iter() {
                    let sep_y = row_y - row_pad_y;
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: self.card_rect.left + 4.0,
                            y: sep_y,
                        },
                        D2D_POINT_2F {
                            x: self.card_rect.right - 4.0,
                            y: sep_y,
                        },
                        &sep_b,
                        1.0,
                        None,
                    );
                    let lbl_w: Vec<u16> = row.label.encode_utf16().collect();
                    ctx.DrawText(
                        &lbl_w,
                        &lbl_font,
                        &D2D_RECT_F {
                            left: lbl_left,
                            top: row_y,
                            right: lbl_right,
                            bottom: row_y + 20.0,
                        },
                        &label_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );

                    let mut line_y = row_y;
                    for (idx, (line, is_sub, line_h)) in row.lines.iter().enumerate() {
                        if idx > 0 {
                            line_y += 2.5;
                        }
                        let rect = D2D_RECT_F {
                            left: val_left,
                            top: line_y,
                            right: val_right,
                            bottom: line_y + line_h + 2.0,
                        };
                        let has_digits = line.bytes().any(|b| b.is_ascii_digit());
                        if *line_h <= 22.0 && has_digits {
                            self.surface.draw_tabular_line(
                                line,
                                if *is_sub {
                                    glass_core::T_CAPTION * ts
                                } else {
                                    glass_core::T_SECONDARY * ts
                                },
                                if *is_sub {
                                    FontWeight::Regular
                                } else {
                                    FontWeight::Medium
                                },
                                TextAlign::Trailing,
                                rtl,
                                rect,
                                if *is_sub { muted_c } else { val_c },
                            );
                        } else {
                            let (font_ref, brush_ref) = if *is_sub {
                                (&sub_val_font, &muted_base)
                            } else {
                                (&val_font, &val_base)
                            };
                            self.surface
                                .draw_text_wrapped_ellipsis(line, font_ref, rect, brush_ref);
                        }
                        line_y += *line_h;
                    }
                    row_y += row.total_h + row_pad_y * 2.0;
                }

                // Refined 2×3 capsule grid: ONE Primary CTA ("Copy Specs") + 5 Secondary Glass
                let copied_recent = self
                    .copied_at
                    .map(|t| t.elapsed().as_secs_f32() < 2.0)
                    .unwrap_or(false);
                let copy_txt = if copied_recent {
                    self.lang.t("about.copied")
                } else {
                    self.lang.t("about.copy_specs")
                };

                let pill_buttons = [
                    (
                        self.copy_rect,
                        copy_txt,
                        self.hover_copy,
                        ButtonVariant::Primary,
                        0u8,
                    ),
                    (
                        self.btn_rect,
                        self.lang.t("about.more_info"),
                        self.hover_btn,
                        ButtonVariant::Secondary,
                        1,
                    ),
                    (
                        self.bug_rect,
                        self.lang.t("upd.report_bug"),
                        self.hover_bug,
                        ButtonVariant::Secondary,
                        2,
                    ),
                    (
                        self.diag_rect,
                        self.lang.t("spot.cmd_diagnostics"),
                        self.hover_diag,
                        ButtonVariant::Secondary,
                        3,
                    ),
                    (
                        self.feat_rect,
                        self.lang.t("upd.request_feature"),
                        self.hover_feat,
                        ButtonVariant::Secondary,
                        4,
                    ),
                    (
                        self.disc_rect,
                        self.lang.t("upd.discussions"),
                        self.hover_disc,
                        ButtonVariant::Secondary,
                        5,
                    ),
                ];
                for (rect, text, hovered, variant, icon_kind) in pill_buttons {
                    draw_button(
                        &self.surface,
                        rect,
                        "",
                        variant,
                        ControlState {
                            hovered,
                            ..ControlState::normal()
                        },
                        tokens,
                        1.0,
                        rtl,
                    );
                    let fg = if variant == ButtonVariant::Primary {
                        tokens.accent_text
                    } else {
                        color_with_alpha(tokens.text, 0.90)
                    };
                    let icon_cx = if rtl {
                        rect.right - 16.0
                    } else {
                        rect.left + 16.0
                    };
                    let icon_cy = (rect.top + rect.bottom) * 0.5;
                    if let Ok(ib) = self.surface.get_or_create_brush(fg) {
                        let st = self.surface.round_stroke_style();
                        match icon_kind {
                            0 => {
                                let _ = glass_gfx::draw_vec_copy(
                                    &self.surface,
                                    icon_cx,
                                    icon_cy,
                                    11.0,
                                    fg,
                                );
                            }
                            1 => {
                                ctx.DrawEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F {
                                            x: icon_cx,
                                            y: icon_cy,
                                        },
                                        radiusX: 5.0,
                                        radiusY: 5.0,
                                    },
                                    &ib,
                                    1.2,
                                    None,
                                );
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: icon_cx,
                                        y: icon_cy - 0.5,
                                    },
                                    D2D_POINT_2F {
                                        x: icon_cx,
                                        y: icon_cy + 2.8,
                                    },
                                    &ib,
                                    1.2,
                                    Some(st),
                                );
                            }
                            2 => {
                                ctx.DrawEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F {
                                            x: icon_cx,
                                            y: icon_cy,
                                        },
                                        radiusX: 5.0,
                                        radiusY: 5.0,
                                    },
                                    &ib,
                                    1.2,
                                    None,
                                );
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: icon_cx,
                                        y: icon_cy - 2.6,
                                    },
                                    D2D_POINT_2F {
                                        x: icon_cx,
                                        y: icon_cy + 0.8,
                                    },
                                    &ib,
                                    1.2,
                                    Some(st),
                                );
                            }
                            3 => {
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: icon_cx,
                                        y: icon_cy - 4.2,
                                    },
                                    D2D_POINT_2F {
                                        x: icon_cx,
                                        y: icon_cy + 2.2,
                                    },
                                    &ib,
                                    1.2,
                                    Some(st),
                                );
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: icon_cx - 2.6,
                                        y: icon_cy - 0.2,
                                    },
                                    D2D_POINT_2F {
                                        x: icon_cx,
                                        y: icon_cy + 2.5,
                                    },
                                    &ib,
                                    1.2,
                                    Some(st),
                                );
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: icon_cx + 2.6,
                                        y: icon_cy - 0.2,
                                    },
                                    D2D_POINT_2F {
                                        x: icon_cx,
                                        y: icon_cy + 2.5,
                                    },
                                    &ib,
                                    1.2,
                                    Some(st),
                                );
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: icon_cx - 4.0,
                                        y: icon_cy + 4.4,
                                    },
                                    D2D_POINT_2F {
                                        x: icon_cx + 4.0,
                                        y: icon_cy + 4.4,
                                    },
                                    &ib,
                                    1.2,
                                    Some(st),
                                );
                            }
                            4 => {
                                ctx.DrawEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F {
                                            x: icon_cx,
                                            y: icon_cy - 1.2,
                                        },
                                        radiusX: 3.6,
                                        radiusY: 3.6,
                                    },
                                    &ib,
                                    1.2,
                                    None,
                                );
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: icon_cx - 2.0,
                                        y: icon_cy + 4.4,
                                    },
                                    D2D_POINT_2F {
                                        x: icon_cx + 2.0,
                                        y: icon_cy + 4.4,
                                    },
                                    &ib,
                                    1.2,
                                    Some(st),
                                );
                            }
                            _ => {
                                ctx.DrawRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: D2D_RECT_F {
                                            left: icon_cx - 4.8,
                                            top: icon_cy - 3.6,
                                            right: icon_cx + 4.8,
                                            bottom: icon_cy + 2.6,
                                        },
                                        radiusX: 1.6,
                                        radiusY: 1.6,
                                    },
                                    &ib,
                                    1.2,
                                    None,
                                );
                            }
                        }
                    }
                    let txt_r = if rtl {
                        D2D_RECT_F {
                            left: rect.left + 8.0,
                            top: rect.top,
                            right: rect.right - 26.0,
                            bottom: rect.bottom,
                        }
                    } else {
                        D2D_RECT_F {
                            left: rect.left + 26.0,
                            top: rect.top,
                            right: rect.right - 8.0,
                            bottom: rect.bottom,
                        }
                    };
                    if let (Ok(bf), Ok(bb)) = (
                        self.surface.create_font_ex(
                            glass_core::T_CAPTION * ts,
                            if variant == ButtonVariant::Primary {
                                FontWeight::SemiBold
                            } else {
                                FontWeight::Medium
                            },
                            TextAlign::Center,
                            rtl,
                        ),
                        self.surface.get_or_create_brush(fg),
                    ) {
                        let tw: Vec<u16> = text.encode_utf16().collect();
                        ctx.DrawText(
                            &tw,
                            &bf,
                            &txt_r,
                            &bb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }

                let ver_badge = format!("{} v{}", glass_core::APP_NAME, glass_core::APP_VERSION);
                self.surface.draw_tabular_line(
                    &ver_badge,
                    glass_core::T_CAPTION * ts,
                    FontWeight::Regular,
                    TextAlign::Center,
                    false,
                    D2D_RECT_F {
                        left: 16.0,
                        top: self.disc_rect.bottom + 8.0,
                        right: w - 16.0,
                        bottom: self.h - 6.0,
                    },
                    muted_c,
                );
            }
        }
        let _ = frame.finish_immediate(&self.surface);
    }
}

/// Brings the dialog in, or takes it away, blur and content together.
fn fade(hwnd: HWND, opening: bool) {
    glass_gfx::fade_dialog(hwnd, opening, |frame| {
        ABOUT_ST.with(|c| {
            // Let go before the next message is pumped.
            if let Some(s) = c.try_borrow_mut().ok().as_mut().and_then(|g| g.as_mut()) {
                frame(glass_gfx::DialogLayers {
                    surface: Some(&mut s.surface),
                    blur: s.win11_blur.as_mut(),
                    win10: s.backdrop.as_ref(),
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
    let size = ABOUT_ST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| (s.w, s.h, s.dpi)))
    });
    if let Some((w, h, dpi)) = size {
        glass_gfx::refit_dialog(hwnd, w, h, dpi);
    }
}

unsafe extern "system" fn about_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        about_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn about_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            ABOUT_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "about") {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            ABOUT_ST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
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
                        let x = ((lparam.0 & 0xFFFF) as i16) as f32 * 96.0 / st.dpi;
                        let y = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32 * 96.0 / st.dpi;
                        let next_close = rect_hit(st.tl_group_rect, x, y);
                        let next_copy = rect_hit(st.copy_rect, x, y);
                        let next_btn = rect_hit(st.btn_rect, x, y);
                        let next_bug = rect_hit(st.bug_rect, x, y);
                        let next_diag = rect_hit(st.diag_rect, x, y);
                        let next_feat = rect_hit(st.feat_rect, x, y);
                        let next_disc = rect_hit(st.disc_rect, x, y);
                        let glint = st.surface.move_pointer(Some((x, y)));
                        if glint
                            || next_close != st.hover_close
                            || next_copy != st.hover_copy
                            || next_btn != st.hover_btn
                            || next_bug != st.hover_bug
                            || next_diag != st.hover_diag
                            || next_feat != st.hover_feat
                            || next_disc != st.hover_disc
                        {
                            st.hover_close = next_close;
                            st.hover_copy = next_copy;
                            st.hover_btn = next_btn;
                            st.hover_bug = next_bug;
                            st.hover_diag = next_diag;
                            st.hover_feat = next_feat;
                            st.hover_disc = next_disc;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ABOUT_ST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        let glint = st.surface.move_pointer(None);
                        if glint
                            || st.hover_close
                            || st.hover_copy
                            || st.hover_btn
                            || st.hover_bug
                            || st.hover_diag
                            || st.hover_feat
                            || st.hover_disc
                        {
                            st.hover_close = false;
                            st.hover_copy = false;
                            st.hover_btn = false;
                            st.hover_bug = false;
                            st.hover_diag = false;
                            st.hover_feat = false;
                            st.hover_disc = false;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active = (wparam.0 & 0xFFFF) != 0;
            ABOUT_ST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.window_focused != active {
                            st.window_focused = active;
                            st.render();
                        }
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DISPLAYCHANGE | WM_EXITSIZEMOVE => {
            refit(hwnd);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                ABOUT_ST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let (new_dpi, r) = glass_gfx::fit_dpi_change(new_dpi, r, st.w, st.h);
                            st.dpi = new_dpi;
                            let w_px = (st.w * new_dpi / 96.0).round().max(1.0) as i32;
                            let h_px = (st.h * new_dpi / 96.0).round().max(1.0) as i32;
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
                                    st.tokens.effects.blur_enabled,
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
                            if let Some(ref mut cb) = st.win11_blur {
                                let win_r = st.tokens.radii.window.clamp(6.0, R_WINDOW + 8.0);
                                cb.set_window_dark(st.tokens.dark);
                                cb.update_pill(
                                    0.0,
                                    0.0,
                                    w_px as f32,
                                    h_px as f32,
                                    win_r * new_dpi / 96.0,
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
            // 1 = close, 2 = more info, 3 = drag window, 4 = copy, 5 = bug, 6 = diag, 7 = feat, 8 = discussions
            let mut action = 0u8;
            let mut specs_snapshot: Option<SystemSpecs> = None;
            ABOUT_ST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = ((lparam.0 & 0xFFFF) as i16) as f32 * 96.0 / st.dpi;
                        let y = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32 * 96.0 / st.dpi;
                        if dist_sq(x, y, st.close_center.0, st.close_center.1) <= 10.5 * 10.5 {
                            st.closed = true;
                            action = 1;
                        } else if rect_hit(st.copy_rect, x, y) {
                            let summary = get_detailed_spec_report();
                            let _ = copy_text_to_clipboard(&summary);
                            st.copied_at = Some(Instant::now());
                            st.render();
                            action = 4;
                        } else if rect_hit(st.btn_rect, x, y) {
                            st.closed = true;
                            action = 2;
                        } else if rect_hit(st.bug_rect, x, y) {
                            specs_snapshot = Some(st.specs.clone());
                            action = 5;
                        } else if rect_hit(st.diag_rect, x, y) {
                            specs_snapshot = Some(st.specs.clone());
                            action = 6;
                        } else if rect_hit(st.feat_rect, x, y) {
                            action = 7;
                        } else if rect_hit(st.disc_rect, x, y) {
                            action = 8;
                        } else {
                            action = 3;
                        }
                    }
                }
            });
            match action {
                2 => {
                    WinXAction::System.execute();
                }
                3 => {
                    let _ = ReleaseCapture();
                    let _ = SendMessageW(
                        hwnd,
                        WM_NCLBUTTONDOWN,
                        WPARAM(HTCAPTION as usize),
                        LPARAM(0),
                    );
                }
                5 => {
                    let os_summary = specs_snapshot
                        .as_ref()
                        .map(|s| format!("{} {}", s.os_name, s.os_build))
                        .unwrap_or_default();
                    let url = build_bug_report_url(
                        os_summary.trim(),
                        paths::current_paths().mode_label(),
                    );
                    open_url_in_browser(&url);
                }
                6 => {
                    let title = ABOUT_ST.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().map(|s| s.lang))
                            .unwrap_or_else(|| glass_win_shell::detect_os_lang(""))
                            .t("spot.cmd_diagnostics")
                            .to_string()
                    });
                    if let Some(dest) =
                        pick_export_zip_path(hwnd, "GlassShell-diagnostics.zip", &title)
                    {
                        let specs = specs_snapshot.unwrap_or_else(get_system_specs);
                        let specs_txt = format!(
                            "OS: {} {}\nCPU: {}\nRAM: {}\nGPU: {}\n",
                            specs.os_name,
                            specs.os_build,
                            specs.processor,
                            specs.memory,
                            specs.graphics.join("; ")
                        );
                        let cfg = AppConfig::load_or_create();
                        if export_diagnostics_zip(&cfg, &specs_txt, is_autostart_enabled(), &dest)
                            .is_ok()
                        {
                            reveal_file_in_explorer(&dest);
                        }
                    }
                }
                7 => {
                    open_url_in_browser(GITHUB_FEATURE_REQUEST_URL);
                }
                8 => {
                    open_url_in_browser(GITHUB_DISCUSSIONS_URL);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                ABOUT_ST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.closed = true;
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGED => {
            ABOUT_ST.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        if let Some(ref bd) = st.backdrop {
                            let mut rc = RECT::default();
                            if GetWindowRect(hwnd, &mut rc).is_ok() {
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
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE | WM_DESTROY => {
            ABOUT_ST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Shows the native "About This PC" modal card matching macOS "About This Mac".
pub fn show_about_window(dark_mode: bool, lang: UiLang) {
    let theme = ThemeConfig {
        dark_mode,
        ..ThemeConfig::default()
    };
    show_about_window_themed(&theme, lang);
}

/// Shows the native "About This PC" modal card styled with [`ThemeConfig`] design tokens.
pub fn show_about_window_themed(theme: &ThemeConfig, lang: UiLang) {
    let tokens = DesignTokens::from_theme(theme);
    let dark_mode = tokens.dark;
    if ABOUT_OPEN.swap(true, Ordering::SeqCst) {
        let existing = ABOUT_HWND.load(Ordering::SeqCst);
        if existing != 0 {
            force_foreground_window(HWND(existing as *mut _));
        }
        return;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            ABOUT_HWND.store(0, Ordering::SeqCst);
            ABOUT_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _guard = Guard;

    let specs = get_system_specs();

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        ABOUT_REG.with(|reg| {
            if !*reg.borrow() {
                let app_icon = LoadIconW(hinstance, glass_gfx::APP_ICON_RES_ID).unwrap_or_default();
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(about_wnd_proc),
                    hInstance: hinstance.into(),
                    hIcon: app_icon,
                    hIconSm: app_icon,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellAboutPC"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let w_dip = 436.0_f32;
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("GlassShellAboutPC"),
            w!("About This PC"),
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

        ABOUT_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
        let mon = monitor_from_cursor();
        let dpi = glass_gfx::fit_dpi(mon.dpi, w_dip, 520.0, mon.work_rect);
        let w_px = (w_dip * dpi / 96.0).round() as i32;
        let mut win11_blur = None;
        let mut backdrop = None;
        if tokens.effects.blur_enabled {
            match os_backdrop_tier() {
                OsBackdropTier::Win11RoundedBlur => {
                    if let Ok(mut b) =
                        RoundedBlurBackdrop::new(hwnd, SurfaceRole::ReadingPane.blur_dip())
                    {
                        let win_r = tokens.radii.window.clamp(6.0, R_WINDOW + 8.0);
                        b.set_window_dark(tokens.dark);
                        b.update_pill(0.0, 0.0, w_px as f32, 520.0, win_r * dpi / 96.0);
                        win11_blur = Some(b);
                    }
                }
                OsBackdropTier::Win10ClippedGlass => {
                    backdrop = GlassBackdropWindow::new_with_blur(dark_mode, true);
                }
                OsBackdropTier::BasicFallback => {}
            }
        }

        glass_gfx::cloak_dialog(hwnd, true);
        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, 520, dpi) else {
            let _ = DestroyWindow(hwnd);
            glass_gfx::trim_gpu_memory();
            return;
        };

        let mut st = AboutState {
            win11_blur,
            backdrop,
            surface,
            specs,
            rows: Vec::new(),
            card_rect: D2D_RECT_F::default(),
            tokens,
            lang,
            dpi,
            w: w_dip,
            h: 520.0,
            window_focused: true,
            tracking_mouse: false,
            close_center: (22.0, 22.0),
            tl_group_rect: D2D_RECT_F::default(),
            copy_rect: D2D_RECT_F::default(),
            btn_rect: D2D_RECT_F::default(),
            bug_rect: D2D_RECT_F::default(),
            diag_rect: D2D_RECT_F::default(),
            feat_rect: D2D_RECT_F::default(),
            disc_rect: D2D_RECT_F::default(),
            hover_close: false,
            hover_copy: false,
            hover_btn: false,
            hover_bug: false,
            hover_diag: false,
            hover_feat: false,
            hover_disc: false,
            copied_at: None,
            closed: false,
        };
        st.compute_layout();

        let h_px = (st.h * dpi / 96.0).round() as i32;
        let _ = st.surface.resize(w_px as u32, h_px.max(1) as u32, dpi);

        let margin_px = (12.0 * dpi / 96.0).round() as i32;
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            0,
            0,
            w_px,
            h_px,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterInWorkArea,
            PopupAlignY::UpperFraction(0.42),
        );

        let win_r = st.tokens.radii.window.clamp(6.0, R_WINDOW + 8.0);
        let rad_px = (win_r * dpi / 96.0).round() as i32;
        if let Some(ref mut cb) = st.win11_blur {
            cb.set_window_dark(st.tokens.dark);
            cb.update_pill(0.0, 0.0, w_px as f32, h_px as f32, rad_px as f32);
        }
        if let Some(ref bd) = st.backdrop {
            bd.sync_pair_rounded(
                hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                rad_px,
                SWP_SHOWWINDOW,
                st.tokens.effects.blur_enabled,
            );
        } else {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
        }
        st.render();
        ABOUT_ST.with(|c| *c.borrow_mut() = Some(st));

        let _modal_guard = ActiveModalGuard::register(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);
        fade(hwnd, true);

        let mut msg = MSG::default();
        loop {
            let closed = ABOUT_ST.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.closed))
                    .unwrap_or(true)
            });
            if closed {
                break;
            }
            let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
            if ret.0 == 0 {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            if ret.0 < 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        fade(hwnd, false);
        ABOUT_ST.with(|c| {
            let _ = c.borrow_mut().take();
        });
        let _ = DestroyWindow(hwnd);
        glass_gfx::trim_gpu_memory();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_rows_include_all_hardware_sections_across_languages() {
        let specs = SystemSpecs {
            computer_name: "LAPTOP-MDAKS38G".into(),
            model_line: "Predator PHN16-73".into(),
            is_laptop: true,
            processor: "Intel Core Ultra 9 275HX".into(),
            processor_detail: "24 threads · 3.07 GHz".into(),
            graphics: vec![
                "NVIDIA GeForce RTX 5070 Ti Laptop GPU · 12 GB VRAM".into(),
                "Intel Graphics · Integrated".into(),
            ],
            memory: "16 GB (15.4 GB usable) · 6400 MHz DDR5".into(),
            display: "2560 × 1600".into(),
            os_name: "Windows 11 Home (25H2)".into(),
            os_build: "Build 26300.10251".into(),
        };

        let en = build_about_rows(&specs, UiLang::En);
        assert_eq!(en.len(), 5);
        assert_eq!(en[0].label, "Processor");
        assert_eq!(en[0].lines.len(), 1);
        assert_eq!(en[1].label, "Graphics");
        assert_eq!(en[1].lines[0].0, "NVIDIA GeForce RTX 5070 Ti");
        assert_eq!(en[1].lines[1].0, "Intel Graphics");
        assert_eq!(en[2].label, "Memory");
        assert_eq!(en[2].lines[0].0, "16 GB");
        assert_eq!(en[3].label, "Display");
        assert_eq!(en[4].label, "OS");

        let ru = build_about_rows(&specs, UiLang::Ru);
        assert_eq!(ru[0].label, "Процессор");
        assert_eq!(ru[1].label, "Графика");
        assert_eq!(ru[2].label, "Память");
        assert_eq!(ru[3].label, "Дисплей");
        assert_eq!(ru[4].label, "ОС");
    }
}
