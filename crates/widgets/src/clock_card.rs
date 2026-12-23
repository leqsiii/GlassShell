//! Clock widget: clock, timer and stopwatch. Spec: `docs/design/WIDGETS.md`; places:
//! [`clock_layout`].

use crate::renderer::{draw_analog_dial, draw_text_str, WidgetFonts, WidgetRenderContext};
use crate::state::{
    clock_layout, format_ms_stopwatch, weekday_name_mon0, ClockLayout, WidgetHitAction,
    TIMER_PRESETS,
};
use glass_core::{ClockTheme, ClockWidgetMode, T_CAPTION, T_TITLE};
use glass_gfx::{
    color_with_alpha, contrasting_text_on, draw_vec_clock_face, draw_vec_close_x,
    draw_vec_hourglass, draw_vec_media_pause, draw_vec_media_play, draw_vec_refresh,
    draw_vec_timer, FontWeight, GfxSurface, TextAlign,
};
use std::f32::consts::{FRAC_PI_2, TAU};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, D2D1_ROUNDED_RECT};

pub(crate) unsafe fn draw_clock_widget(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    fonts: &WidgetFonts,
    a: f32,
) {
    let l = clock_layout(
        rc.instance.size,
        rc.instance.clock_mode,
        rc.width,
        rc.height,
    );
    match rc.instance.clock_mode {
        ClockWidgetMode::Clock => face(surface, rc, &l, fonts, a),
        ClockWidgetMode::Timer => timer(surface, rc, &l, a),
        ClockWidgetMode::Stopwatch => stopwatch(surface, rc, &l, a),
    }
    switcher(surface, rc, &l, a);
}

fn scale(rc: &WidgetRenderContext<'_>) -> f32 {
    rc.tokens.text_scale.clamp(0.85, 1.25)
}

fn use_24h(rc: &WidgetRenderContext<'_>) -> bool {
    rc.instance.clock_24h_override.unwrap_or(rc.clock_24h)
}

fn hours_minutes(hour: u16, minute: u16, h24: bool) -> String {
    if h24 {
        format!("{hour:02}:{minute:02}")
    } else {
        let h12 = match hour % 12 {
            0 => 12,
            v => v,
        };
        let half = if hour >= 12 { "PM" } else { "AM" };
        format!("{h12}:{minute:02} {half}")
    }
}

/// A number centred in `rect`, digits of equal width.
fn digits(surface: &GfxSurface, text: &str, size: f32, rect: D2D_RECT_F, color: D2D1_COLOR_F) {
    surface.draw_tabular_line(
        text,
        size,
        FontWeight::SemiBold,
        TextAlign::Center,
        false,
        rect,
        color,
    );
}

unsafe fn face(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    l: &ClockLayout,
    fonts: &WidgetFonts,
    a: f32,
) {
    let t = rc.tokens;
    let (cx, cy) = l.face;
    if rc.instance.clock_theme == ClockTheme::MinimalDigital {
        let size = (l.radius * 0.5).max(T_TITLE) * scale(rc);
        let time = hours_minutes(rc.now.hour, rc.now.minute, use_24h(rc));
        let row = rect(cx - l.radius, cy - size, cx + l.radius, cy + size);
        digits(surface, &time, size, row, color_with_alpha(t.text, a));
    } else {
        draw_analog_dial(
            surface,
            cx,
            cy,
            l.radius,
            rc.now.hour,
            rc.now.minute,
            rc.now.second,
            rc.instance.clock_show_seconds,
            rc.instance.clock_theme,
            t,
            a,
        );
    }
    // Room beside or below the dial says which day it is.
    let Some(side) = l.side else {
        return;
    };
    let soft = color_with_alpha(t.text_secondary, a);
    let mid = (side.top + side.bottom) * 0.5;
    let day = weekday_name_mon0(usize::from(rc.now.weekday_idx + 6) % 7, rc.lang);
    draw_text_str(
        surface,
        day,
        &fonts.title_center,
        rect(side.left, mid - 34.0, side.right, mid - 12.0),
        color_with_alpha(t.accent, a),
    );
    let row = rect(side.left, mid - 12.0, side.right, mid + 36.0);
    let big = 34.0 * scale(rc);
    digits(
        surface,
        &rc.now.day.to_string(),
        big,
        row,
        color_with_alpha(t.text, a),
    );
    if side.bottom - mid > 56.0 {
        let time = hours_minutes(rc.now.hour, rc.now.minute, use_24h(rc));
        let row = rect(side.left, mid + 36.0, side.right, mid + 56.0);
        digits(surface, &time, T_CAPTION * scale(rc), row, soft);
    }
}

