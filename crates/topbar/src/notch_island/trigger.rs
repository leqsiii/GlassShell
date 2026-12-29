//! The Island at rest, inside the bar.

use super::*;

impl NotchIsland {
    /// Estimates the dedicated Island trigger capsule width so TopBar prevents overlap
    /// with Right-zone icons (or Left-zone icons in RTL). Always reserves at least the
    /// subtle frosted idle capsule handle (`28 DIP` scaled by `bar_h_dip / 28.0`).
    pub(super) fn inline_slot_widths(
        &self,
        bar_h_dip: f32,
        media: Option<&MediaTrackInfo>,
        mic: &MicrophoneUsageState,
        timer: Option<&IslandTimerSnapshot>,
    ) -> InlineIslandSlotWidths {
        let s = (bar_h_dip / 28.0).clamp(0.82, 1.35);
        let layout_t = self.layout_pill_s.value.clamp(0.0, 1.0);
        let layout_badge = if self.layout_flash.is_some() && layout_t > 0.04 {
            30.0 * s * layout_t
        } else {
            0.0
        };
        InlineIslandSlotWidths {
            mic: if self.show_camera_mic && mic.active {
                6.0 * s
            } else {
                0.0
            },
            cam: if self.show_camera_mic && self.camera_active {
                6.0 * s
            } else {
                0.0
            },
            media: if self.show_media
                && self.visualizer_enabled
                && media.map(|m| m.has_track()).unwrap_or(false)
            {
                22.5 * s
            } else {
                0.0
            },
            timer: if self.show_timers && timer.is_some() {
                38.0 * s
            } else {
                0.0
            },
            transfer: if self.show_transfers && self.transfer_snap.is_some() {
                28.0 * s
            } else {
                0.0
            },
            layout_badge,
        }
    }

    pub fn estimated_trigger_width(
        &self,
        bar_h_dip: f32,
        media: Option<&MediaTrackInfo>,
        mic: &MicrophoneUsageState,
        timer: Option<&IslandTimerSnapshot>,
    ) -> f32 {
        let slots = self.inline_slot_widths(bar_h_dip, media, mic, timer);
        compute_inline_capsule_width(bar_h_dip, slots)
    }

    /// Whether the closed trigger shows a sound wave that moves with the music.
    pub fn has_trigger_wave(&self) -> bool {
        self.trigger_wave.is_some_and(|w| w.playing)
    }

    /// Paints the trigger's sound wave; called for every equalizer frame.
    pub fn draw_trigger_wave(&self, surface: &GfxSurface) {
        if let Some(w) = self.trigger_wave {
            draw_synchronized_soundwave(
                surface,
                w.rect,
                &self.micro_bars,
                1.0,
                w.playing,
                w.start,
                w.end,
                w.idle,
                1.0,
            );
        }
    }

