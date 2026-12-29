//! Background reads that fill an open flyout.

use super::*;

pub(super) fn spawn_media_flyout_poll(hwnd: HWND) {
    if MEDIA_POLL_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return;
    }
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        struct InFlightGuard(&'static AtomicBool);
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _guard = InFlightGuard(&MEDIA_POLL_IN_FLIGHT);
        let mut fresh = query_all_media_sessions_with_artwork();
        fresh.truncate(4);
        if let Ok(mut g) = PENDING_MEDIA_POLL.lock() {
            *g = Some(fresh);
        }
        drop(_guard);
        if FLYOUT_OPEN.load(Ordering::SeqCst) {
            unsafe {
                let h = HWND(hwnd_raw as *mut _);
                if windows::Win32::UI::WindowsAndMessaging::IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_MEDIA_POLL_DONE, WPARAM(0), LPARAM(0));
                }
            }
        }
    });
}

pub(super) fn spawn_wifi_refresh(hwnd: HWND, session_gen: u64, cancel: Arc<AtomicBool>) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let quick = get_wifi_status();
        if cancel.load(Ordering::Acquire) {
            return;
        }
        if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
            *g = Some(quick.clone());
        }
        if quick.has_wifi_adapter && quick.radio_on && !quick.location_restricted {
            push_async_update_gen(
                hwnd_raw,
                session_gen,
                FlyoutAsyncUpdate::WifiQuick { status: quick },
            );
            let (mut fresh, outcome) = scan_wifi_on_demand(3200, &cancel);
            if cancel.load(Ordering::Acquire) {
                return;
            }
            if outcome == WifiScanOutcome::AccessDenied {
                fresh.location_restricted = true;
            }
            if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                *g = Some(fresh.clone());
            }
            push_async_update_gen(
                hwnd_raw,
                session_gen,
                FlyoutAsyncUpdate::Wifi {
                    open_settings: false,
                    status: fresh,
                },
            );
        } else {
            push_async_update_gen(
                hwnd_raw,
                session_gen,
                FlyoutAsyncUpdate::Wifi {
                    open_settings: false,
                    status: quick,
                },
            );
        }
    });
}

pub(super) fn spawn_bt_toggle(
    hwnd: HWND,
    session_gen: u64,
    cancel: Arc<AtomicBool>,
    target_on: bool,
) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let _ = set_bluetooth_radio_enabled(target_on);
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let (avail, now_on) = query_bluetooth_radio_state();
        let devices = if avail && now_on && !cancel.load(Ordering::Acquire) {
            list_bluetooth_devices_cancelable(false, &cancel)
        } else {
            Vec::new()
        };
        if let Ok(mut g) = BT_CACHED_SNAP.lock() {
            *g = Some((avail, now_on));
        }
        push_async_update_gen(
            hwnd_raw,
            session_gen,
            FlyoutAsyncUpdate::Bluetooth {
                available: avail,
                radio_on: now_on,
                devices,
                scan_done: !(avail && now_on),
            },
        );
        if avail && now_on && !cancel.load(Ordering::Acquire) {
            let discovered = list_bluetooth_devices_cancelable(true, &cancel);
            if cancel.load(Ordering::Acquire) {
                return;
            }
            push_async_update_gen(
                hwnd_raw,
                session_gen,
                FlyoutAsyncUpdate::Bluetooth {
                    available: avail,
                    radio_on: now_on,
                    devices: discovered,
                    scan_done: true,
                },
            );
        }
    });
}

/// One refresh at a time. A request made meanwhile is kept, and the worker runs once more for it,
/// so the flyout that asked gets an answer addressed to its own window and session.
pub(super) struct Coalesced<T>(Mutex<(bool, Option<T>)>);

impl<T: Send + 'static> Coalesced<T> {
    pub(super) const fn new() -> Self {
        Self(Mutex::new((false, None)))
    }

    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, (bool, Option<T>)> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn run(&'static self, request: T, pass: impl Fn(T) + Send + 'static) {
        {
            let mut state = self.lock();
            if state.0 {
                state.1 = Some(request);
                return;
            }
            state.0 = true;
        }
        let worker = move || {
            let mut request = request;
            loop {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pass(request))).is_err()
                {
                    log_msg(LogLevel::Warn, "flyout", "A flyout refresh panicked");
                }
                let mut state = self.lock();
                match state.1.take() {
                    Some(next) => request = next,
                    None => {
                        state.0 = false;
                        break;
                    }
                }
            }
        };
        if let Err(e) = std::thread::Builder::new()
            .name("glass-flyout-refresh".into())
            .spawn(worker)
        {
            *self.lock() = (false, None);
            log_msg(LogLevel::Warn, "flyout", &format!("No refresh: {e}"));
        }
    }
}

pub(super) fn spawn_sound_refresh(hwnd: HWND, spatial_off_label: String) {
    static QUEUE: Coalesced<(isize, u64, String)> = Coalesced::new();
    let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
    let request = (hwnd.0 as isize, session_gen, spatial_off_label);
    QUEUE.run(request, |(hwnd_raw, session_gen, spatial_off_label)| {
        let _com = ComApartmentGuard::init_mta();
        let snap = load_sound_snapshot(&spatial_off_label);
        if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
            *g = Some(snap.clone());
        }
        push_async_update_gen(
            hwnd_raw,
            session_gen,
            FlyoutAsyncUpdate::Sound {
                open_settings: false,
                snap: Some(snap),
            },
        );
    });
}

