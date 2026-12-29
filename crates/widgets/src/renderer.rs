use crate::battery_card::draw_battery_widget;
use crate::clock_card::draw_clock_widget;
use crate::media_card::draw_media_widget;
use crate::notif_card::draw_notifications_widget;
use crate::pinned_thumb::PinnedLiveStatus;
use crate::settings_modal::note_accent_color;
use crate::state::{
    calendar_cell, calendar_grid_area, calendar_nav_rects, checklist_progress, day_number,
    edit_remove_rect, edit_resize_rect, is_weekend_col, month_name, parse_note_checklist_line,
    pin_center_pick_rect, shift_year_month, short_weekday_from_iso, weekday_initials, weekday_mon0,
    weekday_name_mon0, widget_action_rects_ex, widget_lyrics_rect, widget_settings_gear_rect,
    CalcRuntimeState, CalendarGrid, ClockRuntimeState, WidgetHitAction, CALC_KEYS, CALENDAR_ROWS,
};
use glass_core::{ClockTheme, SurfaceRole, UiLang, WidgetInstance, WidgetKind, WidgetSize};
use glass_gfx::{
    color_with_alpha, contrasting_text_on, draw_beat_reactive_rim_duo_intensity,
    draw_liquid_glass_card, draw_specular_rim, draw_synchronized_soundwave, draw_vec_check,
    draw_vec_chevron_left, draw_vec_chevron_right, draw_vec_gear, draw_vec_refresh,
    resolve_visualizer_duo_colors, temperature_color, DesignTokens, FontWeight, GfxSurface,
    IconBitmap, TextAlign, WEATHER_CLOUD,
};
use glass_win_shell::{
    BatteryDetails, LocalDateTime, MediaTrackInfo, WeatherIconKind, WeatherSnapshot,
};
use std::cell::RefCell;
use std::f32::consts::PI;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1RoundedRectangleGeometry, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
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

type GeomCacheKey = (u64, i32, i32, i32, i32, i32);
const MAX_WIDGET_GEOM_CACHE: usize = 24;

thread_local! {
    static WIDGET_FONTS: RefCell<Option<WidgetFonts>> = const { RefCell::new(None) };
    static WIDGET_GEOM_CACHE: RefCell<Vec<(GeomCacheKey, ID2D1RoundedRectangleGeometry)>> =
        const { RefCell::new(Vec::new()) };
}

pub fn clear_widget_font_cache() {
    WIDGET_FONTS.with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut() {
            *g = None;
        }
    });
    WIDGET_GEOM_CACHE.with(|slot| {
        if let Ok(mut g) = slot.try_borrow_mut() {
            g.clear();
        }
    });
}

