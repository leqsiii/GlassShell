//! Opens each flyout and gives it its first data.

use super::*;

pub(super) fn show_flyout_window(
    anchor_x_px: i32,
    top_px: i32,
    width_dip: f32,
    height_dip: f32,
    kind: FlyoutKind,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        width_dip,
        height_dip,
        kind,
        lang,
        theme,
        None,
        false,
    )
}

pub(super) fn show_flyout_window_ex(
    anchor_x_px: i32,
    top_px: i32,
    width_dip: f32,
    height_dip: f32,
    kind: FlyoutKind,
    lang: UiLang,
    theme: &ThemeConfig,
    tray_dispatcher: Option<Box<dyn FnMut(TrayIconKey, TrayMouseEvent, i32, i32, [i32; 4])>>,
    show_back: bool,
) -> FlyoutOutcome {
    if FLYOUT_OPEN.swap(true, Ordering::SeqCst) {
        return FlyoutOutcome::None;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            hide_tray_tooltip();
            FLYOUT_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return FlyoutOutcome::None;
        };
        FLYOUT_REG.with(|reg| {
            if !reg.get() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style: CS_DBLCLKS,
                    lpfnWndProc: Some(flyout_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellTrayFlyout"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                reg.set(true);
            }
        });

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellTrayFlyout"),
            w!(""),
            WS_POPUP,
            0,
            0,
            10,
            10,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return FlyoutOutcome::None;
        };

        let mon = monitor_from_point(POINT {
            x: anchor_x_px,
            y: top_px,
        });
        let dpi = mon.dpi;
        let w_px = (width_dip * dpi / 96.0).round() as i32;
        let h_px = (height_dip * dpi / 96.0).round() as i32;
        let margin_px = (crate::bar::TOPBAR_POPOVER_GAP_DIP * dpi / 96.0).round() as i32;
        let (x_px, clamped_top_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            anchor_x_px,
            top_px,
            w_px,
            h_px,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );

        // Read once, while the window is still hidden.
        let tokens = DesignTokens::sampled(theme, x_px, clamped_top_px, w_px, h_px);
        let comp_blur = if tokens.effects.blur_enabled
            && os_backdrop_tier() == OsBackdropTier::Win11RoundedBlur
        {
            RoundedBlurBackdrop::new(hwnd, SurfaceRole::FloatingPopover.blur_dip()).ok()
        } else {
            None
        };
        let backdrop = if comp_blur.is_none() {
            GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled)
        } else {
            None
        };
        let slide_y0 = if tokens.motion.enabled {
            (-12.0 * dpi / 96.0).round() as i32
        } else {
            0
        };
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x_px,
            clamped_top_px + slide_y0,
            w_px,
            h_px,
            SWP_NOACTIVATE,
        );

        let Ok(surface) = GfxSurface::new(hwnd, w_px as u32, h_px as u32, dpi) else {
            drop(comp_blur);
            if let Some(ref bd) = backdrop {
                bd.hide();
            }
            let _ = DestroyWindow(hwnd);
            return FlyoutOutcome::None;
        };

        let is_sound_flyout = matches!(kind, FlyoutKind::Sound { .. });
        let is_media_flyout = matches!(kind, FlyoutKind::Media { .. });
        let is_battery_flyout = matches!(kind, FlyoutKind::Battery { .. });
        let is_wifi_flyout = matches!(kind, FlyoutKind::Wifi { .. });
        let is_bt_flyout = matches!(kind, FlyoutKind::Bluetooth { .. });
        let is_mic_flyout = matches!(kind, FlyoutKind::Microphone { .. });
        let is_display_flyout = matches!(kind, FlyoutKind::Display { .. });
        // A toggle answered after its flyout closed must not show up in this one.
        if let Ok(mut g) = PENDING_BAT_ES_OUTCOME.lock() {
            *g = None;
        }
        let wifi_auto_scan = matches!(
            kind,
            FlyoutKind::Wifi {
                ref status,
                ..
            } if status.has_wifi_adapter && status.radio_on
        );
        let mut open_spring = Spring::new(0.0, glass_gfx::popover_spring(true));
        open_spring.set_target(1.0);
        let mut height_spring = Spring::new(height_dip, glass_gfx::morph_spring(true));
        height_spring.snap(height_dip);
        let session_gen = FLYOUT_SESSION_GEN.fetch_add(1, Ordering::AcqRel) + 1;
        let scan_cancel = Arc::new(AtomicBool::new(false));
        let mut st = FlyoutState {
            hwnd,
            comp_blur,
            backdrop,
            surface,
            switch_anims: RefCell::default(),
            cached_fonts: RefCell::new(None),
            kind,
            lang,
            theme: theme.clone(),
            tokens,
            dpi,
            monitor_work_rect: mon.work_rect,
            anchor_x_px,
            anchor_top_px: top_px,
            width: width_dip,
            height: height_dip,
            w_px,
            h_px,
            target_y_px: clamped_top_px,
            tracking_mouse: false,
            drag_target: DragTarget::None,
            hover_row: None,
            hover_fade: RefCell::default(),
            hover_route_slot: None,
            pressed_route_slot: None,
            pressed_media_btn: None,
            kb_focus_idx: None,
            kb_mode: false,
            bt_rename: None,
            app_icons: RefCell::new(BoundedLruCache::new(APP_ICON_CACHE_MAX, 0, None)),
            tray_bitmaps: HashMap::new(),
            tray_dispatcher,
            media_thumbs: Vec::new(),
            media_swap: TrackSwap::default(),
            media_art: None,
            media_art_key: None,
            win_x_px: x_px,
            win_y_px: clamped_top_px + slide_y0,
            last_applied_y_px: clamped_top_px + slide_y0,
            open_spring,
            height_spring,
            session_gen,
            scan_cancel: scan_cancel.clone(),
            closing: false,
            animating: true,
            last_frame: Instant::now(),
            activated: false,
            opened_at: Instant::now(),
            sub_popover_open: false,
            pending_route_popover: None,
            show_back,
            outcome: FlyoutOutcome::None,
            lyric_wake: Cell::new(None),
            player_lyrics: RefCell::default(),
            pending_theme: None,
            closed: false,
        };
        let accessible_title = match &st.kind {
            FlyoutKind::Sound { .. } => w!("GlassShell Sound"),
            FlyoutKind::Media { .. } => w!("GlassShell Media Player"),
            FlyoutKind::Wifi { .. } => w!("GlassShell Wi-Fi"),
            FlyoutKind::Bluetooth { .. } => w!("GlassShell Bluetooth"),
            FlyoutKind::Microphone { .. } => w!("GlassShell Microphone"),
            FlyoutKind::Display { .. } => w!("GlassShell Display"),
            FlyoutKind::Battery { .. } => w!("GlassShell Battery"),
            FlyoutKind::KeyboardLayout { .. } => w!("GlassShell Keyboard Layout"),
            FlyoutKind::Calendar { .. } => w!("GlassShell Calendar"),
            FlyoutKind::Projection { .. } => w!("GlassShell Projection"),
            FlyoutKind::SystemTray { .. } => w!("GlassShell System Tray"),
        };
        let _ = SetWindowTextW(hwnd, accessible_title);
        st.ensure_app_icons_loaded();
        st.follow_media_track();
        st.render();
        let initial_t = st.open_spring.value.clamp(0.0, 1.0);
        FLYOUT.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(st);
            }
        });
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);

        FLYOUT.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st_ref) = guard.as_mut() {
                    st_ref.sync_window_and_backdrop(
                        clamped_top_px + slide_y0,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        initial_t > 0.02,
                    );
                }
            }
        });
        let quiet = glass_gfx::present_popup(hwnd);
        if is_sound_flyout {
            spawn_sound_refresh(hwnd, lang.t("sound.spatial_off").to_string());
        }
        if is_media_flyout {
            spawn_media_flyout_poll(hwnd);
            let _ = SetTimer(hwnd, TIMER_MEDIA_LIVE_ID, 1_000, None);
            FLYOUT.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.sync_media_viz_runtime();
                    }
                }
            });
        }
        if is_wifi_flyout {
            let _ = wifi_auto_scan;
            spawn_wifi_refresh(hwnd, session_gen, scan_cancel.clone());
        }
        if is_bt_flyout {
            spawn_bt_refresh(hwnd, session_gen, scan_cancel.clone(), true);
        }
        if is_mic_flyout {
            spawn_mic_refresh(hwnd);
        }
        if is_battery_flyout {
            spawn_battery_refresh(hwnd);
        }
        if is_display_flyout {
            register_brightness_probe_listener(hwnd.0 as isize, WM_APP_DISPLAY_PROBE_DONE);
            spawn_display_refresh(hwnd);
        }

        FLYOUT.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(st) = g.as_mut() {
                    st.last_frame = Instant::now();
                }
            }
        });
        glass_gfx::run_modal_frame_loop(
            || {
                FLYOUT.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().map(|s| {
                                let media_viz_anim = match &s.kind {
                                    FlyoutKind::Media {
                                        sessions,
                                        selected,
                                        viz_enabled,
                                        beat_border_enabled,
                                        ..
                                    } => {
                                        let sel = (*selected).min(sessions.len().saturating_sub(1));
                                        let playing = sessions
                                            .get(sel)
                                            .map(|it| it.info.is_playing && it.info.has_track())
                                            .unwrap_or(false);
                                        (*viz_enabled || *beat_border_enabled)
                                            && playing
                                            && s.tokens.motion.enabled
                                    }
                                    _ => false,
                                };
                                (
                                    s.closed,
                                    s.animating
                                        || media_viz_anim
                                        || s.switch_anims.borrow().is_moving()
                                        || s.hover_fade.borrow().is_moving(),
                                )
                            })
                        })
                        .unwrap_or((true, false))
                })
            },
            || {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return (st.animating || st.switch_anims.borrow().is_moving())
                                && !st.closed;
                        }
                    }
                    false
                })
            },
        );

        if is_media_flyout {
            let _ = KillTimer(hwnd, TIMER_MEDIA_LIVE_ID);
            audio_viz_set_client(VIZ_CLIENT_FLYOUT, false);
        }
        if is_display_flyout {
            register_brightness_probe_listener(0, 0);
        }
        scan_cancel.store(true, Ordering::Release);
        FLYOUT_SESSION_GEN.fetch_add(1, Ordering::AcqRel);

        let outcome = FLYOUT.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(mut s) = g.take() {
                    if let FlyoutKind::Wifi {
                        ref mut password_buf,
                        ..
                    } = s.kind
                    {
                        zeroize_string(password_buf);
                    }
                    s.outcome
                } else {
                    FlyoutOutcome::None
                }
            } else {
                FlyoutOutcome::None
            }
        });
        drop(quiet);
        drop(_modal_guard);
        hide_tray_tooltip();
        let _ = DestroyWindow(hwnd);
        if let Ok(mut g) = PENDING_ASYNC_UPDATES.lock() {
            g.clear();
            g.shrink_to_fit();
        }
        if is_media_flyout {
            if let Ok(mut g) = PENDING_MEDIA_POLL.lock() {
                *g = None;
            }
            if let Ok(mut g) = MEDIA_CACHED_SNAP.lock() {
                if let Some(items) = g.as_mut() {
                    items.truncate(4);
                    for item in items.iter_mut() {
                        item.thumbnail = None;
                        // Or the next opening would take the cover for one it has already.
                        item.info.cover_id = 0;
                    }
                }
            }
        }
        glass_gfx::trim_gpu_memory();
        outcome
    }
}

