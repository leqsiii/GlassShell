//! Edit mode of the Top Bar: chips, drag and saving.

use super::*;

impl TopBarState {
    /// Settings edits the main bar's modules; another screen's bar is edited in place.
    pub(super) fn edit_modules(&mut self) {
        if self.extra.is_some() {
            self.enter_edit_mode();
        } else {
            (self.callback)(TopBarAction::OpenTopBarSettings);
        }
    }

    pub(super) fn enter_edit_mode(&mut self) {
        if !self.config.topbar.enabled {
            return;
        }
        dismiss_active_modal();
        hide_tray_tooltip();
        if self.edit_mode {
            unsafe {
                let _ = SetForegroundWindow(self.bar_hwnd);
                let _ = SetFocus(self.bar_hwnd);
            }
            self.render();
            return;
        }
        self.edit_mode = true;
        if glass_gfx::global_motion().enabled {
            self.edit_reveal.snap(0.0);
            self.edit_reveal.set_target(1.0);
            self.mark_animating();
        } else {
            self.edit_reveal.snap(1.0);
        }
        self.edit_drag = None;
        self.edit_hover_target = EditHoverTarget::None;
        self.edit_capsule_shifts.clear();
        self.hovered_zone_bounds = None;
        self.hovered_zone_kind = None;
        self.pressed_zone_bounds = None;
        self.pressed_zone_kind = None;
        self.active_zone_rect = None;
        self.active_zone_kind = None;
        if self.notch.is_open_or_pending() || self.notch.last_applied_rgn.is_some() {
            let bar_h_px = dip_to_px(self.height_dip, self.dpi).max(20);
            self.notch.snap_collapsed();
            if let Some(ref mut nb) = self.notch_blur {
                nb.set_visible(false);
            }
            self.notch
                .sync_window_rgn(self.bar_hwnd, self.screen_w_px, bar_h_px, self.dpi, false);
        }
        self.last_notch_win_h_px = 0;
        self.sync_audio_viz();

        let win_h_px = dip_to_px(self.effective_bar_window_height_dip(), self.dpi).max(20);
        let screen_w = self.screen_w_px.max(320);
        let y_px = dip_to_px(self.slide_y.value, self.dpi);
        let _ = self
            .surface
            .resize(screen_w as u32, win_h_px as u32, self.dpi);
        unsafe {
            let ex = GetWindowLongPtrW(self.bar_hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                self.bar_hwnd,
                GWL_EXSTYLE,
                ex & !(WS_EX_NOACTIVATE.0 as isize),
            );
            let _ = SetWindowPos(
                self.bar_hwnd,
                HWND_TOPMOST,
                self.monitor_rect.left,
                self.monitor_rect.top + y_px,
                screen_w,
                win_h_px,
                SWP_SHOWWINDOW,
            );
            let _ = SetForegroundWindow(self.bar_hwnd);
            let _ = SetFocus(self.bar_hwnd);
        }
        if self.backdrop_visible {
            self.resync_backdrop_rect();
        }
        self.render();
    }