unsafe fn timer(surface: &GfxSurface, rc: &WidgetRenderContext<'_>, l: &ClockLayout, a: f32) {
    let t = rc.tokens;
    let st = rc.clock_state;
    let (cx, cy) = l.face;
    let r = l.radius;
    let stroke = (r * 0.09).clamp(4.0, 9.0);
    let ink = color_with_alpha(t.text, a);
    arc(
        surface,
        l.face,
        r - stroke * 0.5,
        stroke,
        1.0,
        color_with_alpha(t.text, 0.12 * a),
    );
    let done = st.timer_progress();
    let level = if st.timer_finished {
        color_with_alpha(t.success, a)
    } else {
        color_with_alpha(t.warning, a)
    };
    let left = if st.timer_finished { 1.0 } else { done };
    arc(surface, l.face, r - stroke * 0.5, stroke, left, level);

    let time = st.format_timer();
    let shrink = if time.len() > 5 { 0.34 } else { 0.42 };
    let size = (r * shrink).max(T_TITLE) * scale(rc);
    let row = rect(cx - r, cy - size * 0.75, cx + r, cy + size * 0.75);
    digits(surface, &time, size, row, ink);
    // While it runs: the wall-clock time it rings at.
    if st.timer_running && r >= 50.0 {
        let now = u64::from(rc.now.hour) * 3600
            + u64::from(rc.now.minute) * 60
            + u64::from(rc.now.second);
        let end = now + st.timer_remaining_ms / 1000;
        let ends = hours_minutes(
            (end / 3600 % 24) as u16,
            (end / 60 % 60) as u16,
            use_24h(rc),
        );
        let row = rect(cx - r, cy + size * 0.7, cx + r, cy + size * 0.7 + 18.0);
        digits(
            surface,
            &ends,
            T_CAPTION * scale(rc),
            row,
            color_with_alpha(t.text_secondary, a),
        );
    }

    for (i, chip) in l.presets.iter().enumerate() {
        let secs = TIMER_PRESETS[i];
        let action = WidgetHitAction::TimerPreset(secs);
        let chosen = st.timer_total_secs == u32::from(secs);
        let hov = rc.hovered_action == Some(action);
        let fill = if chosen {
            color_with_alpha(t.warning, 0.26 * a)
        } else {
            color_with_alpha(t.text, if hov { 0.16 } else { 0.08 } * a)
        };
        capsule(surface, *chip, fill);
        let label = format!("{}:00", secs / 60);
        digits(surface, &label, T_CAPTION * scale(rc), *chip, ink);
    }

    let Some((back, go)) = l.buttons else {
        return;
    };
    let c = round_button(
        surface,
        rc,
        back,
        l.button_r,
        WidgetHitAction::TimerReset,
        None,
        a,
    );
    let _ = draw_vec_close_x(surface, back.0, back.1, l.button_r * 0.8, c);
    let tone = if st.timer_running {
        t.warning
    } else {
        t.success
    };
    let c = round_button(
        surface,
        rc,
        go,
        l.button_r,
        WidgetHitAction::TimerToggle,
        Some(tone),
        a,
    );
    if st.timer_running {
        let _ = draw_vec_media_pause(surface, go.0, go.1, l.button_r * 0.8, c);
    } else {
        let _ = draw_vec_media_play(surface, go.0 + 1.0, go.1, l.button_r * 0.8, c);
    }
}

