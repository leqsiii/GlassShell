use crate::surface::GfxSurface;
use windows::core::Result;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1GeometrySink, ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};

const GEOM_KEY_BLUETOOTH: u64 = 0x4943_0001;
const GEOM_KEY_MOON: u64 = 0x4943_0002;
const GEOM_KEY_THEME_HALF: u64 = 0x4943_0003;
const GEOM_KEY_SPEAKER_BODY: u64 = 0x4943_0004;
const GEOM_KEY_LEAF: u64 = 0x4943_0005;
const GEOM_KEY_BOLT: u64 = 0x4943_0006;
const GEOM_KEY_REFRESH_ARC: u64 = 0x4943_0007;
const GEOM_KEY_RESET_ARROW: u64 = 0x4943_0014;
const GEOM_KEY_PENCIL: u64 = 0x4943_0015;
const GEOM_KEY_AIRPLANE: u64 = 0x4943_0008;
const GEOM_KEY_POWER_ARC: u64 = 0x4943_0009;
const GEOM_KEY_SIGN_OUT_DOOR: u64 = 0x4943_000A;
const GEOM_KEY_CHECK: u64 = 0x4943_000B;
const GEOM_KEY_MEDIA_PLAY: u64 = 0x4943_000C;
const GEOM_KEY_MEDIA_PREV: u64 = 0x4943_000D;
const GEOM_KEY_MEDIA_NEXT: u64 = 0x4943_000E;
const GEOM_KEY_GEAR: u64 = 0x4943_000F;
const GEOM_KEY_EARBUD_LEFT: u64 = 0x4943_0010;
const GEOM_KEY_EARBUD_RIGHT: u64 = 0x4943_0011;
const GEOM_KEY_PAIR_LEFT: u64 = 0x4943_0012;
const GEOM_KEY_PAIR_RIGHT: u64 = 0x4943_0013;
const GEOM_NS_ARC: u64 = 0x4152_0000_0000_0000;

/// Helper that renders an optically balanced macOS squircle shell inside `rect` with a transparent
/// margin of `ICON_MARGIN` (matching the optical mass of native `.exe` icons), soft elevation shadow,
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
    let inset = (w.min(h) * glass_core::design::ICON_MARGIN)
        .round()
        .max(1.5);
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

/// The one stroke width of the icon set (DESIGN.md): 1.5 DIP, 1.35 DIP for icons under 14 DIP.
/// Marks under 11 DIP get thinner so their details stay apart; large pictures keep the
/// proportion of a 20 DIP icon.
pub fn icon_stroke(size: f32) -> f32 {
    if size < 11.0 {
        (size * 0.123).max(0.9)
    } else if size < 14.0 {
        1.35
    } else {
        1.5_f32.max(size * 0.075)
    }
}

/// Brings an icon to the common optical size: `[scale, shift x, shift y]` of its drawing, with
/// the centre on the pixel grid so the same icon looks the same everywhere.
fn fit(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    [scale, dx, dy]: [f32; 3],
) -> (f32, f32, f32) {
    let stroke = icon_stroke(size);
    (
        on_grid(surface, cx + size * dx, stroke),
        on_grid(surface, cy + size * dy, stroke),
        size * scale,
    )
}

/// Moves the middle of a line to where its edges are sharpest: a pixel centre for an odd width
/// in pixels, a pixel border for an even one.
fn on_grid(surface: &GfxSurface, v: f32, stroke: f32) -> f32 {
    let scale = surface.dpi() / 96.0;
    let half = if (stroke * scale - 0.1).round() as i32 % 2 == 1 {
        0.5
    } else {
        0.0
    };
    ((v * scale - half).round() + half) / scale
}

/// A straight line; a horizontal or vertical one lands on the pixel grid.
unsafe fn line<'a>(
    surface: &GfxSurface,
    mut a: D2D_POINT_2F,
    mut b: D2D_POINT_2F,
    brush: &ID2D1SolidColorBrush,
    stroke: f32,
    style: impl Into<Option<&'a ID2D1StrokeStyle>>,
) {
    if (a.x - b.x).abs() < 0.01 {
        a.x = on_grid(surface, a.x, stroke);
        b.x = a.x;
    } else if (a.y - b.y).abs() < 0.01 {
        a.y = on_grid(surface, a.y, stroke);
        b.y = a.y;
    }
    surface.d2d_ctx.DrawLine(a, b, brush, stroke, style.into());
}

/// The outline of a rounded rectangle with its sides on the pixel grid.
unsafe fn outline<'a>(
    surface: &GfxSurface,
    shape: &D2D1_ROUNDED_RECT,
    brush: &ID2D1SolidColorBrush,
    stroke: f32,
    style: impl Into<Option<&'a ID2D1StrokeStyle>>,
) {
    let mut shape = *shape;
    let r = &mut shape.rect;
    for v in [&mut r.left, &mut r.top, &mut r.right, &mut r.bottom] {
        *v = on_grid(surface, *v, stroke);
    }
    surface
        .d2d_ctx
        .DrawRoundedRectangle(&shape, brush, stroke, style.into());
}

/// A filled rounded rectangle with its sides on pixel borders, at least one pixel wide.
unsafe fn block(surface: &GfxSurface, shape: &D2D1_ROUNDED_RECT, brush: &ID2D1SolidColorBrush) {
    let px = 96.0 / surface.dpi();
    let mut shape = *shape;
    let r = &mut shape.rect;
    let snap = |lo: &mut f32, hi: &mut f32| {
        let len = ((*hi - *lo) / px).round().max(1.0);
        *lo = (((*lo + *hi) * 0.5 / px) - len * 0.5).round() * px;
        *hi = *lo + len * px;
    };
    snap(&mut r.left, &mut r.right);
    snap(&mut r.top, &mut r.bottom);
    surface.d2d_ctx.FillRoundedRectangle(&shape, brush);
}

/// An almost closed circle with an arrow head: refresh and restart turn clockwise, reset is the
/// mirror image.
fn circular_arrow(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    angle_rad: f32,
    mirrored: bool,
) -> Result<()> {
    let side = if mirrored { -1.0 } else { 1.0 };
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.92, -0.03 * side, 0.0]);
    let key = if mirrored {
        GEOM_KEY_RESET_ARROW
    } else {
        GEOM_KEY_REFRESH_ARC
    };
    let p = |x: f32, y: f32| D2D_POINT_2F { x: x * side, y };
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        draw_unit_path_stroke_rotated(
            surface,
            key,
            cx,
            cy,
            size,
            angle_rad,
            &brush,
            stroke,
            st,
            |sink| {
                sink.BeginFigure(p(0.354, 0.125), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: p(0.265, -0.265),
                    size: D2D_SIZE_F {
                        width: 0.375,
                        height: 0.375,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: if mirrored {
                        D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                    } else {
                        D2D1_SWEEP_DIRECTION_CLOCKWISE
                    },
                    arcSize: D2D1_ARC_SIZE_LARGE,
                });
                sink.AddLine(p(0.44, -0.10));
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                sink.BeginFigure(p(0.44, -0.35), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLine(p(0.44, -0.10));
                sink.AddLine(p(0.19, -0.10));
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                Ok(())
            },
        )
    }
}

/// Plus, or minus without the vertical line.
fn plus_minus(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    plus: bool,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.0, 0.0, 0.0]);
    let r = size * 0.32;
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = Some(round_stroke(surface));
        let p = |x: f32, y: f32| D2D_POINT_2F { x, y };
        line(surface, p(cx - r, cy), p(cx + r, cy), &brush, stroke, st);
        if plus {
            line(surface, p(cx, cy - r), p(cx, cy + r), &brush, stroke, st);
        }
    }
    Ok(())
}

