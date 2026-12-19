use crate::surface::GfxSurface;
use windows::core::Result;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1GeometrySink, ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
};

const GEOM_KEY_BLUETOOTH: u64 = 0x4943_0001;
const GEOM_KEY_MOON: u64 = 0x4943_0002;
const GEOM_KEY_THEME_HALF: u64 = 0x4943_0003;
const GEOM_KEY_SPEAKER_BODY: u64 = 0x4943_0004;
const GEOM_KEY_LEAF: u64 = 0x4943_0005;
const GEOM_KEY_BOLT: u64 = 0x4943_0006;
const GEOM_KEY_REFRESH_ARC: u64 = 0x4943_0007;
const GEOM_KEY_AIRPLANE: u64 = 0x4943_0008;
const GEOM_KEY_POWER_ARC: u64 = 0x4943_0009;
const GEOM_KEY_SIGN_OUT_DOOR: u64 = 0x4943_000A;
const GEOM_KEY_CHECK: u64 = 0x4943_000B;
const GEOM_KEY_MEDIA_PLAY: u64 = 0x4943_000C;
const GEOM_KEY_MEDIA_PREV: u64 = 0x4943_000D;
const GEOM_KEY_MEDIA_NEXT: u64 = 0x4943_000E;
const GEOM_NS_ARC: u64 = 0x4152_0000_0000_0000;

/// Helper that renders an optically balanced macOS squircle shell inside `rect` with an ~8.5%
/// transparent margin (matching the optical mass of native `.exe` icons), soft elevation shadow,
/// layered vertical gradient fill, top glass sheen, and 1.0 DIP vertical-gradient specular rim.
unsafe fn draw_dock_squircle_shell(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    top_c: D2D1_COLOR_F,
    bot_c: D2D1_COLOR_F,
    rim_top_alpha: f32,
) -> Result<(D2D_RECT_F, f32)> {
    let ctx = &surface.d2d_ctx;
    let w = (rect.right - rect.left).max(4.0);
    let h = (rect.bottom - rect.top).max(4.0);
    let inset = (w.min(h) * 0.085).round().max(1.5);
    let body = D2D_RECT_F {
        left: rect.left + inset,
        top: rect.top + inset,
        right: rect.right - inset,
        bottom: rect.bottom - inset,
    };
    let bw = (body.right - body.left).max(4.0);
    let bh = (body.bottom - body.top).max(4.0);
    let r = (bw.min(bh) * 0.24).max(4.0);

    // Soft ambient under-shadow matching native Windows/macOS app icon alpha shadows
    if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.22,
    }) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: body.left + 0.3,
                    top: body.top + 1.4,
                    right: body.right - 0.3,
                    bottom: body.bottom + 1.6,
                },
                radiusX: r,
                radiusY: r,
            },
            &sh_b,
        );
    }

    let rr = D2D1_ROUNDED_RECT {
        rect: body,
        radiusX: r,
        radiusY: r,
    };
    if let Ok(gb) = surface.get_or_create_vertical_gradient(top_c, bot_c, body.top, body.bottom) {
        ctx.FillRoundedRectangle(&rr, &gb);
    } else {
        let fb = surface.get_or_create_brush(bot_c)?;
        ctx.FillRoundedRectangle(&rr, &fb);
    }

    // Subtle top inner glass highlight sheen
    if let Ok(sheen_b) = surface.get_or_create_vertical_gradient(
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.11,
        },
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.0,
        },
        body.top + 0.8,
        body.top + bh * 0.46,
    ) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: body.left + 1.0,
                    top: body.top + 0.8,
                    right: body.right - 1.0,
                    bottom: body.top + bh * 0.46,
                },
                radiusX: (r - 0.8).max(2.0),
                radiusY: (r - 0.8).max(2.0),
            },
            &sheen_b,
        );
    }

    // 1.0 DIP vertical-gradient specular rim (soft top catchlight, whisper-thin bottom edge)
    let rim_rect = D2D_RECT_F {
        left: body.left + 0.45,
        top: body.top + 0.45,
        right: body.right - 0.45,
        bottom: body.bottom - 0.45,
    };
    let rim_rr = D2D1_ROUNDED_RECT {
        rect: rim_rect,
        radiusX: (r - 0.45).max(2.0),
        radiusY: (r - 0.45).max(2.0),
    };
    if let Ok(rim_gb) = surface.get_or_create_vertical_gradient(
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: rim_top_alpha,
        },
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: rim_top_alpha * 0.24,
        },
        rim_rect.top,
        rim_rect.bottom,
    ) {
        ctx.DrawRoundedRectangle(&rim_rr, &rim_gb, 0.9, None);
    } else if let Ok(rim_b) = surface.get_or_create_brush(D2D1_COLOR_F {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: rim_top_alpha * 0.55,
    }) {
        ctx.DrawRoundedRectangle(&rim_rr, &rim_b, 0.9, None);
    }

    Ok((body, r))
}

/// Draws a macOS squircle with the Windows 11 4-pane blue Start emblem, optically weighted to match neighboring app icons.
pub fn draw_start_squircle(surface: &GfxSurface, rect: D2D_RECT_F) -> Result<()> {
    let w = rect.right - rect.left;
    draw_start_squircle_r(surface, rect, w * 0.24)
}

/// Draws the Start squircle with unified optical weight and liquid-glass depth.
pub fn draw_start_squircle_r(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    _corner_radius: f32,
) -> Result<()> {
    let ctx = &surface.d2d_ctx;

    unsafe {
        let (body, _) = draw_dock_squircle_shell(
            surface,
            rect,
            D2D1_COLOR_F {
                r: 0.17,
                g: 0.20,
                b: 0.27,
                a: 0.96,
            },
            D2D1_COLOR_F {
                r: 0.09,
                g: 0.11,
                b: 0.16,
                a: 0.98,
            },
            0.26,
        )?;
        let bw = body.right - body.left;
        let bh = body.bottom - body.top;

        // Luminous Windows 11 4-pane sky-blue emblem centered inside the squircle
        let pad = bw * 0.215;
        let gap = (bw * 0.052).max(1.5);
        let tile_w = (bw - pad * 2.0 - gap) * 0.5;
        let tile_h = (bh - pad * 2.0 - gap) * 0.5;
        let tile_r = (tile_w * 0.22).clamp(1.6, 3.4);
        let x0 = body.left + pad;
        let y0 = body.top + pad;

        let panes = [
            (
                (x0, y0),
                D2D1_COLOR_F {
                    r: 0.36,
                    g: 0.78,
                    b: 1.00,
                    a: 1.0,
                },
                D2D1_COLOR_F {
                    r: 0.22,
                    g: 0.68,
                    b: 0.99,
                    a: 1.0,
                },
            ),
            (
                (x0 + tile_w + gap, y0),
                D2D1_COLOR_F {
                    r: 0.22,
                    g: 0.68,
                    b: 0.99,
                    a: 1.0,
                },
                D2D1_COLOR_F {
                    r: 0.12,
                    g: 0.58,
                    b: 0.96,
                    a: 1.0,
                },
            ),
            (
                (x0, y0 + tile_h + gap),
                D2D1_COLOR_F {
                    r: 0.16,
                    g: 0.62,
                    b: 0.97,
                    a: 1.0,
                },
                D2D1_COLOR_F {
                    r: 0.07,
                    g: 0.52,
                    b: 0.93,
                    a: 1.0,
                },
            ),
            (
                (x0 + tile_w + gap, y0 + tile_h + gap),
                D2D1_COLOR_F {
                    r: 0.08,
                    g: 0.54,
                    b: 0.94,
                    a: 1.0,
                },
                D2D1_COLOR_F {
                    r: 0.02,
                    g: 0.43,
                    b: 0.88,
                    a: 1.0,
                },
            ),
        ];

        for ((tx, ty), c_top, c_bot) in panes {
            let pr = D2D_RECT_F {
                left: tx,
                top: ty,
                right: tx + tile_w,
                bottom: ty + tile_h,
            };
            let prr = D2D1_ROUNDED_RECT {
                rect: pr,
                radiusX: tile_r,
                radiusY: tile_r,
            };
            if let Ok(gb) = surface.get_or_create_vertical_gradient(c_top, c_bot, pr.top, pr.bottom)
            {
                ctx.FillRoundedRectangle(&prr, &gb);
            } else {
                let b = surface.get_or_create_brush(c_top)?;
                ctx.FillRoundedRectangle(&prr, &b);
            }
        }
    }
    Ok(())
}

/// Draws a macOS-style Launchpad squircle (frosted graphite squircle + 3×3 jewel-toned mini app tiles).
pub fn draw_launchpad_squircle(surface: &GfxSurface, rect: D2D_RECT_F) -> Result<()> {
    let w = rect.right - rect.left;
    draw_launchpad_squircle_r(surface, rect, w * 0.24)
}

