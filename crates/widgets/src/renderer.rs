use crate::pinned_thumb::PinnedLiveStatus;
use crate::settings_modal::note_accent_color;
use crate::state::{
    calendar_nav_rects, clock_bg_timer_badge_rect, clock_timer_edit_rect,
    collect_notification_items, format_ms_stopwatch, format_remaining_duration, format_timer_short,
    is_weekend_col, month_name, parse_note_checklist_line, pin_center_pick_rect, shift_year_month,
    short_weekday_from_iso, weekday_initials, weekday_name_mon0, widget_action_rects_ex,
    widget_settings_gear_rect, CalcRuntimeState, CalendarGrid, ClockRuntimeState, WidgetHitAction,
    CALC_KEYS,
};
use glass_core::{ClockTheme, ClockWidgetMode, UiLang, WidgetInstance, WidgetKind, WidgetSize};
use glass_gfx::{
    color_with_alpha, contrasting_text_on, draw_liquid_glass_card, draw_specular_rim,
    draw_vec_bolt, draw_vec_check, draw_vec_chevron_left, draw_vec_chevron_right, draw_vec_gear,
    draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play, draw_vec_media_prev,
    draw_vec_moon, draw_vec_music_note, draw_vec_refresh, draw_vec_sun, sky_gradient,
    temperature_color, DesignTokens, FontWeight, GfxSurface, IconBitmap, SkyTone, TextAlign,
    WEATHER_BOLT, WEATHER_RAIN, WEATHER_SUN,
};
use glass_win_shell::{
    BatteryDetails, LocalDateTime, MediaTrackInfo, PowerMode, WeatherIconKind, WeatherSnapshot,
};
use std::cell::RefCell;
use std::f32::consts::PI;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};

#[derive(Clone)]
pub struct WidgetFonts {
    gfx_gen: u64,
    ts_q: u16,
    rtl: bool,
    pub hero: IDWriteTextFormat,
    pub hero_center: IDWriteTextFormat,
    pub title: IDWriteTextFormat,
    pub title_center: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub body_center: IDWriteTextFormat,
    pub sub: IDWriteTextFormat,
    pub sub_center: IDWriteTextFormat,
    pub sub_trailing: IDWriteTextFormat,
    pub micro: IDWriteTextFormat,
    pub micro_center: IDWriteTextFormat,
}

thread_local! {
    static WIDGET_FONTS: RefCell<Option<WidgetFonts>> = const { RefCell::new(None) };
}

pub fn clear_widget_font_cache() {
    WIDGET_FONTS.with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut() {
            *g = None;
        }
    });
}

fn acquire_fonts(surface: &GfxSurface, t: &DesignTokens, rtl: bool) -> Option<WidgetFonts> {
    let txt_scale = t.text_scale.clamp(0.85, 1.25);
    let ts_q = (txt_scale * 100.0).round() as u16;
    let gfx_gen = surface.generation();
    WIDGET_FONTS.with(|slot| {
        let Ok(mut g) = slot.try_borrow_mut() else {
            return None;
        };
        let need = g
            .as_ref()
            .map(|f| f.gfx_gen != gfx_gen || f.ts_q != ts_q || f.rtl != rtl)
            .unwrap_or(true);
        if need {
            let fonts = WidgetFonts {
                gfx_gen,
                ts_q,
                rtl,
                hero: surface
                    .create_font_ex(34.0 * txt_scale, FontWeight::Bold, TextAlign::Leading, rtl)
                    .ok()?,
                hero_center: surface
                    .create_font_ex(32.0 * txt_scale, FontWeight::Bold, TextAlign::Center, rtl)
                    .ok()?,
                title: surface
                    .create_font_ex(
                        15.0 * txt_scale,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                title_center: surface
                    .create_font_ex(
                        15.0 * txt_scale,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
                body: surface
                    .create_font_ex(
                        12.5 * txt_scale,
                        FontWeight::Regular,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                body_center: surface
                    .create_font_ex(12.5 * txt_scale, FontWeight::Medium, TextAlign::Center, rtl)
                    .ok()?,
                sub: surface
                    .create_font_ex(
                        11.0 * txt_scale,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                sub_center: surface
                    .create_font_ex(
                        11.0 * txt_scale,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
                sub_trailing: surface
                    .create_font_ex(
                        11.0 * txt_scale,
                        FontWeight::Medium,
                        TextAlign::Trailing,
                        rtl,
                    )
                    .ok()?,
                micro: surface
                    .create_font_ex(
                        9.5 * txt_scale,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                micro_center: surface
                    .create_font_ex(
                        9.5 * txt_scale,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
            };
            *g = Some(fonts);
        }
        g.clone()
    })
}

pub struct WidgetRenderContext<'a> {
    pub instance: &'a WidgetInstance,
    pub width: f32,
    pub height: f32,
    pub opacity: f32,
    pub cal_month_offset: i32,
    pub hovered: bool,
    pub hovered_action: Option<WidgetHitAction>,
    pub dragging: bool,
    pub locked: bool,
    pub lang: UiLang,
    pub tokens: &'a DesignTokens,
    pub now: &'a LocalDateTime,
    pub clock_24h: bool,
    pub clock_state: &'a ClockRuntimeState,
    pub calc_state: &'a CalcRuntimeState,
    pub pin_status: PinnedLiveStatus,
    pub battery: &'a BatteryDetails,
    pub media: Option<&'a MediaTrackInfo>,
    pub weather: Option<&'a WeatherSnapshot>,
    pub weather_city: &'a str,
    pub multi_city_weather: &'a [(String, Option<WeatherSnapshot>)],
    pub photo_bitmap: Option<&'a IconBitmap>,
    pub photo_count: usize,
}

pub fn render_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
) -> windows::core::Result<()> {
    let t = rc.tokens;
    let a = rc.opacity.clamp(0.45, 1.0);
    let rtl = rc.lang.is_rtl();
    let Some(fonts) = acquire_fonts(surface, t, rtl) else {
        return Ok(());
    };
    let radius = rc.instance.size.corner_radius_for(t.radii.scale);
    let full = D2D_RECT_F {
        left: 0.5,
        top: 0.5,
        right: rc.width - 0.5,
        bottom: rc.height - 0.5,
    };
    let eff_kind = rc.instance.active_stack_kind();
    let pin_live =
        rc.instance.kind == WidgetKind::PinnedWindow && rc.pin_status == PinnedLiveStatus::Live;

    let frame = surface.begin_frame_guard();
    unsafe {
        let ctx = &surface.d2d_ctx;
        // Base Liquid Glass card surface (Photos draws edge-to-edge; active PinnedWindow keeps center clear for live DWM thumbnail)
        if pin_live {
            draw_specular_rim(
                surface,
                full,
                radius,
                t,
                if rc.hovered { 0.85 * a } else { 0.55 * a },
            );
        } else {
            draw_liquid_glass_card(surface, full, radius, t, rc.hovered && !rc.locked, false, a);
        }

        match rc.instance.kind {
            WidgetKind::Clock => draw_clock_widget(surface, rc, &fonts, a),
            WidgetKind::Calendar => draw_calendar_widget(surface, rc, &fonts, a),
            WidgetKind::Weather => draw_weather_widget(surface, rc, &fonts, a),
            WidgetKind::Battery => draw_battery_widget(surface, rc, &fonts, a),
            WidgetKind::Notes => draw_notes_widget(surface, rc, &fonts, a, radius),
            WidgetKind::Photos => draw_photos_widget(surface, rc, &fonts, a, radius),
            WidgetKind::Notifications => draw_notifications_widget(surface, rc, &fonts, a),
            WidgetKind::Media => draw_media_widget(surface, rc, &fonts, a),
            WidgetKind::Stack => draw_stack_widget(surface, rc, &fonts, a, radius),
            WidgetKind::Calculator => draw_calculator_widget(surface, rc, &fonts, a),
            WidgetKind::PinnedWindow => draw_pinned_window_widget(surface, rc, &fonts, a, radius),
        }

        // Subtle bottom-right hover resize grip (when unlocked)
        if rc.hovered && !rc.dragging && !rc.locked && !rc.instance.size.is_compact() {
            let grip_c = if rc.hovered_action == Some(WidgetHitAction::ResizeNext) {
                color_with_alpha(t.accent, 0.92 * a)
            } else {
                color_with_alpha(t.text_secondary, 0.42 * a)
            };
            if let Ok(gb) = surface.get_or_create_brush(grip_c) {
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: rc.width - 13.0,
                        y: rc.height - 5.0,
                    },
                    D2D_POINT_2F {
                        x: rc.width - 5.0,
                        y: rc.height - 13.0,
                    },
                    &gb,
                    1.3,
                    None,
                );
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: rc.width - 8.5,
                        y: rc.height - 5.0,
                    },
                    D2D_POINT_2F {
                        x: rc.width - 5.0,
                        y: rc.height - 8.5,
                    },
                    &gb,
                    1.3,
                    None,
                );
            }
        }

        // Universal subtle hover Settings Gear in top-right corner of EVERY widget
        if rc.hovered && !rc.dragging {
            let gr = widget_settings_gear_rect(rc.instance, rc.width);
            let gear_hov = rc.hovered_action == Some(WidgetHitAction::OpenSettings);
            let over_photo = eff_kind == WidgetKind::Photos && rc.photo_bitmap.is_some();
            let pill_col = if over_photo {
                D2D1_COLOR_F {
                    r: 0.08,
                    g: 0.09,
                    b: 0.12,
                    a: if gear_hov { 0.80 * a } else { 0.56 * a },
                }
            } else if gear_hov {
                color_with_alpha(t.surface_hover, 0.96 * a)
            } else {
                color_with_alpha(t.pill_glass_bg, 0.86 * a)
            };
            let g_rad = (gr.bottom - gr.top) * 0.5;
            if let Ok(gb) = surface.get_or_create_brush(pill_col) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: gr,
                        radiusX: g_rad,
                        radiusY: g_rad,
                    },
                    &gb,
                );
            }
            draw_specular_rim(surface, gr, g_rad, t, 0.65 * a);
            let icon_col = if over_photo {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.96 * a,
                }
            } else if gear_hov {
                color_with_alpha(t.text, 0.98 * a)
            } else {
                color_with_alpha(t.text_secondary, 0.92 * a)
            };
            let _ = draw_vec_gear(
                surface,
                (gr.left + gr.right) * 0.5,
                (gr.top + gr.bottom) * 0.5,
                if rc.instance.size.is_compact() {
                    10.5
                } else {
                    12.0
                },
                icon_col,
            );
        }

        // Subtle drag highlight ring when actively repositioning
        if rc.dragging {
            if let Ok(ab) = surface.get_or_create_brush(color_with_alpha(t.accent, 0.85 * a)) {
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 1.5,
                            top: 1.5,
                            right: rc.width - 1.5,
                            bottom: rc.height - 1.5,
                        },
                        radiusX: (radius - 1.0).max(4.0),
                        radiusY: (radius - 1.0).max(4.0),
                    },
                    &ab,
                    2.0,
                    None,
                );
            }
        } else {
            draw_specular_rim(
                surface,
                full,
                radius,
                t,
                if rc.hovered { 0.95 * a } else { 0.72 * a },
            );
        }
    }
    frame.finish_immediate(surface)
}

unsafe fn draw_text_str(
    surface: &GfxSurface,
    text: &str,
    font: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    if let Ok(b) = surface.get_or_create_brush(color) {
        let w: Vec<u16> = text.encode_utf16().collect();
        surface.d2d_ctx.DrawText(
            &w,
            font,
            &rect,
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

unsafe fn draw_pill_btn(
    surface: &GfxSurface,
    r: D2D_RECT_F,
    label: &str,
    font: &IDWriteTextFormat,
    active: bool,
    hovered: bool,
    t: &DesignTokens,
    a: f32,
) {
    let rad = ((r.bottom - r.top) * 0.5).min(12.0);
    let fill = if active {
        color_with_alpha(t.accent, 0.92 * a)
    } else if hovered {
        color_with_alpha(t.surface_hover, 0.95 * a)
    } else {
        color_with_alpha(t.pill_glass_bg, 0.92 * a)
    };
    if let Ok(fb) = surface.get_or_create_brush(fill) {
        surface.d2d_ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: rad,
                radiusY: rad,
            },
            &fb,
        );
    }
    draw_specular_rim(surface, r, rad, t, a * 0.7);
    let txt_c = if active {
        color_with_alpha(contrasting_text_on(t.accent), a)
    } else {
        color_with_alpha(t.text, 0.94 * a)
    };
    draw_text_str(surface, label, font, r, txt_c);
}

/// Draws a smooth circular progress ring using short stroked segments (zero per-frame geometry alloc).
unsafe fn draw_ring_gauge(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    progress: f32,
    track_color: D2D1_COLOR_F,
    fill_color: D2D1_COLOR_F,
) {
    let ctx = &surface.d2d_ctx;
    if let Ok(tb) = surface.get_or_create_brush(track_color) {
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: radius,
                radiusY: radius,
            },
            &tb,
            thickness,
            None,
        );
    }
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.004 {
        return;
    }
    let segs = ((p * 64.0).ceil() as usize).clamp(4, 64);
    let sweep = p * PI * 2.0;
    let start_ang = -PI * 0.5;
    if let Ok(fb) = surface.get_or_create_brush(fill_color) {
        let mut prev = D2D_POINT_2F {
            x: cx + start_ang.cos() * radius,
            y: cy + start_ang.sin() * radius,
        };
        for i in 1..=segs {
            let ang = start_ang + sweep * (i as f32 / segs as f32);
            let cur = D2D_POINT_2F {
                x: cx + ang.cos() * radius,
                y: cy + ang.sin() * radius,
            };
            ctx.DrawLine(prev, cur, &fb, thickness, None);
            prev = cur;
        }
        // Rounded start & end caps for crisp macOS gauge polish
        let cap_r = thickness * 0.48;
        let p0 = D2D_POINT_2F {
            x: cx + start_ang.cos() * radius,
            y: cy + start_ang.sin() * radius,
        };
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: p0,
                radiusX: cap_r,
                radiusY: cap_r,
            },
            &fb,
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: prev,
                radiusX: cap_r,
                radiusY: cap_r,
            },
            &fb,
        );
    }
}

