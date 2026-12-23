//! Battery gauges for earphones: one ring per bud and case, used by the Island,
//! the Battery widget and the Bluetooth flyout.

use crate::icons_vec::{
    draw_vec_bluetooth, draw_vec_bolt, draw_vec_display, draw_vec_earbud, draw_vec_earbuds,
    draw_vec_gamepad, draw_vec_headphones, draw_vec_keyboard, draw_vec_mouse, draw_vec_phone,
    draw_vec_pods_case, draw_vec_progress_ring, draw_vec_speaker,
};
use crate::surface::{FontWeight, GfxSurface, TextAlign};
use crate::theme::{color_with_alpha, DesignTokens};
use glass_core::{DeviceGlyph, PartBattery, PodsBattery, LOW_BATTERY_PCT, T_CAPTION};
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};

const COLUMN_W: f32 = 34.0;
const RING_R: f32 = 11.0;
const LABEL_H: f32 = 13.0;

/// The line icon of a device or of one part of it.
pub fn draw_device_glyph(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    glyph: DeviceGlyph,
) -> Result<()> {
    match glyph {
        DeviceGlyph::Computer => draw_vec_display(surface, cx, cy, size, color),
        DeviceGlyph::Left => draw_vec_earbud(surface, cx, cy, size, color, false),
        DeviceGlyph::Right => draw_vec_earbud(surface, cx, cy, size, color, true),
        DeviceGlyph::Case => draw_vec_pods_case(surface, cx, cy, size, color),
        DeviceGlyph::Earbuds => draw_vec_earbuds(surface, cx, cy, size, color),
        DeviceGlyph::Headset => draw_vec_headphones(surface, cx, cy, size, color),
        DeviceGlyph::Speaker => draw_vec_speaker(surface, cx, cy, size, color, false),
        DeviceGlyph::Mouse => draw_vec_mouse(surface, cx, cy, size, color),
        DeviceGlyph::Keyboard => draw_vec_keyboard(surface, cx, cy, size, color),
        DeviceGlyph::Gamepad => draw_vec_gamepad(surface, cx, cy, size, color),
        DeviceGlyph::Phone => draw_vec_phone(surface, cx, cy, size, color),
        DeviceGlyph::Other => draw_vec_bluetooth(surface, cx, cy, size, color),
    }
}

/// The known parts of an earphone set, in `L`, `R`, case order.
pub fn pods_parts(battery: &PodsBattery) -> impl Iterator<Item = (DeviceGlyph, PartBattery)> {
    [
        (DeviceGlyph::Left, battery.left),
        (DeviceGlyph::Right, battery.right),
        (DeviceGlyph::Case, battery.case),
        (DeviceGlyph::Headset, battery.single),
    ]
    .into_iter()
    .filter_map(|(g, p)| p.map(|p| (g, p)))
}

pub fn pods_gauges_width(battery: &PodsBattery) -> f32 {
    pods_parts(battery).count() as f32 * COLUMN_W
}

/// One ring with its glyph inside and the percentage below.
#[allow(clippy::too_many_arguments)]
pub fn draw_battery_gauge(
    surface: &GfxSurface,
    cx: f32,
    ring_cy: f32,
    radius: f32,
    glyph: DeviceGlyph,
    part: PartBattery,
    tokens: &DesignTokens,
    fg: D2D1_COLOR_F,
    text_scale: f32,
) {
    let track = color_with_alpha(fg, 0.14 * fg.a);
    let col = if part.pct <= LOW_BATTERY_PCT && !part.charging {
        tokens.danger
    } else {
        tokens.success
    };
    let col = color_with_alpha(col, fg.a);
    let _ = draw_vec_progress_ring(
        surface,
        cx,
        ring_cy,
        radius,
        f32::from(part.pct) / 100.0,
        (radius * 0.2).clamp(2.2, 5.0),
        track,
        col,
    );
    let _ = draw_device_glyph(surface, cx, ring_cy, radius * 1.18, fg, glyph);
    if part.charging {
        let _ = draw_vec_bolt(
            surface,
            cx + radius - 1.0,
            ring_cy - radius + 2.0,
            (radius * 0.9).clamp(9.0, 14.0),
            col,
        );
    }
    surface.draw_tabular_line(
        &format!("{}%", part.pct),
        (T_CAPTION * text_scale).min(11.0),
        FontWeight::SemiBold,
        TextAlign::Center,
        false,
        D2D_RECT_F {
            left: cx - COLUMN_W,
            top: ring_cy + radius + 1.0,
            right: cx + COLUMN_W,
            bottom: ring_cy + radius + 1.0 + LABEL_H,
        },
        fg,
    );
}

