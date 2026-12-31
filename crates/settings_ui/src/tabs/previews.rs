//! Live previews on the Appearance, Dock and Top Bar pages.

use super::*;

pub(super) fn preview_app_tile(p: &PageCtx, tile: D2D_RECT_F, app: usize) {
    use glass_core::icon_tile as c;
    use glass_gfx as g;
    let s = tile.right - tile.left;
    let colors = [
        c::BLUE,
        c::PINK,
        c::GREEN,
        c::ORANGE,
        c::PURPLE,
        c::TEAL,
        c::GRAY,
        c::INDIGO,
        c::GRAY,
    ];
    let s26 = s * 0.26;
    if app == PREVIEW_CALENDAR {
        // A white sheet with a red head and the day.
        fill_round(p, tile, s26, WHITE);
        let part = |l: f32, t: f32, r: f32, b: f32| D2D_RECT_F {
            left: tile.left + s * l,
            top: tile.top + s * t,
            right: tile.left + s * r,
            bottom: tile.top + s * b,
        };
        fill_round(p, part(0.24, 0.16, 0.76, 0.27), s * 0.05, rgb8(c::RED));
        for (row, cols) in [(0.42, 3), (0.62, 2)] {
            for col in 0..cols {
                let l = 0.22 + 0.21 * col as f32;
                fill_round(
                    p,
                    part(l, row, l + 0.13, row + 0.13),
                    s * 0.03,
                    rgb8(c::GRAY),
                );
            }
        }
        return;
    }
    if app == PREVIEW_WINDOW {
        // A minimized window: a small picture of it.
        let win = D2D_RECT_F {
            top: tile.top + s * 0.14,
            bottom: tile.bottom - s * 0.14,
            ..tile
        };
        fill_round(p, win, s * 0.10, p.glass.bg_primary);
        minis::stroke_round(p, win, s * 0.10, p.glass.text_secondary, 1.0);
        for (i, w) in [(0, 0.5), (1, 0.7), (2, 0.4)] {
            let top = win.top + s * (0.18 + 0.17 * i as f32);
            let line = D2D_RECT_F {
                left: win.left + s * 0.14,
                top,
                right: win.left + s * (0.14 + w),
                bottom: top + s * 0.07,
            };
            fill_round(p, line, s * 0.03, p.glass.text_secondary);
        }
        return;
    }
    let color = colors[app.min(colors.len() - 1)];
    fill_round(p, tile, s * 0.26, rgb8(color));
    glass_gfx::draw_glass_sheen(&p.st.surface, tile, s * 0.26, p.glass, true, 1.0);
    let (x, y) = (
        (tile.left + tile.right) * 0.5,
        (tile.top + tile.bottom) * 0.5,
    );
    let (surface, sz) = (&p.st.surface, s * 0.56);
    // Decorative preview: a glyph that fails to draw leaves a plain tile.
    let _ = match app {
        0 => g::draw_vec_file_doc(surface, x, y, sz, WHITE, false),
        1 => g::draw_vec_music_note(surface, x, y, sz, WHITE),
        2 => g::draw_vec_phone(surface, x, y, sz, WHITE),
        3 => g::draw_vec_sun(surface, x, y, sz, WHITE),
        4 => g::draw_vec_file_image(surface, x, y, sz, WHITE),
        5 => g::draw_vec_search(surface, x, y, sz, WHITE),
        6 => g::draw_vec_gear(surface, x, y, sz, WHITE),
        PREVIEW_START => g::draw_vec_glass_emblem(surface, x, y, sz, WHITE),
        _ => g::draw_vec_widgets_grid(surface, x, y, sz, WHITE),
    };
}

