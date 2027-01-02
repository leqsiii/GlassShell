//! The Appearance page and its hero preview.

use super::*;

pub(super) fn render_appearance(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    sliders: &mut Vec<SliderTrack>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let bat = &p.st.battery;
    let th = toggle_row_h(p.tokens);
    let sh = slider_row_h(p.tokens);

    section_heading(p, y, p.lang.t("app_cfg.theme_mode"));
    let cur_mode = cfg.theme.resolved_mode();
    let sched_row_h = if cur_mode == ThemeMode::Schedule {
        44.0
    } else {
        0.0
    };
    let swatch_row_h = th;
    let mut g1 = InsetGroup::begin(p, *y, tiles_row_h() + sched_row_h + swatch_row_h + th);
    let items = [
        (p.lang.t("theme.system"), ThemeMode::System),
        (p.lang.t("theme.light"), ThemeMode::Light),
        (p.lang.t("theme.dark"), ThemeMode::Dark),
        (p.lang.t("settings.theme_schedule"), ThemeMode::Schedule),
    ]
    .map(|(label, m)| (label, cur_mode == m, ControlAction::SetThemeMode(m)));
    group_tiles_row(
        &mut g1,
        p,
        y,
        "app.theme_mode",
        &items,
        controls,
        theme_tile,
    );

    if cur_mode == ThemeMode::Schedule {
        let srow = D2D_RECT_F {
            left: p.cx0,
            top: *y,
            right: p.cx1,
            bottom: *y + sched_row_h,
        };
        g1.divider_if_needed(p, *y);
        if p.is_visible(srow) {
            let pad = p.tokens.metrics.card_padding;
            let mid_x = (p.cx0 + p.cx1) * 0.5;
            let stepper = |lbl: &str,
                           hour: u8,
                           x0: f32,
                           x1: f32,
                           dec: ControlAction,
                           inc: ControlAction,
                           ctrls: &mut Vec<HitControl>| {
                let bh = 24.0_f32;
                let bw = 24.0_f32;
                let by = (srow.top + srow.bottom - bh) * 0.5;
                let val_txt = format!("{hour:02}:00");
                let inc_r = D2D_RECT_F {
                    left: x1 - bw,
                    top: by,
                    right: x1,
                    bottom: by + bh,
                };
                let val_r = D2D_RECT_F {
                    left: inc_r.left - 54.0,
                    top: by,
                    right: inc_r.left - 2.0,
                    bottom: by + bh,
                };
                let dec_r = D2D_RECT_F {
                    left: val_r.left - bw - 2.0,
                    top: by,
                    right: val_r.left - 2.0,
                    bottom: by + bh,
                };
                draw_text_line(
                    p.st,
                    lbl,
                    p.tokens.typography.secondary,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    p.rtl,
                    D2D_RECT_F {
                        left: x0,
                        top: by,
                        right: dec_r.left - 6.0,
                        bottom: by + bh,
                    },
                    p.tokens.text_secondary,
                );
                p.st.surface.draw_tabular_line(
                    &val_txt,
                    p.tokens.typography.numeric,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    false,
                    val_r,
                    p.tokens.text,
                );
                for (r, sym, act) in [(dec_r, "−", dec), (inc_r, "+", inc)] {
                    draw_button(
                        &p.st.surface,
                        r,
                        sym,
                        ButtonVariant::Secondary,
                        ControlState {
                            hovered: p.is_hovered(r),
                            pressed: p.is_pressed(r),
                            ..ControlState::normal()
                        },
                        p.tokens,
                        1.0,
                        false,
                    );
                    if r.bottom > p.view_top && r.top < p.view_bottom {
                        ctrls.push(HitControl {
                            rect: p.clip(r),
                            action: act,
                            focusable: true,
                        });
                    }
                }
            };
            stepper(
                p.lang.t("theme.light"),
                cfg.powertools.light_switch_day_hour,
                p.cx0 + pad,
                mid_x - 10.0,
                ControlAction::AdjustScheduleDayHour(-1),
                ControlAction::AdjustScheduleDayHour(1),
                controls,
            );
            stepper(
                p.lang.t("theme.dark"),
                cfg.powertools.light_switch_night_hour,
                mid_x + 10.0,
                p.cx1 - pad,
                ControlAction::AdjustScheduleNightHour(-1),
                ControlAction::AdjustScheduleNightHour(1),
                controls,
            );
        }
        *y += sched_row_h;
    }

    let row = full_row(p, *y, swatch_row_h);
    *y = row.bottom;
    let jumped_acc = p.note_setting_y("app.accent_color", row.top);
    g1.divider_if_needed(p, row.top);
    if p.is_visible(row) {
        g1.draw_row_highlight(p, row, false, jumped_acc, false);
        const STEP: f32 = 30.0;
        const DISC: f32 = 10.0;
        let count = ACCENT_PRESETS.len() + 1;
        let title = p.lang.t("app_cfg.accent_color");
        let slot = draw_settings_row(
            &p.st.surface,
            row,
            title,
            None,
            STEP * count as f32,
            ControlState::normal(),
            p.tokens,
            1.0,
            p.rtl,
        );
        let cy = (row.top + row.bottom) * 0.5;
        let circle = |cx: f32, r: f32| D2D_RECT_F {
            left: cx - r,
            top: cy - r,
            right: cx + r,
            bottom: cy + r,
        };
        let accent = cfg.theme.accent_color;
        let is_preset = |rgba: &[f32; 4]| (0..3).all(|i| (accent[i] - rgba[i]).abs() < 0.03);
        let custom = !ACCENT_PRESETS.iter().any(|preset| is_preset(&preset.rgba));
        for idx in 0..count {
            let vis = if p.rtl { count - 1 - idx } else { idx };
            let cx = slot.left + STEP * (vis as f32 + 0.5);
            let hit = D2D_RECT_F {
                left: cx - STEP * 0.5,
                right: cx + STEP * 0.5,
                ..row
            };
            // The last one is the colour wheel: it opens the colour editor.
            let preset = ACCENT_PRESETS.get(idx);
            let (selected, action) = match preset {
                Some(preset) => (
                    is_preset(&preset.rgba),
                    ControlAction::SetAccentColor(preset.rgba),
                ),
                None => (custom, ControlAction::OpenColorEditor),
            };
            if selected {
                minis::stroke_round(p, circle(cx, 13.0), 13.0, p.tokens.text, 2.0);
            } else if p.is_hovered(hit) {
                minis::stroke_round(p, circle(cx, 13.0), 13.0, p.tokens.border, 1.4);
            }
            match preset {
                Some(preset) => {
                    let [r, g, b, _] = preset.rgba;
                    fill_round(p, circle(cx, DISC), DISC, D2D1_COLOR_F { r, g, b, a: 1.0 });
                }
                None => draw_hue_swatch(p, cx, cy, DISC, custom),
            }
            if p.is_ctrl_focused(controls.len()) {
                let ring = circle(cx, STEP * 0.5);
                draw_focus_ring(&p.st.surface, ring, p.tokens.radii.sm, p.tokens, 1.0);
            }
            push_row(p, hit, action, controls);
        }
    }
    group_toggle_row(
        &mut g1,
        p,
        y,
        "wp.auto_accent",
        p.lang.t("wp.auto_accent"),
        p.lang.t("wp.auto_accent_desc"),
        cfg.wallpaper.auto_accent_from_wallpaper,
        ControlAction::ToggleWallpaperAutoAccent,
        controls,
    );

    g1.end(p, y);

    section_heading(p, y, p.lang.t("tb.style_glass"));
    let mut g2 = InsetGroup::begin(p, *y, th + labeled_seg_row_h(p.tokens) + sh);
    group_toggle_row(
        &mut g2,
        p,
        y,
        "app.blur",
        p.lang.t("app_cfg.blur"),
        p.lang.t("app_cfg.blur_desc"),
        cfg.theme
            .blur_choice(glass_core::PerformanceProfile::current()),
        ControlAction::ToggleBlur,
        controls,
    );
    group_segmented_row(
        &mut g2,
        p,
        y,
        Some("app.glass_preset"),
        Some(p.lang.t("settings.glass_preset")),
        &[
            (
                p.lang.t("app.glass_clear"),
                cfg.theme.glass_preset == GlassPreset::Clear,
                ControlAction::SetGlassPreset(GlassPreset::Clear),
            ),
            (
                p.lang.t("perf.balanced"),
                cfg.theme.glass_preset == GlassPreset::Balanced,
                ControlAction::SetGlassPreset(GlassPreset::Balanced),
            ),
            (
                p.lang.t("app.glass_tinted"),
                cfg.theme.glass_preset == GlassPreset::Tinted,
                ControlAction::SetGlassPreset(GlassPreset::Tinted),
            ),
            (
                p.lang.t("widgets.timer_custom"),
                cfg.theme.glass_preset == GlassPreset::Custom,
                ControlAction::SetGlassPreset(GlassPreset::Custom),
            ),
        ],
        controls,
    );
    group_slider_row(
        &mut g2,
        p,
        y,
        "app.opacity",
        p.lang.t("app_cfg.opacity"),
        p.lang.t("app_cfg.opacity_desc"),
        SliderKind::GlassOpacity,
        cfg,
        bat,
        sliders,
    );
    g2.end(p, y);

    section_heading(p, y, p.lang.t("set.sec_visual"));
    let mut g3 = InsetGroup::begin(p, *y, tiles_row_h() + labeled_seg_row_h(p.tokens) + sh);
    let active_preset = CornerPreset::from_scale(cfg.theme.effective_radius_scale());
    let items = [
        (p.lang.t("app_cfg.corner_sharp"), CornerPreset::Sharp),
        (p.lang.t("app_cfg.corner_balanced"), CornerPreset::Balanced),
        (p.lang.t("app_cfg.corner_macos"), CornerPreset::MacOS),
        (p.lang.t("app_cfg.corner_liquid"), CornerPreset::Liquid),
    ]
    .map(|(label, c)| {
        (
            label,
            active_preset == Some(c),
            ControlAction::SetCornerPreset(c),
        )
    });
    group_tiles_row(
        &mut g3,
        p,
        y,
        "app.corner_preset",
        &items,
        controls,
        corner_tile,
    );
    group_segmented_row(
        &mut g3,
        p,
        y,
        Some("app.density"),
        Some(p.lang.t("app_cfg.density")),
        &[
            (
                p.lang.t("app_cfg.compact"),
                cfg.theme.ui_density == UiDensity::Compact,
                ControlAction::SetUiDensity(UiDensity::Compact),
            ),
            (
                p.lang.t("app_cfg.comfortable"),
                cfg.theme.ui_density == UiDensity::Comfortable,
                ControlAction::SetUiDensity(UiDensity::Comfortable),
            ),
            (
                p.lang.t("app_cfg.spacious"),
                cfg.theme.ui_density == UiDensity::Spacious,
                ControlAction::SetUiDensity(UiDensity::Spacious),
            ),
        ],
        controls,
    );
    group_slider_row(
        &mut g3,
        p,
        y,
        "app.text_scale",
        p.lang.t("app_cfg.text_scale"),
        p.lang.t("app_cfg.text_scale_desc"),
        SliderKind::TextScale,
        cfg,
        bat,
        sliders,
    );
    g3.end(p, y);

    let adv_open = p.st.advanced_geometry_open;
    let adv_h = if adv_open {
        sh * 3.0 + th + labeled_seg_row_h(p.tokens)
    } else {
        0.0
    };
    let mut g5 = InsetGroup::begin(p, *y, th + adv_h);
    // Rarely changed fine-tuning stays folded
    let title = p.lang.t("settings.advanced_geometry");
    let action = ControlAction::ToggleAdvancedGeometry;
    group_disclosure_row(&mut g5, p, y, title, adv_open, action, controls);
    if adv_open {
        group_slider_row(
            &mut g5,
            p,
            y,
            "app.tint_strength",
            p.lang.t("app.tint_strength_title"),
            p.lang.t("app.tint_strength_desc"),
            SliderKind::GlassTintStrength,
            cfg,
            bat,
            sliders,
        );
        group_segmented_row(
            &mut g5,
            p,
            y,
            Some("app.chromatic_edge"),
            Some(p.lang.t("app.chromatic_edge_title")),
            &[
                (
                    p.lang.t("common.off"),
                    cfg.theme.chromatic_edge == ChromaticEdgeMode::Off,
                    ControlAction::SetChromaticEdge(ChromaticEdgeMode::Off),
                ),
                (
                    p.lang.t("media.beat_rim_subtle"),
                    cfg.theme.chromatic_edge == ChromaticEdgeMode::Subtle,
                    ControlAction::SetChromaticEdge(ChromaticEdgeMode::Subtle),
                ),
                (
                    p.lang.t("app.chromatic_prism"),
                    cfg.theme.chromatic_edge == ChromaticEdgeMode::Prism,
                    ControlAction::SetChromaticEdge(ChromaticEdgeMode::Prism),
                ),
            ],
            controls,
        );
        group_slider_row(
            &mut g5,
            p,
            y,
            "app.radius_scale",
            p.lang.t("app_cfg.radius_scale"),
            p.lang.t("app_cfg.radius_scale_desc"),
            SliderKind::RadiusScale,
            cfg,
            bat,
            sliders,
        );
        group_toggle_row(
            &mut g5,
            p,
            y,
            "app.dock_sync_radius",
            p.lang.t("app_cfg.dock_sync_radius"),
            p.lang.t("app_cfg.dock_sync_radius_desc"),
            cfg.theme.dock_sync_radius,
            ControlAction::ToggleDockSyncRadius,
            controls,
        );
        group_slider_row_ex(
            &mut g5,
            p,
            y,
            "app.corner_radius",
            p.lang.t("app_cfg.corner_radius"),
            p.lang.t("app_cfg.corner_radius_desc"),
            SliderKind::DockCornerRadius,
            cfg,
            bat,
            sliders,
            !cfg.theme.dock_sync_radius,
            None,
        );
    }
    g5.end(p, y);
}