/// Draws the Launchpad squircle with unified optical weight and clean 3×3 macOS app grid motif.
pub fn draw_launchpad_squircle_r(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    _corner_radius: f32,
) -> Result<()> {
    let ctx = &surface.d2d_ctx;

    unsafe {
        let (body, _) = draw_dock_squircle_shell(
            surface,
            rect,
            D2D1_COLOR_F {
                r: 0.19,
                g: 0.20,
                b: 0.26,
                a: 0.96,
            },
            D2D1_COLOR_F {
                r: 0.10,
                g: 0.11,
                b: 0.15,
                a: 0.98,
            },
            0.26,
        )?;
        let bw = body.right - body.left;
        let bh = body.bottom - body.top;

        let pad_x = bw * 0.185;
        let pad_y = bh * 0.185;
        let grid_w = bw - pad_x * 2.0;
        let gap = (bw * 0.062).max(1.3);
        let tile = ((grid_w - gap * 2.0) / 3.0).max(2.0);
        let tile_r = (tile * 0.30).max(1.2);

        let palette = [
            D2D1_COLOR_F {
                r: 0.22,
                g: 0.68,
                b: 1.00,
                a: 1.0,
            }, // sky blue
            D2D1_COLOR_F {
                r: 0.26,
                g: 0.85,
                b: 0.48,
                a: 1.0,
            }, // emerald
            D2D1_COLOR_F {
                r: 1.00,
                g: 0.38,
                b: 0.40,
                a: 1.0,
            }, // coral red
            D2D1_COLOR_F {
                r: 1.00,
                g: 0.64,
                b: 0.16,
                a: 1.0,
            }, // amber
            D2D1_COLOR_F {
                r: 0.66,
                g: 0.44,
                b: 0.98,
                a: 1.0,
            }, // violet
            D2D1_COLOR_F {
                r: 0.20,
                g: 0.80,
                b: 0.86,
                a: 1.0,
            }, // teal
            D2D1_COLOR_F {
                r: 0.98,
                g: 0.80,
                b: 0.24,
                a: 1.0,
            }, // gold
            D2D1_COLOR_F {
                r: 0.96,
                g: 0.42,
                b: 0.72,
                a: 1.0,
            }, // rose
            D2D1_COLOR_F {
                r: 0.52,
                g: 0.64,
                b: 0.98,
                a: 1.0,
            }, // indigo
        ];

        for row in 0..3 {
            for col in 0..3 {
                let idx = row * 3 + col;
                let tx = body.left + pad_x + col as f32 * (tile + gap);
                let ty = body.top + pad_y + row as f32 * (tile + gap);
                let b = surface.get_or_create_brush(palette[idx])?;
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: tx,
                            top: ty,
                            right: tx + tile,
                            bottom: ty + tile,
                        },
                        radiusX: tile_r,
                        radiusY: tile_r,
                    },
                    &b,
                );
            }
        }
    }
    Ok(())
}

/// Draws a sleek Spotlight Search squircle (frosted sapphire glass tile + crisp magnifying glass).
pub fn draw_search_squircle_r(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    _corner_radius: f32,
) -> Result<()> {
    unsafe {
        let (body, _) = draw_dock_squircle_shell(
            surface,
            rect,
            D2D1_COLOR_F {
                r: 0.22,
                g: 0.56,
                b: 0.98,
                a: 0.97,
            },
            D2D1_COLOR_F {
                r: 0.10,
                g: 0.36,
                b: 0.84,
                a: 0.98,
            },
            0.34,
        )?;
        let bw = body.right - body.left;
        let bh = body.bottom - body.top;
        let cx = (body.left + body.right) * 0.5;
        let cy = (body.top + body.bottom) * 0.5;

        let white = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.97,
        };
        draw_vec_search(surface, cx, cy, (bw.min(bh) * 0.50).max(11.0), white)?;
    }
    Ok(())
}

/// Draws a live macOS Calendar squircle showing current short month in red and day number in crisp white.
pub fn draw_calendar_squircle(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    month_short: &str,
    day: u16,
) -> Result<()> {
    let w = rect.right - rect.left;
    draw_calendar_squircle_r(surface, rect, month_short, day, w * 0.24)
}

/// Draws the live Calendar squircle with unified optical weight and specular rim.
pub fn draw_calendar_squircle_r(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    month_short: &str,
    day: u16,
    _corner_radius: f32,
) -> Result<()> {
    let ctx = &surface.d2d_ctx;

    unsafe {
        let (body, _) = draw_dock_squircle_shell(
            surface,
            rect,
            D2D1_COLOR_F {
                r: 0.18,
                g: 0.19,
                b: 0.24,
                a: 0.96,
            },
            D2D1_COLOR_F {
                r: 0.10,
                g: 0.11,
                b: 0.15,
                a: 0.98,
            },
            0.26,
        )?;
        let bh = body.bottom - body.top;

        // Month in macOS red
        let month_font = surface.create_bold_font((bh * 0.21).clamp(8.0, 15.0), true)?;
        let red_brush = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 1.0,
            g: 0.33,
            b: 0.31,
            a: 1.0,
        })?;
        let month_rect = D2D_RECT_F {
            left: body.left,
            top: body.top + bh * 0.11,
            right: body.right,
            bottom: body.top + bh * 0.39,
        };
        let mw: Vec<u16> = month_short.encode_utf16().collect();
        ctx.DrawText(
            &mw,
            &month_font,
            &month_rect,
            &red_brush,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );

        // Day number in bold crisp white
        let day_font = surface.create_medium_font((bh * 0.48).clamp(14.0, 36.0), true)?;
        let white_brush = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.97,
            g: 0.98,
            b: 1.0,
            a: 1.0,
        })?;
        let day_rect = D2D_RECT_F {
            left: body.left,
            top: body.top + bh * 0.33,
            right: body.right,
            bottom: body.bottom - bh * 0.08,
        };
        let ds = day.to_string();
        let dw: Vec<u16> = ds.encode_utf16().collect();
        ctx.DrawText(
            &dw,
            &day_font,
            &day_rect,
            &white_brush,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );
    }
    Ok(())
}

/// Draws a unified frosted tooltip bubble with downward triangle pointer (`▼`) using `DesignTokens`.
pub fn draw_speech_tooltip_themed(
    surface: &GfxSurface,
    center_x: f32,
    arrow_tip_y: f32,
    text: &str,
    tokens: &crate::theme::DesignTokens,
    alpha: f32,
) -> Result<()> {
    crate::components::draw_tooltip_bubble(
        surface,
        center_x,
        arrow_tip_y,
        text,
        true,
        tokens,
        alpha,
        false,
    );
    Ok(())
}

/// Draws a macOS-style frosted tooltip bubble with downward triangle pointer (`▼`).
pub fn draw_speech_tooltip(
    surface: &GfxSurface,
    center_x: f32,
    arrow_tip_y: f32,
    text: &str,
    dark_mode: bool,
    alpha: f32,
) -> Result<()> {
    let theme = glass_core::ThemeConfig {
        dark_mode,
        ..glass_core::ThemeConfig::default()
    };
    let tokens = crate::theme::DesignTokens::from_theme(&theme);
    draw_speech_tooltip_themed(surface, center_x, arrow_tip_y, text, &tokens, alpha)
}

fn round_stroke(surface: &GfxSurface) -> &ID2D1StrokeStyle {
    surface.round_stroke_style()
}

fn pack_arc_key(dx: f32, dy: f32, rx: f32, ry: f32, cw: bool) -> u64 {
    let q =
        |v: f32| -> u64 { ((v * 10.0).round().clamp(-16_000.0, 16_000.0) as i16 as u16) as u64 };
    let mut k = GEOM_NS_ARC;
    k ^= q(dx);
    k ^= q(dy) << 12;
    k ^= q(rx) << 24;
    k ^= q(ry) << 36;
    if cw {
        k ^= 1u64 << 55;
    }
    k
}

unsafe fn draw_unit_path_stroke<F>(
    surface: &GfxSurface,
    key: u64,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
    stroke: f32,
    style: &ID2D1StrokeStyle,
    build: F,
) -> Result<()>
where
    F: FnOnce(&ID2D1GeometrySink) -> Result<()>,
{
    let geom = surface.get_or_create_path_geometry(key, build)?;
    let ctx = &surface.d2d_ctx;
    let mut prev = Matrix3x2::identity();
    ctx.GetTransform(&mut prev);
    let s = size.max(0.001);
    let local = Matrix3x2 {
        M11: s,
        M12: 0.0,
        M21: 0.0,
        M22: s,
        M31: cx,
        M32: cy,
    };
    ctx.SetTransform(&(local * prev));
    ctx.DrawGeometry(&geom, brush, stroke / s, Some(style));
    ctx.SetTransform(&prev);
    Ok(())
}

unsafe fn draw_unit_path_stroke_rotated<F>(
    surface: &GfxSurface,
    key: u64,
    cx: f32,
    cy: f32,
    size: f32,
    angle_rad: f32,
    brush: &ID2D1SolidColorBrush,
    stroke: f32,
    style: &ID2D1StrokeStyle,
    build: F,
) -> Result<()>
where
    F: FnOnce(&ID2D1GeometrySink) -> Result<()>,
{
    let geom = surface.get_or_create_path_geometry(key, build)?;
    let ctx = &surface.d2d_ctx;
    let mut prev = Matrix3x2::identity();
    ctx.GetTransform(&mut prev);
    let s = size.max(0.001);
    let scale_translate = Matrix3x2 {
        M11: s,
        M12: 0.0,
        M21: 0.0,
        M22: s,
        M31: cx,
        M32: cy,
    };
    let local = Matrix3x2::rotation(angle_rad.to_degrees(), 0.0, 0.0) * scale_translate;
    ctx.SetTransform(&(local * prev));
    ctx.DrawGeometry(&geom, brush, stroke / s, Some(style));
    ctx.SetTransform(&prev);
    Ok(())
}