    /// Renders a dedicated, non-overlapping Island Trigger Capsule scaled by `bar_h_dip / 28.0`.
    /// When idle, renders a subtle frosted `28×14 DIP` capsule handle so users always have a
    /// crisp, obvious click target that never collides with interactive TopBar modules.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_island_trigger(
        &mut self,
        surface: &GfxSurface,
        anchor_x: f32,
        avail_w: f32,
        bar_h_dip: f32,
        rtl: bool,
        media: Option<&MediaTrackInfo>,
        mic: &MicrophoneUsageState,
        timer: Option<&IslandTimerSnapshot>,
        tokens: &DesignTokens,
        accent_on_bar: D2D1_COLOR_F,
    ) -> f32 {
        let s = (bar_h_dip / 28.0).clamp(0.82, 1.35);
        self.trigger_wave = None;
        if avail_w < 20.0 * s {
            self.last_inline_rect = D2D_RECT_F::default();
            return 0.0;
        }
        let slots = self.inline_slot_widths(bar_h_dip, media, mic, timer);
        let lay = layout_inline_island_slots(anchor_x, avail_w, bar_h_dip, rtl, slots);
        let pill_w = lay.pill_w;
        let pr = lay.pill_rect;
        let left = pr.left;
        let right = pr.right;
        let playing = slots.media > 0.01 && media.map(|m| m.is_playing).unwrap_or(false);
        let active_timer = if self.show_timers { timer } else { None };
        let layout_t = self.layout_pill_s.value.clamp(0.0, 1.0);
        let has_indicators = lay.has_indicators;
        let cy = bar_h_dip * 0.5;
        let pr_rad = lay.pill_h * 0.5;
        let highlight = self.hovered || matches!(self.view, NotchView::Expanded);
        let eq_col = color_with_alpha(accent_on_bar, 0.98);
        let ts = tokens.text_scale.clamp(0.85, 1.25);

        unsafe {
            let ctx = &surface.d2d_ctx;
            let bg = if highlight {
                if tokens.dark {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.16,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.11,
                    }
                }
            } else if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.08,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.06,
                }
            };
            let rr = D2D1_ROUNDED_RECT {
                rect: pr,
                radiusX: pr_rad,
                radiusY: pr_rad,
            };
            if let Ok(bg_b) = surface.get_or_create_brush(bg) {
                ctx.FillRoundedRectangle(&rr, &bg_b);
            }
            let rim_a = if highlight { 0.45 } else { 0.24 };
            let rim_col = if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: rim_a,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: rim_a * 0.65,
                }
            };
            if let Ok(rb) = surface.get_or_create_brush(rim_col) {
                ctx.DrawRoundedRectangle(&rr, &rb, 0.75, None);
            }

            if !has_indicators {
                // Subtle frosted notch handle inside the idle 28×14 capsule.
                let bar_w = (12.0 * s).min(pill_w - 8.0).max(6.0);
                let handle_col = if highlight {
                    color_with_alpha(accent_on_bar, 0.90)
                } else {
                    color_with_alpha(tokens.muted, 0.65)
                };
                if let Ok(hb) = surface.get_or_create_brush(handle_col) {
                    let mid_x = (left + right) * 0.5;
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: mid_x - bar_w * 0.5,
                                top: cy - 1.25 * s,
                                right: mid_x + bar_w * 0.5,
                                bottom: cy + 1.25 * s,
                            },
                            radiusX: 1.25 * s,
                            radiusY: 1.25 * s,
                        },
                        &hb,
                    );
                }
            } else {
                if let Some(mr) = lay.mic {
                    let dot_r = ((mr.right - mr.left) * 0.5).min(2.8 * s);
                    if let Ok(b) = surface.get_or_create_brush(tokens.warning) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (mr.left + mr.right) * 0.5,
                                    y: (mr.top + mr.bottom) * 0.5,
                                },
                                radiusX: dot_r,
                                radiusY: dot_r,
                            },
                            &b,
                        );
                    }
                }
                if let Some(cr) = lay.cam {
                    let dot_r = ((cr.right - cr.left) * 0.5).min(2.8 * s);
                    if let Ok(b) = surface.get_or_create_brush(tokens.success) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (cr.left + cr.right) * 0.5,
                                    y: (cr.top + cr.bottom) * 0.5,
                                },
                                radiusX: dot_r,
                                radiusY: dot_r,
                            },
                            &b,
                        );
                    }
                }
                self.trigger_wave = lay.media.map(|rect| {
                    let (start, end) = resolve_visualizer_duo_colors(
                        self.visualizer_palette,
                        self.art_accent,
                        None,
                        accent_on_bar,
                        self.visualizer_duo,
                    );
                    TriggerWave {
                        rect,
                        playing,
                        start,
                        end,
                        idle: tokens.text,
                    }
                });
                if let (Some(t), Some(tr)) = (active_timer, lay.timer) {
                    let fg = if t.finished { tokens.danger } else { eq_col };
                    surface.draw_tabular_line(
                        &fmt_mmss(t.display_secs),
                        (glass_core::T_CAPTION * ts * s).min(12.5),
                        FontWeight::Bold,
                        TextAlign::Center,
                        rtl,
                        tr,
                        fg,
                    );
                }
                if let Some(tr_r) = lay.transfer {
                    draw_mini_transfer_bar(
                        surface,
                        tr_r.left,
                        (tr_r.top + tr_r.bottom) * 0.5,
                        tr_r.right - tr_r.left,
                        self.transfer_progress_s.value,
                        accent_on_bar,
                    );
                }
                if let (Some((ref code, _)), Some(br)) = (&self.layout_flash, lay.layout_badge) {
                    draw_layout_inline_badge(surface, br, code, layout_t, accent_on_bar, ts * s);
                }
            }
        }
        self.last_inline_rect = pr;
        pill_w
    }
}