pub(crate) fn get_or_create_rounded_rect_geom(
    surface: &GfxSurface,
    rr: D2D1_ROUNDED_RECT,
) -> Option<ID2D1RoundedRectangleGeometry> {
    let gen = surface.generation();
    let q = |v: f32| (v * 2.0).round() as i32;
    let key: GeomCacheKey = (
        gen,
        q(rr.rect.left),
        q(rr.rect.top),
        q(rr.rect.right - rr.rect.left),
        q(rr.rect.bottom - rr.rect.top),
        q(rr.radiusX),
    );
    let cached = WIDGET_GEOM_CACHE.with(|slot| {
        let Ok(mut cache) = slot.try_borrow_mut() else {
            return None;
        };
        cache.retain(|(k, _)| k.0 == gen);
        if let Some(pos) = cache.iter().position(|(k, _)| *k == key) {
            let entry = cache.remove(pos);
            let cloned = entry.1.clone();
            cache.push(entry);
            return Some(cloned);
        }
        None
    });
    if cached.is_some() {
        return cached;
    }
    // SAFETY: Valid D2D factory owned on the UI thread; geometry is cached & dropped in
    // `clear_widget_font_cache()` before GPU teardown.
    let geom = unsafe {
        surface
            .d2d_factory
            .CreateRoundedRectangleGeometry(&rr)
            .ok()?
    };
    WIDGET_GEOM_CACHE.with(|slot| {
        if let Ok(mut cache) = slot.try_borrow_mut() {
            if cache.len() >= MAX_WIDGET_GEOM_CACHE {
                cache.remove(0);
            }
            cache.push((key, geom.clone()));
        }
    });
    Some(geom)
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
                    .create_font_ex(
                        34.0 * txt_scale,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                hero_center: surface
                    .create_font_ex(
                        32.0 * txt_scale,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
                title: surface
                    .create_font_ex(
                        glass_core::T_TITLE * txt_scale,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                title_center: surface
                    .create_font_ex(
                        glass_core::T_TITLE * txt_scale,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
                body: surface
                    .create_font_ex(
                        glass_core::T_BODY * txt_scale,
                        FontWeight::Regular,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                body_center: surface
                    .create_font_ex(
                        glass_core::T_BODY * txt_scale,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
                sub: surface
                    .create_font_ex(
                        glass_core::T_CAPTION * txt_scale,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                sub_center: surface
                    .create_font_ex(
                        glass_core::T_CAPTION * txt_scale,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .ok()?,
                sub_trailing: surface
                    .create_font_ex(
                        glass_core::T_CAPTION * txt_scale,
                        FontWeight::Medium,
                        TextAlign::Trailing,
                        rtl,
                    )
                    .ok()?,
                micro: surface
                    .create_font_ex(
                        glass_core::T_CAPTION * txt_scale,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                    )
                    .ok()?,
                micro_center: surface
                    .create_font_ex(
                        glass_core::T_CAPTION * txt_scale,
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

#[derive(Clone, Copy)]
pub struct WidgetRenderContext<'a> {
    pub instance: &'a WidgetInstance,
    pub width: f32,
    pub height: f32,
    pub opacity: f32,
    pub cal_month_offset: i32,
    /// Day of the shown month the user pressed.
    pub cal_selected: Option<u32>,
    pub photo_index: usize,
    pub hovered: bool,
    pub hovered_action: Option<WidgetHitAction>,
    pub pressed_action: Option<WidgetHitAction>,
    pub dragging: bool,
    pub locked: bool,
    /// Desktop Edit Mode: the content rests, only the "−" badge and the corner handle respond.
    pub editing: bool,
    pub lang: UiLang,
    pub tokens: &'a DesignTokens,
    pub now: &'a LocalDateTime,
    pub clock_24h: bool,
    pub clock_state: &'a ClockRuntimeState,
    pub calc_state: &'a CalcRuntimeState,
    pub pin_status: PinnedLiveStatus,
    pub battery: &'a BatteryDetails,
    pub media: Option<&'a MediaTrackInfo>,
    /// Where the track is now, or where a drag on the progress bar would put it.
    pub media_position_secs: f32,
    pub media_seeking: bool,
    /// Cards the user cleared, and the one opened to its full text.
    pub notif_hidden: &'a [String],
    pub notif_open: Option<u8>,
    /// The shared lyrics settings.
    pub lyrics: glass_core::LyricsPrefs,
    pub media_viz_enabled: bool,
    pub media_beat_border: bool,
    pub media_beat_intensity: f32,
    pub media_viz_palette: glass_core::VisualizerPalette,
    pub media_viz_duo: Option<[[u8; 3]; 2]>,
    pub media_viz_bars: &'a [f32; 24],
    pub media_viz_pulse: f32,
    pub(crate) layer: CardLayer<'a>,
    pub media_art: Option<&'a IconBitmap>,
    pub media_accent: Option<D2D1_COLOR_F>,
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
    let frame = surface.begin_frame_guard();
    render_widget_card_content(surface, rc);
    // The next repaint can be a minute away: a dropped one would leave the old theme on screen.
    frame.finish_always_shown(surface)
}

/// Place and number of the visualizer bars inside a media card.
type BarsSlot = std::cell::Cell<Option<(D2D_RECT_F, usize)>>;

/// Which part of a card to paint. Music moves only the glow, the rim and the bars of a media card,
/// so [`render_media_frame`] keeps the rest as two pictures: one below the glow, one above it.
#[derive(Clone, Copy)]
pub(crate) enum CardLayer<'a> {
    All,
    Card,
    /// Everything above the glow. The bars are not painted, their place goes into the slot.
    Content(&'a BarsSlot),
}

pub(crate) struct MediaLayers {
    card: glass_gfx::FrameSnapshot,
    content: glass_gfx::FrameSnapshot,
    bars: Option<(D2D_RECT_F, usize)>,
}

impl MediaLayers {
    fn capture(surface: &GfxSurface, rc: &WidgetRenderContext<'_>) -> windows::core::Result<Self> {
        draw_widget_card(
            surface,
            &WidgetRenderContext {
                layer: CardLayer::Card,
                ..*rc
            },
        );
        let card = surface.capture_frame(surface.height_px())?;
        surface.clear_frame();
        let bars = BarsSlot::new(None);
        draw_widget_card(
            surface,
            &WidgetRenderContext {
                layer: CardLayer::Content(&bars),
                ..*rc
            },
        );
        let content = surface.capture_frame(surface.height_px())?;
        Ok(Self {
            card,
            content,
            bars: bars.get(),
        })
    }
}

/// Paints one visualizer frame of a media card: the glow, the rim and the bars are new, the rest
/// comes from `layers`. Returns the layers for the next frame.
pub(crate) fn render_media_frame(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    layers: Option<MediaLayers>,
) -> windows::core::Result<MediaLayers> {
    let frame = surface.begin_frame_guard();
    let layers = match layers
        .filter(|l| surface.snapshot_is_current(&l.card) && surface.snapshot_is_current(&l.content))
    {
        Some(layers) => layers,
        None => MediaLayers::capture(surface, rc)?,
    };
    let a = rc.opacity.clamp(0.45, 1.0);
    surface.draw_snapshot(&layers.card);
    draw_media_glow(surface, rc, a);
    surface.draw_snapshot_over(&layers.content);
    if let Some((area, n_bars)) = layers.bars {
        draw_media_bars(surface, rc, area, n_bars, a);
    }
    // Not `finish_immediate`: it drops the frame while the GPU is busy with an open Island, and
    // only one in four of these reached the screen.
    frame.finish_always_shown(surface)?;
    Ok(layers)
}

/// Renders a widget's full Liquid Glass card and body inside an existing D2D `BeginDraw`/`EndDraw`
/// pair so both live desktop widget windows and the Widget Gallery miniature preview share the
/// exact same vector layout and typography.
pub(crate) fn render_widget_card_content(surface: &GfxSurface, rc: &WidgetRenderContext<'_>) {
    if !rc.editing {
        draw_widget_card(surface, rc);
        return;
    }
    let resting = WidgetRenderContext {
        hovered: false,
        hovered_action: None,
        pressed_action: None,
        ..*rc
    };
    draw_widget_card(surface, &resting);
    unsafe { draw_edit_controls(surface, rc) };
}

/// Size of the resting content inside its card while the desktop is being edited.
const EDIT_CONTENT_SCALE: f32 = 0.86;

/// "−" badge and corner handle of Desktop Edit Mode.
unsafe fn draw_edit_controls(surface: &GfxSurface, rc: &WidgetRenderContext<'_>) {
    let t = rc.tokens;
    let ctx = &surface.d2d_ctx;
    let r = edit_remove_rect();
    let (cx, cy) = ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
    let hot = rc.hovered_action == Some(WidgetHitAction::EditRemove);
    let pressed = rc.pressed_action == Some(WidgetHitAction::EditRemove);
    let rad = (r.right - r.left) * if pressed { 0.36 } else { 0.4 };
    let (fill, ink) = if hot {
        (t.danger, contrasting_text_on(t.danger))
    } else {
        (
            D2D1_COLOR_F {
                a: 0.94,
                ..t.popover_bg
            },
            t.text,
        )
    };
    if let Ok(b) = surface.get_or_create_brush(fill) {
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: rad,
                radiusY: rad,
            },
            &b,
        );
    }
    if let Ok(b) = surface.get_or_create_brush(ink) {
        ctx.DrawLine(
            D2D_POINT_2F { x: cx - 4.5, y: cy },
            D2D_POINT_2F { x: cx + 4.5, y: cy },
            &b,
            1.8,
            None,
        );
    }
    if rc.instance.kind.supported_sizes().len() < 2 {
        return;
    }
    // The handle hugs the corner: one quarter of a concentric rounded rectangle.
    let h = edit_resize_rect(rc.width, rc.height);
    let inset = 6.0;
    let radius = (rc.instance.size.corner_radius_for(t.radii.scale) - inset).max(4.0);
    let ink = if rc.hovered_action == Some(WidgetHitAction::ResizeNext) {
        t.accent
    } else {
        color_with_alpha(t.text, 0.72)
    };
    if let Ok(b) = surface.get_or_create_brush(ink) {
        ctx.PushAxisAlignedClip(&h, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: inset,
                    top: inset,
                    right: rc.width - inset,
                    bottom: rc.height - inset,
                },
                radiusX: radius,
                radiusY: radius,
            },
            &b,
            3.0,
            None,
        );
        ctx.PopAxisAlignedClip();
    }
}

fn draw_widget_card(surface: &GfxSurface, rc: &WidgetRenderContext<'_>) {
    let t = rc.tokens;
    let a = rc.opacity.clamp(0.45, 1.0);
    let rtl = rc.lang.is_rtl();
    let Some(fonts) = acquire_fonts(surface, t, rtl) else {
        return;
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

    unsafe {
        let ctx = &surface.d2d_ctx;
        // Base Liquid Glass card surface with canonical DesktopWidget legibility floor
        // (`>= 0.36` Dark `#1A1A1C`, `>= 0.56` Light `#F5F6F8`).
        if matches!(rc.layer, CardLayer::Content(_)) {
            // The card is in the layer below.
        } else if pin_live {
            // Draw outer Liquid Glass bezel then punch a concentric `rgba(0,0,0,0)` aperture so
            // the live DWM mirror behind `overlay_hwnd` stays razor-sharp and completely unoccluded!
            draw_liquid_glass_card(surface, full, radius, t, rc.hovered && !rc.locked, false, a);
            let inner_pad = (rc.width.min(rc.height) * 0.05).round().clamp(6.0, 12.0);
            let inner_r = (radius - inner_pad).max(6.0);
            let inner = D2D_RECT_F {
                left: inner_pad,
                top: inner_pad,
                right: (rc.width - inner_pad).max(inner_pad + 16.0),
                bottom: (rc.height - inner_pad).max(inner_pad + 16.0),
            };
            if let Ok(clear_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }) {
                ctx.SetPrimitiveBlend(
                    windows::Win32::Graphics::Direct2D::D2D1_PRIMITIVE_BLEND_COPY,
                );
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: inner,
                        radiusX: inner_r,
                        radiusY: inner_r,
                    },
                    &clear_b,
                );
                ctx.SetPrimitiveBlend(
                    windows::Win32::Graphics::Direct2D::D2D1_PRIMITIVE_BLEND_SOURCE_OVER,
                );
            }
            draw_specular_rim(surface, inner, inner_r, t, 0.52 * a);
        } else {
            draw_liquid_glass_card(surface, full, radius, t, rc.hovered && !rc.locked, false, a);
            let floor_a = if t.dark {
                SurfaceRole::DesktopWidget
                    .alpha(true, t.glass_preset, 0.36)
                    .max(0.36)
            } else {
                let density = ((t.effects.glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
                SurfaceRole::DesktopWidget.alpha(false, t.glass_preset, density)
            };
            let current_a = t.card.a;
            if current_a < floor_a {
                // Light: the boost composites over the card, so solve for the combined alpha.
                let gap = if t.dark {
                    floor_a - current_a
                } else {
                    (floor_a - current_a) / (1.0 - current_a)
                };
                let boost = gap.clamp(0.0, 0.55) * a;
                let base_col = if t.dark {
                    D2D1_COLOR_F {
                        r: 26.0 / 255.0,
                        g: 26.0 / 255.0,
                        b: 28.0 / 255.0,
                        a: boost,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 245.0 / 255.0,
                        g: 246.0 / 255.0,
                        b: 248.0 / 255.0,
                        a: boost,
                    }
                };
                if let Ok(fb) = surface.get_or_create_brush(base_col) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: full.left + 1.0,
                                top: full.top + 1.0,
                                right: full.right - 1.0,
                                bottom: full.bottom - 1.0,
                            },
                            radiusX: (radius - 1.0).max(4.0),
                            radiusY: (radius - 1.0).max(4.0),
                        },
                        &fb,
                    );
                }
            }
        }

        if matches!(rc.layer, CardLayer::Card) {
            return;
        }

        // While editing the content steps back a little, which also clears the "−" corner.
        let mut unscaled = windows::Foundation::Numerics::Matrix3x2::identity();
        ctx.GetTransform(&mut unscaled);
        if rc.editing && !pin_live {
            let (cx, cy) = (rc.width * 0.5, rc.height * 0.5);
            let shrink = windows::Foundation::Numerics::Matrix3x2 {
                M11: EDIT_CONTENT_SCALE,
                M12: 0.0,
                M21: 0.0,
                M22: EDIT_CONTENT_SCALE,
                M31: cx * (1.0 - EDIT_CONTENT_SCALE),
                M32: cy * (1.0 - EDIT_CONTENT_SCALE),
            };
            ctx.SetTransform(&(shrink * unscaled));
        }
        match rc.instance.kind {
            WidgetKind::Clock => draw_clock_widget(surface, rc, &fonts, a),
            WidgetKind::Calendar => draw_calendar_widget(surface, rc, &fonts, a),
            WidgetKind::Weather => draw_weather_widget(surface, rc, &fonts, a),
            WidgetKind::Battery => draw_battery_widget(surface, rc, &fonts, a),
            WidgetKind::Notes => draw_notes_widget(surface, rc, &fonts, a, radius),
            WidgetKind::Photos => draw_photos_widget(surface, rc, &fonts, a, radius),
            WidgetKind::Notifications => draw_notifications_widget(surface, rc, &fonts, a),
            WidgetKind::Media => {
                draw_media_widget(surface, rc, &fonts, a);
                draw_page_dots(surface, rc, a);
            }
            WidgetKind::Stack => draw_stack_widget(surface, rc, &fonts, a, radius),
            WidgetKind::Calculator => draw_calculator_widget(surface, rc, &fonts, a),
            WidgetKind::PinnedWindow => draw_pinned_window_widget(surface, rc, &fonts, a, radius),
        }

        ctx.SetTransform(&unscaled);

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
            let lyrics = (rc.lyrics.enabled && rc.instance.has_lyrics_view()).then(|| {
                let place = widget_lyrics_rect(rc.instance, rc.width);
                (place, WidgetHitAction::MediaLyrics)
            });
            let gear = (
                widget_settings_gear_rect(rc.instance, rc.width),
                WidgetHitAction::OpenSettings,
            );
            for (gr, action) in lyrics.into_iter().chain([gear]) {
                let gear_hov = rc.hovered_action == Some(action)
                    || (action == WidgetHitAction::MediaLyrics && rc.instance.media_lyrics);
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
                let draw_icon = if action == WidgetHitAction::MediaLyrics {
                    glass_gfx::draw_vec_lyrics
                } else {
                    draw_vec_gear
                };
                let _ = draw_icon(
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
        }

        // Subtle drag highlight ring when actively repositioning.
        // Only redraw the outer specular rim when clipped full-bleed photo or Notes header painted over it
        // (`draw_liquid_glass_card` already renders the specular rim for every other widget).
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
        } else if (eff_kind == WidgetKind::Photos && rc.photo_bitmap.is_some())
            || eff_kind == WidgetKind::Notes
        {
            draw_specular_rim(
                surface,
                full,
                radius,
                t,
                if rc.hovered { 0.95 * a } else { 0.72 * a },
            );
        }
    }
}

pub(crate) unsafe fn draw_text_str(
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

pub(crate) unsafe fn draw_analog_dial(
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
    // A large dial reads by its numbers, a small one by twelve ticks.
    if radius >= 52.0 {
        if let Ok(tick) = surface.get_or_create_brush(minor_c) {
            for i in 0..60 {
                let ang = i as f32 * (PI / 30.0) - PI * 0.5;
                let inner = radius - if i % 5 == 0 { 6.0 } else { 4.0 };
                let point = |r: f32| D2D_POINT_2F {
                    x: cx + ang.cos() * r,
                    y: cy + ang.sin() * r,
                };
                ctx.DrawLine(point(inner), point(radius - 2.0), &tick, 1.0, None);
            }
        }
        let size = (radius * 0.17).max(glass_core::T_CAPTION);
        let ring = radius - size * 1.3;
        let half = size * 0.9;
        for n in 1..=12u16 {
            let ang = f32::from(n) * (PI / 6.0) - PI * 0.5;
            let (x, y) = (cx + ang.cos() * ring, cy + ang.sin() * ring);
            surface.draw_tabular_line(
                &n.to_string(),
                size,
                FontWeight::Medium,
                TextAlign::Center,
                false,
                D2D_RECT_F {
                    left: x - half,
                    top: y - half,
                    right: x + half,
                    bottom: y + half,
                },
                major_c,
            );
        }
    } else if let (Ok(major_b), Ok(minor_b)) = (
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
        weekday_mon0(rc.now.year as i32, rc.now.month as u32, rc.now.day as u32),
        rc.lang,
    );
    let text_c = color_with_alpha(t.text, 0.98 * a);
    let sec_c = color_with_alpha(t.text_secondary, 0.88 * a);
    let weekend_c = if t.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.84 * a,
        }
    } else {
        color_with_alpha(t.text, 0.78 * a)
    };
    let spillover_c = if t.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.34 * a,
        }
    } else {
        color_with_alpha(t.text, 0.32 * a)
    };
    // Blue accent circle active day matching Sheet 07 (Columns 1 & 3 Card 7F)
    let active_day_c = color_with_alpha(t.accent, 0.96 * a);
    let active_day_fg = color_with_alpha(contrasting_text_on(t.accent), 0.99 * a);
    let red_c = text_c;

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
    // A pressed day takes the header: its date and how many days away it is.
    let picked = rc.cal_selected.map(|day| {
        let away = day_number(view_y, grid.month, day)
            - day_number(rc.now.year.into(), rc.now.month.into(), rc.now.day.into());
        let date = format!("{day:02}.{:02}", grid.month);
        let count = if away > 0 {
            format!("+{away}")
        } else {
            away.to_string()
        };
        (day, date, count)
    });

    let draw_nav_header = |title_text: &str, large_font: bool| {
        let picked_title = picked.as_ref().map(|(day, date, count)| {
            if large_font {
                let weekday = weekday_name_mon0(weekday_mon0(view_y, grid.month, *day), rc.lang);
                format!("{weekday}  ·  {date}  ·  {count}")
            } else {
                format!("{date}  ·  {count}")
            }
        });
        let title_text = picked_title.as_deref().unwrap_or(title_text);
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
                            radiusX: t.radii.control,
                            radiusY: t.radii.control,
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
                weekend_c
            } else {
                color_with_alpha(t.text_secondary, 0.68 * a)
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
        for row in 0..CALENDAR_ROWS {
            for col in 0..7 {
                let idx = row * 7 + col;
                let cell_r = calendar_cell(area, large, idx);
                let cx = (cell_r.left + cell_r.right) * 0.5;
                let cy = (cell_r.top + cell_r.bottom) * 0.5;
                let row_h = cell_r.bottom - cell_r.top;

                if let Some(day) = grid.cells[idx] {
                    let is_today = grid.today == Some(day);
                    if is_today {
                        let rad = (col_w.min(row_h) * 0.44).clamp(7.5, 16.0);
                        if let Ok(rb) = surface.get_or_create_brush(active_day_c) {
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
                    let hit = rc.hovered_action == Some(WidgetHitAction::CalendarCell(idx as u8));
                    if !is_today && (hit || rc.cal_selected == Some(day)) {
                        let rad = (col_w.min(row_h) * 0.44).clamp(7.5, 16.0);
                        let ring = D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: rad,
                            radiusY: rad,
                        };
                        if rc.cal_selected == Some(day) {
                            if let Ok(b) = surface.get_or_create_brush(active_day_c) {
                                surface.d2d_ctx.DrawEllipse(&ring, &b, 1.5, None);
                            }
                        } else if let Ok(b) =
                            surface.get_or_create_brush(color_with_alpha(t.surface_hover, 0.9 * a))
                        {
                            surface.d2d_ctx.FillEllipse(&ring, &b);
                        }
                    }

                    let txt_c = if is_today {
                        active_day_fg
                    } else if hi_weekends && is_weekend_col(col, sunday_first) {
                        weekend_c
                    } else {
                        text_c
                    };
                    surface.draw_tabular_line(
                        &day.to_string(),
                        if large { 12.0 } else { 10.2 },
                        if is_today {
                            FontWeight::Bold
                        } else {
                            FontWeight::Medium
                        },
                        TextAlign::Center,
                        false,
                        cell_r,
                        txt_c,
                    );
                } else if let Some((sp_day, _)) = grid.spillover[idx] {
                    surface.draw_tabular_line(
                        &sp_day.to_string(),
                        if large { 11.5 } else { 9.8 },
                        FontWeight::Regular,
                        TextAlign::Center,
                        false,
                        cell_r,
                        spillover_c,
                    );
                }
            }
        }
    };

    let (grid_area, large_grid) = calendar_grid_area(rc.instance.size, w, h);
    match rc.instance.size {
        WidgetSize::Small => {
            draw_nav_header(&format!("{} {}", m_name.to_uppercase(), grid.year), false);
            draw_month_grid(grid_area, large_grid);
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
            draw_month_grid(grid_area, large_grid);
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
            draw_month_grid(grid_area, large_grid);
        }
        _ => {
            // Large (4×4) & ExtraLarge (6×4)
            draw_nav_header(&format!("{} {}  ·  {}", m_name, grid.year, today_wd), true);
            draw_month_grid(grid_area, large_grid);
        }
    }
}

