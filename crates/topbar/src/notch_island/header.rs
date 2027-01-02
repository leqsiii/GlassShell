//! Header of the open Island: one strip with its pages and, apart from it, two switches.

use super::*;
use crate::island_common::IslandPaint;
use crate::island_tabs::TabState;
use glass_gfx::{draw_vec_bell, draw_vec_headphones, draw_vec_home};

const BUTTON: f32 = 28.0;
const GLYPH: f32 = 14.0;
/// Space around the page that is open, inside the strip.
const PAD: f32 = 2.0;
/// The narrowest a closed page can get when the name of the open one is long.
const CLOSED_MIN: f32 = 32.0;
/// Between the glyph and the name, and after the name.
const NAME_GAP: f32 = 6.0;
const NAME_END: f32 = 14.0;
/// From the edge of the open page to the middle of its glyph.
const OPEN_GLYPH_X: f32 = 18.0;

/// What the header shows besides the page that is open.
pub(crate) struct IslandHeader {
    pub(crate) active_tab: IslandTab,
    /// Position of the lit part, in tab indices.
    pub(crate) indicator: f32,
    pub(crate) shelf_count: usize,
    pub(crate) devices_dot: bool,
    /// Unread notifications; `None` when the Island does not show them.
    pub(crate) unread: Option<usize>,
    /// Whether a focus round runs; `None` when timers are off.
    pub(crate) focus: Option<bool>,
    pub(crate) mic_muted: bool,
}

/// Where the tabs stand inside the strip.
struct TabLayout {
    /// A hidden tab has no width.
    widths: [f32; 5],
    /// How far each one is open, 0 to 1.
    open: [f32; 5],
    /// Start and width of the lit part.
    lit: (f32, f32),
}

/// `open_w` is what each tab needs with its name, `None` for a hidden one; `indicator` is where the
/// lit part stands, in tab indices.
fn tab_layout(strip_w: f32, indicator: f32, open_w: [Option<f32>; 5]) -> TabLayout {
    let count = open_w.iter().flatten().count() as f32;
    let widest = strip_w - CLOSED_MIN * (count - 1.0);
    // Counted in tabs that are on screen, so a hidden one takes no part in the glide.
    let before = |tab: usize| open_w[..tab].iter().flatten().count() as f32;
    let from = indicator.clamp(0.0, 4.0).floor() as usize;
    let to = (from + 1).min(4);
    let part = (indicator - from as f32).clamp(0.0, 1.0);
    let place = before(from) + (before(to) - before(from)) * part;
    let from_w = open_w[from].or(open_w[to]).unwrap_or(CLOSED_MIN);
    let to_w = open_w[to].unwrap_or(from_w);
    // A name of one letter still gets an equal share.
    let lit_w = (from_w + (to_w - from_w) * part)
        .min(widest)
        .max(strip_w / count);
    let closed = (strip_w - lit_w) / (count - 1.0);
    let open = std::array::from_fn(|tab| (1.0 - (before(tab) - place).abs()).max(0.0));
    let widths = std::array::from_fn(|tab| match open_w[tab] {
        Some(_) => closed + (lit_w - closed) * open[tab],
        None => 0.0,
    });
    TabLayout {
        widths,
        open,
        lit: (place * closed, lit_w),
    }
}

/// What the glyph under the cursor does and where it stands, for a tooltip. Controls that show their
/// name have none.
pub(crate) fn glyph_tip(
    act: Option<NotchHitAction>,
    hits: &[(D2D_RECT_F, NotchHitAction)],
    active_tab: IslandTab,
    lang: UiLang,
) -> Option<(D2D_RECT_F, &'static str)> {
    let act = act?;
    let key = match act {
        NotchHitAction::SelectTab(tab) if tab != active_tab.index() => TAB_KEYS[tab.min(4)],
        NotchHitAction::ToggleFocus => "island.focus",
        NotchHitAction::ToggleMicMute => {
            if cached_mic_muted().unwrap_or(false) {
                "island.mic_unmute_btn"
            } else {
                "island.mic_mute_btn"
            }
        }
        NotchHitAction::LyricsMode => "lyrics.title",
        NotchHitAction::CycleSource => "media.switch_player",
        _ => return None,
    };
    let (rect, _) = hits.iter().find(|(_, hit)| *hit == act)?;
    Some((*rect, lang.t(key)))
}

