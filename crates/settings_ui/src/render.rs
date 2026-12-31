//! Drawing the Settings window.

use super::*;

impl SettingsState {
    pub(super) fn render(&mut self) {
        let jump_scroll = self.render_pass();
        if let Some(target_abs_y) = jump_scroll {
            self.pending_scroll_to_setting = None;
            self.snap_scroll((target_abs_y - 18.0).clamp(0.0, self.max_scroll));
            let _ = self.render_pass();
        } else if self.pending_scroll_to_setting.is_some() {
            self.pending_scroll_to_setting = None;
        }
    }

    pub(super) fn render_pass(&mut self) -> Option<f32> {
        self.controls.clear();
        self.sliders.clear();
        self.scrollbar_rect = None;

        let tokens = DesignTokens::solid_window(&self.config.theme);
        let lang = detect_os_lang(&self.config.general.language);
        let rtl = lang.is_rtl();
        let focused_target = self.focused_target();

        let side_width = side_w(self.config.theme.text_scale);
        let (side_x0, side_x1, cx0, cx1) = if rtl {
            let sx0 = self.w - side_width;
            let sx1 = self.w - 2.0;
            (sx0, sx1, 22.0, sx0 - 22.0)
        } else {
            let sx0 = 2.0;
            let sx1 = side_width;
            (sx0, sx1, side_width + 22.0, self.w - 22.0)
        };
        let sep_x = if rtl { side_x0 } else { side_x1 };

        self.surface
            .set_pointer(self.hover_pos.filter(|_| tokens.motion.enabled));
        let frame = self.surface.begin_frame_guard();
        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        let jump_target_y = unsafe {
            let ctx = &self.surface.d2d_ctx;
            let mut root_prev_xform = Matrix3x2::identity();
            let has_open_offset = open_t < 0.999;
            if has_open_offset {
                ctx.GetTransform(&mut root_prev_xform);
                let dy = 8.0 * (1.0 - open_t);
                ctx.SetTransform(&(Matrix3x2::translation(0.0, dy) * root_prev_xform));
            }
            let Ok(bg_b) = self
                .surface
                .get_or_create_brush(tokens.window_glass(SurfaceRole::ReadingPane))
            else {
                if has_open_offset {
                    ctx.SetTransform(&root_prev_xform);
                }
                return None;
            };
            let Ok(side_b) = self
                .surface
                .get_or_create_brush(tokens.window_glass(SurfaceRole::WindowSidebar))
            else {
                if has_open_offset {
                    ctx.SetTransform(&root_prev_xform);
                }
                return None;
            };
            let Ok(div_b) = self.surface.get_or_create_brush(tokens.divider) else {
                if has_open_offset {
                    ctx.SetTransform(&root_prev_xform);
                }
                return None;
            };
            let Ok(hover_b) = self.surface.get_or_create_brush(tokens.surface_hover) else {
                if has_open_offset {
                    ctx.SetTransform(&root_prev_xform);
                }
                return None;
            };

            let win_r = self.settings_window_radius_dip();
            let outer = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 1.0,
                    top: 1.0,
                    right: self.w - 1.0,
                    bottom: self.h - 1.0,
                },
                radiusX: win_r,
                radiusY: win_r,
            };
            // Single-layer non-overlapping backdrop fills (zero alpha stacking between sidebar & content).
            let (side_clip, main_clip) = if rtl {
                (
                    D2D_RECT_F {
                        left: sep_x,
                        top: 0.0,
                        right: self.w,
                        bottom: self.h,
                    },
                    D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: sep_x,
                        bottom: self.h,
                    },
                )
            } else {
                (
                    D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: sep_x,
                        bottom: self.h,
                    },
                    D2D_RECT_F {
                        left: sep_x,
                        top: 0.0,
                        right: self.w,
                        bottom: self.h,
                    },
                )
            };
            ctx.PushAxisAlignedClip(&side_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            ctx.FillRoundedRectangle(&outer, &side_b);
            ctx.PopAxisAlignedClip();
            ctx.PushAxisAlignedClip(&main_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            ctx.FillRoundedRectangle(&outer, &bg_b);
            ctx.PopAxisAlignedClip();
            ctx.DrawLine(
                D2D_POINT_2F { x: sep_x, y: 2.0 },
                D2D_POINT_2F {
                    x: sep_x,
                    y: self.h - 2.0,
                },
                &div_b,
                1.0,
                None,
            );
            ctx.DrawRoundedRectangle(&outer, &div_b, 1.0, None);

            // Authentic 3-dot macOS traffic lights (Resizable: × − ⤢ on group hover, dimmed unfocused)
            let tl_y = 16.0_f32;
            let tl_origin = if rtl {
                D2D_POINT_2F {
                    x: side_x1 - 16.0 - 52.0,
                    y: tl_y,
                }
            } else {
                D2D_POINT_2F {
                    x: side_x0 + 16.0,
                    y: tl_y,
                }
            };
            self.tl_group_rect = D2D_RECT_F {
                left: tl_origin.x - 4.0,
                top: tl_origin.y - 4.0,
                right: tl_origin.x + 56.0,
                bottom: tl_origin.y + 16.0,
            };
            let mk_dot_r = |i: f32| {
                let cx = tl_origin.x + 6.0 + i * 20.0;
                let cy = tl_origin.y + 6.0;
                D2D_RECT_F {
                    left: cx - 8.0,
                    top: cy - 8.0,
                    right: cx + 8.0,
                    bottom: cy + 8.0,
                }
            };
            self.tl_close_rect = mk_dot_r(0.0);
            self.tl_min_rect = mk_dot_r(1.0);
            self.tl_max_rect = mk_dot_r(2.0);
            let tl_hovered = self
                .hover_pos
                .map(|(hx, hy)| {
                    hx >= self.tl_group_rect.left
                        && hx <= self.tl_group_rect.right
                        && hy >= self.tl_group_rect.top
                        && hy <= self.tl_group_rect.bottom
                })
                .unwrap_or(false);
            draw_traffic_lights(
                &self.surface,
                tl_origin,
                TrafficLightKind::Resizable,
                self.window_focused,
                tl_hovered,
                tokens.dark,
            );
            self.controls.push(HitControl {
                rect: self.tl_close_rect,
                action: ControlAction::Close,
                focusable: false,
            });
            self.controls.push(HitControl {
                rect: self.tl_min_rect,
                action: ControlAction::Minimize,
                focusable: false,
            });
            self.controls.push(HitControl {
                rect: self.tl_max_rect,
                action: ControlAction::ToggleMaximize,
                focusable: false,
            });

            // Sidebar search field (`Ctrl+F`)
            let search_r = D2D_RECT_F {
                left: side_x0 + 12.0,
                top: 42.0,
                right: side_x1 - 12.0,
                bottom: 42.0 + tokens.metrics.input_height.clamp(28.0, 32.0),
            };
            let search_hov = self
                .hover_pos
                .map(|(hx, hy)| {
                    hx >= search_r.left
                        && hx <= search_r.right
                        && hy >= search_r.top
                        && hy <= search_r.bottom
                })
                .unwrap_or(false);
            let search_focused_ring = matches!(
                focused_target,
                Some(FocusTarget::Control(idx)) if idx == self.controls.len()
            );
            let clear_rect_opt = draw_search_field(
                &self.surface,
                search_r,
                &self.search_query,
                lang.t("settings.search_placeholder"),
                self.search_focused,
                true,
                ControlState {
                    hovered: search_hov,
                    focused: search_focused_ring,
                    ..ControlState::normal()
                },
                &tokens,
                1.0,
                rtl,
            );
            if let Some(clr_r) = clear_rect_opt {
                self.controls.push(HitControl {
                    rect: clr_r,
                    action: ControlAction::ClearSearch,
                    focusable: false,
                });
            }
            self.controls.push(HitControl {
                rect: search_r,
                action: ControlAction::FocusSearch,
                focusable: true,
            });

            let side_list_top = search_r.bottom + 10.0;
            let side_list_bottom = self.h - 36.0;
            // Scrollable grouped sidebar categories with spring-animated floating glass active pill
            let side_clip = D2D_RECT_F {
                left: side_x0 + 2.0,
                top: side_list_top,
                right: side_x1 - 2.0,
                bottom: side_list_bottom,
            };
            ctx.PushAxisAlignedClip(&side_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let row_h = (29.0 * tokens.density_scale).clamp(27.0, 34.0);
            let searching = !self.search_query.trim().is_empty();
            let motion = self.motion_tokens();

            // Precompute target content-space Y for the active tab so the floating glass pill
            // glides smoothly behind the icons and labels.
            let mut active_rel_y = 0.0_f32;
            {
                let mut rel_y = 0.0_f32;
                for (g_idx, &group) in SidebarGroup::ALL.iter().enumerate() {
                    if g_idx > 0 {
                        rel_y += SIDEBAR_GROUP_GAP;
                    }
                    for &tab in group.tabs() {
                        if tab == self.tab {
                            active_rel_y = rel_y;
                        }
                        rel_y += row_h + 2.0;
                    }
                }
            }
            if !self.sidebar_pill_initialized || !motion.enabled {
                self.sidebar_pill_y.snap(active_rel_y);
                self.sidebar_pill_initialized = true;
            } else {
                self.sidebar_pill_y.set_target(active_rel_y);
            }

            let side_origin_y = side_list_top - self.sidebar_scroll_y + 2.0;
            let pill_top = side_origin_y + self.sidebar_pill_y.value;
            let pill_mid = pill_top + row_h * 0.5;
            if !searching {
                let stretch = if motion.enabled {
                    (self.sidebar_pill_y.velocity.abs() * 0.0035).clamp(0.0, 2.4)
                } else {
                    0.0
                };
                let pill_r = D2D_RECT_F {
                    left: side_x0 + 10.0,
                    top: pill_top - stretch * 0.5,
                    right: side_x1 - 10.0,
                    bottom: pill_top + row_h + stretch * 0.5,
                };
                if pill_r.bottom >= side_list_top - 4.0 && pill_r.top <= side_list_bottom + 4.0 {
                    draw_floating_glass_pill(
                        &self.surface,
                        pill_r,
                        tokens.radii.control,
                        &tokens,
                        true,
                        1.0,
                    );
                }
            }

            let mut sy = side_origin_y;
            let side_start_y = sy;
            for (g_idx, &group) in SidebarGroup::ALL.iter().enumerate() {
                if g_idx > 0 {
                    sy += SIDEBAR_GROUP_GAP;
                }
                for &tab in group.tabs() {
                    let r = D2D_RECT_F {
                        left: side_x0 + 10.0,
                        top: sy,
                        right: side_x1 - 10.0,
                        bottom: sy + row_h,
                    };
                    if r.bottom >= side_list_top && r.top <= side_list_bottom {
                        let active = self.tab == tab && !searching;
                        let hov = !active
                            && self
                                .hover_pos
                                .map(|(hx, hy)| {
                                    hx >= r.left
                                        && hx <= r.right
                                        && hy >= r.top.max(side_list_top)
                                        && hy <= r.bottom.min(side_list_bottom)
                                })
                                .unwrap_or(false);
                        let pressed_row = !active
                            && self
                                .pressed_pos
                                .map(|(px, py)| {
                                    px >= r.left
                                        && px <= r.right
                                        && py >= r.top.max(side_list_top)
                                        && py <= r.bottom.min(side_list_bottom)
                                })
                                .unwrap_or(false);
                        if pressed_row {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: r,
                                radiusX: tokens.radii.control,
                                radiusY: tokens.radii.control,
                            };
                            let press_c = color_with_alpha(tokens.surface_hover, 1.65);
                            if let Ok(pb) = self.surface.get_or_create_brush(press_c) {
                                ctx.FillRoundedRectangle(&rr, &pb);
                            }
                        } else if hov {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: r,
                                radiusX: tokens.radii.control,
                                radiusY: tokens.radii.control,
                            };
                            ctx.FillRoundedRectangle(&rr, &hover_b);
                            draw_hover_glint(&self.surface, r, tokens.radii.control, &tokens, 1.0);
                        }

                        // Strict 20x20 DIP optical icon slot centered horizontally at +20 DIP
                        let icon_cx = if rtl { r.right - 20.0 } else { r.left + 20.0 };
                        let icon_cy = (r.top + r.bottom) * 0.5;
                        draw_sidebar_tab_tile(&self.surface, tab, icon_cx, icon_cy);

                        // "New" is shown only next to a name that stays whole.
                        let badge_w = if tab == SettingsTab::Music && !active {
                            let measure = |text: &str, size: f32, weight: FontWeight| {
                                self.cached_font(size, weight, TextAlign::Leading, rtl)
                                    .map_or(0.0, |f| self.surface.measure_text_width(text, &f))
                            };
                            let badge = lang.t("common.new");
                            let size = tokens.typography.badge;
                            let w = (measure(badge, size, FontWeight::Bold) + 12.0).max(36.0);
                            let name = measure(
                                tab.label(lang),
                                tokens.typography.body,
                                FontWeight::Medium,
                            );
                            (46.0 + name + 8.0 + w + 8.0 <= r.right - r.left).then_some(w)
                        } else {
                            None
                        };
                        let badge_pad = badge_w.map_or(0.0, |w| w + 8.0);
                        let lbl_r = if rtl {
                            D2D_RECT_F {
                                left: r.left + 8.0 + badge_pad,
                                top: r.top,
                                right: r.right - 38.0,
                                bottom: r.bottom,
                            }
                        } else {
                            D2D_RECT_F {
                                left: r.left + 38.0,
                                top: r.top,
                                right: r.right - 8.0 - badge_pad,
                                bottom: r.bottom,
                            }
                        };
                        draw_line(
                            &self.surface,
                            tab.label(lang),
                            tokens.typography.body,
                            FontWeight::Medium,
                            TextAlign::Leading,
                            rtl,
                            lbl_r,
                            // The label turns white as the selection slides under it.
                            if !searching && (pill_mid - icon_cy).abs() < row_h * 0.5 {
                                tokens.accent_text
                            } else {
                                tokens.text
                            },
                        );
                        if let Some(badge_w) = badge_w {
                            let badge_h = 16.0;
                            let badge_y = (r.top + r.bottom - badge_h) * 0.5;
                            let br = if rtl {
                                D2D_RECT_F {
                                    left: r.left + 8.0,
                                    top: badge_y,
                                    right: r.left + 8.0 + badge_w,
                                    bottom: badge_y + badge_h,
                                }
                            } else {
                                D2D_RECT_F {
                                    left: r.right - 8.0 - badge_w,
                                    top: badge_y,
                                    right: r.right - 8.0,
                                    bottom: badge_y + badge_h,
                                }
                            };
                            draw_mini_badge(
                                &self.surface,
                                br,
                                lang.t("common.new"),
                                StatusTone::Accent,
                                &tokens,
                                1.0,
                                rtl,
                            );
                        } else if tab == SettingsTab::UpdatesAbout
                            && (self.latest_release.is_some() || self.staged_install.is_some())
                        {
                            // Subtle indicator dot when an update is available/ready even if dismissed.
                            let dot_x = if rtl { r.left + 14.0 } else { r.right - 14.0 };
                            let dot_y = (r.top + r.bottom) * 0.5;
                            if let Ok(acc_b) = self.surface.get_or_create_brush(tokens.accent) {
                                self.surface.d2d_ctx.FillEllipse(
                                    &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                                        point:
                                            windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F {
                                                x: dot_x,
                                                y: dot_y,
                                            },
                                        radiusX: 3.5,
                                        radiusY: 3.5,
                                    },
                                    &acc_b,
                                );
                            }
                        }

                        let ctrl_idx = self.controls.len();
                        if matches!(focused_target, Some(FocusTarget::Control(fi)) if fi == ctrl_idx)
                        {
                            draw_focus_ring(&self.surface, r, tokens.radii.control, &tokens, 1.0);
                        }

                        if r.bottom > side_list_top && r.top < side_list_bottom {
                            self.controls.push(HitControl {
                                rect: D2D_RECT_F {
                                    top: r.top.max(side_list_top),
                                    bottom: r.bottom.min(side_list_bottom),
                                    ..r
                                },
                                action: ControlAction::SelectTab(tab),
                                focusable: true,
                            });
                        }
                    }
                    sy += row_h + 2.0;
                }
            }
            ctx.PopAxisAlignedClip();
            let side_total_h = (sy - side_start_y + 4.0).max(0.0);
            let side_vis_h = (side_list_bottom - side_list_top).max(1.0);
            self.sidebar_max_scroll = (side_total_h - side_vis_h).max(0.0);
            self.sidebar_scroll_y = self.sidebar_scroll_y.clamp(0.0, self.sidebar_max_scroll);

            // Borderless status line at very bottom of LEFT sidebar (Card 5A: ● All settings active)
            let snap_footer = self.current_snapshot();
            let draft_diff = self.draft_mgr.compute_change_set(&snap_footer);
            let can_act = matches!(
                self.draft_mgr.apply_state,
                ApplyBarState::Dirty { .. } | ApplyBarState::Failed
            );
            let show_actions = can_act || self.draft_mgr.apply_state == ApplyBarState::Applying;
            let status_dot_col = match self.draft_mgr.apply_state {
                ApplyBarState::Dirty { .. } => tokens.warning,
                ApplyBarState::Failed => tokens.danger,
                ApplyBarState::Applying => tokens.accent,
                _ => tokens.success,
            };
            let sidebar_status_txt = match self.draft_mgr.apply_state {
                ApplyBarState::Dirty { count } => {
                    lang.t("set.unsaved_n").replace("{n}", &count.to_string())
                }
                ApplyBarState::Applying => lang.t("set.applying_changes").to_string(),
                ApplyBarState::Failed => lang.t("set.apply_failed").to_string(),
                _ => {
                    if self.status_msg.is_empty() {
                        lang.t("set.all_active").to_string()
                    } else {
                        self.status_msg.clone()
                    }
                }
            };
            let st_cy = self.h - 19.0;
            let dot_cx = if rtl { side_x1 - 18.0 } else { side_x0 + 18.0 };
            if let Ok(db) = self.surface.get_or_create_brush(status_dot_col) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: dot_cx,
                            y: st_cy,
                        },
                        radiusX: 3.2,
                        radiusY: 3.2,
                    },
                    &db,
                );
            }
            let st_r = if rtl {
                D2D_RECT_F {
                    left: side_x0 + 12.0,
                    top: st_cy - 10.0,
                    right: dot_cx - 8.0,
                    bottom: st_cy + 10.0,
                }
            } else {
                D2D_RECT_F {
                    left: dot_cx + 8.0,
                    top: st_cy - 10.0,
                    right: side_x1 - 12.0,
                    bottom: st_cy + 10.0,
                }
            };
            draw_line(
                &self.surface,
                &sidebar_status_txt,
                tokens.typography.caption,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
                st_r,
                tokens.text_secondary,
            );

            // Right content header: page title + circular 28×28 DIP Reset Section (↺) button
            let page_title = if searching {
                lang.t("settings.search_results")
            } else {
                self.tab.label(lang)
            };
            let show_reset_btn = !searching && !matches!(self.tab, SettingsTab::Spaces);
            let rst_sz = 28.0_f32;
            let rst_r = if rtl {
                D2D_RECT_F {
                    left: cx0,
                    top: 11.0,
                    right: cx0 + rst_sz,
                    bottom: 11.0 + rst_sz,
                }
            } else {
                D2D_RECT_F {
                    left: cx1 - rst_sz,
                    top: 11.0,
                    right: cx1,
                    bottom: 11.0 + rst_sz,
                }
            };
            let title_right_edge = if show_reset_btn && !rtl {
                rst_r.left - 10.0
            } else {
                cx1
            };
            let title_left_edge = if show_reset_btn && rtl {
                rst_r.right + 10.0
            } else {
                cx0
            };
            draw_line(
                &self.surface,
                page_title,
                tokens.typography.page_title,
                FontWeight::Bold,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    left: title_left_edge,
                    top: 12.0,
                    right: title_right_edge,
                    bottom: HEADER_H - 10.0,
                },
                tokens.text,
            );
            let mut reset_tip = false;
            if show_reset_btn {
                let rst_hov = self
                    .hover_pos
                    .map(|(hx, hy)| {
                        hx >= rst_r.left
                            && hx <= rst_r.right
                            && hy >= rst_r.top
                            && hy <= rst_r.bottom
                    })
                    .unwrap_or(false);
                let rcx = (rst_r.left + rst_r.right) * 0.5;
                let rcy = (rst_r.top + rst_r.bottom) * 0.5;
                let el = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: rcx, y: rcy },
                    radiusX: rst_sz * 0.5,
                    radiusY: rst_sz * 0.5,
                };
                let fill = tokens.frosted(
                    if rst_hov {
                        tokens.surface_hover
                    } else {
                        tokens.pill_glass_bg
                    },
                    rst_hov,
                    1.0,
                );
                if let Ok(fb) = self.surface.get_or_create_brush(fill) {
                    ctx.FillEllipse(&el, &fb);
                }
                if let Ok(bb) = self.surface.get_or_create_brush(tokens.pill_glass_border) {
                    ctx.DrawEllipse(&el, &bb, 0.9, None);
                }
                draw_glass_sheen(&self.surface, rst_r, rst_sz * 0.5, &tokens, false, 1.0);
                draw_specular_rim(&self.surface, rst_r, rst_sz * 0.5, &tokens, 0.72);
                if rst_hov {
                    draw_hover_glint(&self.surface, rst_r, rst_sz * 0.5, &tokens, 1.0);
                }
                let _ = draw_vec_reset_ccw(
                    &self.surface,
                    rcx,
                    rcy,
                    13.0,
                    if rst_hov {
                        tokens.text
                    } else {
                        tokens.text_secondary
                    },
                );
                reset_tip = rst_hov;
                self.controls.push(HitControl {
                    rect: rst_r,
                    action: ControlAction::ResetSection(self.tab),
                    focusable: true,
                });
            }
            // The header line shows only while content is scrolled under it.
            if self.scroll_y > 0.5 {
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: cx0,
                        y: HEADER_H,
                    },
                    D2D_POINT_2F {
                        x: cx1,
                        y: HEADER_H,
                    },
                    &div_b,
                    0.8,
                    None,
                );
            }

            // Scrollable right content viewport (+64 DIP extra space when clean — zero overlapping footer!)
            let active_footer_h = if show_actions { 58.0_f32 } else { 0.0_f32 };
            let clip_left = if rtl { 4.0 } else { side_width + 4.0 };
            let clip_right = if rtl { side_x0 - 4.0 } else { self.w - 4.0 };
            let footer_top = self.h - active_footer_h - 10.0;
            let clip_rect = D2D_RECT_F {
                left: clip_left,
                top: CONTENT_TOP,
                right: clip_right,
                bottom: (footer_top - 2.0).max(CONTENT_TOP + 1.0),
            };
            ctx.PushAxisAlignedClip(&clip_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let tab_raw = self.tab_transition_spring.value;
            let tab_alpha = tab_raw.clamp(0.0, 1.0);
            let mut tab_prev_xform = Matrix3x2::identity();
            let has_tab_slide = (1.0 - tab_raw).abs() > 0.001;
            if has_tab_slide {
                ctx.GetTransform(&mut tab_prev_xform);
                let slide_y = 14.0 * self.tab_transition_dir * (1.0 - tab_raw);
                let scale = (0.986 + 0.014 * tab_raw).clamp(0.97, 1.015);
                let pivot_x = (cx0 + cx1) * 0.5;
                let pivot_y = (CONTENT_TOP + footer_top) * 0.5;
                let scale_mat = Matrix3x2 {
                    M11: scale,
                    M12: 0.0,
                    M21: 0.0,
                    M22: scale,
                    M31: 0.0,
                    M32: 0.0,
                };
                let mat = Matrix3x2::translation(-pivot_x, -pivot_y)
                    * scale_mat
                    * Matrix3x2::translation(pivot_x, pivot_y + slide_y)
                    * tab_prev_xform;
                ctx.SetTransform(&mat);
            }
            let tab_layer = self.surface.push_opacity_layer(tab_alpha, clip_rect);

            let mut controls = Vec::new();
            let mut sliders = Vec::new();
            let mut module_row_rects = Vec::new();
            let ctrl_offset = self.controls.len();
            let slider_offset = self.sliders.len();
            let res = render_tab_content(
                self,
                &mut controls,
                &mut sliders,
                &mut module_row_rects,
                &tokens,
                lang,
                cx0,
                cx1,
                ctrl_offset,
                slider_offset,
                focused_target,
            );
            drop(tab_layer);
            if has_tab_slide {
                ctx.SetTransform(&tab_prev_xform);
            }

            self.max_scroll = (res.content_h - res.visible_h).max(0.0);
            self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
            if self.scroll_spring.target > self.max_scroll {
                self.scroll_spring.set_target(self.max_scroll);
            }

            ctx.PopAxisAlignedClip();

            let page_top = view_top(self);
            // Soft top scroll dissolve when scrolled down
            if self.scroll_y > 1.0 {
                let top_fade = D2D_RECT_F {
                    left: clip_left,
                    top: page_top,
                    right: clip_right,
                    bottom: page_top + 16.0,
                };
                if let Ok(fg) = self.surface.get_or_create_vertical_gradient(
                    color_with_alpha(tokens.bg_primary, 0.92),
                    color_with_alpha(tokens.bg_primary, 0.0),
                    top_fade.top,
                    top_fade.bottom,
                ) {
                    ctx.FillRectangle(&top_fade, &fg);
                }
            }

            // Light bottom scroll dissolve only when more content lies below the viewport.
            if self.scroll_y < self.max_scroll - 1.0 {
                let bot_fade_top = (footer_top - 22.0).max(page_top);
                let bot_fade = D2D_RECT_F {
                    left: clip_left,
                    top: bot_fade_top,
                    right: clip_right,
                    bottom: (footer_top - 2.0).max(bot_fade_top + 1.0),
                };
                if let Ok(bfg) = self.surface.get_or_create_vertical_gradient(
                    color_with_alpha(tokens.bg_primary, 0.0),
                    color_with_alpha(tokens.bg_primary, 0.65),
                    bot_fade.top,
                    bot_fade.bottom,
                ) {
                    ctx.FillRectangle(&bot_fade, &bfg);
                }
            }

            self.controls.extend(controls);
            self.sliders.extend(sliders);
            self.module_row_rects = module_row_rects;

            // Interactive vertical scrollbar thumb
            if self.max_scroll > 1.0 {
                let bar_h = (res.visible_h * (res.visible_h / res.content_h))
                    .clamp(28.0_f32.min(res.visible_h.max(1.0)), res.visible_h.max(1.0));
                let frac = self.scroll_y / self.max_scroll;
                let bar_top = page_top + (res.visible_h - bar_h) * frac;
                let bar_r = if rtl {
                    D2D_RECT_F {
                        left: 5.0,
                        top: bar_top,
                        right: 10.0,
                        bottom: bar_top + bar_h,
                    }
                } else {
                    D2D_RECT_F {
                        left: self.w - 10.0,
                        top: bar_top,
                        right: self.w - 5.0,
                        bottom: bar_top + bar_h,
                    }
                };
                self.scrollbar_rect = Some(bar_r);
                let sb_hov = self
                    .hover_pos
                    .map(|(hx, hy)| {
                        hx >= bar_r.left - 3.0
                            && hx <= bar_r.right + 3.0
                            && hy >= bar_r.top
                            && hy <= bar_r.bottom
                    })
                    .unwrap_or(false)
                    || self.dragging_scrollbar.is_some();
                let sb_col = if sb_hov { tokens.muted } else { tokens.border };
                if let Ok(sb_b) = self.surface.get_or_create_brush(sb_col) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: bar_r,
                            radiusX: 2.5,
                            radiusY: 2.5,
                        },
                        &sb_b,
                    );
                }
            }

            // Dirty/Apply action bar visible ONLY when there are unapplied changes!
            let bar_r = D2D_RECT_F {
                left: cx0,
                top: footer_top + 6.0,
                right: cx1,
                bottom: self.h - 8.0,
            };
            let action_target = if show_actions { 1.0 } else { 0.0 };
            if !motion.enabled {
                self.footer_actions_spring.snap(action_target);
            } else {
                self.footer_actions_spring.set_target(action_target);
            }
            if show_actions {
                let status_text = match self.draft_mgr.apply_state {
                    ApplyBarState::Dirty { count } => {
                        let count_str = if count == 1 {
                            lang.t("set.unsaved_one").to_string()
                        } else {
                            format!("{count} {}", lang.t("set.unsaved_many"))
                        };
                        if draft_diff.restart_required {
                            format!("{count_str} · {}", lang.t("set.restart_required"))
                        } else {
                            count_str
                        }
                    }
                    ApplyBarState::Applying => lang.t("set.applying_changes").to_string(),
                    ApplyBarState::Failed => self
                        .draft_mgr
                        .last_error
                        .clone()
                        .unwrap_or_else(|| lang.t("set.apply_failed").to_string()),
                    _ => String::new(),
                };
                let discard_lbl = lang.t("set.discard_changes");
                let apply_lbl = lang.t("set.apply_changes");
                let changes = self.draft_mgr.diff_items(&snap_footer, lang).len();
                let review_lbl = if can_act && changes > 0 {
                    format!("{} ({changes})", lang.t("set.review"))
                } else {
                    String::new()
                };
                let labels = ApplyBarLabels {
                    status: &status_text,
                    review: &review_lbl,
                    discard: discard_lbl,
                    apply: apply_lbl,
                };
                let est_rects = measure_apply_bar_rects(&self.surface, bar_r, labels, &tokens, rtl);
                let pt_in = |r: D2D_RECT_F| {
                    self.hover_pos
                        .map(|(hx, hy)| {
                            hx >= r.left && hx <= r.right && hy >= r.top && hy <= r.bottom
                        })
                        .unwrap_or(false)
                };
                let pt_pressed = |r: D2D_RECT_F| {
                    self.pressed_pos
                        .map(|(px, py)| {
                            px >= r.left && px <= r.right && py >= r.top && py <= r.bottom
                        })
                        .unwrap_or(false)
                };
                // Tab goes through the buttons in the order they stand.
                let has_review = usize::from(!review_lbl.is_empty());
                let first = self.controls.len();
                let button = |i: usize, r: D2D_RECT_F| ControlState {
                    hovered: can_act && pt_in(r),
                    pressed: can_act && pt_pressed(r),
                    focused: can_act
                        && matches!(focused_target, Some(FocusTarget::Control(fi)) if fi == first + i),
                    disabled: !can_act,
                };
                let bar_rects = draw_apply_changes_bar_animated(
                    &self.surface,
                    bar_r,
                    self.draft_mgr.apply_state,
                    labels,
                    button(0, est_rects.review),
                    button(has_review, est_rects.discard),
                    button(has_review + 1, est_rects.apply),
                    self.footer_actions_spring.value,
                    &tokens,
                    1.0,
                    rtl,
                );

                if can_act {
                    for (rect, action) in [
                        (bar_rects.review, ControlAction::ToggleReviewChanges),
                        (bar_rects.discard, ControlAction::DiscardChanges),
                        (bar_rects.apply, ControlAction::ApplyChanges),
                    ]
                    .into_iter()
                    .skip(1 - has_review)
                    {
                        self.controls.push(HitControl {
                            rect,
                            action,
                            focusable: true,
                        });
                    }
                }
            }

            // Review Changes drawer anchored above ApplyChangesBar
            let mut overlay_controls: Vec<HitControl> = Vec::new();
            if self.draft_mgr.review_open && self.draft_mgr.is_dirty(&snap_footer) {
                let items = self.draft_mgr.diff_items(&snap_footer, lang);
                let visible_rows = items.len().clamp(1, 5);
                let row_h = 40.0;
                let drawer_h = 44.0 + visible_rows as f32 * row_h + 10.0;
                let drawer_r = D2D_RECT_F {
                    left: cx0,
                    top: (bar_r.top - drawer_h - 8.0).max(CONTENT_TOP),
                    right: cx1,
                    bottom: bar_r.top - 8.0,
                };
                let dr_rr = D2D1_ROUNDED_RECT {
                    rect: drawer_r,
                    radiusX: tokens.radii.card,
                    radiusY: tokens.radii.card,
                };
                fill_glass_cutout(
                    &self.surface,
                    &dr_rr,
                    tokens.window_glass(SurfaceRole::ModalSheet),
                );
                draw_sheet_edge(&self.surface, drawer_r, tokens.radii.card, &tokens);

                let close_dr_r = if rtl {
                    D2D_RECT_F {
                        left: drawer_r.left + 12.0,
                        top: drawer_r.top + 8.0,
                        right: drawer_r.left + 38.0,
                        bottom: drawer_r.top + 34.0,
                    }
                } else {
                    D2D_RECT_F {
                        left: drawer_r.right - 38.0,
                        top: drawer_r.top + 8.0,
                        right: drawer_r.right - 12.0,
                        bottom: drawer_r.top + 34.0,
                    }
                };
                let title_dr_r = if rtl {
                    D2D_RECT_F {
                        left: close_dr_r.right + 10.0,
                        top: drawer_r.top + 6.0,
                        right: drawer_r.right - 14.0,
                        bottom: drawer_r.top + 36.0,
                    }
                } else {
                    D2D_RECT_F {
                        left: drawer_r.left + 14.0,
                        top: drawer_r.top + 6.0,
                        right: close_dr_r.left - 10.0,
                        bottom: drawer_r.top + 36.0,
                    }
                };
                draw_line(
                    &self.surface,
                    &format!("{} ({})", lang.t("set.review_changes"), items.len()),
                    tokens.typography.section_heading,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                    title_dr_r,
                    tokens.text,
                );
                let close_dr_hov = self
                    .hover_pos
                    .map(|(hx, hy)| {
                        hx >= close_dr_r.left
                            && hx <= close_dr_r.right
                            && hy >= close_dr_r.top
                            && hy <= close_dr_r.bottom
                    })
                    .unwrap_or(false);
                draw_button(
                    &self.surface,
                    close_dr_r,
                    "×",
                    ButtonVariant::Ghost,
                    ControlState {
                        hovered: close_dr_hov,
                        ..ControlState::normal()
                    },
                    &tokens,
                    1.0,
                    rtl,
                );
                // What the drawer covers takes no clicks. The entries stay, so that the focus index
                // of the others does not move.
                for r in self
                    .controls
                    .iter_mut()
                    .map(|c| &mut c.rect)
                    .chain(self.sliders.iter_mut().map(|s| &mut s.hit_rect))
                    .chain(self.module_row_rects.iter_mut().map(|(_, r)| r))
                {
                    cut_below(r, drawer_r);
                }
                overlay_controls.push(HitControl {
                    rect: close_dr_r,
                    action: ControlAction::CloseReviewChanges,
                    focusable: true,
                });

                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: drawer_r.left + 12.0,
                        y: drawer_r.top + 40.0,
                    },
                    D2D_POINT_2F {
                        x: drawer_r.right - 12.0,
                        y: drawer_r.top + 40.0,
                    },
                    &div_b,
                    0.8,
                    None,
                );

                let mut ry = drawer_r.top + 44.0;
                for (row_idx, item) in items.iter().take(5).enumerate() {
                    let row_r = D2D_RECT_F {
                        left: drawer_r.left + 10.0,
                        top: ry,
                        right: drawer_r.right - 10.0,
                        bottom: ry + row_h - 2.0,
                    };
                    if row_r.bottom > drawer_r.bottom - 4.0 {
                        break;
                    }
                    if row_idx > 0 {
                        draw_inset_row_divider(
                            &self.surface,
                            drawer_r.left + 18.0,
                            drawer_r.right - 18.0,
                            ry - 1.0,
                            &tokens,
                            1.0,
                        );
                    }
                    let row_hov = self
                        .hover_pos
                        .map(|(hx, hy)| {
                            hx >= row_r.left
                                && hx <= row_r.right
                                && hy >= row_r.top
                                && hy <= row_r.bottom
                        })
                        .unwrap_or(false);
                    if row_hov {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: row_r,
                                radiusX: tokens.radii.control,
                                radiusY: tokens.radii.control,
                            },
                            &hover_b,
                        );
                    }
                    let left_txt = format!("{} · {}", item.tab.label(lang), lang.t(item.label_key));
                    let right_txt = if item.requires_restart {
                        format!(
                            "{} → {}  ({})",
                            item.old_value,
                            item.new_value,
                            lang.t("set.restart_required")
                        )
                    } else {
                        format!("{} → {}", item.old_value, item.new_value)
                    };
                    let mid_x = (row_r.left + row_r.right) * 0.52;
                    let (lr, rr_txt) = if rtl {
                        (
                            D2D_RECT_F {
                                left: mid_x,
                                top: row_r.top,
                                right: row_r.right - 10.0,
                                bottom: row_r.bottom,
                            },
                            D2D_RECT_F {
                                left: row_r.left + 10.0,
                                top: row_r.top,
                                right: mid_x - 8.0,
                                bottom: row_r.bottom,
                            },
                        )
                    } else {
                        (
                            D2D_RECT_F {
                                left: row_r.left + 10.0,
                                top: row_r.top,
                                right: mid_x - 8.0,
                                bottom: row_r.bottom,
                            },
                            D2D_RECT_F {
                                left: mid_x,
                                top: row_r.top,
                                right: row_r.right - 10.0,
                                bottom: row_r.bottom,
                            },
                        )
                    };
                    draw_line(
                        &self.surface,
                        &left_txt,
                        tokens.typography.secondary,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                        lr,
                        tokens.text,
                    );
                    draw_line(
                        &self.surface,
                        &right_txt,
                        tokens.typography.caption,
                        FontWeight::SemiBold,
                        TextAlign::Trailing,
                        rtl,
                        rr_txt,
                        if item.requires_restart {
                            tokens.warning
                        } else {
                            tokens.text
                        },
                    );
                    overlay_controls.push(HitControl {
                        rect: row_r,
                        action: ControlAction::JumpToSetting(item.tab, item.setting_id),
                        focusable: true,
                    });
                    ry += row_h;
                }
            }

            if !overlay_controls.is_empty() {
                self.controls.splice(0..0, overlay_controls);
            }

            // Drawn after the page: it hangs from the header over the first card.
            if reset_tip {
                draw_tooltip_bubble(
                    &self.surface,
                    (rst_r.left + rst_r.right) * 0.5,
                    rst_r.bottom,
                    lang.t("settings.reset_section"),
                    false,
                    &tokens,
                    1.0,
                    rtl,
                );
            }

            // Modal Unsaved Changes Close Confirmation Overlay (Card 5C: 45% black scrim + R_POPOVER=24 + ModalSheet 84%)
            if self.draft_mgr.close_confirm_open {
                draw_modal_scrim(&self.surface, outer.rect, tokens.dark);
                let (discard_key, apply_key) = if self.leaving() {
                    ("set.discard_changes", "set.apply_and_go")
                } else {
                    ("set.discard_and_close", "set.apply_and_close")
                };
                // Buttons take the width of their label: translations are much longer than English.
                let btn_font = self.surface.create_font_ex(
                    tokens.typography.body,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    rtl,
                );
                let btn_width = |label: &str, min: f32| {
                    btn_font.as_ref().map_or(min, |f| {
                        (self.surface.measure_text_width(label, f) + 32.0)
                            .ceil()
                            .max(min)
                    })
                };
                let (discard_w, cancel_w, apply_w) = (
                    btn_width(lang.t(discard_key), 112.0),
                    btn_width(lang.t("common.cancel"), 88.0),
                    btn_width(lang.t(apply_key), 124.0),
                );
                let card_w = (discard_w + cancel_w + apply_w + 40.0 + 8.0 + 24.0)
                    .max(408.0)
                    .min(self.w - 48.0);
                let card_h = 168.0_f32;
                let card_r = D2D_RECT_F {
                    left: (self.w - card_w) * 0.5,
                    top: (self.h - card_h) * 0.5,
                    right: (self.w + card_w) * 0.5,
                    bottom: (self.h + card_h) * 0.5,
                };
                let pop_r = (R_POPOVER * tokens.radii.scale).clamp(6.0, R_POPOVER + 8.0);
                let card_rr = D2D1_ROUNDED_RECT {
                    rect: card_r,
                    radiusX: pop_r,
                    radiusY: pop_r,
                };
                fill_glass_cutout(
                    &self.surface,
                    &card_rr,
                    tokens.window_glass(SurfaceRole::ModalSheet),
                );
                draw_sheet_edge(&self.surface, card_r, pop_r, &tokens);

                draw_line(
                    &self.surface,
                    lang.t("set.unsaved_close_title"),
                    tokens.typography.section_heading,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                    D2D_RECT_F {
                        left: card_r.left + 20.0,
                        top: card_r.top + 18.0,
                        right: card_r.right - 20.0,
                        bottom: card_r.top + 44.0,
                    },
                    tokens.text,
                );
                if let (Ok(font), Ok(ink)) = (
                    self.surface.create_font_ex(
                        tokens.typography.secondary,
                        FontWeight::Regular,
                        TextAlign::Leading,
                        rtl,
                    ),
                    self.surface.get_or_create_brush(tokens.text_secondary),
                ) {
                    self.surface.draw_text_wrapped_ellipsis(
                        lang.t("set.unsaved_close_msg"),
                        &font,
                        D2D_RECT_F {
                            left: card_r.left + 20.0,
                            top: card_r.top + 52.0,
                            right: card_r.right - 20.0,
                            bottom: card_r.top + 92.0,
                        },
                        &ink,
                    );
                }

                // Card 5C layout: Discard (left, crimson) · Cancel · Apply & Close (right, Primary)
                let btn_y = card_r.bottom - 50.0;
                let btn_h = 32.0;
                let (r_discard, r_cancel, r_apply) = if rtl {
                    (
                        D2D_RECT_F {
                            left: card_r.right - 20.0 - discard_w,
                            top: btn_y,
                            right: card_r.right - 20.0,
                            bottom: btn_y + btn_h,
                        },
                        D2D_RECT_F {
                            left: card_r.left + 20.0 + apply_w + 8.0,
                            top: btn_y,
                            right: card_r.left + 20.0 + apply_w + 8.0 + cancel_w,
                            bottom: btn_y + btn_h,
                        },
                        D2D_RECT_F {
                            left: card_r.left + 20.0,
                            top: btn_y,
                            right: card_r.left + 20.0 + apply_w,
                            bottom: btn_y + btn_h,
                        },
                    )
                } else {
                    (
                        D2D_RECT_F {
                            left: card_r.left + 20.0,
                            top: btn_y,
                            right: card_r.left + 20.0 + discard_w,
                            bottom: btn_y + btn_h,
                        },
                        D2D_RECT_F {
                            left: card_r.right - 20.0 - apply_w - 8.0 - cancel_w,
                            top: btn_y,
                            right: card_r.right - 20.0 - apply_w - 8.0,
                            bottom: btn_y + btn_h,
                        },
                        D2D_RECT_F {
                            left: card_r.right - 20.0 - apply_w,
                            top: btn_y,
                            right: card_r.right - 20.0,
                            bottom: btn_y + btn_h,
                        },
                    )
                };
                let btns = [
                    (
                        r_discard,
                        lang.t(discard_key),
                        ControlAction::DiscardAndClose,
                        ButtonVariant::Danger,
                    ),
                    (
                        r_cancel,
                        lang.t("common.cancel"),
                        ControlAction::CancelClose,
                        ButtonVariant::Secondary,
                    ),
                    (
                        r_apply,
                        lang.t(apply_key),
                        ControlAction::ApplyAndClose,
                        ButtonVariant::Primary,
                    ),
                ];
                let mut modal_ctrls = Vec::with_capacity(4);
                self.controls.clear();
                self.sliders.clear();
                self.module_row_rects.clear();
                self.scrollbar_rect = None;
                for (i, (br, lbl, act, var)) in btns.into_iter().enumerate() {
                    let bhov = self
                        .hover_pos
                        .map(|(hx, hy)| {
                            hx >= br.left && hx <= br.right && hy >= br.top && hy <= br.bottom
                        })
                        .unwrap_or(false);
                    let bfoc = matches!(focused_target, Some(FocusTarget::Control(fi)) if fi == i);
                    draw_button(
                        &self.surface,
                        br,
                        lbl,
                        var,
                        ControlState {
                            hovered: bhov,
                            focused: bfoc,
                            ..ControlState::normal()
                        },
                        &tokens,
                        1.0,
                        rtl,
                    );
                    modal_ctrls.push(HitControl {
                        rect: br,
                        action: act,
                        focusable: true,
                    });
                }
                modal_ctrls.push(HitControl {
                    rect: D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: self.w,
                        bottom: self.h,
                    },
                    action: ControlAction::CancelClose,
                    focusable: false,
                });
                self.controls = modal_ctrls;
            }

            if has_open_offset {
                ctx.SetTransform(&root_prev_xform);
            }
            res.scroll_target_y
        };

        self.rebuild_focus_targets();
        let _ = frame.finish_immediate(&self.surface);
        jump_target_y
    }
}
