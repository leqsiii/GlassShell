//! Small drawings that show what a setting does: tiles to choose from, pictures next to a switch
//! and the Glass Island stage. All of them are static, so they cost nothing at idle.

use super::*;

/// Width of the picture that leads a row.
const LEAD_W: f32 = 46.0;
const LEAD_H: f32 = 30.0;
/// Room a row keeps for its picture, with the gap after it.
pub(super) const LEAD_ROOM: f32 = LEAD_W + 12.0;

const TILE_H: f32 = 56.0;
const TILE_LABEL_H: f32 = 20.0;
const TILE_MAX_W: f32 = 132.0;

pub(super) fn tiles_row_h() -> f32 {
    TILE_H + TILE_LABEL_H + 26.0
}

/// A picture area addressed in fractions, so one drawing fits every size.
struct Mini<'p, 'a> {
    p: &'p PageCtx<'a>,
    r: D2D_RECT_F,
}

/// Left, top, right, bottom as parts of the picture.
type Part = (f32, f32, f32, f32);

impl<'p, 'a> Mini<'p, 'a> {
    /// The picture on its quiet ground.
    fn new(p: &'p PageCtx<'a>, r: D2D_RECT_F) -> Self {
        fill_round(p, r, p.tokens.radii.sm, p.tokens.seg_track_bg);
        Self { p, r }
    }

    fn at(&self, (l, t, r, b): Part) -> D2D_RECT_F {
        let (w, h) = (self.r.right - self.r.left, self.r.bottom - self.r.top);
        D2D_RECT_F {
            left: self.r.left + w * l,
            top: self.r.top + h * t,
            right: self.r.left + w * r,
            bottom: self.r.top + h * b,
        }
    }

    fn ink(&self, a: f32) -> D2D1_COLOR_F {
        color_with_alpha(self.p.tokens.text, a)
    }

    fn accent(&self) -> D2D1_COLOR_F {
        self.p.tokens.accent
    }

    fn fill(&self, part: Part, radius: f32, color: D2D1_COLOR_F) {
        fill_round(self.p, self.at(part), radius, color);
    }

    fn window(&self, part: Part) {
        self.fill(part, 3.0, self.ink(0.30));
    }

    fn active_window(&self, part: Part) {
        self.fill(part, 3.0, self.accent());
    }

    fn outline(&self, part: Part, color: D2D1_COLOR_F) {
        stroke_round(self.p, self.at(part), 3.0, color, 1.2);
    }

    fn center(&self, part: Part) -> (f32, f32) {
        let r = self.at(part);
        ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5)
    }
}

pub(super) fn stroke_round(
    p: &PageCtx,
    rect: D2D_RECT_F,
    radius: f32,
    color: D2D1_COLOR_F,
    width: f32,
) {
    if let Ok(b) = p.st.surface.get_or_create_brush(color) {
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            p.st.surface.d2d_ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: radius,
                    radiusY: radius,
                },
                &b,
                width,
                None,
            );
        }
    }
}

