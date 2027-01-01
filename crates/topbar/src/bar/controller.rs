//! What the app calls to run the bar.

use super::*;

pub struct TopBarController {
    pub hwnd: HWND,
    pub(super) backdrop_hwnd: HWND,
}

impl TopBarController {
    pub fn create(
        config: AppConfig,
        callback: Box<dyn FnMut(TopBarAction)>,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;

            let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

            let bc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(topbar_backdrop_proc),
                hInstance: hinstance.into(),
                hCursor: arrow,
                lpszClassName: w!("GlassShellTopBarBackdrop"),
                ..Default::default()
            };
            RegisterClassExW(&bc);

            let app_icon = windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                hinstance,
                glass_gfx::APP_ICON_RES_ID,
            )
            .unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(topbar_wnd_proc),
                hInstance: hinstance.into(),
                hIcon: app_icon,
                hIconSm: app_icon,
                hCursor: arrow,
                lpszClassName: w!("GlassShellTopBar"),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let sc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(topbar_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: arrow,
                lpszClassName: w!("GlassShellTopBarSecondary"),
                ..Default::default()
            };
            RegisterClassExW(&sc);

            let main_mon = main_topbar_monitor(&config.topbar);
            let main_dpi = (main_mon.dpi as f32).max(96.0);
            let main_usable_width = config
                .topbar
                .usable_width_for_resolution(main_mon.width(), main_mon.height());
            let (main_bar_offset_px, screen_w_px) =
                centered_bar_geometry_px(main_mon.width(), main_dpi, main_usable_width);
            let main_bar_left = main_mon.rect.left + main_bar_offset_px;

            struct HwndGuard(HWND);
            impl HwndGuard {
                fn hwnd(&self) -> HWND {
                    self.0
                }
                fn take(mut self) -> HWND {
                    let h = self.0;
                    self.0 = HWND::default();
                    h
                }
            }
            impl Drop for HwndGuard {
                fn drop(&mut self) {
                    if !self.0 .0.is_null() {
                        unsafe {
                            let _ = DestroyWindow(self.0);
                        }
                    }
                }
            }

            let backdrop_guard = HwndGuard(CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                w!("GlassShellTopBarBackdrop"),
                w!(""),
                WS_POPUP,
                main_bar_left,
                main_mon.rect.top,
                screen_w_px,
                28,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )?);

            let bar_guard = HwndGuard(CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("GlassShellTopBar"),
                w!("GlassShell TopBar"),
                WS_POPUP,
                main_bar_left,
                main_mon.rect.top,
                screen_w_px,
                28,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )?);

            let backdrop_hwnd = backdrop_guard.hwnd();
            let bar_hwnd = bar_guard.hwnd();

            // Disable Windows 11 automatic 1px DWM border and corner rounding on the bar HWND.
            const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
            let corner = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                bar_hwnd,
                DWMWA_BORDER_COLOR,
                &DWMWA_COLOR_NONE as *const _ as *const _,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                bar_hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of_val(&corner) as u32,
            );

            let dpi = main_dpi;
            let height_dip = config.topbar.height;
            let height_px = dip_to_px(height_dip, dpi).max(20);
            let width_dip = screen_w_px as f32 * 96.0 / dpi;

            let initial_saver = is_energy_saver_effective();
            let initial_blur = config.effective_blur(initial_saver);
            apply_backdrop_ex(
                backdrop_hwnd,
                if initial_blur {
                    BackdropStyle::Acrylic
                } else {
                    BackdropStyle::None
                },
                config.theme.dark_mode,
                false,
            );

            if config.topbar.enabled {
                if initial_blur {
                    defer_window_pos_pair(
                        (
                            bar_hwnd,
                            HWND_TOPMOST,
                            main_bar_left,
                            main_mon.rect.top,
                            screen_w_px,
                            height_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ),
                        (
                            backdrop_hwnd,
                            bar_hwnd,
                            main_bar_left,
                            main_mon.rect.top,
                            screen_w_px,
                            height_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ),
                    );
                } else {
                    let _ = ShowWindow(backdrop_hwnd, SW_HIDE);
                    let _ = SetWindowPos(
                        bar_hwnd,
                        HWND_TOPMOST,
                        main_bar_left,
                        main_mon.rect.top,
                        screen_w_px,
                        height_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }

            let appbar_guard = if config.topbar.enabled && config.topbar.reserve_work_area {
                Some(TopAppBarGuard::register_on_rect(
                    bar_hwnd,
                    main_mon.rect,
                    height_px,
                ))
            } else {
                None
            };

            let surface = GfxSurface::new(bar_hwnd, screen_w_px as u32, height_px as u32, dpi)?;
            let bar_hwnd = bar_guard.take();
            let backdrop_hwnd = backdrop_guard.take();
            let power_notify = PowerSettingNotifyGuard::register_energy_saver(bar_hwnd);
            let global_menu = Rc::new(GlobalMenuService::start(
                bar_hwnd.0 as isize,
                WM_APP_TOPBAR_ASYNC_UPDATE,
            ));
            let tray_mirror = Rc::new(SystemTrayMirror::start(
                bar_hwnd.0 as isize,
                WM_APP_TOPBAR_ASYNC_UPDATE,
                config.topbar.tray_pin_overrides.clone(),
            ));
            let media_svc = Rc::new(MediaSessionService::start(
                bar_hwnd.0 as isize,
                WM_APP_MEDIA_UPDATE,
            ));
            let mic_svc = Rc::new(MicrophoneActivityService::start(
                bar_hwnd.0 as isize,
                WM_APP_MIC_UPDATE,
            ));
            let mut modules_cfg = TopBarModulesConfig::load_or_create();
            let mut config = config;
            let mut modules_changed = false;
            let mut config_fixed = false;
            if config.topbar.clock_centered != modules_cfg.is_clock_centered() {
                if modules_cfg.is_clock_centered() {
                    config.topbar.clock_centered = true;
                    config_fixed = true;
                } else {
                    modules_cfg.sync_clock_centered(true);
                    modules_changed = true;
                }
            }
            if config.topbar.weather.enabled != modules_cfg.is_weather_enabled() {
                if config.topbar.weather.enabled {
                    modules_cfg.sync_weather_enabled(true);
                    modules_changed = true;
                } else {
                    config.topbar.weather.enabled = true;
                    config_fixed = true;
                }
            }
            if modules_changed {
                let _ = modules_cfg.save_atomic();
            }
            let lang = detect_os_lang(&config.general.language);
            let telemetry = TelemetrySnapshot::capture(
                &global_menu,
                &tray_mirror,
                &media_svc,
                &mic_svc,
                config.powertools.awake,
                &config.topbar,
                lang,
                config.topbar.adaptive_color,
                height_px,
                None,
                None,
                Some(main_mon.rect),
            );

            let init_edit_zones = compute_edit_zone_rects(
                8.0,
                width_dip - 8.0,
                2.5,
                height_dip - 2.5,
                10.0,
                lang.is_rtl(),
            );

            let shared_callback: SharedCallback = Rc::new(RefCell::new(callback));
            MAIN_BAR_HWND.store(bar_hwnd.0 as isize, std::sync::atomic::Ordering::Release);
            let mut state = new_bar_state(
                bar_hwnd,
                backdrop_hwnd,
                surface,
                config,
                modules_cfg,
                lang,
                appbar_guard,
                power_notify,
                initial_saver,
                global_menu,
                tray_mirror,
                media_svc,
                mic_svc,
                shared_callback,
                main_mon,
                screen_w_px,
                width_dip,
                height_dip,
                dpi,
                telemetry,
                init_edit_zones,
            );
            state
                .notch
                .apply_island_config(&state.config.topbar.glass_island);
            glass_powertools::set_glass_island_config_snapshot(
                state.config.topbar.glass_island.clone(),
            );
            state.resample_wallpaper();
            state.update_palette_targets(true);
            state.sync_extra_bars(true);
            state.refresh_telemetry(true, true);

            if !state.config.topbar.enabled || state.is_fullscreen_hidden {
                let _ = ShowWindow(bar_hwnd, SW_HIDE);
                let _ = ShowWindow(backdrop_hwnd, SW_HIDE);
                state.bar_window_hidden = true;
                state.backdrop_visible = false;
            }

            set_tray_maint_interval_ms(
                glass_core::PerformanceProfile::current().tray_maint_interval_ms(),
            );
            glass_win_shell::set_tray_reader_bar_enabled(state.config.topbar.enabled);
            state.sync_telemetry_timer();
            glass_powertools::register_glass_island_topbar_hwnd(bar_hwnd.0 as isize);
            register_notch_drop(bar_hwnd);
            let fixed = config_fixed.then(|| state.config.clone());
            TOPBAR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    *g = Some(state);
                }
            });
            if let Some(cfg) = fixed {
                invoke_topbar_callback_unlocked(TopBarAction::ConfigChanged(cfg));
            }

            Ok(Self {
                hwnd: bar_hwnd,
                backdrop_hwnd,
            })
        }
    }

    pub fn is_animating(&self) -> bool {
        is_topbar_animating_global()
    }

    pub fn needs_every_frame(&self) -> bool {
        any_bar(|st| {
            !st.shell_suspended
                && (st.springs_moved_last_frame || (st.animating && !st.last_audio_viz_on))
        })
    }

    pub fn step_frame(&self) {
        step_topbar_frame_global();
    }

    pub fn refresh_foreground(&self) {
        for_each_bar(|st| {
            st.refresh_telemetry(false, true);
            st.schedule_adaptive_debounce();
        });
    }

    /// Recolors at once without a UIA global-menu probe, then again when the window settles.
    pub fn refresh_adaptive_only(&self) {
        for_each_bar(|st| {
            st.resample_adaptive_color();
            // Fullscreen must hide the bar at once.
            st.sync_fullscreen();
            st.schedule_adaptive_debounce();
        });
    }

    /// Triggers an event-driven adaptive color re-sample (e.g. `WM_DWMCOLORIZATIONCOLORCHANGED`,
    /// `WM_SETTINGCHANGE`, or `EVENT_OBJECT_LOCATIONCHANGE`) with bounded one-shot retries.
    /// Call after the wallpaper changed, for the same reason as in the widgets.
    pub fn refresh_wallpaper(&self) {
        for_each_bar(|st| {
            st.resample_wallpaper();
            st.update_palette_targets(false);
        });
    }

    pub fn refresh_adaptive_color(&self) {
        for_each_bar(|st| {
            clear_top_color_cache();
            st.refresh_telemetry(false, false);
            st.schedule_adaptive_debounce();
        });
    }

    /// Rebuilds per-monitor Top Bar work area and secondary bars cleanly on `WM_DISPLAYCHANGE`.
    /// Rebuilds the bars on the new GPU device and repaints them.
    pub fn handle_device_lost(&self) {
        for_each_bar(|st| {
            if st.shell_suspended {
                return;
            }
            if st.surface.recover_from_device_loss(st.bar_hwnd, "topbar") {
                st.tray_icon_cache.clear();
                st.cached_fonts = None;
                st.notch.clear_gpu_caches();
            }
            st.recompute_display_metrics(true);
        });
    }

    pub fn handle_display_change(&self) {
        for_each_bar(|st| {
            st.recompute_display_metrics(true);
            st.resample_adaptive_color();
        });
    }

    /// Refreshes Top Bar audio/volume indicator immediately after an event-driven CoreAudio callback.
    pub fn refresh_audio_telemetry(&self) {
        for_each_bar(|st| {
            if !st.suspended && !st.is_fullscreen_hidden && st.config.topbar.enabled {
                st.refresh_telemetry(true, false);
            }
        });
    }

    /// Refreshes Top Bar status badges (keyboard layout, battery/AC, Wi-Fi/Bluetooth) on OS events.
    pub fn refresh_status_telemetry(&self) {
        for_each_bar(|st| {
            if !st.suspended && !st.is_fullscreen_hidden && st.config.topbar.enabled {
                st.refresh_telemetry(true, false);
            }
            st.sync_telemetry_timer();
        });
    }

    pub fn apply_config(&self, cfg: AppConfig) {
        for_each_bar(|st| {
            st.apply_config(cfg.clone());
        });
    }

    pub fn enter_edit_mode(&self) {
        TOPBAR.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.enter_edit_mode();
                }
            }
        });
    }

    pub fn open_system_logo_menu(&self) {
        open_system_logo_menu();
    }

    /// The display projection popover in the top corner of the cursor's monitor (`Win+P`).
    pub fn open_projection_menu(&self) {
        // Released before the popover runs its modal loop.
        let meta = TOPBAR.with(|c| {
            let guard = c.try_borrow().ok()?;
            let st = guard.as_ref()?;
            let mon = glass_gfx::monitor_from_cursor();
            let edge = dip_to_px(12.0, mon.dpi);
            let under_this_bar = st.monitor_rect.left == mon.rect.left && !st.is_fullscreen_hidden;
            let (left, right) = st
                .popup_x_bounds_px()
                .filter(|_| under_this_bar)
                .unwrap_or((mon.work_rect.left, mon.work_rect.right));
            let x = if st.lang.is_rtl() {
                left + edge
            } else {
                right - edge
            };
            let under_bar =
                st.monitor_rect.top + dip_to_px(st.height_dip + TOPBAR_POPOVER_GAP_DIP, st.dpi);
            let y = if under_this_bar {
                under_bar
            } else {
                mon.work_rect.top + edge
            };
            Some((x, y, st.lang, st.effective_theme()))
        });
        let _popup_bounds_guard = active_bar_popup_bounds();
        if let Some((x, y, lang, theme)) = meta {
            let _ = show_projection_flyout_ex(x, y, lang, &theme, false);
        }
    }

    pub fn set_suspended(&self, paused: bool) {
        for_each_bar(|st| {
            if st.suspended == paused {
                return;
            }
            st.suspended = paused;
            if paused {
                st.cancel_adaptive_debounce();
                unsafe {
                    let _ = KillTimer(st.bar_hwnd, TIMER_TELEMETRY_ID);
                    let _ = KillTimer(st.bar_hwnd, TIMER_NOTCH_REVERT_ID);
                }
                st.last_audio_viz_on = false;
                audio_viz_set_active(false);
                st.sync_notch_outside_hook();
            } else if st.config.topbar.enabled {
                st.refresh_telemetry(true, false);
                st.sync_telemetry_timer();
            }
        });
    }

    /// Hard shell suspension for Xbox Full Screen Experience: hides every bar and backdrop,
    /// cancels timers/popups/hooks, releases work-area reservations and stops tray/banner visuals.
    /// Idempotent and safe in any UI state.
    pub fn set_shell_suspended(&self, suspended: bool) {
        let active = TOPBAR.with(|c| {
            let Ok(mut guard) = c.try_borrow_mut() else {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "topbar",
                    "Shell suspension skipped: the TopBar is busy",
                );
                return None;
            };
            let st = guard.as_ref()?;
            if st.shell_suspended == suspended {
                return None;
            }
            guard.take()
        });
        let Some(mut active) = active else {
            return;
        };
        if suspended {
            if own_popup_open() {
                let _ = dismiss_active_modal();
            }
            hide_tray_tooltip();
            destroy_media_banner();
            set_media_banner_visualizer_enabled(false);

            let mut parked = PARKED.with(|p| {
                p.try_borrow_mut()
                    .ok()
                    .map(|mut p| std::mem::take(&mut *p))
                    .unwrap_or_default()
            });
            active.suspend_shell();
            for bar in parked.iter_mut() {
                bar.suspend_shell();
            }
            audio_viz_set_active(false);
            PARKED.with(|p| {
                if let Ok(mut p) = p.try_borrow_mut() {
                    *p = parked;
                }
            });
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    *guard = Some(active);
                }
            });
            glass_gfx::trim_gpu_memory();
        } else {
            let mut parked = PARKED.with(|p| {
                p.try_borrow_mut()
                    .ok()
                    .map(|mut p| std::mem::take(&mut *p))
                    .unwrap_or_default()
            });
            for bar in parked.iter_mut() {
                bar.resume_from_shell();
            }
            PARKED.with(|p| {
                if let Ok(mut p) = p.try_borrow_mut() {
                    *p = parked;
                }
            });
            active.resume_from_shell();
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    *guard = Some(active);
                }
            });
            audio_viz_set_active(any_bar(|st| st.last_audio_viz_on));
            hide_tray_tooltip();
        }
    }
}