    pub(super) fn exit_edit_mode(&mut self) {
        if !self.edit_mode {
            return;
        }
        self.edit_mode = false;
        self.edit_drag = None;
        self.edit_hover_target = EditHoverTarget::None;
        self.edit_capsule_shifts.clear();
        self.edit_capsules.clear();
        self.edit_shelf_capsules.clear();
        self.edit_done_rect = None;
        self.edit_reset_rect = None;

        let bar_h_px = dip_to_px(self.height_dip, self.dpi).max(20);
        let screen_w = self.screen_w_px.max(320);
        let y_px = dip_to_px(self.slide_y.value, self.dpi);
        let _ = self
            .surface
            .resize(screen_w as u32, bar_h_px as u32, self.dpi);
        unsafe {
            let ex = GetWindowLongPtrW(self.bar_hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                self.bar_hwnd,
                GWL_EXSTYLE,
                ex | (WS_EX_NOACTIVATE.0 as isize),
            );
            let _ = SetWindowPos(
                self.bar_hwnd,
                HWND_TOPMOST,
                self.monitor_rect.left,
                self.monitor_rect.top + y_px,
                screen_w,
                bar_h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        if self.backdrop_visible {
            self.resync_backdrop_rect();
        }
        self.commit_edit_modules_live();
        self.render();
    }

    pub(super) fn commit_edit_modules_live(&mut self) {
        // Another screen's layout is its own: the shared settings stay as they are.
        if self.extra.is_some() {
            if let Err(e) = self.modules_cfg.save_for_screen(self.screen_index()) {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "topbar",
                    &format!("Screen layout not saved: {e}"),
                );
            }
            return;
        }
        self.config.topbar.clock_centered = self.modules_cfg.is_clock_centered();
        self.config.topbar.show_system_tray =
            self.modules_cfg.mode_of(TopBarModuleId::SystemTray) != ModuleVisibility::Hidden;
        self.config.media.show_in_topbar =
            self.modules_cfg.mode_of(TopBarModuleId::MediaPlayer) != ModuleVisibility::Hidden;
        let _ = self.modules_cfg.save_for_screen(self.screen_index());
        let _ = self.config.save();
        let cfg = self.config.clone();
        (self.callback)(TopBarAction::ConfigChanged(cfg));
    }

    pub(super) fn reset_edit_modules(&mut self) {
        self.modules_cfg = TopBarModulesConfig::default_minimal();
        self.config.topbar.clock_centered = false;
        self.edit_capsule_shifts.clear();
        self.commit_edit_modules_live();
        self.render();
    }

    pub(super) fn update_edit_neighbor_shifts(&mut self) {
        let motion = glass_gfx::global_motion();
        let targets: HashMap<TopBarModuleId, f32> = if let Some(ref drag) = self.edit_drag {
            if drag.active {
                if let Some(dtgt) = drag.drop_target {
                    compute_neighbor_shift_targets(
                        &self.edit_capsules,
                        drag.id,
                        dtgt,
                        drag.capsule_w.clamp(22.0, 46.0),
                    )
                } else {
                    HashMap::new()
                }
            } else {
                HashMap::new()
            }
        } else {
            HashMap::new()
        };

        let mut any_moving = false;
        for (id, _, _) in &self.edit_capsules {
            let tgt = targets.get(id).copied().unwrap_or(0.0);
            let sp = self
                .edit_capsule_shifts
                .entry(*id)
                .or_insert_with(|| Spring::new(0.0, EDIT_SHIFT_SPRING_CFG));
            sp.set_target(tgt);
            if !motion.enabled {
                sp.snap(tgt);
            } else if (sp.value - tgt).abs() > 0.08 || sp.velocity.abs() > 0.08 {
                any_moving = true;
            }
        }
        if any_moving {
            self.mark_animating();
        }
    }

    pub(super) fn module_edit_label(&self, id: TopBarModuleId) -> String {
        match id {
            TopBarModuleId::Logo => "GlassShell".to_string(),
            TopBarModuleId::ActiveApp => self.lang.t("mod.active_app").to_string(),
            TopBarModuleId::Clock => self.telemetry.clock_str.clone(),
            TopBarModuleId::KeyboardLayout => self.telemetry.layout_code.clone(),
            _ => self.lang.t(id.i18n_key()).to_string(),
        }
    }

    pub(super) fn draw_edit_module_glyph(
        &self,
        id: TopBarModuleId,
        cx: f32,
        cy: f32,
        sz: f32,
        color: D2D1_COLOR_F,
    ) {
        match id {
            TopBarModuleId::Logo => {
                let _ = draw_vec_glass_emblem(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::SystemTray => {
                let _ = glass_gfx::draw_vec_shelf_tray(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Battery => {
                let _ = glass_gfx::draw_vec_battery_glyph(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Wifi => {
                let _ = draw_vec_wifi(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Bluetooth => {
                let _ = draw_vec_bluetooth_ex(&self.surface, cx, cy, sz, color, true);
            }
            TopBarModuleId::Volume => {
                let _ = draw_vec_speaker(&self.surface, cx, cy, sz, color, false);
            }
            TopBarModuleId::ControlCenter => {
                let _ = draw_vec_control_center(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Search => {
                let _ = draw_vec_search(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Display => {
                let _ = draw_vec_display(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Microphone => {
                let _ = draw_vec_mic(&self.surface, cx, cy, sz, color, false);
            }
            TopBarModuleId::KeepAwake => {
                let _ = draw_vec_coffee(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::MediaPlayer => {
                let _ = draw_vec_music_note(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::AudioEqualizer => {
                draw_topbar_eq_bars(
                    &self.surface,
                    cx,
                    cy,
                    sz.min(11.0),
                    0.8,
                    [0.45, 0.92, 0.62, 0.80],
                    true,
                    true,
                    0.0,
                    color,
                );
            }
            TopBarModuleId::Weather => {
                draw_weather_icon(
                    &self.surface,
                    glass_win_shell::WeatherIconKind::PartlyCloudy,
                    cx,
                    cy,
                    sz,
                    color,
                );
            }
            _ => {}
        }
    }

    pub(super) fn edit_module_has_glyph(id: TopBarModuleId) -> bool {
        !matches!(
            id,
            TopBarModuleId::ActiveApp | TopBarModuleId::KeyboardLayout | TopBarModuleId::Clock
        )
    }

    pub(super) fn edit_chip_width(
        &self,
        id: TopBarModuleId,
        s: f32,
        compact: bool,
        font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    ) -> f32 {
        let glyph = Self::edit_module_has_glyph(id);
        if compact && glyph {
            return 30.0 * s;
        }
        let dot = if self.modules_cfg.mode_of(id) == ModuleVisibility::Contextual {
            9.0 * s
        } else {
            0.0
        };
        let icon = if glyph { 18.0 * s } else { 0.0 };
        self.surface
            .measure_text_width(&self.module_edit_label(id), font)
            .min(120.0 * s)
            + 20.0 * s
            + icon
            + dot
    }

    /// Chip widths for one row. A row that would overflow drops labels to icons, then narrows.
    pub(super) fn fit_edit_chips(
        &self,
        ids: &[TopBarModuleId],
        s: f32,
        avail: f32,
        gap: f32,
        font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    ) -> (Vec<f32>, bool) {
        let gaps = gap * ids.len().saturating_sub(1) as f32;
        let measure = |compact: bool| -> Vec<f32> {
            ids.iter()
                .map(|id| self.edit_chip_width(*id, s, compact, font))
                .collect()
        };
        let full = measure(false);
        if full.iter().sum::<f32>() + gaps <= avail {
            return (full, false);
        }
        let mut small = measure(true);
        let room = (avail - gaps).max(1.0);
        // The app name gives way first, then everything narrows evenly.
        let excess = small.iter().sum::<f32>() - room;
        if excess > 0.0 {
            if let Some(i) = ids.iter().position(|id| *id == TopBarModuleId::ActiveApp) {
                small[i] = (small[i] - excess).max(44.0 * s);
            }
        }
        let total: f32 = small.iter().sum();
        if total > room {
            for w in &mut small {
                *w *= room / total;
            }
        }
        (small, true)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_edit_chip(
        &self,
        id: TopBarModuleId,
        rect: D2D_RECT_F,
        s: f32,
        compact: bool,
        hovered: bool,
        ink: f32,
        font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
        tokens: &DesignTokens,
    ) {
        let radius = (rect.bottom - rect.top) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let fill = if hovered {
            tokens.surface_hover
        } else {
            tokens.surface_idle
        };
        let text_c = color_with_alpha(tokens.text, ink);
        let (Ok(fill_b), Ok(text_b)) = (
            self.surface.get_or_create_brush(fill),
            self.surface.get_or_create_brush(text_c),
        ) else {
            return;
        };
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            let ctx = &self.surface.d2d_ctx;
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            ctx.FillRoundedRectangle(&rr, &fill_b);
            if tokens.effects.high_contrast {
                ctx.DrawRoundedRectangle(&rr, &text_b, if hovered { 2.0 } else { 1.0 }, None);
            }
            glass_gfx::draw_glass_sheen(&self.surface, rect, radius, tokens, false, 0.7);

            let glyph = Self::edit_module_has_glyph(id);
            if glyph {
                let gx = if compact {
                    (rect.left + rect.right) * 0.5
                } else {
                    rect.left + 16.0 * s
                };
                self.draw_edit_module_glyph(id, gx, cy, 13.0 * s, text_c);
                if compact {
                    return;
                }
            }
            let mut right = rect.right - 8.0 * s;
            if self.modules_cfg.mode_of(id) == ModuleVisibility::Contextual {
                if let Ok(dot_b) = self.surface.get_or_create_brush(tokens.accent) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: rect.right - 10.0 * s,
                                y: cy,
                            },
                            radiusX: 2.0 * s,
                            radiusY: 2.0 * s,
                        },
                        &dot_b,
                    );
                }
                right -= 8.0 * s;
            }
            let label: Vec<u16> = self.module_edit_label(id).encode_utf16().collect();
            ctx.DrawText(
                &label,
                font,
                &D2D_RECT_F {
                    left: rect.left + if glyph { 27.0 * s } else { 10.0 * s },
                    top: rect.top,
                    right,
                    bottom: rect.bottom,
                },
                &text_b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    pub(super) fn render_edit_mode(&mut self) {
        if self.bar_window_hidden || !self.config.topbar.enabled {
            return;
        }
        self.sync_backdrop_visibility();

        let h = self.height_dip;
        let total_h = self.effective_bar_window_height_dip();
        let w = self.width_dip;
        let s = (h / 28.0).clamp(0.84, 1.75);
        let rtl = self.lang.is_rtl();
        // The editor is opaque, like Settings, whatever the glass of the bar is.
        let tokens = DesignTokens::solid_window(&self.config.theme);
        let hc = tokens.effects.high_contrast;
        let accent_c = color_with_alpha(tokens.accent, 0.96);
        let muted_c = tokens.text_secondary;
        let bg_c = if hc { tokens.bg_primary } else { tokens.bg };
        let zone_bg_c = color_with_alpha(tokens.text, if hc { 0.12 } else { 0.05 });
        let ts = tokens.text_scale.clamp(0.88, 1.20);
        let scale_q = (s * 100.0).round() as u16;
        let ts_q = (ts * 100.0).round() as u16;
        let gfx_gen = self.surface.generation();

        let need_fonts = self
            .cached_fonts
            .as_ref()
            .map(|f| f.gfx_gen != gfx_gen || f.scale_q != scale_q || f.ts_q != ts_q || f.rtl != rtl)
            .unwrap_or(true);
        if need_fonts {
            if let (Ok(bold), Ok(reg), Ok(menu_center), Ok(clock_center), Ok(badge), Ok(media)) = (
                self.surface.create_font_ex(
                    glass_core::T_BODY * s * ts,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_BODY * s * ts,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_BODY * s * ts,
                    FontWeight::Medium,
                    TextAlign::Center,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_BODY * s * ts,
                    FontWeight::Medium,
                    TextAlign::Center,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_CAPTION * s * ts,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_SECONDARY * s * ts,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    rtl,
                ),
            ) {
                self.cached_fonts = Some(CachedBarFonts {
                    gfx_gen,
                    scale_q,
                    ts_q,
                    rtl,
                    bold,
                    reg,
                    menu_center,
                    clock_center,
                    badge,
                    media,
                });
            }
        }
        let Some(ref cf) = self.cached_fonts else {
            return;
        };
        let font_chip = cf.media.clone();
        let font_zone = cf.badge.clone();

        self.zones.clear();
        self.edit_capsules.clear();
        self.edit_shelf_capsules.clear();

        let zone_rects =
            compute_edit_zone_rects(8.0 * s, w - 8.0 * s, 2.0 * s, h - 2.0 * s, 8.0 * s, rtl);
        self.edit_zone_rects = zone_rects;

        let active_drag = self.edit_drag.as_ref().filter(|d| d.active).cloned();

        let frame = self.surface.begin_frame_guard();
        unsafe {
            let ctx = &self.surface.d2d_ctx;
            let Ok(bg_b) = self.surface.get_or_create_brush(bg_c) else {
                return;
            };
            let Ok(muted_b) = self.surface.get_or_create_brush(muted_c) else {
                return;
            };
            let Ok(accent_b) = self.surface.get_or_create_brush(accent_c) else {
                return;
            };
            let Ok(zone_bg_b) = self.surface.get_or_create_brush(zone_bg_c) else {
                return;
            };
            let Ok(zone_active_b) = self
                .surface
                .get_or_create_brush(color_with_alpha(tokens.accent, 0.22))
            else {
                return;
            };

            // 1. TopBar high-contrast frosted edit scrim `[0..h]` (ignores bright adaptive app hues)
            let bar_rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w,
                bottom: h,
            };
            ctx.FillRectangle(&bar_rect, &bg_b);
            // 2. Three frameless wells (Left | Center | Right); the one under a drag tints.
            for (zone, zr) in zone_rects.iter() {
                let is_drop_zone = active_drag
                    .as_ref()
                    .and_then(|d| d.drop_target)
                    .map(|dt| dt.zone == *zone)
                    .unwrap_or(false);
                let well_r = (zr.bottom - zr.top) * 0.5;
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: *zr,
                        radiusX: well_r,
                        radiusY: well_r,
                    },
                    if is_drop_zone {
                        &zone_active_b
                    } else {
                        &zone_bg_b
                    },
                );

                let zone_mods: Vec<TopBarModuleId> = self
                    .modules_cfg
                    .zone_ordered(*zone)
                    .into_iter()
                    .filter(|id| self.modules_cfg.mode_of(*id) != ModuleVisibility::Hidden)
                    .collect();

                if zone_mods.is_empty() {
                    let zlbl: Vec<u16> = self.lang.t(zone.i18n_key()).encode_utf16().collect();
                    ctx.DrawText(
                        &zlbl,
                        &font_zone,
                        zr,
                        &muted_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                    continue;
                }

                let cap_gap = 4.0 * s;
                let pad = 2.0 * s;
                let avail_w = (zr.right - zr.left - pad * 2.0).max(20.0);
                let (widths, compact) =
                    self.fit_edit_chips(&zone_mods, s, avail_w, cap_gap, &font_chip);
                let total: f32 =
                    widths.iter().sum::<f32>() + cap_gap * widths.len().saturating_sub(1) as f32;
                let mut cx = match *zone {
                    TopBarZone::Left => zr.left + pad,
                    TopBarZone::Center => (zr.left + zr.right - total) * 0.5,
                    TopBarZone::Right => (zr.right - pad - total).max(zr.left + pad),
                };

                for (id, cw) in zone_mods.iter().zip(widths) {
                    let base_rect = D2D_RECT_F {
                        left: cx,
                        top: zr.top + pad,
                        right: cx + cw,
                        bottom: zr.bottom - pad,
                    };
                    self.edit_capsules.push((*id, *zone, base_rect));
                    cx += cw + cap_gap;

                    // The lifted capsule leaves an empty slot behind.
                    if active_drag.as_ref().map(|d| d.id == *id).unwrap_or(false) {
                        continue;
                    }

                    let shift_x = self
                        .edit_capsule_shifts
                        .get(id)
                        .map(|sp| sp.value)
                        .unwrap_or(0.0);
                    let left = (base_rect.left + shift_x)
                        .clamp(zr.left + pad, (zr.right - cw - pad).max(zr.left + pad));
                    self.draw_edit_chip(
                        *id,
                        D2D_RECT_F {
                            left,
                            right: left + cw,
                            ..base_rect
                        },
                        s,
                        compact,
                        self.edit_hover_target == EditHoverTarget::BarModule(*id),
                        1.0,
                        &font_chip,
                        &tokens,
                    );
                }
            }

            // 3. Crisp glowing insertion indicator bar while dragging
            if let Some(ref drag) = active_drag {
                if let Some(dtgt) = drag.drop_target {
                    let ix = dtgt.indicator_x_dip.clamp(6.0, w - 6.0);
                    let ins_r = D2D_RECT_F {
                        left: ix - 1.4 * s,
                        top: 3.5 * s,
                        right: ix + 1.4 * s,
                        bottom: h - 3.5 * s,
                    };
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: ins_r,
                            radiusX: 1.4 * s,
                            radiusY: 1.4 * s,
                        },
                        &accent_b,
                    );
                }
            }

            // 4. Shelf under the bar: hidden modules (or one line of help), Reset and Done.
            let reveal = self.edit_reveal.value.clamp(0.0, 1.0);
            let shelf_w = (w - 28.0).clamp(360.0, 1020.0);
            let shelf_l = (w - shelf_w) * 0.5;
            let lift = (1.0 - reveal) * -10.0;
            let shelf_r = D2D_RECT_F {
                left: shelf_l,
                top: h + 4.0 + lift,
                right: shelf_l + shelf_w,
                bottom: total_h - 6.0 + lift,
            };
            let shelf_radius = (shelf_r.bottom - shelf_r.top) * 0.5;
            let _reveal_layer = (reveal < 0.999).then(|| {
                self.surface.push_opacity_layer(
                    reveal,
                    D2D_RECT_F {
                        left: 0.0,
                        top: h,
                        right: w,
                        bottom: total_h,
                    },
                )
            });
            if let Ok(shelf_b) = self.surface.get_or_create_brush(bg_c) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: shelf_r,
                        radiusX: shelf_radius,
                        radiusY: shelf_radius,
                    },
                    &shelf_b,
                );
            }
            if let Ok(edge) = self.surface.get_or_create_brush(tokens.hairline_divider) {
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: shelf_r,
                        radiusX: shelf_radius,
                        radiusY: shelf_radius,
                    },
                    &edge,
                    1.0,
                    None,
                );
            }

            let done_lbl = self.lang.t("topbar.edit_done");
            let reset_lbl = self.lang.t("topbar.edit_reset");
            let btn_w = |lbl: &str| {
                (self.surface.measure_text_width(lbl, &font_chip) + 32.0).clamp(72.0, 140.0)
            };
            let (done_w, reset_w) = (btn_w(done_lbl), btn_w(reset_lbl));
            let btn_h = 28.0;
            let btn_top = (shelf_r.top + shelf_r.bottom - btn_h) * 0.5;
            let btn_rect = |left: f32, width: f32| D2D_RECT_F {
                left,
                top: btn_top,
                right: left + width,
                bottom: btn_top + btn_h,
            };
            let (done_rect, reset_rect, content_left, content_right) = if rtl {
                let dr = btn_rect(shelf_r.left + 7.0, done_w);
                let rr = btn_rect(dr.right + 6.0, reset_w);
                (dr, rr, rr.right + 12.0, shelf_r.right - 7.0)
            } else {
                let dr = btn_rect(shelf_r.right - 7.0 - done_w, done_w);
                let rr = btn_rect(dr.left - 6.0 - reset_w, reset_w);
                (dr, rr, shelf_r.left + 7.0, rr.left - 12.0)
            };
            self.edit_done_rect = Some(done_rect);
            self.edit_reset_rect = Some(reset_rect);
            for (rect, lbl, variant, target) in [
                (
                    reset_rect,
                    reset_lbl,
                    glass_gfx::ButtonVariant::Secondary,
                    EditHoverTarget::Reset,
                ),
                (
                    done_rect,
                    done_lbl,
                    glass_gfx::ButtonVariant::Primary,
                    EditHoverTarget::Done,
                ),
            ] {
                glass_gfx::draw_button(
                    &self.surface,
                    rect,
                    lbl,
                    variant,
                    glass_gfx::ControlState {
                        hovered: self.edit_hover_target == target,
                        ..glass_gfx::ControlState::normal()
                    },
                    &tokens,
                    1.0,
                    rtl,
                );
            }

            let hidden_mods: Vec<TopBarModuleId> = self
                .modules_cfg
                .modules
                .iter()
                .filter(|m| m.mode == ModuleVisibility::Hidden)
                .filter_map(|m| TopBarModuleId::from_str(&m.id))
                .collect();

            if hidden_mods.is_empty() {
                let hint_w: Vec<u16> = self.lang.t("topbar.edit_hint").encode_utf16().collect();
                ctx.DrawText(
                    &hint_w,
                    &font_chip,
                    &D2D_RECT_F {
                        left: content_left + 10.0,
                        top: shelf_r.top,
                        right: content_right - 10.0,
                        bottom: shelf_r.bottom,
                    },
                    &muted_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            } else {
                // Every hidden module stays reachable: chips shrink instead of falling off the end.
                let gap = 4.0;
                let (widths, compact) = self.fit_edit_chips(
                    &hidden_mods,
                    s,
                    content_right - content_left,
                    gap,
                    &font_chip,
                );
                let mut sx = content_left;
                for (id, cw) in hidden_mods.into_iter().zip(widths) {
                    let cr = btn_rect(sx, cw);
                    self.edit_shelf_capsules.push((id, cr));
                    let hov = self.edit_hover_target == EditHoverTarget::ShelfModule(id);
                    let dragged = active_drag.as_ref().map(|d| d.id == id).unwrap_or(false);
                    if !dragged {
                        self.draw_edit_chip(
                            id,
                            cr,
                            s,
                            compact,
                            hov,
                            if hov { 1.0 } else { 0.72 },
                            &font_chip,
                            &tokens,
                        );
                    }
                    sx += cw + gap;
                }
            }
            drop(_reveal_layer);

            // 5. Floating lifted "ghost" capsule under cursor while dragging
            if let Some(ref drag) = active_drag {
                let gw = drag.capsule_w.max(28.0);
                let gh = (h - 6.0 * s).clamp(22.0, 32.0);
                let gl = (drag.cur_x_dip - drag.grab_offset_x).clamp(4.0, (w - gw - 4.0).max(4.0));
                let gt = (drag.cur_y_dip - gh * 0.5).clamp(2.0, total_h - gh - 2.0);
                let ghost_r = D2D_RECT_F {
                    left: gl,
                    top: gt,
                    right: gl + gw,
                    bottom: gt + gh,
                };
                if let Ok(gb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                    a: 1.0,
                    ..tokens.bg_primary
                }) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: ghost_r,
                            radiusX: gh * 0.5,
                            radiusY: gh * 0.5,
                        },
                        &gb,
                    );
                }
                let compact = gw + 0.5 < self.edit_chip_width(drag.id, s, false, &font_chip);
                self.draw_edit_chip(drag.id, ghost_r, s, compact, true, 1.0, &font_chip, &tokens);
            }
        }

        if let Some(ref ak) = self.active_zone_kind {
            if !ak.uses_inline_capsule_state() {
                if let Some((nl, nr)) = resolve_active_zone_bounds_for_zones(Some(ak), &self.zones)
                {
                    let changed = self
                        .active_zone_rect
                        .map(|(ol, or)| (ol - nl).abs() > 0.5 || (or - nr).abs() > 0.5)
                        .unwrap_or(true);
                    if changed {
                        self.active_zone_rect = Some((nl, nr));
                        unsafe {
                            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(
                                self.bar_hwnd,
                                None,
                                false,
                            );
                        }
                    }
                }
            }
        }

        if let Err(e) = frame.finish_immediate(&self.surface) {
            if self
                .surface
                .recover_after_error(self.bar_hwnd, e.code().0)
                .unwrap_or(false)
            {
                self.tray_icon_cache.clear();
                self.cached_fonts = None;
            }
        }
    }
}
