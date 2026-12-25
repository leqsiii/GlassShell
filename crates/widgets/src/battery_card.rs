//! Batteries widget: a ring per device. Spec: `docs/design/WIDGETS.md`.

use crate::renderer::{draw_text_str, WidgetFonts, WidgetRenderContext};
use crate::state::format_remaining_duration;
use glass_core::{
    battery_time_left, bt_battery_key, hid_battery_key, DeviceGlyph, PartBattery, WidgetSize,
    T_BODY, T_PAGE, T_TITLE,
};
use glass_gfx::{
    color_with_alpha, draw_device_glyph, draw_vec_bolt, pods_parts, FontWeight, GfxSurface,
    TextAlign,
};
use glass_win_shell::{
    dongle_mice, gamepads, get_cached_bt_devices, without_listed, BtConnectionState, BtDeviceType,
    PowerMode,
};
use std::f32::consts::{FRAC_PI_2, TAU};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;

struct Device {
    glyph: DeviceGlyph,
    part: PartBattery,
    name: String,
    /// The computer itself in power saver.
    saving: bool,
    /// Shown instead of the percentage, for devices that report levels only.
    level_key: Option<&'static str>,
    /// Estimated seconds until empty, from the charge history.
    time_left: Option<u32>,
}

/// This computer (if it has a battery), then every connected device that reports a charge.
fn devices(rc: &WidgetRenderContext<'_>) -> Vec<Device> {
    let bat = rc.battery;
    let mut out = Vec::new();
    if bat.present {
        out.push(Device {
            glyph: DeviceGlyph::Computer,
            part: PartBattery {
                pct: bat.percent,
                charging: bat.is_charging,
            },
            name: rc.lang.t("widgets.this_computer").to_string(),
            saving: bat.battery_saver,
            level_key: None,
            time_left: None,
        });
    }
    let mut listed_gamepads = Vec::new();
    for d in get_cached_bt_devices().unwrap_or_default() {
        if d.state != BtConnectionState::Connected {
            continue;
        }
        let name = d.display_name();
        let time_left = battery_time_left(&bt_battery_key(d.address));
        if let Some(pods) = &d.pods {
            out.extend(pods_parts(pods).map(|(glyph, part)| Device {
                glyph,
                part,
                name: name.clone(),
                saving: false,
                level_key: None,
                // One history per pair: it follows the weakest bud, not the case.
                time_left: time_left.filter(|_| glyph != DeviceGlyph::Case),
            }));
        } else if let Some(pct) = d.battery_pct {
            if d.device_type == BtDeviceType::Gamepad {
                listed_gamepads.push(pct);
            }
            out.push(Device {
                glyph: d.glyph(),
                part: PartBattery {
                    pct,
                    charging: false,
                },
                name,
                saving: false,
                level_key: None,
                time_left,
            });
        }
    }
    out.extend(dongle_mice().into_iter().map(|m| Device {
        glyph: DeviceGlyph::Mouse,
        part: PartBattery {
            pct: m.pct,
            charging: m.charging,
        },
        time_left: battery_time_left(&hid_battery_key(m.vendor_id, m.product_id)),
        name: m.name,
        saving: false,
        level_key: None,
    }));
    out.extend(
        without_listed(gamepads(), &listed_gamepads)
            .into_iter()
            .map(|p| Device {
                glyph: DeviceGlyph::Gamepad,
                part: PartBattery {
                    pct: p.level.ring_pct(),
                    charging: false,
                },
                name: rc.lang.t("bt.gamepad").to_string(),
                saving: false,
                level_key: Some(p.level.label_key()),
                time_left: None,
            }),
    );
    if !rc.instance.battery_show_time {
        out.iter_mut().for_each(|d| d.time_left = None);
    }
    out
}

