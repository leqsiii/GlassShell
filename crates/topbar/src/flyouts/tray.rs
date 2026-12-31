//! Hidden tray icons flyout: drawing and clicks.

use super::*;

impl FlyoutState {
    /// Tells tray apps where the pointer is, as `TopBarState::hover_tray_icon` does for the bar.
    /// `x_px` and `y_px` are in this window.
    pub(super) fn tell_tray_hover(
        &mut self,
        before: Option<TrayIconKey>,
        now: Option<TrayIconKey>,
        x_px: i32,
        y_px: i32,
    ) {
        let rect = match self.kind {
            FlyoutKind::SystemTray {
                cols,
                hovered: Some(idx),
                ..
            } => self.tray_cell_screen_rect(cols, idx),
            _ => [0; 4],
        };
        let (sx, sy) = (self.win_x_px + x_px, self.win_y_px + y_px);
        let Some(ref mut send) = self.tray_dispatcher else {
            return;
        };
        if before != now {
            if let Some(key) = before {
                send(key, TrayMouseEvent::HoverEnd, sx, sy, [0; 4]);
            }
            if let Some(key) = now {
                send(key, TrayMouseEvent::HoverStart, sx, sy, rect);
            }
        }
        if let Some(key) = now {
            send(key, TrayMouseEvent::Move, sx, sy, rect);
        }
    }

    pub(super) fn end_tray_hover(&mut self) {
        if let FlyoutKind::SystemTray {
            ref icons, hovered, ..
        } = self.kind
        {
            let before = hovered.and_then(|idx| icons.get(idx)).map(|it| it.key);
            self.tell_tray_hover(before, None, 0, 0);
        }
    }