unsafe fn draw_unit_path_fill<F>(
    surface: &GfxSurface,
    key: u64,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1SolidColorBrush,
    build: F,
) -> Result<()>
where
    F: FnOnce(&ID2D1GeometrySink) -> Result<()>,
{
    let geom = surface.get_or_create_path_geometry(key, build)?;
    let ctx = &surface.d2d_ctx;
    let mut prev = Matrix3x2::identity();
    ctx.GetTransform(&mut prev);
    let s = size.max(0.001);
    let local = Matrix3x2 {
        M11: s,
        M12: 0.0,
        M21: 0.0,
        M22: s,
        M31: cx,
        M32: cy,
    };
    ctx.SetTransform(&(local * prev));
    ctx.FillGeometry(&geom, brush, None);
    ctx.SetTransform(&prev);
    Ok(())
}

unsafe fn draw_arc(
    surface: &GfxSurface,
    brush: &ID2D1SolidColorBrush,
    p0: D2D_POINT_2F,
    p1: D2D_POINT_2F,
    rx: f32,
    ry: f32,
    cw: bool,
    stroke: f32,
    style: &ID2D1StrokeStyle,
) -> Result<()> {
    let dx = p1.x - p0.x;
    let dy = p1.y - p0.y;
    let key = pack_arc_key(dx, dy, rx, ry, cw);
    let geom = surface.get_or_create_path_geometry(key, |sink| {
        sink.BeginFigure(D2D_POINT_2F { x: 0.0, y: 0.0 }, D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: D2D_POINT_2F { x: dx, y: dy },
            size: D2D_SIZE_F {
                width: rx,
                height: ry,
            },
            rotationAngle: 0.0,
            sweepDirection: if cw {
                D2D1_SWEEP_DIRECTION_CLOCKWISE
            } else {
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
            },
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        Ok(())
    })?;
    let ctx = &surface.d2d_ctx;
    let mut prev = Matrix3x2::identity();
    ctx.GetTransform(&mut prev);
    ctx.SetTransform(&(Matrix3x2::translation(p0.x, p0.y) * prev));
    ctx.DrawGeometry(&geom, brush, stroke, Some(style));
    ctx.SetTransform(&prev);
    Ok(())
}

/// Crisp vector magnifying glass icon centered at `(cx, cy)`.
pub fn draw_vec_search(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.12).clamp(1.25, 2.4);
        let r = size * 0.28;
        let lc_x = cx - size * 0.09;
        let lc_y = cy - size * 0.09;
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: lc_x, y: lc_y },
                radiusX: r,
                radiusY: r,
            },
            &brush,
            stroke,
            Some(st),
        );
        let d = r * 0.707;
        ctx.DrawLine(
            D2D_POINT_2F {
                x: lc_x + d + stroke * 0.25,
                y: lc_y + d + stroke * 0.25,
            },
            D2D_POINT_2F {
                x: cx + size * 0.36,
                y: cy + size * 0.36,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector Wi-Fi signal icon centered at `(cx, cy)` with proportional signal strength arcs.
pub fn draw_vec_wifi_strength(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    signal_pct: u8,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let lit_bars = if signal_pct >= 72 {
            3usize
        } else if signal_pct >= 42 {
            2usize
        } else if signal_pct >= 15 {
            1usize
        } else {
            0usize
        };
        let brush = surface.get_or_create_brush(color)?;
        let dim_col = D2D1_COLOR_F {
            r: color.r,
            g: color.g,
            b: color.b,
            a: color.a * 0.25,
        };
        let dim_brush = surface.get_or_create_brush(dim_col)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.11).clamp(1.2, 2.2);
        let base_y = cy + size * 0.28;
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: base_y },
                radiusX: stroke * 0.72,
                radiusY: stroke * 0.72,
            },
            &brush,
        );
        for (idx, rad) in [size * 0.21, size * 0.38, size * 0.55]
            .into_iter()
            .enumerate()
        {
            let dx = rad * 0.72;
            let dy = rad * 0.69;
            let b = if idx < lit_bars { &brush } else { &dim_brush };
            draw_arc(
                surface,
                b,
                D2D_POINT_2F {
                    x: cx - dx,
                    y: base_y - dy,
                },
                D2D_POINT_2F {
                    x: cx + dx,
                    y: base_y - dy,
                },
                rad,
                rad,
                true,
                stroke,
                st,
            )?;
        }
    }
    Ok(())
}

/// Crisp vector Wi-Fi signal icon centered at `(cx, cy)`.
pub fn draw_vec_wifi(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    draw_vec_wifi_strength(surface, cx, cy, size, color, 100)
}

/// Crisp vector Bluetooth rune icon centered at `(cx, cy)`.
pub fn draw_vec_bluetooth(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.11).clamp(1.2, 2.2);
        draw_unit_path_stroke(
            surface,
            GEOM_KEY_BLUETOOTH,
            cx,
            cy,
            size,
            &brush,
            stroke,
            st,
            |sink| {
                let h = 0.40;
                let w = 0.24;
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: -w * 0.85,
                        y: -h * 0.42,
                    },
                    D2D1_FIGURE_BEGIN_HOLLOW,
                );
                sink.AddLines(&[
                    D2D_POINT_2F { x: w, y: h * 0.45 },
                    D2D_POINT_2F { x: 0.0, y: h },
                    D2D_POINT_2F { x: 0.0, y: -h },
                    D2D_POINT_2F { x: w, y: -h * 0.45 },
                    D2D_POINT_2F {
                        x: -w * 0.85,
                        y: h * 0.42,
                    },
                ]);
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                Ok(())
            },
        )?;
    }
    Ok(())
}

/// Crisp vector personal hotspot / tethering icon centered at `(cx, cy)`.
pub fn draw_vec_hotspot(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.105).clamp(1.15, 2.1);
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx,
                    y: cy + size * 0.04,
                },
                radiusX: size * 0.09,
                radiusY: size * 0.09,
            },
            &brush,
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx,
                y: cy + size * 0.10,
            },
            D2D_POINT_2F {
                x: cx,
                y: cy + size * 0.36,
            },
            &brush,
            stroke,
            Some(st),
        );
        for r in [size * 0.24, size * 0.40] {
            let dx = r * 0.68;
            let dy = r * 0.68;
            draw_arc(
                surface,
                &brush,
                D2D_POINT_2F {
                    x: cx - dx,
                    y: cy + size * 0.04 - dy,
                },
                D2D_POINT_2F {
                    x: cx - dx,
                    y: cy + size * 0.04 + dy,
                },
                r,
                r,
                false,
                stroke,
                st,
            )?;
            draw_arc(
                surface,
                &brush,
                D2D_POINT_2F {
                    x: cx + dx,
                    y: cy + size * 0.04 - dy,
                },
                D2D_POINT_2F {
                    x: cx + dx,
                    y: cy + size * 0.04 + dy,
                },
                r,
                r,
                true,
                stroke,
                st,
            )?;
        }
    }
    Ok(())
}

/// Crisp vector crescent moon icon centered at `(cx, cy)`.
pub fn draw_vec_moon(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        draw_unit_path_fill(surface, GEOM_KEY_MOON, cx, cy, size, &brush, |sink| {
            let r = 0.36;
            let top = D2D_POINT_2F {
                x: r * 0.15,
                y: -r * 0.96,
            };
            let bot = D2D_POINT_2F {
                x: r * 0.58,
                y: r * 0.78,
            };
            sink.BeginFigure(top, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: bot,
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_LARGE,
            });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: top,
                size: D2D_SIZE_F {
                    width: r * 0.78,
                    height: r * 0.78,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            Ok(())
        })?;
    }
    Ok(())
}

/// Crisp vector contrast / dark-light theme toggle icon centered at `(cx, cy)`.
pub fn draw_vec_theme(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.105).clamp(1.2, 2.0);
        let r = size * 0.36;
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: r,
                radiusY: r,
            },
            &brush,
            stroke,
            Some(st),
        );
        draw_unit_path_fill(surface, GEOM_KEY_THEME_HALF, cx, cy, size, &brush, |sink| {
            let ur = 0.36;
            sink.BeginFigure(D2D_POINT_2F { x: 0.0, y: -ur }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F { x: 0.0, y: ur },
                size: D2D_SIZE_F {
                    width: ur,
                    height: ur,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            Ok(())
        })?;
    }
    Ok(())
}

/// Crisp vector dual-screen / AirPlay mirror icon centered at `(cx, cy)`.
pub fn draw_vec_mirror(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.105).clamp(1.15, 2.0);
        let s = size * 0.24;
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - s * 1.35,
                    top: cy - s * 1.2,
                    right: cx + s * 0.55,
                    bottom: cy + s * 0.65,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - s * 0.45,
                    top: cy - s * 0.4,
                    right: cx + s * 1.35,
                    bottom: cy + s * 1.25,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector speaker / volume icon centered at `(cx, cy)`.