unsafe fn draw_analog_dial(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    radius: f32,
    hour: u16,
    minute: u16,
    second: u16,
    show_seconds: bool,
    clock_theme: ClockTheme,
    t: &DesignTokens,
    a: f32,
) {
    let ctx = &surface.d2d_ctx;
    let (face_c, ring_c, major_c, minor_c, hand_c, sec_c) = match clock_theme {
        ClockTheme::ClassicDark => (
            D2D1_COLOR_F {
                r: 0.08,
                g: 0.09,
                b: 0.11,
                a: 0.92 * a,
            },
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.22 * a,
            },
            D2D1_COLOR_F {
                r: 0.98,
                g: 0.98,
                b: 1.0,
                a: 0.96 * a,
            },
            D2D1_COLOR_F {
                r: 0.72,
                g: 0.74,
                b: 0.80,
                a: 0.65 * a,
            },
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.98 * a,
            },
            D2D1_COLOR_F {
                r: 1.0,
                g: 0.32,
                b: 0.24,
                a: 0.98 * a,
            },
        ),
        ClockTheme::MidnightBlue => (
            D2D1_COLOR_F {
                r: 0.07,
                g: 0.12,
                b: 0.26,
                a: 0.86 * a,
            },
            D2D1_COLOR_F {
                r: 0.48,
                g: 0.74,
                b: 1.0,
                a: 0.42 * a,
            },
            D2D1_COLOR_F {
                r: 0.90,
                g: 0.96,
                b: 1.0,
                a: 0.96 * a,
            },
            D2D1_COLOR_F {
                r: 0.56,
                g: 0.72,
                b: 0.96,
                a: 0.62 * a,
            },
            D2D1_COLOR_F {
                r: 0.96,
                g: 0.98,
                b: 1.0,
                a: 0.98 * a,
            },
            D2D1_COLOR_F {
                r: 0.30,
                g: 0.82,
                b: 1.0,
                a: 0.98 * a,
            },
        ),
        ClockTheme::WarmSunset => (
            D2D1_COLOR_F {
                r: 0.26,
                g: 0.12,
                b: 0.10,
                a: 0.84 * a,
            },
            D2D1_COLOR_F {
                r: 1.0,
                g: 0.72,
                b: 0.42,
                a: 0.46 * a,
            },
            D2D1_COLOR_F {
                r: 1.0,
                g: 0.94,
                b: 0.86,
                a: 0.96 * a,
            },
            D2D1_COLOR_F {
                r: 0.96,
                g: 0.72,
                b: 0.54,
                a: 0.62 * a,
            },
            D2D1_COLOR_F {
                r: 1.0,
                g: 0.96,
                b: 0.90,
                a: 0.98 * a,
            },
            D2D1_COLOR_F {
                r: 1.0,
                g: 0.76,
                b: 0.22,
                a: 0.98 * a,
            },
        ),
        _ => (
            if t.dark {
                D2D1_COLOR_F {
                    r: 0.12,
                    g: 0.13,
                    b: 0.16,
                    a: 0.58 * a,
                }
            } else {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.72 * a,
                }
            },
            color_with_alpha(t.border, 0.75 * a),
            color_with_alpha(t.text, 0.88 * a),
            color_with_alpha(t.muted, 0.55 * a),
            color_with_alpha(t.text, 0.96 * a),
            D2D1_COLOR_F {
                r: 1.0,
                g: 0.58,
                b: 0.12,
                a: 0.96 * a,
            },
        ),
    };
    if let Ok(fb) = surface.get_or_create_brush(face_c) {
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: radius,
                radiusY: radius,
            },
            &fb,
        );
    }
    if let Ok(rb) = surface.get_or_create_brush(ring_c) {
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: radius,
                radiusY: radius,
            },
            &rb,
            1.1,
            None,
        );
    }
    // 12 hour ticks
    if let (Ok(major_b), Ok(minor_b)) = (
        surface.get_or_create_brush(major_c),
        surface.get_or_create_brush(minor_c),
    ) {
        for i in 0..12 {
            let ang = (i as f32) * (PI / 6.0) - PI * 0.5;
            let major = i % 3 == 0;
            let r_out = radius - 3.5;
            let r_in = if major { radius - 9.5 } else { radius - 6.8 };
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx + ang.cos() * r_in,
                    y: cy + ang.sin() * r_in,
                },
                D2D_POINT_2F {
                    x: cx + ang.cos() * r_out,
                    y: cy + ang.sin() * r_out,
                },
                if major { &major_b } else { &minor_b },
                if major { 1.8 } else { 1.1 },
                None,
            );
        }
    }
    // Hands
    let h_ang = (((hour % 12) as f32 + minute as f32 / 60.0) / 12.0) * PI * 2.0 - PI * 0.5;
    let m_ang = ((minute as f32 + second as f32 / 60.0) / 60.0) * PI * 2.0 - PI * 0.5;
    let s_ang = (second as f32 / 60.0) * PI * 2.0 - PI * 0.5;
    if let Ok(hb) = surface.get_or_create_brush(hand_c) {
        ctx.DrawLine(
            D2D_POINT_2F { x: cx, y: cy },
            D2D_POINT_2F {
                x: cx + h_ang.cos() * (radius * 0.52),
                y: cy + h_ang.sin() * (radius * 0.52),
            },
            &hb,
            2.8,
            None,
        );
        ctx.DrawLine(
            D2D_POINT_2F { x: cx, y: cy },
            D2D_POINT_2F {
                x: cx + m_ang.cos() * (radius * 0.74),
                y: cy + m_ang.sin() * (radius * 0.74),
            },
            &hb,
            2.0,
            None,
        );
    }
    if show_seconds {
        if let Ok(sb) = surface.get_or_create_brush(sec_c) {
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx - s_ang.cos() * (radius * 0.16),
                    y: cy - s_ang.sin() * (radius * 0.16),
                },
                D2D_POINT_2F {
                    x: cx + s_ang.cos() * (radius * 0.80),
                    y: cy + s_ang.sin() * (radius * 0.80),
                },
                &sb,
                1.25,
                None,
            );
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 3.0,
                    radiusY: 3.0,
                },
                &sb,
            );
        }
    } else if let Ok(hb) = surface.get_or_create_brush(hand_c) {
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: 2.8,
                radiusY: 2.8,
            },
            &hb,
        );
    }
}