pub(super) fn spawn_bt_refresh(
    hwnd: HWND,
    session_gen: u64,
    cancel: Arc<AtomicBool>,
    allow_inquiry: bool,
) {
    static QUEUE: Coalesced<(isize, u64, Arc<AtomicBool>)> = Coalesced::new();
    let request = (hwnd.0 as isize, session_gen, cancel);
    let pass = move |(hwnd_raw, session_gen, cancel): (isize, u64, Arc<AtomicBool>)| {
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let (available, radio_on) = query_bluetooth_radio_state();
        if let Ok(mut g) = BT_CACHED_SNAP.lock() {
            *g = Some((available, radio_on));
        }
        let fast_devices = if available && radio_on && !cancel.load(Ordering::Acquire) {
            list_bluetooth_devices_cancelable(false, &cancel)
        } else {
            Vec::new()
        };
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let will_inquire = allow_inquiry && available && radio_on;
        push_async_update_gen(
            hwnd_raw,
            session_gen,
            FlyoutAsyncUpdate::Bluetooth {
                available,
                radio_on,
                devices: fast_devices,
                scan_done: !will_inquire,
            },
        );
        if will_inquire && !cancel.load(Ordering::Acquire) {
            let discovered = list_bluetooth_devices_cancelable(true, &cancel);
            if cancel.load(Ordering::Acquire) {
                return;
            }
            push_async_update_gen(
                hwnd_raw,
                session_gen,
                FlyoutAsyncUpdate::Bluetooth {
                    available,
                    radio_on,
                    devices: discovered,
                    scan_done: true,
                },
            );
        }
    };
    // The inquiry belongs to one flyout and is cancelled with it, so it never waits in the queue.
    if allow_inquiry {
        std::thread::spawn(move || pass(request));
    } else {
        QUEUE.run(request, pass);
    }
}

pub(super) fn spawn_mic_refresh(hwnd: HWND) {
    static QUEUE: Coalesced<(isize, u64)> = Coalesced::new();
    let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
    QUEUE.run((hwnd.0 as isize, session_gen), |(hwnd_raw, session_gen)| {
        let _com = ComApartmentGuard::init_mta();
        let (volume, muted) = get_master_mic_volume().unwrap_or((1.0, false));
        let devices = list_audio_input_devices();
        if let Ok(mut g) = MIC_CACHED_SNAP.lock() {
            *g = Some((volume, muted, devices.clone()));
        }
        push_async_update_gen(
            hwnd_raw,
            session_gen,
            FlyoutAsyncUpdate::Microphone {
                open_settings: false,
                volume,
                muted,
                devices,
            },
        );
    });
}

pub(super) fn spawn_battery_refresh(hwnd: HWND) {
    static QUEUE: Coalesced<(isize, u64)> = Coalesced::new();
    let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
    QUEUE.run((hwnd.0 as isize, session_gen), |(hwnd_raw, session_gen)| {
        let details = get_battery_details();
        let plans = list_power_plans();
        let health_pct = get_battery_health_percent_blocking();
        let energy_saver = details.battery_saver
            || details.power_mode == PowerMode::PowerSaver
            || is_energy_saver_effective();
        if let Ok(mut g) = BATTERY_CACHED_SNAP.lock() {
            *g = Some((details.clone(), plans.clone(), health_pct, energy_saver));
        }
        push_async_update_gen(
            hwnd_raw,
            session_gen,
            FlyoutAsyncUpdate::Battery {
                details,
                plans,
                health_pct,
                energy_saver,
            },
        );
    });
}

pub(super) fn spawn_display_refresh(hwnd: HWND) {
    static QUEUE: Coalesced<(isize, u64)> = Coalesced::new();
    let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
    QUEUE.run((hwnd.0 as isize, session_gen), |(hwnd_raw, session_gen)| {
        let ddc_state = get_ddc_brightness_state();
        let ddc = match ddc_state {
            BrightnessState::Supported(v) => Some(v),
            _ => None,
        };
        let displays = list_display_brightness_infos();
        let night_light = is_night_light_enabled().unwrap_or(false);
        let (nl_strength, nl_kelvin) = get_night_light_strength();
        let (hdr_supported, hdr_enabled) = get_primary_hdr_state();
        let mode_info = get_current_display_info();
        let topology = get_display_topology();
        let snap = DisplaySnapshot {
            brightness: ddc.unwrap_or(0.65),
            ddc_available: ddc.is_some() || !displays.is_empty(),
            displays,
            night_light,
            night_light_strength: nl_strength,
            night_light_kelvin: nl_kelvin,
            hdr_supported,
            hdr_enabled,
            mode_info,
            topology,
        };
        if let Ok(mut g) = DISPLAY_CACHED_SNAP.lock() {
            *g = Some(snap.clone());
        }
        push_async_update_gen(hwnd_raw, session_gen, FlyoutAsyncUpdate::Display(snap));
    });
}
