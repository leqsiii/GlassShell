//! Small parts both Islands draw: shelf, transfers, player source, glyphs.

use super::*;

thread_local! {
    static DASH_STROKE_CACHE: RefCell<Option<(u64, ID2D1StrokeStyle)>> = const { RefCell::new(None) };
}

/// Drops the cached stroke style, on the UI thread before the graphics shut down.
pub(crate) fn clear_stroke_cache() {
    DASH_STROKE_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
}

pub(super) unsafe fn get_or_create_dashed_stroke(surface: &GfxSurface) -> Option<ID2D1StrokeStyle> {
    let gen = surface.generation();
    let cached = DASH_STROKE_CACHE.with(|cell| {
        cell.try_borrow().ok().and_then(|g| match *g {
            Some((k, ref st)) if k == gen => Some(st.clone()),
            _ => None,
        })
    });
    if cached.is_some() {
        return cached;
    }
    let props = D2D1_STROKE_STYLE_PROPERTIES1 {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        dashStyle: D2D1_DASH_STYLE_DASH,
        transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
        ..Default::default()
    };
    let st: ID2D1StrokeStyle = surface
        .d2d_factory
        .CreateStrokeStyle(&props, None)
        .ok()?
        .into();
    DASH_STROKE_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some((gen, st.clone()));
        }
    });
    Some(st)
}

/// The name of the player above the title. With a second player it switches between them.
pub(crate) struct SourceBadge {
    pub label: String,
    pub rect: D2D_RECT_F,
    /// Where a click switches the player; `None` while there is only one.
    pub switch_area: Option<D2D_RECT_F>,
}

/// The badge of both Islands, in the row that starts at `top` between `left` and `right`.
pub(crate) fn source_badge(
    surface: &GfxSurface,
    text_scale: f32,
    m: &MediaTrackInfo,
    left: f32,
    right: f32,
    top: f32,
    rtl: bool,
) -> SourceBadge {
    let switchable = glass_win_shell::media_source_count() > 1;
    let label = source_badge_label(&m.pretty_source_app(), switchable);
    let text_w = surface
        .create_font_ex(
            (glass_core::T_CAPTION * text_scale).min(11.5),
            FontWeight::Medium,
            TextAlign::Center,
            false,
        )
        .ok()
        .map(|f| surface.measure_text_width(&label, &f));
    let rect = source_badge_rect(text_w, left, right, top, rtl);
    SourceBadge {
        label,
        rect,
        switch_area: switchable.then_some(D2D_RECT_F {
            top: rect.top - 4.0,
            bottom: rect.bottom + 2.0,
            ..rect
        }),
    }
}

pub(super) fn source_badge_label(app: &str, switchable: bool) -> String {
    format!("{app}{}", if switchable { "  ‹ ›" } else { " ↗" })
}

pub(super) fn source_badge_rect(
    text_w: Option<f32>,
    left: f32,
    right: f32,
    top: f32,
    rtl: bool,
) -> D2D_RECT_F {
    let room = (right - left).max(0.0);
    let w = if room < 16.0 {
        0.0
    } else {
        text_w.map_or(68.0_f32.min(room), |w| {
            (w + 16.0).clamp(52.0_f32.min(room), room)
        })
    };
    let left = if rtl { right - w } else { left };
    D2D_RECT_F {
        left,
        top: top + 1.0,
        right: left + w,
        bottom: top + 18.0,
    }
}

/// The page dots at the far end of the art row: the player, and the lyrics.
pub(crate) fn island_page_dots_rect(
    body: D2D_RECT_F,
    top: f32,
    art_sz: f32,
    rtl: bool,
) -> D2D_RECT_F {
    let left = if rtl {
        body.left - 4.0
    } else {
        body.right - 12.0
    };
    let middle = top + art_sz * 0.5;
    D2D_RECT_F {
        left,
        top: middle - 16.0,
        right: left + 16.0,
        bottom: middle + 16.0,
    }
}

pub(crate) unsafe fn draw_shelf_file_badge(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    name: &str,
    is_dir: bool,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
) {
    let ctx = &surface.d2d_ctx;
    let bg = if tokens.dark {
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
            a: 0.06,
        }
    };
    let rim = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.10,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.10,
        }
    };
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.control,
        radiusY: tokens.radii.control,
    };
    if let Ok(bb) = surface.get_or_create_brush(bg) {
        ctx.FillRoundedRectangle(&rr, &bb);
    }
    if let Ok(rb) = surface.get_or_create_brush(rim) {
        ctx.DrawRoundedRectangle(&rr, &rb, 1.0, None);
    }
    let cx = (rect.left + rect.right) * 0.5;
    let cy = (rect.top + rect.bottom) * 0.5;
    let lower = name.to_ascii_lowercase();
    let is_image = lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
        || lower.ends_with(".gif")
        || lower.ends_with(".bmp")
        || lower.ends_with(".svg");
    let is_archive = lower.ends_with(".zip")
        || lower.ends_with(".rar")
        || lower.ends_with(".7z")
        || lower.ends_with(".tar")
        || lower.ends_with(".gz");
    let ic = color_with_alpha(fg_primary, 0.85);
    if is_dir {
        let _ = draw_vec_shelf_tray(surface, cx, cy, 12.5, ic);
    } else if is_image {
        let _ = draw_vec_file_image(surface, cx, cy, 13.0, ic);
    } else {
        let _ = draw_vec_file_doc(surface, cx, cy, 13.0, ic, is_archive);
    }
}