/// Releases cached flyout snapshots and decoded artwork buffers (called on shutdown).
pub fn clear_flyout_caches() {
    if let Ok(mut g) = PENDING_MEDIA_POLL.lock() {
        *g = None;
    }
    if let Ok(mut g) = PENDING_ASYNC_UPDATES.lock() {
        g.clear();
        g.shrink_to_fit();
    }
    if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = MEDIA_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = BT_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = BATTERY_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = MIC_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = DISPLAY_CACHED_SNAP.lock() {
        *g = None;
    }
}

pub(crate) fn sort_system_sounds_first(sessions: &mut [AppAudioSession]) {
    sessions.sort_by(|a, b| {
        b.is_system_sounds
            .cmp(&a.is_system_sounds)
            .then_with(|| b.is_active.cmp(&a.is_active))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

pub fn show_sound_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_sound_flyout_ex(anchor_x_px, top_px, lang, theme, false)
}

pub fn show_sound_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let cached = SOUND_CACHED_SNAP.lock().ok().and_then(|g| g.clone());
    let (
        volume,
        muted,
        devices,
        input_devices,
        spatial_options,
        app_sessions,
        routing_supported,
        loading,
    ) = if let Some(snap) = cached {
        (
            snap.volume,
            snap.muted,
            snap.devices,
            snap.input_devices,
            snap.spatial_options,
            snap.app_sessions,
            snap.routing_supported,
            false,
        )
    } else {
        let (v, m) = get_master_volume().unwrap_or((0.5, false));
        (
            v,
            m,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            false,
            true,
        )
    };
    let has_sys_first = app_sessions
        .first()
        .map(|s| s.is_system_sounds)
        .unwrap_or(false);
    let width = 336.0;
    let apps_collapsed = SOUND_APPS_COLLAPSED.load(Ordering::Relaxed);
    let spatial_collapsed = SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed);
    let layout = compute_sound_layout_ex(
        width,
        app_sessions.len(),
        has_sys_first,
        spatial_options.len(),
        devices.len(),
        input_devices.len(),
        apps_collapsed,
        spatial_collapsed,
    );
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        width,
        layout.total_h,
        FlyoutKind::Sound {
            volume,
            muted,
            devices,
            input_devices,
            spatial_options,
            app_sessions,
            app_scroll: 0,
            routing_supported,
            loading,
        },
        lang,
        theme,
        None,
        show_back,
    )
}