/// A glass panel on the desktop with the user's glass, tint, corners, accent and beat glow.
pub(super) fn draw_appearance_live_preview(p: &PageCtx, stage: D2D_RECT_F) {
    let cfg = &p.st.config;
    if p.is_visible(stage) {
        let bar = preview_menu_bar(p, stage);
        let cx = (stage.left + stage.right) * 0.5;
        let cy = (bar.bottom + stage.bottom) * 0.5;
        let panel = D2D_RECT_F {
            left: cx - 160.0,
            top: cy - 44.0,
            right: cx + 160.0,
            bottom: cy + 44.0,
        };
        let r = p.glass.radii.card;
        preview_shadow(p, panel, r);
        fill_round(
            p,
            panel,
            r,
            p.glass.window_glass(SurfaceRole::FloatingPopover),
        );
        draw_specular_rim(&p.st.surface, panel, r, p.glass, 1.0);
        let row = |top: f32| D2D_RECT_F {
            left: panel.left + 14.0,
            top,
            right: panel.right - 14.0,
            bottom: top + 24.0,
        };
        let (first, second) = (row(panel.top + 14.0), row(panel.top + 50.0));
        let preset = match cfg.theme.glass_preset {
            GlassPreset::Clear => p.lang.t("app.glass_clear"),
            GlassPreset::Balanced => p.lang.t("perf.balanced"),
            GlassPreset::Tinted => p.lang.t("app.glass_tinted"),
            GlassPreset::Custom => p.lang.t("widgets.timer_custom"),
        };
        preview_text(
            p,
            p.lang.t("settings.glass_preset"),
            p.glass.typography.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            first,
            p.glass.text,
        );
        preview_text(
            p,
            &format!("{preset} · {:.0}%", cfg.theme.glass_opacity * 100.0),
            p.glass.typography.secondary,
            FontWeight::Regular,
            TextAlign::Trailing,
            first,
            p.glass.text_secondary,
        );
        preview_text(
            p,
            p.lang.t("app_cfg.accent_color"),
            p.glass.typography.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            second,
            p.glass.text,
        );
        let toggle = if p.rtl {
            D2D_RECT_F {
                right: second.left + 38.0,
                ..second
            }
        } else {
            D2D_RECT_F {
                left: second.right - 38.0,
                ..second
            }
        };
        draw_toggle(
            &p.st.surface,
            toggle,
            1.0,
            ControlState::normal(),
            p.glass,
            1.0,
        );
    }
}

pub(super) fn fill_round(p: &PageCtx, rect: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
    if let Ok(b) = p.st.surface.get_or_create_brush(color) {
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            p.st.surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: radius,
                    radiusY: radius,
                },
                &b,
            );
        }
    }
}

/// A miniature glass panel lit like the real ones.
pub(super) fn preview_glass(p: &PageCtx, rect: D2D_RECT_F, radius: f32) {
    preview_shadow(p, rect, radius);
    fill_round(p, rect, radius, p.glass.popover_glass());
    draw_specular_rim(&p.st.surface, rect, radius, p.glass, 0.7);
}