// =========================================================================
// 1. CLOCK WIDGET (Clock / Timer / Stopwatch across all 6 sizes & 5 themes)
// =========================================================================
unsafe fn draw_clock_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
) {
    let t = rc.tokens;
    let w = rc.width;
    let h = rc.height;
    let pad = if rc.instance.size.is_compact() {
        10.0
    } else {
        14.0
    };
    let text_c = color_with_alpha(t.text, 0.98 * a);
    let sec_c = color_with_alpha(t.text_secondary, 0.90 * a);
    let track_c = color_with_alpha(t.surface_idle, 0.9 * a);
    let accent_c = color_with_alpha(t.accent, a);
    let actions = widget_action_rects_ex(rc.instance, w, h, rc.hovered);
    let use_24h = rc.instance.clock_24h_override.unwrap_or(rc.clock_24h);
    let show_sec = rc.instance.clock_show_seconds;
    let theme = rc.instance.clock_theme;

    // Format digital time
    let time_str = if use_24h {
        if show_sec {
            format!(
                "{:02}:{:02}:{:02}",
                rc.now.hour, rc.now.minute, rc.now.second
            )
        } else {
            format!("{:02}:{:02}", rc.now.hour, rc.now.minute)
        }
    } else {
        let h12 = match rc.now.hour % 12 {
            0 => 12,
            v => v,
        };
        if show_sec {
            format!("{h12}:{:02}:{:02}", rc.now.minute, rc.now.second)
        } else {
            format!("{h12}:{:02}", rc.now.minute)
        }
    };
    let ampm = if use_24h {
        ""
    } else if rc.now.hour >= 12 {
        "PM"
    } else {
        "AM"
    };
    let full_time = format!("{time_str} {ampm}").trim().to_string();

    if rc.instance.size.is_compact() {
        // Mini 1×1: clean centered mode display + hover-only bottom mode switcher pill
        match rc.instance.clock_mode {
            ClockWidgetMode::Clock => {
                if theme == ClockTheme::MinimalDigital {
                    let hm = if use_24h {
                        format!("{:02}:{:02}", rc.now.hour, rc.now.minute)
                    } else {
                        let h12 = match rc.now.hour % 12 {
                            0 => 12,
                            v => v,
                        };
                        format!("{h12}:{:02}", rc.now.minute)
                    };
                    draw_text_str(
                        surface,
                        &hm,
                        &fonts.title_center,
                        D2D_RECT_F {
                            left: 6.0,
                            top: h * 0.5 - 18.0,
                            right: w - 6.0,
                            bottom: h * 0.5 + 8.0,
                        },
                        text_c,
                    );
                    if show_sec {
                        draw_text_str(
                            surface,
                            &format!(":{:02}", rc.now.second),
                            &fonts.sub_center,
                            D2D_RECT_F {
                                left: 6.0,
                                top: h * 0.5 + 8.0,
                                right: w - 6.0,
                                bottom: h * 0.5 + 26.0,
                            },
                            accent_c,
                        );
                    }
                } else {
                    draw_analog_dial(
                        surface,
                        w * 0.5,
                        if rc.hovered { h * 0.41 } else { h * 0.5 },
                        if rc.hovered { 30.0 } else { 38.0 },
                        rc.now.hour,
                        rc.now.minute,
                        rc.now.second,
                        show_sec,
                        theme,
                        t,
                        a,
                    );
                }
            }
            ClockWidgetMode::Timer => {
                draw_ring_gauge(
                    surface,
                    w * 0.5,
                    h * 0.46,
                    29.0,
                    4.0,
                    rc.clock_state.timer_progress(),
                    track_c,
                    if rc.clock_state.timer_finished {
                        color_with_alpha(t.danger, a)
                    } else {
                        accent_c
                    },
                );
                draw_text_str(
                    surface,
                    &rc.clock_state.format_timer(),
                    &fonts.title_center,
                    D2D_RECT_F {
                        left: 6.0,
                        top: h * 0.46 - 12.0,
                        right: w - 6.0,
                        bottom: h * 0.46 + 12.0,
                    },
                    text_c,
                );
            }
            ClockWidgetMode::Stopwatch => {
                draw_ring_gauge(
                    surface,
                    w * 0.5,
                    h * 0.46,
                    29.0,
                    4.0,
                    ((rc.clock_state.sw_elapsed_ms % 60_000) as f32) / 60_000.0,
                    track_c,
                    accent_c,
                );
                draw_text_str(
                    surface,
                    &rc.clock_state.format_stopwatch(),
                    &fonts.sub_center,
                    D2D_RECT_F {
                        left: 6.0,
                        top: h * 0.46 - 10.0,
                        right: w - 6.0,
                        bottom: h * 0.46 + 10.0,
                    },
                    text_c,
                );
            }
        }
        // Hover-only mode switcher pill at bottom of Mini widget
        if rc.hovered {
            if let Some((_, mr)) = actions
                .iter()
                .find(|(act, _)| matches!(act, WidgetHitAction::ClockMode(_)))
            {
                let lbl = match rc.instance.clock_mode {
                    ClockWidgetMode::Clock => rc.lang.t("widgets.clock_tab_timer"),
                    ClockWidgetMode::Timer => rc.lang.t("widgets.clock_tab_sw"),
                    ClockWidgetMode::Stopwatch => rc.lang.t("widgets.clock_tab_clock"),
                };
                draw_pill_btn(
                    surface,
                    *mr,
                    lbl,
                    &fonts.micro_center,
                    false,
                    matches!(rc.hovered_action, Some(WidgetHitAction::ClockMode(_))),
                    t,
                    a,
                );
            }
        }
        return;
    }

    // Content area: when at rest in Clock mode, use the entire card height cleanly;
    // when hovered (or in Timer/Stopwatch), keep room for hover mode tabs at top!
    let content_top = if rc.instance.clock_mode == ClockWidgetMode::Clock && !rc.hovered {
        pad
    } else {
        pad + 28.0
    };
    match rc.instance.clock_mode {
        ClockWidgetMode::Clock => {
            let date_str = format!(
                "{}, {} {}",
                weekday_name_mon0(
                    crate::state::weekday_mon0(
                        rc.now.year as i32,
                        rc.now.month as u32,
                        rc.now.day as u32
                    ),
                    rc.lang
                ),
                rc.now.day,
                month_name(rc.now.month as u32, rc.lang)
            );
            if theme == ClockTheme::MinimalDigital {
                // Clean macOS Standby / Lock Screen typographic clock face
                let cy = (content_top + h - pad) * 0.5;
                let hm_only = if use_24h {
                    format!("{:02}:{:02}", rc.now.hour, rc.now.minute)
                } else {
                    let h12 = match rc.now.hour % 12 {
                        0 => 12,
                        v => v,
                    };
                    format!("{h12}:{:02}", rc.now.minute)
                };
                draw_text_str(
                    surface,
                    &hm_only,
                    &fonts.hero_center,
                    D2D_RECT_F {
                        left: pad,
                        top: cy - 30.0,
                        right: w - pad,
                        bottom: cy + 14.0,
                    },
                    text_c,
                );
                let sub_line = if show_sec {
                    if ampm.is_empty() {
                        format!(":{:02}  ·  {date_str}", rc.now.second)
                    } else {
                        format!(":{:02} {ampm}  ·  {date_str}", rc.now.second)
                    }
                } else if ampm.is_empty() {
                    date_str
                } else {
                    format!("{ampm}  ·  {date_str}")
                };
                draw_text_str(
                    surface,
                    &sub_line,
                    &fonts.sub_center,
                    D2D_RECT_F {
                        left: pad,
                        top: cy + 16.0,
                        right: w - pad,
                        bottom: cy + 38.0,
                    },
                    sec_c,
                );
            } else {
                match rc.instance.size {
                    WidgetSize::Small => {
                        let dial_r = if rc.hovered { 42.0 } else { 52.0 };
                        let dial_cy = if rc.hovered {
                            content_top + 48.0
                        } else {
                            h * 0.43
                        };
                        draw_analog_dial(
                            surface,
                            w * 0.5,
                            dial_cy,
                            dial_r,
                            rc.now.hour,
                            rc.now.minute,
                            rc.now.second,
                            show_sec,
                            theme,
                            t,
                            a,
                        );
                        draw_text_str(
                            surface,
                            &full_time,
                            &fonts.sub_center,
                            D2D_RECT_F {
                                left: pad,
                                top: h - pad - 20.0,
                                right: w - pad,
                                bottom: h - pad + 2.0,
                            },
                            text_c,
                        );
                    }
                    WidgetSize::MediumHorizontal => {
                        let dial_r = 56.0;
                        let dial_cx = pad + dial_r + 10.0;
                        let dial_cy = (content_top + h - pad) * 0.5;
                        draw_analog_dial(
                            surface,
                            dial_cx,
                            dial_cy,
                            dial_r,
                            rc.now.hour,
                            rc.now.minute,
                            rc.now.second,
                            show_sec,
                            theme,
                            t,
                            a,
                        );
                        let rx = dial_cx + dial_r + 18.0;
                        draw_text_str(
                            surface,
                            &full_time,
                            &fonts.hero,
                            D2D_RECT_F {
                                left: rx,
                                top: dial_cy - 34.0,
                                right: w - pad,
                                bottom: dial_cy + 12.0,
                            },
                            text_c,
                        );
                        draw_text_str(
                            surface,
                            &date_str,
                            &fonts.body,
                            D2D_RECT_F {
                                left: rx,
                                top: dial_cy + 14.0,
                                right: w - pad,
                                bottom: dial_cy + 38.0,
                            },
                            sec_c,
                        );
                    }
                    WidgetSize::MediumVertical => {
                        draw_analog_dial(
                            surface,
                            w * 0.5,
                            content_top + 78.0,
                            64.0,
                            rc.now.hour,
                            rc.now.minute,
                            rc.now.second,
                            show_sec,
                            theme,
                            t,
                            a,
                        );
                        draw_text_str(
                            surface,
                            &full_time,
                            &fonts.title_center,
                            D2D_RECT_F {
                                left: pad,
                                top: content_top + 162.0,
                                right: w - pad,
                                bottom: content_top + 196.0,
                            },
                            text_c,
                        );
                        draw_text_str(
                            surface,
                            &date_str,
                            &fonts.sub_center,
                            D2D_RECT_F {
                                left: pad,
                                top: content_top + 202.0,
                                right: w - pad,
                                bottom: content_top + 228.0,
                            },
                            sec_c,
                        );
                    }
                    _ => {
                        // Large & ExtraLarge
                        let dial_r = 94.0;
                        let dial_cx = pad + dial_r + 18.0;
                        let dial_cy = (content_top + h - pad) * 0.5;
                        draw_analog_dial(
                            surface,
                            dial_cx,
                            dial_cy,
                            dial_r,
                            rc.now.hour,
                            rc.now.minute,
                            rc.now.second,
                            show_sec,
                            theme,
                            t,
                            a,
                        );
                        let rx = dial_cx + dial_r + 22.0;
                        draw_text_str(
                            surface,
                            &full_time,
                            &fonts.hero,
                            D2D_RECT_F {
                                left: rx,
                                top: dial_cy - 42.0,
                                right: w - pad,
                                bottom: dial_cy + 6.0,
                            },
                            text_c,
                        );
                        draw_text_str(
                            surface,
                            &date_str,
                            &fonts.title,
                            D2D_RECT_F {
                                left: rx,
                                top: dial_cy + 12.0,
                                right: w - pad,
                                bottom: dial_cy + 38.0,
                            },
                            sec_c,
                        );
                    }
                }
            }
        }
        ClockWidgetMode::Timer => {
            let bottom_area = if rc.instance.size.is_wide() || rc.instance.size.is_tall() {
                h - pad - 64.0
            } else {
                h - pad - 34.0
            };
            let avail_h = (bottom_area - content_top).max(40.0);
            let ring_r = (avail_h * 0.44)
                .min((w - pad * 2.0) * 0.36)
                .clamp(26.0, 82.0);
            let ring_cx = if rc.instance.size == WidgetSize::MediumHorizontal {
                pad + ring_r + 18.0
            } else {
                w * 0.5
            };
            let ring_cy = content_top + avail_h * 0.5;
            let ring_col = if rc.clock_state.timer_finished {
                color_with_alpha(t.danger, a)
            } else {
                accent_c
            };
            draw_ring_gauge(
                surface,
                ring_cx,
                ring_cy,
                ring_r,
                if ring_r > 48.0 { 7.0 } else { 5.0 },
                rc.clock_state.timer_progress(),
                track_c,
                ring_col,
            );
            let time_txt = rc.clock_state.format_timer();
            let edit_hovered = rc.hovered_action == Some(WidgetHitAction::TimerEditCustom);
            if let Some(edit_r) = clock_timer_edit_rect(rc.instance, w, h) {
                if edit_hovered {
                    let h_bg = color_with_alpha(t.surface_hover, 0.88 * a);
                    if let Ok(hb) = surface.get_or_create_brush(h_bg) {
                        surface.d2d_ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: edit_r,
                                radiusX: 10.0,
                                radiusY: 10.0,
                            },
                            &hb,
                        );
                    }
                    draw_specular_rim(surface, edit_r, 10.0, t, 0.72 * a);
                }
            }
            if rc.instance.size == WidgetSize::MediumHorizontal {
                draw_text_str(
                    surface,
                    &time_txt,
                    &fonts.hero,
                    D2D_RECT_F {
                        left: ring_cx + ring_r + 22.0,
                        top: ring_cy - 22.0,
                        right: w - pad,
                        bottom: ring_cy + 22.0,
                    },
                    text_c,
                );
                if rc.hovered && !rc.clock_state.timer_running {
                    draw_text_str(
                        surface,
                        rc.lang.t("widgets.timer_click_to_edit"),
                        &fonts.micro,
                        D2D_RECT_F {
                            left: ring_cx + ring_r + 22.0,
                            top: ring_cy + 18.0,
                            right: w - pad,
                            bottom: ring_cy + 34.0,
                        },
                        sec_c,
                    );
                }
            } else {
                draw_text_str(
                    surface,
                    &time_txt,
                    if ring_r > 52.0 {
                        &fonts.hero_center
                    } else {
                        &fonts.title_center
                    },
                    D2D_RECT_F {
                        left: ring_cx - ring_r + 4.0,
                        top: ring_cy - 18.0,
                        right: ring_cx + ring_r - 4.0,
                        bottom: ring_cy + 18.0,
                    },
                    text_c,
                );
                if rc.hovered && !rc.clock_state.timer_running && ring_r >= 50.0 {
                    draw_text_str(
                        surface,
                        rc.lang.t("widgets.timer_custom"),
                        &fonts.micro_center,
                        D2D_RECT_F {
                            left: ring_cx - ring_r + 8.0,
                            top: ring_cy + 16.0,
                            right: ring_cx + ring_r - 8.0,
                            bottom: ring_cy + 32.0,
                        },
                        color_with_alpha(t.accent, 0.92 * a),
                    );
                }
            }
            let standard_presets = [60u32, 300, 600, 1500];
            let is_custom_duration = !standard_presets.contains(&rc.clock_state.timer_total_secs);
            let edit_center_r = clock_timer_edit_rect(rc.instance, w, h);
            for (act, r) in &actions {
                match *act {
                    WidgetHitAction::TimerToggle => {
                        let lbl = if rc.clock_state.timer_running {
                            rc.lang.t("widgets.clock_pause")
                        } else {
                            rc.lang.t("widgets.clock_start")
                        };
                        draw_pill_btn(
                            surface,
                            *r,
                            lbl,
                            &fonts.sub_center,
                            true,
                            rc.hovered_action == Some(*act),
                            t,
                            a,
                        );
                    }
                    WidgetHitAction::TimerReset => {
                        draw_pill_btn(
                            surface,
                            *r,
                            rc.lang.t("common.reset"),
                            &fonts.sub_center,
                            false,
                            rc.hovered_action == Some(*act),
                            t,
                            a,
                        );
                    }
                    WidgetHitAction::TimerPreset(secs) => {
                        let lbl = format!("{}m", secs / 60);
                        draw_pill_btn(
                            surface,
                            *r,
                            &lbl,
                            &fonts.micro_center,
                            rc.clock_state.timer_total_secs == secs,
                            rc.hovered_action == Some(*act),
                            t,
                            a,
                        );
                    }
                    WidgetHitAction::TimerEditCustom => {
                        // Only render as a preset-row pill (skip the transparent central readout rect)
                        let is_center_rect = edit_center_r
                            .map(|cr| {
                                (cr.top - r.top).abs() < 1.0 && (cr.left - r.left).abs() < 1.0
                            })
                            .unwrap_or(false);
                        if !is_center_rect {
                            let lbl = if is_custom_duration {
                                format_timer_short(rc.clock_state.timer_total_secs, rc.lang)
                            } else {
                                rc.lang.t("widgets.timer_custom").to_string()
                            };
                            draw_pill_btn(
                                surface,
                                *r,
                                &lbl,
                                &fonts.micro_center,
                                is_custom_duration,
                                edit_hovered,
                                t,
                                a,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        ClockWidgetMode::Stopwatch => {
            let bottom_area = h - pad - 36.0;
            let sw_txt = rc.clock_state.format_stopwatch();
            if rc.instance.size == WidgetSize::Small {
                let cy = (content_top + bottom_area) * 0.5;
                draw_ring_gauge(
                    surface,
                    w * 0.5,
                    cy,
                    36.0,
                    5.0,
                    ((rc.clock_state.sw_elapsed_ms % 60_000) as f32) / 60_000.0,
                    track_c,
                    accent_c,
                );
                draw_text_str(
                    surface,
                    &sw_txt,
                    &fonts.title_center,
                    D2D_RECT_F {
                        left: pad,
                        top: cy - 12.0,
                        right: w - pad,
                        bottom: cy + 12.0,
                    },
                    text_c,
                );
            } else {
                draw_text_str(
                    surface,
                    &sw_txt,
                    &fonts.hero_center,
                    D2D_RECT_F {
                        left: pad,
                        top: content_top + 4.0,
                        right: w - pad,
                        bottom: content_top + 48.0,
                    },
                    text_c,
                );
                // Lap rows in larger sizes
                let mut ly = content_top + 54.0;
                let max_laps = ((bottom_area - ly) / 22.0).floor().max(0.0) as usize;
                for (idx, &lap_ms) in rc.clock_state.sw_laps_ms.iter().take(max_laps).enumerate() {
                    let lap_num = rc.clock_state.sw_laps_ms.len() - idx;
                    let row_r = D2D_RECT_F {
                        left: pad,
                        top: ly,
                        right: w - pad,
                        bottom: ly + 19.0,
                    };
                    draw_text_str(
                        surface,
                        &format!("{} #{lap_num}", rc.lang.t("widgets.clock_lap")),
                        &fonts.sub,
                        row_r,
                        sec_c,
                    );
                    draw_text_str(
                        surface,
                        &format_ms_stopwatch(lap_ms),
                        &fonts.sub_trailing,
                        row_r,
                        text_c,
                    );
                    ly += 22.0;
                }
            }
            for (act, r) in &actions {
                match *act {
                    WidgetHitAction::StopwatchToggle => {
                        let lbl = if rc.clock_state.sw_running {
                            rc.lang.t("widgets.clock_pause")
                        } else {
                            rc.lang.t("widgets.clock_start")
                        };
                        draw_pill_btn(
                            surface,
                            *r,
                            lbl,
                            &fonts.micro_center,
                            true,
                            rc.hovered_action == Some(*act),
                            t,
                            a,
                        );
                    }
                    WidgetHitAction::StopwatchLap => {
                        draw_pill_btn(
                            surface,
                            *r,
                            rc.lang.t("widgets.clock_lap"),
                            &fonts.micro_center,
                            false,
                            rc.hovered_action == Some(*act),
                            t,
                            a,
                        );
                    }
                    WidgetHitAction::StopwatchReset => {
                        draw_pill_btn(
                            surface,
                            *r,
                            rc.lang.t("common.reset"),
                            &fonts.micro_center,
                            false,
                            rc.hovered_action == Some(*act),
                            t,
                            a,
                        );
                    }
                    _ => {}
                }
            }
        }
    }

    // Background Timer live pill when running (or finished) while viewing Clock or Stopwatch
    if rc.instance.clock_mode != ClockWidgetMode::Timer
        && (rc.clock_state.timer_running || rc.clock_state.timer_finished)
    {
        if let Some(br) = clock_bg_timer_badge_rect(rc.instance, w, h) {
            let rad = (br.bottom - br.top) * 0.5;
            let bg_col = if rc.clock_state.timer_finished {
                color_with_alpha(t.danger, 0.90 * a)
            } else {
                color_with_alpha(t.accent, 0.88 * a)
            };
            if let Ok(bb) = surface.get_or_create_brush(bg_col) {
                surface.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: br,
                        radiusX: rad,
                        radiusY: rad,
                    },
                    &bb,
                );
            }
            draw_specular_rim(surface, br, rad, t, 0.65 * a);
            let txt_col = if rc.clock_state.timer_finished {
                color_with_alpha(contrasting_text_on(t.danger), a)
            } else {
                color_with_alpha(contrasting_text_on(t.accent), a)
            };
            let badge_txt = format!("⏱ {}", rc.clock_state.format_timer());
            draw_text_str(surface, &badge_txt, &fonts.micro_center, br, txt_col);
        }
    }

    // Hover-only floating mode switcher capsule (Clock | Timer | Watch) with frosted track for legibility
    if rc.hovered {
        let mode_rects: Vec<(ClockWidgetMode, D2D_RECT_F)> = actions
            .iter()
            .filter_map(|(act, r)| match *act {
                WidgetHitAction::ClockMode(m) => Some((m, *r)),
                _ => None,
            })
            .collect();
        if let (Some(first), Some(last)) = (mode_rects.first(), mode_rects.last()) {
            let track = D2D_RECT_F {
                left: first.1.left - 2.0,
                top: first.1.top - 2.0,
                right: last.1.right + 2.0,
                bottom: last.1.bottom + 2.0,
            };
            let track_r = (track.bottom - track.top) * 0.5;
            let track_bg = if t.dark {
                D2D1_COLOR_F {
                    r: 0.06,
                    g: 0.07,
                    b: 0.10,
                    a: 0.62 * a,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.96,
                    g: 0.97,
                    b: 0.99,
                    a: 0.72 * a,
                }
            };
            if let Ok(tb) = surface.get_or_create_brush(track_bg) {
                surface.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: track,
                        radiusX: track_r,
                        radiusY: track_r,
                    },
                    &tb,
                );
            }
            draw_specular_rim(surface, track, track_r, t, 0.55 * a);
        }
        for (m, r) in mode_rects {
            let lbl = match m {
                ClockWidgetMode::Clock => rc.lang.t("widgets.clock_tab_clock"),
                ClockWidgetMode::Timer => rc.lang.t("widgets.clock_tab_timer"),
                ClockWidgetMode::Stopwatch => rc.lang.t("widgets.clock_tab_sw"),
            };
            let active = rc.instance.clock_mode == m;
            let hov = rc.hovered_action == Some(WidgetHitAction::ClockMode(m));
            let rad = (r.bottom - r.top) * 0.5;
            if active || hov {
                let fill = if active {
                    color_with_alpha(t.accent, 0.94 * a)
                } else {
                    color_with_alpha(t.surface_hover, 0.85 * a)
                };
                if let Ok(fb) = surface.get_or_create_brush(fill) {
                    surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: r,
                            radiusX: rad,
                            radiusY: rad,
                        },
                        &fb,
                    );
                }
            }
            let txt_c = if active {
                color_with_alpha(contrasting_text_on(t.accent), a)
            } else {
                color_with_alpha(t.text, 0.94 * a)
            };
            draw_text_str(surface, lbl, &fonts.micro_center, r, txt_c);
        }
    }
}