/// Dashed rounded drop zone (`sheets_fixed/06.html` Card 6E — `↑ Drop files to hold or drag out`).
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_dashed_drop_zone(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    hint: &str,
    drag_hover: bool,
    tokens: &DesignTokens,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    let ctx = &surface.d2d_ctx;
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: 14.0,
        radiusY: 14.0,
    };
    if drag_hover {
        if let Ok(fb) = surface.get_or_create_brush(color_with_alpha(accent, 0.14)) {
            ctx.FillRoundedRectangle(&rr, &fb);
        }
    }
    let stroke_col = if drag_hover {
        color_with_alpha(accent, 0.78)
    } else if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.18,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.18,
        }
    };
    let dash = get_or_create_dashed_stroke(surface);
    if let Ok(sb) = surface.get_or_create_brush(stroke_col) {
        ctx.DrawRoundedRectangle(&rr, &sb, if drag_hover { 1.4 } else { 1.0 }, dash.as_ref());
    }
    let label = if hint.starts_with('↑') {
        hint.to_string()
    } else {
        format!("↑ {hint}")
    };
    draw_text_solid(
        surface,
        &label,
        (glass_core::T_CAPTION * ts).min(12.5),
        if drag_hover {
            FontWeight::SemiBold
        } else {
            FontWeight::Regular
        },
        TextAlign::Center,
        rtl,
        rect,
        if drag_hover { accent } else { fg_secondary },
    );
}

/// Borderless active transfer strip for Shelf/Devices tabs (`sheets_fixed/06.html` Card 6E).
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_flat_transfer_strip(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    tr: &IslandTransferSnapshot,
    progress: f32,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    let ctx = &surface.d2d_ctx;
    let col = if tr.completed { tokens.success } else { accent };
    let title = if tr.completed {
        lang.t("island.transfer_complete")
    } else if tr.is_download {
        lang.t("island.transfer_downloading")
    } else {
        lang.t("island.transfer_copying")
    };
    let left_txt = if tr.label.is_empty() {
        title.to_string()
    } else {
        format!("{title} {}", tr.label)
    };
    let frac = if tr.completed {
        1.0
    } else {
        tr.percent.unwrap_or(progress).clamp(0.0, 1.0)
    };
    let pct_txt = format!("{}%", (frac * 100.0).round() as u32);
    let top_row = D2D_RECT_F {
        left: rect.left,
        top: rect.top + 2.0,
        right: rect.right,
        bottom: rect.top + 20.0,
    };
    draw_text_solid(
        surface,
        &left_txt,
        (glass_core::T_CAPTION * ts).min(12.5),
        FontWeight::Regular,
        TextAlign::Leading,
        rtl,
        D2D_RECT_F {
            left: if rtl {
                top_row.left + 44.0
            } else {
                top_row.left
            },
            right: if rtl {
                top_row.right
            } else {
                top_row.right - 44.0
            },
            ..top_row
        },
        color_with_alpha(fg_primary, 0.86),
    );
    surface.draw_tabular_line(
        &pct_txt,
        (glass_core::T_CAPTION * ts).min(12.5),
        FontWeight::Medium,
        if rtl {
            TextAlign::Leading
        } else {
            TextAlign::Trailing
        },
        false,
        D2D_RECT_F {
            left: if rtl {
                top_row.left
            } else {
                top_row.right - 44.0
            },
            right: if rtl {
                top_row.left + 44.0
            } else {
                top_row.right
            },
            ..top_row
        },
        fg_secondary,
    );
    let bar = D2D_RECT_F {
        left: rect.left,
        top: (top_row.bottom + 6.0).min(rect.bottom - 5.0),
        right: rect.right,
        bottom: (top_row.bottom + 10.0).min(rect.bottom - 1.0),
    };
    let track_col = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.10,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.10,
        }
    };
    if let Ok(tb) = surface.get_or_create_brush(track_col) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: bar,
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &tb,
        );
    }
    if let Ok(fb) = surface.get_or_create_brush(col) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    right: bar.left + (bar.right - bar.left) * frac.clamp(0.04, 1.0),
                    ..bar
                },
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &fb,
        );
    }
}