/// Plus: add an item, one step up.
pub fn draw_vec_plus(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    plus_minus(surface, cx, cy, size, color, true)
}

/// Minus: one step down.
pub fn draw_vec_minus(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    plus_minus(surface, cx, cy, size, color, false)
}

/// Pencil: edit.
pub fn draw_vec_pencil(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        draw_unit_path_stroke(
            surface,
            GEOM_KEY_PENCIL,
            cx,
            cy,
            size,
            &brush,
            icon_stroke(size),
            round_stroke(surface),
            |sink| {
                let p = |x: f32, y: f32| D2D_POINT_2F { x, y };
                sink.BeginFigure(p(-0.37, 0.37), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLines(&[
                    p(-0.31, 0.12),
                    p(0.18, -0.37),
                    p(0.37, -0.18),
                    p(-0.12, 0.31),
                ]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.BeginFigure(p(0.05, -0.24), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLine(p(0.24, -0.05));
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                Ok(())
            },
        )
    }
}

/// Six dots: drag to reorder.
pub fn draw_vec_drag_grip(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.0, 0.0, 0.0]);
    let r = (size * 0.075).max(1.0);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        for dx in [-0.15, 0.15] {
            for dy in [-0.28, 0.0, 0.28] {
                surface.d2d_ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: cx + size * dx,
                            y: cy + size * dy,
                        },
                        radiusX: r,
                        radiusY: r,
                    },
                    &brush,
                );
            }
        }
    }
    Ok(())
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.00, 0.00, 0.00]);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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
        line(
            surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.04, 0.00, -0.02]);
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.94, -0.02, 0.00]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.11, 0.00, -0.07]);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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
        line(
            surface,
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
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.15, 0.10, -0.01]);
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.08, 0.00, 0.00]);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.12, 0.00, -0.01]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let s = size * 0.24;
        outline(
            surface,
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
        outline(
            surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.18, -0.01, 0.00]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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
            line(
                surface,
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
            line(
                surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.06, 0.00, 0.00]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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
        line(
            surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.90, 0.00, -0.03]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let w = size * 0.34;
        let top_y = cy - size * 0.24;
        let bot_y = cy + size * 0.30;
        line(
            surface,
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
        line(
            surface,
            D2D_POINT_2F { x: cx, y: top_y },
            D2D_POINT_2F { x: cx, y: bot_y },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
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
            line(
                surface,
                D2D_POINT_2F { x: sx, y: top_y },
                D2D_POINT_2F {
                    x: sx,
                    y: cy + size * 0.10,
                },
                &brush,
                stroke * 0.85,
                Some(st),
            );
            line(
                surface,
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
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.06, 0.00, 0.00]);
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.19, 0.02, -0.02]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let cup_l = cx - size * 0.28;
        let cup_r = cx + size * 0.16;
        let cup_t = cy - size * 0.06;
        let cup_b = cy + size * 0.32;
        outline(
            surface,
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
            line(
                surface,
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
    let stroke = icon_stroke(size);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let body_w = size * 0.60;
        let body_h = size * 0.42;
        let body_t = cy - size * 0.04;
        outline(
            surface,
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
        let sh_r = size * 0.18;
        let leg_t = body_t - size * 0.13;
        for x in [cx - sh_r, cx + sh_r] {
            line(
                surface,
                D2D_POINT_2F { x, y: body_t },
                D2D_POINT_2F { x, y: leg_t },
                &brush,
                stroke,
                Some(st),
            );
        }
        draw_arc(
            surface,
            &brush,
            D2D_POINT_2F {
                x: cx - sh_r,
                y: leg_t,
            },
            D2D_POINT_2F {
                x: cx + sh_r,
                y: leg_t,
            },
            sh_r,
            sh_r,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.12, 0.00, -0.03]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);

        let cap_w = size * 0.24;
        let cap_h = size * 0.44;
        let cap_t = cy - size * 0.36;
        block(
            surface,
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

        line(
            surface,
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
        line(
            surface,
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
            line(
                surface,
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
    let stroke = icon_stroke(size);
    draw_vec_bluetooth(surface, cx, cy, size, color)?;
    if !enabled {
        unsafe {
            let brush = surface.get_or_create_brush(color)?;
            let st = round_stroke(surface);
            line(
                surface,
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
    let stroke = icon_stroke(size);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        // Vertical prongs on left
        for dy in [-size * 0.18, size * 0.18] {
            line(
                surface,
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
        block(
            surface,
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
        line(
            surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.97, 0.00, -0.01]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let hw = size * 0.43;
        let hh = size * 0.30;
        outline(
            surface,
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
        line(
            surface,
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
        line(
            surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.99, 0.00, 0.00]);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let pw = size * 0.44;
        let ph = size * 0.17;
        // Top pill + right knob
        let top_y = cy - size * 0.20;
        outline(
            surface,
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
        outline(
            surface,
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
    let sw = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.03, 0.01, 0.02]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let soft = D2D1_COLOR_F {
            a: (color.a * 0.42).clamp(0.0, 1.0),
            ..color
        };
        let soft_brush = surface.get_or_create_brush(soft)?;
        let st = round_stroke(surface);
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
        block(surface, &back_rr, &soft_brush);
        outline(surface, &back_rr, &brush, sw * 0.85, st);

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
        block(surface, &front_rr, &brush);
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.05, 0.00, 0.00]);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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
                    outline(surface, &r_rect, &brush, stroke, Some(st));
                } else {
                    outline(surface, &l_rect, &brush, stroke, Some(st));
                    ctx.FillRoundedRectangle(&r_rect, &brush);
                }
            }
            1 => {
                // Duplicate: single wide screen with inner mirrored screen
                let hw = size * 0.36;
                let hh = size * 0.25;
                outline(
                    surface,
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
    circular_arrow(surface, cx, cy, size, color, angle_rad, false)
}

/// Crisp vector beamed music note centered at `(cx, cy)`.
pub fn draw_vec_music_note(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.09, -0.01, 0.05]);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let x_l = cx - size * 0.18;
        let x_r = cx + size * 0.22;
        let top_y = cy - size * 0.30;
        let bot_y = cy + size * 0.22;
        line(
            surface,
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
        line(
            surface,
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
        line(
            surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.01, 0.00, 0.00]);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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
            line(
                surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.08, 0.02, 0.00]);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        // Left monitor
        outline(
            surface,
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
        line(
            surface,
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
    let stroke = icon_stroke(size);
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

/// Chevron up (`up`) or down: expand and collapse.
pub fn draw_vec_chevron_vertical(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    up: bool,
) -> Result<()> {
    let dir = if up { -1.0 } else { 1.0 };
    let (dx, dy) = (size * 0.28, size * 0.16 * dir);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let (stroke, st) = (icon_stroke(size), Some(round_stroke(surface)));
        let tip = D2D_POINT_2F { x: cx, y: cy + dy };
        for x in [cx - dx, cx + dx] {
            line(
                surface,
                D2D_POINT_2F { x, y: cy - dy },
                tip,
                &brush,
                stroke,
                st,
            );
        }
    }
    Ok(())
}

/// Pulse line: device health.
pub fn draw_vec_pulse(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let p = |x: f32, y: f32| D2D_POINT_2F {
        x: cx + size * x,
        y: cy + size * y,
    };
    let points = [
        p(-0.46, 0.04),
        p(-0.20, 0.04),
        p(-0.09, -0.30),
        p(0.08, 0.32),
        p(0.20, 0.04),
        p(0.46, 0.04),
    ];
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let (stroke, st) = (icon_stroke(size), Some(round_stroke(surface)));
        for pair in points.windows(2) {
            line(surface, pair[0], pair[1], &brush, stroke, st);
        }
    }
    Ok(())
}

/// The color a brush paints with, for icons that take a color.
pub fn brush_ink(brush: &ID2D1SolidColorBrush) -> D2D1_COLOR_F {
    // SAFETY: Reads two properties of a live brush.
    unsafe {
        let mut color = brush.GetColor();
        color.a *= brush.GetOpacity();
        color
    }
}

type IconFn = fn(&GfxSurface, f32, f32, f32, D2D1_COLOR_F) -> Result<()>;

/// The icon that stands for a symbol in a label.
fn symbol_icon(symbol: &str) -> Option<IconFn> {
    Some(match symbol {
        "+" => draw_vec_plus,
        "−" => draw_vec_minus,
        "×" => draw_vec_close_x,
        "✓" => draw_vec_check,
        "☾" => draw_vec_moon,
        "☀" => draw_vec_sun,
        "✎" => draw_vec_pencil,
        _ => return None,
    })
}

/// Draws a label such as `+`, `+ Add` or `✓ Snap` with an icon in place of the symbol, so its look
/// does not depend on the fonts of the PC. Icon and text are centred together or start at the
/// leading edge. Any other label is drawn as plain text.
#[allow(clippy::too_many_arguments)]
pub fn draw_symbol_text(
    surface: &GfxSurface,
    label: &str,
    font: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    size: f32,
    color: D2D1_COLOR_F,
    centered: bool,
    rtl: bool,
) {
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    let (symbol, text) = label.split_once(' ').unwrap_or((label, ""));
    let (text, area) = match symbol_icon(symbol).map(|icon| (icon, text)) {
        Some((icon, "")) => {
            let cx = (rect.left + rect.right) * 0.5;
            let _ = icon(surface, cx, (rect.top + rect.bottom) * 0.5, size, color);
            return;
        }
        Some((icon, text)) => {
            let taken = size + 4.0;
            let free = rect.right - rect.left - taken;
            let width = (surface.measure_text_width(text, font).ceil() + 2.0).min(free);
            let pad = if centered { (free - width) * 0.5 } else { 0.0 };
            let (icon_x, left) = if rtl {
                (
                    rect.right - pad - size * 0.5,
                    rect.right - pad - taken - width,
                )
            } else {
                (rect.left + pad + size * 0.5, rect.left + pad + taken)
            };
            let _ = icon(surface, icon_x, (rect.top + rect.bottom) * 0.5, size, color);
            let area = D2D_RECT_F {
                left,
                right: left + width,
                ..rect
            };
            (text, area)
        }
        None => (label, rect),
    };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: Called inside a frame of this surface.
    unsafe {
        surface.d2d_ctx.DrawText(
            &utf16,
            font,
            &area,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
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
        let stroke = icon_stroke(size);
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
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.02, 0.00, -0.01]);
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.05, 0.00, -0.03]);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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
        line(
            surface,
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
        line(
            surface,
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
        line(
            surface,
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
        line(
            surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.96, -0.02, 0.03]);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let s = size * 0.40;

        outline(
            surface,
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
        line(
            surface,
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
        line(
            surface,
            D2D_POINT_2F { x: sx - sr, y: sy },
            D2D_POINT_2F { x: sx + sr, y: sy },
            &brush,
            stroke * 0.9,
            Some(st),
        );
        line(
            surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.99, 0.00, 0.01]);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let s = size * 0.42;
        for (dy, kx) in [
            (-s * 0.52, -s * 0.22),
            (0.0, s * 0.35),
            (s * 0.52, -s * 0.10),
        ] {
            let y = cy + dy;
            line(
                surface,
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

/// Crisp hollow-center 8-tooth mechanical Settings cog centered at `(cx, cy)`.
/// Uses a cached unit-space `ID2D1PathGeometry` (8 rounded teeth silhouette + empty circular
/// inner bore, uniform `1.5 DIP` round stroke) so it never reads like a brightness sun icon.
pub fn draw_vec_gear(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.99, 0.00, 0.00]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        draw_unit_path_stroke(
            surface,
            GEOM_KEY_GEAR,
            cx,
            cy,
            size,
            &brush,
            stroke,
            st,
            |sink| {
                let r_outer = 0.43_f32;
                let r_root = 0.31_f32;
                let r_hole = 0.145_f32;
                let half_gap = 0.21_f32;
                let half_tip = 0.125_f32;
                let pt = |r: f32, a: f32| {
                    let (sa, ca) = a.sin_cos();
                    D2D_POINT_2F {
                        x: ca * r,
                        y: sa * r,
                    }
                };
                // Outer 8-tooth gear silhouette (32 vertices around 360°)
                let a0 = -std::f32::consts::FRAC_PI_2;
                sink.BeginFigure(pt(r_root, a0 - half_gap), D2D1_FIGURE_BEGIN_HOLLOW);
                for i in 0..8 {
                    let ac = a0 + (i as f32) * std::f32::consts::FRAC_PI_4;
                    if i > 0 {
                        sink.AddLine(pt(r_root, ac - half_gap));
                    }
                    sink.AddLine(pt(r_outer, ac - half_tip));
                    sink.AddLine(pt(r_outer, ac + half_tip));
                    sink.AddLine(pt(r_root, ac + half_gap));
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);

                // Empty hollow circular center bore
                sink.BeginFigure(D2D_POINT_2F { x: r_hole, y: 0.0 }, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F { x: -r_hole, y: 0.0 },
                    size: D2D_SIZE_F {
                        width: r_hole,
                        height: r_hole,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F { x: r_hole, y: 0.0 },
                    size: D2D_SIZE_F {
                        width: r_hole,
                        height: r_hole,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                Ok(())
            },
        )?;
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.88, 0.02, 0.00]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let nub_w = (size * 0.11).clamp(1.2, 2.0);
        let nub_gap = (size * 0.07).clamp(0.8, 1.4);
        let body_w = (size - nub_w - nub_gap).max(size * 0.72);
        let body_h = (size * 0.56).max(6.5);
        let total_w = body_w + nub_gap + nub_w;
        let left = cx - total_w * 0.5;
        let top = cy - body_h * 0.5;
        outline(
            surface,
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
        block(
            surface,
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
        block(
            surface,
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

/// A rounded rectangle around (`cx`, `cy`) with half sizes `hw` and `hh`.
fn round_at(cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - hw,
            top: cy - hh,
            right: cx + hw,
            bottom: cy + hh,
        },
        radiusX: r,
        radiusY: r,
    }
}

/// Part of a circle as short strokes with round ends; angles in turns, clockwise from the right.
unsafe fn turn_arc(
    surface: &GfxSurface,
    (cx, cy, r): (f32, f32, f32),
    (from, to): (f32, f32),
    brush: &ID2D1SolidColorBrush,
    stroke: f32,
) {
    const STEPS: usize = 20;
    let at = |i: usize| {
        let a = (from + (to - from) * i as f32 / STEPS as f32) * std::f32::consts::TAU;
        D2D_POINT_2F {
            x: cx + a.cos() * r,
            y: cy + a.sin() * r,
        }
    };
    let st = round_stroke(surface);
    for i in 0..STEPS {
        line(surface, at(i), at(i + 1), brush, stroke, Some(st));
    }
}

/// The Dock: a shelf with three icons on it.
pub fn draw_vec_dock_glyph(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.00, 0.00, 0.00]);
    // SAFETY: called inside the surface's active draw session.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let shelf = round_at(cx, cy, size * 0.48, size * 0.27, size * 0.17);
        outline(surface, &shelf, &brush, stroke, Some(round_stroke(surface)));
        for x in [-0.23, 0.0, 0.23] {
            let d = size * 0.075;
            block(surface, &round_at(cx + size * x, cy, d, d, d * 0.6), &brush);
        }
    }
    Ok(())
}

/// Glass Island: a solid capsule.
pub fn draw_vec_island(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.00, 0.00, 0.00]);
    // SAFETY: called inside the surface's active draw session.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let h = size * 0.23;
        block(surface, &round_at(cx, cy, size * 0.48, h, h), &brush);
    }
    Ok(())
}

/// The Top Bar: a screen with a solid strip along its top.
pub fn draw_vec_top_bar(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.00, 0.00, 0.00]);
    // SAFETY: called inside the surface's active draw session.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let screen = round_at(cx, cy, size * 0.45, size * 0.37, size * 0.14);
        outline(
            surface,
            &screen,
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
        let strip = round_at(cx, cy - size * 0.24, size * 0.45, size * 0.13, size * 0.10);
        block(surface, &strip, &brush);
    }
    Ok(())
}

/// Window previews: a solid window in front of an outlined one.
pub fn draw_vec_windows(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.00, 0.00, 0.00]);
    // SAFETY: called inside the surface's active draw session.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let back = round_at(
            cx - size * 0.10,
            cy - size * 0.10,
            size * 0.32,
            size * 0.27,
            size * 0.10,
        );
        outline(surface, &back, &brush, stroke, Some(round_stroke(surface)));
        let front = round_at(
            cx + size * 0.15,
            cy + size * 0.15,
            size * 0.31,
            size * 0.26,
            size * 0.10,
        );
        block(surface, &front, &brush);
    }
    Ok(())
}

/// Start Menu: a rounded frame with a 2x2 app grid.
pub fn draw_vec_start_menu(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.00, 0.00, 0.00]);
    // SAFETY: called inside the surface's active draw session.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        for (dx, dy) in [(-0.17, -0.17), (0.17, -0.17), (-0.17, 0.17), (0.17, 0.17)] {
            block(
                surface,
                &round_at(
                    cx + dx * size,
                    cy + dy * size,
                    size * 0.12,
                    size * 0.12,
                    size * 0.035,
                ),
                &brush,
            );
        }
    }
    Ok(())
}

/// Tools: a wand with two sparks.
pub fn draw_vec_wand(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.00, 0.00, 0.00]);
    // SAFETY: called inside the surface's active draw session.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * -0.38,
                y: cy + size * 0.4,
            },
            D2D_POINT_2F {
                x: cx + size * 0.14,
                y: cy + size * -0.12,
            },
            &brush,
            stroke * 1.7,
            Some(round_stroke(surface)),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * 0.3,
                y: cy + size * -0.46,
            },
            D2D_POINT_2F {
                x: cx + size * 0.3,
                y: cy + size * -0.2,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * 0.17,
                y: cy + size * -0.33,
            },
            D2D_POINT_2F {
                x: cx + size * 0.43,
                y: cy + size * -0.33,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * -0.22,
                y: cy + size * -0.38,
            },
            D2D_POINT_2F {
                x: cx + size * -0.22,
                y: cy + size * -0.18,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * -0.32,
                y: cy + size * -0.28,
            },
            D2D_POINT_2F {
                x: cx + size * -0.12,
                y: cy + size * -0.28,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * 0.34,
                y: cy + size * 0.06,
            },
            D2D_POINT_2F {
                x: cx + size * 0.34,
                y: cy + size * 0.26,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * 0.24,
                y: cy + size * 0.16,
            },
            D2D_POINT_2F {
                x: cx + size * 0.44,
                y: cy + size * 0.16,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
    }
    Ok(())
}