pub fn draw_vec_speaker(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    muted: bool,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.105).clamp(1.2, 2.1);
        draw_unit_path_fill(
            surface,
            GEOM_KEY_SPEAKER_BODY,
            cx,
            cy,
            size,
            &brush,
            |sink| {
                let x0 = -0.34;
                let x1 = -0.14;
                let x2 = 0.06;
                sink.BeginFigure(D2D_POINT_2F { x: x0, y: -0.13 }, D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&[
                    D2D_POINT_2F { x: x1, y: -0.13 },
                    D2D_POINT_2F { x: x2, y: -0.31 },
                    D2D_POINT_2F { x: x2, y: 0.31 },
                    D2D_POINT_2F { x: x1, y: 0.13 },
                    D2D_POINT_2F { x: x0, y: 0.13 },
                ]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                Ok(())
            },
        )?;

        if muted {
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx + size * 0.16,
                    y: cy - size * 0.14,
                },
                D2D_POINT_2F {
                    x: cx + size * 0.38,
                    y: cy + size * 0.14,
                },
                &brush,
                stroke,
                Some(st),
            );
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx + size * 0.38,
                    y: cy - size * 0.14,
                },
                D2D_POINT_2F {
                    x: cx + size * 0.16,
                    y: cy + size * 0.14,
                },
                &brush,
                stroke,
                Some(st),
            );
        } else {
            for r in [size * 0.21, size * 0.34] {
                let x = cx + size * 0.09 + r * 0.52;
                let dy = r * 0.68;
                draw_arc(
                    surface,
                    &brush,
                    D2D_POINT_2F { x, y: cy - dy },
                    D2D_POINT_2F { x, y: cy + dy },
                    r * 0.72,
                    r,
                    true,
                    stroke,
                    st,
                )?;
            }
        }
    }
    Ok(())
}

/// Crisp vector eco-leaf icon centered at `(cx, cy)` (Power Saver).
pub fn draw_vec_leaf(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.11).clamp(1.2, 2.0);
        draw_unit_path_stroke(
            surface,
            GEOM_KEY_LEAF,
            cx,
            cy,
            size,
            &brush,
            stroke,
            st,
            |sink| {
                let tip = D2D_POINT_2F { x: 0.33, y: -0.33 };
                let stem = D2D_POINT_2F { x: -0.24, y: 0.24 };
                sink.BeginFigure(stem, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: tip,
                    size: D2D_SIZE_F {
                        width: 0.44,
                        height: 0.44,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: stem,
                    size: D2D_SIZE_F {
                        width: 0.44,
                        height: 0.44,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                Ok(())
            },
        )?;
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx - size * 0.34,
                y: cy + size * 0.34,
            },
            D2D_POINT_2F {
                x: cx + size * 0.16,
                y: cy - size * 0.16,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector balance scales icon centered at `(cx, cy)` (Balanced power mode).
pub fn draw_vec_balance(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.105).clamp(1.2, 2.0);
        let w = size * 0.34;
        let top_y = cy - size * 0.24;
        let bot_y = cy + size * 0.30;
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx - w,
                y: top_y,
            },
            D2D_POINT_2F {
                x: cx + w,
                y: top_y,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F { x: cx, y: top_y },
            D2D_POINT_2F { x: cx, y: bot_y },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx - size * 0.18,
                y: bot_y,
            },
            D2D_POINT_2F {
                x: cx + size * 0.18,
                y: bot_y,
            },
            &brush,
            stroke,
            Some(st),
        );
        for sx in [cx - w, cx + w] {
            ctx.DrawLine(
                D2D_POINT_2F { x: sx, y: top_y },
                D2D_POINT_2F {
                    x: sx,
                    y: cy + size * 0.10,
                },
                &brush,
                stroke * 0.85,
                Some(st),
            );
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: sx - size * 0.11,
                    y: cy + size * 0.10,
                },
                D2D_POINT_2F {
                    x: sx + size * 0.11,
                    y: cy + size * 0.10,
                },
                &brush,
                stroke,
                Some(st),
            );
        }
    }
    Ok(())
}

/// Crisp vector lightning bolt icon centered at `(cx, cy)` (Best Performance).
pub fn draw_vec_bolt(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        draw_unit_path_fill(surface, GEOM_KEY_BOLT, cx, cy, size, &brush, |sink| {
            let h = 0.42;
            let w = 0.28;
            sink.BeginFigure(
                D2D_POINT_2F { x: w * 0.22, y: -h },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLines(&[
                D2D_POINT_2F {
                    x: -w * 0.95,
                    y: h * 0.08,
                },
                D2D_POINT_2F {
                    x: -w * 0.05,
                    y: h * 0.08,
                },
                D2D_POINT_2F { x: -w * 0.28, y: h },
                D2D_POINT_2F {
                    x: w * 0.95,
                    y: -h * 0.08,
                },
                D2D_POINT_2F {
                    x: w * 0.05,
                    y: -h * 0.08,
                },
            ]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            Ok(())
        })?;
    }
    Ok(())
}

/// Crisp vector coffee cup icon centered at `(cx, cy)` (Keep Awake).
pub fn draw_vec_coffee(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.105).clamp(1.2, 2.0);
        let cup_l = cx - size * 0.28;
        let cup_r = cx + size * 0.16;
        let cup_t = cy - size * 0.06;
        let cup_b = cy + size * 0.32;
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cup_l,
                    top: cup_t,
                    right: cup_r,
                    bottom: cup_b,
                },
                radiusX: size * 0.10,
                radiusY: size * 0.10,
            },
            &brush,
            stroke,
            Some(st),
        );
        draw_arc(
            surface,
            &brush,
            D2D_POINT_2F {
                x: cup_r,
                y: cup_t + size * 0.06,
            },
            D2D_POINT_2F {
                x: cup_r,
                y: cup_b - size * 0.10,
            },
            size * 0.14,
            size * 0.12,
            true,
            stroke,
            st,
        )?;
        for sx in [cx - size * 0.14, cx + size * 0.02] {
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: sx,
                    y: cup_t - size * 0.10,
                },
                D2D_POINT_2F {
                    x: sx,
                    y: cup_t - size * 0.24,
                },
                &brush,
                stroke * 0.85,
                Some(st),
            );
        }
    }
    Ok(())
}

/// Crisp vector padlock icon centered at `(cx, cy)`.
pub fn draw_vec_lock(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.105).clamp(1.2, 2.0);
        let body_w = size * 0.56;
        let body_h = size * 0.42;
        let body_t = cy - size * 0.04;
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - body_w * 0.5,
                    top: body_t,
                    right: cx + body_w * 0.5,
                    bottom: body_t + body_h,
                },
                radiusX: size * 0.09,
                radiusY: size * 0.09,
            },
            &brush,
            stroke,
            Some(st),
        );
        let sh_r = size * 0.17;
        draw_arc(
            surface,
            &brush,
            D2D_POINT_2F {
                x: cx - sh_r,
                y: body_t,
            },
            D2D_POINT_2F {
                x: cx + sh_r,
                y: body_t,
            },
            sh_r,
            sh_r * 1.25,
            true,
            stroke,
            st,
        )?;
    }
    Ok(())
}

/// Crisp vector condenser microphone icon (with optional diagonal mute slash).
pub fn draw_vec_mic(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    muted: bool,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.105).clamp(1.15, 2.1);

        let cap_w = size * 0.24;
        let cap_h = size * 0.44;
        let cap_t = cy - size * 0.36;
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - cap_w * 0.5,
                    top: cap_t,
                    right: cx + cap_w * 0.5,
                    bottom: cap_t + cap_h,
                },
                radiusX: cap_w * 0.5,
                radiusY: cap_w * 0.5,
            },
            &brush,
        );

        let cradle_r = size * 0.26;
        let cradle_y = cy - size * 0.04;
        draw_arc(
            surface,
            &brush,
            D2D_POINT_2F {
                x: cx - cradle_r,
                y: cradle_y,
            },
            D2D_POINT_2F {
                x: cx + cradle_r,
                y: cradle_y,
            },
            cradle_r,
            cradle_r * 0.95,
            false,
            stroke,
            st,
        )?;

        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx,
                y: cradle_y + cradle_r * 0.95,
            },
            D2D_POINT_2F {
                x: cx,
                y: cy + size * 0.37,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx - size * 0.16,
                y: cy + size * 0.37,
            },
            D2D_POINT_2F {
                x: cx + size * 0.16,
                y: cy + size * 0.37,
            },
            &brush,
            stroke,
            Some(st),
        );

        if muted {
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx - size * 0.34,
                    y: cy - size * 0.34,
                },
                D2D_POINT_2F {
                    x: cx + size * 0.34,
                    y: cy + size * 0.34,
                },
                &brush,
                stroke * 1.1,
                Some(st),
            );
        }
    }
    Ok(())
}

