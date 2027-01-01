//! Hidden session window: power, lock, device and timer messages.

use super::*;

/// Invisible top-level window (never `HWND_MESSAGE`) that receives Windows `WM_QUERYENDSESSION`,
/// `WM_ENDSESSION`, `WM_POWERBROADCAST`, and `WM_WTSSESSION_CHANGE` broadcasts even if no other
/// shell window is currently focused.
pub(super) struct SessionWindowGuard {
    pub(super) hwnd: HWND,
    pub(super) session_notify: Option<SessionNotifyGuard>,
    pub(super) display_notify: Option<PowerSettingNotifyGuard>,
    pub(super) acdc_notify: Option<PowerSettingNotifyGuard>,
    pub(super) energy_saver_notify: Option<PowerSettingNotifyGuard>,
    pub(super) brightness_notify: Option<PowerSettingNotifyGuard>,
    pub(super) network_notify: Option<NetworkStatusNotifyGuard>,
}

impl SessionWindowGuard {
    pub(super) fn create() -> Option<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None).ok()?;
            let cls = w!("GlassShellSessionListener");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(session_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: cls,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                cls,
                w!("GlassShell Session"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )
            .ok()?;
            let session_notify = SessionNotifyGuard::register(hwnd);
            let display_notify = PowerSettingNotifyGuard::register_display_state(hwnd);
            let acdc_notify = PowerSettingNotifyGuard::register_acdc_power_source(hwnd);
            let energy_saver_notify = PowerSettingNotifyGuard::register_energy_saver(hwnd);
            let brightness_notify = PowerSettingNotifyGuard::register_monitor_brightness(hwnd);
            let network_notify =
                NetworkStatusNotifyGuard::register(hwnd.0 as isize, WM_APP_NETWORK_STATUS_CHANGED);
            Some(Self {
                hwnd,
                session_notify,
                display_notify,
                acdc_notify,
                energy_saver_notify,
                brightness_notify,
                network_notify,
            })
        }
    }
}

impl Drop for SessionWindowGuard {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            // Unregister WTS, network, and power setting notifications before destroying the listener HWND.
            drop(self.network_notify.take());
            drop(self.brightness_notify.take());
            drop(self.energy_saver_notify.take());
            drop(self.acdc_notify.take());
            drop(self.display_notify.take());
            drop(self.session_notify.take());
            SESSION_HWND.store(0, Ordering::Release);
            OCCLUSION_TIMER_ARMED.store(false, Ordering::Release);
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_STARTUP_MEM_TRIM_ID);
                let _ = KillTimer(self.hwnd, TIMER_LIGHT_SWITCH_ID);
                let _ = KillTimer(self.hwnd, TIMER_OCCLUSION_DEBOUNCE_ID);
                let _ = KillTimer(self.hwnd, TIMER_BT_PROBE_ID);
                let _ = KillTimer(self.hwnd, TIMER_WIFI_PROBE_ID);
                let _ = KillTimer(self.hwnd, TIMER_WALLPAPER_SLIDESHOW_ID);
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

/// If GlassShell starts while Xbox mode already owns the screen, wait on the session window
/// (and its change watcher) before creating any surface, timer, hook or worker.
/// Returns `false` when the shell was asked to quit while waiting.
pub(super) fn wait_for_xbox_mode_desktop(
    session: Option<&SessionWindowGuard>,
    watcher: Option<&glass_win_shell::GamingFseWatcher>,
) -> bool {
    let active = glass_win_shell::gaming_fse_active();
    if !active {
        return true;
    }
    if !xbox_shell_should_wait_at_startup(active, watcher.is_some()) || session.is_none() {
        log_msg(
            LogLevel::Warn,
            "xbox_mode",
            "Xbox mode is active, but its change watcher is unavailable; starting the shell",
        );
        return true;
    }
    log_msg(
        LogLevel::Info,
        "xbox_mode",
        "Xbox mode is active at startup; waiting for the desktop",
    );
    // Timers and direct device/network handling wait while the shell is suspended.
    SHELL_HARD_SUSPENDED.store(true, Ordering::Release);
    struct SuspendGuard;
    impl Drop for SuspendGuard {
        fn drop(&mut self) {
            SHELL_HARD_SUSPENDED.store(false, Ordering::Release);
        }
    }
    let _suspend = SuspendGuard;
    let mut msg = MSG::default();
    loop {
        if !glass_win_shell::gaming_fse_active() {
            log_msg(
                LogLevel::Info,
                "xbox_mode",
                "Xbox mode ended; continuing startup",
            );
            return true;
        }
        // SAFETY: standard message pump on the UI thread while the session window exists.
        let ret = unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) };
        if ret.0 <= 0 {
            return false;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let quit = CMD_QUEUE.with(|q| {
            q.try_borrow().is_ok_and(|q| {
                q.iter()
                    .any(|c| matches!(c, ShellCommand::Quit | ShellCommand::RestartApp))
            })
        });
        if quit {
            return false;
        }
    }
}