/// Performance: a gauge with its needle.
pub fn draw_vec_gauge(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.00, 0.00, 0.00]);
    // SAFETY: called inside the surface's active draw session.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let cy = cy + size * 0.12;
        turn_arc(surface, (cx, cy, size * 0.44), (0.42, 1.08), &brush, stroke);
        let tip = D2D_POINT_2F {
            x: cx + size * 0.20,
            y: cy - size * 0.24,
        };
        let hub = D2D_POINT_2F { x: cx, y: cy };
        line(
            surface,
            hub,
            tip,
            &brush,
            stroke * 1.2,
            Some(round_stroke(surface)),
        );
        let d = size * 0.09;
        block(surface, &round_at(cx, cy, d, d, d), &brush);
    }
    Ok(())
}

/// Backup: a clock whose rim turns back.
pub fn draw_vec_history(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.00, 0.00, 0.00]);
    // SAFETY: called inside the surface's active draw session.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let r = size * 0.42;
        turn_arc(surface, (cx, cy, r), (-0.42, 0.40), &brush, stroke);
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * -0.46,
                y: cy + size * -0.44,
            },
            D2D_POINT_2F {
                x: cx + size * -0.4,
                y: cy + size * -0.16,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * -0.4,
                y: cy + size * -0.16,
            },
            D2D_POINT_2F {
                x: cx + size * -0.13,
                y: cy + size * -0.24,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * 0.0,
                y: cy + size * -0.22,
            },
            D2D_POINT_2F {
                x: cx + size * 0.0,
                y: cy + size * 0.02,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * 0.0,
                y: cy + size * 0.02,
            },
            D2D_POINT_2F {
                x: cx + size * 0.16,
                y: cy + size * 0.12,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
    }
    Ok(())
}

