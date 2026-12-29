//! System reads and writes on worker threads, so the panel never waits for them.

use super::*;

pub(super) static CC_CACHED_SNAP: Mutex<Option<CcAsyncSnapshot>> = Mutex::new(None);

pub(super) static CC_PENDING_SNAP: Mutex<Option<CcAsyncSnapshot>> = Mutex::new(None);

pub(super) static CC_PENDING_ES_OUTCOME: Mutex<Option<EnergySaverToggleOutcome>> = Mutex::new(None);

pub(super) static NIGHT_LIGHT_WORKER: OnceLock<glass_core::LatestValueWorker<(f32, bool)>> =
    OnceLock::new();

pub(super) fn submit_night_light_strength(clamped: f32, auto_enable: bool) {
    let worker = NIGHT_LIGHT_WORKER.get_or_init(|| {
        glass_core::LatestValueWorker::spawn("glass-nightlight-worker", |(strength, enable)| {
            let _ = set_night_light_strength_live(strength, enable);
        })
    });
    worker.submit((clamped, auto_enable));
}

pub(super) fn collect_cc_snapshot_fast() -> CcAsyncSnapshot {
    let (wifi_has_adapter, wifi_on, wifi_connected, ethernet_connected) =
        get_cached_network_state();
    let (bt_available, bt_on) = query_bluetooth_radio_state();
    let bt_connected_name = bt_tile_label(get_cached_bt_devices().unwrap_or_default());
    let (volume, muted) = get_master_volume().unwrap_or((0.5, false));
    let (_, mic_muted) = get_master_mic_volume().unwrap_or((1.0, false));
    let bat = get_battery_details();
    let energy_saver = bat.battery_saver || is_energy_saver_effective();
    let (nl_strength, nl_kelvin) = get_night_light_strength();
    CcAsyncSnapshot {
        wifi_has_adapter,
        wifi_on,
        wifi_connected,
        wifi_ssid: String::new(),
        ethernet_connected,
        ethernet_name: String::new(),
        bt_available,
        bt_on,
        bt_connected_name,
        camera_in_use: is_camera_in_use(),
        mic_muted,
        airplane_mode: query_airplane_mode_effective(),
        energy_saver,
        hotspot_supported: false,
        hotspot_enabled: false,
        brightness_state: get_ddc_brightness_state(),
        volume: volume.clamp(0.0, 1.0),
        muted,
        battery_present: bat.present,
        battery_pct: bat.percent,
        battery_charging: bat.is_charging,
        night_light_supported: is_night_light_supported(),
        night_light_enabled: is_night_light_enabled().unwrap_or(false),
        night_light_strength: nl_strength,
        night_light_kelvin: nl_kelvin,
        awake: is_awake_enabled(),
        a11y_magnifier: is_magnifier_running(),
        color_filters_enabled: is_color_filters_enabled(),
        a11y_captions: is_live_captions_running(),
        a11y_high_contrast: is_high_contrast_enabled(),
        a11y_narrator: is_narrator_running(),
        a11y_osk: is_osk_running(),
        media_sessions: Vec::new(),
    }
}

