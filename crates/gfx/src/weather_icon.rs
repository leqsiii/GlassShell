//! The one set of weather icons for the Top Bar, its flyout and the widgets.

use crate::icons_vec::{draw_vec_moon, draw_vec_sun, icon_stroke};
use crate::surface::GfxSurface;
use crate::theme::{
    color_with_alpha, relative_luminance, WEATHER_BOLT, WEATHER_CLOUD_ON_LIGHT, WEATHER_RAIN,
    WEATHER_RAIN_ON_LIGHT, WEATHER_SUN, WEATHER_SUN_ON_LIGHT,
};
use glass_core::weather::WeatherIconKind;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, D2D1_ROUNDED_RECT};

/// Draws a crisp minimalist vector weather glyph for TopBar & Weather Flyout.
/// Weather icon: the cloud and the moon take `color`, sun, rain and lightning have their own.
/// Dark ink means a light surface: there the whole set turns deeper, and the cloud is slate, not ink.
pub fn draw_weather_icon(
    surface: &GfxSurface,
    kind: WeatherIconKind,
    cx: f32,
    cy: f32,
    sz: f32,
    color: D2D1_COLOR_F,
) {
    let ctx = &surface.d2d_ctx;
    let stroke = icon_stroke(sz);
    let round = surface.round_stroke_style();
    let on_light = relative_luminance(color) < 0.18;
    let (sun, rain, bolt) = if on_light {
        (
            WEATHER_SUN_ON_LIGHT,
            WEATHER_RAIN_ON_LIGHT,
            WEATHER_SUN_ON_LIGHT,
        )
    } else {
        (WEATHER_SUN, WEATHER_RAIN, WEATHER_BOLT)
    };
    let color = if on_light {
        color_with_alpha(WEATHER_CLOUD_ON_LIGHT, color.a)
    } else {
        color
    };
    unsafe {
        match kind {
            WeatherIconKind::ClearDay => {
                let sun_c = color_with_alpha(sun, color.a);
                let _ = draw_vec_sun(surface, cx, cy, sz, sun_c);
            }
            WeatherIconKind::ClearNight => {
                let _ = draw_vec_moon(surface, cx, cy, sz * 0.92, color);
            }
            WeatherIconKind::PartlyCloudy => {
                let sun_c = color_with_alpha(sun, color.a);
                let _ = draw_vec_sun(surface, cx + sz * 0.16, cy - sz * 0.18, sz * 0.58, sun_c);
                draw_cloud_shape(surface, cx - sz * 0.06, cy + sz * 0.12, sz * 0.78, color);
            }
            WeatherIconKind::Cloudy | WeatherIconKind::Fog => {
                draw_cloud_shape(surface, cx, cy, sz * 0.86, color);
                if kind == WeatherIconKind::Fog {
                    if let Ok(b) = surface.get_or_create_brush(color_with_alpha(color, 0.7)) {
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: cx - sz * 0.32,
                                y: cy + sz * 0.34,
                            },
                            D2D_POINT_2F {
                                x: cx + sz * 0.32,
                                y: cy + sz * 0.34,
                            },
                            &b,
                            stroke,
                            round,
                        );
                    }
                }
            }
            WeatherIconKind::Rain => {
                draw_cloud_shape(surface, cx, cy - sz * 0.10, sz * 0.78, color);
                if let Ok(b) = surface.get_or_create_brush(color_with_alpha(rain, color.a)) {
                    for dx in [-0.22_f32, 0.0, 0.22] {
                        let rx = cx + dx * sz;
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: rx,
                                y: cy + sz * 0.18,
                            },
                            D2D_POINT_2F {
                                x: rx - sz * 0.06,
                                y: cy + sz * 0.38,
                            },
                            &b,
                            stroke,
                            round,
                        );
                    }
                }
            }
            WeatherIconKind::Snow => {
                draw_cloud_shape(surface, cx, cy - sz * 0.10, sz * 0.78, color);
                if let Ok(b) = surface.get_or_create_brush(color) {
                    for dx in [-0.22_f32, 0.0, 0.22] {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: cx + dx * sz,
                                    y: cy + sz * 0.30,
                                },
                                radiusX: (sz * 0.07).max(1.2),
                                radiusY: (sz * 0.07).max(1.2),
                            },
                            &b,
                        );
                    }
                }
            }
            WeatherIconKind::Storm => {
                draw_cloud_shape(surface, cx, cy - sz * 0.12, sz * 0.78, color);
                let bolt_c = color_with_alpha(bolt, color.a);
                if let Ok(b) = surface.get_or_create_brush(bolt_c) {
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx + sz * 0.04,
                            y: cy + sz * 0.10,
                        },
                        D2D_POINT_2F {
                            x: cx - sz * 0.08,
                            y: cy + sz * 0.26,
                        },
                        &b,
                        stroke,
                        round,
                    );
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx - sz * 0.08,
                            y: cy + sz * 0.26,
                        },
                        D2D_POINT_2F {
                            x: cx + sz * 0.06,
                            y: cy + sz * 0.42,
                        },
                        &b,
                        stroke,
                        round,
                    );
                }
            }
        }
    }
}

fn draw_cloud_shape(surface: &GfxSurface, cx: f32, cy: f32, sz: f32, color: D2D1_COLOR_F) {
    unsafe {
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
}