/// Motion: a ball with the trace of its flight.
pub fn draw_vec_motion(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.00, 0.00, 0.00]);
    // SAFETY: called inside the surface's active draw session.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let d = size * 0.24;
        block(surface, &round_at(cx + size * 0.22, cy, d, d, d), &brush);
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * -0.46,
                y: cy + size * -0.2,
            },
            D2D_POINT_2F {
                x: cx + size * -0.12,
                y: cy + size * -0.2,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * -0.34,
                y: cy + size * 0.0,
            },
            D2D_POINT_2F {
                x: cx + size * -0.16,
                y: cy + size * 0.0,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + size * -0.46,
                y: cy + size * 0.2,
            },
            D2D_POINT_2F {
                x: cx + size * -0.12,
                y: cy + size * 0.2,
            },
            &brush,
            stroke,
            Some(round_stroke(surface)),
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.00, 0.00, -0.02]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let hw = size * 0.38;
        let hh = size * 0.30;
        let box_top = cy - hh - size * 0.05;
        let box_bot = cy + hh - size * 0.05;
        outline(
            surface,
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
            line(
                surface,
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
        line(
            surface,
            D2D_POINT_2F { x: cx, y: box_bot },
            D2D_POINT_2F { x: cx, y: stem_bot },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.96, 0.00, 0.03]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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
        line(
            surface,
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
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.94, -0.02, 0.00]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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
        line(
            surface,
            D2D_POINT_2F {
                x: arrow_start,
                y: cy,
            },
            D2D_POINT_2F { x: tip_x, y: cy },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: tip_x - ah,
                y: cy - ah,
            },
            D2D_POINT_2F { x: tip_x, y: cy },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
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
    let stroke = icon_stroke(size);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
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

/// Crisp vector muted microphone icon (delegates to [`draw_vec_mic`] with slash).
pub fn draw_vec_mic_off(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    draw_vec_mic(surface, cx, cy, size, color, true)
}

/// Crisp vector over-ear headphones icon (band arc + rounded earcups).
pub fn draw_vec_headphones(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let r = size * 0.36;
        let arc_y = cy + size * 0.08;
        draw_arc(
            surface,
            &brush,
            D2D_POINT_2F {
                x: cx - r,
                y: arc_y,
            },
            D2D_POINT_2F {
                x: cx + r,
                y: arc_y,
            },
            r,
            r * 1.16,
            true,
            stroke,
            st,
        )?;

        let cup_w = size * 0.20;
        let cup_h = size * 0.34;
        let cup_t = cy + size * 0.05;
        let cup_r = cup_w * 0.45;
        block(
            surface,
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - r - stroke * 0.5,
                    top: cup_t,
                    right: cx - r - stroke * 0.5 + cup_w,
                    bottom: cup_t + cup_h,
                },
                radiusX: cup_r,
                radiusY: cup_r,
            },
            &brush,
        );
        block(
            surface,
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx + r + stroke * 0.5 - cup_w,
                    top: cup_t,
                    right: cx + r + stroke * 0.5,
                    bottom: cup_t + cup_h,
                },
                radiusX: cup_r,
                radiusY: cup_r,
            },
            &brush,
        );
    }
    Ok(())
}