// =========================================================================
// 2. CALENDAR WIDGET (All 6 sizes, macOS 27 month grid + today ring)
// =========================================================================
unsafe fn draw_calendar_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
) {
    let t = rc.tokens;
    let w = rc.width;
    let h = rc.height;
    let sunday_first = rc.instance.calendar_sunday_first;
    let hi_weekends = rc.instance.calendar_highlight_weekends;
    let (view_y, view_m) =
        shift_year_month(rc.now.year as i32, rc.now.month as u32, rc.cal_month_offset);
    let highlight_today = rc.cal_month_offset == 0;
    let grid = CalendarGrid::new_with_start(
        view_y,
        view_m,
        if highlight_today {
            Some(rc.now.day as u32)
        } else {
            None
        },
        sunday_first,
    );
    let m_name = month_name(grid.month, rc.lang);
    let today_wd = weekday_name_mon0(
        crate::state::weekday_mon0(rc.now.year as i32, rc.now.month as u32, rc.now.day as u32),
        rc.lang,
    );
    let text_c = color_with_alpha(t.text, 0.98 * a);
    let sec_c = color_with_alpha(t.text_secondary, 0.86 * a);
    let red_c = D2D1_COLOR_F {
        r: 1.0,
        g: 0.30,
        b: 0.28,
        a: 0.96 * a,
    };

    if rc.instance.size.is_compact() {
        // Mini 1×1: Apple icon-style day card
        draw_text_str(
            surface,
            &today_wd.to_uppercase(),
            &fonts.micro_center,
            D2D_RECT_F {
                left: 8.0,
                top: 12.0,
                right: w - 8.0,
                bottom: 28.0,
            },
            red_c,
        );
        draw_text_str(
            surface,
            &rc.now.day.to_string(),
            &fonts.hero_center,
            D2D_RECT_F {
                left: 8.0,
                top: 30.0,
                right: w - 8.0,
                bottom: 78.0,
            },
            text_c,
        );
        draw_text_str(
            surface,
            &m_name,
            &fonts.sub_center,
            D2D_RECT_F {
                left: 8.0,
                top: 80.0,
                right: w - 8.0,
                bottom: h - 10.0,
            },
            sec_c,
        );
        return;
    }

    let pad = 14.0;
    let draw_nav_header = |title_text: &str, large_font: bool| {
        let (prev_r, today_r, next_r) = calendar_nav_rects(rc.instance, w, rc.hovered);
        if rc.hovered {
            for (act, r, is_prev) in [
                (WidgetHitAction::CalendarPrevMonth, prev_r, true),
                (WidgetHitAction::CalendarNextMonth, next_r, false),
            ] {
                let hov = rc.hovered_action == Some(act);
                let pill_c = if hov {
                    color_with_alpha(t.surface_hover, 0.94 * a)
                } else {
                    color_with_alpha(t.pill_glass_bg, 0.72 * a)
                };
                let rad = (r.bottom - r.top) * 0.5;
                if let Ok(pb) = surface.get_or_create_brush(pill_c) {
                    surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: r,
                            radiusX: rad,
                            radiusY: rad,
                        },
                        &pb,
                    );
                }
                let cx = (r.left + r.right) * 0.5;
                let cy = (r.top + r.bottom) * 0.5;
                let fg = if hov { text_c } else { sec_c };
                if is_prev {
                    let _ = draw_vec_chevron_left(surface, cx, cy, 8.5, fg);
                } else {
                    let _ = draw_vec_chevron_right(surface, cx, cy, 8.5, fg);
                }
            }
            if rc.cal_month_offset != 0 || rc.hovered_action == Some(WidgetHitAction::CalendarToday)
            {
                let bg = if rc.hovered_action == Some(WidgetHitAction::CalendarToday) {
                    color_with_alpha(t.accent_soft, 0.90 * a)
                } else {
                    color_with_alpha(t.pill_glass_bg, 0.55 * a)
                };
                if let Ok(tb) = surface.get_or_create_brush(bg) {
                    surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: today_r,
                            radiusX: 7.0,
                            radiusY: 7.0,
                        },
                        &tb,
                    );
                }
            }
            draw_text_str(
                surface,
                title_text,
                if large_font {
                    &fonts.sub_center
                } else {
                    &fonts.micro_center
                },
                today_r,
                if rc.cal_month_offset != 0 {
                    color_with_alpha(t.accent, 0.98 * a)
                } else {
                    red_c
                },
            );
        } else {
            draw_text_str(
                surface,
                title_text,
                if large_font {
                    &fonts.title
                } else {
                    &fonts.micro
                },
                D2D_RECT_F {
                    left: prev_r.left,
                    top: prev_r.top + 1.0,
                    right: next_r.right,
                    bottom: prev_r.bottom + 2.0,
                },
                if rc.cal_month_offset != 0 {
                    color_with_alpha(t.accent, 0.95 * a)
                } else {
                    red_c
                },
            );
        }
    };

    let draw_month_grid = |area: D2D_RECT_F, large: bool| {
        let initials = weekday_initials(rc.lang, sunday_first);
        let col_w = (area.right - area.left) / 7.0;
        let hdr_h = if large { 22.0 } else { 16.0 };
        for (c, init) in initials.iter().enumerate() {
            let col_c = if hi_weekends && is_weekend_col(c, sunday_first) {
                sec_c
            } else {
                color_with_alpha(t.muted, 0.9 * a)
            };
            draw_text_str(
                surface,
                init,
                if large {
                    &fonts.sub_center
                } else {
                    &fonts.micro_center
                },
                D2D_RECT_F {
                    left: area.left + c as f32 * col_w,
                    top: area.top,
                    right: area.left + (c + 1) as f32 * col_w,
                    bottom: area.top + hdr_h,
                },
                col_c,
            );
        }
        let rows_top = area.top + hdr_h + 2.0;
        let row_h = ((area.bottom - rows_top) / grid.used_rows as f32).max(16.0);
        for row in 0..grid.used_rows {
            for col in 0..7 {
                if let Some(day) = grid.cells[row * 7 + col] {
                    let cx = area.left + (col as f32 + 0.5) * col_w;
                    let cy = rows_top + (row as f32 + 0.5) * row_h;
                    let cell_r = D2D_RECT_F {
                        left: area.left + col as f32 * col_w,
                        top: rows_top + row as f32 * row_h,
                        right: area.left + (col + 1) as f32 * col_w,
                        bottom: rows_top + (row + 1) as f32 * row_h,
                    };
                    let is_today = grid.today == Some(day);
                    if is_today {
                        let rad = (col_w.min(row_h) * 0.44).clamp(7.5, 16.0);
                        if let Ok(rb) = surface.get_or_create_brush(red_c) {
                            surface.d2d_ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: cx, y: cy },
                                    radiusX: rad,
                                    radiusY: rad,
                                },
                                &rb,
                            );
                        }
                    }
                    let txt_c = if is_today {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.99 * a,
                        }
                    } else if hi_weekends && is_weekend_col(col, sunday_first) {
                        sec_c
                    } else {
                        text_c
                    };
                    draw_text_str(
                        surface,
                        &day.to_string(),
                        if large {
                            &fonts.body_center
                        } else {
                            &fonts.micro_center
                        },
                        cell_r,
                        txt_c,
                    );
                }
            }
        }
    };

    match rc.instance.size {
        WidgetSize::Small => {
            draw_nav_header(&format!("{} {}", m_name.to_uppercase(), grid.year), false);
            draw_month_grid(
                D2D_RECT_F {
                    left: pad - 2.0,
                    top: pad + 18.0,
                    right: w - pad + 2.0,
                    bottom: h - pad + 2.0,
                },
                false,
            );
        }
        WidgetSize::MediumHorizontal => {
            let left_w = 132.0;
            draw_text_str(
                surface,
                &today_wd.to_uppercase(),
                &fonts.sub,
                D2D_RECT_F {
                    left: pad,
                    top: pad,
                    right: pad + left_w,
                    bottom: pad + 18.0,
                },
                red_c,
            );
            draw_text_str(
                surface,
                &rc.now.day.to_string(),
                &fonts.hero,
                D2D_RECT_F {
                    left: pad,
                    top: pad + 22.0,
                    right: pad + left_w,
                    bottom: pad + 72.0,
                },
                text_c,
            );
            draw_text_str(
                surface,
                &format!("{m_name} {}", grid.year),
                &fonts.body,
                D2D_RECT_F {
                    left: pad,
                    top: h - pad - 22.0,
                    right: pad + left_w,
                    bottom: h - pad,
                },
                sec_c,
            );
            draw_nav_header(&format!("{} {}", m_name.to_uppercase(), grid.year), false);
            draw_month_grid(
                D2D_RECT_F {
                    left: pad + left_w + 6.0,
                    top: pad + 18.0,
                    right: w - pad + 2.0,
                    bottom: h - pad + 2.0,
                },
                false,
            );
        }
        WidgetSize::MediumVertical => {
            draw_nav_header(&format!("{} {}", m_name.to_uppercase(), grid.year), false);
            draw_text_str(
                surface,
                &today_wd.to_uppercase(),
                &fonts.micro,
                D2D_RECT_F {
                    left: pad,
                    top: pad + 20.0,
                    right: w - pad,
                    bottom: pad + 34.0,
                },
                sec_c,
            );
            draw_text_str(
                surface,
                &rc.now.day.to_string(),
                &fonts.hero,
                D2D_RECT_F {
                    left: pad,
                    top: pad + 34.0,
                    right: w - pad,
                    bottom: pad + 80.0,
                },
                text_c,
            );
            draw_month_grid(
                D2D_RECT_F {
                    left: pad - 2.0,
                    top: pad + 88.0,
                    right: w - pad + 2.0,
                    bottom: h - pad - 42.0,
                },
                false,
            );
            // Bottom minimal day progress badge
            let pill_r = D2D_RECT_F {
                left: pad,
                top: h - pad - 32.0,
                right: w - pad,
                bottom: h - pad,
            };
            draw_liquid_glass_card(surface, pill_r, 10.0, t, false, false, a * 0.9);
            let badge_txt = if let Some(td) = grid.today {
                let rem = grid.days_in_month.saturating_sub(td);
                format!("{td}/{} · -{rem}d", grid.days_in_month)
            } else {
                format!("{m_name} {} · {}d", grid.year, grid.days_in_month)
            };
            draw_text_str(surface, &badge_txt, &fonts.sub_center, pill_r, sec_c);
        }
        _ => {
            // Large (4×4) & ExtraLarge (6×4)
            draw_nav_header(&format!("{} {}  ·  {}", m_name, grid.year, today_wd), true);
            draw_month_grid(
                D2D_RECT_F {
                    left: pad,
                    top: pad + 32.0,
                    right: w - pad,
                    bottom: h - pad,
                },
                true,
            );
        }
    }
}

// =========================================================================
// 3. WEATHER WIDGET (All 6 sizes + macOS 27 multi-day temp range bars)
// =========================================================================
fn weather_icon_sky_tone(kind: WeatherIconKind) -> SkyTone {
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

unsafe fn draw_widget_cloud(surface: &GfxSurface, cx: f32, cy: f32, sz: f32, color: D2D1_COLOR_F) {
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

unsafe fn draw_weather_icon(
    surface: &GfxSurface,
    kind: WeatherIconKind,
    cx: f32,
    cy: f32,
    size: f32,
    a: f32,
) {
    let ctx = &surface.d2d_ctx;
    let sun_c = color_with_alpha(WEATHER_SUN, 0.98 * a);
    let cloud_c = D2D1_COLOR_F {
        r: 0.95,
        g: 0.97,
        b: 1.0,
        a: 0.95 * a,
    };
    let rain_c = color_with_alpha(WEATHER_RAIN, 0.96 * a);
    let bolt_c = color_with_alpha(WEATHER_BOLT, 0.98 * a);
    match kind {
        WeatherIconKind::ClearDay => {
            let _ = draw_vec_sun(surface, cx, cy, size, sun_c);
        }
        WeatherIconKind::ClearNight => {
            let _ = draw_vec_moon(surface, cx, cy, size * 0.92, cloud_c);
        }
        WeatherIconKind::PartlyCloudy => {
            let _ = draw_vec_sun(
                surface,
                cx + size * 0.16,
                cy - size * 0.18,
                size * 0.58,
                sun_c,
            );
            draw_widget_cloud(
                surface,
                cx - size * 0.06,
                cy + size * 0.12,
                size * 0.78,
                cloud_c,
            );
        }
        WeatherIconKind::Cloudy | WeatherIconKind::Fog => {
            draw_widget_cloud(surface, cx, cy, size * 0.86, cloud_c);
            if kind == WeatherIconKind::Fog {
                if let Ok(b) = surface.get_or_create_brush(color_with_alpha(cloud_c, 0.72 * a)) {
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx - size * 0.32,
                            y: cy + size * 0.34,
                        },
                        D2D_POINT_2F {
                            x: cx + size * 0.32,
                            y: cy + size * 0.34,
                        },
                        &b,
                        1.3,
                        None,
                    );
                }
            }
        }
        WeatherIconKind::Rain => {
            draw_widget_cloud(surface, cx, cy - size * 0.10, size * 0.78, cloud_c);
            if let Ok(rb) = surface.get_or_create_brush(rain_c) {
                for dx in [-0.22_f32, 0.0, 0.22] {
                    let rx = cx + dx * size;
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: rx,
                            y: cy + size * 0.18,
                        },
                        D2D_POINT_2F {
                            x: rx - size * 0.06,
                            y: cy + size * 0.38,
                        },
                        &rb,
                        1.45,
                        None,
                    );
                }
            }
        }
        WeatherIconKind::Snow => {
            draw_widget_cloud(surface, cx, cy - size * 0.10, size * 0.78, cloud_c);
            if let Ok(sb) = surface.get_or_create_brush(cloud_c) {
                for dx in [-0.22_f32, 0.0, 0.22] {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: cx + dx * size,
                                y: cy + size * 0.30,
                            },
                            radiusX: (size * 0.075).max(1.3),
                            radiusY: (size * 0.075).max(1.3),
                        },
                        &sb,
                    );
                }
            }
        }
        WeatherIconKind::Storm => {
            draw_widget_cloud(surface, cx, cy - size * 0.12, size * 0.78, cloud_c);
            if let Ok(bb) = surface.get_or_create_brush(bolt_c) {
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: cx + size * 0.04,
                        y: cy + size * 0.10,
                    },
                    D2D_POINT_2F {
                        x: cx - size * 0.08,
                        y: cy + size * 0.26,
                    },
                    &bb,
                    1.6,
                    None,
                );
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: cx - size * 0.08,
                        y: cy + size * 0.26,
                    },
                    D2D_POINT_2F {
                        x: cx + size * 0.06,
                        y: cy + size * 0.42,
                    },
                    &bb,
                    1.6,
                    None,
                );
            }
        }
    }
}