/// Draws the known parts left to right (`L`, `R`, case are physical sides, so the order
/// does not mirror), starting at `left` and centred on `cy`.
pub fn draw_pods_gauges(
    surface: &GfxSurface,
    left: f32,
    cy: f32,
    battery: &PodsBattery,
    tokens: &DesignTokens,
    fg: D2D1_COLOR_F,
    text_scale: f32,
) {
    for (i, (glyph, part)) in pods_parts(battery).enumerate() {
        draw_battery_gauge(
            surface,
            left + COLUMN_W * (i as f32 + 0.5),
            cy - LABEL_H * 0.5,
            RING_R,
            glyph,
            part,
            tokens,
            fg,
            text_scale,
        );
    }
}

/// Gauges spread over `area`: a row when it is wide, otherwise two columns.
pub fn draw_battery_grid(
    surface: &GfxSurface,
    area: D2D_RECT_F,
    items: &[(DeviceGlyph, PartBattery)],
    tokens: &DesignTokens,
    fg: D2D1_COLOR_F,
    text_scale: f32,
) {
    if items.is_empty() {
        return;
    }
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let cols = if w > h * 1.6 && items.len() <= 6 {
        items.len()
    } else if items.len() > 4 {
        3
    } else {
        items.len().min(2)
    };
    let rows = items.len().div_ceil(cols);
    let (cell_w, cell_h) = (w / cols as f32, h / rows as f32);
    let radius = ((cell_w - 10.0).min(cell_h - LABEL_H - 6.0) * 0.5).clamp(RING_R, 30.0);
    for (i, &(glyph, part)) in items.iter().enumerate() {
        let cx = area.left + cell_w * ((i % cols) as f32 + 0.5);
        let cell_mid = area.top + cell_h * ((i / cols) as f32 + 0.5);
        draw_battery_gauge(
            surface,
            cx,
            cell_mid - LABEL_H * 0.5,
            radius,
            glyph,
            part,
            tokens,
            fg,
            text_scale,
        );
    }
}

/// Several devices on one line, each as its icon and charge. What does not fit
/// is counted in a trailing `+N`.
#[allow(clippy::too_many_arguments)]
pub fn draw_device_chips(
    surface: &GfxSurface,
    area: D2D_RECT_F,
    items: &[(DeviceGlyph, Option<u8>)],
    tokens: &DesignTokens,
    fg: D2D1_COLOR_F,
    text_scale: f32,
    rtl: bool,
) {
    const CHIP_W: f32 = 54.0;
    const GAP: f32 = 8.0;
    let slots = (((area.right - area.left + GAP) / (CHIP_W + GAP)) as usize).max(1);
    let shown = if items.len() > slots {
        slots - 1
    } else {
        items.len()
    };
    let cy = (area.top + area.bottom) * 0.5;
    let size = (T_CAPTION * text_scale).min(12.5);
    // `offset` is measured from the leading edge, so right-to-left mirrors the order.
    let span = |offset: f32, width: f32| {
        let left = if rtl {
            area.right - offset - width
        } else {
            area.left + offset
        };
        D2D_RECT_F {
            left,
            right: left + width,
            ..area
        }
    };
    let text = |value: &str, rect: D2D_RECT_F, color: D2D1_COLOR_F| {
        surface.draw_tabular_line(
            value,
            size,
            FontWeight::SemiBold,
            TextAlign::Leading,
            rtl,
            rect,
            color,
        );
    };
    for (i, &(glyph, pct)) in items.iter().take(shown).enumerate() {
        let start = i as f32 * (CHIP_W + GAP);
        let icon = span(start, 16.0);
        let _ = draw_device_glyph(surface, (icon.left + icon.right) * 0.5, cy, 14.0, fg, glyph);
        if let Some(pct) = pct {
            let color = if pct <= LOW_BATTERY_PCT {
                tokens.danger
            } else {
                fg
            };
            text(&format!("{pct}%"), span(start + 19.0, CHIP_W - 19.0), color);
        }
    }
    if shown < items.len() {
        let rest = span(shown as f32 * (CHIP_W + GAP), CHIP_W);
        text(&format!("+{}", items.len() - shown), rest, fg);
    }
}