/// Crisp vector download / file transfer arrow into a tray base.
pub fn draw_vec_transfer_arrow(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.09, 0.00, 0.00]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        // Vertical shaft
        line(
            surface,
            D2D_POINT_2F {
                x: cx,
                y: cy - size * 0.33,
            },
            D2D_POINT_2F {
                x: cx,
                y: cy + size * 0.10,
            },
            &brush,
            stroke,
            Some(st),
        );
        // Arrow head chevron
        let tip_y = cy + size * 0.13;
        let wing_x = size * 0.19;
        let wing_y = cy - size * 0.05;
        line(
            surface,
            D2D_POINT_2F {
                x: cx - wing_x,
                y: wing_y,
            },
            D2D_POINT_2F { x: cx, y: tip_y },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + wing_x,
                y: wing_y,
            },
            D2D_POINT_2F { x: cx, y: tip_y },
            &brush,
            stroke,
            Some(st),
        );
        // Bottom tray cradle
        let tx0 = cx - size * 0.31;
        let tx1 = cx + size * 0.31;
        let ty_top = cy + size * 0.18;
        let ty_bot = cy + size * 0.32;
        line(
            surface,
            D2D_POINT_2F { x: tx0, y: ty_top },
            D2D_POINT_2F { x: tx0, y: ty_bot },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F { x: tx0, y: ty_bot },
            D2D_POINT_2F { x: tx1, y: ty_bot },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F { x: tx1, y: ty_top },
            D2D_POINT_2F { x: tx1, y: ty_bot },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector inbox / drop-shelf tray icon.
pub fn draw_vec_shelf_tray(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.06, 0.00, -0.03]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let hw = size * 0.34;
        let top = cy - size * 0.24;
        let mid = cy + size * 0.04;
        let bot = cy + size * 0.30;
        let rr = (size * 0.09).max(1.2);
        outline(
            surface,
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - hw,
                    top,
                    right: cx + hw,
                    bottom: bot,
                },
                radiusX: rr,
                radiusY: rr,
            },
            &brush,
            stroke,
            Some(st),
        );
        // Inner tray lip with center dip
        let dip_hw = size * 0.13;
        line(
            surface,
            D2D_POINT_2F { x: cx - hw, y: mid },
            D2D_POINT_2F {
                x: cx - dip_hw,
                y: mid,
            },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx - dip_hw,
                y: mid,
            },
            D2D_POINT_2F {
                x: cx - dip_hw * 0.55,
                y: mid + size * 0.09,
            },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx - dip_hw * 0.55,
                y: mid + size * 0.09,
            },
            D2D_POINT_2F {
                x: cx + dip_hw * 0.55,
                y: mid + size * 0.09,
            },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + dip_hw * 0.55,
                y: mid + size * 0.09,
            },
            D2D_POINT_2F {
                x: cx + dip_hw,
                y: mid,
            },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + dip_hw,
                y: mid,
            },
            D2D_POINT_2F { x: cx + hw, y: mid },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector 2×2 rounded widgets grid icon.
pub fn draw_vec_widgets_grid(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.16, 0.00, 0.00]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let cell = size * 0.28;
        let gap = size * 0.11;
        let r = (cell * 0.28).max(1.0);
        let x0 = cx - gap * 0.5 - cell;
        let x1 = cx + gap * 0.5;
        let y0 = cy - gap * 0.5 - cell;
        let y1 = cy + gap * 0.5;
        for (px, py) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
            block(
                surface,
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: px,
                        top: py,
                        right: px + cell,
                        bottom: py + cell,
                    },
                    radiusX: r,
                    radiusY: r,
                },
                &brush,
            );
        }
    }
    Ok(())
}

/// Crisp vector overlapping sheets copy icon.
pub fn draw_vec_copy(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.16, 0.01, 0.00]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let r = (size * 0.08).max(1.0);
        // Front sheet
        outline(
            surface,
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - size * 0.16,
                    top: cy - size * 0.16,
                    right: cx + size * 0.30,
                    bottom: cy + size * 0.32,
                },
                radiusX: r,
                radiusY: r,
            },
            &brush,
            stroke,
            Some(st),
        );
        // Back sheet corner edges
        let bx0 = cx - size * 0.30;
        let by0 = cy - size * 0.30;
        let bx1 = cx + size * 0.14;
        let by1 = cy + size * 0.16;
        line(
            surface,
            D2D_POINT_2F { x: bx0, y: by0 },
            D2D_POINT_2F { x: bx1, y: by0 },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F { x: bx0, y: by0 },
            D2D_POINT_2F { x: bx0, y: by1 },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F { x: bx1, y: by0 },
            D2D_POINT_2F {
                x: bx1,
                y: cy - size * 0.20,
            },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F { x: bx0, y: by1 },
            D2D_POINT_2F {
                x: cx - size * 0.20,
                y: by1,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector close (`×`) icon with rounded stroke caps.
pub fn draw_vec_bell(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.99, 0.00, -0.03]);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let dome = size * 0.27;
        let shoulder = cy - size * 0.10;
        let rim = cy + size * 0.22;
        let point = |x: f32, y: f32| D2D_POINT_2F { x, y };
        draw_arc(
            surface,
            &brush,
            point(cx + dome, shoulder),
            point(cx - dome, shoulder),
            dome,
            dome,
            false,
            stroke,
            st,
        )?;
        for side in [-1.0_f32, 1.0] {
            line(
                surface,
                point(cx + side * dome, shoulder),
                point(cx + side * size * 0.37, rim),
                &brush,
                stroke,
                st,
            );
        }
        line(
            surface,
            point(cx - size * 0.37, rim),
            point(cx + size * 0.37, rim),
            &brush,
            stroke,
            st,
        );
        let clapper = size * 0.11;
        draw_arc(
            surface,
            &brush,
            point(cx - clapper, rim + size * 0.10),
            point(cx + clapper, rim + size * 0.10),
            clapper,
            clapper,
            false,
            stroke,
            st,
        )
    }
}