pub fn show_layout_flyout(
    anchor_x_px: i32,
    top_px: i32,
    fg_hwnd: isize,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    let layouts = list_installed_keyboard_layouts(fg_hwnd);
    let rows = layouts.len().clamp(1, 6) as f32;
    let h = 128.0 + rows * 32.0;
    show_flyout_window(
        anchor_x_px,
        top_px,
        256.0,
        h,
        FlyoutKind::KeyboardLayout { fg_hwnd, layouts },
        lang,
        theme,
    )
}

pub(super) fn resolve_media_volume_state(
    source_app: &str,
    track_title: &str,
    is_playing: bool,
) -> (f32, bool, Option<String>) {
    if let Some(binding) = resolve_media_source_audio_binding(source_app, track_title, is_playing) {
        (
            binding.volume.clamp(0.0, 1.0),
            binding.muted,
            Some(binding.target_key),
        )
    } else {
        (1.0, false, None)
    }
}

pub fn show_media_flyout(
    anchor_x_px: i32,
    top_px: i32,
    fallback_track: Option<MediaTrackInfo>,
    lang: UiLang,
    theme: &ThemeConfig,
    visualizer_enabled: bool,
    beat_border_enabled: bool,
) -> FlyoutOutcome {
    show_media_flyout_with_palette(
        anchor_x_px,
        top_px,
        fallback_track,
        lang,
        theme,
        visualizer_enabled,
        beat_border_enabled,
        1.18,
        VisualizerPalette::default(),
        None,
        LyricsPrefs::default(),
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn show_media_flyout_with_palette(
    anchor_x_px: i32,
    top_px: i32,
    fallback_track: Option<MediaTrackInfo>,
    lang: UiLang,
    theme: &ThemeConfig,
    visualizer_enabled: bool,
    beat_border_enabled: bool,
    beat_rim_intensity: f32,
    viz_palette: VisualizerPalette,
    viz_duo: Option<[[u8; 3]; 2]>,
    lyrics: LyricsPrefs,
    lyrics_page: bool,
) -> FlyoutOutcome {
    let lyrics_on = lyrics.enabled && lyrics_page;
    let mut sessions = MEDIA_CACHED_SNAP
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_default();
    if sessions.is_empty() {
        if let Some(tr) = fallback_track {
            if tr.has_track() {
                sessions.push(MediaSessionItem {
                    info: tr,
                    thumbnail: None,
                });
            }
        }
    }
    let init_pos = sessions
        .first()
        .map(|s| s.info.position_ms_now() as f32 / 1000.0)
        .unwrap_or(0.0);
    let (init_src, init_title, init_playing) = sessions
        .first()
        .map(|s| {
            (
                s.info.source_app.as_str(),
                s.info.title.as_str(),
                s.info.is_playing,
            )
        })
        .unwrap_or(("", "", false));
    let (vol_level, vol_muted, vol_app_key) =
        resolve_media_volume_state(init_src, init_title, init_playing);
    let total_h = media_flyout_height_dip(sessions.len() > 1, visualizer_enabled, lyrics_on);
    let (init_bars, init_phase, init_pulse) = if visualizer_enabled && init_playing {
        let vf = audio_viz_frame();
        (
            sample_viz_bars::<MEDIA_VIZ_BAR_COUNT>(&vf),
            vf.phase,
            vf.beat_pulse,
        )
    } else {
        ([0.14; MEDIA_VIZ_BAR_COUNT], 0.0, 0.0)
    };
    show_flyout_window(
        anchor_x_px,
        top_px,
        344.0,
        total_h,
        FlyoutKind::Media {
            sessions,
            selected: 0,
            source_scroll: 0,
            hovered_btn: None,
            scrub_frac: None,
            live_pos_secs: init_pos,
            last_tick: Instant::now(),
            poll_elapsed_secs: 0.0,
            vol_level,
            vol_muted,
            vol_app_key,
            viz_enabled: visualizer_enabled,
            beat_border_enabled,
            beat_rim_intensity,
            viz_palette,
            viz_duo,
            viz_bars: init_bars,
            viz_phase: init_phase,
            viz_pulse: init_pulse,
            viz_timer_fast: false,
            lyrics_on,
            lyrics,
        },
        lang,
        theme,
    )
}

pub fn show_tray_flyout(
    anchor_x_px: i32,
    top_px: i32,
    icons: Vec<TrayAppIcon>,
    lang: UiLang,
    theme: &ThemeConfig,
    tray_dispatcher: Box<dyn FnMut(TrayIconKey, TrayMouseEvent, i32, i32, [i32; 4])>,
) -> FlyoutOutcome {
    let hidden_apps = list_hidden_tray_windows();
    let hidden_vis = hidden_apps.len().min(HIDDEN_ROWS_MAX);
    let count = icons.len().min(TRAY_MAX_ICONS);
    let cols = if count == 0 { 4 } else { count.clamp(1, 5) };
    let width = if count == 0 && hidden_vis == 0 {
        196.0
    } else {
        let grid_w = TRAY_GRID_PAD * 2.0 + cols as f32 * TRAY_CELL_SIZE;
        if hidden_vis > 0 {
            grid_w.max(224.0)
        } else {
            grid_w.max(56.0)
        }
    };
    let grid_bottom = tray_grid_bottom_y(cols, count);
    let hidden_h = if hidden_vis > 0 {
        36.0 + hidden_vis as f32 * 34.0
    } else {
        0.0
    };
    let h = grid_bottom + TRAY_GRID_PAD + hidden_h;
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        width,
        h,
        FlyoutKind::SystemTray {
            icons,
            hidden_apps,
            cols,
            hovered_hidden: None,
            hovered: None,
            drag_icon: None,
        },
        lang,
        theme,
        Some(tray_dispatcher),
        false,
    )
}

pub fn show_wifi_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_wifi_flyout_ex(anchor_x_px, top_px, lang, theme, false)
}

