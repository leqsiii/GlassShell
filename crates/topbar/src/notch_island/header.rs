//! Header and tab bar of the open Island.

use super::*;

/// Sheet 06 Cards 6C–6E: Compact 3-tab segmented pill (`Home | Shelf N | Devices •`) + circular `28×28` Mic button.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_island_compact_header(
    surface: &GfxSurface,
    hdr_r: D2D_RECT_F,
    active_tab: IslandTab,
    indicator_pos: f32,
    tab_light: [f32; 3],
    shelf_count: usize,
    devices_dot: bool,
    mic_muted: bool,
    mic_light: ControlLight,
    mixer_light: ControlLight,
    focus: Option<HeaderFocus>,
    bell: Option<HeaderBell>,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) -> (
    [D2D_RECT_F; 3],
    D2D_RECT_F,
    D2D_RECT_F,
    Option<D2D_RECT_F>,
    Option<D2D_RECT_F>,
) {
    let ctx = &surface.d2d_ctx;
    let h = (hdr_r.bottom - hdr_r.top).max(24.0);
    let cy = (hdr_r.top + hdr_r.bottom) * 0.5;
    let btn_sz = 28.0_f32.min(h);
    let mic_r = if rtl {
        D2D_RECT_F {
            left: hdr_r.left,
            top: cy - btn_sz * 0.5,
            right: hdr_r.left + btn_sz,
            bottom: cy + btn_sz * 0.5,
        }
    } else {
        D2D_RECT_F {
            left: hdr_r.right - btn_sz,
            top: cy - btn_sz * 0.5,
            right: hdr_r.right,
            bottom: cy + btn_sz * 0.5,
        }
    };
    let (mic_idle, mic_lit) = if mic_muted {
        let danger = color_with_alpha(tokens.danger, 0.25);
        (danger, danger)
    } else if tokens.dark {
        let idle = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.10,
        };
        (idle, color_with_alpha(idle, 1.6))
    } else {
        let idle = D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.08,
        };
        (idle, color_with_alpha(idle, 1.5))
    };
    let mic_border = if mic_muted {
        color_with_alpha(tokens.danger, 0.45)
    } else if tokens.dark {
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
            a: 0.12,
        }
    };
    let mcx = (mic_r.left + mic_r.right) * 0.5;
    let mic_drawn =
        mic_light.draw_fill(surface, mic_r, btn_sz * 0.5, mic_idle, mic_lit, tokens, 1.0);
    let mic_radius = (mic_drawn.bottom - mic_drawn.top) * 0.5;
    if let Ok(rb) = surface.get_or_create_brush(mic_border) {
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: mcx, y: cy },
                radiusX: mic_radius,
                radiusY: mic_radius,
            },
            &rb,
            1.0,
            None,
        );
    }
    mic_light.draw_glint(surface, mic_drawn, mic_radius, tokens, 1.0);
    if mic_muted {
        let _ = draw_vec_mic_off(surface, mcx, cy, 13.0, tokens.danger);
    } else {
        let _ = draw_vec_mic(surface, mcx, cy, 13.0, fg_primary, false);
    }

    // The focus button takes the place next to the speaker and pushes the bell further.
    let focus_slots = if focus.is_some() { 1.0 } else { 0.0 };
    let bell_r = bell.map(|bell| {
        let step = (2.0 + focus_slots) * (btn_sz + 6.0);
        let left = if rtl {
            mic_r.left + step
        } else {
            mic_r.left - step
        };
        let r = D2D_RECT_F {
            left,
            top: mic_r.top,
            right: left + btn_sz,
            bottom: mic_r.bottom,
        };
        let selected = active_tab == IslandTab::Notifications;
        draw_header_bell(surface, r, &bell, selected, tokens, fg_primary);
        r
    });

    // The volume list sits next to the mic; the bell moves one place further.
    let step = btn_sz + 6.0;
    let shift = if rtl { step } else { -step };
    let mixer_r = D2D_RECT_F {
        left: mic_r.left + shift,
        right: mic_r.right + shift,
        ..mic_r
    };
    draw_header_toggle(
        surface,
        mixer_r,
        active_tab == IslandTab::Mixer,
        mixer_light,
        tokens,
        fg_primary,
    );
    if let Err(e) = glass_gfx::draw_vec_speaker(
        surface,
        (mixer_r.left + mixer_r.right) * 0.5,
        cy,
        14.0,
        fg_primary,
        false,
    ) {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Debug,
            "island",
            &format!("speaker glyph failed: {e}"),
        );
    }

    let focus_r = focus.map(|focus| {
        let r = D2D_RECT_F {
            left: mixer_r.left + shift,
            right: mixer_r.right + shift,
            ..mixer_r
        };
        draw_header_toggle(surface, r, focus.active, focus.light, tokens, fg_primary);
        if let Err(e) = draw_vec_timer(
            surface,
            (r.left + r.right) * 0.5,
            cy,
            14.0,
            if focus.active {
                tokens.warning
            } else {
                fg_primary
            },
        ) {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Debug,
                "island",
                &format!("focus glyph failed: {e}"),
            );
        }
        r
    });

    let bell_w = if bell_r.is_some() { step } else { 0.0 };
    let max_tab_w =
        (hdr_r.right - hdr_r.left - btn_sz - step * (1.0 + focus_slots) - bell_w - 12.0).max(160.0);
    let tab_w = max_tab_w.min(248.0);
    let tab_r = if rtl {
        D2D_RECT_F {
            left: hdr_r.right - tab_w,
            top: cy - 13.5,
            right: hdr_r.right,
            bottom: cy + 13.5,
        }
    } else {
        D2D_RECT_F {
            left: hdr_r.left,
            top: cy - 13.5,
            right: hdr_r.left + tab_w,
            bottom: cy + 13.5,
        }
    };
    let tabs = draw_island_tab_bar(
        surface,
        tab_r,
        active_tab,
        indicator_pos,
        tab_light,
        shelf_count,
        devices_dot,
        lang,
        tokens,
        fg_primary,
        fg_secondary,
        tokens.success,
        rtl,
        ts,
    );
    (tabs, mic_r, mixer_r, focus_r, bell_r)
}