/// Names of the tabs, by `IslandTab::index`.
const TAB_KEYS: [&str; 5] = [
    "island.tab_home",
    "island.tab_shelf",
    "island.tab_devices",
    "cal.notifications_title",
    "sound.title",
];

fn log_glyph(result: windows::core::Result<()>) {
    if let Err(e) = result {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Debug,
            "island",
            &format!("header glyph failed: {e}"),
        );
    }
}

/// Pages on the leading side, the focus and microphone switches on the trailing one.
///
/// # Safety
/// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
pub(crate) unsafe fn draw_island_header(
    paint: &IslandPaint,
    row: D2D_RECT_F,
    header: &IslandHeader,
    state: &TabState,
    hits: &mut Vec<(D2D_RECT_F, NotchHitAction)>,
) {
    let IslandPaint {
        surface,
        tokens,
        rtl,
        fg_primary,
        ..
    } = *paint;
    // Laid out from the leading edge and mirrored for right-to-left languages.
    let place = |x: f32, w: f32| {
        let left = if rtl { row.right - x - w } else { row.left + x };
        D2D_RECT_F {
            left,
            right: left + w,
            ..row
        }
    };
    let cy = (row.top + row.bottom) * 0.5;
    let mut end = row.right - row.left;
    let mut switch = |act: NotchHitAction, on: Option<D2D1_COLOR_F>| {
        end -= BUTTON;
        let r = place(end, BUTTON);
        end -= tokens.spacing;
        let light = (state.light)(act);
        let radius = BUTTON * 0.5;
        // A quiet glyph while off, a tinted disc while on.
        let (idle, lit) = match on {
            Some(tint) => (color_with_alpha(tint, 0.24), color_with_alpha(tint, 0.24)),
            None => (color_with_alpha(paint.glass_hover, 0.0), paint.glass_hover),
        };
        let drawn = light.draw_fill(surface, r, radius, idle, lit, tokens, 1.0);
        light.draw_glint(surface, drawn, radius, tokens, 1.0);
        hits.push((r, act));
        ((r.left + r.right) * 0.5, on.unwrap_or(paint.fg_secondary))
    };
    let mic = header.mic_muted.then_some(tokens.danger);
    let (cx, color) = switch(NotchHitAction::ToggleMicMute, mic);
    log_glyph(if header.mic_muted {
        draw_vec_mic_off(surface, cx, cy, GLYPH, color)
    } else {
        draw_vec_mic(surface, cx, cy, GLYPH, color, false)
    });
    if let Some(active) = header.focus {
        let (cx, color) = switch(
            NotchHitAction::ToggleFocus,
            active.then_some(tokens.warning),
        );
        log_glyph(draw_vec_timer(surface, cx, cy, GLYPH, color));
    }

    let strip = place(0.0, end - 4.0);
    let fill = |rect: D2D_RECT_F, color: D2D1_COLOR_F, opacity: f32| {
        let Ok(brush) = surface.get_or_create_brush(color) else {
            return;
        };
        let _light = GfxSurface::with_brush_opacity(&brush, opacity);
        let radius = (rect.bottom - rect.top) * 0.5;
        surface.d2d_ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            },
            &brush,
        );
    };
    fill(strip, paint.glass_idle, 1.0);

    let name_size = (glass_core::T_CAPTION * paint.ts).min(12.5);
    let name = |tab: usize| {
        let name = paint.lang.t(TAB_KEYS[tab]);
        if tab == IslandTab::Shelf.index() && header.shelf_count > 0 {
            format!("{name} {}", header.shelf_count)
        } else {
            name.to_string()
        }
    };
    let name_font =
        surface.create_font_ex(name_size, FontWeight::SemiBold, TextAlign::Leading, rtl);
    let open_w = std::array::from_fn(|tab| {
        if tab == IslandTab::Notifications.index() && header.unread.is_none() {
            return None;
        }
        let text_w = name_font
            .as_ref()
            .map_or(0.0, |font| surface.measure_text_width(&name(tab), font));
        Some(OPEN_GLYPH_X + GLYPH * 0.5 + NAME_GAP + text_w.ceil() + NAME_END)
    });
    let TabLayout {
        widths,
        open,
        lit: (lit_x, lit_w),
    } = tab_layout(
        strip.right - strip.left - PAD * 2.0,
        header.indicator,
        open_w,
    );
    let lit = place(PAD + lit_x, lit_w);
    fill(
        D2D_RECT_F {
            top: lit.top + PAD,
            bottom: lit.bottom - PAD,
            ..lit
        },
        tokens.control_pressed,
        1.0,
    );
    let mut x = PAD;
    for (tab, width) in widths.into_iter().enumerate() {
        if open_w[tab].is_none() {
            continue;
        }
        let full = place(x, width);
        x += width;
        let r = D2D_RECT_F {
            top: full.top + PAD,
            bottom: full.bottom - PAD,
            ..full
        };
        let act = NotchHitAction::SelectTab(tab);
        let light = (state.light)(act);
        let selected = tab == header.active_tab.index();
        let open = open[tab];
        if !selected {
            fill(r, paint.glass_hover, light.hover * (1.0 - open));
        }
        light.draw_glint(surface, r, (r.bottom - r.top) * 0.5, tokens, 1.0);
        hits.push((full, act));

        // The glyph glides from the middle of a closed tab to the start of the open one.
        let inset = width * 0.5 + (OPEN_GLYPH_X - width * 0.5) * open;
        let cx = if rtl { r.right - inset } else { r.left + inset };
        let color = if selected {
            fg_primary
        } else {
            paint.fg_secondary
        };
        log_glyph(match tab {
            0 => draw_vec_home(surface, cx, cy, GLYPH, color),
            1 => draw_vec_shelf_tray(surface, cx, cy, GLYPH, color),
            2 => draw_vec_headphones(surface, cx, cy, GLYPH, color),
            3 => draw_vec_bell(surface, cx, cy, GLYPH, color),
            _ => draw_vec_speaker(surface, cx, cy, GLYPH, color, false),
        });
        if selected && open > 0.5 {
            let glyph_side = inset + GLYPH * 0.5 + NAME_GAP;
            let (left, right) = if rtl {
                (r.left + NAME_END * 0.5, r.right - glyph_side)
            } else {
                (r.left + glyph_side, r.right - NAME_END * 0.5)
            };
            draw_text_solid(
                surface,
                &name(tab),
                name_size,
                FontWeight::SemiBold,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F { left, right, ..r },
                color_with_alpha(fg_primary, (open - 0.5) * 2.0),
            );
        }
        // A dot says that something waits behind a closed page.
        let dot = match tab {
            1 => (header.shelf_count > 0).then_some(paint.fg_primary),
            2 => header.devices_dot.then_some(tokens.success),
            3 => (header.unread.unwrap_or(0) > 0).then_some(tokens.danger),
            _ => None,
        };
        if let Some(color) = dot.filter(|_| !selected) {
            let side = if rtl { -1.0 } else { 1.0 };
            let (dx, dy) = (cx + side * (GLYPH * 0.5 + 2.0), cy - GLYPH * 0.5);
            fill(
                D2D_RECT_F {
                    left: dx - 2.5,
                    top: dy - 2.5,
                    right: dx + 2.5,
                    bottom: dy + 2.5,
                },
                color,
                1.0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_fill_the_strip_wherever_the_lit_part_stands() {
        for hidden in [false, true] {
            let mut open_w = [80.0, 90.0, 100.0, 400.0, 20.0].map(Some);
            if hidden {
                open_w[3] = None;
            }
            for step in 0..=40 {
                let layout = tab_layout(294.0, step as f32 * 0.1, open_w);
                let total: f32 = layout.widths.iter().sum();
                assert!((total - 294.0).abs() < 0.01, "{:?}", layout.widths);
                let shown = layout.widths.iter().filter(|w| **w > 0.0);
                assert!(shown.fold(f32::MAX, |a, w| a.min(*w)) >= CLOSED_MIN - 0.01);
                let (start, width) = layout.lit;
                assert!(start >= 0.0 && start + width <= 294.01);
                assert_eq!(layout.widths[3] == 0.0, hidden);
            }
            let short = tab_layout(294.0, 4.0, open_w);
            assert!(short.widths[4] >= short.widths[0] - 0.01 && short.open[4] == 1.0);
        }
    }
}
