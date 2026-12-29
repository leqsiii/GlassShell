//! Microphone flyout: drawing and clicks.

use super::*;

impl FlyoutState {
    /// Draws the panel. `false` leaves the frame unpresented.
    pub(super) unsafe fn render_microphone(&self, paint: &PanelPaint) -> bool {
        let FlyoutKind::Microphone {
            volume,
            muted,
            devices,
            mic_usage,
            loading,
        } = &self.kind
        else {
            return true;
        };
        let PanelPaint {
            ctx,
            tokens,
            dark,
            a,
            text_c,
            vec_white,
            text_b,
            sub_b,
            idle_b,
            well_b,
            hover_b,
            accent_b,
            danger_b,
            font_hdr,
            font_reg,
            font_sm,
            draw_text,
            draw_sep,
            ..
        } = *paint;
        draw_text(
            self.lang.t("mod.microphone"),
            font_hdr,
            D2D_RECT_F {
                left: 16.0,
                top: 11.0,
                right: self.width - 54.0,
                bottom: 36.0,
            },
            text_b,
        );
        let mute_r = D2D_RECT_F {
            left: self.width - 46.0,
            top: 10.0,
            right: self.width - 16.0,
            bottom: 36.0,
        };
        let mcx = (mute_r.left + mute_r.right) * 0.5;
        let mcy = (mute_r.top + mute_r.bottom) * 0.5;
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: mcx, y: mcy },
                radiusX: 12.5,
                radiusY: 12.5,
            },
            if *muted { danger_b } else { well_b },
        );
        draw_frost_edge(
            &self.surface,
            D2D_RECT_F {
                left: mcx - 12.5,
                top: mcy - 12.5,
                right: mcx + 12.5,
                bottom: mcy + 12.5,
            },
            12.5,
            tokens,
            a,
        );
        let mic_ic = if *muted || dark { vec_white } else { text_c };
        let _ = draw_vec_mic(&self.surface, mcx, mcy, 13.5, mic_ic, *muted);

        draw_flyout_hero_slider(
            &self.surface,
            self.slider_rect(),
            *volume,
            true,
            tokens,
            a,
            HeroGlyph::Mic,
            *muted,
        );
        draw_sep(74.0);

        // Active microphone consumer status row (ConsentStore + WASAPI corroboration)
        let dot_c = if mic_usage.active {
            color_with_alpha(tokens.warning, 0.98 * a)
        } else {
            color_with_alpha(tokens.muted, 0.7 * a)
        };
        if let Ok(dot_b) = self.surface.get_or_create_brush(dot_c) {
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: 21.0, y: 89.0 },
                    radiusX: 4.0,
                    radiusY: 4.0,
                },
                &dot_b,
            );
        }
        let status_line = if !mic_usage.apps.is_empty() {
            format!(
                "{} {}",
                self.lang.t("mic.in_use_by"),
                mic_usage.primary_app_names()
            )
        } else if mic_usage.unknown_active {
            self.lang.t("mic.active_unknown").to_string()
        } else {
            self.lang.t("mic.idle").to_string()
        };
        draw_text(
            &status_line,
            font_sm,
            D2D_RECT_F {
                left: 31.0,
                top: 79.0,
                right: self.width - 14.0,
                bottom: 99.0,
            },
            if mic_usage.active { text_b } else { sub_b },
        );
        draw_sep(102.0);

        draw_text(
            self.lang.t("sound.input"),
            font_sm,
            D2D_RECT_F {
                left: 16.0,
                top: 106.0,
                right: self.width - 16.0,
                bottom: 124.0,
            },
            sub_b,
        );
        let mut y = 128.0;
        if devices.is_empty() {
            draw_text(
                if *loading {
                    self.lang.t("common.loading")
                } else {
                    self.lang.t("sound.default_input")
                },
                font_sm,
                D2D_RECT_F {
                    left: 16.0,
                    top: y,
                    right: self.width - 16.0,
                    bottom: y + 26.0,
                },
                sub_b,
            );
        }
        for (i, dev) in devices.iter().take(4).enumerate() {
            if let Some(_glow) = self.hover_glow(i, hover_b) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 8.0,
                            top: y - 1.0,
                            right: self.width - 8.0,
                            bottom: y + 31.0,
                        },
                        radiusX: tokens.radius_row,
                        radiusY: tokens.radius_row,
                    },
                    hover_b,
                );
            }
            let cx = 29.0;
            let cy = y + 15.0;
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 11.5,
                    radiusY: 11.5,
                },
                if dev.is_default {
                    if *muted {
                        danger_b
                    } else {
                        accent_b
                    }
                } else {
                    idle_b
                },
            );
            let ic = if dev.is_default || dark {
                vec_white
            } else {
                text_c
            };
            let _ = draw_vec_mic(&self.surface, cx, cy, 13.0, ic, dev.is_default && *muted);
            draw_text(
                &dev.name,
                font_reg,
                D2D_RECT_F {
                    left: 48.0,
                    top: y + 1.0,
                    right: self.width - 14.0,
                    bottom: y + 29.0,
                },
                text_b,
            );
            y += 34.0;
        }
        draw_sep(self.height - 40.0);
        if let Some(_glow) = self.hover_glow(999, hover_b) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 8.0,
                        top: self.height - 37.0,
                        right: self.width - 8.0,
                        bottom: self.height - 7.0,
                    },
                    radiusX: tokens.radius_row,
                    radiusY: tokens.radius_row,
                },
                hover_b,
            );
        }
        draw_text(
            self.lang.t("sound.settings"),
            font_reg,
            D2D_RECT_F {
                left: 16.0,
                top: self.height - 36.0,
                right: self.width - 16.0,
                bottom: self.height - 8.0,
            },
            text_b,
        );
        true
    }

    pub(super) fn click_microphone(&mut self, x: f32, y: f32) {
        let FlyoutKind::Microphone {
            volume,
            muted,
            devices,
            ..
        } = &mut self.kind
        else {
            return;
        };
        if (6.0..=40.0).contains(&y) && x >= self.width - 52.0 {
            toggle_master_mic_mute();
            let (v, m) = get_master_mic_volume().unwrap_or((*volume, !*muted));
            *volume = v;
            *muted = m;
            self.render();
        } else if y >= self.height - 40.0 {
            WinXAction::SoundSettings.execute();
            self.closed = true;
        } else if y >= 126.0 && y < self.height - 42.0 && !devices.is_empty() {
            let idx = ((y - 126.0) / 34.0) as usize;
            if let Some(dev) = devices.get(idx) {
                let id = dev.id.clone();
                for (i, d) in devices.iter_mut().enumerate() {
                    d.is_default = i == idx;
                }
                self.render();
                let hwnd_raw = self.hwnd.0 as isize;
                let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
                submit_flyout_op(move || {
                    let _com = ComApartmentGuard::init_mta();
                    if set_default_audio_input_device(&id) {
                        let (v, m) = get_master_mic_volume().unwrap_or((1.0, false));
                        let devs = list_audio_input_devices();
                        if let Ok(mut g) = MIC_CACHED_SNAP.lock() {
                            *g = Some((v, m, devs.clone()));
                        }
                        push_async_update_gen(
                            hwnd_raw,
                            session_gen,
                            FlyoutAsyncUpdate::Microphone {
                                open_settings: false,
                                volume: v,
                                muted: m,
                                devices: devs,
                            },
                        );
                    } else {
                        push_async_update_gen(
                            hwnd_raw,
                            session_gen,
                            FlyoutAsyncUpdate::Microphone {
                                open_settings: true,
                                volume: 1.0,
                                muted: false,
                                devices: Vec::new(),
                            },
                        );
                    }
                });
            }
        }
    }
}