/// Choices shown as pictures with names under them.
pub(super) fn group_tiles_row(
    grp: &mut InsetGroup,
    p: &mut PageCtx,
    y: &mut f32,
    setting_id: &'static str,
    items: &[(&str, bool, ControlAction)],
    ctrls: &mut Vec<HitControl>,
    draw: impl Fn(&PageCtx, usize, D2D_RECT_F),
) {
    let row = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + tiles_row_h(),
    };
    *y = row.bottom;
    let jumped = p.note_setting_y(setting_id, row.top);
    grp.divider_if_needed(p, row.top);
    if !p.is_visible(row) || items.is_empty() {
        return;
    }
    grp.draw_row_highlight(p, row, false, jumped, false);
    let pad = p.tokens.metrics.card_padding;
    let n = items.len() as f32;
    let col = (row.right - row.left - pad * 2.0) / n;
    let tile_w = (col - 14.0).min(TILE_MAX_W);
    let radius = p.tokens.radii.control;
    for (i, (label, on, action)) in items.iter().enumerate() {
        let vis = if p.rtl { items.len() - 1 - i } else { i };
        let cx = row.left + pad + col * (vis as f32 + 0.5);
        let tile = D2D_RECT_F {
            left: cx - tile_w * 0.5,
            top: row.top + 13.0,
            right: cx + tile_w * 0.5,
            bottom: row.top + 13.0 + TILE_H,
        };
        let hit = D2D_RECT_F {
            left: cx - col * 0.5,
            right: cx + col * 0.5,
            ..row
        };
        draw(p, i, tile);
        let ring = D2D_RECT_F {
            left: tile.left - 3.0,
            top: tile.top - 3.0,
            right: tile.right + 3.0,
            bottom: tile.bottom + 3.0,
        };
        if *on {
            stroke_round(p, ring, radius + 2.0, p.tokens.accent, 2.0);
        } else if p.is_hovered(hit) {
            stroke_round(p, ring, radius + 2.0, p.tokens.border, 1.4);
        }
        draw_text_line(
            p.st,
            label,
            p.tokens.typography.secondary,
            if *on {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            },
            TextAlign::Center,
            p.rtl,
            D2D_RECT_F {
                left: hit.left + 2.0,
                top: tile.bottom + 6.0,
                right: hit.right - 2.0,
                bottom: tile.bottom + 6.0 + TILE_LABEL_H,
            },
            if *on {
                p.tokens.text
            } else {
                p.tokens.text_secondary
            },
        );
        if p.is_ctrl_focused(ctrls.len()) {
            draw_focus_ring(&p.st.surface, ring, radius, p.tokens, 1.0);
        }
        if row.bottom > p.view_top && row.top < p.view_bottom {
            ctrls.push(HitControl {
                rect: p.clip(hit),
                action: action.clone(),
                focusable: true,
            });
        }
    }
}

/// A desktop tile with the wallpaper of the big previews.
fn desktop(p: &PageCtx, r: D2D_RECT_F) {
    preview_wallpaper(p, r, p.tokens.radii.control);
}

fn part(r: D2D_RECT_F, (l, t, rr, b): Part) -> D2D_RECT_F {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    D2D_RECT_F {
        left: r.left + w * l,
        top: r.top + h * t,
        right: r.left + w * rr,
        bottom: r.top + h * b,
    }
}

/// System, light, dark, schedule.
pub(super) fn theme_tile(p: &PageCtx, i: usize, r: D2D_RECT_F) {
    let radius = p.tokens.radii.control;
    let scheme = |dark: bool, clip: D2D_RECT_F| {
        let ramp = if dark {
            glass_core::PREVIEW_WALLPAPER_DARK
        } else {
            glass_core::PREVIEW_WALLPAPER_LIGHT
        };
        // SAFETY: called inside the surface's active draw session; the clip is popped below.
        unsafe {
            p.st.surface
                .d2d_ctx
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let _clip = ClipGuard(&p.st.surface.d2d_ctx);
        fill_round(p, r, radius, rgb8(ramp[0]));
        if i == 3 {
            return;
        }
        let (window, line) = if dark {
            (D2D1_COLOR_F { a: 0.62, ..BLACK }, WHITE)
        } else {
            (WHITE, BLACK)
        };
        fill_round(p, part(r, (0.20, 0.24, 0.80, 0.84)), 4.0, window);
        for (j, w) in [0.46, 0.30, 0.38].into_iter().enumerate() {
            let top = 0.38 + j as f32 * 0.14;
            let bar = part(r, (0.27, top, 0.27 + w, top + 0.055));
            fill_round(p, bar, 1.5, color_with_alpha(line, 0.42));
        }
        let dot = part(r, (0.27, 0.0, 0.27, 0.0)).left;
        let y = part(r, (0.0, 0.305, 0.0, 0.305)).top;
        let dot = D2D_RECT_F {
            left: dot,
            top: y - 1.5,
            right: dot + 12.0,
            bottom: y + 1.5,
        };
        fill_round(p, dot, 1.5, p.tokens.accent);
    };
    let left = part(r, (0.0, 0.0, 0.5, 1.0));
    let right = part(r, (0.5, 0.0, 1.0, 1.0));
    match i {
        1 => scheme(false, r),
        2 => scheme(true, r),
        _ => {
            scheme(false, left);
            scheme(true, right);
        }
    }
    if i == 3 {
        // Decorative: the name under the tile says the same.
        let y = (r.top + r.bottom) * 0.5;
        for (area, sun) in [(left, true), (right, false)] {
            let x = (area.left + area.right) * 0.5;
            let disc = D2D_RECT_F {
                left: x - 11.0,
                top: y - 11.0,
                right: x + 11.0,
                bottom: y + 11.0,
            };
            fill_round(p, disc, 11.0, p.tokens.accent);
            let ink = p.tokens.accent_text;
            let _ = if sun {
                glass_gfx::draw_vec_sun(&p.st.surface, x, y, 14.0, ink)
            } else {
                glass_gfx::draw_vec_moon(&p.st.surface, x, y, 14.0, ink)
            };
        }
    }
}

pub(super) const BLACK: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};