pub(super) fn draw_dock_live_preview(p: &PageCtx, rect: D2D_RECT_F) {
    let cfg = &p.st.config.dock;
    if p.is_visible(rect) {
        const SCALE: f32 = 0.52;
        let general = &p.st.config.general;
        // The buttons and the end of the Dock follow their settings.
        let mut tiles: Vec<usize> = Vec::with_capacity(10);
        tiles.extend(cfg.show_start_button.then_some(PREVIEW_START));
        tiles.extend(cfg.show_launchpad_button.then_some(PREVIEW_LAUNCHPAD));
        tiles.extend((cfg.show_search_button && general.spotlight_enabled).then_some(5));
        tiles.extend([0, 1, 2, 4]);
        if cfg.show_right_section {
            tiles.extend(cfg.show_calendar_tile.then_some(PREVIEW_CALENDAR));
            tiles.extend(cfg.show_minimized_windows.then_some(PREVIEW_WINDOW));
        }
        let count = tiles.len();
        let ico = cfg.icon_size * SCALE;
        let gap = cfg.icon_spacing * SCALE;
        let pad = 7.0;
        let cx = (rect.left + rect.right) * 0.5;
        let bottom = rect.bottom - 12.0;
        let pointer =
            p.st.hover_pos
                .filter(|_| p.is_hovered(rect))
                .map_or(cx, |(x, _)| x);
        let peak = (cfg.max_icon_size / cfg.icon_size.max(1.0)).clamp(1.0, 2.0);
        let reach = (cfg.magnification_range * SCALE).max(1.0);
        let rest_w = count as f32 * ico + (count - 1) as f32 * gap;
        let size_at = |i: usize| {
            let at = cx - rest_w * 0.5 + i as f32 * (ico + gap) + ico * 0.5;
            let d = ((at - pointer).abs() / reach).min(1.0);
            let k = (d * std::f32::consts::FRAC_PI_2).cos();
            (ico * (1.0 + (peak - 1.0) * k * k)).min(rect.bottom - rect.top - 26.0)
        };
        let sizes: Vec<f32> = (0..count).map(size_at).collect();
        let inner_w = sizes.iter().sum::<f32>() + (count - 1) as f32 * gap;
        let cap = D2D_RECT_F {
            left: cx - inner_w * 0.5 - pad,
            top: bottom - ico - pad * 2.0,
            right: cx + inner_w * 0.5 + pad,
            bottom,
        };
        let rad = (cfg.corner_radius * SCALE).clamp(6.0, (cap.bottom - cap.top) * 0.5);
        preview_glass(p, cap, rad);
        let mut x = cap.left + pad;
        for (app, s) in tiles.into_iter().zip(sizes) {
            let tile = D2D_RECT_F {
                left: x,
                top: bottom - pad - s,
                right: x + s,
                bottom: bottom - pad,
            };
            preview_app_tile(p, tile, app);
            // Marks of running apps, as in the Dock itself: the first one is in front.
            if app < 3 && cfg.show_running_indicators {
                let mark = glass_gfx::StateMark::at_level(if app == 0 { 3.0 } else { 2.0 });
                if let Err(e) = glass_gfx::draw_state_mark(
                    &p.st.surface,
                    x + s * 0.5,
                    bottom - 3.7,
                    mark.scaled(SCALE),
                    p.glass,
                    1.0,
                ) {
                    glass_core::logging::log_msg(
                        LogLevel::Warn,
                        "settings",
                        &format!("Cannot draw Dock mark: {e}"),
                    );
                }
            }
            x += s + gap;
        }
        if cfg.visualizer_beat_border {
            let (vs, ve) = glass_gfx::resolve_visualizer_duo_colors(
                p.st.config.media.visualizer_palette,
                None,
                None,
                p.tokens.accent,
                p.st.config.media.visualizer_duo,
            );
            glass_gfx::draw_beat_reactive_rim_duo_intensity(
                &p.st.surface,
                cap,
                rad,
                vs,
                ve,
                0.72,
                true,
                p.tokens,
                p.st.config.media.beat_rim_intensity.multiplier(),
            );
        }
    }
}

pub(super) fn draw_topbar_live_preview(p: &PageCtx, rect: D2D_RECT_F) {
    if p.is_visible(rect) {
        draw_bar_with_island(p, rect);
    }
}

/// The user's own bar, with the Island when it sits there. The pages of both show this picture.
pub(super) fn draw_bar_with_island(p: &PageCtx, rect: D2D_RECT_F) {
    let tb = &p.st.config.topbar;
    let bh = tb.height.clamp(24.0, 38.0);
    let bar_r = D2D_RECT_F {
        left: rect.left + 12.0,
        top: rect.top + 10.0,
        right: rect.right - 12.0,
        bottom: rect.top + 10.0 + bh,
    };
    let style = TopBarStyle::from_config(tb);
    let bg = match style {
        TopBarStyle::Glass => p.glass.popover_glass(),
        TopBarStyle::AdaptiveGlass => color_with_alpha(p.glass.accent, 0.46),
        TopBarStyle::SolidSeamless => D2D1_COLOR_F {
            a: 1.0,
            ..p.glass.bg_primary
        },
    };
    fill_round(p, bar_r, p.tokens.radii.sm, bg);
    let clk = if tb.clock_24h {
        if tb.clock_show_seconds {
            "22:41:08"
        } else {
            "22:41"
        }
    } else if tb.clock_show_seconds {
        "10:41:08 PM"
    } else {
        "10:41 PM"
    };
    // A fixed date, Wednesday 23 December, in the chosen style.
    let clk = if tb.clock_show_date {
        let date = glass_win_shell::LocalDateTime {
            day: 23,
            month: 12,
            weekday_idx: 3,
            month_short: "Dec",
            weekday_short: "Wed",
            ..glass_win_shell::LocalDateTime::now()
        }
        .format_topbar_configured(p.lang, true, false, Some(tb.clock_date_style));
        let date = date
            .rsplit_once(' ')
            .map_or(date.as_str(), |(date, _)| date);
        format!("{date}  {clk}")
    } else {
        clk.to_string()
    };
    let island = (tb.glass_island_enabled && tb.glass_island.mode == GlassIslandMode::TopBarNotch)
        .then(|| minis::island_pill_rect(p, rect, bar_r.top));
    draw_topbar_preview_modules(p, bar_r, &clk, island);
    if let Some(pill) = island {
        minis::draw_island_pill(p, pill);
    }
}