unsafe fn draw_weather_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
) {
    let t = rc.tokens;
    let w = rc.width;
    let h = rc.height;
    let pad = if rc.instance.size.is_compact() {
        10.0
    } else {
        14.0
    };
    let text_c = color_with_alpha(t.text, 0.98 * a);
    let sec_c = color_with_alpha(t.text_secondary, 0.88 * a);

    // Subtle macOS Weather sky-gradient atmosphere overlay inside the widget card
    if !rc.instance.weather_multi_city {
        if let Some(ws) = rc.weather {
            let (sky_top, sky_bot) = sky_gradient(weather_icon_sky_tone(ws.icon_kind()));
            let tint_a = if t.dark { 0.30 * a } else { 0.22 * a };
            if let Ok(sb) = surface.get_or_create_vertical_gradient(
                color_with_alpha(sky_top, tint_a),
                color_with_alpha(sky_bot, tint_a * 0.55),
                0.5,
                h - 0.5,
            ) {
                let rad = rc.instance.size.corner_radius_for(t.radii.scale);
                surface.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 0.5,
                            top: 0.5,
                            right: w - 0.5,
                            bottom: h - 0.5,
                        },
                        radiusX: rad,
                        radiusY: rad,
                    },
                    &sb,
                );
            }
        }
    }

    // Subtle refresh icon on hover next to universal Settings Gear (non-Mini)
    if !rc.instance.size.is_compact() && rc.hovered {
        let rr = D2D_RECT_F {
            left: w - 62.0,
            top: 10.0,
            right: w - 38.0,
            bottom: 34.0,
        };
        let hov_ref = rc.hovered_action == Some(WidgetHitAction::WeatherRefresh);
        if let Ok(rb) = surface.get_or_create_brush(if hov_ref {
            color_with_alpha(t.surface_hover, 0.96 * a)
        } else {
            color_with_alpha(t.pill_glass_bg, 0.86 * a)
        }) {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: rr,
                    radiusX: 12.0,
                    radiusY: 12.0,
                },
                &rb,
            );
        }
        draw_specular_rim(surface, rr, 12.0, t, 0.65 * a);
        let _ = draw_vec_refresh(
            surface,
            (rr.left + rr.right) * 0.5,
            (rr.top + rr.bottom) * 0.5,
            11.5,
            if hov_ref { text_c } else { sec_c },
            0.0,
        );
    }

    // Multi-City Weather Mode (shows all saved cities in one unified macOS 27 widget!)
    if rc.instance.weather_multi_city && !rc.instance.size.is_compact() {
        draw_text_str(
            surface,
            rc.lang.t("weather.saved_cities"),
            &fonts.title,
            D2D_RECT_F {
                left: pad,
                top: pad - 1.0,
                right: w - 68.0,
                bottom: pad + 21.0,
            },
            text_c,
        );
        if rc.multi_city_weather.is_empty() {
            draw_text_str(
                surface,
                rc.lang.t("widgets.weather_no_city"),
                &fonts.sub_center,
                D2D_RECT_F {
                    left: pad,
                    top: h * 0.45,
                    right: w - pad,
                    bottom: h - pad,
                },
                sec_c,
            );
            return;
        }
        let body_top = pad + 28.0;
        let body_h = (h - pad - body_top).max(40.0);
        let two_cols = rc.instance.size.is_wide() && rc.multi_city_weather.len() >= 2;
        if two_cols {
            let max_items = if rc.instance.size == WidgetSize::MediumHorizontal {
                4
            } else {
                6
            };
            let count = rc.multi_city_weather.len().min(max_items);
            let rows = count.div_ceil(2).max(1);
            let gap = 8.0;
            let cw = (w - pad * 2.0 - gap) * 0.5;
            let ch = ((body_h - gap * (rows as f32 - 1.0)) / rows as f32).clamp(36.0, 92.0);
            for (i, (city_name, snap_opt)) in rc.multi_city_weather.iter().take(count).enumerate() {
                let r = i / 2;
                let c = i % 2;
                let cr = D2D_RECT_F {
                    left: pad + c as f32 * (cw + gap),
                    top: body_top + r as f32 * (ch + gap),
                    right: pad + c as f32 * (cw + gap) + cw,
                    bottom: body_top + r as f32 * (ch + gap) + ch,
                };
                draw_liquid_glass_card(surface, cr, 12.0, t, false, false, a * 0.88);
                draw_text_str(
                    surface,
                    city_name,
                    &fonts.sub,
                    D2D_RECT_F {
                        left: cr.left + 10.0,
                        top: cr.top + 6.0,
                        right: cr.right - 56.0,
                        bottom: cr.top + 24.0,
                    },
                    text_c,
                );
                if let Some(ws) = snap_opt {
                    let temp_s = glass_core::format_temperature(ws.temp);
                    draw_text_str(
                        surface,
                        &temp_s,
                        &fonts.title,
                        D2D_RECT_F {
                            left: cr.right - 54.0,
                            top: cr.top + 4.0,
                            right: cr.right - 10.0,
                            bottom: cr.top + 28.0,
                        },
                        text_c,
                    );
                    if ch >= 46.0 {
                        draw_weather_icon(
                            surface,
                            ws.icon_kind(),
                            cr.left + 18.0,
                            cr.bottom - 14.0,
                            15.0,
                            a,
                        );
                        draw_text_str(
                            surface,
                            ws.condition_label(rc.lang),
                            &fonts.micro,
                            D2D_RECT_F {
                                left: cr.left + 32.0,
                                top: cr.bottom - 22.0,
                                right: cr.right - 10.0,
                                bottom: cr.bottom - 5.0,
                            },
                            sec_c,
                        );
                    }
                } else {
                    draw_text_str(
                        surface,
                        "…",
                        &fonts.sub_trailing,
                        D2D_RECT_F {
                            left: cr.right - 36.0,
                            top: cr.top + 6.0,
                            right: cr.right - 10.0,
                            bottom: cr.top + 24.0,
                        },
                        sec_c,
                    );
                }
            }
        } else {
            let max_rows = ((body_h + 6.0) / 38.0).floor().clamp(1.0, 6.0) as usize;
            let count = rc.multi_city_weather.len().min(max_rows);
            let gap = 6.0;
            let rh = ((body_h - gap * (count as f32 - 1.0)) / count as f32).clamp(28.0, 48.0);
            for (i, (city_name, snap_opt)) in rc.multi_city_weather.iter().take(count).enumerate() {
                let cr = D2D_RECT_F {
                    left: pad,
                    top: body_top + i as f32 * (rh + gap),
                    right: w - pad,
                    bottom: body_top + i as f32 * (rh + gap) + rh,
                };
                draw_liquid_glass_card(surface, cr, 10.0, t, false, false, a * 0.88);
                draw_text_str(
                    surface,
                    city_name,
                    &fonts.sub,
                    D2D_RECT_F {
                        left: cr.left + 10.0,
                        top: cr.top + (rh - 18.0) * 0.5,
                        right: cr.right - 66.0,
                        bottom: cr.bottom - 2.0,
                    },
                    text_c,
                );
                if let Some(ws) = snap_opt {
                    draw_weather_icon(
                        surface,
                        ws.icon_kind(),
                        cr.right - 52.0,
                        (cr.top + cr.bottom) * 0.5,
                        16.0,
                        a,
                    );
                    draw_text_str(
                        surface,
                        &glass_core::format_temperature(ws.temp),
                        &fonts.sub_trailing,
                        D2D_RECT_F {
                            left: cr.right - 40.0,
                            top: cr.top + (rh - 18.0) * 0.5,
                            right: cr.right - 10.0,
                            bottom: cr.bottom - 2.0,
                        },
                        text_c,
                    );
                }
            }
        }
        return;
    }

    let Some(ws) = rc.weather else {
        draw_weather_icon(
            surface,
            WeatherIconKind::PartlyCloudy,
            w * 0.5,
            h * 0.36,
            30.0,
            a,
        );
        let msg = if rc.weather_city.trim().is_empty() {
            rc.lang.t("widgets.weather_no_city")
        } else {
            rc.lang.t("weather.loading")
        };
        draw_text_str(
            surface,
            msg,
            &fonts.sub_center,
            D2D_RECT_F {
                left: pad,
                top: h * 0.56,
                right: w - pad,
                bottom: h - pad,
            },
            sec_c,
        );
        return;
    };

    let city_lbl = if rc.weather_city.trim().is_empty() {
        rc.lang.t("widgets.kind_weather")
    } else {
        rc.weather_city
    };
    let temp_str = glass_core::format_temperature(ws.temp);
    let cond = ws.condition_label(rc.lang);
    let hi_lo = ws
        .daily
        .first()
        .map(|d| {
            format!(
                "{} {}  {} {}",
                rc.lang.t("weather.high_short"),
                glass_core::format_temperature(d.temp_max),
                rc.lang.t("weather.low_short"),
                glass_core::format_temperature(d.temp_min)
            )
        })
        .unwrap_or_default();

    if rc.instance.size.is_compact() {
        draw_weather_icon(surface, ws.icon_kind(), w * 0.5, 28.0, 24.0, a);
        draw_text_str(
            surface,
            &temp_str,
            &fonts.hero_center,
            D2D_RECT_F {
                left: 6.0,
                top: 42.0,
                right: w - 6.0,
                bottom: 84.0,
            },
            text_c,
        );
        draw_text_str(
            surface,
            city_lbl,
            &fonts.micro_center,
            D2D_RECT_F {
                left: 6.0,
                top: h - 24.0,
                right: w - 6.0,
                bottom: h - 6.0,
            },
            sec_c,
        );
        return;
    }

    let draw_daily_bars = |area: D2D_RECT_F, max_rows: usize| {
        if ws.daily.is_empty() {
            return;
        }
        let rows = ws.daily.len().min(max_rows);
        let min_all = ws
            .daily
            .iter()
            .take(rows)
            .map(|d| d.temp_min)
            .filter(|v| v.is_finite())
            .fold(f32::INFINITY, f32::min);
        let max_all = ws
            .daily
            .iter()
            .take(rows)
            .map(|d| d.temp_max)
            .filter(|v| v.is_finite())
            .fold(f32::NEG_INFINITY, f32::max);
        let (min_all, span) = if min_all.is_finite() && max_all.is_finite() {
            (min_all, (max_all - min_all).max(1.0))
        } else {
            (0.0, 1.0)
        };
        let row_h = ((area.bottom - area.top) / rows as f32).clamp(22.0, 34.0);
        for (i, d) in ws.daily.iter().take(rows).enumerate() {
            let y0 = area.top + i as f32 * row_h;
            let cy = y0 + row_h * 0.5;
            let day_lbl = if i == 0 {
                rc.lang.t("widgets.today")
            } else {
                short_weekday_from_iso(&d.date, rc.lang)
            };
            draw_text_str(
                surface,
                day_lbl,
                &fonts.sub,
                D2D_RECT_F {
                    left: area.left,
                    top: y0,
                    right: area.left + 44.0,
                    bottom: y0 + row_h,
                },
                text_c,
            );
            draw_weather_icon(
                surface,
                glass_win_shell::wmo_code_to_icon(d.weather_code, true),
                area.left + 58.0,
                cy,
                16.0,
                a,
            );
            draw_text_str(
                surface,
                &glass_core::format_temperature(d.temp_min),
                &fonts.sub_trailing,
                D2D_RECT_F {
                    left: area.left + 70.0,
                    top: y0,
                    right: area.left + 100.0,
                    bottom: y0 + row_h,
                },
                sec_c,
            );
            let bar_l = area.left + 106.0;
            let bar_r = area.right - 34.0;
            if bar_r > bar_l + 18.0 {
                let track_r = D2D_RECT_F {
                    left: bar_l,
                    top: cy - 2.5,
                    right: bar_r,
                    bottom: cy + 2.5,
                };
                if let Ok(tb) =
                    surface.get_or_create_brush(color_with_alpha(t.surface_idle, 0.9 * a))
                {
                    surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: track_r,
                            radiusX: 2.5,
                            radiusY: 2.5,
                        },
                        &tb,
                    );
                }
                let f0_raw = (d.temp_min - min_all) / span;
                let f0 = if f0_raw.is_finite() {
                    f0_raw.clamp(0.0, 0.92)
                } else {
                    0.0
                };
                let f1_raw = (d.temp_max - min_all) / span;
                let f1 = if f1_raw.is_finite() {
                    f1_raw.clamp(f0 + 0.08, 1.0)
                } else {
                    1.0
                };
                let fill_l = bar_l + (bar_r - bar_l) * f0;
                let fill_r = bar_l + (bar_r - bar_l) * f1;
                let to_c = |v: f32| {
                    if ws.use_fahrenheit {
                        (v - 32.0) * (5.0 / 9.0)
                    } else {
                        v
                    }
                };
                let c_min = color_with_alpha(temperature_color(to_c(d.temp_min)), 0.96 * a);
                let c_max = color_with_alpha(temperature_color(to_c(d.temp_max)), 0.96 * a);
                if let Ok(fb) =
                    surface.get_or_create_horizontal_gradient(c_min, c_max, fill_l, fill_r)
                {
                    surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: fill_l,
                                top: cy - 2.5,
                                right: fill_r,
                                bottom: cy + 2.5,
                            },
                            radiusX: 2.5,
                            radiusY: 2.5,
                        },
                        &fb,
                    );
                }
                if i == 0 {
                    let fc_raw = (ws.temp - min_all) / span;
                    let fc = if fc_raw.is_finite() {
                        fc_raw.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let dot_x = (bar_l + (bar_r - bar_l) * fc)
                        .clamp(bar_l + 3.0, (bar_r - 3.0).max(bar_l + 3.0));
                    let dot = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: dot_x, y: cy },
                        radiusX: 3.2,
                        radiusY: 3.2,
                    };
                    if let Ok(wb) = surface.get_or_create_brush(D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a,
                    }) {
                        surface.d2d_ctx.FillEllipse(&dot, &wb);
                    }
                    if let Ok(ob) =
                        surface.get_or_create_brush(color_with_alpha(t.shadow_color, 0.55 * a))
                    {
                        surface.d2d_ctx.DrawEllipse(&dot, &ob, 0.9, None);
                    }
                }
            }
            draw_text_str(
                surface,
                &glass_core::format_temperature(d.temp_max),
                &fonts.sub_trailing,
                D2D_RECT_F {
                    left: area.right - 32.0,
                    top: y0,
                    right: area.right,
                    bottom: y0 + row_h,
                },
                text_c,
            );
        }
    };

    match rc.instance.size {
        WidgetSize::Small => {
            draw_text_str(
                surface,
                city_lbl,
                &fonts.title,
                D2D_RECT_F {
                    left: pad,
                    top: pad,
                    right: if rc.hovered { w - 68.0 } else { w - pad },
                    bottom: pad + 22.0,
                },
                text_c,
            );
            draw_text_str(
                surface,
                &temp_str,
                &fonts.hero,
                D2D_RECT_F {
                    left: pad,
                    top: pad + 24.0,
                    right: w - pad,
                    bottom: pad + 72.0,
                },
                text_c,
            );
            draw_weather_icon(surface, ws.icon_kind(), pad + 14.0, h - pad - 38.0, 22.0, a);
            draw_text_str(
                surface,
                cond,
                &fonts.sub,
                D2D_RECT_F {
                    left: pad + 32.0,
                    top: h - pad - 48.0,
                    right: w - pad,
                    bottom: h - pad - 28.0,
                },
                text_c,
            );
            draw_text_str(
                surface,
                &hi_lo,
                &fonts.sub,
                D2D_RECT_F {
                    left: pad,
                    top: h - pad - 20.0,
                    right: w - pad,
                    bottom: h - pad,
                },
                sec_c,
            );
        }
        WidgetSize::MediumHorizontal => {
            draw_text_str(
                surface,
                city_lbl,
                &fonts.title,
                D2D_RECT_F {
                    left: pad,
                    top: pad,
                    right: 170.0,
                    bottom: pad + 22.0,
                },
                text_c,
            );
            draw_text_str(
                surface,
                &temp_str,
                &fonts.hero,
                D2D_RECT_F {
                    left: pad,
                    top: pad + 22.0,
                    right: 150.0,
                    bottom: pad + 72.0,
                },
                text_c,
            );
            draw_weather_icon(
                surface,
                ws.icon_kind(),
                w - pad - 26.0,
                if rc.hovered { pad + 38.0 } else { pad + 30.0 },
                30.0,
                a,
            );
            draw_text_str(
                surface,
                cond,
                &fonts.sub_trailing,
                D2D_RECT_F {
                    left: 160.0,
                    top: pad + 50.0,
                    right: w - pad,
                    bottom: pad + 70.0,
                },
                text_c,
            );
            // 4-day horizontal mini strip at bottom
            let strip_top = h - pad - 60.0;
            let count = ws.daily.len().min(5);
            if count > 0 {
                let col_w = (w - pad * 2.0) / count as f32;
                for (i, d) in ws.daily.iter().take(count).enumerate() {
                    let x0 = pad + i as f32 * col_w;
                    let day_lbl = if i == 0 {
                        rc.lang.t("widgets.today")
                    } else {
                        short_weekday_from_iso(&d.date, rc.lang)
                    };
                    draw_text_str(
                        surface,
                        day_lbl,
                        &fonts.micro_center,
                        D2D_RECT_F {
                            left: x0,
                            top: strip_top,
                            right: x0 + col_w,
                            bottom: strip_top + 16.0,
                        },
                        sec_c,
                    );
                    draw_weather_icon(
                        surface,
                        glass_win_shell::wmo_code_to_icon(d.weather_code, true),
                        x0 + col_w * 0.5,
                        strip_top + 30.0,
                        18.0,
                        a,
                    );
                    draw_text_str(
                        surface,
                        &glass_core::format_temperature(d.temp_max),
                        &fonts.sub_center,
                        D2D_RECT_F {
                            left: x0,
                            top: strip_top + 44.0,
                            right: x0 + col_w,
                            bottom: strip_top + 60.0,
                        },
                        text_c,
                    );
                }
            }
        }
        WidgetSize::MediumVertical => {
            draw_text_str(
                surface,
                city_lbl,
                &fonts.title,
                D2D_RECT_F {
                    left: pad,
                    top: pad,
                    right: if rc.hovered { w - 68.0 } else { w - pad },
                    bottom: pad + 22.0,
                },
                text_c,
            );
            draw_text_str(
                surface,
                &temp_str,
                &fonts.hero,
                D2D_RECT_F {
                    left: pad,
                    top: pad + 24.0,
                    right: w - pad,
                    bottom: pad + 72.0,
                },
                text_c,
            );
            draw_weather_icon(surface, ws.icon_kind(), w - pad - 24.0, pad + 48.0, 28.0, a);
            draw_text_str(
                surface,
                cond,
                &fonts.sub,
                D2D_RECT_F {
                    left: pad,
                    top: pad + 76.0,
                    right: w - pad,
                    bottom: pad + 94.0,
                },
                text_c,
            );
            draw_text_str(
                surface,
                &hi_lo,
                &fonts.sub,
                D2D_RECT_F {
                    left: pad,
                    top: pad + 96.0,
                    right: w - pad,
                    bottom: pad + 114.0,
                },
                sec_c,
            );
            // Compact vertical 5-day rows
            let rows_top = pad + 126.0;
            let count = ws.daily.len().min(6);
            if count > 0 {
                let rh = ((h - pad - rows_top) / count as f32).clamp(24.0, 36.0);
                for (i, d) in ws.daily.iter().take(count).enumerate() {
                    let y0 = rows_top + i as f32 * rh;
                    let day_lbl = if i == 0 {
                        rc.lang.t("widgets.today")
                    } else {
                        short_weekday_from_iso(&d.date, rc.lang)
                    };
                    draw_text_str(
                        surface,
                        day_lbl,
                        &fonts.sub,
                        D2D_RECT_F {
                            left: pad,
                            top: y0,
                            right: pad + 46.0,
                            bottom: y0 + rh,
                        },
                        text_c,
                    );
                    draw_weather_icon(
                        surface,
                        glass_win_shell::wmo_code_to_icon(d.weather_code, true),
                        w * 0.5,
                        y0 + rh * 0.5,
                        16.0,
                        a,
                    );
                    draw_text_str(
                        surface,
                        &format!(
                            "{}/{}",
                            glass_core::format_temperature(d.temp_max),
                            glass_core::format_temperature(d.temp_min)
                        ),
                        &fonts.sub_trailing,
                        D2D_RECT_F {
                            left: w * 0.56,
                            top: y0,
                            right: w - pad,
                            bottom: y0 + rh,
                        },
                        text_c,
                    );
                }
            }
        }
        _ => {
            // Large & ExtraLarge: Hero current weather + 5-day temperature range bars
            draw_text_str(
                surface,
                city_lbl,
                &fonts.title,
                D2D_RECT_F {
                    left: pad,
                    top: pad,
                    right: w * 0.65,
                    bottom: pad + 24.0,
                },
                text_c,
            );
            draw_text_str(
                surface,
                &temp_str,
                &fonts.hero,
                D2D_RECT_F {
                    left: pad,
                    top: pad + 26.0,
                    right: 160.0,
                    bottom: pad + 78.0,
                },
                text_c,
            );
            draw_weather_icon(surface, ws.icon_kind(), w - pad - 34.0, pad + 38.0, 38.0, a);
            draw_text_str(
                surface,
                &format!("{cond}  ·  {hi_lo}"),
                &fonts.body,
                D2D_RECT_F {
                    left: pad,
                    top: pad + 82.0,
                    right: w - pad,
                    bottom: pad + 104.0,
                },
                sec_c,
            );
            draw_text_str(
                surface,
                &format!(
                    "{} {}  ·  {} {}%  ·  {:.0} {}",
                    rc.lang.t("weather.feels_like"),
                    glass_core::format_temperature(ws.feels_like),
                    rc.lang.t("weather.humidity"),
                    ws.humidity,
                    ws.wind_kmh,
                    rc.lang.t("weather.kmh")
                ),
                &fonts.sub,
                D2D_RECT_F {
                    left: pad,
                    top: pad + 106.0,
                    right: w - pad,
                    bottom: pad + 126.0,
                },
                sec_c,
            );
            draw_daily_bars(
                D2D_RECT_F {
                    left: pad,
                    top: pad + 138.0,
                    right: w - pad,
                    bottom: h - pad,
                },
                6,
            );
        }
    }
}