/// Crisp vector Bluetooth icon with optional diagonal disabled slash.
pub fn draw_vec_bluetooth_ex(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    enabled: bool,
) -> Result<()> {
    draw_vec_bluetooth(surface, cx, cy, size, color)?;
    if !enabled {
        unsafe {
            let ctx = &surface.d2d_ctx;
            let brush = surface.get_or_create_brush(color)?;
            let st = round_stroke(surface);
            let stroke = (size * 0.11).clamp(1.15, 2.1);
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx - size * 0.32,
                    y: cy - size * 0.32,
                },
                D2D_POINT_2F {
                    x: cx + size * 0.32,
                    y: cy + size * 0.32,
                },
                &brush,
                stroke,
                Some(st),
            );
        }
    }
    Ok(())
}

/// Crisp compact AC power plug glyph (drawn inside TopBar battery when AC plugged & not charging).
pub fn draw_vec_plug(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.14).clamp(1.0, 1.8);
        // Vertical prongs on left
        for dy in [-size * 0.18, size * 0.18] {
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx - size * 0.36,
                    y: cy + dy,
                },
                D2D_POINT_2F {
                    x: cx - size * 0.10,
                    y: cy + dy,
                },
                &brush,
                stroke,
                Some(st),
            );
        }
        // Plug body
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - size * 0.14,
                    top: cy - size * 0.28,
                    right: cx + size * 0.20,
                    bottom: cy + size * 0.28,
                },
                radiusX: size * 0.10,
                radiusY: size * 0.10,
            },
            &brush,
        );
        // Cord tail
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx + size * 0.18,
                y: cy,
            },
            D2D_POINT_2F {
                x: cx + size * 0.40,
                y: cy,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector Display monitor icon centered at `(cx, cy)`.
pub fn draw_vec_display(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.10).clamp(1.1, 2.2);
        let hw = size * 0.43;
        let hh = size * 0.30;
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - hw,
                    top: cy - hh - size * 0.06,
                    right: cx + hw,
                    bottom: cy + hh - size * 0.06,
                },
                radiusX: size * 0.11,
                radiusY: size * 0.11,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx,
                y: cy + hh - size * 0.06,
            },
            D2D_POINT_2F {
                x: cx,
                y: cy + size * 0.38,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx - size * 0.22,
                y: cy + size * 0.38,
            },
            D2D_POINT_2F {
                x: cx + size * 0.22,
                y: cy + size * 0.38,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector macOS Control Center twin-toggle pills icon centered at `(cx, cy)`.
pub fn draw_vec_control_center(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.095).clamp(1.05, 1.9);
        let pw = size * 0.44;
        let ph = size * 0.17;
        // Top pill + right knob
        let top_y = cy - size * 0.20;
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - pw,
                    top: top_y - ph,
                    right: cx + pw,
                    bottom: top_y + ph,
                },
                radiusX: ph,
                radiusY: ph,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx + pw - ph * 1.15,
                    y: top_y,
                },
                radiusX: ph * 0.65,
                radiusY: ph * 0.65,
            },
            &brush,
        );
        // Bottom pill + left knob
        let bot_y = cy + size * 0.20;
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - pw,
                    top: bot_y - ph,
                    right: cx + pw,
                    bottom: bot_y + ph,
                },
                radiusX: ph,
                radiusY: ph,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx - pw + ph * 1.15,
                    y: bot_y,
                },
                radiusX: ph * 0.65,
                radiusY: ph * 0.65,
            },
            &brush,
        );
    }
    Ok(())
}

/// Minimalist layered-glass emblem for GlassShell (matching the embedded app icon).
pub fn draw_vec_glass_emblem(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let soft = D2D1_COLOR_F {
            a: (color.a * 0.42).clamp(0.0, 1.0),
            ..color
        };
        let soft_brush = surface.get_or_create_brush(soft)?;
        let st = round_stroke(surface);
        let sw = (size * 0.105).clamp(1.0, 1.9);
        let pane_half = size * 0.27;
        let shift_x = size * 0.115;
        let shift_y = size * 0.10;
        let rad = (size * 0.16).clamp(2.0, 5.0);

        // Back translucent glass pane (top-left)
        let back_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - shift_x - pane_half,
                top: cy - shift_y - pane_half,
                right: cx - shift_x + pane_half,
                bottom: cy - shift_y + pane_half,
            },
            radiusX: rad,
            radiusY: rad,
        };
        ctx.FillRoundedRectangle(&back_rr, &soft_brush);
        ctx.DrawRoundedRectangle(&back_rr, &brush, sw * 0.85, st);

        // Front elevated frosted pane (bottom-right)
        let front_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx + shift_x - pane_half,
                top: cy + shift_y - pane_half,
                right: cx + shift_x + pane_half,
                bottom: cy + shift_y + pane_half,
            },
            radiusX: rad,
            radiusY: rad,
        };
        ctx.FillRoundedRectangle(&front_rr, &brush);
    }
    Ok(())
}

/// Crisp dual-screen projection mode glyph (`0` = PC only, `1` = Duplicate, `2` = Extend, `3` = Second only).
pub fn draw_vec_projection_mode(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    mode: u8,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.095).clamp(1.0, 1.9);
        match mode {
            0 | 3 => {
                // Two adjacent displays with left (0) or right (3) filled
                let w = size * 0.34;
                let h = size * 0.25;
                let l_rect = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx - w * 1.15,
                        top: cy - h,
                        right: cx - size * 0.03,
                        bottom: cy + h,
                    },
                    radiusX: 1.5,
                    radiusY: 1.5,
                };
                let r_rect = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx + size * 0.03,
                        top: cy - h,
                        right: cx + w * 1.15,
                        bottom: cy + h,
                    },
                    radiusX: 1.5,
                    radiusY: 1.5,
                };
                if mode == 0 {
                    ctx.FillRoundedRectangle(&l_rect, &brush);
                    ctx.DrawRoundedRectangle(&r_rect, &brush, stroke, Some(st));
                } else {
                    ctx.DrawRoundedRectangle(&l_rect, &brush, stroke, Some(st));
                    ctx.FillRoundedRectangle(&r_rect, &brush);
                }
            }
            1 => {
                // Duplicate: single wide screen with inner mirrored screen
                let hw = size * 0.36;
                let hh = size * 0.25;
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx - hw,
                            top: cy - hh,
                            right: cx + hw,
                            bottom: cy + hh,
                        },
                        radiusX: 2.0,
                        radiusY: 2.0,
                    },
                    &brush,
                    stroke,
                    Some(st),
                );
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx - hw * 0.55,
                            top: cy - hh * 0.55,
                            right: cx + hw * 0.55,
                            bottom: cy + hh * 0.55,
                        },
                        radiusX: 1.2,
                        radiusY: 1.2,
                    },
                    &brush,
                );
            }
            _ => {
                // Extend: wide unified span across two filled panes
                let hw = size * 0.42;
                let hh = size * 0.24;
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx - hw,
                            top: cy - hh,
                            right: cx - size * 0.03,
                            bottom: cy + hh,
                        },
                        radiusX: 1.5,
                        radiusY: 1.5,
                    },
                    &brush,
                );
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx + size * 0.03,
                            top: cy - hh,
                            right: cx + hw,
                            bottom: cy + hh,
                        },
                        radiusX: 1.5,
                        radiusY: 1.5,
                    },
                    &brush,
                );
            }
        }
    }
    Ok(())
}

/// Crisp rotating circular refresh arc + arrow head centered at `(cx, cy)`.
pub fn draw_vec_refresh(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    angle_rad: f32,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.11).clamp(1.15, 2.0);
        let r = size * 0.34;
        let a1 = angle_rad + std::f32::consts::PI * 1.45;
        let p1 = D2D_POINT_2F {
            x: cx + r * a1.cos(),
            y: cy + r * a1.sin(),
        };
        draw_unit_path_stroke_rotated(
            surface,
            GEOM_KEY_REFRESH_ARC,
            cx,
            cy,
            size,
            angle_rad,
            &brush,
            stroke,
            st,
            |sink| {
                let ur = 0.34_f32;
                let ua1 = std::f32::consts::PI * 1.45;
                sink.BeginFigure(D2D_POINT_2F { x: ur, y: 0.0 }, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F {
                        x: ur * ua1.cos(),
                        y: ur * ua1.sin(),
                    },
                    size: D2D_SIZE_F {
                        width: ur,
                        height: ur,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_LARGE,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                Ok(())
            },
        )?;
        // Tiny arrowhead dot at leading edge p1
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: p1,
                radiusX: stroke * 0.9,
                radiusY: stroke * 0.9,
            },
            &brush,
        );
    }
    Ok(())
}