pub(super) fn draw_rounded_bitmap(
    st: &SettingsState,
    bmp: &glass_gfx::IconBitmap,
    rect: D2D_RECT_F,
    radius: f32,
) {
    let ctx = &st.surface.d2d_ctx;
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };
    let Ok(geom) = (unsafe { st.surface.d2d_factory.CreateRoundedRectangleGeometry(&rr) }) else {
        unsafe {
            ctx.DrawBitmap(
                &bmp.bitmap,
                Some(&rect),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        }
        return;
    };
    let mut params = D2D1_LAYER_PARAMETERS1 {
        contentBounds: rect,
        geometricMask: std::mem::ManuallyDrop::new(Some(geom.into())),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity: 1.0,
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    {
        struct LayerPop<'a>(&'a windows::Win32::Graphics::Direct2D::ID2D1DeviceContext);
        impl Drop for LayerPop<'_> {
            fn drop(&mut self) {
                unsafe {
                    self.0.PopLayer();
                }
            }
        }
        unsafe {
            ctx.PushLayer(&params, None);
        }
        let _guard = LayerPop(ctx);
        unsafe {
            ctx.DrawBitmap(
                &bmp.bitmap,
                Some(&rect),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        }
    }
    // SAFETY: `PopLayer` has already executed via `_guard` drop above, so releasing the
    // owned `ID2D1Geometry` COM reference cannot leave a dangling mask pointer.
    unsafe {
        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
    }
}