// =========================================================================
// 4. BATTERY WIDGET (Circular macOS 27 ring gauge, laptop + desktop PC aware)
// =========================================================================
unsafe fn draw_battery_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
) {
    let t = rc.tokens;
    let w = rc.width;
    let h = rc.height;
    let pad = if rc.instance.size.is_compact() {
        10.0
    } else {
        14.0
    };
    let text_c = color_with_alpha(t.text, 0.98 * a);
    let sec_c = color_with_alpha(t.text_secondary, 0.88 * a);
    let track_c = color_with_alpha(t.surface_idle, 0.92 * a);

    let bat = rc.battery;
    let pct = if bat.present { bat.percent } else { 100 };
    let ring_col = if !bat.present || bat.is_charging {
        D2D1_COLOR_F {
            r: 0.22,
            g: 0.86,
            b: 0.44,
            a: 0.98 * a,
        }
    } else if bat.percent <= 20 {
        color_with_alpha(t.danger, a)
    } else if bat.battery_saver {
        D2D1_COLOR_F {
            r: 0.98,
            g: 0.74,
            b: 0.16,
            a: 0.98 * a,
        }
    } else {
        D2D1_COLOR_F {
            r: 0.22,
            g: 0.86,
            b: 0.44,
            a: 0.98 * a,
        }
    };
    let status_lbl = if !bat.present {
        rc.lang.t("bat.ac_power").to_string()
    } else if bat.is_charging {
        rc.lang.t("bat.charging").to_string()
    } else if rc.instance.battery_show_time {
        let rem = format_remaining_duration(bat.remaining_secs, rc.lang);
        if rem.is_empty() {
            rc.lang.t("bat.plugged_in").to_string()
        } else {
            rem
        }
    } else {
        rc.lang.t("widgets.kind_battery").to_string()
    };
    let power_mode_lbl = match bat.power_mode {
        PowerMode::PowerSaver => rc.lang.t("bat.mode_efficiency"),
        PowerMode::HighPerformance => rc.lang.t("bat.mode_performance"),
        PowerMode::Balanced => rc.lang.t("bat.mode_balanced"),
    };

    match rc.instance.size {
        WidgetSize::Mini => {
            draw_ring_gauge(
                surface,
                w * 0.5,
                h * 0.46,
                32.0,
                6.0,
                pct as f32 / 100.0,
                track_c,
                ring_col,
            );
            draw_text_str(
                surface,
                &format!("{pct}%"),
                &fonts.title_center,
                D2D_RECT_F {
                    left: 6.0,
                    top: h * 0.46 - 12.0,
                    right: w - 6.0,
                    bottom: h * 0.46 + 12.0,
                },
                text_c,
            );
            if bat.is_charging {
                let _ = draw_vec_bolt(surface, w * 0.5, h - 16.0, 11.0, ring_col);
            }
        }
        WidgetSize::Small => {
            draw_ring_gauge(
                surface,
                w * 0.5,
                h * 0.44,
                48.0,
                8.5,
                pct as f32 / 100.0,
                track_c,
                ring_col,
            );
            if bat.is_charging {
                let _ = draw_vec_bolt(surface, w * 0.5, h * 0.44 - 22.0, 13.0, ring_col);
            }
            draw_text_str(
                surface,
                &format!("{pct}%"),
                &fonts.hero_center,
                D2D_RECT_F {
                    left: pad,
                    top: h * 0.44 - 16.0,
                    right: w - pad,
                    bottom: h * 0.44 + 26.0,
                },
                text_c,
            );
            draw_text_str(
                surface,
                &status_lbl,
                &fonts.sub_center,
                D2D_RECT_F {
                    left: pad,
                    top: h - pad - 22.0,
                    right: w - pad,
                    bottom: h - pad,
                },
                sec_c,
            );
        }
        WidgetSize::MediumHorizontal => {
            let r = 52.0;
            let cx = pad + r + 14.0;
            let cy = h * 0.5;
            draw_ring_gauge(
                surface,
                cx,
                cy,
                r,
                9.0,
                pct as f32 / 100.0,
                track_c,
                ring_col,
            );
            draw_text_str(
                surface,
                &format!("{pct}%"),
                &fonts.title_center,
                D2D_RECT_F {
                    left: cx - r,
                    top: cy - 12.0,
                    right: cx + r,
                    bottom: cy + 12.0,
                },
                text_c,
            );
            let rx = cx + r + 24.0;
            draw_text_str(
                surface,
                rc.lang.t("widgets.kind_battery"),
                &fonts.title,
                D2D_RECT_F {
                    left: rx,
                    top: pad + 18.0,
                    right: w - pad,
                    bottom: pad + 42.0,
                },
                text_c,
            );
            draw_text_str(
                surface,
                &status_lbl,
                &fonts.body,
                D2D_RECT_F {
                    left: rx,
                    top: pad + 48.0,
                    right: w - pad,
                    bottom: pad + 72.0,
                },
                sec_c,
            );
            if rc.instance.battery_show_power_mode {
                draw_text_str(
                    surface,
                    power_mode_lbl,
                    &fonts.sub,
                    D2D_RECT_F {
                        left: rx,
                        top: pad + 80.0,
                        right: w - pad,
                        bottom: pad + 104.0,
                    },
                    ring_col,
                );
            }
        }
        _ => {
            // MediumVertical / Large / ExtraLarge
            let r = if rc.instance.size == WidgetSize::MediumVertical {
                54.0
            } else {
                68.0
            };
            let cx = w * 0.5;
            let cy = pad + r + 26.0;
            draw_text_str(
                surface,
                rc.lang.t("widgets.kind_battery"),
                &fonts.title,
                D2D_RECT_F {
                    left: pad,
                    top: pad,
                    right: w - pad - 24.0,
                    bottom: pad + 22.0,
                },
                text_c,
            );
            draw_ring_gauge(
                surface,
                cx,
                cy,
                r,
                10.0,
                pct as f32 / 100.0,
                track_c,
                ring_col,
            );
            draw_text_str(
                surface,
                &format!("{pct}%"),
                &fonts.hero_center,
                D2D_RECT_F {
                    left: pad,
                    top: cy - 20.0,
                    right: w - pad,
                    bottom: cy + 24.0,
                },
                text_c,
            );
            let card_top = cy + r + 24.0;
            let mut info_rows: Vec<(&str, String)> =
                vec![(rc.lang.t("widgets.bat_status"), status_lbl)];
            if rc.instance.battery_show_power_mode {
                info_rows.push((
                    rc.lang.t("widgets.bat_power_mode"),
                    power_mode_lbl.to_string(),
                ));
            }
            info_rows.push((
                rc.lang.t("cc.energy_saver"),
                if bat.battery_saver {
                    rc.lang.t("common.on").to_string()
                } else {
                    rc.lang.t("common.off").to_string()
                },
            ));
            let mut ry = card_top;
            for (k, v) in info_rows {
                if ry + 30.0 > h - pad + 2.0 {
                    break;
                }
                let rr = D2D_RECT_F {
                    left: pad,
                    top: ry,
                    right: w - pad,
                    bottom: ry + 28.0,
                };
                draw_liquid_glass_card(surface, rr, 9.0, t, false, false, a * 0.85);
                draw_text_str(
                    surface,
                    k,
                    &fonts.sub,
                    D2D_RECT_F {
                        left: rr.left + 10.0,
                        top: rr.top,
                        right: rr.right - 10.0,
                        bottom: rr.bottom,
                    },
                    sec_c,
                );
                draw_text_str(
                    surface,
                    &v,
                    &fonts.sub_trailing,
                    D2D_RECT_F {
                        left: rr.left + 10.0,
                        top: rr.top,
                        right: rr.right - 10.0,
                        bottom: rr.bottom,
                    },
                    text_c,
                );
                ry += 34.0;
            }
        }
    }
}

