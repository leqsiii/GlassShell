//! Creating the bar windows.

use super::*;

pub(super) fn create_bar_windows(
    mon: MonitorDescriptor,
    height_dip: f32,
    blur: bool,
    dark_mode: bool,
    usable_width: Option<f32>,
) -> windows::core::Result<(HWND, HWND, GfxSurface)> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let dpi = (mon.dpi as f32).max(96.0);
        let (bar_offset_px, width_px) = centered_bar_geometry_px(mon.width(), dpi, usable_width);
        let bar_left = mon.rect.left + bar_offset_px;
        let height_px = dip_to_px(height_dip, dpi).max(20);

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
            bar_left,
            mon.rect.top,
            width_px,
            height_px,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        )?);

        let bar_guard = HwndGuard(CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            w!("GlassShellTopBarSecondary"),
            w!("GlassShell TopBar"),
            WS_POPUP,
            bar_left,
            mon.rect.top,
            width_px,
            height_px,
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

        apply_backdrop_ex(
            backdrop_hwnd,
            if blur {
                BackdropStyle::Acrylic
            } else {
                BackdropStyle::None
            },
            dark_mode,
            false,
        );

        let _ = SetWindowPos(
            bar_hwnd,
            HWND_TOPMOST,
            bar_left,
            mon.rect.top,
            width_px,
            height_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        if blur {
            let _ = SetWindowPos(
                backdrop_hwnd,
                bar_hwnd,
                bar_left,
                mon.rect.top,
                width_px,
                height_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        } else {
            let _ = ShowWindow(backdrop_hwnd, SW_HIDE);
        }

        let surface = GfxSurface::new(bar_hwnd, width_px as u32, height_px as u32, dpi)?;
        let bar_hwnd = bar_guard.take();
        let backdrop_hwnd = backdrop_guard.take();
        Ok((bar_hwnd, backdrop_hwnd, surface))
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn new_bar_state(
    bar_hwnd: HWND,
    backdrop_hwnd: HWND,
    surface: GfxSurface,
    config: AppConfig,
    modules_cfg: TopBarModulesConfig,
    lang: UiLang,
    appbar_guard: Option<TopAppBarGuard>,
    power_notify: Option<PowerSettingNotifyGuard>,
    initial_saver: bool,
    global_menu: Rc<GlobalMenuService>,
    tray_mirror: Rc<SystemTrayMirror>,
    media_svc: Rc<MediaSessionService>,
    mic_svc: Rc<MicrophoneActivityService>,
    shared_callback: SharedCallback,
    main_mon: MonitorDescriptor,
    screen_w_px: i32,
    width_dip: f32,
    height_dip: f32,
    dpi: f32,
    telemetry: TelemetrySnapshot,
    init_edit_zones: [(TopBarZone, D2D_RECT_F); 3],
) -> TopBarState {
    TopBarState {
        extra: None,
        callback: forward_callback(&shared_callback),
        shared_callback,
        bar_hwnd,
        backdrop_hwnd,
        surface,
        cached_fonts: None,
        config,
        modules_cfg,
        lang,
        appbar_guard,
        _power_notify: power_notify,
        energy_saver_active: initial_saver,
        wall_luma: None,
        global_menu,
        tray_mirror,
        media_svc,
        mic_svc,
        popover_mgr: PopoverManager::new(),
        tray_icon_cache: BoundedLruCache::new(MAX_TOPBAR_TRAY_ICON_CACHE, 8 * 1024 * 1024, None),
        tray_drag: None,
        tray_hover: None,
        tray_expanded: false,
        tray_squeezed: Vec::new(),
        tray_fits_inline: true,
        tray_expand_spring: Spring::new(0.0, TRAY_EXPAND_SPRING_CFG),
        tray_arrow_center_x_dip: width_dip - 160.0,
        edit_mode: false,
        edit_zone_rects: init_edit_zones,
        edit_capsules: Vec::new(),
        edit_shelf_capsules: Vec::new(),
        edit_done_rect: None,
        edit_reset_rect: None,
        edit_hover_target: EditHoverTarget::None,
        edit_drag: None,
        edit_capsule_shifts: HashMap::new(),
        edit_reveal: Spring::new(0.0, glass_gfx::popover_spring(true)),
        dpi,
        monitor_hmonitor: main_mon.hmonitor,
        monitor_rect: main_mon.rect,
        screen_w_px,
        width_dip,
        height_dip,
        zone_mask: ZoneMask::FULL,
        pending_deferred_lclick: None,
        telemetry,
        zones: Vec::new(),
        tick_counter: 0,
        is_fullscreen_hidden: false,
        banner_waiting: false,
        bar_window_hidden: false,
        backdrop_visible: true,
        last_fg_hwnd: 0,
        tracking_mouse: false,
        hover_desktop_corner: false,
        drag_on_desktop_corner: false,
        hovered_zone_bounds: None,
        hovered_zone_kind: None,
        pressed_zone_bounds: None,
        pressed_zone_kind: None,
        pressed_origin_bounds: None,
        pressed_armed: false,
        active_zone_rect: None,
        active_zone_kind: None,
        last_popup_zone_tag: None,
        low_battery_warned: false,
        cur_bg: [0.06, 0.07, 0.10, 0.3],
        target_bg: [0.06, 0.07, 0.10, 0.3],
        cur_light_blend: 0.0,
        target_light_blend: 0.0,
        adaptive_debounce: AdaptiveDebounceTracker::default(),
        adaptive_burst_since: None,
        hover_left: Spring::new(0.0, SpringConfig::MACOS_MAGNIFY),
        hover_right: Spring::new(0.0, SpringConfig::MACOS_MAGNIFY),
        hover_alpha: Spring::new(0.0, SpringConfig::MACOS_FADE),
        cursor_light_x: Spring::new(0.0, glass_gfx::snappy_spring(true)),
        media_swap: TrackSwap::default(),
        media_text_w: 0.0,
        media_text_from: 0.0,
        cursor_light: Spring::new(0.0, SpringConfig::MACOS_FADE),
        slide_y: Spring::new(0.0, SpringConfig::SPRING_DOCK_HIDE),
        last_slide_px: 0,
        animating: false,
        last_frame: Instant::now(),
        island_here: false,
        notch: NotchIsland::new(),
        notch_blur: if os_backdrop_tier() == OsBackdropTier::Win11RoundedBlur {
            RoundedBlurBackdrop::new(bar_hwnd, SurfaceRole::FloatingPopover.blur_dip()).ok()
        } else {
            None
        },
        last_notch_win_h_px: 0,
        notch_consumed_down: false,
        notch_drag_origin: None,
        notch_inline_anchor_x_dip: 0.0,
        notch_center_left_dip: 0.0,
        notch_center_right_dip: 0.0,
        notch_outside_hook: HHOOK::default(),
        cached_theme_tokens: None,
        suspended: false,
        shell_suspended: false,
        last_audio_viz_on: false,
        painted_eq: EqPaint::default(),
        eq_slots: Vec::new(),
        eq_base: None,
        redraw_requested: false,
        springs_moved_last_frame: false,
    }
}

pub(super) fn create_extra_bar(
    main: &TopBarState,
    mon: MonitorDescriptor,
    index: usize,
) -> windows::core::Result<TopBarState> {
    let config = main.config.clone();
    let dpi = (mon.dpi as f32).max(96.0);
    let height_dip = main.height_dip;
    let usable_width = config
        .topbar
        .usable_width_for_resolution(mon.width(), mon.height());
    let (_, screen_w_px) = centered_bar_geometry_px(mon.width(), dpi, usable_width);
    let width_dip = screen_w_px as f32 * 96.0 / dpi;
    let height_px = dip_to_px(height_dip, dpi).max(20);
    let blur = main.effective_blur_enabled();
    let (bar_hwnd, backdrop_hwnd, surface) =
        create_bar_windows(mon, height_dip, blur, main.effective_dark(), usable_width)?;
    let appbar_guard = config
        .topbar
        .reserve_work_area
        .then(|| TopAppBarGuard::register_on_rect(bar_hwnd, mon.rect, height_px));
    let mut telemetry = main.telemetry.clone();
    telemetry.adaptive_rgb = None;
    let edit_zones = compute_edit_zone_rects(
        8.0,
        width_dip - 8.0,
        2.5,
        height_dip - 2.5,
        10.0,
        main.lang.is_rtl(),
    );
    let mut bar = new_bar_state(
        bar_hwnd,
        backdrop_hwnd,
        surface,
        config,
        TopBarModulesConfig::load_for_screen(Some(index)),
        main.lang,
        appbar_guard,
        None,
        main.energy_saver_active,
        Rc::clone(&main.global_menu),
        Rc::clone(&main.tray_mirror),
        Rc::clone(&main.media_svc),
        Rc::clone(&main.mic_svc),
        Rc::clone(&main.shared_callback),
        mon,
        screen_w_px,
        width_dip,
        height_dip,
        dpi,
        telemetry,
        edit_zones,
    );
    bar.extra = Some(ExtraScreen {
        hmonitor: mon.hmonitor,
        index,
    });
    bar.zone_mask = zone_mask_for(&bar.config.topbar, &enumerate_monitors(), mon.hmonitor);
    register_notch_drop(bar.bar_hwnd);
    bar.backdrop_visible = blur;
    bar.resample_wallpaper();
    bar.update_palette_targets(true);
    bar.refresh_telemetry(true, false);
    bar.sync_telemetry_timer();
    Ok(bar)
}