pub fn show_wifi_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let cached = WIFI_CACHED_SNAP.lock().ok().and_then(|g| g.clone());
    let (status, loading) = match cached {
        Some(s) => (s, false),
        None => {
            if is_wifi_cache_initialized() {
                let (has_adapter, radio_on, wifi_conn, eth_conn) = get_cached_network_state();
                (
                    WifiStatus {
                        has_wifi_adapter: has_adapter,
                        radio_on,
                        connected: wifi_conn,
                        ethernet_connected: eth_conn,
                        ..Default::default()
                    },
                    true,
                )
            } else {
                (WifiStatus::default(), true)
            }
        }
    };
    let wl = compute_wifi_layout(&status);
    let auto_scan = status.has_wifi_adapter && status.radio_on && !status.location_restricted;
    let sw_init = if status.radio_on { 1.0 } else { 0.0 };
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        312.0,
        wl.total_h,
        FlyoutKind::Wifi {
            status,
            net_scroll: 0,
            status_note: String::new(),
            scanning: auto_scan,
            loading,
            switch_anim: sw_init,
            spin_angle: 0.0,
            password_target: None,
            password_buf: String::new(),
            password_masked: true,
            connecting_ssid: None,
            error_msg: None,
        },
        lang,
        theme,
        None,
        show_back,
    )
}