/// The bar's visible modules in their real zones and order, so edits show up at once.
pub(super) fn draw_topbar_preview_modules(
    p: &PageCtx,
    bar: D2D_RECT_F,
    clock: &str,
    island: Option<D2D_RECT_F>,
) {
    use glass_core::TopBarZone;
    let surface = &p.st.surface;
    let Some(font) = p.st.cached_font(
        p.tokens.typography.secondary,
        FontWeight::Medium,
        TextAlign::Center,
        p.rtl,
    ) else {
        return;
    };
    let cy = (bar.top + bar.bottom) * 0.5;
    let gap = 9.0;
    let icon = 13.0;
    let battery = p.st.config.battery.effective_display_mode();
    let fahrenheit = p.st.config.topbar.weather.use_fahrenheit;
    for zone in [TopBarZone::Left, TopBarZone::Center, TopBarZone::Right] {
        let items: Vec<(TopBarModuleId, bool, &str, bool, f32)> =
            p.st.topbar_modules
                .modules
                .iter()
                .filter(|m| m.zone == zone && m.mode != ModuleVisibility::Hidden)
                .filter_map(|m| {
                    let id = TopBarModuleId::from_str(&m.id)?;
                    let text = match id {
                        TopBarModuleId::ActiveApp => APP_NAME,
                        TopBarModuleId::Clock => clock,
                        TopBarModuleId::KeyboardLayout => "EN",
                        TopBarModuleId::Battery if battery != BatteryDisplayMode::IconOnly => "80%",
                        TopBarModuleId::Weather if fahrenheit => "70°",
                        TopBarModuleId::Weather => "21°",
                        _ => "",
                    };
                    let glyph = text.is_empty()
                        || id == TopBarModuleId::Weather
                        || (id == TopBarModuleId::Battery
                            && battery == BatteryDisplayMode::IconAndPercent);
                    let text_w = if text.is_empty() {
                        0.0
                    } else {
                        surface.measure_text_width(text, &font)
                    };
                    let both = if glyph && text_w > 0.0 { 4.0 } else { 0.0 };
                    let w = text_w + both + if glyph { icon } else { 0.0 };
                    Some((id, m.mode == ModuleVisibility::Show, text, glyph, w))
                })
                .collect();
        let total: f32 = items.iter().map(|i| i.4 + gap).sum::<f32>() - gap;
        let mut next = match (zone, island) {
            // The Island takes the middle, and what was there stands beside it.
            (TopBarZone::Center, Some(pill)) => pill.left - gap - total,
            (TopBarZone::Center, None) => (bar.left + bar.right - total) * 0.5,
            (TopBarZone::Left, _) => bar.left + 12.0,
            (TopBarZone::Right, _) => bar.right - 12.0 - total,
        };
        for (id, always, text, glyph, w) in items {
            let x = next;
            next += w + gap;
            // As in the bar: no room beside the Island, no module.
            if island.is_some_and(|pill| x < pill.right + gap && x + w > pill.left - gap) {
                continue;
            }
            let x = if p.rtl {
                bar.left + bar.right - x - w
            } else {
                x
            };
            // Contextual modules appear only when needed, so they are drawn fainter.
            let ink = color_with_alpha(p.glass.text, if always { 1.0 } else { 0.45 });
            let mut text_x = x;
            if glyph {
                draw_module_glyph(surface, id, x + icon * 0.5, cy, icon, ink);
                text_x += icon + 4.0;
            }
            if !text.is_empty() {
                draw_text_line(
                    p.st,
                    text,
                    p.tokens.typography.secondary,
                    FontWeight::Medium,
                    TextAlign::Center,
                    p.rtl,
                    D2D_RECT_F {
                        left: text_x - 4.0,
                        top: bar.top,
                        right: x + w + 4.0,
                        bottom: bar.bottom,
                    },
                    ink,
                );
            }
        }
    }
}