/// The weather icon in the ink of the weather card.
fn draw_weather_icon(
    surface: &GfxSurface,
    t: &DesignTokens,
    kind: WeatherIconKind,
    cx: f32,
    cy: f32,
    size: f32,
    a: f32,
) {
    let cloud = color_with_alpha(if t.dark { WEATHER_CLOUD } else { t.text }, 0.95 * a);
    glass_gfx::draw_weather_icon(surface, kind, cx, cy, size, cloud);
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

    // Subtle refresh icon on hover next to universal Settings Gear (non-Mini)
    if !rc.instance.size.is_compact() && rc.hovered {
        let rr = D2D_RECT_F {
            left: w - 62.0,
            top: 10.0,
            right: w - 38.0,
            bottom: 34.0,
        };
        let hov_ref = rc.hovered_action == Some(WidgetHitAction::WeatherRefresh);
        if hov_ref {
            if let Ok(rb) = surface.get_or_create_brush(color_with_alpha(t.surface_hover, a)) {
                surface.d2d_ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: rr,
                        radiusX: t.radii.card,
                        radiusY: t.radii.card,
                    },
                    &rb,
                );
            }
        }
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
                            t,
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
                        t,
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
            t,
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
        draw_weather_icon(surface, t, ws.icon_kind(), w * 0.5, 28.0, 24.0, a);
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
                t,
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
            draw_weather_icon(
                surface,
                t,
                ws.icon_kind(),
                pad + 14.0,
                h - pad - 38.0,
                22.0,
                a,
            );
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
                t,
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
                        t,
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
            draw_weather_icon(
                surface,
                t,
                ws.icon_kind(),
                w - pad - 24.0,
                pad + 48.0,
                28.0,
                a,
            );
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
                        t,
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
            draw_weather_icon(
                surface,
                t,
                ws.icon_kind(),
                w - pad - 34.0,
                pad + 38.0,
                38.0,
                a,
            );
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

    // Seamless top accent glow fading cleanly to 0% alpha into neutral crystal (zero hard seam!)
    let base_acc = note_accent_color(rc.instance.note_accent);
    let glow_top = D2D1_COLOR_F {
        r: base_acc.r,
        g: base_acc.g,
        b: base_acc.b,
        a: if t.dark { 0.16 * a } else { 0.20 * a },
    };
    let glow_mid = D2D1_COLOR_F {
        r: base_acc.r,
        g: base_acc.g,
        b: base_acc.b,
        a: if t.dark { 0.04 * a } else { 0.06 * a },
    };
    let glow_bot = D2D1_COLOR_F {
        r: base_acc.r,
        g: base_acc.g,
        b: base_acc.b,
        a: 0.0,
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
    if let Some(clip_geom) = get_or_create_rounded_rect_geom(surface, card_rr) {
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
        let fade_bottom = (h * 0.72).max(hdr_h + 24.0);
        if let Ok(gb) = surface.get_or_create_vertical_gradient3(
            glow_top,
            0.42,
            glow_mid,
            glow_bot,
            0.0,
            fade_bottom,
        ) {
            surface.d2d_ctx.FillRectangle(
                &D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: w,
                    bottom: fade_bottom,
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
            } else if rc.instance.note_others.is_empty() {
                w - 72.0
            } else {
                w - 114.0
            },
            bottom: hdr_h - 2.0,
        },
        text_c,
    );
    // "2/3": tap to show the next note.
    if !rc.instance.size.is_compact() && !rc.instance.note_others.is_empty() {
        let count = rc.instance.note_others.len() + 1;
        draw_text_str(
            surface,
            &format!("{}/{count}", rc.instance.note_index.min(count - 1) + 1),
            &fonts.sub_center,
            D2D_RECT_F {
                left: w - 110.0,
                top: 10.0,
                right: w - 70.0,
                bottom: 34.0,
            },
            if rc.hovered_action == Some(WidgetHitAction::NoteNext) {
                text_c
            } else {
                sec_c
            },
        );
    }
    // Subtle edit glyph "✎" with clear 8 DIP breathing gap before top-right hover Settings Gear
    if !rc.instance.size.is_compact() {
        let _ = glass_gfx::draw_vec_pencil(
            surface,
            w - 54.0,
            22.0,
            13.0,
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
    let (done, all) = checklist_progress(&rc.instance.note_text);
    if all > 0 && !rc.instance.size.is_compact() {
        let mut bar = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: pad,
                top: hdr_h + 1.0,
                right: w - pad,
                bottom: hdr_h + 4.0,
            },
            radiusX: 1.5,
            radiusY: 1.5,
        };
        if let Ok(b) = surface.get_or_create_brush(color_with_alpha(t.text, 0.10 * a)) {
            surface.d2d_ctx.FillRoundedRectangle(&bar, &b);
        }
        if done > 0 {
            let full = bar.rect.right - bar.rect.left;
            bar.rect.right = bar.rect.left + full * done as f32 / all as f32;
            if let Ok(b) = surface.get_or_create_brush(color_with_alpha(t.accent, a)) {
                surface.d2d_ctx.FillRoundedRectangle(&bar, &b);
            }
        }
    }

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
// 8. MEDIA WIDGET (Liquid Glass Now Playing + floating audio visualizer)
// =========================================================================
pub(crate) fn media_accent(rc: &WidgetRenderContext<'_>) -> D2D1_COLOR_F {
    let t = rc.tokens;
    if t.effects.high_contrast {
        t.accent
    } else {
        rc.media_accent.unwrap_or(t.accent)
    }
}

fn media_is_playing(rc: &WidgetRenderContext<'_>) -> bool {
    rc.media.is_some_and(|m| m.has_track() && m.is_playing)
}

/// The part of a media card under its content that moves with the beat: the tint and the rim.
pub(crate) fn draw_media_glow(surface: &GfxSurface, rc: &WidgetRenderContext<'_>, a: f32) {
    let t = rc.tokens;
    let (w, h) = (rc.width, rc.height);
    let accent = media_accent(rc);
    let is_playing = media_is_playing(rc);
    // The rim has its own switch: it beats with the visualizer off too.
    let beat = if is_playing {
        rc.media_viz_pulse.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let pulse = if rc.media_viz_enabled { beat } else { 0.0 };

    // Subtle cover-tinted ambient wash modulated via `SetOpacity` (zero brush cache churn on pulse!)
    if let Ok(gb) = surface.get_or_create_vertical_gradient(
        color_with_alpha(accent, if t.dark { 0.28 } else { 0.16 }),
        color_with_alpha(accent, 0.0),
        0.5,
        h * 0.72,
    ) {
        let _bg_op =
            GfxSurface::with_brush_opacity(&gb, (a * (0.82 + 0.36 * pulse)).clamp(0.0, 1.0));
        let rad = rc.instance.size.corner_radius_for(t.radii.scale);
        let card_rect = D2D_RECT_F {
            left: 0.5,
            top: 0.5,
            right: w - 0.5,
            bottom: h - 0.5,
        };
        // SAFETY: Called inside a frame of this surface, the brush belongs to its device.
        unsafe {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: card_rect,
                    radiusX: rad,
                    radiusY: rad,
                },
                &gb,
            )
        };
        let (duo_start, duo_end) = glass_gfx::resolve_visualizer_duo_colors(
            rc.media_viz_palette,
            rc.media_accent,
            None,
            t.accent,
            rc.media_viz_duo,
        );
        draw_beat_reactive_rim_duo_intensity(
            surface,
            card_rect,
            rad,
            duo_start,
            duo_end,
            beat,
            rc.media_beat_border && is_playing,
            t,
            rc.media_beat_intensity,
        );
    }
}