/// "Display 1 (Primary)" in the user's language.
pub(crate) fn wallpaper_monitor_name(
    m: &glass_win_shell::WallpaperMonitorInfo,
    lang: UiLang,
) -> String {
    let name = format!("{} {}", lang.t("monitor.display_n"), m.number);
    if m.is_primary {
        format!("{name} ({})", lang.t("monitor.primary"))
    } else {
        name
    }
}

pub(super) fn draw_wallpaper_hero_preview(
    p: &mut PageCtx,
    controls: &mut Vec<HitControl>,
    y: &mut f32,
) {
    let cfg = &p.st.config;
    let wp = &cfg.wallpaper;
    let w = (p.cx1 - p.cx0).max(260.0);
    let hero_h = (w * 0.40).clamp(188.0, 248.0);
    let hero_r = D2D_RECT_F {
        left: p.cx0,
        top: *y,
        right: p.cx1,
        bottom: *y + hero_h,
    };
    let rad = p.tokens.radii.card.max(16.0);
    let effective_path = if !p.st.wp.selected_path.is_empty() {
        p.st.wp.selected_path.as_str()
    } else if !wp.active_wallpaper.is_empty() {
        wp.active_wallpaper.as_str()
    } else {
        p.st.wp.current_os.wallpaper_path.as_str()
    };

    if p.is_visible(hero_r) {
        let rr = D2D1_ROUNDED_RECT {
            rect: hero_r,
            radiusX: rad,
            radiusY: rad,
        };
        if wp.mode == WallpaperMode::SolidColor {
            let c = wp.solid_color;
            let fill = D2D1_COLOR_F {
                r: c[0] as f32 / 255.0,
                g: c[1] as f32 / 255.0,
                b: c[2] as f32 / 255.0,
                a: 1.0,
            };
            if let Ok(br) = p.st.surface.get_or_create_brush(fill) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(&rr, &br);
                }
            }
        } else if let Some((ref h_path, _hd, _hb, ref bmp)) = p.st.wp.hero_bitmap {
            if h_path.eq_ignore_ascii_case(effective_path) {
                draw_rounded_bitmap(p.st, bmp, hero_r, rad);
            } else if let Some(tbmp) = p.st.wp.thumbs.peek(effective_path) {
                draw_rounded_bitmap(p.st, tbmp, hero_r, rad);
            } else {
                preview_wallpaper(p, hero_r, rad);
            }
        } else if let Some(tbmp) = p.st.wp.thumbs.peek(effective_path) {
            draw_rounded_bitmap(p.st, tbmp, hero_r, rad);
        } else {
            preview_wallpaper(p, hero_r, rad);
        }

        // Subtle live dimming overlay when hero bitmap hasn't re-baked yet.
        let need_live_dim = wp.mode != WallpaperMode::SolidColor
            && wp.dim_pct > 0
            && !p.st.wp.hero_bitmap.as_ref().is_some_and(|(hp, hd, _, _)| {
                hp.eq_ignore_ascii_case(effective_path) && *hd == wp.dim_pct
            });
        if need_live_dim {
            let dim_col = D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: (wp.dim_pct as f32 / 100.0).clamp(0.0, 0.45),
            };
            if let Ok(br) = p.st.surface.get_or_create_brush(dim_col) {
                unsafe {
                    p.st.surface.d2d_ctx.FillRoundedRectangle(&rr, &br);
                }
            }
        }

        let analysis = if wp.mode == WallpaperMode::SolidColor {
            let c = wp.solid_color;
            let lum = glass_core::wcag_relative_luminance([
                c[0] as f32 / 255.0,
                c[1] as f32 / 255.0,
                c[2] as f32 / 255.0,
                1.0,
            ]);
            WallpaperColorAnalysis {
                dominant_accent: c,
                avg_luminance: lum,
                ui_luminance: lum,
            }
        } else {
            p.st.wp
                .thumb_analysis
                .get(effective_path)
                .copied()
                .unwrap_or_default()
        };
        let eff_dim = if wp.mode == WallpaperMode::SolidColor {
            0
        } else {
            wp.dim_pct
        };
        // Popovers follow what is under them, so the preview has to do the same.
        let hero_glass = {
            let gain = 1.0 - eff_dim.min(40) as f32 / 100.0;
            let luma = (analysis.avg_luminance * gain.powf(2.2)).clamp(0.0, 1.0);
            DesignTokens::over_backdrop(
                &cfg.theme,
                Some(glass_core::BackdropLuma {
                    dark: luma,
                    bright: luma,
                }),
            )
        };

        // Miniature Top Bar inside the hero preview
        let bar_h = 22.0;
        let bar_r = D2D_RECT_F {
            left: hero_r.left + 10.0,
            top: hero_r.top + 8.0,
            right: hero_r.right - 10.0,
            bottom: hero_r.top + 8.0 + bar_h,
        };
        let density = ((cfg.theme.glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0);
        let top_bg =
            SurfaceRole::DesktopChrome.base_rgba(hero_glass.dark, cfg.theme.glass_preset, density);
        let tint_s = cfg.theme.effective_glass_tint_strength();
        let blend_tint = |base: [f32; 4]| -> D2D1_COLOR_F {
            let a = cfg.theme.accent_color;
            D2D1_COLOR_F {
                r: base[0] * (1.0 - tint_s) + a[0] * tint_s,
                g: base[1] * (1.0 - tint_s) + a[1] * tint_s,
                b: base[2] * (1.0 - tint_s) + a[2] * tint_s,
                a: base[3],
            }
        };
        let bar_rr = D2D1_ROUNDED_RECT {
            rect: bar_r,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        if let Ok(br) = p.st.surface.get_or_create_brush(blend_tint(top_bg)) {
            unsafe {
                p.st.surface.d2d_ctx.FillRoundedRectangle(&bar_rr, &br);
            }
        }
        draw_specular_rim(&p.st.surface, bar_r, 11.0, &hero_glass, 0.72);
        let clock_r = if p.rtl {
            D2D_RECT_F {
                left: bar_r.left + 10.0,
                top: bar_r.top,
                right: bar_r.left + 84.0,
                bottom: bar_r.bottom,
            }
        } else {
            D2D_RECT_F {
                left: bar_r.right - 84.0,
                top: bar_r.top,
                right: bar_r.right - 10.0,
                bottom: bar_r.bottom,
            }
        };
        p.st.surface.draw_tabular_line(
            "12:45",
            glass_core::T_CAPTION,
            FontWeight::SemiBold,
            if p.rtl {
                TextAlign::Leading
            } else {
                TextAlign::Trailing
            },
            false,
            clock_r,
            hero_glass.text,
        );
        let brand_r = if p.rtl {
            D2D_RECT_F {
                left: bar_r.right - 110.0,
                top: bar_r.top,
                right: bar_r.right - 10.0,
                bottom: bar_r.bottom,
            }
        } else {
            D2D_RECT_F {
                left: bar_r.left + 10.0,
                top: bar_r.top,
                right: bar_r.left + 110.0,
                bottom: bar_r.bottom,
            }
        };
        draw_text_line(
            p.st,
            "GlassShell",
            glass_core::T_CAPTION,
            FontWeight::SemiBold,
            if p.rtl {
                TextAlign::Trailing
            } else {
                TextAlign::Leading
            },
            p.rtl,
            brand_r,
            hero_glass.text,
        );

        // Floating miniature Liquid Glass card reflecting real user theme settings
        let pill_w = 196.0_f32.min(w - 40.0);
        let pill_h = 74.0;
        let pill_x = (hero_r.left + hero_r.right - pill_w) * 0.5;
        let pill_y = (hero_r.top + hero_r.bottom - pill_h) * 0.5 + 4.0;
        let pill_r = D2D_RECT_F {
            left: pill_x,
            top: pill_y,
            right: pill_x + pill_w,
            bottom: pill_y + pill_h,
        };
        let pill_rad = hero_glass.radii.inner(rad, 8.0).clamp(10.0, 20.0);
        let pill_bg = SurfaceRole::FloatingPopover.base_rgba(
            hero_glass.dark,
            cfg.theme.glass_preset,
            density,
        );
        let pill_rr = D2D1_ROUNDED_RECT {
            rect: pill_r,
            radiusX: pill_rad,
            radiusY: pill_rad,
        };
        preview_shadow(p, pill_r, pill_rad);
        if let Ok(br) = p.st.surface.get_or_create_brush(blend_tint(pill_bg)) {
            unsafe {
                p.st.surface.d2d_ctx.FillRoundedRectangle(&pill_rr, &br);
            }
        }
        let rim_strength = match cfg.theme.chromatic_edge {
            ChromaticEdgeMode::Off => 0.45,
            ChromaticEdgeMode::Subtle => 0.90,
            ChromaticEdgeMode::Prism => 1.25,
        };
        draw_specular_rim(&p.st.surface, pill_r, pill_rad, &hero_glass, rim_strength);
        draw_text_line(
            p.st,
            p.lang.t("widgets.clock_theme_glass"),
            glass_core::T_SECONDARY,
            FontWeight::SemiBold,
            TextAlign::Leading,
            p.rtl,
            D2D_RECT_F {
                left: pill_r.left + 14.0,
                top: pill_r.top + 14.0,
                right: pill_r.right - 64.0,
                bottom: pill_r.top + 34.0,
            },
            hero_glass.text,
        );
        p.st.surface.draw_tabular_line(
            &format!("{:.0}%", cfg.theme.glass_opacity * 100.0),
            glass_core::T_CAPTION,
            FontWeight::Regular,
            TextAlign::Leading,
            false,
            D2D_RECT_F {
                left: pill_r.left + 14.0,
                top: pill_r.top + 36.0,
                right: pill_r.right - 64.0,
                bottom: pill_r.top + 56.0,
            },
            hero_glass.text_secondary,
        );
        let toggle_slot = D2D_RECT_F {
            left: pill_r.right - 56.0,
            top: pill_r.top + 25.0,
            right: pill_r.right - 12.0,
            bottom: pill_r.top + 49.0,
        };
        draw_toggle(
            &p.st.surface,
            toggle_slot,
            1.0,
            ControlState::normal(),
            &hero_glass,
            1.0,
        );

        // Bottom-left Readability Pill computed from wallpaper luminance
        let readability = evaluate_readability(analysis, p.tokens.dark, eff_dim);
        let (badge_txt, badge_tone) = match readability {
            WallpaperReadability::HighContrast => (
                format!("✓ {}", p.lang.t("wp.readability_high")),
                SemanticBadgeTone::Success,
            ),
            WallpaperReadability::BrightConsiderDim => (
                p.lang.t("wp.readability_bright").to_string(),
                SemanticBadgeTone::Amber,
            ),
            WallpaperReadability::DarkConsiderLight => (
                p.lang.t("wp.readability_dark").to_string(),
                SemanticBadgeTone::Accent,
            ),
        };
        let pill_badge_w =
            p.st.cached_font(
                p.tokens.typography.badge,
                FontWeight::SemiBold,
                TextAlign::Center,
                p.rtl,
            )
            .map(|f| p.st.surface.measure_text_width(&badge_txt, &f) + 26.0)
            .unwrap_or(140.0)
            .clamp(108.0, (w - 28.0).max(120.0));
        let badge_r = if p.rtl {
            D2D_RECT_F {
                left: hero_r.right - 12.0 - pill_badge_w,
                top: hero_r.bottom - 32.0,
                right: hero_r.right - 12.0,
                bottom: hero_r.bottom - 10.0,
            }
        } else {
            D2D_RECT_F {
                left: hero_r.left + 12.0,
                top: hero_r.bottom - 32.0,
                right: hero_r.left + 12.0 + pill_badge_w,
                bottom: hero_r.bottom - 10.0,
            }
        };
        let badge_bg = if p.tokens.dark {
            D2D1_COLOR_F {
                r: 0.08,
                g: 0.08,
                b: 0.10,
                a: 0.86,
            }
        } else {
            D2D1_COLOR_F {
                r: 0.96,
                g: 0.97,
                b: 0.98,
                a: 0.94,
            }
        };
        let brr = D2D1_ROUNDED_RECT {
            rect: badge_r,
            radiusX: 11.0,
            radiusY: 11.0,
        };
        if let Ok(br) = p.st.surface.get_or_create_brush(badge_bg) {
            unsafe {
                p.st.surface.d2d_ctx.FillRoundedRectangle(&brr, &br);
            }
        }
        draw_semantic_badge(&p.st.surface, badge_r, &badge_txt, badge_tone, p.tokens);
        draw_specular_rim(&p.st.surface, badge_r, 11.0, p.tokens, 0.65);
        draw_specular_rim(&p.st.surface, hero_r, rad, p.tokens, 1.0);
    }
    *y += hero_h + 12.0;

    // Action row. A chosen picture is applied by the Apply Changes bar.
    let btn_h = 32.0;
    let has_prev = !wp.previous_windows_wallpaper.trim().is_empty()
        || wp.previous_windows_solid_color.is_some();
    let btns: [(&str, ButtonVariant, bool, ControlAction); 3] = [
        (
            p.lang.t("wp.extract_accent"),
            ButtonVariant::Secondary,
            wp.mode != WallpaperMode::SolidColor && !effective_path.is_empty(),
            ControlAction::ExtractWallpaperAccent,
        ),
        (
            p.lang.t("wp.restore_prev"),
            ButtonVariant::Secondary,
            has_prev && !p.st.wp.busy,
            ControlAction::RestorePreviousWallpaper,
        ),
        (
            p.lang.t("wp.import_images"),
            ButtonVariant::Secondary,
            !p.st.wp.busy,
            ControlAction::ImportWallpaperImages,
        ),
    ];
    let gap = 8.0;
    let start = if p.rtl { p.cx1 } else { p.cx0 };
    let mut x = start;
    for (label, variant, enabled, action) in btns {
        let bw = button_w(p, label).max(84.0);
        let over = if p.rtl {
            x - bw < p.cx0
        } else {
            x + bw > p.cx1
        };
        if over && x != start {
            x = start;
            *y += btn_h + gap;
        }
        let r = if p.rtl {
            let rr = D2D_RECT_F {
                left: x - bw,
                top: *y,
                right: x,
                bottom: *y + btn_h,
            };
            x = rr.left - gap;
            rr
        } else {
            let rr = D2D_RECT_F {
                left: x,
                top: *y,
                right: x + bw,
                bottom: *y + btn_h,
            };
            x = rr.right + gap;
            rr
        };
        if p.is_visible(r) {
            draw_button(
                &p.st.surface,
                r,
                label,
                variant,
                ControlState {
                    hovered: enabled && p.is_hovered(r),
                    pressed: enabled && p.is_pressed(r),
                    focused: enabled && p.is_ctrl_focused(controls.len()),
                    disabled: !enabled,
                },
                p.tokens,
                1.0,
                p.rtl,
            );
            if enabled && r.bottom > p.view_top && r.top < p.view_bottom {
                controls.push(HitControl {
                    rect: p.clip(r),
                    action,
                    focusable: true,
                });
            }
        }
    }
    *y += btn_h + p.tokens.space.md;
}