/// Crisp vector beamed music note centered at `(cx, cy)`.
pub fn draw_vec_music_note(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.11).clamp(1.2, 2.2);
        let x_l = cx - size * 0.18;
        let x_r = cx + size * 0.22;
        let top_y = cy - size * 0.30;
        let bot_y = cy + size * 0.22;
        ctx.DrawLine(
            D2D_POINT_2F {
                x: x_l + size * 0.04,
                y: top_y,
            },
            D2D_POINT_2F {
                x: x_r + size * 0.04,
                y: top_y - size * 0.06,
            },
            &brush,
            stroke * 1.4,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: x_l + size * 0.04,
                y: top_y,
            },
            D2D_POINT_2F {
                x: x_l + size * 0.04,
                y: bot_y,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: x_r + size * 0.04,
                y: top_y - size * 0.06,
            },
            D2D_POINT_2F {
                x: x_r + size * 0.04,
                y: bot_y - size * 0.05,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: x_l - size * 0.03,
                    y: bot_y + size * 0.03,
                },
                radiusX: size * 0.10,
                radiusY: size * 0.075,
            },
            &brush,
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: x_r - size * 0.03,
                    y: bot_y - size * 0.02,
                },
                radiusX: size * 0.10,
                radiusY: size * 0.075,
            },
            &brush,
        );
    }
    Ok(())
}

/// Crisp vector Sun with 8 rays (used for Night Light icon matching Screenshot 3).
pub fn draw_vec_sun(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.105).clamp(1.1, 2.0);
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: size * 0.18,
                radiusY: size * 0.18,
            },
            &brush,
        );
        let r0 = size * 0.28;
        let r1 = size * 0.42;
        for i in 0..8 {
            let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
            let (s, c) = ang.sin_cos();
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx + r0 * c,
                    y: cy + r0 * s,
                },
                D2D_POINT_2F {
                    x: cx + r1 * c,
                    y: cy + r1 * s,
                },
                &brush,
                stroke,
                Some(st),
            );
        }
    }
    Ok(())
}

/// Crisp vector audio output device glyph (monitor + speaker/receiver silhouette matching Screenshot 1).
pub fn draw_vec_output_device(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.095).clamp(1.0, 1.8);
        // Left monitor
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - size * 0.40,
                    top: cy - size * 0.26,
                    right: cx + size * 0.12,
                    bottom: cy + size * 0.16,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx - size * 0.24,
                y: cy + size * 0.28,
            },
            D2D_POINT_2F {
                x: cx - size * 0.04,
                y: cy + size * 0.28,
            },
            &brush,
            stroke,
            Some(st),
        );
        // Right mini speaker/device pill
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx + size * 0.18,
                    top: cy - size * 0.12,
                    right: cx + size * 0.40,
                    bottom: cy + size * 0.30,
                },
                radiusX: 1.6,
                radiusY: 1.6,
            },
            &brush,
        );
    }
    Ok(())
}

/// Crisp smooth scanning ring spinner (subtle track + bright rotating arc matching Screenshot 4).
pub fn draw_vec_spinner_ring(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    angle_rad: f32,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let track_c = D2D1_COLOR_F {
            r: color.r,
            g: color.g,
            b: color.b,
            a: color.a * 0.22,
        };
        let track_b = surface.get_or_create_brush(track_c)?;
        let arc_b = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.105).clamp(1.2, 2.1);
        let r = size * 0.38;
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: r,
                radiusY: r,
            },
            &track_b,
            stroke,
            Some(st),
        );
        let a0 = angle_rad;
        let a1 = angle_rad + std::f32::consts::PI * 0.85;
        let p0 = D2D_POINT_2F {
            x: cx + r * a0.cos(),
            y: cy + r * a0.sin(),
        };
        let p1 = D2D_POINT_2F {
            x: cx + r * a1.cos(),
            y: cy + r * a1.sin(),
        };
        draw_arc(surface, &arc_b, p0, p1, r, r, true, stroke, st)?;
    }
    Ok(())
}

/// Sleek macOS-style vector Laptop illustration for the "About This PC" window (Screenshot 5).
pub fn draw_vec_laptop(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    width: f32,
    height: f32,
    dark_mode: bool,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let lid_w = width * 0.82;
        let lid_h = height * 0.84;
        let lid_l = cx - lid_w * 0.5;
        let lid_t = cy - height * 0.5;
        let lid_r = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: lid_l,
                top: lid_t,
                right: lid_l + lid_w,
                bottom: lid_t + lid_h,
            },
            radiusX: 5.5,
            radiusY: 5.5,
        };
        let bezel_b = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.05,
            g: 0.05,
            b: 0.06,
            a: 1.0,
        })?;
        let chassis_b = surface.get_or_create_brush(if dark_mode {
            D2D1_COLOR_F {
                r: 0.44,
                g: 0.46,
                b: 0.50,
                a: 0.95,
            }
        } else {
            D2D1_COLOR_F {
                r: 0.55,
                g: 0.57,
                b: 0.62,
                a: 0.95,
            }
        })?;
        let screen_b = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.08,
            g: 0.09,
            b: 0.11,
            a: 1.0,
        })?;
        let base_b = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.72,
            g: 0.74,
            b: 0.78,
            a: 0.98,
        })?;
        let base_edge_b = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.40,
            g: 0.42,
            b: 0.46,
            a: 0.95,
        })?;

        ctx.FillRoundedRectangle(&lid_r, &bezel_b);
        ctx.DrawRoundedRectangle(&lid_r, &chassis_b, 1.3, None);

        // Inner dark screen
        let scr_pad = 3.5;
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: lid_l + scr_pad,
                    top: lid_t + scr_pad,
                    right: lid_l + lid_w - scr_pad,
                    bottom: lid_t + lid_h - scr_pad,
                },
                radiusX: 3.0,
                radiusY: 3.0,
            },
            &screen_b,
        );

        // Aluminum base deck + thumb notch
        let base_t = lid_t + lid_h - 0.5;
        let base_h = (height * 0.12).clamp(4.5, 7.0);
        let base_rect = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - width * 0.5,
                top: base_t,
                right: cx + width * 0.5,
                bottom: base_t + base_h,
            },
            radiusX: 2.5,
            radiusY: 2.5,
        };
        ctx.FillRoundedRectangle(&base_rect, &base_b);
        ctx.DrawRoundedRectangle(&base_rect, &base_edge_b, 0.8, None);
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - width * 0.08,
                    top: base_t,
                    right: cx + width * 0.08,
                    bottom: base_t + base_h * 0.42,
                },
                radiusX: 1.2,
                radiusY: 1.2,
            },
            &base_edge_b,
        );
    }
    Ok(())
}

/// Sleek macOS-style vector Desktop display illustration for desktop PCs in "About This PC".
pub fn draw_vec_desktop(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    width: f32,
    height: f32,
    dark_mode: bool,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let scr_w = width * 0.90;
        let scr_h = height * 0.72;
        let scr_l = cx - scr_w * 0.5;
        let scr_t = cy - height * 0.5;
        let chassis_b = surface.get_or_create_brush(if dark_mode {
            D2D1_COLOR_F {
                r: 0.55,
                g: 0.57,
                b: 0.62,
                a: 0.95,
            }
        } else {
            D2D1_COLOR_F {
                r: 0.48,
                g: 0.50,
                b: 0.56,
                a: 0.95,
            }
        })?;
        let bezel_b = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.06,
            g: 0.07,
            b: 0.09,
            a: 1.0,
        })?;
        let stand_b = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 0.66,
            g: 0.68,
            b: 0.72,
            a: 0.95,
        })?;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: scr_l,
                top: scr_t,
                right: scr_l + scr_w,
                bottom: scr_t + scr_h,
            },
            radiusX: 5.0,
            radiusY: 5.0,
        };
        ctx.FillRoundedRectangle(&rr, &bezel_b);
        ctx.DrawRoundedRectangle(&rr, &chassis_b, 1.5, None);
        // Stand neck + foot
        let neck_w = scr_w * 0.16;
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - neck_w * 0.5,
                    top: scr_t + scr_h,
                    right: cx + neck_w * 0.5,
                    bottom: scr_t + height * 0.92,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            },
            &stand_b,
        );
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - scr_w * 0.22,
                    top: scr_t + height * 0.90,
                    right: cx + scr_w * 0.22,
                    bottom: scr_t + height * 0.96,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &stand_b,
        );
    }
    Ok(())
}