pub fn show_bluetooth_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_bluetooth_flyout_ex(anchor_x_px, top_px, lang, theme, false)
}

pub fn show_bluetooth_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let cached = BT_CACHED_SNAP.lock().ok().and_then(|g| *g);
    let cached_devs = get_cached_bt_devices().unwrap_or_default();
    let (available, radio_on, loading) = match cached {
        Some((avail, on)) => (avail, on, false),
        None => (true, false, true),
    };
    let h = compute_bt_height_sections(available, radio_on, loading, &cached_devs);
    let sw_init = if radio_on { 1.0 } else { 0.0 };
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        312.0,
        h,
        FlyoutKind::Bluetooth {
            available,
            radio_on,
            toggling: false,
            loading,
            scanning: available && radio_on,
            switch_anim: sw_init,
            spin_angle: 0.0,
            dev_scroll: 0,
            devices: cached_devs,
            busy_addr: None,
            status_note: String::new(),
        },
        lang,
        theme,
        None,
        show_back,
    )
}

pub fn show_microphone_flyout(
    anchor_x_px: i32,
    top_px: i32,
    mic_usage: MicrophoneUsageState,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    let cached = MIC_CACHED_SNAP.lock().ok().and_then(|g| g.clone());
    let (volume, muted, devices, loading) = match cached {
        Some((v, m, devs)) => (v, m, devs, false),
        None => (1.0, false, Vec::new(), true),
    };
    let vis = devices.len().clamp(1, 4) as f32;
    let h = 176.0 + vis * 34.0;
    show_flyout_window(
        anchor_x_px,
        top_px,
        320.0,
        h,
        FlyoutKind::Microphone {
            volume,
            muted,
            devices,
            mic_usage,
            loading,
        },
        lang,
        theme,
    )
}