pub(crate) unsafe fn draw_quick_action_glyph(
    surface: &GfxSurface,
    act: NotchHitAction,
    cx: f32,
    cy: f32,
    sz: f32,
    color: D2D1_COLOR_F,
) {
    match act {
        NotchHitAction::OpenSpotlight => {
            let _ = draw_vec_search(surface, cx, cy, sz, color);
        }
        NotchHitAction::OpenControlCenter => {
            let _ = draw_vec_control_center(surface, cx, cy, sz, color);
        }
        NotchHitAction::OpenWidgets => {
            let _ = draw_vec_widgets_grid(surface, cx, cy, sz, color);
        }
        NotchHitAction::OpenSettings => {
            let _ = draw_vec_gear(surface, cx, cy, sz, color);
        }
        _ => {}
    }
}

pub(crate) unsafe fn draw_mini_transfer_bar(
    surface: &GfxSurface,
    left: f32,
    cy: f32,
    width: f32,
    progress: f32,
    accent: D2D1_COLOR_F,
) {
    let ctx = &surface.d2d_ctx;
    let s = (width / 28.0).clamp(0.75, 1.35);
    let _ = draw_vec_transfer_arrow(surface, left + 4.8 * s, cy, 9.2 * s, accent);
    let track = D2D_RECT_F {
        left: left + 11.5 * s,
        top: cy - 2.0 * s,
        right: left + width,
        bottom: cy + 2.0 * s,
    };
    if let Ok(tb) = surface.get_or_create_brush(color_with_alpha(accent, 0.25)) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: track,
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &tb,
        );
    }
    let fill_w = (track.right - track.left) * progress.clamp(0.08, 1.0);
    if let Ok(fb) = surface.get_or_create_brush(accent) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    right: track.left + fill_w,
                    ..track
                },
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &fb,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_transfer_card(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tr: &IslandTransferSnapshot,
    progress: f32,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    card_bg: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    let ctx = &surface.d2d_ctx;
    let r = radius.clamp(6.0, ((rect.bottom - rect.top) * 0.5).max(6.0));
    if let Ok(bb) = surface.get_or_create_brush(card_bg) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: r,
                radiusY: r,
            },
            &bb,
        );
    }
    let col = if tr.completed { tokens.success } else { accent };
    let ix = if rtl {
        rect.right - 16.0
    } else {
        rect.left + 16.0
    };
    let _ = draw_vec_transfer_arrow(surface, ix, (rect.top + rect.bottom) * 0.5, 14.0, col);
    let title = if tr.completed {
        lang.t("island.transfer_complete")
    } else if tr.is_download {
        lang.t("island.transfer_downloading")
    } else {
        lang.t("island.transfer_copying")
    };
    let frac = if tr.completed {
        1.0
    } else {
        tr.percent.unwrap_or(progress).clamp(0.0, 1.0)
    };
    let ring_cx = if rtl {
        rect.left + 20.0
    } else {
        rect.right - 20.0
    };
    let cy = (rect.top + rect.bottom) * 0.5;
    let text_l = if rtl {
        rect.left + 38.0
    } else {
        rect.left + 32.0
    };
    let text_r = if rtl {
        rect.right - 32.0
    } else {
        rect.right - 38.0
    };
    let label_line = if tr.label.is_empty() {
        title.to_string()
    } else {
        format!("{title} • {}", tr.label)
    };
    draw_text_solid(
        surface,
        &label_line,
        (glass_core::T_CAPTION * ts).min(12.5),
        FontWeight::SemiBold,
        TextAlign::Leading,
        rtl,
        D2D_RECT_F {
            left: text_l,
            top: rect.top + 3.0,
            right: text_r,
            bottom: cy + 1.0,
        },
        fg_primary,
    );
    if !tr.detail.is_empty() {
        surface.draw_tabular_line(
            &tr.detail,
            (glass_core::T_CAPTION * ts).min(12.5),
            FontWeight::Regular,
            TextAlign::Leading,
            rtl,
            D2D_RECT_F {
                left: text_l,
                top: cy,
                right: text_r,
                bottom: rect.bottom - 3.0,
            },
            fg_secondary,
        );
    }
    let track_col = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.14,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.14,
        }
    };
    let _ = draw_vec_progress_ring(surface, ring_cx, cy, 10.0, frac, 2.2, track_col, col);
    surface.draw_tabular_line(
        &format!("{}%", (frac * 100.0).round() as u32),
        (7.4 * ts).clamp(6.8, 8.8),
        FontWeight::SemiBold,
        TextAlign::Center,
        false,
        D2D_RECT_F {
            left: ring_cx - 12.0,
            top: cy - 6.0,
            right: ring_cx + 12.0,
            bottom: cy + 6.0,
        },
        fg_primary,
    );
}