impl Drop for TopBarController {
    fn drop(&mut self) {
        audio_viz_set_active(false);
        glass_powertools::register_glass_island_topbar_hwnd(0);
        // The main bar must be the active one before the copies go.
        activate_bar(self.hwnd);
        for bar in PARKED.with(|p| std::mem::take(&mut *p.borrow_mut())) {
            destroy_extra_bar(bar);
        }
        MAIN_BAR_HWND.store(0, std::sync::atomic::Ordering::Release);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TELEMETRY_ID);
            let _ = KillTimer(self.hwnd, TIMER_ADAPTIVE_DEBOUNCE1_ID);
            let _ = KillTimer(self.hwnd, TIMER_ADAPTIVE_DEBOUNCE2_ID);
            let _ = KillTimer(self.hwnd, TIMER_NOTCH_REVERT_ID);
            let _ = KillTimer(self.hwnd, TIMER_DRAG_DESKTOP_ID);
        }
        TOPBAR.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(mut st) = g.take() {
                    st.suspended = true;
                    st.sync_notch_outside_hook();
                }
            }
        });
        destroy_tray_tooltip();
        destroy_media_banner();
        unsafe {
            if !self.hwnd.0.is_null() {
                let _ = RevokeDragDrop(self.hwnd);
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.backdrop_hwnd.0.is_null() {
                let _ = DestroyWindow(self.backdrop_hwnd);
            }
        }
    }
}