pub(super) unsafe extern "system" fn session_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        m if SHELL_HARD_SUSPENDED.load(Ordering::Acquire)
            && (m == WM_TIMER
                || matches!(
                    m,
                    WM_SETTINGCHANGE
                        | WM_SYSCOLORCHANGE
                        | WM_DEVICECHANGE
                        | WM_HOTKEY
                        | WM_CONTEXTMENU
                        | WM_APP_NOTIF_BRIDGE_UPDATE
                        | WM_APP_NETWORK_STATUS_CHANGED
                        | WM_APP_THEME_BEHIND_POPUP
                        | WM_APP_WALLPAPER_APPLIED
                        | WM_APP_WALLPAPER_WATCHED
                        | WM_APP_WALLPAPER_CHANGING
                        | WM_APP_WINDOWS_THEME
                        | WM_APP_BACKDROP_SETTLED
                        | WM_APP_HARDWARE_VOLUME
                        | WM_APP_POWERTOOL_HOTKEY
                        | WM_APP_QUICK_LOOK_SPACE
                        | WM_APP_QUICK_LOOK_READY
                        | WM_APP_ALT_TAB_OPEN
                        | WM_APP_SYSTEM_TOGGLES
                        | WM_APP_WIN_P
                        | WM_APP_WIN_KEY_MENU
                        | WM_APP_ISLAND_EVENT
                        | WM_APP_LAYOUT_OBSTACLES
                )) =>
        {
            LRESULT(0)
        }
        WM_QUERYENDSESSION | WM_ENDSESSION => {
            LRESULT(handle_end_session_window_msg(msg, wparam.0).unwrap_or(0))
        }
        // `taskkill` without `/F` asks nicely. The default answer would destroy only this window and
        // leave the shell running without hotkeys and system events.
        WM_CLOSE => {
            log_msg(LogLevel::Info, "session", "Asked to close, quitting");
            push_cmd(ShellCommand::Quit);
            glass_gfx::dismiss_active_modal();
            wake_main_loop();
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE => {
            if let Some(ev) = parse_wts_session_change(wparam.0) {
                push_cmd(ShellCommand::SessionLockChanged(
                    ev == SessionLockEvent::Locked,
                ));
                wake_main_loop();
            }
            LRESULT(0)
        }
        WM_TIMECHANGE => {
            push_cmd(ShellCommand::ClockChanged);
            wake_main_loop();
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            if !is_applying_managed_work_area() {
                let picture = windows::Win32::UI::WindowsAndMessaging::SPI_SETDESKWALLPAPER;
                if msg == WM_SETTINGCHANGE && wparam.0 == picture.0 as usize {
                    picture_changed_in_windows(hwnd);
                    return LRESULT(0);
                }
                push_cmd(ShellCommand::SyncSystemSettings);
                wake_main_loop();
                if win_events::queue_waits_for_settings() {
                    // Posted for the same reason as above.
                    let posted = PostMessageW(hwnd, WM_APP_WINDOWS_THEME, WPARAM(0), LPARAM(0));
                    if let Err(e) = posted {
                        log_msg(LogLevel::Warn, "theme", &format!("not followed: {e}"));
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            push_cmd(ShellCommand::GraphicsDeviceLost);
            wake_main_loop();
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            push_cmd(ShellCommand::DisplayChanged);
            wake_main_loop();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DWMCOLORIZATIONCOLORCHANGED => {
            push_cmd(ShellCommand::DwmColorizationChanged);
            wake_main_loop();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_POWERBROADCAST => {
            if let Some(pct) = parse_monitor_brightness_broadcast(wparam.0, lparam.0) {
                push_cmd(ShellCommand::HardwareBrightnessChanged(pct));
                wake_main_loop();
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            if let Some(state) = parse_display_state_broadcast(wparam.0, lparam.0) {
                push_cmd(ShellCommand::DisplayStateChanged(state));
            } else if let Some(src) = parse_acdc_power_source_broadcast(wparam.0, lparam.0) {
                push_cmd(ShellCommand::PowerSourceChanged(src));
            } else if let Some(saver) = parse_energy_saver_broadcast(wparam.0, lparam.0) {
                push_cmd(ShellCommand::EnergySaverChanged(saver));
            } else if wparam.0 == PBT_APMPOWERSTATUSCHANGE {
                push_cmd(ShellCommand::PowerStatusChanged);
            }
            push_cmd(ShellCommand::SyncSystemSettings);
            wake_main_loop();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DEVICECHANGE => {
            if matches!(
                wparam.0,
                DBT_DEVNODES_CHANGED | DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE
            ) {
                let _ = SetTimer(hwnd, TIMER_BT_PROBE_ID, 750, None);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_HOTKEY => {
            let hk_id = wparam.0 as i32;
            if handle_volume_hotkey(hk_id, hwnd) {
                return LRESULT(0);
            }
            if hk_id == HOTKEY_SPOTLIGHT_ID {
                if is_spotlight_open() {
                    let _ = close_spotlight_if_open();
                } else if IN_SETTINGS_MODAL.load(Ordering::Acquire) {
                    open_spotlight_over_settings();
                } else {
                    push_cmd(ShellCommand::OpenSpotlight { by_key: true });
                    wake_main_loop();
                }
            } else if IN_SETTINGS_MODAL.load(Ordering::Acquire) {
                dispatch_live_powertool_hotkey_guarded(hk_id);
            } else {
                push_cmd(ShellCommand::PowerToolHotkey(hk_id));
                wake_main_loop();
            }
            LRESULT(0)
        }
        m if m == WM_APP_NOTIF_BRIDGE_UPDATE => {
            // Direct call: the command queue is not drained while the center's popover is open.
            glass_topbar::flyouts::refresh_open_calendar_flyout();
            glass_topbar::refresh_island_notifications();
            push_cmd(ShellCommand::NotificationsUpdated);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_NETWORK_STATUS_CHANGED => {
            let _ = SetTimer(hwnd, TIMER_WIFI_PROBE_ID, 600, None);
            LRESULT(0)
        }
        m if m == WM_APP_XBOX_MODE_CHANGED => {
            if glass_win_shell::gaming_fse_active() {
                glass_gfx::dismiss_all_modals();
                if IN_SETTINGS_MODAL.load(Ordering::Acquire)
                    && !glass_settings_ui::force_close_open_settings()
                {
                    log_msg(
                        LogLevel::Warn,
                        "xbox_mode",
                        "Settings could not be closed for Xbox mode",
                    );
                }
            }
            push_cmd(ShellCommand::XboxModeChanged);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_THEME_BEHIND_POPUP => {
            repaint_theme_behind_popup(hwnd);
            LRESULT(0)
        }
        m if m == WM_APP_WALLPAPER_APPLIED => {
            // Not from the queue: an open popup would hold the picture on screen.
            glass_gfx::theme_fade::release();
            put_accent_into_open_settings();
            push_cmd(ShellCommand::WallpaperApplied);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_WALLPAPER_WATCHED => {
            // The surfaces follow our own pictures already.
            if !glass_win_shell::wallpaper::just_set_a_picture() {
                picture_changed_in_windows(hwnd);
            }
            LRESULT(0)
        }
        m if m == WM_APP_WALLPAPER_CHANGING => {
            OWN_PICTURE_CHANGE_MS.store(now_millis(), Ordering::Relaxed);
            desktop_picture_changed(hwnd);
            LRESULT(0)
        }
        m if m == WM_APP_WINDOWS_THEME => {
            let os_dark = is_windows_dark_theme_enabled();
            let follows = glass_settings_ui::open_settings_config()
                .is_some_and(|mut cfg| cfg.theme.sync_system_dark_mode(os_dark));
            if follows {
                glass_settings_ui::change_open_settings_config(move |cfg| {
                    cfg.theme.sync_system_dark_mode(os_dark);
                });
            }
            LRESULT(0)
        }
        m if m == WM_APP_BACKDROP_SETTLED => {
            // The cover goes first, the wallpaper a moment later: repainting everything between
            // the two costs a frame in the middle of the fade.
            if glass_gfx::wallpaper_follow::is_running() {
                return LRESULT(0);
            }
            backdrop_settled();
            if let Some(cfg) = glass_settings_ui::open_settings_config() {
                follow_windows_wallpaper_accent(&cfg.wallpaper, hwnd);
            }
            push_cmd(ShellCommand::BackdropSettled);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_HARDWARE_VOLUME => {
            push_cmd(ShellCommand::HardwareVolumeChanged);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_POWERTOOL_HOTKEY => {
            let hk_id = wparam.0 as i32;
            if IN_SETTINGS_MODAL.load(Ordering::Acquire) {
                dispatch_live_powertool_hotkey_guarded(hk_id);
            } else {
                push_cmd(ShellCommand::PowerToolHotkey(hk_id));
                wake_main_loop();
            }
            LRESULT(0)
        }
        m if m == WM_APP_QUICK_LOOK_SPACE => {
            push_cmd(ShellCommand::QuickLookSpace(wparam.0 as isize));
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_QUICK_LOOK_READY => {
            push_cmd(ShellCommand::QuickLookReady);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_ALT_TAB_OPEN => {
            let (reverse, sticky) = ((wparam.0 & 1) != 0, (wparam.0 & 2) != 0);
            // Settings and other persistent windows stay open under the switcher.
            if glass_gfx::persistent_modal_open() {
                open_alt_tab_over_modal(reverse, sticky);
                return LRESULT(0);
            }
            // Flyouts, menus and overlays close now instead of holding the switcher in their queue.
            if glass_gfx::defer_until_popups_dismissed(hwnd, msg, wparam, lparam) {
                return LRESULT(0);
            }
            push_cmd(ShellCommand::OpenAltTab { reverse, sticky });
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_SYSTEM_TOGGLES => {
            push_cmd(ShellCommand::SystemTogglesChanged);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_WIN_P => {
            if IN_SETTINGS_MODAL.load(Ordering::Acquire) {
                return LRESULT(0);
            }
            if is_spotlight_open() {
                let _ = close_spotlight_if_open();
            }
            // A second `Win+P` closes the popover.
            if glass_gfx::active_modal_hwnd() != 0 {
                let _ = glass_gfx::dismiss_active_modal();
                return LRESULT(0);
            }
            push_cmd(ShellCommand::OpenProjectionMenu);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_WIN_KEY_MENU => {
            if is_logo_menu_open() {
                let _ = glass_gfx::dismiss_active_modal();
                return LRESULT(0);
            }
            if is_spotlight_open() {
                let _ = close_spotlight_if_open();
                return LRESULT(0);
            }
            if IN_SETTINGS_MODAL.load(Ordering::Acquire) {
                // The hook has already kept Windows from opening its own Start. The tap waits for
                // Settings to close; `forget_waiting_windows` drops it if the user stays.
                if glass_settings_ui::close_open_settings()
                    && !WIN_MENU_TOGGLE_QUEUED.swap(true, Ordering::AcqRel)
                {
                    push_cmd(ShellCommand::WinKeyTap);
                }
                return LRESULT(0);
            }
            if close_start_if_open() || close_launchpad_if_open() {
                return LRESULT(0);
            }
            if glass_gfx::active_modal_hwnd() != 0 {
                // A menu goes with everything it was opened from: a popup left behind would keep the
                // tap waiting, with nothing on screen.
                let (wp, lp) = (WPARAM(0), LPARAM(0));
                let _ = glass_gfx::defer_until_popups_dismissed(hwnd, WM_APP_WIN_KEY_MENU, wp, lp)
                    || glass_gfx::defer_until_modal_closed(hwnd, WM_APP_WIN_KEY_MENU, wp, lp);
                return LRESULT(0);
            }
            if !WIN_MENU_TOGGLE_QUEUED.swap(true, Ordering::AcqRel) {
                push_cmd(ShellCommand::WinKeyTap);
                wake_main_loop();
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_STARTUP_MEM_TRIM_ID => {
            let _ = KillTimer(hwnd, TIMER_STARTUP_MEM_TRIM_ID);
            push_cmd(ShellCommand::TrimIdleMemory);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_LIGHT_SWITCH_ID => {
            push_cmd(ShellCommand::CheckLightSwitch);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_OCCLUSION_DEBOUNCE_ID => {
            let _ = KillTimer(hwnd, TIMER_OCCLUSION_DEBOUNCE_ID);
            OCCLUSION_TIMER_ARMED.store(false, Ordering::Release);
            push_cmd(ShellCommand::CheckWindowBounds);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_DONGLE_POLL_ID => {
            push_cmd(ShellCommand::ProbeDongleMice);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_PODS_SCAN_ID => {
            push_cmd(ShellCommand::ScanPods);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_PODS_STOP_ID => {
            let _ = KillTimer(hwnd, TIMER_PODS_STOP_ID);
            record_pods_history();
            // Ear detection keeps listening between the battery windows.
            if !EAR_WATCH.load(Ordering::Acquire) {
                stop_pods_watch();
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_BT_PROBE_ID => {
            let _ = KillTimer(hwnd, TIMER_BT_PROBE_ID);
            push_cmd(ShellCommand::ProbeBluetoothDevices);
            push_cmd(ShellCommand::ProbeDongleMice);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_WIFI_PROBE_ID => {
            let _ = KillTimer(hwnd, TIMER_WIFI_PROBE_ID);
            push_cmd(ShellCommand::ProbeWifiStatus);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_WALLPAPER_SLIDESHOW_ID => {
            push_cmd(ShellCommand::SlideshowTick);
            wake_main_loop();
            LRESULT(0)
        }
        _ => {
            let ipc = open_settings_ipc_msg();
            if ipc != 0 && msg == ipc {
                push_cmd(ShellCommand::OpenSettings);
                wake_main_loop();
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}
