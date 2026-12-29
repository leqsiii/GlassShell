//! Media flyout: drawing and clicks.

use super::*;
use crate::lyrics_card::{draw_lyrics_stage, LyricsStage, STAGE_H};

impl FlyoutState {
    /// Draws the panel. `false` leaves the frame unpresented.
    pub(super) unsafe fn render_media(&self, paint: &PanelPaint) -> bool {
        let FlyoutKind::Media {
            sessions,
            selected,
            source_scroll,
            hovered_btn,
            scrub_frac,
            live_pos_secs,
            vol_level,
            vol_muted,
            vol_app_key,
            vol_app_label,
            viz_enabled,
            lyrics_on,
            lyrics,
            beat_border_enabled,
            beat_rim_intensity,
            viz_palette,
            viz_duo,
            viz_bars,
            viz_pulse,
            ..
        } = &self.kind
        else {
            return true;
        };
        let PanelPaint {
            ctx,
            tokens,
            dark,
            a,
            shell_rad,
            sub_c,
            danger_c,
            vec_white,
            text_b,
            idle_b,
            well_b,
            accent_b,
            danger_b,
            white_b,
            font_sm,
            font_badge,
            font_media_title,
            draw_text,
            ..
        } = *paint;
        // Light glass: metadata takes secondary ink, not the paler muted grey.
        let meta_c = if dark {
            sub_c
        } else {
            color_with_alpha(tokens.muted, a)
        };
        let Ok(sub_b) = self.surface.get_or_create_brush(meta_c) else {
            return false;
        };
        let has_multi = sessions.len() > 1;
        let top_off = if has_multi { 34.0_f32 } else { 0.0_f32 };
        let sel_idx = (*selected).min(sessions.len().saturating_sub(1));
        let active_sess = sessions.get(sel_idx);
        let active_thumb = self.media_thumbs.get(sel_idx).and_then(|o| o.as_ref());

        let (
            t_title,
            t_artist,
            t_album,
            t_app,
            is_playing,
            pos,
            dur,
            is_live_stream,
            prev_en,
            play_en,
            next_en,
            seek_en,
            shuffle_sup,
            is_shuffle,
            repeat_sup,
            repeat_mode,
        ) = if let Some(s) = active_sess {
            let display_pos = if let Some(sf) = *scrub_frac {
                (sf * s.info.duration_secs as f32).round() as u32
            } else if s.info.is_live {
                s.info.position_secs
            } else if s.info.duration_secs > 0 {
                (*live_pos_secs)
                    .round()
                    .clamp(0.0, s.info.duration_secs as f32) as u32
            } else {
                s.info.position_secs
            };
            (
                s.info.title.as_str(),
                s.info.artist.as_str(),
                s.info.album.as_str(),
                s.info.pretty_source_app(),
                s.info.is_playing,
                display_pos,
                s.info.duration_secs,
                s.info.is_live,
                s.info.prev_enabled,
                s.info.play_pause_enabled,
                s.info.next_enabled,
                s.info.seek_enabled,
                s.info.shuffle_supported,
                s.info.is_shuffle,
                s.info.repeat_supported,
                s.info.repeat_mode,
            )
        } else {
            (
                self.lang.t("media.not_playing"),
                self.lang.t("media.no_sessions"),
                "",
                self.lang.t("media.title").to_string(),
                false,
                0,
                0,
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                MediaRepeatMode::None,
            )
        };

        // Single-layer neutral Card 6F shell (zero `glow_top` tint wash!).
        let (viz_start, viz_end) =
            resolve_visualizer_duo_colors(*viz_palette, None, None, tokens.accent, *viz_duo);
        let mut hash: u32 = 2166136261;
        for b in t_title.as_bytes().iter().chain(t_artist.as_bytes()) {
            hash = hash.wrapping_mul(16777619) ^ (*b as u32);
        }
        const PALETTES: [([f32; 3], [f32; 3]); 6] = [
            ([0.43, 0.16, 0.85], [0.02, 0.71, 0.83]),
            ([0.08, 0.58, 1.00], [0.16, 0.84, 0.72]),
            ([1.00, 0.54, 0.16], [0.92, 0.20, 0.36]),
            ([0.38, 0.32, 0.96], [0.84, 0.26, 0.78]),
            ([0.14, 0.76, 0.54], [0.06, 0.44, 0.78]),
            ([0.88, 0.32, 0.24], [0.42, 0.18, 0.56]),
        ];
        let (c1, c2) = PALETTES[(hash as usize) % PALETTES.len()];

        // Concentric multi-source segmented glass switcher (`R_inner = R_outer - 12 DIP`)
        let (switcher_track_rad, switcher_seg_rad, art_rad, badge_rad) =
            compute_media_flyout_radii(shell_rad);
        if has_multi {
            let need_nav = sessions.len() > 3;
            let vis_count = sessions.len().min(3);
            let scroll_off = (*source_scroll).min(sessions.len().saturating_sub(vis_count));
            let left_x = if need_nav { 38.0_f32 } else { 12.0_f32 };
            let right_x = if need_nav {
                self.width - 74.0
            } else {
                self.width - 12.0
            };
            let avail_w = (right_x - left_x).max(60.0);
            let track_pad = 2.5_f32;
            let seg_gap = 3.0_f32;
            let inner_w = (avail_w - track_pad * 2.0).max(48.0);
            let chip_w = (inner_w - (vis_count - 1) as f32 * seg_gap) / vis_count as f32;

            if need_nav {
                let prev_r = D2D_RECT_F {
                    left: 12.0,
                    top: 10.0,
                    right: 34.0,
                    bottom: 34.0,
                };
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: prev_r,
                        radiusX: switcher_track_rad,
                        radiusY: switcher_track_rad,
                    },
                    well_b,
                );
                let _ = draw_vec_chevron_left(
                    &self.surface,
                    (prev_r.left + prev_r.right) * 0.5,
                    (prev_r.top + prev_r.bottom) * 0.5,
                    12.0,
                    brush_ink(if scroll_off > 0 { text_b } else { &sub_b }),
                );

                let next_r = D2D_RECT_F {
                    left: right_x + 4.0,
                    top: 10.0,
                    right: right_x + 26.0,
                    bottom: 34.0,
                };
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: next_r,
                        radiusX: switcher_track_rad,
                        radiusY: switcher_track_rad,
                    },
                    well_b,
                );
                let can_next = scroll_off + vis_count < sessions.len();
                let _ = draw_vec_chevron_right(
                    &self.surface,
                    (next_r.left + next_r.right) * 0.5,
                    (next_r.top + next_r.bottom) * 0.5,
                    12.0,
                    brush_ink(if can_next { text_b } else { &sub_b }),
                );

                let cnt = format!("{}/{}", sel_idx + 1, sessions.len());
                draw_text(
                    &cnt,
                    font_badge,
                    D2D_RECT_F {
                        left: right_x + 28.0,
                        top: 10.0,
                        right: self.width - 10.0,
                        bottom: 34.0,
                    },
                    &sub_b,
                );
            }

            let track_rect = D2D_RECT_F {
                left: left_x,
                top: 10.0,
                right: right_x,
                bottom: 34.0,
            };
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: track_rect,
                    radiusX: switcher_track_rad,
                    radiusY: switcher_track_rad,
                },
                idle_b,
            );
            draw_specular_rim(
                &self.surface,
                track_rect,
                switcher_track_rad,
                tokens,
                0.18 * a,
            );

            let seg_hover_c = if dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.08 * a,
                }
            } else {
                D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.06 * a,
                }
            };
            let seg_hover_b = self.surface.get_or_create_brush(seg_hover_c).ok();

            for slot in 0..vis_count {
                let i = scroll_off + slot;
                let Some(sess) = sessions.get(i) else { break };
                let cx0 = left_x + track_pad + slot as f32 * (chip_w + seg_gap);
                let cr = D2D_RECT_F {
                    left: cx0,
                    top: 10.0 + track_pad,
                    right: cx0 + chip_w,
                    bottom: 34.0 - track_pad,
                };
                let is_sel = i == sel_idx;
                let is_hov = *hovered_btn == Some(20 + slot as u8);
                if is_sel {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: cr,
                            radiusX: switcher_seg_rad,
                            radiusY: switcher_seg_rad,
                        },
                        accent_b,
                    );
                    draw_specular_rim(&self.surface, cr, switcher_seg_rad, tokens, 0.26 * a);
                } else if is_hov {
                    if let Some(ref shb) = seg_hover_b {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: cr,
                                radiusX: switcher_seg_rad,
                                radiusY: switcher_seg_rad,
                            },
                            shb,
                        );
                    }
                }
                let short_app: String = sess
                    .info
                    .pretty_source_app()
                    .chars()
                    .take(if need_nav { 9 } else { 15 })
                    .collect();
                let lbl = if sess.info.is_playing {
                    format!("● {short_app}")
                } else {
                    short_app
                };
                let lw: Vec<u16> = lbl.encode_utf16().collect();
                ctx.DrawText(
                    &lw,
                    font_badge,
                    &cr,
                    if is_sel {
                        white_b
                    } else if is_hov {
                        text_b
                    } else {
                        &sub_b
                    },
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }

        // Card 6F tight header: 56x56 DIP concentric artwork (`R_inner = R_outer - 12 DIP`)
        let art_top = 16.0 + top_off;
        let art_sz = 56.0_f32;
        let art_r = D2D_RECT_F {
            left: 16.0,
            top: art_top,
            right: 16.0 + art_sz,
            bottom: art_top + art_sz,
        };
        let art_rr = D2D1_ROUNDED_RECT {
            rect: art_r,
            radiusX: art_rad,
            radiusY: art_rad,
        };
        if let Some(bmp) = active_thumb {
            if let Ok(clip_geom) = self.surface.get_or_create_rounded_rect_geometry(art_rr) {
                let mut layer_params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: art_r,
                    geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                    opacity: a,
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                ctx.PushLayer(&layer_params, None);
                let bw = bmp.width as f32;
                let bh = bmp.height as f32;
                let side = bw.min(bh);
                let sx = (bw - side) * 0.5;
                let sy = (bh - side) * 0.5;
                let src = D2D_RECT_F {
                    left: sx,
                    top: sy,
                    right: sx + side,
                    bottom: sy + side,
                };
                ctx.DrawBitmap(
                    &bmp.bitmap,
                    Some(&art_r),
                    1.0,
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    Some(&src),
                    None,
                );
                ctx.PopLayer();
                std::mem::ManuallyDrop::drop(&mut layer_params.geometricMask);
            }
        } else {
            let art_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: D2D1_COLOR_F {
                        r: c1[0],
                        g: c1[1],
                        b: c1[2],
                        a,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: D2D1_COLOR_F {
                        r: c2[0],
                        g: c2[1],
                        b: c2[2],
                        a,
                    },
                },
            ];
            if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
                ctx,
                &art_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                let gp = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F {
                        x: art_r.left,
                        y: art_r.top,
                    },
                    endPoint: D2D_POINT_2F {
                        x: art_r.right,
                        y: art_r.bottom,
                    },
                };
                if let Ok(gb) = ctx.CreateLinearGradientBrush(&gp, None, &sc) {
                    ctx.FillRoundedRectangle(&art_rr, &gb);
                } else {
                    ctx.FillRoundedRectangle(&art_rr, accent_b);
                }
            }
            let _ = draw_vec_music_note(
                &self.surface,
                (art_r.left + art_r.right) * 0.5,
                (art_r.top + art_r.bottom) * 0.5,
                32.0,
                vec_white,
            );
        }
        draw_specular_rim(&self.surface, art_r, art_rad, tokens, 0.44 * a);

        // Clickable Source Window Pill (delicate frosted Apple glass)
        let jump_label = format!("{t_app} ↗");
        let badge_w = (self.surface.measure_text_width(&jump_label, font_badge) + 16.0)
            .clamp(56.0, self.width - 102.0);
        let badge_r = D2D_RECT_F {
            left: 86.0,
            top: art_top + 1.0,
            right: 86.0 + badge_w,
            bottom: art_top + 18.0,
        };
        let badge_hover = *hovered_btn == Some(4);
        let badge_bg_c = tokens.frosted(
            if badge_hover {
                color_with_alpha(tokens.surface_hover, (1.20 * a).min(1.0))
            } else {
                color_with_alpha(tokens.pill_glass_bg, a)
            },
            badge_hover,
            a,
        );
        if let Ok(badge_bg_b) = self.surface.get_or_create_brush(badge_bg_c) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: badge_r,
                    radiusX: badge_rad,
                    radiusY: badge_rad,
                },
                &badge_bg_b,
            );
        }
        draw_frost_edge(&self.surface, badge_r, badge_rad, tokens, a);
        if badge_hover {
            draw_specular_rim(&self.surface, badge_r, badge_rad, tokens, 0.22 * a);
        }
        draw_text(
            &jump_label,
            font_badge,
            badge_r,
            if badge_hover || !dark { text_b } else { &sub_b },
        );

        let mut titles_r = self.width - 16.0;
        if lyrics.enabled {
            let place = media_lyrics_button_rect(self.width, art_top);
            titles_r = place.left - 8.0;
            let fill = |on: bool| color_with_alpha(tokens.surface_hover, if on { a } else { 0.0 });
            let light = ControlLight {
                hover: if *hovered_btn == Some(11) { 1.0 } else { 0.0 },
                pressed: false,
            };
            light.draw_fill(
                &self.surface,
                place,
                tokens.radii.control,
                fill(*lyrics_on),
                fill(true),
                tokens,
                1.0,
            );
            let color = if *lyrics_on {
                tokens.text
            } else {
                tokens.muted
            };
            if let Err(e) = glass_gfx::draw_vec_lyrics(
                &self.surface,
                (place.left + place.right) * 0.5,
                (place.top + place.bottom) * 0.5,
                16.0,
                color_with_alpha(color, a),
            ) {
                glass_core::logging::log_once(
                    glass_core::LogLevel::Warn,
                    "flyout",
                    &format!("lyrics button: {e}"),
                );
            }
        }

        // Clean balanced title + artist/album beside 56×56 art (zero dead gap!)
        let text_b_base: ID2D1Brush = text_b.clone().into();
        self.surface.draw_text_wrapped_ellipsis(
            t_title,
            font_media_title,
            D2D_RECT_F {
                left: 86.0,
                top: art_top + 20.0,
                right: titles_r,
                bottom: art_top + 39.0,
            },
            &text_b_base,
        );
        let subtitle = if !t_album.is_empty() && !t_artist.is_empty() {
            format!("{t_artist} · {t_album}")
        } else if !t_artist.is_empty() {
            t_artist.to_string()
        } else if !t_album.is_empty() {
            t_album.to_string()
        } else {
            t_app.clone()
        };
        draw_text(
            &subtitle,
            font_sm,
            D2D_RECT_F {
                left: 86.0,
                top: art_top + 39.0,
                right: titles_r,
                bottom: art_top + 56.0,
            },
            &sub_b,
        );

        let viz_off = media_viz_offset(*viz_enabled, *lyrics_on);
        if *lyrics_on {
            let area = D2D_RECT_F {
                left: 16.0,
                top: art_top + 64.0,
                right: self.width - 16.0,
                bottom: art_top + 64.0 + STAGE_H,
            };
            let mut words = self.player_lyrics.borrow_mut();
            let PlayerLyrics {
                browse,
                rows,
                hovered,
            } = &mut *words;
            rows.clear();
            if let Some(info) = active_sess.map(|s| &s.info) {
                let state = crate::notch_island::island_lyrics(info);
                let at_ms = scrub_frac.map_or_else(
                    || info.position_ms_now(),
                    |sf| (sf * info.duration_secs as f32 * 1000.0) as u32,
                );
                self.lyric_wake.set(draw_lyrics_stage(
                    &self.surface,
                    &LyricsStage {
                        area,
                        lyrics: &state,
                        m: info,
                        at_ms,
                        prefs: *lyrics,
                        current: color_with_alpha(tokens.text, a),
                        dim: meta_c,
                        text_scale: tokens.text_scale,
                        motion: tokens.motion.enabled,
                        hovered: *hovered,
                        lang: self.lang,
                    },
                    browse,
                    rows,
                ));
            }
        } else if *viz_enabled {
            let grow = tokens.motion.enter_scale(0.36, a);
            let stage_r = D2D_RECT_F {
                left: 16.0,
                top: art_top + 64.0,
                right: self.width - 16.0,
                bottom: art_top + 102.0,
            };
            draw_synchronized_soundwave(
                &self.surface,
                stage_r,
                viz_bars,
                grow,
                is_playing,
                viz_start,
                viz_end,
                tokens.text,
                a,
            );
        }
        draw_beat_reactive_rim_duo_intensity(
            &self.surface,
            D2D_RECT_F {
                left: 0.75,
                top: 0.75,
                right: self.width - 0.75,
                bottom: self.height - 0.75,
            },
            shell_rad,
            viz_start,
            viz_end,
            *viz_pulse,
            *beat_border_enabled && is_playing && dark,
            tokens,
            *beat_rim_intensity,
        );

        // Card 6F slim gradient seek bar with inline tabular `0:05` / `2:14` (or `LIVE`)
        draw_frost_edge(
            &self.surface,
            D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: self.width - 0.5,
                bottom: self.height - 0.5,
            },
            shell_rad,
            tokens,
            a,
        );

        let bar_y = art_top + 68.0 + viz_off;
        let is_live = is_live_stream;
        let can_seek = !is_live && seek_en && dur > 0;
        let bar_l = if is_live { 78.0 } else { 56.0_f32 };
        let bar_r = if is_live {
            self.width - 16.0
        } else {
            self.width - 56.0
        };
        let frac = if let Some(sf) = *scrub_frac {
            sf.clamp(0.0, 1.0)
        } else if !is_live && dur > 0 {
            ((*live_pos_secs) / dur as f32).clamp(0.0, 1.0)
        } else if is_live && is_playing {
            1.0
        } else {
            0.0
        };
        let bar_active = can_seek && (*hovered_btn == Some(5) || scrub_frac.is_some());
        let bar_h = if bar_active { 5.0 } else { 4.0 };
        let bar_top = bar_y - bar_h * 0.5;
        let track_c = if dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.12 * a,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.14 * a,
            }
        };
        if let Ok(track_b) = self.surface.get_or_create_brush(track_c) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bar_l,
                        top: bar_top,
                        right: bar_r,
                        bottom: bar_top + bar_h,
                    },
                    radiusX: bar_h * 0.5,
                    radiusY: bar_h * 0.5,
                },
                &track_b,
            );
        }
        let fill_x = bar_l + (bar_r - bar_l) * frac;
        if frac > 0.003 {
            if is_live {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: bar_l,
                            top: bar_top,
                            right: fill_x.max(bar_l + bar_h),
                            bottom: bar_top + bar_h,
                        },
                        radiusX: bar_h * 0.5,
                        radiusY: bar_h * 0.5,
                    },
                    danger_b,
                );
            } else if let Ok(gb) = self.surface.get_or_create_horizontal_gradient(
                color_with_alpha(viz_start, a),
                color_with_alpha(viz_end, a),
                bar_l,
                bar_r.max(bar_l + 1.0),
            ) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: bar_l,
                            top: bar_top,
                            right: fill_x.max(bar_l + bar_h),
                            bottom: bar_top + bar_h,
                        },
                        radiusX: bar_h * 0.5,
                        radiusY: bar_h * 0.5,
                    },
                    &gb,
                );
            }
        }
        if dur > 0 && bar_active {
            let knob_r = if scrub_frac.is_some() { 5.5 } else { 4.5 };
            let knob_b = if dark { white_b } else { text_b };
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: fill_x.clamp(bar_l + 4.0, bar_r - 4.0),
                        y: bar_y,
                    },
                    radiusX: knob_r,
                    radiusY: knob_r,
                },
                knob_b,
            );
        }
        let sub_fg = if dark {
            color_with_alpha(tokens.muted, 0.85 * a)
        } else {
            meta_c
        };
        if is_live {
            let dot_c = if is_playing { danger_b } else { &sub_b };
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: 20.0, y: bar_y },
                    radiusX: 3.2,
                    radiusY: 3.2,
                },
                dot_c,
            );
            draw_text(
                self.lang.t("media.live"),
                font_sm,
                D2D_RECT_F {
                    left: 26.0,
                    top: bar_y - 8.0,
                    right: 74.0,
                    bottom: bar_y + 8.0,
                },
                if is_playing { text_b } else { &sub_b },
            );
        } else {
            self.surface.draw_tabular_line(
                &format_media_duration(pos),
                (glass_core::T_CAPTION * tokens.text_scale).clamp(9.0, 12.5),
                FontWeight::Medium,
                TextAlign::Leading,
                false,
                D2D_RECT_F {
                    left: 16.0,
                    top: bar_y - 8.0,
                    right: 54.0,
                    bottom: bar_y + 8.0,
                },
                sub_fg,
            );
            let right_t = if dur > 0 {
                format_media_duration(dur)
            } else {
                "0:00".into()
            };
            self.surface.draw_tabular_line(
                &right_t,
                (glass_core::T_CAPTION * tokens.text_scale).clamp(9.0, 12.5),
                FontWeight::Medium,
                TextAlign::Trailing,
                false,
                D2D_RECT_F {
                    left: self.width - 54.0,
                    top: bar_y - 8.0,
                    right: self.width - 16.0,
                    bottom: bar_y + 8.0,
                },
                sub_fg,
            );
        }

        // Card 6F Transport row: Shuffle / Prev / Play-Pause (frosted primary circle) / Next / Repeat
        let mt = media_transport_layout(self.width, art_top, viz_off);
        let cy = mt.cy;
        let cx = mt.play_pause_x;
        let btn_hover_fill = if dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.10 * a,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.065 * a,
            }
        };
        let btn_hover_b = self
            .surface
            .get_or_create_brush(btn_hover_fill)
            .unwrap_or_else(|_| idle_b.clone());
        let btn_idle = color_with_alpha(btn_hover_fill, 0.0);
        let transport_btn = |x: f32, r: f32, hovered: bool, pressed: bool| {
            let light = ControlLight {
                hover: if hovered { 1.0 } else { 0.0 },
                pressed,
            };
            let place = D2D_RECT_F {
                left: x - r,
                top: cy - r,
                right: x + r,
                bottom: cy + r,
            };
            let drawn = light.draw_fill(
                &self.surface,
                place,
                r,
                btn_idle,
                btn_hover_fill,
                tokens,
                1.0,
            );
            light.draw_glint(&self.surface, drawn, r, tokens, a);
        };
        let fg_pri = color_with_alpha(tokens.text, 0.92 * a);
        let fg_sec = color_with_alpha(tokens.text, 0.80 * a);
        let fg_mut = color_with_alpha(tokens.muted, 0.72 * a);
        let fg_acc = color_with_alpha(tokens.accent, a);
        let p_btn = self.pressed_media_btn;

        if shuffle_sup {
            let sx = mt.shuffle_x;
            let is_prs = p_btn == Some(7);
            let is_hov = *hovered_btn == Some(7);
            transport_btn(sx, 13.5, is_hov, is_prs);
            let _ = draw_vec_shuffle(
                &self.surface,
                sx,
                cy,
                12.5,
                if is_shuffle {
                    fg_acc
                } else if is_hov || is_prs {
                    fg_pri
                } else {
                    fg_mut
                },
            );
        }
        let px = mt.prev_x;
        let prev_prs = prev_en && p_btn == Some(1);
        let prev_hov = prev_en && *hovered_btn == Some(1);
        transport_btn(px, 14.5, prev_hov, prev_prs);
        let _ = draw_vec_media_prev(
            &self.surface,
            px,
            cy,
            13.0,
            if !prev_en {
                color_with_alpha(fg_pri, 0.34)
            } else if prev_hov || prev_prs {
                fg_pri
            } else {
                fg_sec
            },
        );

        let play_prs = play_en && p_btn == Some(2);
        let play_hov = play_en && *hovered_btn == Some(2);
        let play_light = ControlLight {
            hover: if play_hov { 1.0 } else { 0.0 },
            pressed: play_prs,
        };
        let play_ink = if dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.13 * a,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.08 * a,
            }
        };
        let play_rect = play_light.draw_fill(
            &self.surface,
            D2D_RECT_F {
                left: cx - 16.2,
                top: cy - 16.2,
                right: cx + 16.2,
                bottom: cy + 16.2,
            },
            16.2,
            tokens.frosted(play_ink, false, a),
            tokens.frosted(color_with_alpha(play_ink, 1.5), true, a),
            tokens,
            1.0,
        );
        let play_r = (play_rect.bottom - play_rect.top) * 0.5;
        draw_specular_rim(
            &self.surface,
            play_rect,
            play_r,
            tokens,
            (if play_hov || play_prs { 0.34 } else { 0.25 }) * a,
        );
        draw_frost_edge(&self.surface, play_rect, play_r, tokens, a);
        play_light.draw_glint(&self.surface, play_rect, play_r, tokens, a);
        let play_fg = if play_en {
            fg_pri
        } else {
            color_with_alpha(fg_pri, 0.34)
        };
        if is_playing {
            let _ = draw_vec_media_pause(&self.surface, cx, cy, 12.5, play_fg);
        } else {
            let _ = draw_vec_media_play(&self.surface, cx + 0.8, cy, 12.5, play_fg);
        }

        let nx = mt.next_x;
        let next_prs = next_en && p_btn == Some(3);
        let next_hov = next_en && *hovered_btn == Some(3);
        transport_btn(nx, 14.5, next_hov, next_prs);
        let _ = draw_vec_media_next(
            &self.surface,
            nx,
            cy,
            13.0,
            if !next_en {
                color_with_alpha(fg_pri, 0.34)
            } else if next_hov || next_prs {
                fg_pri
            } else {
                fg_sec
            },
        );

        if repeat_sup {
            let rx = mt.repeat_x;
            let repeat_active = repeat_mode != MediaRepeatMode::None;
            let is_prs = p_btn == Some(8);
            let is_hov = *hovered_btn == Some(8);
            transport_btn(rx, 13.5, is_hov, is_prs);
            let _ = draw_vec_repeat(
                &self.surface,
                rx,
                cy,
                12.5,
                if repeat_active {
                    fg_acc
                } else if is_hov || is_prs {
                    fg_pri
                } else {
                    fg_mut
                },
            );
            if repeat_mode == MediaRepeatMode::Track {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: rx + 8.5,
                            y: cy - 8.5,
                        },
                        radiusX: tokens.radii.sm,
                        radiusY: tokens.radii.sm,
                    },
                    accent_b,
                );
                draw_text(
                    "1",
                    font_badge,
                    D2D_RECT_F {
                        left: rx + 3.5,
                        top: cy - 14.5,
                        right: rx + 13.5,
                        bottom: cy - 2.5,
                    },
                    white_b,
                );
            }
        }

        // 1 DIP hairline divider + unified Compact Precision per-app volume slider (Sheet 02 Variant B)
        let vol_div_y = art_top + 124.0 + viz_off;
        draw_inset_row_divider(&self.surface, 16.0, self.width - 16.0, vol_div_y, tokens, a);
        let vol_bound = vol_app_key.is_some();
        let target_caption = if vol_bound && !vol_app_label.is_empty() {
            vol_app_label.as_str()
        } else {
            self.lang.t("media.app_audio_inactive")
        };
        let cap_w: Vec<u16> = target_caption.encode_utf16().collect();
        ctx.DrawText(
            &cap_w,
            font_sm,
            &D2D_RECT_F {
                left: 16.0,
                top: vol_div_y + 4.0,
                right: self.width - 16.0,
                bottom: vol_div_y + 19.0,
            },
            &sub_b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );

        let vol_cy = art_top + 158.0 + viz_off;
        let vol_alpha = if vol_bound { a } else { a * 0.42 };
        let mute_cx = 28.0_f32;
        if vol_bound && *hovered_btn == Some(9) {
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: mute_cx,
                        y: vol_cy,
                    },
                    radiusX: 13.5,
                    radiusY: 13.5,
                },
                &btn_hover_b,
            );
        }
        let mute_col = if !vol_bound {
            color_with_alpha(tokens.text_secondary, vol_alpha)
        } else if *vol_muted {
            danger_c
        } else if *hovered_btn == Some(9) {
            color_with_alpha(tokens.text, a)
        } else {
            color_with_alpha(tokens.text_secondary, a)
        };
        let _ = draw_vec_speaker(&self.surface, mute_cx, vol_cy, 13.5, mute_col, *vol_muted);

        let vol_vis_r = D2D_RECT_F {
            left: 48.0,
            top: vol_cy - 7.0,
            right: self.width - 52.0,
            bottom: vol_cy + 7.0,
        };
        draw_compact_precision_slider(
            &self.surface,
            vol_vis_r,
            if vol_bound { *vol_level } else { 0.0 },
            !vol_bound || *vol_muted,
            tokens,
            vol_alpha,
            false,
        );

        let vol_pct = if vol_bound {
            format!("{}%", (*vol_level * 100.0).round() as u32)
        } else {
            "—".to_string()
        };
        self.surface.draw_tabular_line(
            &vol_pct,
            (glass_core::T_CAPTION * tokens.text_scale).clamp(10.0, 12.5),
            FontWeight::Medium,
            TextAlign::Trailing,
            false,
            D2D_RECT_F {
                left: self.width - 50.0,
                top: vol_cy - 9.0,
                right: self.width - 16.0,
                bottom: vol_cy + 9.0,
            },
            if !vol_bound || *vol_muted {
                color_with_alpha(tokens.muted, 0.72 * a)
            } else {
                color_with_alpha(tokens.text, 0.90 * a)
            },
        );
        true
    }

    pub(super) fn click_media(&mut self, x: f32, y: f32) {
        let FlyoutKind::Media {
            sessions,
            selected,
            source_scroll,
            live_pos_secs,
            last_tick,
            vol_level,
            vol_muted,
            vol_app_key,
            vol_app_label,
            viz_enabled,
            lyrics_on,
            lyrics,
            ..
        } = &mut self.kind
        else {
            return;
        };
        let viz_off = media_viz_offset(*viz_enabled, *lyrics_on);
        let has_multi = sessions.len() > 1;
        let top_off = if has_multi { 34.0_f32 } else { 0.0_f32 };

        if has_multi && (8.0..=36.0).contains(&y) {
            let need_nav = sessions.len() > 3;
            let vis_count = sessions.len().min(3);
            let max_scroll = sessions.len().saturating_sub(vis_count);
            let scroll_off = (*source_scroll).min(max_scroll);
            let left_x = if need_nav { 38.0_f32 } else { 12.0_f32 };
            let right_x = if need_nav {
                self.width - 74.0
            } else {
                self.width - 12.0
            };
            let avail_w = (right_x - left_x).max(60.0);
            let track_pad = 2.5_f32;
            let seg_gap = 3.0_f32;
            let inner_w = (avail_w - track_pad * 2.0).max(48.0);
            let chip_w = (inner_w - (vis_count - 1) as f32 * seg_gap) / vis_count as f32;

            if need_nav && (10.0..=36.0).contains(&x) {
                *source_scroll = scroll_off.saturating_sub(1);
                self.render();
                return;
            }
            if need_nav && x >= right_x + 2.0 && x <= right_x + 28.0 {
                *source_scroll = (scroll_off + 1).min(max_scroll);
                self.render();
                return;
            }
            for slot in 0..vis_count {
                let cx0 = left_x + track_pad + slot as f32 * (chip_w + seg_gap);
                if x >= cx0 && x <= cx0 + chip_w {
                    let idx = scroll_off + slot;
                    if let Some(s) = sessions.get(idx) {
                        *selected = idx;
                        *live_pos_secs = s.info.position_ms_now() as f32 / 1000.0;
                        *last_tick = Instant::now();
                        let (vl, vm, vk, vlbl) = resolve_media_volume_state(
                            &s.info.source_app,
                            &s.info.title,
                            s.info.is_playing,
                        );
                        *vol_level = vl;
                        *vol_muted = vm;
                        *vol_app_key = vk;
                        *vol_app_label = vlbl;
                        self.sync_media_viz_runtime();
                        self.render();
                    }
                    return;
                }
            }
        }

        let sel_idx = (*selected).min(sessions.len().saturating_sub(1));
        let art_top = 16.0 + top_off;

        if lyrics.enabled && media_lyrics_button_hit(self.width, art_top, x, y) {
            self.toggle_lyrics();
            return;
        }
        let line = self.player_lyrics.borrow().line_at(x, y);
        if let Some(at) = line.filter(|_| *lyrics_on) {
            if let Some(s) = sessions.get_mut(sel_idx) {
                s.info.position_secs = at;
                s.info.position_sample = Some((at.saturating_mul(1000), Instant::now()));
                *live_pos_secs = at as f32;
                *last_tick = Instant::now();
                seek_media_session(&s.info.source_app, at);
            }
            self.player_lyrics.borrow_mut().browse.follow();
            self.mark_animating();
            self.render();
            return;
        }

        // Click Source App pill, Artwork, or Track Title -> switch straight to that exact window!
        if y >= art_top && y <= art_top + 60.0 && x >= 14.0 && x <= self.width - 14.0 {
            if let Some(sess) = sessions.get(sel_idx) {
                let src = sess.info.source_app.clone();
                let title = sess.info.title.clone();
                self.closed = true;
                let _ = focus_media_source_window(&src, &title);
            }
            return;
        }

        // Per-app / per-stream volume mute toggle button (never mutes Master System Volume)
        let vol_cy = art_top + 158.0 + viz_off;
        if (y - vol_cy).abs() <= 14.0 && (14.0..=42.0).contains(&x) {
            if vol_app_key.is_none() {
                if let Some(s) = sessions.get(sel_idx) {
                    let (vl, vm, vk, vlbl) = resolve_media_volume_state(
                        &s.info.source_app,
                        &s.info.title,
                        s.info.is_playing,
                    );
                    if vk.is_some() {
                        *vol_level = vl;
                        *vol_muted = vm;
                        *vol_app_key = vk;
                        *vol_app_label = vlbl;
                    }
                }
            }
            if let Some(ref key) = vol_app_key {
                let next_mute = !*vol_muted;
                *vol_muted = next_mute;
                set_app_audio_mute(key, next_mute);
            }
            self.render();
            return;
        }

        // Transport controls (Shuffle / Prev / Play-Pause / Next / Repeat)
        let mt = media_transport_layout(self.width, art_top, viz_off);
        let (src_app, shuffle_sup, repeat_sup, prev_en, play_en, next_en, cur_shuffle, cur_repeat) =
            sessions
                .get(sel_idx)
                .map(|s| {
                    (
                        s.info.source_app.clone(),
                        s.info.shuffle_supported,
                        s.info.repeat_supported,
                        s.info.prev_enabled,
                        s.info.play_pause_enabled,
                        s.info.next_enabled,
                        s.info.is_shuffle,
                        s.info.repeat_mode,
                    )
                })
                .unwrap_or_default();
        let hwnd_raw = self.hwnd.0 as isize;
        if let Some(hit_btn) = mt.hit_test(x, y, shuffle_sup, repeat_sup) {
            match hit_btn {
                7 => {
                    let target = !cur_shuffle;
                    let mut synced_info = None;
                    if let Some(s) = sessions.get_mut(sel_idx) {
                        s.info.is_shuffle = target;
                        synced_info = Some(s.info.clone());
                    }
                    if let Some(info) = synced_info {
                        glass_powertools::glass_island_update_media_info(Some(info), false);
                    }
                    control_media_session_async_notify(
                        &src_app,
                        MediaControlCmd::SetShuffle(target),
                        Some(Box::new(move |_ok| {
                            poke_active_media_session_monitor();
                            spawn_media_flyout_poll(HWND(hwnd_raw as *mut _));
                        })),
                    );
                    self.render();
                }
                1 if prev_en => {
                    control_media_session_async(&src_app, MediaControlCmd::Previous);
                    *live_pos_secs = 0.0;
                    *last_tick = Instant::now();
                    spawn_media_flyout_poll(self.hwnd);
                    self.render();
                }
                2 if play_en => {
                    control_media_session_async(&src_app, MediaControlCmd::TogglePlayPause);
                    if let Some(s) = sessions.get_mut(sel_idx) {
                        s.info.is_playing = !s.info.is_playing;
                    }
                    *last_tick = Instant::now();
                    self.sync_media_viz_runtime();
                    self.render();
                }
                3 if next_en => {
                    control_media_session_async(&src_app, MediaControlCmd::Next);
                    *live_pos_secs = 0.0;
                    *last_tick = Instant::now();
                    spawn_media_flyout_poll(self.hwnd);
                    self.render();
                }
                8 => {
                    let next_mode = match cur_repeat {
                        MediaRepeatMode::None => MediaRepeatMode::List,
                        MediaRepeatMode::List => MediaRepeatMode::Track,
                        MediaRepeatMode::Track => MediaRepeatMode::None,
                    };
                    let mut synced_info = None;
                    if let Some(s) = sessions.get_mut(sel_idx) {
                        s.info.repeat_mode = next_mode;
                        synced_info = Some(s.info.clone());
                    }
                    if let Some(info) = synced_info {
                        glass_powertools::glass_island_update_media_info(Some(info), false);
                    }
                    control_media_session_async_notify(
                        &src_app,
                        MediaControlCmd::SetRepeat(next_mode),
                        Some(Box::new(move |_ok| {
                            poke_active_media_session_monitor();
                            spawn_media_flyout_poll(HWND(hwnd_raw as *mut _));
                        })),
                    );
                    self.render();
                }
                _ => {}
            }
        }
    }
}