// =========================================================================
// 5. NOTES WIDGET (All 6 sizes, macOS warm amber header + editable body)
// =========================================================================
unsafe fn draw_notes_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
    radius: f32,
) {
    let t = rc.tokens;
    let w = rc.width;
    let h = rc.height;
    let pad = if rc.instance.size.is_compact() {
        10.0
    } else {
        14.0
    };
    let hdr_h = if rc.instance.size.is_compact() {
        28.0
    } else {
        36.0
    };

    // Configurable macOS Notes Liquid Glass header bar clipped to card radius
    let base_acc = note_accent_color(rc.instance.note_accent);
    let amber_top = D2D1_COLOR_F {
        r: base_acc.r,
        g: base_acc.g,
        b: base_acc.b,
        a: if t.dark { 0.36 * a } else { 0.44 * a },
    };
    let amber_bot = D2D1_COLOR_F {
        r: base_acc.r * 0.92,
        g: base_acc.g * 0.88,
        b: base_acc.b * 0.86,
        a: if t.dark { 0.18 * a } else { 0.24 * a },
    };
    let card_rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: 0.5,
            top: 0.5,
            right: w - 0.5,
            bottom: h - 0.5,
        },
        radiusX: radius,
        radiusY: radius,
    };
    if let Ok(clip_geom) = surface.d2d_factory.CreateRoundedRectangleGeometry(&card_rr) {
        let mut lp = D2D1_LAYER_PARAMETERS1 {
            contentBounds: card_rr.rect,
            geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        surface.d2d_ctx.PushLayer(&lp, None);
        if let Ok(gb) = surface.get_or_create_vertical_gradient(amber_top, amber_bot, 0.0, hdr_h) {
            surface.d2d_ctx.FillRectangle(
                &D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: w,
                    bottom: hdr_h,
                },
                &gb,
            );
        }
        surface.d2d_ctx.PopLayer();
        std::mem::ManuallyDrop::drop(&mut lp.geometricMask);
    }

    let text_c = color_with_alpha(t.text, 0.98 * a);
    let sec_c = color_with_alpha(t.text_secondary, 0.90 * a);
    let title = if rc.instance.note_title.trim().is_empty() {
        rc.lang.t("widgets.kind_notes")
    } else {
        rc.instance.note_title.as_str()
    };
    draw_text_str(
        surface,
        title,
        if rc.instance.size.is_compact() {
            &fonts.sub
        } else {
            &fonts.title
        },
        D2D_RECT_F {
            left: pad,
            top: 4.0,
            right: if rc.instance.size.is_compact() {
                w - pad - 22.0
            } else {
                w - 68.0
            },
            bottom: hdr_h - 2.0,
        },
        text_c,
    );
    // Subtle edit glyph "✎" clear of top-right hover Settings Gear
    if !rc.instance.size.is_compact() {
        draw_text_str(
            surface,
            "✎",
            &fonts.sub_center,
            D2D_RECT_F {
                left: w - 62.0,
                top: 10.0,
                right: w - 38.0,
                bottom: 34.0,
            },
            if rc.hovered_action == Some(WidgetHitAction::NotesEdit) {
                text_c
            } else {
                sec_c
            },
        );
    }

    let body = if rc.instance.note_text.trim().is_empty() {
        rc.lang.t("widgets.notes_placeholder")
    } else {
        rc.instance.note_text.as_str()
    };
    let has_checklist = rc
        .instance
        .note_text
        .lines()
        .any(|l| parse_note_checklist_line(l).is_some());
    if has_checklist && !rc.instance.size.is_compact() {
        let row_h = 22.0;
        let mut y = hdr_h + 8.0;
        for (idx, line) in rc.instance.note_text.lines().enumerate() {
            if y + row_h > h - 10.0 {
                break;
            }
            if let Some((checked, label)) = parse_note_checklist_line(line) {
                let box_sz = 14.0;
                let bx = pad;
                let by = y + (row_h - box_sz) * 0.5;
                let br = D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + box_sz,
                    bottom: by + box_sz,
                };
                let br_rr = D2D1_ROUNDED_RECT {
                    rect: br,
                    radiusX: t.radii.xs,
                    radiusY: t.radii.xs,
                };
                let hov_row = rc.hovered_action == Some(WidgetHitAction::NoteToggleCheck(idx));
                if checked {
                    if let Ok(ab) =
                        surface.get_or_create_brush(color_with_alpha(t.accent, 0.94 * a))
                    {
                        surface.d2d_ctx.FillRoundedRectangle(&br_rr, &ab);
                    }
                    let _ = draw_vec_check(
                        surface,
                        bx + box_sz * 0.5,
                        by + box_sz * 0.5,
                        9.5,
                        contrasting_text_on(t.accent),
                    );
                } else {
                    if let Ok(bg) = surface.get_or_create_brush(color_with_alpha(
                        if hov_row {
                            t.surface_hover
                        } else {
                            t.pill_glass_bg
                        },
                        a,
                    )) {
                        surface.d2d_ctx.FillRoundedRectangle(&br_rr, &bg);
                    }
                    if let Ok(bb) = surface.get_or_create_brush(color_with_alpha(
                        if hov_row { t.accent } else { t.border },
                        0.92 * a,
                    )) {
                        surface.d2d_ctx.DrawRoundedRectangle(&br_rr, &bb, 1.1, None);
                    }
                }
                let lbl_rect = D2D_RECT_F {
                    left: pad + box_sz + 8.0,
                    top: y,
                    right: w - pad,
                    bottom: y + row_h,
                };
                draw_text_str(
                    surface,
                    label,
                    &fonts.body,
                    lbl_rect,
                    if checked {
                        color_with_alpha(t.muted, 0.85 * a)
                    } else {
                        text_c
                    },
                );
                if checked && !label.trim().is_empty() {
                    let max_w = (lbl_rect.right - lbl_rect.left).max(0.0);
                    let tw = surface.measure_text_width(label, &fonts.body).min(max_w);
                    if tw > 2.0 {
                        let sy = y + row_h * 0.52;
                        if let Ok(sb) =
                            surface.get_or_create_brush(color_with_alpha(t.muted, 0.72 * a))
                        {
                            surface.d2d_ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: lbl_rect.left,
                                    y: sy,
                                },
                                D2D_POINT_2F {
                                    x: lbl_rect.left + tw,
                                    y: sy,
                                },
                                &sb,
                                1.0,
                                None,
                            );
                        }
                    }
                }
            } else if !line.trim().is_empty() {
                draw_text_str(
                    surface,
                    line,
                    &fonts.body,
                    D2D_RECT_F {
                        left: pad,
                        top: y,
                        right: w - pad,
                        bottom: y + row_h,
                    },
                    text_c,
                );
            }
            y += row_h;
        }
    } else if let Ok(bb) = surface.get_or_create_brush(if rc.instance.note_text.trim().is_empty() {
        sec_c
    } else {
        text_c
    }) {
        let base_brush: ID2D1Brush = bb.into();
        surface.draw_text_wrapped_ellipsis(
            body,
            if rc.instance.size.is_compact() {
                &fonts.sub
            } else {
                &fonts.body
            },
            D2D_RECT_F {
                left: pad,
                top: hdr_h + 8.0,
                right: w - pad,
                bottom: h - pad,
            },
            &base_brush,
        );
    }
}

// =========================================================================
// 8. MEDIA WIDGET (Liquid Glass Now Playing + interactive SMTC controls)
// =========================================================================
unsafe fn draw_media_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
) {
    let t = rc.tokens;
    let w = rc.width;
    let h = rc.height;
    let pad = if rc.instance.size.is_compact() {
        10.0
    } else {
        14.0
    };
    let text_c = color_with_alpha(t.text, 0.98 * a);
    let sec_c = color_with_alpha(t.text_secondary, 0.88 * a);
    let ctx = &surface.d2d_ctx;

    // Subtle ambient accent wash
    if let Ok(gb) = surface.get_or_create_vertical_gradient(
        color_with_alpha(t.accent, if t.dark { 0.22 * a } else { 0.14 * a }),
        color_with_alpha(t.accent, 0.0),
        0.5,
        h * 0.65,
    ) {
        let rad = rc.instance.size.corner_radius_for(t.radii.scale);
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: w - 0.5,
                    bottom: h - 0.5,
                },
                radiusX: rad,
                radiusY: rad,
            },
            &gb,
        );
    }

    let track = rc.media.filter(|m| m.has_track());
    let art_sz = if rc.instance.size.is_compact() {
        34.0
    } else {
        52.0
    };
    let art_r = D2D_RECT_F {
        left: pad,
        top: pad,
        right: pad + art_sz,
        bottom: pad + art_sz,
    };
    if let Ok(ab) = surface.get_or_create_brush(color_with_alpha(t.accent_soft, 0.9 * a)) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: art_r,
                radiusX: t.radii.control,
                radiusY: t.radii.control,
            },
            &ab,
        );
    }
    let _ = draw_vec_music_note(
        surface,
        (art_r.left + art_r.right) * 0.5,
        (art_r.top + art_r.bottom) * 0.5,
        art_sz * 0.42,
        t.accent,
    );

    if let Some(m) = track {
        let title = if m.title.trim().is_empty() {
            m.pretty_source_app()
        } else {
            m.title.clone()
        };
        let sub = if m.artist.trim().is_empty() {
            m.pretty_source_app()
        } else {
            m.artist.clone()
        };
        draw_text_str(
            surface,
            &title,
            if rc.instance.size.is_compact() {
                &fonts.sub
            } else {
                &fonts.title
            },
            D2D_RECT_F {
                left: art_r.right + 10.0,
                top: pad + 2.0,
                right: w - pad - 24.0,
                bottom: pad + 26.0,
            },
            text_c,
        );
        draw_text_str(
            surface,
            &sub,
            &fonts.sub,
            D2D_RECT_F {
                left: art_r.right + 10.0,
                top: pad + 26.0,
                right: w - pad,
                bottom: pad + 46.0,
            },
            sec_c,
        );
    } else {
        draw_text_str(
            surface,
            rc.lang.t("widgets.no_media"),
            &fonts.title,
            D2D_RECT_F {
                left: art_r.right + 10.0,
                top: pad + 12.0,
                right: w - pad - 24.0,
                bottom: pad + 38.0,
            },
            sec_c,
        );
    }

    // Interactive transport controls pill row
    let cy = (h - pad - 18.0).max(h * 0.5 + 8.0);
    let cx = w * 0.5;
    let is_playing = track.map(|m| m.is_playing).unwrap_or(false);
    let draw_btn_pill = |bcx: f32, act: WidgetHitAction, primary: bool| {
        let hov = rc.hovered_action == Some(act);
        let rad = if primary { 16.0 } else { 14.0 };
        let bg = if primary {
            color_with_alpha(if hov { t.accent_hover } else { t.accent }, 0.92 * a)
        } else if hov {
            color_with_alpha(t.surface_hover, 0.95 * a)
        } else {
            color_with_alpha(t.pill_glass_bg, 0.78 * a)
        };
        if let Ok(b) = surface.get_or_create_brush(bg) {
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: bcx, y: cy },
                    radiusX: rad,
                    radiusY: rad,
                },
                &b,
            );
        }
        if primary {
            contrasting_text_on(t.accent)
        } else {
            text_c
        }
    };

    let c_prev = draw_btn_pill(cx - 34.0, WidgetHitAction::MediaPrev, false);
    let _ = draw_vec_media_prev(surface, cx - 34.0, cy, 12.0, c_prev);
    let c_play = draw_btn_pill(cx, WidgetHitAction::MediaPlayPause, true);
    if is_playing {
        let _ = draw_vec_media_pause(surface, cx, cy, 13.0, c_play);
    } else {
        let _ = draw_vec_media_play(surface, cx + 1.0, cy, 13.0, c_play);
    }
    let c_next = draw_btn_pill(cx + 34.0, WidgetHitAction::MediaNext, false);
    let _ = draw_vec_media_next(surface, cx + 34.0, cy, 12.0, c_next);
}

// =========================================================================
// 9. SMART STACK WIDGET (Scroll wheel / pagination dots between children)
// =========================================================================
unsafe fn draw_stack_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
    radius: f32,
) {
    let items = &rc.instance.stack_items;
    let len = items.len();
    let idx = if len == 0 {
        0
    } else {
        rc.instance.stack_index % len
    };
    let active_kind = rc.instance.active_stack_kind();
    match active_kind {
        WidgetKind::Clock => draw_clock_widget(surface, rc, fonts, a),
        WidgetKind::Calendar => draw_calendar_widget(surface, rc, fonts, a),
        WidgetKind::Weather => draw_weather_widget(surface, rc, fonts, a),
        WidgetKind::Battery => draw_battery_widget(surface, rc, fonts, a),
        WidgetKind::Notes => draw_notes_widget(surface, rc, fonts, a, radius),
        WidgetKind::Photos => draw_photos_widget(surface, rc, fonts, a, radius),
        WidgetKind::Notifications => draw_notifications_widget(surface, rc, fonts, a),
        WidgetKind::Media => draw_media_widget(surface, rc, fonts, a),
        WidgetKind::Stack => draw_clock_widget(surface, rc, fonts, a),
        WidgetKind::Calculator => draw_calculator_widget(surface, rc, fonts, a),
        WidgetKind::PinnedWindow => draw_pinned_window_widget(surface, rc, fonts, a, radius),
    }

    // Minimal macOS right-edge vertical pagination indicator dots
    if len > 1 {
        let t = rc.tokens;
        let dot_x = rc.width - 7.5;
        let spacing = 8.0;
        let total_h = (len - 1) as f32 * spacing;
        let start_y = rc.height * 0.5 - total_h * 0.5;
        for i in 0..len {
            let is_cur = i == idx;
            let col = if is_cur {
                color_with_alpha(t.accent, 0.96 * a)
            } else {
                color_with_alpha(t.text_secondary, (if rc.hovered { 0.55 } else { 0.28 }) * a)
            };
            if let Ok(db) = surface.get_or_create_brush(col) {
                surface.d2d_ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: dot_x,
                            y: start_y + i as f32 * spacing,
                        },
                        radiusX: if is_cur { 2.6 } else { 1.9 },
                        radiusY: if is_cur { 2.6 } else { 1.9 },
                    },
                    &db,
                );
            }
        }
    }
}

