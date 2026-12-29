//! Now playing row of the main page.

use super::*;

impl ControlCenterState {
    pub(super) unsafe fn render_media(&self, layout: &CcLayout, paint: &CcPaint) {
        let CcPaint {
            shell_rad,
            ctx,
            t,
            a,
            tile_hover_c,
            text_c,
            muted_c,
            inactive_tile_border,
            circle_btn_fill,
            tile_hover_b,
            pressed_b,
            text_b,
            text_sec_b,
            font_title,
            font_sub,
            font_badge,
            scale_rect,
            ..
        } = *paint;
        // 1. TOP SECTION: Compact Borderless Now Playing (Main view only — zero nested box!)
        if let (Some(_mr), Some(session)) = (
            layout.media_rect,
            self.snap.media_sessions.get(self.media_idx),
        ) {
            if let Some(art_r) = layout.media_art_rect {
                let art_rad = concentric_radius(shell_rad, 17.0); // 11 DIP at R_HERO=28
                let art_rr = D2D1_ROUNDED_RECT {
                    rect: art_r,
                    radiusX: art_rad,
                    radiusY: art_rad,
                };
                if let Some(Some(bmp)) = self.media_art_bitmaps.get(self.media_idx) {
                    if let Ok(clip_geom) = self.surface.get_or_create_rounded_rect_geometry(art_rr)
                    {
                        let mut lp = D2D1_LAYER_PARAMETERS1 {
                            contentBounds: art_r,
                            geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
                            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            maskTransform: Matrix3x2::identity(),
                            opacity: a,
                            opacityBrush: std::mem::ManuallyDrop::new(None),
                            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                        };
                        ctx.PushLayer(&lp, None);
                        let bw = bmp.width as f32;
                        let bh = bmp.height as f32;
                        let side = bw.min(bh);
                        let sx = (bw - side) * 0.5;
                        let sy = (bh - side) * 0.5;
                        ctx.DrawBitmap(
                            &bmp.bitmap,
                            Some(&art_r),
                            1.0,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            Some(&D2D_RECT_F {
                                left: sx,
                                top: sy,
                                right: sx + side,
                                bottom: sy + side,
                            }),
                            None,
                        );
                        ctx.PopLayer();
                        std::mem::ManuallyDrop::drop(&mut lp.geometricMask);
                    }
                } else if let Ok(fb) = self.surface.get_or_create_vertical_gradient(
                    D2D1_COLOR_F {
                        r: 0.85,
                        g: 0.37,
                        b: 0.22,
                        a: 0.92 * a,
                    },
                    D2D1_COLOR_F {
                        r: 0.56,
                        g: 0.14,
                        b: 0.27,
                        a: 0.92 * a,
                    },
                    art_r.top,
                    art_r.bottom,
                ) {
                    ctx.FillRoundedRectangle(&art_rr, &fb);
                    let _ = draw_vec_music_note(
                        &self.surface,
                        (art_r.left + art_r.right) * 0.5,
                        (art_r.top + art_r.bottom) * 0.5,
                        17.0,
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.92 * a,
                        },
                    );
                }
                if let Ok(ab) = self.surface.get_or_create_brush(inactive_tile_border) {
                    ctx.DrawRoundedRectangle(&art_rr, &ab, 0.75, None);
                }
            }

            // Compact source switcher pill (`Source ‹ ›` when multiple SMTC sessions)
            let app_name = session.info.pretty_source_app();
            if let Some(raw_pr) = layout.media_pill_rect {
                let multi = self.snap.media_sessions.len() > 1;
                let pill_txt = if multi {
                    format!("{app_name}  ‹ ›")
                } else {
                    app_name.clone()
                };
                let pw = self
                    .surface
                    .measure_text_width(&pill_txt, font_badge)
                    .clamp(36.0, (raw_pr.right - raw_pr.left).max(40.0) - 12.0)
                    + 12.0;
                let pr = D2D_RECT_F {
                    left: raw_pr.left,
                    top: raw_pr.top,
                    right: (raw_pr.left + pw).min(raw_pr.right),
                    bottom: raw_pr.bottom,
                };
                let hov = self.hovered_target == Some(CcHitTarget::MediaSourcePill);
                let p_bg = if hov {
                    tile_hover_c
                } else if t.dark {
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
                        a: 0.07 * a,
                    }
                };
                if let Ok(pb) = self.surface.get_or_create_brush(p_bg) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: pr,
                            radiusX: t.radii.control,
                            radiusY: t.radii.control,
                        },
                        &pb,
                    );
                }
                let pw_u: Vec<u16> = pill_txt.encode_utf16().collect();
                ctx.DrawText(
                    &pw_u,
                    font_badge,
                    &D2D_RECT_F {
                        left: pr.left + 4.0,
                        top: pr.top,
                        right: pr.right - 4.0,
                        bottom: pr.bottom,
                    },
                    text_sec_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // Tight title + artist
            if let Some(info_r) = layout.media_info_rect {
                let text_b_base: ID2D1Brush = text_b.clone().into();
                let title_str = if session.info.title.trim().is_empty() {
                    &app_name
                } else {
                    session.info.title.as_str()
                };
                let has_artist = !session.info.artist.trim().is_empty();
                self.surface.draw_text_wrapped_ellipsis(
                    title_str,
                    font_title,
                    D2D_RECT_F {
                        left: info_r.left,
                        top: info_r.top + 1.0,
                        right: info_r.right,
                        bottom: if has_artist {
                            info_r.top + 17.5
                        } else {
                            info_r.bottom
                        },
                    },
                    &text_b_base,
                );
                if has_artist {
                    let art_w: Vec<u16> = session.info.artist.encode_utf16().collect();
                    ctx.DrawText(
                        &art_w,
                        font_sub,
                        &D2D_RECT_F {
                            left: info_r.left,
                            top: info_r.top + 16.5,
                            right: info_r.right,
                            bottom: info_r.bottom + 1.0,
                        },
                        text_sec_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            // Right-side compact transport buttons (`⏮ ▶ ⏭ >`)
            let tr_btns = [
                (
                    CcHitTarget::MediaPrev,
                    layout.media_prev_rect,
                    0u8,
                    false,
                    session.info.prev_enabled,
                ),
                (
                    CcHitTarget::MediaPlayPause,
                    layout.media_play_rect,
                    if session.info.is_playing { 1u8 } else { 2u8 },
                    true,
                    session.info.play_pause_enabled,
                ),
                (
                    CcHitTarget::MediaNext,
                    layout.media_next_rect,
                    3u8,
                    false,
                    session.info.next_enabled,
                ),
            ];
            for (ht, r_opt, glyph_kind, is_primary, enabled) in tr_btns {
                if let Some(raw_br) = r_opt {
                    let hov = enabled && self.hovered_target == Some(ht);
                    let pressed = enabled && self.pressed_target == Some(ht) && hov;
                    let br = scale_rect(raw_br, pressed);
                    let rad = (br.bottom - br.top) * 0.5;
                    let br_rr = D2D1_ROUNDED_RECT {
                        rect: br,
                        radiusX: rad,
                        radiusY: rad,
                    };
                    if pressed {
                        ctx.FillRoundedRectangle(&br_rr, pressed_b);
                    } else if hov {
                        ctx.FillRoundedRectangle(&br_rr, tile_hover_b);
                    } else if is_primary {
                        if let Ok(pb) = self.surface.get_or_create_brush(circle_btn_fill) {
                            let _op = GfxSurface::with_brush_opacity(
                                &pb,
                                if enabled { 1.0 } else { 0.45 },
                            );
                            ctx.FillRoundedRectangle(&br_rr, &pb);
                        }
                    }
                    let _glyph_op =
                        GfxSurface::with_brush_opacity(text_b, if enabled { 1.0 } else { 0.34 });
                    let draw = match glyph_kind {
                        0 => draw_vec_media_prev,
                        1 => draw_vec_media_pause,
                        2 => draw_vec_media_play,
                        _ => draw_vec_media_next,
                    };
                    let _ = draw(
                        &self.surface,
                        (br.left + br.right) * 0.5,
                        (br.top + br.bottom) * 0.5,
                        if is_primary { 13.5 } else { 12.0 },
                        brush_ink(text_b),
                    );
                }
            }
            if let Some(open_r) = layout.media_open_rect {
                let hov = self.hovered_target == Some(CcHitTarget::MediaOpen);
                let _ = draw_vec_chevron_right(
                    &self.surface,
                    (open_r.left + open_r.right) * 0.5,
                    (open_r.top + open_r.bottom) * 0.5,
                    10.5,
                    if hov { text_c } else { muted_c },
                );
            }
        }
        if let Some(div_y) = layout.media_divider_y {
            draw_hairline_h(&self.surface, 0.0, self.width, div_y, t, a);
        }
    }
}