pub fn draw_vec_close_x(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let d = size * 0.28;
        line(
            surface,
            D2D_POINT_2F {
                x: cx - d,
                y: cy - d,
            },
            D2D_POINT_2F {
                x: cx + d,
                y: cy + d,
            },
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx + d,
                y: cy - d,
            },
            D2D_POINT_2F {
                x: cx - d,
                y: cy + d,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector Shuffle icon (`1.5 DIP` stroke, rounded caps) matching `sheets_fixed/06.html`.
pub fn draw_vec_shuffle(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.05, 0.01, 0.00]);
    let s = size / 16.0;
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let p = |x: f32, y: f32| D2D_POINT_2F {
            x: cx + (x - 8.0) * s,
            y: cy + (y - 8.0) * s,
        };
        // Top-left to bottom-right path
        line(surface, p(2.0, 4.5), p(4.8, 4.5), &brush, stroke, Some(st));
        line(
            surface,
            p(4.8, 4.5),
            p(10.2, 11.5),
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            p(10.2, 11.5),
            p(13.5, 11.5),
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            p(11.8, 9.8),
            p(13.6, 11.5),
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            p(13.6, 11.5),
            p(11.8, 13.2),
            &brush,
            stroke,
            Some(st),
        );
        // Bottom-left to top-right split path
        line(
            surface,
            p(2.0, 11.5),
            p(4.8, 11.5),
            &brush,
            stroke,
            Some(st),
        );
        line(surface, p(4.8, 11.5), p(6.5, 9.3), &brush, stroke, Some(st));
        line(surface, p(9.1, 6.0), p(10.2, 4.5), &brush, stroke, Some(st));
        line(
            surface,
            p(10.2, 4.5),
            p(13.5, 4.5),
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            p(11.8, 2.8),
            p(13.6, 4.5),
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            p(13.6, 4.5),
            p(11.8, 6.2),
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector Repeat icon (`1.5 DIP` stroke, rounded caps) matching `sheets_fixed/06.html`.
pub fn draw_vec_repeat(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.08, 0.00, 0.00]);
    let s = size / 16.0;
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let p = |x: f32, y: f32| D2D_POINT_2F {
            x: cx + (x - 8.0) * s,
            y: cy + (y - 8.0) * s,
        };
        // Top branch + arrow
        line(surface, p(2.5, 8.0), p(2.5, 6.2), &brush, stroke, Some(st));
        line(surface, p(2.5, 6.2), p(3.9, 4.8), &brush, stroke, Some(st));
        line(surface, p(3.9, 4.8), p(13.2, 4.8), &brush, stroke, Some(st));
        line(
            surface,
            p(11.5, 3.0),
            p(13.5, 4.8),
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            p(13.5, 4.8),
            p(11.5, 6.6),
            &brush,
            stroke,
            Some(st),
        );
        // Bottom branch + arrow
        line(
            surface,
            p(13.5, 8.0),
            p(13.5, 9.8),
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            p(13.5, 9.8),
            p(12.1, 11.2),
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            p(12.1, 11.2),
            p(2.8, 11.2),
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            p(4.5, 13.0),
            p(2.5, 11.2),
            &brush,
            stroke,
            Some(st),
        );
        line(surface, p(2.5, 11.2), p(4.5, 9.4), &brush, stroke, Some(st));
    }
    Ok(())
}

/// Clock face with two hands.
pub fn draw_vec_clock_face(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let s = size / 16.0;
    let face = 6.0 * s;
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let p = |x: f32, y: f32| D2D_POINT_2F {
            x: cx + (x - 8.0) * s,
            y: cy + (y - 8.0) * s,
        };
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: p(8.0, 8.0),
                radiusX: face,
                radiusY: face,
            },
            &brush,
            stroke,
            Some(st),
        );
        line(surface, p(8.0, 4.8), p(8.0, 8.0), &brush, stroke, Some(st));
        line(surface, p(8.0, 8.0), p(10.6, 8.0), &brush, stroke, Some(st));
    }
    Ok(())
}

/// Hourglass, the sign of a countdown.
pub fn draw_vec_hourglass(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let s = size / 16.0;
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let p = |x: f32, y: f32| D2D_POINT_2F {
            x: cx + (x - 8.0) * s,
            y: cy + (y - 8.0) * s,
        };
        for (from, to) in [
            (p(4.0, 2.5), p(12.0, 2.5)),
            (p(4.0, 13.5), p(12.0, 13.5)),
            (p(4.8, 2.5), p(11.2, 13.5)),
            (p(11.2, 2.5), p(4.8, 13.5)),
        ] {
            line(surface, from, to, &brush, stroke, Some(st));
        }
    }
    Ok(())
}

/// Crisp vector Stopwatch / Timer icon matching `sheets_fixed/06.html` Cards 6B & 6C.
pub fn draw_vec_timer(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.08, 0.00, 0.01]);
    let s = size / 16.0;
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let p = |x: f32, y: f32| D2D_POINT_2F {
            x: cx + (x - 8.0) * s,
            y: cy + (y - 8.0) * s,
        };
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: p(8.0, 8.5),
                radiusX: 5.0 * s,
                radiusY: 5.0 * s,
            },
            &brush,
            stroke,
            Some(st),
        );
        line(surface, p(6.5, 2.0), p(9.5, 2.0), &brush, stroke, Some(st));
        line(surface, p(8.0, 5.5), p(8.0, 8.5), &brush, stroke, Some(st));
        line(surface, p(8.0, 8.5), p(10.0, 9.8), &brush, stroke, Some(st));
    }
    Ok(())
}

/// Crisp vector counter-clockwise reset icon (`↺`) for Timer reset buttons.
pub fn draw_vec_reset_ccw(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    circular_arrow(surface, cx, cy, size, color, 0.0, true)
}

/// Crisp vector document badge for Shelf files (`sheets_fixed/06.html` Card 6E).
pub fn draw_vec_file_doc(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    is_archive: bool,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.08, -0.03, 0.00]);
    let s = size / 16.0;
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let p = |x: f32, y: f32| D2D_POINT_2F {
            x: cx + (x - 8.0) * s,
            y: cy + (y - 8.0) * s,
        };
        let geo = surface.d2d_factory.CreatePathGeometry()?;
        let sink = geo.Open()?;
        sink.BeginFigure(p(4.5, 2.5), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLine(p(9.8, 2.5));
        sink.AddLine(p(12.5, 5.2));
        sink.AddLine(p(12.5, 13.5));
        sink.AddLine(p(4.5, 13.5));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        ctx.DrawGeometry(&geo, &brush, stroke, Some(st));
        if is_archive {
            line(surface, p(8.5, 5.0), p(8.5, 6.5), &brush, stroke, Some(st));
            line(surface, p(8.5, 8.0), p(8.5, 9.5), &brush, stroke, Some(st));
            line(
                surface,
                p(8.5, 11.0),
                p(8.5, 12.0),
                &brush,
                stroke,
                Some(st),
            );
        } else {
            line(surface, p(6.8, 8.0), p(10.2, 8.0), &brush, stroke, Some(st));
            line(
                surface,
                p(6.8, 10.6),
                p(9.5, 10.6),
                &brush,
                stroke,
                Some(st),
            );
        }
    }
    Ok(())
}