// =========================================================================
// 6. PHOTOS WIDGET (Edge-to-edge cover-cropped Liquid Glass frame)
// =========================================================================
unsafe fn draw_photos_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
    radius: f32,
) {
    let t = rc.tokens;
    let w = rc.width;
    let h = rc.height;
    let full = D2D_RECT_F {
        left: 0.5,
        top: 0.5,
        right: w - 0.5,
        bottom: h - 0.5,
    };

    if let Some(bmp) = rc.photo_bitmap {
        let rr = D2D1_ROUNDED_RECT {
            rect: full,
            radiusX: radius,
            radiusY: radius,
        };
        if let Ok(clip_geom) = surface.d2d_factory.CreateRoundedRectangleGeometry(&rr) {
            let mut lp = D2D1_LAYER_PARAMETERS1 {
                contentBounds: full,
                geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: a,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            surface.d2d_ctx.PushLayer(&lp, None);
            // Aspect-fill (cover) or aspect-fit (contain) inside rounded Liquid Glass frame
            let bw = bmp.width.max(1) as f32;
            let bh = bmp.height.max(1) as f32;
            let dst_aspect = (w / h.max(1.0)).max(0.05);
            let src_aspect = bw / bh;
            if rc.instance.photo_fit_cover {
                let src_rect = if src_aspect > dst_aspect {
                    let crop_w = bh * dst_aspect;
                    let sx = (bw - crop_w) * 0.5;
                    D2D_RECT_F {
                        left: sx,
                        top: 0.0,
                        right: sx + crop_w,
                        bottom: bh,
                    }
                } else {
                    let crop_h = bw / dst_aspect;
                    let sy = (bh - crop_h) * 0.5;
                    D2D_RECT_F {
                        left: 0.0,
                        top: sy,
                        right: bw,
                        bottom: sy + crop_h,
                    }
                };
                surface.d2d_ctx.DrawBitmap(
                    &bmp.bitmap,
                    Some(&full),
                    1.0,
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    Some(&src_rect),
                    None,
                );
            } else {
                let (dw, dh) = if src_aspect > dst_aspect {
                    (w, w / src_aspect)
                } else {
                    (h * src_aspect, h)
                };
                let dst_rect = D2D_RECT_F {
                    left: (w - dw) * 0.5,
                    top: (h - dh) * 0.5,
                    right: (w + dw) * 0.5,
                    bottom: (h + dh) * 0.5,
                };
                surface.d2d_ctx.DrawBitmap(
                    &bmp.bitmap,
                    Some(&dst_rect),
                    1.0,
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    None,
                    None,
                );
            }
            surface.d2d_ctx.PopLayer();
            std::mem::ManuallyDrop::drop(&mut lp.geometricMask);
        }

        // Hover-only translucent navigation & change-photo pills
        if rc.hovered {
            let glass_pill = D2D1_COLOR_F {
                r: 0.08,
                g: 0.09,
                b: 0.12,
                a: 0.62 * a,
            };
            let white = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.96 * a,
            };
            for (act, r) in widget_action_rects_ex(rc.instance, w, h, true) {
                if act == WidgetHitAction::OpenSettings {
                    continue;
                }
                if matches!(act, WidgetHitAction::PhotoPrev | WidgetHitAction::PhotoNext)
                    && rc.photo_count <= 1
                {
                    continue;
                }
                let rad = ((r.bottom - r.top) * 0.5).min(12.0);
                if let Ok(pb) = surface.get_or_create_brush(glass_pill) {
                    surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: r,
                            radiusX: rad,
                            radiusY: rad,
                        },
                        &pb,
                    );
                }
                let cx = (r.left + r.right) * 0.5;
                let cy = (r.top + r.bottom) * 0.5;
                match act {
                    WidgetHitAction::PhotoPrev => {
                        let _ = draw_vec_chevron_left(surface, cx, cy, 11.0, white);
                    }
                    WidgetHitAction::PhotoNext => {
                        let _ = draw_vec_chevron_right(surface, cx, cy, 11.0, white);
                    }
                    WidgetHitAction::PhotoPick => {
                        draw_text_str(surface, "+", &fonts.title_center, r, white);
                    }
                    _ => {}
                }
            }
        }
    } else {
        let text_c = color_with_alpha(t.text, 0.92 * a);
        draw_text_str(
            surface,
            "+",
            &fonts.hero_center,
            D2D_RECT_F {
                left: 10.0,
                top: (h * 0.5 - 38.0).max(8.0),
                right: w - 10.0,
                bottom: h * 0.5 + 2.0,
            },
            text_c,
        );
        if let Some((_, pick_r)) = widget_action_rects_ex(rc.instance, w, h, false)
            .into_iter()
            .find(|(act, _)| *act == WidgetHitAction::PhotoPick)
        {
            draw_pill_btn(
                surface,
                pick_r,
                rc.lang.t("widgets.photos_pick"),
                &fonts.micro_center,
                false,
                rc.hovered_action == Some(WidgetHitAction::PhotoPick),
                t,
                a,
            );
        }
    }
}

// =========================================================================
// 7. NOTIFICATIONS WIDGET (All 6 sizes + Win+N Notification Center action)
// =========================================================================
unsafe fn draw_notifications_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
) {
    let t = rc.tokens;
    let w = rc.width;
    let h = rc.height;
    let pad = if rc.instance.size.is_compact() {
        10.0
    } else {
        14.0
    };
    let text_c = color_with_alpha(t.text, 0.98 * a);
    let sec_c = color_with_alpha(t.text_secondary, 0.88 * a);
    let items = collect_notification_items(
        rc.instance,
        rc.lang,
        rc.battery,
        rc.weather,
        rc.weather_city,
        rc.media,
    );

    if rc.instance.size.is_compact() {
        draw_text_str(
            surface,
            &items.len().to_string(),
            &fonts.hero_center,
            D2D_RECT_F {
                left: 8.0,
                top: 16.0,
                right: w - 8.0,
                bottom: 58.0,
            },
            text_c,
        );
        draw_text_str(
            surface,
            rc.lang.t("widgets.kind_notifications"),
            &fonts.micro_center,
            D2D_RECT_F {
                left: 6.0,
                top: 58.0,
                right: w - 6.0,
                bottom: 76.0,
            },
            sec_c,
        );
        if let Some((_, br)) = widget_action_rects_ex(rc.instance, w, h, false)
            .into_iter()
            .find(|(act, _)| *act == WidgetHitAction::NotificationsOpenCenter)
        {
            draw_pill_btn(
                surface,
                br,
                "Win+N",
                &fonts.micro_center,
                false,
                rc.hovered_action == Some(WidgetHitAction::NotificationsOpenCenter),
                t,
                a,
            );
        }
        return;
    }

    draw_text_str(
        surface,
        rc.lang.t("widgets.kind_notifications"),
        &fonts.title,
        D2D_RECT_F {
            left: pad,
            top: pad,
            right: if rc.hovered { w - 40.0 } else { w - pad },
            bottom: pad + 22.0,
        },
        text_c,
    );

    let list_top = pad + 28.0;
    let list_bot = h - pad - 34.0;
    let card_h = if rc.instance.size == WidgetSize::Small {
        42.0
    } else {
        48.0
    };
    let mut y = list_top;
    for item in items.iter() {
        if y + card_h > list_bot + 2.0 {
            break;
        }
        let cr = D2D_RECT_F {
            left: pad,
            top: y,
            right: w - pad,
            bottom: y + card_h,
        };
        draw_liquid_glass_card(surface, cr, 11.0, t, false, false, a * 0.9);
        let dot_c = match item.accent_tone {
            1 => color_with_alpha(t.accent, a),
            2 => D2D1_COLOR_F {
                r: 0.98,
                g: 0.68,
                b: 0.16,
                a,
            },
            3 => D2D1_COLOR_F {
                r: 0.22,
                g: 0.86,
                b: 0.44,
                a,
            },
            _ => sec_c,
        };
        if let Ok(db) = surface.get_or_create_brush(dot_c) {
            surface.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: cr.left + 11.0,
                        y: cr.top + 14.0,
                    },
                    radiusX: 3.5,
                    radiusY: 3.5,
                },
                &db,
            );
        }
        draw_text_str(
            surface,
            &item.title,
            &fonts.sub,
            D2D_RECT_F {
                left: cr.left + 20.0,
                top: cr.top + 5.0,
                right: cr.right - 10.0,
                bottom: cr.top + 23.0,
            },
            text_c,
        );
        draw_text_str(
            surface,
            &item.subtitle,
            &fonts.micro,
            D2D_RECT_F {
                left: cr.left + 20.0,
                top: cr.top + 23.0,
                right: cr.right - 10.0,
                bottom: cr.bottom - 4.0,
            },
            sec_c,
        );
        y += card_h + 6.0;
    }

    if let Some((_, br)) = widget_action_rects_ex(rc.instance, w, h, rc.hovered)
        .into_iter()
        .find(|(act, _)| *act == WidgetHitAction::NotificationsOpenCenter)
    {
        draw_pill_btn(
            surface,
            br,
            rc.lang.t("widgets.notif_open_center"),
            &fonts.micro_center,
            false,
            rc.hovered_action == Some(WidgetHitAction::NotificationsOpenCenter),
            t,
            a,
        );
    }
}

// =========================================================================
// 10. NATIVE CALCULATOR WIDGET (Liquid Glass keypad + history + click-to-copy)
// =========================================================================
unsafe fn draw_calculator_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
) {
    let t = rc.tokens;
    let w = rc.width;
    let h = rc.height;
    let compact = rc.instance.size.is_compact();
    let pad = if compact { 6.0 } else { 14.0 };
    let disp_h = if compact {
        24.0
    } else if h >= 260.0 {
        70.0
    } else {
        40.0
    };
    let text_c = color_with_alpha(t.text, 0.98 * a);
    let sec_c = color_with_alpha(t.text_secondary, 0.85 * a);
    let ctx = &surface.d2d_ctx;

    // Expression / history line
    if !rc.calc_state.history.is_empty() && h >= 260.0 {
        draw_text_str(
            surface,
            &rc.calc_state.history,
            &fonts.sub_trailing,
            D2D_RECT_F {
                left: pad,
                top: pad,
                right: w - pad - 24.0,
                bottom: pad + 20.0,
            },
            sec_c,
        );
    }
    // Main numeric readout (click copies result!)
    let copied = rc
        .calc_state
        .copied_at
        .map(|ts| ts.elapsed().as_millis() < 900)
        .unwrap_or(false);
    let readout = if copied {
        rc.lang.t("widgets.copied")
    } else if rc.calc_state.is_error {
        rc.lang.t("widgets.error")
    } else {
        rc.calc_state.display.as_str()
    };
    draw_text_str(
        surface,
        readout,
        if compact {
            &fonts.sub_center
        } else if h >= 260.0 {
            &fonts.hero_center
        } else {
            &fonts.title_center
        },
        D2D_RECT_F {
            left: pad,
            top: pad
                + if compact {
                    1.0
                } else if h >= 260.0 {
                    22.0
                } else {
                    4.0
                },
            right: w - pad - if compact && rc.hovered { 22.0 } else { 0.0 },
            bottom: pad + disp_h,
        },
        if copied {
            t.accent
        } else if rc.calc_state.is_error {
            color_with_alpha(t.danger, a)
        } else {
            text_c
        },
    );

    // Keypad buttons
    for (act, r) in widget_action_rects_ex(rc.instance, w, h, rc.hovered) {
        if let WidgetHitAction::CalcKey(idx) = act {
            let key = CALC_KEYS.get(idx as usize).copied().unwrap_or("");
            let is_op = matches!(key, "÷" | "×" | "−" | "+" | "=");
            let is_top = matches!(key, "C" | "⌫" | "%");
            let hov = rc.hovered_action == Some(act);
            let bg = if key == "=" {
                color_with_alpha(if hov { t.accent_hover } else { t.accent }, 0.94 * a)
            } else if is_op {
                color_with_alpha(
                    if hov { t.accent_hover } else { t.accent_soft },
                    if hov { 0.92 * a } else { 0.85 * a },
                )
            } else if is_top {
                color_with_alpha(if hov { t.surface_hover } else { t.surface_idle }, 0.95 * a)
            } else {
                color_with_alpha(
                    if hov {
                        t.surface_hover
                    } else {
                        t.pill_glass_bg
                    },
                    0.92 * a,
                )
            };
            let key_r = t.radii.control.min((r.bottom - r.top) * 0.44);
            if let Ok(kb) = surface.get_or_create_brush(bg) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: r,
                        radiusX: key_r,
                        radiusY: key_r,
                    },
                    &kb,
                );
            }
            if is_op || hov {
                draw_specular_rim(surface, r, key_r, t, 0.55 * a);
            }
            let fg = if key == "=" || (is_op && hov) {
                contrasting_text_on(t.accent)
            } else if is_op {
                t.accent
            } else {
                text_c
            };
            draw_text_str(
                surface,
                key,
                if compact {
                    &fonts.micro_center
                } else {
                    &fonts.body_center
                },
                r,
                fg,
            );
        }
    }
}

// =========================================================================
// 11. PINNED LIVE WINDOW WIDGET (Rounded DWM Thumbnail overlay frame)
// =========================================================================
unsafe fn draw_pinned_window_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
    radius: f32,
) {
    let t = rc.tokens;
    let w = rc.width;
    let h = rc.height;
    let pad = 12.0;
    let text_c = color_with_alpha(t.text, 0.96 * a);
    let sec_c = color_with_alpha(t.text_secondary, 0.86 * a);
    let pin_live = rc.pin_status == PinnedLiveStatus::Live;

    // Header bar over the live DWM thumbnail clipped strictly to the card's outer rounded radius
    if pin_live && rc.hovered {
        let card_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: w - 0.5,
                bottom: h - 0.5,
            },
            radiusX: radius,
            radiusY: radius,
        };
        if let Ok(clip_geom) = surface.d2d_factory.CreateRoundedRectangleGeometry(&card_rr) {
            let mut lp = D2D1_LAYER_PARAMETERS1 {
                contentBounds: card_rr.rect,
                geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            surface.d2d_ctx.PushLayer(&lp, None);
            let hdr_bg = color_with_alpha(t.bg_primary, 0.78 * a);
            if let Ok(hb) = surface.get_or_create_brush(hdr_bg) {
                surface.d2d_ctx.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: w,
                        bottom: 36.0,
                    },
                    &hb,
                );
            }
            surface.d2d_ctx.PopLayer();
            std::mem::ManuallyDrop::drop(&mut lp.geometricMask);
        }
    }

    let label = if !rc.instance.pinned_title_hint.trim().is_empty() {
        rc.instance.pinned_title_hint.as_str()
    } else if !rc.instance.pinned_exe_path.trim().is_empty() {
        std::path::Path::new(&rc.instance.pinned_exe_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Pinned App")
    } else {
        rc.lang.t("widgets.kind_pinned_window")
    };

    if rc.hovered || !pin_live {
        draw_text_str(
            surface,
            label,
            &fonts.sub,
            D2D_RECT_F {
                left: pad,
                top: 9.0,
                right: w - 68.0,
                bottom: 29.0,
            },
            text_c,
        );
    }

    if rc.hovered {
        if let Some((_, tr)) = widget_action_rects_ex(rc.instance, w, h, true)
            .into_iter()
            .find(|(act, _)| *act == WidgetHitAction::PinToggleTopmost)
        {
            draw_text_str(
                surface,
                if rc.instance.pinned_topmost {
                    "●"
                } else {
                    "○"
                },
                &fonts.micro_center,
                tr,
                if rc.instance.pinned_topmost {
                    t.accent
                } else {
                    sec_c
                },
            );
        }
    }

    if !pin_live {
        let status_key = match rc.pin_status {
            PinnedLiveStatus::Minimized => Some("widgets.minimized"),
            PinnedLiveStatus::Closed => Some("widgets.window_closed"),
            _ => None,
        };
        if let Some(key) = status_key {
            draw_text_str(
                surface,
                rc.lang.t(key),
                &fonts.micro_center,
                D2D_RECT_F {
                    left: pad,
                    top: (h * 0.5 - 16.0).max(32.0),
                    right: w - pad,
                    bottom: h * 0.5 + 6.0,
                },
                sec_c,
            );
        }
        let br = pin_center_pick_rect(w, h);
        draw_pill_btn(
            surface,
            br,
            rc.lang.t("widgets.pick_window"),
            &fonts.micro_center,
            true,
            rc.hovered_action == Some(WidgetHitAction::PinPickWindow),
            t,
            a,
        );
    }
}
