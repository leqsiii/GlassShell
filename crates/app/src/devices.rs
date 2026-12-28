//! Bluetooth, earphones, gamepads and dongle mice: probes and battery cards.

use super::*;

/// Set while the scan stays on for ear detection.
pub(super) static EAR_WATCH: AtomicBool = AtomicBool::new(false);

/// Stores the charge of the earphones heard in the latest scan window.
pub(super) fn record_pods_history() {
    for d in get_cached_bt_devices().unwrap_or_default() {
        if d.state != BtConnectionState::Connected {
            continue;
        }
        let Some(pods) = d.apple_pid.and_then(fresh_pods_battery) else {
            continue;
        };
        if let Some(pct) = pods.headline_pct() {
            let charging = [pods.single, pods.left, pods.right]
                .into_iter()
                .flatten()
                .any(|p| p.charging);
            record_battery(&bt_battery_key(d.address), pct, charging);
        }
    }
}

/// Stores what Windows just enumerated. Earphones read over the air are stored per scan instead.
pub(super) fn record_bt_history(devices: &[BtDeviceInfo]) {
    for d in devices {
        // Never mix sources: what Windows says about AirPods is not what they say themselves.
        if d.state != BtConnectionState::Connected || d.apple_pid.is_some_and(is_proximity_model) {
            continue;
        }
        if let Some(pct) = d.battery_pct {
            record_battery(&bt_battery_key(d.address), pct, false);
        }
    }
}

/// Gamepads that Bluetooth does not already list with a percentage.
pub(super) fn unlisted_gamepads(devices: &[BtDeviceInfo]) -> Vec<Gamepad> {
    let listed: Vec<u8> = devices
        .iter()
        .filter(|d| {
            d.state == BtConnectionState::Connected && d.device_type == BtDeviceType::Gamepad
        })
        .filter_map(|d| d.battery_pct)
        .collect();
    without_listed(gamepads(), &listed)
}

/// XInput gives a level, not a number: it goes into the name, and no percentage is shown.
pub(super) fn gamepad_card(pad: &Gamepad, lang: UiLang) -> IslandBluetoothCard {
    IslandBluetoothCard {
        name: format!(
            "{} · {}",
            lang.t("bt.gamepad"),
            lang.t(pad.level.label_key())
        ),
        battery_pct: None,
        connected: true,
        is_audio: false,
        pods: None,
        glyph: glass_core::DeviceGlyph::Gamepad,
    }
}

/// Listens for earphone broadcasts; readings wake the main loop.
pub(super) fn watch_earphones(product_ids: &[u16]) {
    let on_change: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(|| {
        PODS_BATTERY_DIRTY.store(true, Ordering::Release);
        wake_main_loop();
    });
    if let Err(e) = watch_pods(product_ids, on_change) {
        log_msg(
            LogLevel::Warn,
            "bluetooth",
            &format!("Earphone battery watcher failed: {e}"),
        );
    }
}

/// One short scan window; without a timer to end it, it does not start.
pub(super) fn start_pods_scan(product_ids: &[u16], session: Option<HWND>) {
    let Some(hwnd) = session else { return };
    let window_ms = PODS_SCAN_WINDOW.as_millis() as u32;
    // SAFETY: the session window lives on this thread for the whole main loop.
    if unsafe { SetTimer(hwnd, TIMER_PODS_STOP_ID, window_ms, None) } != 0 {
        watch_earphones(product_ids);
    }
}

/// Arms only the timers that have something to read; none while probing is paused.
pub(super) fn arm_battery_timers(
    hwnd: HWND,
    cadence: Option<ProbeCadence>,
    mouse: bool,
    pods: bool,
) {
    let timers = [
        (
            TIMER_DONGLE_POLL_ID,
            cadence.filter(|_| mouse).map(|c| c.mouse),
        ),
        (TIMER_PODS_SCAN_ID, cadence.filter(|_| pods).map(|c| c.pods)),
    ];
    for (id, every) in timers {
        // SAFETY: plain timer calls on a window owned by this thread.
        unsafe {
            match every {
                Some(every) => {
                    if SetTimer(hwnd, id, every.as_millis() as u32, None) == 0 {
                        log_msg(LogLevel::Warn, "power", "Battery poll timer failed");
                    }
                }
                // Fails harmlessly when the timer was not armed.
                None => {
                    let _ = KillTimer(hwnd, id);
                }
            }
        }
    }
}

pub(super) fn mouse_card(mouse: &DongleMouse) -> IslandBluetoothCard {
    IslandBluetoothCard {
        name: mouse.name.clone(),
        battery_pct: Some(mouse.pct),
        connected: true,
        is_audio: false,
        pods: None,
        glyph: glass_core::DeviceGlyph::Mouse,
    }
}

/// Bluetooth devices first, then mice on their own receivers, then XInput gamepads.
pub(super) fn publish_device_cards(devices: &[BtDeviceInfo], lang: UiLang) {
    let mut cards: Vec<IslandBluetoothCard> = devices
        .iter()
        .map(|d| IslandBluetoothCard {
            name: d.display_name(),
            battery_pct: d.battery_pct,
            connected: d.state == BtConnectionState::Connected,
            pods: d.pods,
            glyph: d.glyph(),
            is_audio: matches!(
                d.device_type,
                BtDeviceType::Audio | BtDeviceType::Headphones | BtDeviceType::Speaker
            ),
        })
        .collect();
    cards.extend(dongle_mice().iter().map(mouse_card));
    cards.extend(
        unlisted_gamepads(devices)
            .iter()
            .map(|p| gamepad_card(p, lang)),
    );
    set_glass_island_bt_devices_snapshot(cards);
}