pub(super) fn draw_module_glyph(
    s: &glass_gfx::GfxSurface,
    id: TopBarModuleId,
    x: f32,
    y: f32,
    sz: f32,
    c: D2D1_COLOR_F,
) {
    use glass_gfx as g;
    // Decorative preview: a glyph that fails to draw leaves a gap, nothing depends on it.
    let _ = match id {
        TopBarModuleId::Logo => g::draw_vec_glass_emblem(s, x, y, sz, c),
        TopBarModuleId::MediaPlayer => g::draw_vec_music_note(s, x, y, sz, c),
        TopBarModuleId::AudioEqualizer => g::draw_vec_mixer_sliders(s, x, y, sz, c),
        TopBarModuleId::SystemTray => g::draw_vec_shelf_tray(s, x, y, sz, c),
        TopBarModuleId::Microphone => g::draw_vec_mic(s, x, y, sz, c, false),
        TopBarModuleId::KeepAwake => g::draw_vec_coffee(s, x, y, sz, c),
        TopBarModuleId::Bluetooth => g::draw_vec_bluetooth_ex(s, x, y, sz, c, true),
        TopBarModuleId::Display => g::draw_vec_display(s, x, y, sz, c),
        TopBarModuleId::Search => g::draw_vec_search(s, x, y, sz, c),
        TopBarModuleId::Wifi => g::draw_vec_wifi(s, x, y, sz, c),
        TopBarModuleId::Battery => g::draw_vec_battery_glyph(s, x, y, sz, c),
        TopBarModuleId::Volume => g::draw_vec_speaker(s, x, y, sz, c, false),
        TopBarModuleId::Weather => g::draw_vec_sun(s, x, y, sz, c),
        TopBarModuleId::ControlCenter => g::draw_vec_control_center(s, x, y, sz, c),
        TopBarModuleId::ActiveApp | TopBarModuleId::KeyboardLayout | TopBarModuleId::Clock => {
            Ok(())
        }
    };
}

/// Window thumbnails open above the Dock icon under the pointer.
pub(super) fn draw_previews_live_preview(p: &PageCtx, stage: D2D_RECT_F) {
    const APPS: [(usize, &str); 3] = [(0, "Explorer"), (1, "Spotify"), (4, "Photos")];
    let cfg = &p.st.config.dock;
    if p.is_visible(stage) {
        let cx = (stage.left + stage.right) * 0.5;
        let dock = D2D_RECT_F {
            left: cx - 56.0,
            top: stage.bottom - 42.0,
            right: cx + 56.0,
            bottom: stage.bottom - 8.0,
        };
        preview_glass(p, dock, 11.0);
        for (i, (app, _)) in APPS.into_iter().enumerate() {
            let left = dock.left + 7.0 + i as f32 * 37.0;
            let tile = D2D_RECT_F {
                left,
                top: dock.top + 5.0,
                right: left + 24.0,
                bottom: dock.top + 29.0,
            };
            preview_app_tile(p, tile, app);
        }
        let count = if cfg.show_window_previews {
            APPS.len()
        } else {
            0
        };
        // The cards keep their window picture in compact mode and only get smaller, as in the Dock.
        let scale = if cfg.preview_compact_mode { 0.76 } else { 1.0 };
        let cw = cfg.preview_card_size.clamp(140.0, 320.0) * 0.52 * scale;
        let ch = 78.0 * scale;
        let gap = 8.0;
        let total = count as f32 * (cw + gap) - gap;
        let bottom = dock.top - 9.0;
        for (i, (app, name)) in APPS.into_iter().enumerate().take(count) {
            let left = cx - total * 0.5 + i as f32 * (cw + gap);
            let card = D2D_RECT_F {
                left,
                top: bottom - ch,
                right: left + cw,
                bottom,
            };
            preview_glass(p, card, p.glass.radii.control);
            let icon = D2D_RECT_F {
                left: card.left + 8.0,
                top: card.top + 7.0,
                right: card.left + 24.0,
                bottom: card.top + 23.0,
            };
            preview_app_tile(p, icon, app);
            preview_text(
                p,
                name,
                glass_core::T_CAPTION,
                FontWeight::SemiBold,
                TextAlign::Leading,
                D2D_RECT_F {
                    left: icon.right + 6.0,
                    top: icon.top,
                    right: card.right - 6.0,
                    bottom: icon.bottom,
                },
                p.glass.text,
            );
            let shot = D2D_RECT_F {
                left: card.left + 8.0,
                top: icon.bottom + 6.0,
                right: card.right - 8.0,
                bottom: card.bottom - 8.0,
            };
            draw_preview_window(p, shot, app == 1 && cfg.preview_media_controls);
        }
    }
}