pub fn show_projection_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_projection_flyout_ex(anchor_x_px, top_px, lang, theme, false)
}

pub fn show_projection_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let current = get_display_topology();
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        276.0,
        216.0,
        FlyoutKind::Projection { current },
        lang,
        theme,
        None,
        show_back,
    )
}

pub fn show_display_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_display_flyout_ex(anchor_x_px, top_px, lang, theme, false)
}

pub fn show_display_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let cached = DISPLAY_CACHED_SNAP.lock().ok().and_then(|g| g.clone());
    let (
        brightness,
        ddc_available,
        ddc_loading,
        displays,
        night_light,
        night_light_strength,
        night_light_kelvin,
        hdr_supported,
        hdr_enabled,
        mode_info,
        topology,
    ) = if let Some(snap) = cached {
        let live_displays = list_display_brightness_infos();
        let displays = if live_displays.is_empty() {
            snap.displays
        } else {
            live_displays
        };
        (
            snap.brightness,
            snap.ddc_available || !displays.is_empty(),
            matches!(get_ddc_brightness_state(), BrightnessState::Probing),
            displays,
            snap.night_light,
            snap.night_light_strength,
            snap.night_light_kelvin,
            snap.hdr_supported,
            snap.hdr_enabled,
            snap.mode_info,
            snap.topology,
        )
    } else {
        let displays = list_display_brightness_infos();
        let state = get_ddc_brightness_state();
        let (b, avail, loading) = match state {
            BrightnessState::Supported(v) => (v, true, false),
            BrightnessState::Probing => (0.65, !displays.is_empty(), true),
            BrightnessState::Unsupported => (0.65, !displays.is_empty(), false),
        };
        let night_light = is_night_light_enabled().unwrap_or(false);
        let (nl_s, nl_k) = get_night_light_strength();
        let (hdr_supported, hdr_enabled) = get_primary_hdr_state();
        let mode_info = get_current_display_info();
        let topology = get_display_topology();
        (
            b,
            avail,
            loading,
            displays,
            night_light,
            nl_s,
            nl_k,
            hdr_supported,
            hdr_enabled,
            mode_info,
            topology,
        )
    };
    let dl = compute_display_layout_ex(hdr_supported, displays.len(), warmth_slider_shown());
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        296.0,
        dl.total_h,
        FlyoutKind::Display {
            brightness,
            ddc_available,
            ddc_loading,
            displays,
            link_all: false,
            night_light,
            night_light_strength,
            night_light_kelvin,
            last_nl_write: Instant::now() - std::time::Duration::from_secs(2),
            hdr_supported,
            hdr_enabled,
            mode_info,
            topology,
        },
        lang,
        theme,
        None,
        show_back,
    )
}