/// A window corner that gets rounder from tile to tile.
pub(super) fn corner_tile(p: &PageCtx, i: usize, r: D2D_RECT_F) {
    let m = Mini::new(p, r);
    let radius = [2.0, 8.0, 14.0, 24.0][i.min(3)];
    // SAFETY: called inside the surface's active draw session; the guard pops the clip.
    unsafe {
        p.st.surface
            .d2d_ctx
            .PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    let _clip = ClipGuard(&p.st.surface.d2d_ctx);
    let corner = m.at((0.26, 0.28, 1.6, 2.2));
    fill_round(p, corner, radius, m.ink(0.16));
    stroke_round(p, corner, radius, p.tokens.accent, 2.0);
}

/// Always, over maximized windows, auto.
pub(super) fn dock_visibility_tile(p: &PageCtx, i: usize, r: D2D_RECT_F) {
    desktop(p, r);
    let dock = |top: f32, a: f32| {
        fill_round(
            p,
            part(r, (0.28, top, 0.72, top + 0.17)),
            4.0,
            color_with_alpha(WHITE, a),
        );
    };
    let window = |b: Part| fill_round(p, part(r, b), 3.0, color_with_alpha(WHITE, 0.42));
    // SAFETY: called inside the surface's active draw session; the guard pops the clip.
    unsafe {
        p.st.surface
            .d2d_ctx
            .PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    let _clip = ClipGuard(&p.st.surface.d2d_ctx);
    match i {
        0 => {
            window((0.18, 0.14, 0.82, 0.66));
            dock(0.75, 0.92);
        }
        1 => {
            window((0.05, 0.10, 0.95, 0.90));
            dock(0.94, 0.92);
        }
        _ => {
            window((0.18, 0.14, 0.82, 0.66));
            dock(0.94, 0.92);
            let (x, y) = ((r.left + r.right) * 0.5, r.bottom - 11.0);
            // Decorative: the name under the tile says the same.
            let _ = glass_gfx::draw_vec_chevron_vertical(&p.st.surface, x, y, 9.0, WHITE, true);
        }
    }
}

/// Glass, adaptive, solid.
pub(super) fn topbar_style_tile(p: &PageCtx, i: usize, r: D2D_RECT_F) {
    desktop(p, r);
    let bar = if i == 2 {
        part(r, (0.0, 0.0, 1.0, 0.26))
    } else {
        part(r, (0.05, 0.09, 0.95, 0.33))
    };
    let fill = match i {
        0 => color_with_alpha(WHITE, 0.34),
        1 => p.tokens.accent,
        _ => p.tokens.bg_primary,
    };
    fill_round(p, bar, if i == 2 { 3.0 } else { 5.0 }, fill);
    let ink = if i == 2 { p.tokens.text } else { WHITE };
    let y = (bar.top + bar.bottom) * 0.5;
    for (x, w) in [(0.10, 0.18), (0.46, 0.08), (0.78, 0.12)] {
        let line = part(r, (x, 0.0, x + w, 0.0));
        let line = D2D_RECT_F {
            top: y - 1.5,
            bottom: y + 1.5,
            ..line
        };
        fill_round(p, line, 1.5, color_with_alpha(ink, 0.85));
    }
    fill_round(
        p,
        part(r, (0.22, 0.48, 0.78, 0.90)),
        3.0,
        if i == 1 {
            p.tokens.accent
        } else {
            color_with_alpha(WHITE, 0.42)
        },
    );
}

/// In the Top Bar, floating at the top, floating at the bottom.
pub(super) fn island_mode_tile(p: &PageCtx, i: usize, r: D2D_RECT_F) {
    desktop(p, r);
    if i == 0 {
        let bar = part(r, (0.05, 0.09, 0.95, 0.30));
        fill_round(p, bar, 4.0, color_with_alpha(WHITE, 0.34));
    }
    let pill = match i {
        0 => (0.34, 0.09, 0.66, 0.36),
        1 => (0.30, 0.14, 0.70, 0.42),
        _ => (0.30, 0.60, 0.70, 0.88),
    };
    let pill = part(r, pill);
    fill_round(p, pill, (pill.bottom - pill.top) * 0.5, BLACK);
}

/// One, two or three bars out of three.
pub(super) fn profile_tile(p: &PageCtx, i: usize, r: D2D_RECT_F) {
    let m = Mini::new(p, r);
    let mid = (r.left + r.right) * 0.5;
    for bar in 0..3 {
        let h = 12.0 + bar as f32 * 9.0;
        let left = mid - 20.0 + bar as f32 * 15.0;
        let rect = D2D_RECT_F {
            left,
            top: r.bottom - 13.0 - h,
            right: left + 10.0,
            bottom: r.bottom - 13.0,
        };
        let color = if bar <= i { m.accent() } else { m.ink(0.18) };
        fill_round(p, rect, 3.0, color);
    }
}

/// The picture at the start of a PowerTools row.
pub(super) fn draw_tool_lead(p: &PageCtx, row_top: f32, id: &str) {
    let h = toggle_row_h(p.tokens);
    let pad = p.tokens.metrics.card_padding;
    let left = if p.rtl {
        p.cx1 - pad - LEAD_W
    } else {
        p.cx0 + pad
    };
    let r = D2D_RECT_F {
        left,
        top: row_top + (h - LEAD_H) * 0.5,
        right: left + LEAD_W,
        bottom: row_top + (h + LEAD_H) * 0.5,
    };
    if !p.is_visible(r) {
        return;
    }
    let m = Mini::new(p, r);
    let s = &p.st.surface;
    use glass_gfx as g;
    // Decorative pictures: a glyph that fails to draw leaves an empty ground.
    let glyph_at = m.center((0.0, 0.0, 1.0, 1.0));
    match id {
        "pt.always_on_top" => {
            m.window((0.12, 0.20, 0.66, 0.74));
            m.active_window((0.38, 0.34, 0.88, 0.86));
        }
        "pt.awake" => {
            let _ = g::draw_vec_coffee(s, glyph_at.0, glyph_at.1, 18.0, m.accent());
        }
        "pt.color_picker" => {
            use glass_core::icon_tile as c;
            for (i, color) in [c::BLUE, c::GREEN, c::ORANGE, c::PURPLE]
                .into_iter()
                .enumerate()
            {
                let x = 0.13 + i as f32 * 0.19;
                m.fill((x, 0.22, x + 0.16, 0.78), 2.5, rgb8(color));
            }
            m.outline((0.48, 0.12, 0.70, 0.88), p.tokens.text);
        }
        "pt.window_hopper" => {
            m.active_window((0.10, 0.26, 0.40, 0.74));
            m.window((0.60, 0.26, 0.90, 0.74));
            let _ = draw_vec_chevron_right(s, glyph_at.0, glyph_at.1, 9.0, m.ink(0.8));
        }
        "pt.plain_paste" => {
            let text = |area: Part, weight, color| {
                draw_text_line(
                    p.st,
                    "Aa",
                    p.tokens.typography.secondary,
                    weight,
                    TextAlign::Center,
                    false,
                    m.at(area),
                    color,
                );
            };
            text((0.02, 0.0, 0.46, 1.0), FontWeight::Bold, m.accent());
            text((0.54, 0.0, 0.98, 1.0), FontWeight::Regular, m.ink(0.9));
            let _ = draw_vec_chevron_right(s, glyph_at.0, glyph_at.1, 8.0, m.ink(0.6));
        }
        "pt.light_switch" => {
            let _ = g::draw_vec_theme(s, glyph_at.0, glyph_at.1, 18.0, m.accent());
        }
        "pt.screen_ruler" => {
            m.fill((0.14, 0.47, 0.86, 0.53), 0.5, m.accent());
            m.fill((0.14, 0.26, 0.17, 0.74), 0.5, m.accent());
            m.fill((0.83, 0.26, 0.86, 0.74), 0.5, m.accent());
            for i in 1..5 {
                let x = 0.155 + i as f32 * 0.138;
                m.fill((x - 0.01, 0.38, x + 0.01, 0.47), 0.4, m.ink(0.55));
            }
        }
        "pt.fancy_zones" => {
            m.window((0.09, 0.16, 0.34, 0.84));
            m.active_window((0.38, 0.16, 0.62, 0.84));
            m.window((0.66, 0.16, 0.91, 0.84));
        }
        "pt.power_display" => {
            let (x, y) = m.center((0.0, 0.0, 0.42, 1.0));
            let _ = g::draw_vec_sun(s, x, y, 14.0, m.accent());
            m.fill((0.46, 0.45, 0.90, 0.55), 1.5, m.ink(0.25));
            m.fill((0.46, 0.45, 0.72, 0.55), 1.5, m.accent());
            m.fill((0.68, 0.34, 0.78, 0.66), 3.0, p.tokens.text);
        }
        "pt.grab_move" => {
            m.outline((0.12, 0.18, 0.56, 0.66), m.ink(0.4));
            m.active_window((0.38, 0.34, 0.84, 0.84));
        }
        "pt.clipboard_history" => {
            for (i, w) in [0.86, 0.70, 0.78].into_iter().enumerate() {
                let top = 0.18 + i as f32 * 0.24;
                let color = if i == 0 { m.accent() } else { m.ink(0.30) };
                m.fill((0.14, top, w, top + 0.16), 2.0, color);
            }
        }
        "pt.quick_look" => {
            m.window((0.22, 0.12, 0.78, 0.88));
            let _ = g::draw_vec_file_image(s, glyph_at.0, glyph_at.1, 15.0, m.accent());
        }
        "pt.center_window" => {
            m.fill((0.49, 0.08, 0.51, 0.92), 0.5, m.ink(0.30));
            m.fill((0.08, 0.485, 0.92, 0.515), 0.5, m.ink(0.30));
            m.active_window((0.30, 0.27, 0.70, 0.73));
        }
        _ => {
            m.window((0.09, 0.28, 0.33, 0.72));
            m.active_window((0.38, 0.22, 0.62, 0.78));
            m.window((0.67, 0.28, 0.91, 0.72));
        }
    }
}

/// Where a Top Bar module sits: a small bar with the block at its place.
pub(super) fn draw_zone_glyph(p: &PageCtx, r: D2D_RECT_F, zone: glass_core::TopBarZone, hot: bool) {
    let (cx, cy) = ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
    let bar = D2D_RECT_F {
        left: cx - 13.0,
        top: cy - 5.0,
        right: cx + 13.0,
        bottom: cy + 5.0,
    };
    let edge = color_with_alpha(p.tokens.text, if hot { 0.70 } else { 0.32 });
    stroke_round(p, bar, 3.0, edge, 1.2);
    let slot = match (zone, p.rtl) {
        (glass_core::TopBarZone::Center, _) => 1,
        (glass_core::TopBarZone::Left, false) | (glass_core::TopBarZone::Right, true) => 0,
        _ => 2,
    };
    let left = bar.left + 3.0 + slot as f32 * 7.0;
    let block = D2D_RECT_F {
        left,
        top: cy - 2.0,
        right: left + 6.0,
        bottom: cy + 2.0,
    };
    let ink = color_with_alpha(p.tokens.text, if hot { 1.0 } else { 0.78 });
    fill_round(p, block, 1.2, ink);
}

/// The charge, with marks where the energy saver and the low battery alert start.
pub(super) fn draw_charge_bar(p: &PageCtx, r: D2D_RECT_F, bat: &BatteryDetails) {
    fill_round(p, r, 4.0, p.tokens.seg_track_bg);
    let at = |pct: f32| {
        let k = (pct / 100.0).clamp(0.0, 1.0);
        if p.rtl {
            r.right - (r.right - r.left) * k
        } else {
            r.left + (r.right - r.left) * k
        }
    };
    let level = at(bat.percent as f32);
    let fill = if p.rtl {
        D2D_RECT_F { left: level, ..r }
    } else {
        D2D_RECT_F { right: level, ..r }
    };
    fill_round(p, fill, 4.0, p.tokens.success);
    let cfg = &p.st.config;
    for kind in [
        SliderKind::BatterySaverThreshold,
        SliderKind::LowBatteryAlertPct,
    ] {
        let x = at(kind.read(cfg, bat));
        let mark = D2D_RECT_F {
            left: x - 1.0,
            top: r.top - 3.0,
            right: x + 1.0,
            bottom: r.bottom + 3.0,
        };
        fill_round(p, mark, 1.0, p.tokens.text);
    }
}

/// The Island where it will sit, with the kinds of content that are switched on.
pub(super) fn draw_island_live_preview(p: &PageCtx, stage: D2D_RECT_F) {
    let cfg = &p.st.config.topbar;
    let mut bar_top = stage.top;
    if cfg.glass_island.mode == GlassIslandMode::TopBarNotch {
        draw_bar_with_island(p, stage);
        if cfg.glass_island_enabled {
            return;
        }
        // Below the bar, which keeps the modules it shows without the Island.
        bar_top += 58.0;
    }
    let pill = island_pill_rect(p, stage, bar_top);
    if cfg.glass_island_enabled {
        draw_island_pill(p, pill);
        return;
    }
    // Switched off: an empty faint pill that says so.
    let round = (pill.bottom - pill.top) * 0.5;
    fill_round(p, pill, round, color_with_alpha(BLACK, 0.45));
    let lang = glass_win_shell::detect_os_lang(&p.st.config.general.language);
    let cy = (pill.top + pill.bottom) * 0.5;
    preview_text(
        p,
        lang.t("common.off"),
        p.tokens.typography.secondary,
        FontWeight::SemiBold,
        TextAlign::Center,
        D2D_RECT_F {
            top: cy - 12.0,
            bottom: cy + 12.0,
            ..stage
        },
        WHITE,
    );
}

fn island_chips(isl: &glass_core::config::GlassIslandConfig) -> Vec<TopBarChip> {
    let mut chips: Vec<TopBarChip> = Vec::new();
    if isl.show_media {
        chips.push(TopBarChip::Media);
    }
    if isl.show_timers {
        chips.push(TopBarChip::Timer);
    }
    if isl.show_transfers {
        chips.push(TopBarChip::Transfer);
    }
    if isl.show_notifications {
        chips.push(TopBarChip::Bell);
    }
    if isl.show_devices {
        chips.push(TopBarChip::Device);
    }
    if isl.show_shelf {
        chips.push(TopBarChip::Shelf);
    }
    if isl.show_layout_flash {
        chips.push(TopBarChip::Layout);
    }
    if isl.show_camera_mic {
        chips.push(TopBarChip::Privacy);
    }
    chips
}

/// How much larger or smaller than on the bar the Island is.
fn island_scale(isl: &glass_core::config::GlassIslandConfig) -> f32 {
    if isl.mode == GlassIslandMode::TopBarNotch {
        1.0
    } else {
        isl.standalone_scale.clamp(0.7, 1.3)
    }
}

/// From one kind of content to the next. The bar in the picture is short, so there they stand closer.
fn island_step(isl: &glass_core::config::GlassIslandConfig) -> f32 {
    if isl.mode == GlassIslandMode::TopBarNotch {
        18.0
    } else {
        26.0 * island_scale(isl)
    }
}

pub(super) fn island_pill_rect(p: &PageCtx, stage: D2D_RECT_F, bar_top: f32) -> D2D_RECT_F {
    let isl = &p.st.config.topbar.glass_island;
    let k = island_scale(isl);
    let h = 30.0 * k;
    let w = (island_chips(isl).len() as f32 * island_step(isl) + 22.0 * k).max(84.0 * k);
    let cx = (stage.left + stage.right) * 0.5;
    let offset = (isl.standalone_offset_y * 0.5).clamp(0.0, 34.0);
    let top = match isl.mode {
        GlassIslandMode::TopBarNotch => bar_top,
        GlassIslandMode::StandaloneTop => stage.top + 10.0 + offset,
        GlassIslandMode::StandaloneBottom => stage.bottom - 10.0 - offset - h,
    };
    D2D_RECT_F {
        left: cx - w * 0.5,
        top,
        right: cx + w * 0.5,
        bottom: top + h,
    }
}

pub(super) fn draw_island_pill(p: &PageCtx, pill: D2D_RECT_F) {
    let isl = &p.st.config.topbar.glass_island;
    let s = &p.st.surface;
    let chips = island_chips(isl);
    let k = island_scale(isl);
    let step = island_step(isl);
    let h = pill.bottom - pill.top;
    let cx = (pill.left + pill.right) * 0.5;
    preview_shadow(p, pill, h * 0.5);
    fill_round(p, pill, h * 0.5, BLACK);

    let y = (pill.top + pill.bottom) * 0.5;
    let x0 = cx - (chips.len() as f32 - 1.0) * step * 0.5;
    let sz = 13.0 * k;
    for (i, chip) in chips.into_iter().enumerate() {
        let x = x0 + i as f32 * step;
        let x = if p.rtl { cx * 2.0 - x } else { x };
        use glass_core::icon_tile as c;
        use glass_gfx as g;
        // Decorative preview: nothing depends on these glyphs.
        let _ = match chip {
            TopBarChip::Media => g::draw_vec_music_note(s, x, y, sz, rgb8(c::PINK)),
            TopBarChip::Timer => g::draw_vec_timer(s, x, y, sz, rgb8(c::ORANGE)),
            TopBarChip::Transfer => g::draw_vec_transfer_arrow(s, x, y, sz, rgb8(c::BLUE)),
            TopBarChip::Bell => g::draw_vec_bell(s, x, y, sz, WHITE),
            TopBarChip::Device => g::draw_vec_headphones(s, x, y, sz, WHITE),
            TopBarChip::Shelf => g::draw_vec_shelf_tray(s, x, y, sz, WHITE),
            TopBarChip::Privacy => g::draw_vec_mic(s, x, y, sz, rgb8(c::GREEN), false),
            TopBarChip::Layout => {
                preview_text(
                    p,
                    "EN",
                    glass_core::T_CAPTION,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    D2D_RECT_F {
                        left: x - 14.0,
                        top: pill.top,
                        right: x + 14.0,
                        bottom: pill.bottom,
                    },
                    WHITE,
                );
                Ok(())
            }
        };
    }
}

enum TopBarChip {
    Media,
    Timer,
    Transfer,
    Bell,
    Device,
    Shelf,
    Layout,
    Privacy,
}

/// The colour wheel that opens the colour editor: a true circle, like its neighbours.
pub(super) fn draw_hue_swatch(p: &PageCtx, cx: f32, cy: f32, radius: f32, custom: bool) {
    const HUES: usize = 16;
    const DOTS: usize = 5;
    let disc = |x: f32, y: f32, r: f32, color: D2D1_COLOR_F| {
        let rect = D2D_RECT_F {
            left: x - r,
            top: y - r,
            right: x + r,
            bottom: y + r,
        };
        fill_round(p, rect, r, color);
    };
    let dot = radius * 0.5;
    let ring = radius - dot;
    for i in 0..HUES * DOTS {
        let turn = i as f32 / (HUES * DOTS) as f32;
        let hue = (i / DOTS) as f32 / HUES as f32;
        // One third of a turn between the peaks of red, green and blue.
        let channel = |shift: f32| {
            let d = (hue - shift).rem_euclid(1.0);
            let d = d.min(1.0 - d) * 6.0;
            (2.0 - d).clamp(0.0, 1.0)
        };
        let color = D2D1_COLOR_F {
            r: channel(0.0),
            g: channel(1.0 / 3.0),
            b: channel(2.0 / 3.0),
            a: 1.0,
        };
        let angle = turn * std::f32::consts::TAU;
        disc(cx + angle.cos() * ring, cy + angle.sin() * ring, dot, color);
    }
    let center = if custom { p.tokens.accent } else { WHITE };
    disc(cx, cy, radius * 0.42, center);
}