pub(super) fn collect_cc_snapshot_full() -> CcAsyncSnapshot {
    let mut snap = collect_cc_snapshot_fast();
    let wifi = get_network_summary_no_location();
    snap.wifi_has_adapter = wifi.has_wifi_adapter;
    snap.wifi_on = wifi.radio_on;
    snap.wifi_connected = wifi.wifi_connected;
    snap.wifi_ssid = wifi.wifi_name;
    snap.ethernet_connected = wifi.ethernet_connected;
    snap.ethernet_name = wifi.ethernet_name;

    let (hs_sup, hs_on) = get_mobile_hotspot_state();
    snap.hotspot_supported = hs_sup;
    snap.hotspot_enabled = hs_on;

    let bt_devs = list_bluetooth_devices(false);
    snap.bt_connected_name = bt_tile_label(bt_devs);
    snap.media_sessions = query_all_media_sessions_with_artwork();
    snap
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum CcOpKey {
    MediaRefresh,
    WifiRadio,
    BtRadio,
    Airplane,
    EnergySaver,
    NightLight,
    Hotspot,
    A11yMagnifier,
    A11yColorFilters,
    A11yCaptions,
    A11yHighContrast,
    A11yNarrator,
    A11yOsk,
    StudioMicMute,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum CcOp {
    MediaRefresh(isize),
    WifiRadio(isize, bool),
    BtRadio(isize, bool),
    Airplane(isize, bool),
    EnergySaver(isize, bool),
    NightLight(isize, bool),
    Hotspot(isize, bool),
    Toggle(isize, CcOpKey),
}

pub(super) struct CcOpsQueue {
    pub(super) order: Vec<CcOpKey>,
    pub(super) slots: HashMap<CcOpKey, CcOp>,
}

pub(super) static CC_OPS_WORKER: OnceLock<Arc<(Mutex<CcOpsQueue>, Condvar)>> = OnceLock::new();

pub(super) static CC_REFRESH_WORKER: OnceLock<glass_core::LatestValueWorker<isize>> =
    OnceLock::new();

pub(super) fn spawn_async_refresh(hwnd_raw: isize) {
    let worker = CC_REFRESH_WORKER.get_or_init(|| {
        glass_core::LatestValueWorker::spawn("glass-cc-refresh-worker", |target_hwnd_raw: isize| {
            let snap = collect_cc_snapshot_full();
            if !CC_OPEN.load(Ordering::SeqCst) {
                return;
            }
            if let Ok(mut pending) = CC_PENDING_SNAP.lock() {
                *pending = Some(snap);
            }
            unsafe {
                let hwnd = HWND(target_hwnd_raw as *mut _);
                if IsWindow(hwnd).as_bool() {
                    let _ = PostMessageW(hwnd, WM_APP_CC_ASYNC_READY, WPARAM(0), LPARAM(0));
                }
            }
        })
    });
    worker.submit(hwnd_raw);
}

pub(super) fn submit_cc_op(key: CcOpKey, op: CcOp) {
    let state = CC_OPS_WORKER.get_or_init(|| {
        let shared = Arc::new((
            Mutex::new(CcOpsQueue {
                order: Vec::new(),
                slots: HashMap::new(),
            }),
            Condvar::new(),
        ));
        let bg = Arc::clone(&shared);
        let _ = std::thread::Builder::new()
            .name("glass-cc-ops-worker".to_string())
            .spawn(move || loop {
                let next_op = {
                    let Ok(guard) = bg.0.lock() else {
                        break;
                    };
                    let Ok(mut guard) = bg.1.wait_while(guard, |q| q.order.is_empty()) else {
                        break;
                    };
                    let k = guard.order.remove(0);
                    guard.slots.remove(&k)
                };
                let Some(op) = next_op else {
                    continue;
                };
                let hwnd_raw = match op {
                    CcOp::MediaRefresh(h) => {
                        std::thread::sleep(Duration::from_millis(180));
                        h
                    }
                    CcOp::WifiRadio(h, en) => {
                        let _ = set_wifi_radio_enabled(en);
                        crate::flyouts::invalidate_connectivity_flyout_caches();
                        h
                    }
                    CcOp::BtRadio(h, en) => {
                        let _ = set_bluetooth_radio_enabled(en);
                        crate::flyouts::invalidate_connectivity_flyout_caches();
                        h
                    }
                    CcOp::Airplane(h, en) => {
                        let _ = set_airplane_mode_enabled(en);
                        h
                    }
                    CcOp::EnergySaver(h, en) => {
                        let outcome = toggle_energy_saver_detailed(en);
                        if let Ok(mut g) = CC_PENDING_ES_OUTCOME.lock() {
                            *g = Some(outcome);
                        }
                        h
                    }
                    CcOp::NightLight(h, en) => {
                        let _ = set_night_light_enabled(en);
                        h
                    }
                    CcOp::Hotspot(h, en) => {
                        let _ = set_mobile_hotspot_enabled(en);
                        h
                    }
                    CcOp::Toggle(h, tk) => {
                        match tk {
                            CcOpKey::A11yMagnifier => {
                                let _ = toggle_magnifier();
                            }
                            CcOpKey::A11yColorFilters => {
                                let _ = toggle_color_filters();
                            }
                            CcOpKey::A11yCaptions => {
                                let _ = toggle_live_captions();
                            }
                            CcOpKey::A11yHighContrast => {
                                let _ = toggle_high_contrast();
                            }
                            CcOpKey::A11yNarrator => {
                                let _ = toggle_narrator();
                            }
                            CcOpKey::A11yOsk => {
                                let _ = toggle_osk();
                            }
                            CcOpKey::StudioMicMute => {
                                toggle_master_mic_mute();
                            }
                            _ => {}
                        }
                        h
                    }
                };
                spawn_async_refresh(hwnd_raw);
            });
        shared
    });
    if let Ok(mut q) = state.0.lock() {
        if !q.slots.contains_key(&key) {
            q.order.push(key);
        }
        // Coalesce rapid repeated toggles of the same control to the latest desired value.
        q.slots.insert(key, op);
        state.1.notify_one();
    }
}