pub fn show_battery_flyout(
    anchor_x_px: i32,
    top_px: i32,
    awake: bool,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_battery_flyout_ex(anchor_x_px, top_px, awake, lang, theme, false)
}

pub fn show_battery_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    awake: bool,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let cached = BATTERY_CACHED_SNAP.lock().ok().and_then(|g| g.clone());
    let (details, plans, health_pct, energy_saver, loading) = match cached {
        Some((d, p, hp, es)) => (d, p, hp, es, false),
        None => (
            BatteryDetails {
                present: get_battery_details().present,
                percent: 100,
                is_charging: false,
                ac_online: false,
                battery_saver: false,
                remaining_secs: None,
                time_to_full_secs: None,
                power_rate_mw: None,
                remaining_capacity_mwh: None,
                max_capacity_mwh: None,
                power_mode: PowerMode::Balanced,
                screen_timeout_dc_min: 5,
                sleep_timeout_dc_min: 15,
                battery_saver_threshold: 20,
            },
            Vec::new(),
            None,
            false,
            true,
        ),
    };
    let bl = compute_battery_layout(details.present, plans.len());
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        296.0,
        bl.total_h,
        FlyoutKind::Battery {
            details,
            plans,
            health_pct,
            energy_saver,
            awake,
            loading,
        },
        lang,
        theme,
        None,
        show_back,
    )
}

/// Reloads the notification list of an open calendar flyout after the bridge reports a change.
pub fn refresh_open_calendar_flyout() {
    FLYOUT.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return;
        };
        let Some(st) = guard.as_mut() else {
            return;
        };
        let FlyoutKind::Calendar {
            view_year,
            view_month,
            notifications,
            expanded_app,
            notif_scroll,
            now_unix_secs,
            ..
        } = &mut st.kind
        else {
            return;
        };
        *notifications = latest_notifications_snapshot();
        crate::island_notifications::mark_all_seen();
        *now_unix_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(*now_unix_secs);
        let groups = group_notifications_by_app(notifications).len();
        *notif_scroll = (*notif_scroll).min(groups.saturating_sub(CAL_MAX_VISIBLE_GROUPS));
        let height = cal_total_height(
            *view_year,
            *view_month,
            notifications,
            expanded_app.as_deref(),
            *notif_scroll,
        );
        st.resize_height_dip(height);
        st.render();
    });
}

pub fn show_calendar_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    let now = LocalDateTime::now();
    let notifications = latest_notifications_snapshot();
    crate::island_notifications::mark_all_seen();
    let bridge_disabled = matches!(
        glass_win_shell::current_notification_bridge_status(),
        NotificationBridgeStatus::Disabled
    );
    let now_unix_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let total_h = cal_total_height(now.year as i32, now.month as u32, &notifications, None, 0);
    show_flyout_window(
        anchor_x_px,
        top_px,
        CAL_WIDTH_DIP,
        total_h,
        FlyoutKind::Calendar {
            today_year: now.year as i32,
            today_month: now.month as u32,
            today_day: now.day as u32,
            today_weekday: now.weekday_idx,
            view_year: now.year as i32,
            view_month: now.month as u32,
            selected_date: None,
            bridge_disabled,
            notifications,
            expanded_app: None,
            notif_scroll: 0,
            now_unix_secs,
        },
        lang,
        theme,
    )
}