/// Smooth bell-shaped soundwave of a media card.
pub(crate) fn draw_media_bars(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    area: D2D_RECT_F,
    n_bars: usize,
    a: f32,
) {
    let count = n_bars.min(28);
    let mut resampled = [0.0_f32; 28];
    let denom = count.saturating_sub(1).max(1) as f32;
    for (i, slot) in resampled.iter_mut().take(count).enumerate() {
        let u = i as f32 / denom;
        let src_pos = u * 23.0;
        let s0 = (src_pos.floor() as usize).min(23);
        let s1 = (s0 + 1).min(23);
        let frac = src_pos - s0 as f32;
        let raw =
            (rc.media_viz_bars[s0] * (1.0 - frac) + rc.media_viz_bars[s1] * frac).clamp(0.0, 1.0);
        // Hanning envelope: low at both ends, full in the middle.
        let hanning = 0.14 + 0.86 * (0.5 * (1.0 - (std::f32::consts::TAU * u).cos()));
        *slot = (raw * hanning).clamp(0.0, 1.0);
    }
    let (c_left, c_right) = resolve_visualizer_duo_colors(
        rc.media_viz_palette,
        rc.media_accent,
        None,
        media_accent(rc),
        rc.media_viz_duo,
    );
    draw_synchronized_soundwave(
        surface,
        area,
        &resampled[..count],
        1.0,
        media_is_playing(rc),
        c_left,
        c_right,
        rc.tokens.text,
        a,
    );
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

    draw_page_dots(surface, rc, a);
}