/// A tiny app window: title bar dots, a sidebar and lines of content, or player buttons.
pub(super) fn draw_preview_window(p: &PageCtx, shot: D2D_RECT_F, player: bool) {
    fill_round(p, shot, 5.0, p.tokens.bg_primary);
    let ink = |a: f32| color_with_alpha(p.tokens.text, a);
    if player {
        let (x, y) = (
            (shot.left + shot.right) * 0.5,
            (shot.top + shot.bottom) * 0.5,
        );
        // Decorative preview: nothing depends on these glyphs.
        let _ = glass_gfx::draw_vec_media_prev(&p.st.surface, x - 24.0, y, 12.0, ink(0.8));
        let _ = glass_gfx::draw_vec_media_pause(&p.st.surface, x, y, 14.0, ink(1.0));
        let _ = glass_gfx::draw_vec_media_next(&p.st.surface, x + 24.0, y, 12.0, ink(0.8));
        return;
    }
    let bar = |left: f32, top: f32, w: f32, a: f32| {
        fill_round(
            p,
            D2D_RECT_F {
                left,
                top,
                right: (left + w).min(shot.right - 6.0),
                bottom: top + 3.0,
            },
            1.5,
            ink(a),
        );
    };
    let w = shot.right - shot.left;
    let split = shot.left + w * 0.30;
    for i in 0..4 {
        let top = shot.top + 9.0 + i as f32 * 10.0;
        if top + 6.0 > shot.bottom {
            break;
        }
        bar(shot.left + 6.0, top, w * 0.18, 0.22);
        bar(split, top, w * [0.58, 0.44, 0.52, 0.30][i], 0.40);
    }
}