fn draw_chevron_dir(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    dir: f32,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.14).clamp(1.2, 2.0);
        let dx = size * 0.16 * dir;
        let dy = size * 0.28;
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx - dx,
                y: cy - dy,
            },
            D2D_POINT_2F { x: cx + dx, y: cy },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F { x: cx + dx, y: cy },
            D2D_POINT_2F {
                x: cx - dx,
                y: cy + dy,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

pub fn draw_vec_chevron_right(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    draw_chevron_dir(surface, cx, cy, size, color, 1.0)
}

pub fn draw_vec_chevron_left(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    draw_chevron_dir(surface, cx, cy, size, color, -1.0)
}

/// Crisp vector airplane glyph centered at `(cx, cy)`.
pub fn draw_vec_airplane(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        draw_unit_path_fill(surface, GEOM_KEY_AIRPLANE, cx, cy, size, &brush, |sink| {
            let s = 0.44;
            sink.BeginFigure(D2D_POINT_2F { x: 0.0, y: -s }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&[
                D2D_POINT_2F {
                    x: s * 0.16,
                    y: -s * 0.30,
                },
                D2D_POINT_2F { x: s, y: s * 0.08 },
                D2D_POINT_2F { x: s, y: s * 0.28 },
                D2D_POINT_2F {
                    x: s * 0.16,
                    y: s * 0.12,
                },
                D2D_POINT_2F {
                    x: s * 0.14,
                    y: s * 0.62,
                },
                D2D_POINT_2F {
                    x: s * 0.42,
                    y: s * 0.84,
                },
                D2D_POINT_2F {
                    x: s * 0.42,
                    y: s * 0.98,
                },
                D2D_POINT_2F {
                    x: 0.0,
                    y: s * 0.84,
                },
                D2D_POINT_2F {
                    x: -s * 0.42,
                    y: s * 0.98,
                },
                D2D_POINT_2F {
                    x: -s * 0.42,
                    y: s * 0.84,
                },
                D2D_POINT_2F {
                    x: -s * 0.14,
                    y: s * 0.62,
                },
                D2D_POINT_2F {
                    x: -s * 0.16,
                    y: s * 0.12,
                },
                D2D_POINT_2F { x: -s, y: s * 0.28 },
                D2D_POINT_2F { x: -s, y: s * 0.08 },
                D2D_POINT_2F {
                    x: -s * 0.16,
                    y: -s * 0.30,
                },
            ]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            Ok(())
        })?;
    }
    Ok(())
}

/// Crisp vector universal accessibility human figure centered at `(cx, cy)`.
pub fn draw_vec_accessibility(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.105).clamp(1.25, 2.0);
        let s = size * 0.42;

        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx,
                    y: cy - s * 0.72,
                },
                radiusX: s * 0.18,
                radiusY: s * 0.18,
            },
            &brush,
        );
        // Outstretched arms
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx - s * 0.82,
                y: cy - s * 0.25,
            },
            D2D_POINT_2F {
                x: cx + s * 0.82,
                y: cy - s * 0.25,
            },
            &brush,
            stroke,
            Some(st),
        );
        // Torso
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx,
                y: cy - s * 0.30,
            },
            D2D_POINT_2F {
                x: cx,
                y: cy + s * 0.28,
            },
            &brush,
            stroke,
            Some(st),
        );
        // Left & right legs
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx,
                y: cy + s * 0.28,
            },
            D2D_POINT_2F {
                x: cx - s * 0.44,
                y: cy + s * 0.92,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx,
                y: cy + s * 0.28,
            },
            D2D_POINT_2F {
                x: cx + s * 0.44,
                y: cy + s * 0.92,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector Studio Effects (camera frame + sparkle star) icon centered at `(cx, cy)`.
pub fn draw_vec_camera_sparkles(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.095).clamp(1.2, 1.9);
        let s = size * 0.40;

        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - s,
                    top: cy - s * 0.68,
                    right: cx + s * 0.82,
                    bottom: cy + s * 0.78,
                },
                radiusX: 2.5,
                radiusY: 2.5,
            },
            &brush,
            stroke,
            Some(st),
        );
        // Inner portrait head + shoulders
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx - s * 0.12,
                    y: cy - s * 0.10,
                },
                radiusX: s * 0.22,
                radiusY: s * 0.22,
            },
            &brush,
            stroke * 0.9,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx - s * 0.46,
                y: cy + s * 0.48,
            },
            D2D_POINT_2F {
                x: cx + s * 0.22,
                y: cy + s * 0.48,
            },
            &brush,
            stroke,
            Some(st),
        );
        // Top-right 4-point sparkle
        let sx = cx + s * 0.76;
        let sy = cy - s * 0.62;
        let sr = s * 0.34;
        ctx.DrawLine(
            D2D_POINT_2F { x: sx - sr, y: sy },
            D2D_POINT_2F { x: sx + sr, y: sy },
            &brush,
            stroke * 0.9,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F { x: sx, y: sy - sr },
            D2D_POINT_2F { x: sx, y: sy + sr },
            &brush,
            stroke * 0.9,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp horizontal mixer sliders icon (right side of Sound slider row) centered at `(cx, cy)`.
pub fn draw_vec_mixer_sliders(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.095).clamp(1.2, 1.8);
        let s = size * 0.42;
        for (dy, kx) in [
            (-s * 0.52, -s * 0.22),
            (0.0, s * 0.35),
            (s * 0.52, -s * 0.10),
        ] {
            let y = cy + dy;
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - s, y },
                D2D_POINT_2F { x: cx + s, y },
                &brush,
                stroke,
                Some(st),
            );
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx + kx, y },
                    radiusX: stroke * 1.35,
                    radiusY: stroke * 1.35,
                },
                &brush,
            );
        }
    }
    Ok(())
}

/// Crisp Settings gear icon centered at `(cx, cy)`.
pub fn draw_vec_gear(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.11).clamp(1.25, 2.0);
        let r_mid = size * 0.30;
        let r_in = size * 0.13;
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: r_mid,
                radiusY: r_mid,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: r_in,
                radiusY: r_in,
            },
            &brush,
            stroke * 0.85,
            Some(st),
        );
        for i in 0..8 {
            let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
            let (s_a, c_a) = ang.sin_cos();
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx + c_a * (r_mid + stroke * 0.4),
                    y: cy + s_a * (r_mid + stroke * 0.4),
                },
                D2D_POINT_2F {
                    x: cx + c_a * (size * 0.45),
                    y: cy + s_a * (size * 0.45),
                },
                &brush,
                stroke * 1.05,
                Some(st),
            );
        }
    }
    Ok(())
}

/// Horizontal battery status glyph starting at left `x`, vertically centered at `cy`.
/// Compact, scalable monochrome battery glyph optically centered at `(cx, cy)` inside a
/// strict `size × size` DIP slot (used in navigation sidebars so it never overflows into labels).
pub fn draw_vec_battery_glyph(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.095).clamp(1.15, 1.8);
        let nub_w = (size * 0.11).clamp(1.2, 2.0);
        let nub_gap = (size * 0.07).clamp(0.8, 1.4);
        let body_w = (size - nub_w - nub_gap).max(size * 0.72);
        let body_h = (size * 0.56).max(6.5);
        let total_w = body_w + nub_gap + nub_w;
        let left = cx - total_w * 0.5;
        let top = cy - body_h * 0.5;
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left,
                    top,
                    right: left + body_w,
                    bottom: top + body_h,
                },
                radiusX: (size * 0.14).clamp(1.5, 2.6),
                radiusY: (size * 0.14).clamp(1.5, 2.6),
            },
            &brush,
            stroke,
            Some(st),
        );
        // Terminal nub
        let nub_h = (body_h * 0.42).max(2.6);
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: left + body_w + nub_gap,
                    top: cy - nub_h * 0.5,
                    right: left + body_w + nub_gap + nub_w,
                    bottom: cy + nub_h * 0.5,
                },
                radiusX: 0.75,
                radiusY: 0.75,
            },
            &brush,
        );
        // Inner charge fill (~72%)
        let pad = (stroke * 1.35).max(1.8);
        let inner_w = ((body_w - pad * 2.0) * 0.72).max(1.5);
        let inner_h = (body_h - pad * 2.0).max(2.0);
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: left + pad,
                    top: top + pad,
                    right: left + pad + inner_w,
                    bottom: top + pad + inner_h,
                },
                radiusX: 0.9,
                radiusY: 0.9,
            },
            &brush,
        );
    }
    Ok(())
}

/// Crisp monochrome Dock sidebar glyph optically centered at `(cx, cy)` inside `size × size`.
pub fn draw_vec_dock_glyph(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.095).clamp(1.15, 1.8);
        let hw = size * 0.44;
        let hh = size * 0.36;
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - hw,
                    top: cy - hh,
                    right: cx + hw,
                    bottom: cy + hh,
                },
                radiusX: size * 0.16,
                radiusY: size * 0.16,
            },
            &brush,
            stroke,
            Some(st),
        );
        // Bottom dock shelf bar inside screen frame
        let shelf_w = hw * 1.28;
        let shelf_h = (size * 0.16).max(2.0);
        let shelf_y = cy + hh - stroke - shelf_h - 0.8;
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - shelf_w * 0.5,
                    top: shelf_y,
                    right: cx + shelf_w * 0.5,
                    bottom: shelf_y + shelf_h,
                },
                radiusX: shelf_h * 0.5,
                radiusY: shelf_h * 0.5,
            },
            &brush,
        );
    }
    Ok(())
}

pub fn draw_vec_battery_status(
    surface: &GfxSurface,
    x: f32,
    cy: f32,
    pct: u8,
    charging: bool,
    saver: bool,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let w = 21.0_f32;
        let h = 11.5_f32;
        let top = cy - h * 0.5;
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top,
                    right: x + w,
                    bottom: top + h,
                },
                radiusX: 2.5,
                radiusY: 2.5,
            },
            &brush,
            1.2,
            None,
        );
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x + w + 1.0,
                    top: cy - 2.3,
                    right: x + w + 2.8,
                    bottom: cy + 2.3,
                },
                radiusX: 0.9,
                radiusY: 0.9,
            },
            &brush,
        );
        let fill_color = if saver {
            D2D1_COLOR_F {
                r: 0.24,
                g: 0.80,
                b: 0.48,
                a: color.a,
            }
        } else if charging {
            D2D1_COLOR_F {
                r: 0.30,
                g: 0.82,
                b: 0.48,
                a: color.a,
            }
        } else if pct <= 20 {
            D2D1_COLOR_F {
                r: 0.96,
                g: 0.35,
                b: 0.32,
                a: color.a,
            }
        } else {
            color
        };
        let fill_b = surface.get_or_create_brush(fill_color)?;
        let frac = (pct.min(100) as f32) / 100.0;
        let inner_w = (w - 4.4) * frac;
        if inner_w > 0.8 {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 2.2,
                        top: top + 2.2,
                        right: x + 2.2 + inner_w,
                        bottom: top + h - 2.2,
                    },
                    radiusX: 1.2,
                    radiusY: 1.2,
                },
                &fill_b,
            );
        }
    }
    Ok(())
}