pub(crate) unsafe fn draw_battery_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
) {
    let t = rc.tokens;
    let (w, h) = (rc.width, rc.height);
    let scale = t.text_scale.clamp(0.85, 1.25);
    let ink = color_with_alpha(t.text, a);
    let soft = color_with_alpha(t.text_secondary, a);
    let items = devices(rc);
    let percent = |d: &Device, size: f32, align: TextAlign, rect: D2D_RECT_F| {
        let value = d.level_key.map_or_else(
            || format!("{}%", d.part.pct),
            |key| rc.lang.t(key).to_string(),
        );
        // A level is a word, longer than a percentage: it takes the smaller size.
        let size = if d.level_key.is_some() {
            size.min(T_BODY)
        } else {
            size
        };
        surface.draw_tabular_line(
            &value,
            size * scale,
            FontWeight::SemiBold,
            align,
            rc.lang.is_rtl(),
            rect,
            ink,
        );
    };

    if items.is_empty() {
        // A desktop PC with nothing wireless: say what is true and stop there.
        ring(surface, rc, w * 0.5, h * 0.5 - 14.0, 30.0, None, a);
        draw_text_str(
            surface,
            rc.lang.t("bat.ac_power"),
            &fonts.sub_center,
            rect(8.0, h * 0.5 + 28.0, w - 8.0, h * 0.5 + 48.0),
            soft,
        );
        return;
    }

    match rc.instance.size {
        WidgetSize::Mini => {
            let d = &items[0];
            ring(surface, rc, w * 0.5, 48.0, 32.0, Some(d), a);
            let row = rect(8.0, 86.0, w - 8.0, 108.0);
            percent(d, T_TITLE, TextAlign::Center, row);
        }
        WidgetSize::Small => {
            // Two by two; free places stay as faint rings.
            let step = (w - 28.0) * 0.5;
            for i in 0..4 {
                let cx = 14.0 + step * ((i % 2) as f32 + 0.5);
                let cy = 14.0 + step * ((i / 2) as f32 + 0.5);
                ring(surface, rc, cx, cy, 29.0, items.get(i), a);
            }
        }
        WidgetSize::MediumHorizontal => {
            let step = (w - 28.0) * 0.25;
            for i in 0..4 {
                let cx = 14.0 + step * (i as f32 + 0.5);
                ring(surface, rc, cx, h * 0.5 - 16.0, 32.0, items.get(i), a);
                if let Some(d) = items.get(i) {
                    let row = rect(cx - 40.0, h * 0.5 + 30.0, cx + 40.0, h * 0.5 + 56.0);
                    percent(d, T_PAGE, TextAlign::Center, row);
                }
            }
        }
        WidgetSize::MediumVertical | WidgetSize::Large | WidgetSize::ExtraLarge => {
            let tall = rc.instance.size == WidgetSize::MediumVertical;
            let row_h = if tall { 62.0 } else { 58.0 };
            let footer = footer_text(rc);
            let footer_h = if footer.is_empty() { 0.0 } else { 26.0 };
            let fit = ((h - 24.0 - footer_h) / row_h).floor().max(1.0) as usize;
            let rtl = rc.lang.is_rtl();
            // Positions are given left to right and mirrored for right-to-left text.
            let span = |left: f32, right: f32, top: f32, bottom: f32| {
                if rtl {
                    rect(w - right, top, w - left, bottom)
                } else {
                    rect(left, top, right, bottom)
                }
            };
            for (i, d) in items.iter().take(fit).enumerate() {
                let top = 12.0 + i as f32 * row_h;
                let mid = top + row_h * 0.5;
                let cx = if rtl { w - 36.0 } else { 36.0 };
                ring(surface, rc, cx, mid, 20.0, Some(d), a);
                let left = format_remaining_duration(d.time_left, rc.lang);
                if tall {
                    // The estimate has its own line, or it would push the name out.
                    let up = if left.is_empty() { 0.0 } else { 8.0 };
                    let number = span(68.0, w - 8.0, mid - 20.0 - up, mid + 2.0 - up);
                    percent(d, T_TITLE, TextAlign::Leading, number);
                    let name = span(68.0, w - 8.0, mid + 3.0 - up, mid + 21.0 - up);
                    draw_text_str(surface, &d.name, &fonts.sub, name, soft);
                    if !left.is_empty() {
                        let time = span(68.0, w - 8.0, mid + 13.0, mid + 30.0);
                        draw_text_str(surface, &format!("≈ {left}"), &fonts.sub, time, soft);
                    }
                } else {
                    // Level words need a wider column than percentages.
                    let col = if d.level_key.is_some() { 100.0 } else { 80.0 };
                    if left.is_empty() {
                        let name = span(70.0, w - col, mid - 9.0, mid + 11.0);
                        draw_text_str(surface, &d.name, &fonts.body, name, ink);
                    } else {
                        let name = span(70.0, w - col, mid - 18.0, mid + 2.0);
                        draw_text_str(surface, &d.name, &fonts.body, name, ink);
                        let time = span(70.0, w - col, mid + 2.0, mid + 20.0);
                        draw_text_str(surface, &format!("≈ {left}"), &fonts.sub, time, soft);
                    }
                    let number = span(w - col, w - 18.0, mid - 11.0, mid + 11.0);
                    percent(d, T_TITLE, TextAlign::Trailing, number);
                    if i > 0 {
                        let line = span(70.0, w - 18.0, top, top + 1.0);
                        hairline(surface, line, color_with_alpha(t.text, 0.08 * a));
                    }
                }
            }
            if !footer.is_empty() {
                draw_text_str(
                    surface,
                    &footer,
                    &fonts.sub_center,
                    rect(12.0, h - 30.0, w - 12.0, h - 10.0),
                    soft,
                );
            }
        }
    }
}