unsafe fn stopwatch(surface: &GfxSurface, rc: &WidgetRenderContext<'_>, l: &ClockLayout, a: f32) {
    let t = rc.tokens;
    let st = rc.clock_state;
    let ink = color_with_alpha(t.text, a);
    let soft = color_with_alpha(t.text_secondary, a);
    let time = format_ms_stopwatch(st.sw_elapsed_ms);
    let (cx, cy) = l.face;
    let size = (l.radius * 0.46).max(T_TITLE) * scale(rc);
    let top = if l.laps.is_some() {
        cy - size
    } else {
        cy - size * 0.75
    };
    let row = rect(
        cx - l.radius - 8.0,
        top,
        cx + l.radius + 8.0,
        top + size * 1.5,
    );
    digits(surface, &time, size, row, ink);

    // Laps, newest first: the fastest is green, the slowest red.
    if let Some(area) = l.laps {
        let total = &st.sw_laps_ms;
        let split =
            |i: usize| total[i].saturating_sub(total.get(i + 1).copied().unwrap_or_default());
        let splits: Vec<u64> = (0..total.len()).map(split).collect();
        let best = splits.iter().copied().min();
        let worst = splits.iter().copied().max();
        let row_h = 22.0;
        let fit = ((area.bottom - area.top) / row_h) as usize;
        for (i, &lap) in splits.iter().take(fit).enumerate() {
            let y = area.top + i as f32 * row_h;
            let color = if splits.len() < 2 {
                ink
            } else if Some(lap) == best {
                color_with_alpha(t.success, a)
            } else if Some(lap) == worst {
                color_with_alpha(t.danger, a)
            } else {
                ink
            };
            let row = rect(area.left, y, area.right, y + row_h);
            let line = rect(area.left, y, area.right, y + 1.0);
            fill(surface, line, color_with_alpha(t.text, 0.08 * a));
            let small = T_CAPTION * scale(rc);
            let number = (splits.len() - i).to_string();
            surface.draw_tabular_line(
                &number,
                small,
                FontWeight::Medium,
                TextAlign::Leading,
                false,
                row,
                soft,
            );
            surface.draw_tabular_line(
                &format_ms_stopwatch(lap),
                small,
                FontWeight::Medium,
                TextAlign::Trailing,
                false,
                row,
                color,
            );
        }
    }

    let Some((back, go)) = l.buttons else {
        return;
    };
    // One button, as on a phone: lap while running, reset once stopped.
    let c = round_button(
        surface,
        rc,
        back,
        l.button_r,
        WidgetHitAction::StopwatchLap,
        None,
        a,
    );
    if st.sw_running {
        flag(surface, back, l.button_r, c);
    } else {
        let _ = draw_vec_refresh(surface, back.0, back.1, l.button_r * 0.85, c, 0.0);
    }
    let tone = if st.sw_running { t.danger } else { t.success };
    let action = WidgetHitAction::StopwatchToggle;
    let c = round_button(surface, rc, go, l.button_r, action, Some(tone), a);
    if st.sw_running {
        let _ = draw_vec_media_pause(surface, go.0, go.1, l.button_r * 0.8, c);
    } else {
        let _ = draw_vec_media_play(surface, go.0 + 1.0, go.1, l.button_r * 0.8, c);
    }
}

/// Clock · timer · stopwatch. Always there in the last two; over the dial only under the pointer.
unsafe fn switcher(surface: &GfxSurface, rc: &WidgetRenderContext<'_>, l: &ClockLayout, a: f32) {
    let mode = rc.instance.clock_mode;
    if rc.editing || (mode == ClockWidgetMode::Clock && !rc.hovered) {
        return;
    }
    let t = rc.tokens;
    let bar = l.switcher;
    // Solid under the pointer, so the dial behind does not show through.
    capsule(surface, bar, color_with_alpha(t.popover_bg, 0.94 * a));
    capsule(surface, bar, color_with_alpha(t.text, 0.08 * a));
    let part = (bar.right - bar.left) / 3.0;
    let modes = [
        ClockWidgetMode::Clock,
        ClockWidgetMode::Timer,
        ClockWidgetMode::Stopwatch,
    ];
    for (i, m) in modes.into_iter().enumerate() {
        let seg = rect(
            bar.left + i as f32 * part + 2.0,
            bar.top + 2.0,
            bar.left + (i + 1) as f32 * part - 2.0,
            bar.bottom - 2.0,
        );
        let chosen = m == mode;
        if chosen {
            capsule(surface, seg, color_with_alpha(t.text, 0.18 * a));
        } else if rc.hovered_action == Some(WidgetHitAction::ClockMode(m)) {
            capsule(surface, seg, color_with_alpha(t.text, 0.09 * a));
        }
        let c = color_with_alpha(t.text, if chosen { a } else { 0.6 * a });
        let (x, y) = ((seg.left + seg.right) * 0.5, (seg.top + seg.bottom) * 0.5);
        let size = (seg.bottom - seg.top) * 0.7;
        let _ = match m {
            ClockWidgetMode::Clock => draw_vec_clock_face(surface, x, y, size, c),
            ClockWidgetMode::Timer => draw_vec_hourglass(surface, x, y, size, c),
            ClockWidgetMode::Stopwatch => draw_vec_timer(surface, x, y, size, c),
        };
        // A dot marks what keeps running out of sight.
        let running = match m {
            ClockWidgetMode::Clock => false,
            ClockWidgetMode::Timer => rc.clock_state.timer_running,
            ClockWidgetMode::Stopwatch => rc.clock_state.sw_running,
        };
        if running && !chosen {
            disc(
                surface,
                seg.right - 4.0,
                seg.top + 3.0,
                2.5,
                color_with_alpha(t.warning, a),
            );
        }
    }
}