/// Crisp vector Ethernet / RJ45 wired network port icon centered at `(cx, cy)`.
pub fn draw_vec_ethernet(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.095).clamp(1.15, 2.0);
        let hw = size * 0.38;
        let hh = size * 0.30;
        let box_top = cy - hh - size * 0.05;
        let box_bot = cy + hh - size * 0.05;
        ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - hw,
                    top: box_top,
                    right: cx + hw,
                    bottom: box_bot,
                },
                radiusX: size * 0.08,
                radiusY: size * 0.08,
            },
            &brush,
            stroke,
            Some(st),
        );
        // Pin contacts inside port
        for dx in [-0.18f32, 0.0, 0.18] {
            let px = cx + size * dx;
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: px,
                    y: box_top + stroke * 1.1,
                },
                D2D_POINT_2F {
                    x: px,
                    y: box_top + size * 0.16,
                },
                &brush,
                stroke * 0.9,
                Some(st),
            );
        }
        // Cable stem + horizontal LAN bar
        let stem_bot = cy + size * 0.38;
        ctx.DrawLine(
            D2D_POINT_2F { x: cx, y: box_bot },
            D2D_POINT_2F { x: cx, y: stem_bot },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx - hw * 0.85,
                y: stem_bot,
            },
            D2D_POINT_2F {
                x: cx + hw * 0.85,
                y: stem_bot,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector Power symbol (open circle + top vertical stem) centered at `(cx, cy)`.
pub fn draw_vec_power(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.11).clamp(1.4, 3.0);
        let r = size * 0.36;
        draw_unit_path_stroke(
            surface,
            GEOM_KEY_POWER_ARC,
            cx,
            cy,
            size,
            &brush,
            stroke,
            st,
            |sink| {
                let ur = 0.36_f32;
                let start_ang = -50.0_f32.to_radians();
                let end_ang = 230.0_f32.to_radians();
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: ur * start_ang.cos(),
                        y: ur * start_ang.sin(),
                    },
                    D2D1_FIGURE_BEGIN_HOLLOW,
                );
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F {
                        x: ur * end_ang.cos(),
                        y: ur * end_ang.sin(),
                    },
                    size: D2D_SIZE_F {
                        width: ur,
                        height: ur,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_LARGE,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                Ok(())
            },
        )?;
        ctx.DrawLine(
            D2D_POINT_2F {
                x: cx,
                y: cy - r * 1.15,
            },
            D2D_POINT_2F {
                x: cx,
                y: cy - r * 0.08,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector Restart circular arrow centered at `(cx, cy)`.
pub fn draw_vec_restart_arrow(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    draw_vec_refresh(surface, cx, cy, size, color, 0.0)
}

/// Crisp vector Sign Out icon (doorframe + exit arrow) centered at `(cx, cy)`.
pub fn draw_vec_sign_out(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.10).clamp(1.3, 2.8);
        draw_unit_path_stroke(
            surface,
            GEOM_KEY_SIGN_OUT_DOOR,
            cx,
            cy,
            size,
            &brush,
            stroke,
            st,
            |sink| {
                let h = 0.38;
                let left = -0.36;
                let door_right = 0.04;
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: door_right,
                        y: -h,
                    },
                    D2D1_FIGURE_BEGIN_HOLLOW,
                );
                sink.AddLines(&[
                    D2D_POINT_2F { x: left, y: -h },
                    D2D_POINT_2F { x: left, y: h },
                    D2D_POINT_2F {
                        x: door_right,
                        y: h,
                    },
                ]);
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                Ok(())
            },
        )?;

        // Exit arrow pointing right
        let tip_x = cx + size * 0.40;
        let arrow_start = cx - size * 0.08;
        let ah = size * 0.16;
        ctx.DrawLine(
            D2D_POINT_2F {
                x: arrow_start,
                y: cy,
            },
            D2D_POINT_2F { x: tip_x, y: cy },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: tip_x - ah,
                y: cy - ah,
            },
            D2D_POINT_2F { x: tip_x, y: cy },
            &brush,
            stroke,
            Some(st),
        );
        ctx.DrawLine(
            D2D_POINT_2F {
                x: tip_x - ah,
                y: cy + ah,
            },
            D2D_POINT_2F { x: tip_x, y: cy },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector checkmark icon centered at `(cx, cy)`.
pub fn draw_vec_check(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let stroke = (size * 0.14).clamp(1.3, 2.4);
        draw_unit_path_stroke(
            surface,
            GEOM_KEY_CHECK,
            cx,
            cy,
            size,
            &brush,
            stroke,
            st,
            |sink| {
                sink.BeginFigure(D2D_POINT_2F { x: -0.34, y: 0.02 }, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLines(&[
                    D2D_POINT_2F { x: -0.08, y: 0.28 },
                    D2D_POINT_2F { x: 0.36, y: -0.24 },
                ]);
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                Ok(())
            },
        )?;
    }
    Ok(())
}

/// Optically centered vector Play triangle (`▶`) cached as a unit path geometry.
pub fn draw_vec_media_play(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        draw_unit_path_fill(surface, GEOM_KEY_MEDIA_PLAY, cx, cy, size, &brush, |sink| {
            sink.BeginFigure(
                D2D_POINT_2F { x: -0.26, y: -0.36 },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLines(&[
                D2D_POINT_2F { x: -0.26, y: 0.36 },
                D2D_POINT_2F { x: 0.38, y: 0.0 },
            ]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            Ok(())
        })?;
    }
    Ok(())
}

/// Crisp vector Pause glyph (`❚❚`) with optically balanced rounded bars.
pub fn draw_vec_media_pause(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let ctx = &surface.d2d_ctx;
        let half_h = size * 0.35;
        let bar_w = (size * 0.21).max(1.8);
        let gap = (size * 0.16).max(1.6);
        let r = (bar_w * 0.36).clamp(0.8, 2.2);
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - gap * 0.5 - bar_w,
                    top: cy - half_h,
                    right: cx - gap * 0.5,
                    bottom: cy + half_h,
                },
                radiusX: r,
                radiusY: r,
            },
            &brush,
        );
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx + gap * 0.5,
                    top: cy - half_h,
                    right: cx + gap * 0.5 + bar_w,
                    bottom: cy + half_h,
                },
                radiusX: r,
                radiusY: r,
            },
            &brush,
        );
    }
    Ok(())
}

/// Crisp vector Previous Track glyph (`|◀`) cached as a unit path geometry.
pub fn draw_vec_media_prev(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let ctx = &surface.d2d_ctx;
        let half_h = size * 0.33;
        let bar_w = (size * 0.13).max(1.3);
        let r = (bar_w * 0.4).clamp(0.5, 1.2);
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - size * 0.35,
                    top: cy - half_h,
                    right: cx - size * 0.35 + bar_w,
                    bottom: cy + half_h,
                },
                radiusX: r,
                radiusY: r,
            },
            &brush,
        );
        draw_unit_path_fill(surface, GEOM_KEY_MEDIA_PREV, cx, cy, size, &brush, |sink| {
            sink.BeginFigure(D2D_POINT_2F { x: -0.18, y: 0.0 }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&[
                D2D_POINT_2F { x: 0.34, y: -0.33 },
                D2D_POINT_2F { x: 0.34, y: 0.33 },
            ]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            Ok(())
        })?;
    }
    Ok(())
}

/// Crisp vector Next Track glyph (`▶|`) cached as a unit path geometry.
pub fn draw_vec_media_next(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let ctx = &surface.d2d_ctx;
        let half_h = size * 0.33;
        let bar_w = (size * 0.13).max(1.3);
        let r = (bar_w * 0.4).clamp(0.5, 1.2);
        draw_unit_path_fill(surface, GEOM_KEY_MEDIA_NEXT, cx, cy, size, &brush, |sink| {
            sink.BeginFigure(
                D2D_POINT_2F { x: -0.34, y: -0.33 },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLines(&[
                D2D_POINT_2F { x: -0.34, y: 0.33 },
                D2D_POINT_2F { x: 0.18, y: 0.0 },
            ]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            Ok(())
        })?;
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx + size * 0.35 - bar_w,
                    top: cy - half_h,
                    right: cx + size * 0.35,
                    bottom: cy + half_h,
                },
                radiusX: r,
                radiusY: r,
            },
            &brush,
        );
    }
    Ok(())
}