/// Three real motions side by side: an icon growing in the Dock, a panel opening from the Top Bar
/// and a window taking a new size.
pub(super) fn draw_animations_live_preview(
    p: &PageCtx,
    controls: &mut Vec<HitControl>,
    stage: D2D_RECT_F,
) {
    if p.is_visible(stage) {
        // The springs may overshoot, which is the point of the preview.
        let spring = |i: usize| p.st.anim_preview_springs[i].value.max(0.0);
        let col_w = (stage.right - stage.left) / 3.0;
        let base = stage.bottom - 30.0;
        let mid = |i: f32| {
            let i = if p.rtl { 2.0 - i } else { i };
            stage.left + col_w * (i + 0.5)
        };

        let cx = mid(0.0);
        let grow = 22.0 + 14.0 * spring(0);
        let dock_w = 22.0 * 2.0 + grow + 12.0 + 16.0;
        let dock = D2D_RECT_F {
            left: cx - dock_w * 0.5,
            top: base - 34.0,
            right: cx + dock_w * 0.5,
            bottom: base,
        };
        preview_glass(p, dock, 10.0);
        let mut x = dock.left + 8.0;
        for (app, size) in [(0, 22.0), (1, grow), (4, 22.0)] {
            let tile = D2D_RECT_F {
                left: x,
                top: base - 6.0 - size,
                right: x + size,
                bottom: base - 6.0,
            };
            preview_app_tile(p, tile, app);
            x += size + 6.0;
        }

        let cx = mid(1.0);
        let strip = D2D_RECT_F {
            left: cx - 62.0,
            top: stage.top + 34.0,
            right: cx + 62.0,
            bottom: stage.top + 48.0,
        };
        preview_glass(p, strip, 5.0);
        let line = |left: f32, y: f32, w: f32| {
            let r = D2D_RECT_F {
                left,
                top: y - 1.5,
                right: left + w,
                bottom: y + 1.5,
            };
            fill_round(p, r, 1.5, color_with_alpha(p.glass.text, 0.55));
        };
        let bar_y = (strip.top + strip.bottom) * 0.5;
        line(strip.left + 7.0, bar_y, 22.0);
        line(cx - 7.0, bar_y, 14.0);
        line(strip.right - 21.0, bar_y, 14.0);
        // As a real panel of the bar: whole from the first frame, with what is inside it.
        let open = spring(1);
        if open > 0.02 {
            let _fade = p.st.surface.push_opacity_layer(open, stage);
            let k = glass_gfx::WINDOW_ENTER_SCALE + (1.0 - glass_gfx::WINDOW_ENTER_SCALE) * open;
            let top = strip.bottom + 5.0 - glass_gfx::POPOVER_ENTER_SLIDE_DIP * (1.0 - open);
            let panel = D2D_RECT_F {
                left: cx - 40.0 * k,
                top,
                right: cx + 40.0 * k,
                bottom: top + (base - strip.bottom - 9.0) * k,
            };
            preview_glass(p, panel, 9.0);
            for (i, w) in [38.0, 28.0, 34.0].into_iter().enumerate() {
                let y = panel.top + (panel.bottom - panel.top) * (i as f32 + 0.5) / 3.0;
                let dot = D2D_RECT_F {
                    left: panel.left + 9.0,
                    top: y - 5.0,
                    right: panel.left + 19.0,
                    bottom: y + 5.0,
                };
                let on = if i == 0 { 1.0 } else { 0.35 };
                fill_round(p, dot, 5.0, color_with_alpha(p.glass.accent, on));
                line(dot.right + 6.0, y, w * k);
            }
        }
        let cx = mid(2.0);
        let k = spring(2);
        let (w, h) = (48.0 + 52.0 * k, 28.0 + 26.0 * k);
        let window = D2D_RECT_F {
            left: cx - w * 0.5,
            top: base - h,
            right: cx + w * 0.5,
            bottom: base,
        };
        draw_preview_window(p, window, false);

        for (i, tab) in [SettingsTab::Dock, SettingsTab::TopBar, SettingsTab::Spaces]
            .into_iter()
            .enumerate()
        {
            let cx = mid(i as f32);
            preview_text(
                p,
                tab.label(p.lang),
                glass_core::T_CAPTION,
                FontWeight::SemiBold,
                TextAlign::Center,
                D2D_RECT_F {
                    left: cx - col_w * 0.5,
                    top: base + 6.0,
                    right: cx + col_w * 0.5,
                    bottom: stage.bottom - 6.0,
                },
                p.glass.text,
            );
        }

        let label = p.lang.t("anim.preview_replay");
        let btn_w = (measure_label_w(p, label) + 22.0).max(64.0);
        let btn = D2D_RECT_F {
            left: stage.right - 10.0 - btn_w,
            top: stage.top + 8.0,
            right: stage.right - 10.0,
            bottom: stage.top + 30.0,
        };
        let hovered = p.is_hovered(btn);
        preview_glass(p, btn, 11.0);
        if hovered {
            fill_round(p, btn, 11.0, p.glass.surface_hover);
        }
        preview_text(
            p,
            label,
            glass_core::T_CAPTION,
            FontWeight::SemiBold,
            TextAlign::Center,
            btn,
            p.glass.text,
        );
        if btn.bottom > p.view_top && btn.top < p.view_bottom {
            controls.push(HitControl {
                rect: p.clip(btn),
                action: ControlAction::ReplayAnimationPreview,
                focusable: true,
            });
        }
    }
}