    /// Draws the panel. `false` leaves the frame unpresented.
    pub(super) unsafe fn render_tray(&self, paint: &PanelPaint) -> bool {
        let FlyoutKind::SystemTray {
            icons,
            hidden_apps,
            cols,
            hovered_hidden,
            hovered,
            ..
        } = &self.kind
        else {
            return true;
        };
        let PanelPaint {
            ctx,
            tokens,
            text_b,
            sub_b,
            idle_b,
            accent_b,
            white_b,
            font_sm,
            font_badge,
            draw_text,
            draw_sep,
            ..
        } = *paint;
        if icons.is_empty() {
            draw_text(
                self.lang.t("tray.none_hidden"),
                font_sm,
                D2D_RECT_F {
                    left: 12.0,
                    top: TRAY_GRID_PAD + 4.0,
                    right: self.width - 12.0,
                    bottom: TRAY_GRID_PAD + 30.0,
                },
                sub_b,
            );
        } else {
            for (i, item) in icons.iter().take(TRAY_MAX_ICONS).enumerate() {
                let cell = tray_cell_rect(*cols, i);
                let hover_r = D2D_RECT_F {
                    left: cell.left + 2.0,
                    top: cell.top + 2.0,
                    right: cell.right - 2.0,
                    bottom: cell.bottom - 2.0,
                };
                if *hovered == Some(i) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: hover_r,
                            radiusX: tokens.radii.control,
                            radiusY: tokens.radii.control,
                        },
                        idle_b,
                    );
                }
                let icon_sz = 20.0_f32;
                let ix = cell.left + (TRAY_CELL_SIZE - icon_sz) * 0.5;
                let iy = cell.top + (TRAY_CELL_SIZE - icon_sz) * 0.5;
                let dest = D2D_RECT_F {
                    left: ix,
                    top: iy,
                    right: ix + icon_sz,
                    bottom: iy + icon_sz,
                };
                if let Some(Some(bmp)) = self.tray_bitmaps.get(&(item.key, item.icon_revision)) {
                    let src = D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: bmp.width as f32,
                        bottom: bmp.height as f32,
                    };
                    ctx.DrawBitmap(
                        &bmp.bitmap,
                        Some(&dest),
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        Some(&src),
                        None,
                    );
                } else {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: ix + icon_sz * 0.5,
                                y: iy + icon_sz * 0.5,
                            },
                            radiusX: tokens.radii.control,
                            radiusY: tokens.radii.control,
                        },
                        accent_b,
                    );
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: ix + icon_sz * 0.5,
                                y: iy + icon_sz * 0.5,
                            },
                            radiusX: 2.5,
                            radiusY: 2.5,
                        },
                        white_b,
                    );
                }
            }
        }

        // Only shown if the user explicitly tucked a window via Dock's "Hide Window" menu
        if !hidden_apps.is_empty() {
            let mut y = tray_grid_bottom_y(*cols, icons.len()) + 4.0;
            draw_sep(y);
            y += 6.0;
            let hdr = format!(
                "{} ({})",
                self.lang.t("tray.hidden_windows"),
                hidden_apps.len()
            );
            draw_text(
                &hdr,
                font_sm,
                D2D_RECT_F {
                    left: 12.0,
                    top: y,
                    right: self.width - 78.0,
                    bottom: y + 18.0,
                },
                sub_b,
            );
            let all_btn_r = D2D_RECT_F {
                left: self.width - 74.0,
                top: y - 1.0,
                right: self.width - 10.0,
                bottom: y + 19.0,
            };
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: all_btn_r,
                    radiusX: tokens.radii.sm,
                    radiusY: tokens.radii.sm,
                },
                idle_b,
            );
            draw_text(self.lang.t("common.all"), font_badge, all_btn_r, text_b);
            y += 22.0;
            for (i, app) in hidden_apps.iter().take(HIDDEN_ROWS_MAX).enumerate() {
                let row_r = D2D_RECT_F {
                    left: 8.0,
                    top: y,
                    right: self.width - 8.0,
                    bottom: y + 32.0,
                };
                if *hovered_hidden == Some(i) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: row_r,
                            radiusX: tokens.radii.control,
                            radiusY: tokens.radii.control,
                        },
                        idle_b,
                    );
                }
                let icon_dest = D2D_RECT_F {
                    left: 14.0,
                    top: y + 6.0,
                    right: 34.0,
                    bottom: y + 26.0,
                };
                let cached_icon = self.app_icons.try_borrow_mut().ok().and_then(|mut c| {
                    c.get(&app.exe_path)
                        .and_then(|opt| opt.as_ref().map(|b| (b.bitmap.clone(), b.width, b.height)))
                });
                if let Some((bmp_ref, bmp_w, bmp_h)) = cached_icon {
                    let src = D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: bmp_w as f32,
                        bottom: bmp_h as f32,
                    };
                    ctx.DrawBitmap(
                        &bmp_ref,
                        Some(&icon_dest),
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        Some(&src),
                        None,
                    );
                }
                let short_t: String = if app.title.chars().count() > 20 {
                    let mut s: String = app.title.chars().take(19).collect();
                    s.push('…');
                    s
                } else {
                    app.title.clone()
                };
                draw_text(
                    &short_t,
                    font_sm,
                    D2D_RECT_F {
                        left: 40.0,
                        top: y + 4.0,
                        right: self.width - 12.0,
                        bottom: y + 28.0,
                    },
                    text_b,
                );
                y += 34.0;
            }
        }
        true
    }

    pub(super) fn click_tray(&mut self, x: f32, y: f32) {
        let FlyoutKind::SystemTray {
            icons,
            hidden_apps,
            cols,
            ..
        } = &mut self.kind
        else {
            return;
        };
        // Only handle hidden windows section if any exist (tray grid icons dispatch directly in wnd_proc!)
        if !hidden_apps.is_empty() {
            let hdr_y = tray_grid_bottom_y(*cols, icons.len()) + 10.0;
            if y >= hdr_y - 2.0 && y <= hdr_y + 20.0 && x >= self.width - 76.0 {
                restore_all_hidden_tray_windows();
                self.outcome = FlyoutOutcome::HiddenShelfChanged;
                self.closed = true;
                return;
            }
            let hidden_start = hdr_y + 22.0;
            let hidden_vis = hidden_apps.len().min(HIDDEN_ROWS_MAX);
            let hidden_end = hidden_start + hidden_vis as f32 * 34.0;
            if y >= hidden_start && y < hidden_end {
                let idx = ((y - hidden_start) / 34.0) as usize;
                if let Some(app) = hidden_apps.get(idx) {
                    restore_window_from_tray(app.hwnd);
                    self.outcome = FlyoutOutcome::HiddenShelfChanged;
                    self.closed = true;
                }
            }
        }
    }
}