/// Crisp `24×24 DIP` file-type icon badge for Shelf items (`sheets_fixed/06.html` Card 6E).
/// The header's way into the notification list.
pub(crate) struct HeaderBell {
    pub unread: usize,
    pub light: ControlLight,
}

/// The header's start and stop of a focus round.
pub(crate) struct HeaderFocus {
    pub active: bool,
    pub light: ControlLight,
}

/// Round header button that stays lit while its page is open.
pub(super) fn draw_header_toggle(
    surface: &GfxSurface,
    r: D2D_RECT_F,
    selected: bool,
    light: ControlLight,
    tokens: &DesignTokens,
    fg: D2D1_COLOR_F,
) {
    let radius = (r.right - r.left) * 0.5;
    let (idle, lit) = if selected {
        (color_with_alpha(fg, 0.24), color_with_alpha(fg, 0.24))
    } else {
        (color_with_alpha(fg, 0.09), color_with_alpha(fg, 0.16))
    };
    let drawn = light.draw_fill(surface, r, radius, idle, lit, tokens, 1.0);
    light.draw_glint(surface, drawn, radius, tokens, 1.0);
}

pub(super) unsafe fn draw_header_bell(
    surface: &GfxSurface,
    r: D2D_RECT_F,
    bell: &HeaderBell,
    selected: bool,
    tokens: &DesignTokens,
    fg: D2D1_COLOR_F,
) {
    let centre = D2D_POINT_2F {
        x: (r.left + r.right) * 0.5,
        y: (r.top + r.bottom) * 0.5,
    };
    draw_header_toggle(surface, r, selected, bell.light, tokens, fg);
    if let Err(e) = glass_gfx::draw_vec_bell(surface, centre.x, centre.y, 14.0, fg) {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Debug,
            "island",
            &format!("bell glyph failed: {e}"),
        );
    }
    if bell.unread == 0 {
        return;
    }
    let label = if bell.unread > 9 {
        "9+".to_string()
    } else {
        bell.unread.to_string()
    };
    let badge = D2D_RECT_F {
        left: r.right - 11.0,
        top: r.top - 3.0,
        right: r.right + 4.0,
        bottom: r.top + 10.0,
    };
    if let Ok(brush) = surface.get_or_create_brush(tokens.danger) {
        surface.d2d_ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: badge,
                radiusX: tokens.radii.sm,
                radiusY: tokens.radii.sm,
            },
            &brush,
        );
    }
    draw_text_solid(
        surface,
        &label,
        tokens.typography.caption - 1.5,
        FontWeight::Bold,
        TextAlign::Center,
        false,
        badge,
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        },
    );
}