/// State of the computer's battery, as far as the widget is set to show it.
fn footer_text(rc: &WidgetRenderContext<'_>) -> String {
    let bat = rc.battery;
    if !bat.present {
        return String::new();
    }
    let mut parts = Vec::new();
    if bat.is_charging {
        parts.push(rc.lang.t("bat.charging").to_string());
    } else if rc.instance.battery_show_time {
        let left = format_remaining_duration(bat.remaining_secs, rc.lang);
        if !left.is_empty() {
            parts.push(left);
        }
    }
    if rc.instance.battery_show_power_mode {
        let key = match bat.power_mode {
            PowerMode::PowerSaver => "bat.mode_efficiency",
            PowerMode::HighPerformance => "bat.mode_performance",
            PowerMode::Balanced => "bat.mode_balanced",
        };
        parts.push(rc.lang.t(key).to_string());
    }
    parts.join(" · ")
}

/// A charge ring with the device glyph inside; `None` draws an empty place. While charging the
/// ring opens at the top for the bolt.
unsafe fn ring(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    cx: f32,
    cy: f32,
    radius: f32,
    device: Option<&Device>,
    a: f32,
) {
    let t = rc.tokens;
    let stroke = (radius * 0.19).clamp(4.0, 6.5);
    let charging = device.is_some_and(|d| d.part.charging);
    let gap = if charging { stroke * 1.9 / radius } else { 0.0 };
    let sweep = TAU - gap * 2.0;
    let start = -FRAC_PI_2 + gap;
    let track = color_with_alpha(t.text, if device.is_some() { 0.14 } else { 0.09 } * a);
    arc(
        surface,
        (cx, cy),
        radius,
        stroke,
        (start, sweep),
        track,
        charging,
    );
    let Some(d) = device else {
        return;
    };
    let level = if d.part.pct <= 20 && !d.part.charging {
        t.danger
    } else if d.saving {
        t.warning
    } else {
        t.success
    };
    let level = color_with_alpha(level, a);
    let done = sweep * f32::from(d.part.pct.min(100)) / 100.0;
    if done > 0.01 {
        arc(
            surface,
            (cx, cy),
            radius,
            stroke,
            (start, done),
            level,
            true,
        );
    }
    if charging {
        let _ = draw_vec_bolt(surface, cx, cy - radius, stroke * 2.0, level);
    }
    let _ = draw_device_glyph(
        surface,
        cx,
        cy,
        radius * 0.85,
        color_with_alpha(t.text, a),
        d.glyph,
    );
}

unsafe fn arc(
    surface: &GfxSurface,
    (cx, cy): (f32, f32),
    radius: f32,
    stroke: f32,
    (start, sweep): (f32, f32),
    color: D2D1_COLOR_F,
    round_ends: bool,
) {
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    let point = |angle: f32| D2D_POINT_2F {
        x: cx + angle.cos() * radius,
        y: cy + angle.sin() * radius,
    };
    let steps = ((sweep / TAU * 72.0).ceil() as usize).max(2);
    let mut last = point(start);
    for i in 1..=steps {
        let next = point(start + sweep * i as f32 / steps as f32);
        surface.d2d_ctx.DrawLine(last, next, &brush, stroke, None);
        // Segments of a translucent line overlap, so the joints are filled only on solid strokes.
        if round_ends && color.a > 0.9 && i < steps {
            disc(surface, next, stroke * 0.5, color);
        }
        last = next;
    }
    if round_ends && color.a > 0.9 {
        disc(surface, point(start), stroke * 0.5, color);
        disc(surface, last, stroke * 0.5, color);
    }
}

unsafe fn disc(surface: &GfxSurface, point: D2D_POINT_2F, radius: f32, color: D2D1_COLOR_F) {
    if let Ok(b) = surface.get_or_create_brush(color) {
        surface.d2d_ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point,
                radiusX: radius,
                radiusY: radius,
            },
            &b,
        );
    }
}

unsafe fn hairline(surface: &GfxSurface, line: D2D_RECT_F, color: D2D1_COLOR_F) {
    if let Ok(b) = surface.get_or_create_brush(color) {
        surface.d2d_ctx.FillRectangle(&line, &b);
    }
}

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}