/// Crisp vector image file badge for Shelf PNG/JPG/WebP items (`sheets_fixed/06.html` Card 6E).
pub fn draw_vec_file_image(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.06, 0.00, 0.00]);
    let s = size / 16.0;
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let p = |x: f32, y: f32| D2D_POINT_2F {
            x: cx + (x - 8.0) * s,
            y: cy + (y - 8.0) * s,
        };
        outline(
            surface,
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 5.5 * s,
                    top: cy - 5.0 * s,
                    right: cx + 5.5 * s,
                    bottom: cy + 5.0 * s,
                },
                radiusX: 1.8 * s,
                radiusY: 1.8 * s,
            },
            &brush,
            stroke,
            Some(st),
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: p(6.0, 6.5),
                radiusX: 1.1 * s,
                radiusY: 1.1 * s,
            },
            &brush,
        );
        line(surface, p(3.5, 11.5), p(6.8, 8.5), &brush, stroke, Some(st));
        line(surface, p(6.8, 8.5), p(9.2, 10.6), &brush, stroke, Some(st));
        line(
            surface,
            p(9.2, 10.6),
            p(10.8, 9.2),
            &brush,
            stroke,
            Some(st),
        );
        line(
            surface,
            p(10.8, 9.2),
            p(13.0, 11.5),
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp circular progress/battery ring (`sheets_fixed/06.html` Card 6B — 85% green / 68% blue).
pub fn draw_vec_progress_ring(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    radius: f32,
    fraction: f32,
    stroke_w: f32,
    track_color: D2D1_COLOR_F,
    arc_color: D2D1_COLOR_F,
) -> Result<()> {
    let f = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let r = radius.max(2.0);
    let sw = stroke_w.clamp(1.0, 4.0);
    unsafe {
        let ctx = &surface.d2d_ctx;
        let track_b = surface.get_or_create_brush(track_color)?;
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: r,
                radiusY: r,
            },
            &track_b,
            sw,
            None,
        );
        if f <= 0.005 {
            return Ok(());
        }
        let arc_b = surface.get_or_create_brush(arc_color)?;
        if f >= 0.995 {
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: r,
                    radiusY: r,
                },
                &arc_b,
                sw,
                None,
            );
            return Ok(());
        }
        let st = round_stroke(surface);
        let start_a = -std::f32::consts::FRAC_PI_2;
        let sweep = f * std::f32::consts::TAU;
        let end_a = start_a + sweep;
        let geo = surface.d2d_factory.CreatePathGeometry()?;
        let sink = geo.Open()?;
        sink.BeginFigure(
            D2D_POINT_2F {
                x: cx + r * start_a.cos(),
                y: cy + r * start_a.sin(),
            },
            D2D1_FIGURE_BEGIN_HOLLOW,
        );
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: D2D_POINT_2F {
                x: cx + r * end_a.cos(),
                y: cy + r * end_a.sin(),
            },
            size: D2D_SIZE_F {
                width: r,
                height: r,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: if sweep > std::f32::consts::PI {
                D2D1_ARC_SIZE_LARGE
            } else {
                D2D1_ARC_SIZE_SMALL
            },
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        ctx.DrawGeometry(&geo, &arc_b, sw, Some(st));
    }
    Ok(())
}

/// Crisp vector wireless mouse icon (for Bluetooth Flyout & device rows).
pub fn draw_vec_mouse(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.05, 0.00, 0.00]);
    let s = size / 16.0;
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let body = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - 4.2 * s,
                top: cy - 6.0 * s,
                right: cx + 4.2 * s,
                bottom: cy + 6.0 * s,
            },
            radiusX: 4.2 * s,
            radiusY: 4.2 * s,
        };
        outline(surface, &body, &brush, stroke, Some(st));
        line(
            surface,
            D2D_POINT_2F {
                x: cx,
                y: cy - 3.6 * s,
            },
            D2D_POINT_2F {
                x: cx,
                y: cy - 1.1 * s,
            },
            &brush,
            stroke,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector wireless keyboard icon (for Bluetooth Flyout & device rows).
pub fn draw_vec_keyboard(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.99, 0.00, 0.00]);
    let s = size / 16.0;
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let body = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - 6.8 * s,
                top: cy - 4.2 * s,
                right: cx + 6.8 * s,
                bottom: cy + 4.2 * s,
            },
            radiusX: 1.8 * s,
            radiusY: 1.8 * s,
        };
        outline(surface, &body, &brush, stroke, Some(st));
        for row_y in [-1.5_f32, 0.4] {
            for col_x in [-4.0_f32, -1.35, 1.35, 4.0] {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: cx + col_x * s,
                            y: cy + row_y * s,
                        },
                        radiusX: 0.72 * s,
                        radiusY: 0.72 * s,
                    },
                    &brush,
                );
            }
        }
        line(
            surface,
            D2D_POINT_2F {
                x: cx - 3.2 * s,
                y: cy + 2.3 * s,
            },
            D2D_POINT_2F {
                x: cx + 3.2 * s,
                y: cy + 2.3 * s,
            },
            &brush,
            stroke * 0.9,
            Some(st),
        );
    }
    Ok(())
}

/// Crisp vector game controller icon (for Bluetooth Flyout & device rows).
pub fn draw_vec_gamepad(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.99, 0.00, 0.00]);
    let s = size / 16.0;
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let body = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - 6.6 * s,
                top: cy - 3.8 * s,
                right: cx + 6.6 * s,
                bottom: cy + 3.8 * s,
            },
            radiusX: 3.4 * s,
            radiusY: 3.4 * s,
        };
        outline(surface, &body, &brush, stroke, Some(st));
        // D-pad on left
        line(
            surface,
            D2D_POINT_2F {
                x: cx - 4.3 * s,
                y: cy,
            },
            D2D_POINT_2F {
                x: cx - 1.9 * s,
                y: cy,
            },
            &brush,
            stroke * 0.9,
            Some(st),
        );
        line(
            surface,
            D2D_POINT_2F {
                x: cx - 3.1 * s,
                y: cy - 1.2 * s,
            },
            D2D_POINT_2F {
                x: cx - 3.1 * s,
                y: cy + 1.2 * s,
            },
            &brush,
            stroke * 0.9,
            Some(st),
        );
        // Face buttons on right
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx + 2.4 * s,
                    y: cy + 0.8 * s,
                },
                radiusX: 0.78 * s,
                radiusY: 0.78 * s,
            },
            &brush,
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx + 4.1 * s,
                    y: cy - 0.8 * s,
                },
                radiusX: 0.78 * s,
                radiusY: 0.78 * s,
            },
            &brush,
        );
    }
    Ok(())
}

/// A house: the first page.
pub fn draw_vec_home(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.99, 0.00, 0.00]);
    let s = size / 16.0;
    let point = |x: f32, y: f32| D2D_POINT_2F {
        x: cx + x * s,
        y: cy + y * s,
    };
    // SAFETY: draws with cached resources inside the caller's frame.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        for (from, to) in [
            ((-6.8, -0.4), (0.0, -6.2)),
            ((0.0, -6.2), (6.8, -0.4)),
            ((-4.8, -1.8), (-4.8, 5.8)),
            ((-4.8, 5.8), (4.8, 5.8)),
            ((4.8, 5.8), (4.8, -1.8)),
            ((-1.6, 5.8), (-1.6, 2.0)),
            ((-1.6, 2.0), (1.6, 2.0)),
            ((1.6, 2.0), (1.6, 5.8)),
        ] {
            line(
                surface,
                point(from.0, from.1),
                point(to.0, to.1),
                &brush,
                stroke,
                Some(st),
            );
        }
    }
    Ok(())
}