/// The dots on the right edge, one for every card of a stack.
unsafe fn draw_page_dots(surface: &GfxSurface, rc: &WidgetRenderContext<'_>, a: f32) {
    let (shown, count) = rc.instance.page();
    let (x, y) = (rc.width - 10.5, rc.height * 0.5);
    // Room for half a capsule and the rounded corner at each end.
    let max_len = rc.height - 28.0;
    if let Err(e) = glass_gfx::draw_page_dots(surface, x, y, shown, count, max_len, rc.tokens, a) {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Warn,
            "widgets",
            &format!("Cannot draw page dots: {e}"),
        );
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
        if let Some(clip_geom) = get_or_create_rounded_rect_geom(surface, rr) {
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
            if rc.photo_count > 1 && !rc.instance.size.is_compact() {
                let pill = D2D_RECT_F {
                    left: w * 0.5 - 28.0,
                    top: h - 30.0,
                    right: w * 0.5 + 28.0,
                    bottom: h - 10.0,
                };
                if let Ok(b) = surface.get_or_create_brush(glass_pill) {
                    surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: pill,
                            radiusX: 10.0,
                            radiusY: 10.0,
                        },
                        &b,
                    );
                }
                let place = format!("{} / {}", rc.photo_index + 1, rc.photo_count);
                draw_text_str(surface, &place, &fonts.micro_center, pill, white);
            }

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
                        let _ = glass_gfx::draw_vec_plus(surface, cx, cy, 14.0, white);
                    }
                    _ => {}
                }
            }
        }
    } else {
        let text_c = color_with_alpha(t.text, 0.92 * a);
        let top = (h * 0.5 - 38.0).max(8.0);
        let _ =
            glass_gfx::draw_vec_plus(surface, w * 0.5, (top + h * 0.5 + 2.0) * 0.5, 28.0, text_c);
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

unsafe fn draw_calculator_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    _fonts: &WidgetFonts,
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

    // Expression / history line (right-aligned tabular matching Sheet 07)
    if !rc.calc_state.history.is_empty() && h >= 260.0 {
        surface.draw_tabular_line(
            &rc.calc_state.history,
            glass_core::T_CAPTION,
            FontWeight::Regular,
            TextAlign::Trailing,
            false,
            D2D_RECT_F {
                left: pad,
                top: pad,
                right: w - pad - if rc.hovered { 26.0 } else { 0.0 },
                bottom: pad + 18.0,
            },
            sec_c,
        );
    }
    // Main numeric readout (click copies result!) — right-aligned tabular numerals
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
    let readout_sz = if compact {
        14.0
    } else if h >= 260.0 {
        34.0
    } else {
        22.0
    };
    surface.draw_tabular_line(
        readout,
        readout_sz,
        FontWeight::SemiBold,
        TextAlign::Trailing,
        false,
        D2D_RECT_F {
            left: pad,
            top: pad
                + if compact {
                    1.0
                } else if h >= 260.0 {
                    20.0
                } else {
                    4.0
                },
            right: w
                - pad
                - if rc.hovered {
                    if compact {
                        22.0
                    } else {
                        26.0
                    }
                } else {
                    0.0
                },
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

    // Round keys: digits in quiet ink, operators in soft accent, one solid key for `=`.
    for (act, r) in widget_action_rects_ex(rc.instance, w, h, rc.hovered) {
        if let WidgetHitAction::CalcKey(idx) = act {
            let key = CALC_KEYS.get(idx as usize).copied().unwrap_or("");
            let is_eq = key == "=";
            let is_op = matches!(key, "÷" | "×" | "−" | "+");
            let is_top = matches!(key, "C" | "⌫" | "%");
            let hov = rc.hovered_action == Some(act);
            let pr = rc.pressed_action == Some(act);
            let dr = if pr {
                D2D_RECT_F {
                    left: r.left + 1.0,
                    top: r.top + 1.0,
                    right: r.right - 1.0,
                    bottom: r.bottom - 1.0,
                }
            } else {
                r
            };
            let level = if pr {
                0.22
            } else if hov {
                0.18
            } else {
                0.0
            };
            let bg = if is_eq {
                let fill = if hov { t.accent_hover } else { t.accent };
                color_with_alpha(fill, if pr { 0.82 * a } else { a })
            } else if is_op {
                color_with_alpha(t.accent, (0.24_f32).max(level + 0.14) * a)
            } else {
                let rest = if is_top { 0.14 } else { 0.08 };
                color_with_alpha(t.text, (rest + level * 0.5) * a)
            };
            let key_r = (dr.bottom - dr.top).min(dr.right - dr.left) * 0.5;
            if let Ok(kb) = surface.get_or_create_brush(bg) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: dr,
                        radiusX: key_r,
                        radiusY: key_r,
                    },
                    &kb,
                );
            }
            let fg = if is_eq {
                color_with_alpha(contrasting_text_on(t.accent), a)
            } else {
                color_with_alpha(t.text, a)
            };
            surface.draw_tabular_line(
                key,
                if compact {
                    11.0
                } else if is_op || is_eq {
                    15.0
                } else {
                    13.0
                },
                if is_op || is_eq {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Medium
                },
                TextAlign::Center,
                false,
                dr,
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
        if let Some(clip_geom) = get_or_create_rounded_rect_geom(surface, card_rr) {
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
            .unwrap_or_else(|| rc.lang.t("widgets.kind_pinned_window"))
    } else {
        rc.lang.t("widgets.kind_pinned_window")
    };

    if rc.hovered && pin_live {
        draw_text_str(
            surface,
            label,
            &fonts.sub,
            D2D_RECT_F {
                left: pad,
                top: 9.0,
                right: (w - 220.0).max(pad + 48.0),
                bottom: 29.0,
            },
            text_c,
        );
    }

    if rc.hovered && !rc.instance.pinned_exe_path.trim().is_empty() {
        for (act, rr) in widget_action_rects_ex(rc.instance, w, h, true) {
            let lbl = match act {
                WidgetHitAction::PinFocusWindow if rr.bottom <= 34.0 => {
                    rc.lang.t("widgets.interact")
                }
                WidgetHitAction::PinUnpin => rc.lang.t("widgets.unpin"),
                WidgetHitAction::PinRefresh => rc.lang.t("common.refresh"),
                _ => continue,
            };
            draw_pill_btn(
                surface,
                rr,
                lbl,
                &fonts.micro_center,
                false,
                rc.hovered_action == Some(act),
                t,
                a,
            );
        }
    }

    if !pin_live {
        let br = pin_center_pick_rect(w, h);
        // Calm empty/disconnected state matching Sheet 07 (window icon + description + ONE Pick Window CTA)
        let is_wide = w >= 260.0;
        let icon_sz = 40.0;
        let (ix, iy) = if is_wide {
            (pad + 4.0, (h - icon_sz) * 0.5)
        } else {
            ((w - icon_sz) * 0.5, (br.top - 78.0).max(16.0))
        };
        let ibox = D2D_RECT_F {
            left: ix,
            top: iy,
            right: ix + icon_sz,
            bottom: iy + icon_sz,
        };
        if let Ok(bg) = surface.get_or_create_brush(color_with_alpha(
            if t.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.08,
                }
            } else {
                D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.07,
                }
            },
            a,
        )) {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: ibox,
                    radiusX: t.radii.card,
                    radiusY: t.radii.card,
                },
                &bg,
            );
        }
        // Minimal crisp window glyph inside the badge
        if let Ok(wb) = surface.get_or_create_brush(color_with_alpha(t.text_secondary, 0.85 * a)) {
            let wr = D2D_RECT_F {
                left: ix + 11.0,
                top: iy + 13.0,
                right: ix + 29.0,
                bottom: iy + 27.0,
            };
            surface.d2d_ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: wr,
                    radiusX: 2.5,
                    radiusY: 2.5,
                },
                &wb,
                1.35,
                None,
            );
            surface.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    x: wr.left,
                    y: wr.top + 4.5,
                },
                D2D_POINT_2F {
                    x: wr.right,
                    y: wr.top + 4.5,
                },
                &wb,
                1.2,
                None,
            );
        }
        let sub_desc = match rc.pin_status {
            PinnedLiveStatus::Minimized => rc.lang.t("widgets.minimized"),
            PinnedLiveStatus::Closed => rc.lang.t("widgets.window_closed"),
            // Nothing pinned yet: the title and the button already say it all.
            _ => "",
        };
        let label_y = if sub_desc.is_empty() {
            h * 0.5 - 9.0
        } else {
            h * 0.5 - 18.0
        };
        if is_wide {
            let tx = ibox.right + 12.0;
            let tr = (br.left - 12.0).max(tx + 40.0);
            draw_text_str(
                surface,
                label,
                &fonts.sub,
                D2D_RECT_F {
                    left: tx,
                    top: label_y,
                    right: tr,
                    bottom: label_y + 18.0,
                },
                text_c,
            );
            draw_text_str(
                surface,
                sub_desc,
                &fonts.micro,
                D2D_RECT_F {
                    left: tx,
                    top: h * 0.5 + 1.0,
                    right: tr,
                    bottom: h * 0.5 + 18.0,
                },
                sec_c,
            );
        } else {
            draw_text_str(
                surface,
                if sub_desc.is_empty() { label } else { sub_desc },
                &fonts.micro_center,
                D2D_RECT_F {
                    left: pad,
                    top: ibox.bottom + 8.0,
                    right: w - pad,
                    bottom: (br.top - 6.0).max(ibox.bottom + 24.0),
                },
                sec_c,
            );
        }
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