/// Draws the 3-segment Glass Island tab bar (`Home` / `Shelf` / `Devices`) with a gliding
/// frosted glass active pill (`indicator_pos` in `0.0..=2.0`) and subtle hover highlight.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_island_tab_bar(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    active_tab: IslandTab,
    indicator_pos: f32,
    tab_light: [f32; 3],
    shelf_count: usize,
    devices_dot: bool,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) -> [D2D_RECT_F; 3] {
    let ctx = &surface.d2d_ctx;
    let h = (rect.bottom - rect.top).max(16.0);
    let r = (h * 0.5).min(13.0);
    let track_bg = if tokens.effects.high_contrast {
        tokens.surface_elevated
    } else if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.055,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.06,
        }
    };
    if let Ok(tb) = surface.get_or_create_brush(track_bg) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: r,
                radiusY: r,
            },
            &tb,
        );
    }
    let pad = 2.0;
    let inner_w = (rect.right - rect.left - pad * 2.0).max(60.0);
    let seg_w = inner_w / 3.0;
    let visual_pos = |logical: f32| if rtl { 2.0 - logical } else { logical };

    // No segment is active while the bell's list is open.
    let segment_active = active_tab.index() < 3;
    let gx = rect.left + pad + visual_pos(indicator_pos.clamp(0.0, 2.0)) * seg_w;
    let pill_r = D2D_RECT_F {
        left: gx,
        top: rect.top + pad,
        right: gx + seg_w,
        bottom: rect.bottom - pad,
    };
    let active_pill_bg = if tokens.effects.high_contrast {
        tokens.control_pressed
    } else if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.16,
        }
    } else {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.92,
        }
    };
    let active_pill_rr = D2D1_ROUNDED_RECT {
        rect: pill_r,
        radiusX: (r - 2.0).max(4.0),
        radiusY: (r - 2.0).max(4.0),
    };
    if segment_active && !tokens.dark && !tokens.effects.high_contrast {
        if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.08,
        }) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: pill_r.left,
                        top: pill_r.top + 0.9,
                        right: pill_r.right,
                        bottom: pill_r.bottom + 1.5,
                    },
                    radiusX: (r - 2.0).max(4.0),
                    radiusY: (r - 2.0).max(4.0),
                },
                &sh_b,
            );
        }
    }
    if let Some(Ok(pb)) = segment_active.then(|| surface.get_or_create_brush(active_pill_bg)) {
        ctx.FillRoundedRectangle(&active_pill_rr, &pb);
    }
    let active_rim = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.16,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.08,
        }
    };
    if let Some(Ok(rb)) = segment_active.then(|| surface.get_or_create_brush(active_rim)) {
        ctx.DrawRoundedRectangle(&active_pill_rr, &rb, 0.85, None);
    }

    let labels = [
        lang.t("island.tab_home"),
        lang.t("island.tab_shelf"),
        lang.t("island.tab_devices"),
    ];
    let mut out = [D2D_RECT_F::default(); 3];
    for (i, label) in labels.iter().enumerate() {
        let vx = rect.left + pad + visual_pos(i as f32) * seg_w;
        let sr = D2D_RECT_F {
            left: vx,
            top: rect.top + pad,
            right: vx + seg_w,
            bottom: rect.bottom - pad,
        };
        out[i] = sr;
        if tab_light[i] > 0.0 && active_tab.index() != i {
            let hc = if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.06,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.05,
                }
            };
            if let Ok(hb) = surface.get_or_create_brush(hc) {
                let _light = GfxSurface::with_brush_opacity(&hb, tab_light[i]);
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: sr,
                        radiusX: (r - 2.0).max(4.0),
                        radiusY: (r - 2.0).max(4.0),
                    },
                    &hb,
                );
            }
        }
        let txt = if i == 1 && shelf_count > 0 {
            format!("{label} {shelf_count}")
        } else {
            (*label).to_string()
        };
        let fg = if active_tab.index() == i {
            fg_primary
        } else {
            fg_secondary
        };
        draw_text_solid(
            surface,
            &txt,
            (glass_core::T_CAPTION * ts).min(12.5),
            if active_tab.index() == i {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            },
            TextAlign::Center,
            rtl,
            sr,
            fg,
        );
        if i == 2 && devices_dot {
            let dx = if rtl { sr.left + 10.0 } else { sr.right - 10.0 };
            let dy = (sr.top + sr.bottom) * 0.5;
            if let Ok(db) = surface.get_or_create_brush(accent) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: dx, y: dy },
                        radiusX: 2.6,
                        radiusY: 2.6,
                    },
                    &db,
                );
            }
        }
    }
    out
}