/// A speech bubble with two lines of text: the lyrics of the song.
pub fn draw_vec_lyrics(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.99, 0.00, 0.00]);
    let s = size / 16.0;
    let point = |x: f32, y: f32| D2D_POINT_2F {
        x: cx + x * s,
        y: cy + y * s,
    };
    // SAFETY: draws with cached resources inside the caller's frame.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        // Clockwise from the left end of the tail.
        let corner = 2.6;
        let (l, t, r, b) = (-6.6, -5.6, 6.6, 3.6);
        for (from, to) in [
            ((l + corner, t), (r - corner, t)),
            ((r, t + corner), (r, b - corner)),
            ((r - corner, b), (-0.4, b)),
            ((-0.4, b), (-3.4, 6.2)),
            ((-3.4, 6.2), (-3.4, b)),
            ((-3.4, b), (l + corner, b)),
            ((l, b - corner), (l, t + corner)),
        ] {
            line(
                surface,
                point(from.0, from.1),
                point(to.0, to.1),
                &brush,
                stroke,
                Some(st),
            );
        }
        for (from, to) in [
            ((r - corner, t), (r, t + corner)),
            ((r, b - corner), (r - corner, b)),
            ((l + corner, b), (l, b - corner)),
            ((l, t + corner), (l + corner, t)),
        ] {
            draw_arc(
                surface,
                &brush,
                point(from.0, from.1),
                point(to.0, to.1),
                corner * s,
                corner * s,
                true,
                stroke,
                st,
            )?;
        }
        for (y, right) in [(-2.4, 3.4), (0.4, 0.8)] {
            line(
                surface,
                point(-3.4, y),
                point(right, y),
                &brush,
                stroke,
                Some(st),
            );
        }
    }
    Ok(())
}

/// Two arrows past each other: one thing in the place of another.
pub fn draw_vec_swap(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.0, 0.0, 0.0]);
    let s = size / 16.0;
    // SAFETY: draws with cached resources inside the caller's frame.
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        // The lower arrow is the upper one turned half around.
        for side in [1.0, -1.0] {
            let point = |x: f32, y: f32| D2D_POINT_2F {
                x: cx + x * s * side,
                y: cy + y * s * side,
            };
            let tip = (6.0, -3.0);
            for from in [(-6.0, -3.0), (3.4, -5.6), (3.4, -0.4)] {
                line(
                    surface,
                    point(from.0, from.1),
                    point(tip.0, tip.1),
                    &brush,
                    stroke,
                    Some(st),
                );
            }
        }
    }
    Ok(())
}

/// Crisp vector smartphone icon (for Bluetooth Flyout & device rows).
pub fn draw_vec_phone(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.99, 0.00, 0.00]);
    let s = size / 16.0;
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let body = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - 3.8 * s,
                top: cy - 6.2 * s,
                right: cx + 3.8 * s,
                bottom: cy + 6.2 * s,
            },
            radiusX: 1.5 * s,
            radiusY: 1.5 * s,
        };
        outline(surface, &body, &brush, stroke, Some(st));
        line(
            surface,
            D2D_POINT_2F {
                x: cx - 1.3 * s,
                y: cy + 4.2 * s,
            },
            D2D_POINT_2F {
                x: cx + 1.3 * s,
                y: cy + 4.2 * s,
            },
            &brush,
            stroke * 0.9,
            Some(st),
        );
    }
    Ok(())
}

/// Outline stroke of the device icons, on their shared 16-unit grid.
fn device_stroke(size: f32) -> f32 {
    icon_stroke(size)
}

/// Outline of a left bud on the 16-unit grid; the right one is its mirror image.
struct BudShape {
    keys: [u64; 2],
    /// Outer and inner edge of the stem.
    stem: [f32; 2],
    head_r: f32,
    head_cy: f32,
    /// Where the head meets the inner edge of the stem.
    join_y: f32,
    stem_bottom: f32,
}

/// A bud on its own, as large as the grid allows.
const SINGLE_BUD: BudShape = BudShape {
    keys: [GEOM_KEY_EARBUD_LEFT, GEOM_KEY_EARBUD_RIGHT],
    stem: [-3.2, -0.4],
    head_r: 3.9,
    head_cy: -2.6,
    join_y: 1.1,
    stem_bottom: 5.2,
};

/// Slimmer, so that two side by side stay apart at icon sizes.
const PAIRED_BUD: BudShape = BudShape {
    keys: [GEOM_KEY_PAIR_LEFT, GEOM_KEY_PAIR_RIGHT],
    stem: [-2.7, -0.5],
    head_r: 2.9,
    head_cy: -3.2,
    join_y: -0.4,
    stem_bottom: 5.6,
};

/// One earbud: a single outline of the round head and its stem, mirrored for the right side.
pub fn draw_vec_earbud(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    right: bool,
) -> Result<()> {
    let (cx, cy, size) = fit(surface, cx, cy, size, [0.96, 0.04, 0.00]);
    earbud_outline(surface, &SINGLE_BUD, cx, cy, size, color, right)
}

fn earbud_outline(
    surface: &GfxSurface,
    shape: &BudShape,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    right: bool,
) -> Result<()> {
    let dir = if right { -1.0 } else { 1.0 };
    let key = shape.keys[usize::from(right)];
    let stroke = device_stroke(size);
    unsafe {
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        draw_unit_path_stroke(surface, key, cx, cy, size, &brush, stroke, st, |sink| {
            let p = |x: f32, y: f32| D2D_POINT_2F {
                x: dir * x / 16.0,
                y: y / 16.0,
            };
            let arc = |to: D2D_POINT_2F, r: f32, large: bool| D2D1_ARC_SEGMENT {
                point: to,
                size: D2D_SIZE_F {
                    width: r / 16.0,
                    height: r / 16.0,
                },
                rotationAngle: 0.0,
                sweepDirection: if right {
                    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                } else {
                    D2D1_SWEEP_DIRECTION_CLOCKWISE
                },
                arcSize: if large {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            };
            let [outer, inner] = shape.stem;
            sink.BeginFigure(p(outer, shape.stem_bottom), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(p(outer, shape.head_cy));
            sink.AddArc(&arc(p(inner, shape.join_y), shape.head_r, true));
            sink.AddLine(p(inner, shape.stem_bottom));
            sink.AddArc(&arc(
                p(outer, shape.stem_bottom),
                (inner - outer) * 0.5,
                false,
            ));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            Ok(())
        })
    }
}

/// A pair of earbuds, for the device itself.
pub fn draw_vec_earbuds(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let shift = size * 4.7 / 16.0;
    earbud_outline(surface, &PAIRED_BUD, cx - shift, cy, size, color, false)?;
    earbud_outline(surface, &PAIRED_BUD, cx + shift, cy, size, color, true)
}

/// Charging case: rounded box with a lid seam and a status light.
pub fn draw_vec_pods_case(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) -> Result<()> {
    let stroke = icon_stroke(size);
    let (cx, cy, size) = fit(surface, cx, cy, size, [1.05, 0.00, 0.00]);
    let s = size / 16.0;
    unsafe {
        let ctx = &surface.d2d_ctx;
        let brush = surface.get_or_create_brush(color)?;
        let st = round_stroke(surface);
        let body = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - 6.0 * s,
                top: cy - 5.0 * s,
                right: cx + 6.0 * s,
                bottom: cy + 5.0 * s,
            },
            radiusX: 3.8 * s,
            radiusY: 3.8 * s,
        };
        outline(surface, &body, &brush, stroke, Some(st));
        line(
            surface,
            D2D_POINT_2F {
                x: cx - 6.0 * s,
                y: cy - 1.4 * s,
            },
            D2D_POINT_2F {
                x: cx + 6.0 * s,
                y: cy - 1.4 * s,
            },
            &brush,
            stroke * 0.9,
            Some(st),
        );
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: cx,
                    y: cy + 1.6 * s,
                },
                radiusX: 0.8 * s,
                radiusY: 0.8 * s,
            },
            &brush,
        );
    }
    Ok(())
}
