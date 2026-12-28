//! Creating, drawing and removing widget windows.

use super::*;

impl WidgetsHost {
    pub(super) fn reconcile_windows(&mut self) {
        if !self.config.widgets.enabled {
            if !self.live.is_empty() {
                self.destroy_all_windows();
                glass_gfx::trim_gpu_memory();
            } else {
                self.sync_timers();
            }
            return;
        }
        let visible = self.is_visible();
        if !visible || self.is_locked() {
            if let Some(ref mut ov) = self.guide_overlay {
                ov.hide_and_release();
            }
        }
        let blur_enabled = self.tokens.effects.blur_enabled;
        let dark_mode = self.tokens.dark;
        let blur_sigma = self.tokens.effects.blur_sigma;
        let widget_opacity = self.config.widgets.opacity;
        let wanted_ids: Vec<u64> = self.config.widgets.items.iter().map(|w| w.id).collect();

        // Remove deleted widgets cleanly (drop GfxSurface/Backdrop BEFORE DestroyWindow!)
        let to_remove: Vec<isize> = self
            .live
            .iter()
            .filter(|(_, lw)| !wanted_ids.contains(&lw.id))
            .map(|(k, _)| *k)
            .collect();
        if !to_remove.is_empty() {
            if let Some(ref mut ov) = self.guide_overlay {
                ov.hide_and_release();
            }
        }
        for raw in to_remove {
            if let Some(lw) = self.live.remove(&raw) {
                let _hide_guard = WidgetInternalHideGuard::enter();
                let hwnd = lw.hwnd;
                drop(lw);
                unsafe {
                    if IsWindow(hwnd).as_bool() {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
        }

        // Create missing widgets & update existing geometry/photos
        let items_clone = self.config.widgets.items.clone();
        let desktop_host = self.desktop_host;
        for inst in &items_clone {
            let (w_dip, h_dip) = inst.size.dimensions_dip();
            let needs_photo = inst.kind == WidgetKind::Photos
                || (inst.kind == WidgetKind::Stack
                    && inst.stack_items.contains(&WidgetKind::Photos));
            if let Some(raw) = self.find_hwnd_by_id(inst.id) {
                let (x_px, y_px, w_px, h_px, dpi) = {
                    let hint = self.live.get(&raw).map(|l| l.dpi).unwrap_or(96.0);
                    resolve_widget_rect_px(inst, hint)
                };
                let mon_bounds = monitor_from_point(POINT {
                    x: x_px + w_px / 2,
                    y: y_px + h_px / 2,
                });
                let mon_dev =
                    monitor_device_name_for_hmonitor(mon_bounds.hmonitor).unwrap_or_default();
                let want_topmost = inst.kind == WidgetKind::PinnedWindow && inst.pinned_topmost;
                let widget_visible =
                    self.is_widget_visible_on(mon_bounds.hmonitor, &mon_dev, want_topmost);

                if let Some(lw) = self.live.get_mut(&raw) {
                    // A settling widget keeps travelling, now towards the current saved place.
                    let (x_px, y_px) = if let Some((ref mut sx, ref mut sy)) = lw.glide {
                        sx.set_target(x_px as f32);
                        sy.set_target(y_px as f32);
                        (lw.x_px, lw.y_px)
                    } else {
                        (x_px, y_px)
                    };
                    let size_changed =
                        lw.w_px != w_px || lw.h_px != h_px || (lw.dpi - dpi).abs() > 0.5;
                    let pos_changed = lw.x_px != x_px || lw.y_px != y_px;
                    lw.dpi = dpi;
                    lw.w_dip = w_dip;
                    lw.h_dip = h_dip;
                    lw.x_px = x_px;
                    lw.y_px = y_px;
                    lw.w_px = w_px;
                    lw.h_px = h_px;
                    lw.hmonitor = mon_bounds.hmonitor;
                    lw.monitor_device = mon_dev;
                    if want_topmost {
                        if lw.attached_desktop_owner != 0 {
                            detach_desktop_popup_owner(lw.hwnd);
                            lw.attached_desktop_owner = 0;
                        }
                    } else if let Some(host) = desktop_host {
                        if lw.attached_desktop_owner != host.owner_hwnd
                            && attach_desktop_popup_owner_1x1(
                                lw.hwnd, &host, x_px, y_px, w_px, h_px,
                            )
                        {
                            lw.attached_desktop_owner = host.owner_hwnd;
                        }
                    }
                    if size_changed {
                        let _ = lw.surface.resize(w_px as u32, h_px as u32, dpi);
                    }
                    lw.ensure_backdrop_for(blur_enabled, dark_mode, blur_sigma);
                    if needs_photo {
                        lw.load_photo_if_needed(&inst.photo_path);
                    }
                    let w_rad = inst.size.corner_radius_for(self.tokens.radii.scale);
                    if widget_visible {
                        // Sync pinned thumb AFTER checking visibility so `defer_window_pos_pair`
                        // keeps `overlay_hwnd` strictly above `thumb_hwnd` without z-order inversion.
                        lw.sync_pinned_thumb(
                            inst,
                            desktop_host.as_ref(),
                            w_rad,
                            widget_opacity,
                            true,
                        );
                        if lw.pin_live() {
                            lw.sync_backdrop(w_rad, false);
                        } else {
                            let already_visible = unsafe { IsWindowVisible(lw.hwnd).as_bool() };
                            if size_changed || pos_changed || !already_visible {
                                lw.show_window(w_rad, blur_enabled);
                            } else {
                                lw.sync_backdrop(w_rad, blur_enabled);
                            }
                        }
                    } else {
                        lw.hide_window();
                    }
                }
            } else if let Some(mut lw) = self.create_widget_window(inst) {
                if needs_photo {
                    lw.load_photo_if_needed(&inst.photo_path);
                }
                let w_rad = inst.size.corner_radius_for(self.tokens.radii.scale);
                let raw = lw.hwnd.0 as isize;
                let widget_visible =
                    self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost);
                if widget_visible {
                    lw.sync_pinned_thumb(
                        inst,
                        self.desktop_host.as_ref(),
                        w_rad,
                        widget_opacity,
                        true,
                    );
                    if lw.pin_live() {
                        lw.sync_backdrop(w_rad, false);
                    } else {
                        lw.show_window(w_rad, blur_enabled);
                    }
                } else {
                    lw.hide_window();
                }
                self.live.insert(raw, lw);
            }
        }

        if visible && !self.power_paused {
            self.now = LocalDateTime::now();
            self.render_all();
            self.trigger_weather_fetch(false);
            self.trigger_media_fetch();
        }
        self.sync_timers();
        self.sync_media_viz();
        // The shift, the word light or the cards themselves may be new.
        self.stop_lyric_timer();
        self.arm_lyric_timer();
        if self.live.is_empty() {
            clear_widget_font_cache();
            glass_gfx::trim_gpu_memory();
        }
    }

    pub(super) fn create_widget_window(&self, inst: &WidgetInstance) -> Option<LiveWidget> {
        unsafe {
            let hinst = GetModuleHandleW(None).ok()?;
            WIDGET_CLASS_REG.with(|reg| {
                if let Ok(mut r) = reg.try_borrow_mut() {
                    if !*r {
                        let wc = WNDCLASSEXW {
                            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                            lpfnWndProc: Some(widget_wnd_proc),
                            hInstance: hinst.into(),
                            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                            lpszClassName: w!("GlassShellDesktopWidget"),
                            ..Default::default()
                        };
                        if RegisterClassExW(&wc) != 0 {
                            *r = true;
                        }
                    }
                }
            });

            let primary_dpi = monitor_from_point(POINT { x: 0, y: 0 }).dpi;
            let (w_dip, h_dip) = inst.size.dimensions_dip();
            let (x_px, y_px, w_px, h_px, dpi) = resolve_widget_rect_px(inst, primary_dpi);
            let mon_bounds = monitor_from_point(POINT {
                x: x_px + w_px / 2,
                y: y_px + h_px / 2,
            });
            let monitor_device =
                monitor_device_name_for_hmonitor(mon_bounds.hmonitor).unwrap_or_default();
            let topmost = inst.kind == WidgetKind::PinnedWindow && inst.pinned_topmost;

            // Win11 24H2/25H2 Raised Desktop 1x1 layered-safe sequence:
            // create at (x_px, y_px, 1, 1) on the target display, attach to the discovered
            // desktop host, then resize to (w_px, h_px) with SWP_FRAMECHANGED.
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("GlassShellDesktopWidget"),
                w!("GlassShell Widget"),
                WS_POPUP,
                x_px,
                y_px,
                1,
                1,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            )
            .ok()?;

            let mut attached_desktop_owner = 0isize;
            let resized = if !topmost {
                if let Some(ref host) = self.desktop_host {
                    let ok = attach_desktop_popup_owner_1x1(hwnd, host, x_px, y_px, w_px, h_px);
                    if ok {
                        attached_desktop_owner = host.owner_hwnd;
                    }
                    ok
                } else {
                    false
                }
            } else {
                false
            };
            if !resized {
                let z = if topmost { HWND_TOPMOST } else { HWND_BOTTOM };
                let _ = SetWindowPos(
                    hwnd,
                    z,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }

            let backdrop = if self.tokens.effects.blur_enabled {
                if has_native_blur() {
                    match RoundedBlurBackdrop::new(hwnd, self.tokens.effects.blur_sigma) {
                        Ok(mut rb) => {
                            rb.set_dark(self.tokens.dark);
                            WidgetBackdrop::Win11(rb)
                        }
                        Err(_) => GlassBackdropWindow::new_with_blur(self.tokens.dark, true)
                            .map(WidgetBackdrop::Win10)
                            .unwrap_or(WidgetBackdrop::None),
                    }
                } else {
                    GlassBackdropWindow::new_with_blur(self.tokens.dark, true)
                        .map(WidgetBackdrop::Win10)
                        .unwrap_or(WidgetBackdrop::None)
                }
            } else {
                WidgetBackdrop::None
            };

            let backdrop_sigma = if self.tokens.effects.blur_enabled {
                self.tokens.effects.blur_sigma
            } else {
                0.0
            };
            let Ok(surface) = GfxSurface::new(hwnd, w_px as u32, h_px as u32, dpi) else {
                let _hide_guard = WidgetInternalHideGuard::enter();
                drop(backdrop);
                let _ = DestroyWindow(hwnd);
                return None;
            };
            let _ = SetWindowTextW(hwnd, w!("GlassShell Desktop Widget"));

            let needs_media_art = inst.kind == WidgetKind::Media
                || (inst.kind == WidgetKind::Stack
                    && inst.stack_items.contains(&WidgetKind::Media));
            let media_art_bitmap = if needs_media_art {
                self.cached_media_art_bgra
                    .as_ref()
                    .and_then(|(aw, ah, bytes)| surface.create_icon_bitmap(*aw, *ah, bytes).ok())
            } else {
                None
            };

            Some(LiveWidget {
                id: inst.id,
                hwnd,
                photo_bitmap: None,
                media_art_bitmap,
                media_layers: None,
                surface,
                backdrop,
                backdrop_sigma,
                dpi,
                w_dip,
                h_dip,
                x_px,
                y_px,
                w_px,
                h_px,
                hovered: false,
                tracking_mouse: false,
                hovered_action: None,
                pressed_action: None,
                locked_click_body: false,
                seek_drag: None,
                cal_selected: None,
                notif_hidden: Vec::new(),
                notif_open: None,
                dragging: false,
                drag_start_cursor: POINT::default(),
                drag_start_win: POINT::default(),
                drag_moved: false,
                drop_slot: None,
                resizing: None,
                glide: None,
                clock_state: self.saved_clocks.get(&inst.id).map_or_else(
                    || ClockRuntimeState::new(inst.timer_preset_secs),
                    |saved| saved.restore(clock_store::now_unix_ms()),
                ),
                photo_files: Vec::new(),
                photo_idx: 0,
                photo_loaded_path: String::new(),
                photo_last_advance: Instant::now(),
                cal_month_offset: 0,
                calc_state: CalcRuntimeState::default(),
                pinned_thumb: if inst.kind == WidgetKind::PinnedWindow {
                    PinnedThumbHost::new()
                } else {
                    None
                },
                pin_status: PinnedLiveStatus::Unconfigured,
                topmost,
                hmonitor: mon_bounds.hmonitor,
                monitor_device,
                attached_desktop_owner,
                last_rgn_key: (0, 0, -1),
            })
        }
    }

    /// Reads the wallpaper again and repaints if it changed.
    pub(super) fn refresh_wallpaper(&mut self) {
        let next = glass_win_shell::wallpaper::desktop_background_thumbnail();
        if next != self.wallpaper {
            self.wallpaper = next;
            self.render_all();
        }
    }

    /// The theme's tokens, or the opposite ones when the wallpaper under this widget is
    /// uniformly dark or light enough that the theme's ink would fight it.
    pub(super) fn tokens_for(&self, hwnd_raw: isize) -> DesignTokens {
        let base = self.tokens;
        if !base.effects.blur_enabled || base.effects.high_contrast {
            return base;
        }
        let reading = self.live.get(&hwnd_raw).and_then(|lw| {
            let (w, h, px) = self.wallpaper.as_ref()?;
            let mon = glass_gfx::monitor_from_point(POINT {
                x: lw.x_px + lw.w_px / 2,
                y: lw.y_px + lw.h_px / 2,
            })
            .rect;
            let mw = (mon.right - mon.left).max(1) as f32;
            let mh = (mon.bottom - mon.top).max(1) as f32;
            let region = [
                (lw.x_px - mon.left) as f32 / mw,
                (lw.y_px - mon.top) as f32 / mh,
                (lw.x_px + lw.w_px - mon.left) as f32 / mw,
                (lw.y_px + lw.h_px - mon.top) as f32 / mh,
            ];
            glass_gfx::backdrop_luma::judge_region(px, *w, *h, region)
        });
        if glass_core::adaptive_is_dark(base.dark, reading) == base.dark {
            base
        } else {
            self.flipped_tokens
        }
    }

    pub(super) fn render_widget_by_hwnd(&mut self, hwnd_raw: isize) {
        self.render_widget(hwnd_raw, false);
    }

    /// `viz_frame`: only the music has moved, so a media card repaints just its moving parts.
    pub(super) fn render_widget(&mut self, hwnd_raw: isize, viz_frame: bool) {
        if !self.is_visible() || self.power_paused {
            return;
        }
        let Some((wid, hmon, mdev, topmost)) = self
            .live
            .get(&hwnd_raw)
            .map(|lw| (lw.id, lw.hmonitor, lw.monitor_device.clone(), lw.topmost))
        else {
            return;
        };
        if !self.is_widget_visible_on(hmon, &mdev, topmost) {
            return;
        }
        let Some(inst) = self.widget_instance(wid).cloned() else {
            return;
        };

        let (coords_opt, city_name, use_f) = self.resolve_widget_weather_target(&inst);
        let city_owned = city_name.to_string();
        let single_weather = coords_opt.filter(|_| !viz_frame).and_then(|(lat, lon)| {
            let k = weather_key(lat, lon, use_f);
            self.weather_map
                .get(&k)
                .cloned()
                .or_else(|| get_cached_weather(lat, lon, use_f))
        });

        let mut multi_city_weather: Vec<(String, Option<WeatherSnapshot>)> = Vec::new();
        if inst.active_stack_kind() == WidgetKind::Weather && inst.weather_multi_city {
            let wcfg = &self.config.topbar.weather;
            if wcfg.saved_cities.is_empty() && !wcfg.city_name.trim().is_empty() {
                let k = weather_key(wcfg.latitude, wcfg.longitude, use_f);
                let snap = self
                    .weather_map
                    .get(&k)
                    .cloned()
                    .or_else(|| get_cached_weather(wcfg.latitude, wcfg.longitude, use_f));
                multi_city_weather.push((wcfg.city_name.clone(), snap));
            } else {
                for city in &wcfg.saved_cities {
                    let k = weather_key(city.latitude, city.longitude, use_f);
                    let snap = self
                        .weather_map
                        .get(&k)
                        .cloned()
                        .or_else(|| get_cached_weather(city.latitude, city.longitude, use_f));
                    multi_city_weather.push((city.name.clone(), snap));
                }
            }
        }

        let reuses_layers = viz_frame && self.wants_media_viz();
        let media_viz_enabled = self.config.media.visualizer_in_widget
            && self.config.animations.enabled
            && !self.tokens.motion.reduced_motion
            && !glass_gfx::global_motion().reduced_motion;
        let media_beat_border = self.config.media.beat_border_in_widget;
        let media_beat_intensity = self.config.media.beat_rim_intensity.multiplier();
        let media_viz_palette = self.config.media.visualizer_palette;
        let media_viz_duo = self.config.media.visualizer_duo;
        let media_accent = if self.tokens.effects.high_contrast {
            None
        } else {
            self.cached_media_accent
        };
        let tokens = self.tokens_for(hwnd_raw);
        if let Some(lw) = self.live.get_mut(&hwnd_raw) {
            if let WidgetBackdrop::Win11(ref mut rb) = lw.backdrop {
                rb.set_dark(tokens.dark);
            }
        }
        // Any other repaint may change the still part, so it drops the kept layers.
        let kept_layers = self
            .live
            .get_mut(&hwnd_raw)
            .and_then(|lw| lw.media_layers.take());
        let drawn = {
            let media_pos =
                self.media_position(self.live.get(&hwnd_raw).and_then(|lw| lw.seek_drag));
            let Some(lw) = self.live.get(&hwnd_raw) else {
                return;
            };
            let rc = WidgetRenderContext {
                instance: &inst,
                width: lw.w_dip,
                height: lw.h_dip,
                opacity: self.config.widgets.opacity,
                cal_month_offset: lw.cal_month_offset,
                cal_selected: lw.cal_selected,
                photo_index: lw.photo_idx,
                hovered: lw.hovered,
                hovered_action: lw.hovered_action,
                pressed_action: lw.pressed_action,
                dragging: lw.dragging,
                locked: self.is_locked(),
                editing: is_edit_toolbar_open(),
                lang: self.lang,
                tokens: &tokens,
                now: &self.now,
                clock_24h: self.config.topbar.clock_24h,
                clock_state: &lw.clock_state,
                battery: &self.battery,
                media: self.cached_media.as_ref(),
                media_position_secs: media_pos,
                media_seeking: lw.seek_drag.is_some(),
                notif_hidden: &lw.notif_hidden,
                notif_open: lw.notif_open,
                lyrics: self.config.media.lyrics(),
                media_viz_enabled,
                media_beat_border,
                media_beat_intensity,
                media_viz_palette,
                media_viz_duo,
                media_viz_bars: &self.media_viz_bars,
                media_viz_pulse: self.media_viz_pulse,
                layer: CardLayer::All,
                media_art: lw.media_art_bitmap.as_ref(),
                media_accent,
                weather: single_weather.as_ref(),
                weather_city: &city_owned,
                multi_city_weather: &multi_city_weather,
                photo_bitmap: lw.photo_bitmap.as_ref(),
                photo_count: lw.photo_files.len(),
                calc_state: &lw.calc_state,
                pin_status: lw.pin_status,
            };
            // Kept pictures pay off only while the visualizer reuses them.
            if reuses_layers && !rc.editing {
                render_media_frame(&lw.surface, &rc, kept_layers).map(Some)
            } else {
                render_widget(&lw.surface, &rc).map(|()| None)
            }
        };
        let err_hr = match drawn {
            Ok(layers) => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.media_layers = layers;
                }
                None
            }
            Err(e) => Some(e.code().0),
        };
        if self.shows_lyrics(&inst) {
            self.arm_lyric_timer();
        }
        if let Some(hr) = err_hr {
            let cached_art = self.cached_media_art_bgra.clone();
            let locked = self.is_locked();
            let media_pos =
                self.media_position(self.live.get(&hwnd_raw).and_then(|lw| lw.seek_drag));
            if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                lw.photo_bitmap = None;
                lw.media_art_bitmap = None;
                if lw.surface.recover_after_error(lw.hwnd, hr).is_ok() {
                    clear_widget_font_cache();
                    if !lw.photo_loaded_path.is_empty() {
                        lw.decode_current_photo();
                    }
                    if inst.kind == WidgetKind::Media
                        || (inst.kind == WidgetKind::Stack
                            && inst.stack_items.contains(&WidgetKind::Media))
                    {
                        if let Some((aw, ah, ref bytes)) = cached_art {
                            lw.media_art_bitmap = lw.surface.create_icon_bitmap(aw, ah, bytes).ok();
                        }
                    }
                    let rc = WidgetRenderContext {
                        instance: &inst,
                        width: lw.w_dip,
                        height: lw.h_dip,
                        opacity: self.config.widgets.opacity,
                        cal_month_offset: lw.cal_month_offset,
                        cal_selected: lw.cal_selected,
                        photo_index: lw.photo_idx,
                        hovered: lw.hovered,
                        hovered_action: lw.hovered_action,
                        pressed_action: lw.pressed_action,
                        dragging: lw.dragging,
                        locked,
                        editing: is_edit_toolbar_open(),
                        lang: self.lang,
                        tokens: &tokens,
                        now: &self.now,
                        clock_24h: self.config.topbar.clock_24h,
                        clock_state: &lw.clock_state,
                        battery: &self.battery,
                        media: self.cached_media.as_ref(),
                        media_position_secs: media_pos,
                        media_seeking: lw.seek_drag.is_some(),
                        notif_hidden: &lw.notif_hidden,
                        notif_open: lw.notif_open,
                        lyrics: self.config.media.lyrics(),
                        media_viz_enabled,
                        media_beat_border,
                        media_beat_intensity,
                        media_viz_palette,
                        media_viz_duo,
                        media_viz_bars: &self.media_viz_bars,
                        media_viz_pulse: self.media_viz_pulse,
                        layer: CardLayer::All,
                        media_art: lw.media_art_bitmap.as_ref(),
                        media_accent,
                        weather: single_weather.as_ref(),
                        weather_city: &city_owned,
                        multi_city_weather: &multi_city_weather,
                        photo_bitmap: lw.photo_bitmap.as_ref(),
                        photo_count: lw.photo_files.len(),
                        calc_state: &lw.calc_state,
                        pin_status: lw.pin_status,
                    };
                    let _ = render_widget(&lw.surface, &rc);
                }
            }
        }
    }

    pub(super) fn render_all(&mut self) {
        let keys: Vec<isize> = self.live.keys().copied().collect();
        for k in keys {
            self.render_widget_by_hwnd(k);
        }
    }

    pub(super) fn destroy_all_windows(&mut self) {
        unsafe {
            if self.fast_timer_ms != 0 {
                let _ = KillTimer(self.coord_hwnd, TIMER_FAST_TICK_ID);
                self.fast_timer_ms = 0;
            }
            if self.clock_sec_timer_active {
                let _ = KillTimer(self.coord_hwnd, TIMER_CLOCK_SEC_ID);
                self.clock_sec_timer_active = false;
            }
            if self.slow_timer_active {
                let _ = KillTimer(self.coord_hwnd, TIMER_SLOW_TICK_ID);
                self.slow_timer_active = false;
            }
            if self.day_timer_on {
                let _ = KillTimer(self.coord_hwnd, TIMER_DAY_ID);
                self.day_timer_on = false;
            }
            if self.media_viz_timer_on {
                let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_VIZ_ID);
                self.media_viz_timer_on = false;
            }
            let _ = KillTimer(self.coord_hwnd, TIMER_CALC_COPIED_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_STACK_SAVE_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_REFRESH_ID);
        }
        if self.media_viz_client_on {
            audio_viz_set_client(VIZ_CLIENT_WIDGET, false);
            self.media_viz_client_on = false;
        }
        self.media_viz_bars = [MEDIA_VIZ_REST_BAR; 24];
        self.media_viz_pulse = 0.0;
        self.last_emitted_timer_snapshot = None;
        (self.callback)(WidgetsAction::TimerSnapshot(None));
        self.guide_overlay = None;
        let _hide_guard = WidgetInternalHideGuard::enter();
        let entries: Vec<(isize, LiveWidget)> = self.live.drain().collect();
        for (_, lw) in entries {
            let hwnd = lw.hwnd;
            drop(lw);
            unsafe {
                if IsWindow(hwnd).as_bool() {
                    let _ = DestroyWindow(hwnd);
                }
            }
        }
        clear_widget_font_cache();
    }
}