/// Draws the circle of a button and returns the ink for its glyph.
unsafe fn round_button(
    surface: &GfxSurface,
    rc: &WidgetRenderContext<'_>,
    (x, y): (f32, f32),
    radius: f32,
    action: WidgetHitAction,
    tone: Option<D2D1_COLOR_F>,
    a: f32,
) -> D2D1_COLOR_F {
    let t = rc.tokens;
    let hov = rc.hovered_action == Some(action);
    let pressed = rc.pressed_action == Some(action);
    let radius = if pressed { radius * 0.92 } else { radius };
    let strength = if hov || pressed { 1.35 } else { 1.0 };
    if let Some(tone) = tone {
        disc(
            surface,
            x,
            y,
            radius,
            color_with_alpha(tone, 0.24 * strength * a),
        );
        // Glyphs in the tone itself keep their contrast on both appearances.
        if t.effects.high_contrast {
            return color_with_alpha(contrasting_text_on(tone), a);
        }
        color_with_alpha(tone, a)
    } else {
        disc(
            surface,
            x,
            y,
            radius,
            color_with_alpha(t.text, 0.11 * strength * a),
        );
        color_with_alpha(t.text, a)
    }
}

unsafe fn flag(surface: &GfxSurface, (x, y): (f32, f32), radius: f32, color: D2D1_COLOR_F) {
    let Ok(b) = surface.get_or_create_brush(color) else {
        return;
    };
    let ctx = &surface.d2d_ctx;
    let s = radius / 17.0;
    let p = |dx: f32, dy: f32| D2D_POINT_2F {
        x: x + dx * s,
        y: y + dy * s,
    };
    ctx.DrawLine(p(-4.5, -7.0), p(-4.5, 7.5), &b, 1.6, None);
    ctx.DrawLine(p(-4.5, -6.5), p(6.0, -3.0), &b, 1.6, None);
    ctx.DrawLine(p(6.0, -3.0), p(-4.5, 0.5), &b, 1.6, None);
}

/// The share `part` of a ring, clockwise from the top, with round ends when solid.
unsafe fn arc(
    surface: &GfxSurface,
    (cx, cy): (f32, f32),
    radius: f32,
    stroke: f32,
    part: f32,
    color: D2D1_COLOR_F,
) {
    let part = part.clamp(0.0, 1.0);
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    if part >= 0.999 {
        surface.d2d_ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: radius,
                radiusY: radius,
            },
            &brush,
            stroke,
            None,
        );
        return;
    }
    if part <= 0.002 {
        return;
    }
    let point = |k: f32| {
        let angle = -FRAC_PI_2 + TAU * part * k;
        D2D_POINT_2F {
            x: cx + angle.cos() * radius,
            y: cy + angle.sin() * radius,
        }
    };
    let steps = ((part * 96.0).ceil() as usize).max(2);
    let mut last = point(0.0);
    for i in 1..=steps {
        let next = point(i as f32 / steps as f32);
        surface.d2d_ctx.DrawLine(last, next, &brush, stroke, None);
        disc(surface, last.x, last.y, stroke * 0.5, color);
        last = next;
    }
    disc(surface, last.x, last.y, stroke * 0.5, color);
}

unsafe fn disc(surface: &GfxSurface, x: f32, y: f32, radius: f32, color: D2D1_COLOR_F) {
    if let Ok(b) = surface.get_or_create_brush(color) {
        surface.d2d_ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x, y },
                radiusX: radius,
                radiusY: radius,
            },
            &b,
        );
    }
}

unsafe fn capsule(surface: &GfxSurface, r: D2D_RECT_F, color: D2D1_COLOR_F) {
    let radius = (r.bottom - r.top) * 0.5;
    if let Ok(b) = surface.get_or_create_brush(color) {
        surface.d2d_ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: radius,
                radiusY: radius,
            },
            &b,
        );
    }
}

unsafe fn fill(surface: &GfxSurface, r: D2D_RECT_F, color: D2D1_COLOR_F) {
    if let Ok(b) = surface.get_or_create_brush(color) {
        surface.d2d_ctx.FillRectangle(&r, &b);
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
