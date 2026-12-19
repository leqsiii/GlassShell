use crate::audio_mixer::{
    list_app_audio_sessions, set_app_audio_mute, set_app_audio_volume,
    set_default_audio_input_device, set_default_audio_output_device, AppAudioSession,
};
use crate::bluetooth::{
    get_cached_bt_devices, list_bluetooth_devices, request_bluetooth_device_connect, BtDeviceInfo,
};
use crate::media_session::{
    control_media_session, query_primary_media_with_artwork, seek_media_session, MediaControlCmd,
    MediaTrackInfo,
};
use crate::microphone::{
    query_microphone_usage_now, MicrophoneActivityProvider, MicrophoneUsageState,
};
use crate::system_info::{
    connect_wifi_with_password, disconnect_wifi_network, forget_wifi_network,
    get_cached_bluetooth_on, get_cached_wifi_connected_and_on, get_wifi_status,
    list_audio_input_devices, list_audio_output_devices, query_bluetooth_radio_state,
    set_bluetooth_radio_enabled, set_wifi_radio_enabled, trigger_wifi_scan, AudioOutputDevice,
    WifiConnectError, WifiNetwork,
};
use crate::system_ops::{
    get_active_power_mode, get_battery_details, get_battery_health_percent, get_master_volume,
    is_awake_enabled, is_hibernate_supported, is_user_notification_listener_available,
    list_power_plans, open_notifications_settings, open_windows_notification_center,
    set_active_power_plan, set_awake_enabled, set_master_volume, set_power_mode,
    toggle_master_mute, BatteryDetails, PowerMode, PowerPlanEntry,
};
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// Unified Win32 Provider Traits (Part 19 Architecture + Deterministic Mocks)
// ---------------------------------------------------------------------------

pub trait WifiProvider: Send + Sync {
    fn cached_networks(&self) -> Vec<WifiNetwork>;
    fn scan_and_list(&self) -> Vec<WifiNetwork>;
    fn is_enabled(&self) -> bool;
    fn set_enabled(&self, enabled: bool) -> bool;
    fn connect_with_password(
        &self,
        ssid: &str,
        password: &str,
        security: &str,
    ) -> Result<(), WifiConnectError>;
    fn disconnect(&self) -> bool;
    fn forget(&self, ssid: &str) -> bool;
}

pub trait BluetoothProvider: Send + Sync {
    fn cached_devices(&self) -> Vec<BtDeviceInfo>;
    fn list_devices(&self, inquiry: bool) -> Vec<BtDeviceInfo>;
    fn is_enabled(&self) -> bool;
    fn set_enabled(&self, enabled: bool) -> bool;
    fn set_connected(&self, address: u64, connect: bool) -> bool;
}

pub trait AudioProvider: Send + Sync {
    fn master_volume(&self) -> f32;
    fn set_master_volume(&self, level: f32);
    fn is_muted(&self) -> bool;
    fn set_muted(&self, muted: bool);
    fn output_devices(&self) -> Vec<AudioOutputDevice>;
    fn input_devices(&self) -> Vec<AudioOutputDevice>;
    fn set_default_output(&self, id: &str) -> bool;
    fn set_default_input(&self, id: &str) -> bool;
    fn app_sessions(&self) -> Vec<AppAudioSession>;
    fn set_app_volume(&self, app_key: &str, level: f32);
    fn set_app_mute(&self, app_key: &str, muted: bool);
}

pub trait BatteryProvider: Send + Sync {
    fn details(&self) -> BatteryDetails;
    fn health_percent(&self) -> Option<u8>;
}

pub trait PowerProvider: Send + Sync {
    fn list_plans(&self) -> Vec<PowerPlanEntry>;
    fn set_active_plan(&self, guid: &str) -> bool;
    fn active_mode(&self) -> PowerMode;
    fn set_mode(&self, mode: PowerMode) -> bool;
    fn is_hibernate_supported(&self) -> bool;
    fn is_keep_awake(&self) -> bool;
    fn set_keep_awake(&self, enabled: bool);
}

pub trait MicrophoneProvider: MicrophoneActivityProvider {
    fn active_apps(&self) -> Vec<String>;
    fn is_in_use(&self) -> bool;
}

pub trait MediaProvider: Send + Sync {
    fn snapshot(&self) -> Option<MediaTrackInfo>;
    fn play_pause(&self, source_app: &str);
    fn next(&self, source_app: &str);
    fn previous(&self, source_app: &str);
    fn seek_secs(&self, source_app: &str, position_secs: u32);
}

pub trait NotificationProvider: Send + Sync {
    fn is_listener_available(&self) -> bool;
    fn open_notification_center(&self);
    fn open_settings(&self);
}

// ---------------------------------------------------------------------------
// Production Win32 Implementations
// ---------------------------------------------------------------------------

pub struct Win32WifiProvider;

impl WifiProvider for Win32WifiProvider {
    fn cached_networks(&self) -> Vec<WifiNetwork> {
        get_wifi_status().networks
    }

    fn scan_and_list(&self) -> Vec<WifiNetwork> {
        trigger_wifi_scan();
        get_wifi_status().networks
    }

    fn is_enabled(&self) -> bool {
        get_cached_wifi_connected_and_on().1
    }

    fn set_enabled(&self, enabled: bool) -> bool {
        set_wifi_radio_enabled(enabled)
    }

    fn connect_with_password(
        &self,
        ssid: &str,
        password: &str,
        security: &str,
    ) -> Result<(), WifiConnectError> {
        let mut pw = password.to_string();
        connect_wifi_with_password(ssid, &mut pw, security)
    }

    fn disconnect(&self) -> bool {
        disconnect_wifi_network()
    }

    fn forget(&self, ssid: &str) -> bool {
        forget_wifi_network(ssid)
    }
}

pub struct Win32BluetoothProvider;

impl BluetoothProvider for Win32BluetoothProvider {
    fn cached_devices(&self) -> Vec<BtDeviceInfo> {
        get_cached_bt_devices().unwrap_or_else(|| list_bluetooth_devices(false))
    }

    fn list_devices(&self, inquiry: bool) -> Vec<BtDeviceInfo> {
        list_bluetooth_devices(inquiry)
    }

    fn is_enabled(&self) -> bool {
        let (has_radio, on) = query_bluetooth_radio_state();
        if has_radio {
            on
        } else {
            get_cached_bluetooth_on()
        }
    }

    fn set_enabled(&self, enabled: bool) -> bool {
        set_bluetooth_radio_enabled(enabled)
    }

    fn set_connected(&self, address: u64, connect: bool) -> bool {
        request_bluetooth_device_connect(address, connect)
    }
}

pub struct Win32AudioProvider;

impl AudioProvider for Win32AudioProvider {
    fn master_volume(&self) -> f32 {
        get_master_volume().map(|(v, _)| v).unwrap_or(0.5)
    }

    fn set_master_volume(&self, level: f32) {
        set_master_volume(level);
    }

    fn is_muted(&self) -> bool {
        get_master_volume().map(|(_, m)| m).unwrap_or(false)
    }

    fn set_muted(&self, muted: bool) {
        if self.is_muted() != muted {
            toggle_master_mute();
        }
    }

    fn output_devices(&self) -> Vec<AudioOutputDevice> {
        list_audio_output_devices()
    }

    fn input_devices(&self) -> Vec<AudioOutputDevice> {
        list_audio_input_devices()
    }

    fn set_default_output(&self, id: &str) -> bool {
        set_default_audio_output_device(id)
    }

    fn set_default_input(&self, id: &str) -> bool {
        set_default_audio_input_device(id)
    }

    fn app_sessions(&self) -> Vec<AppAudioSession> {
        list_app_audio_sessions()
    }

    fn set_app_volume(&self, app_key: &str, level: f32) {
        set_app_audio_volume(app_key, level);
    }

    fn set_app_mute(&self, app_key: &str, muted: bool) {
        set_app_audio_mute(app_key, muted);
    }
}

pub struct Win32BatteryProvider;

impl BatteryProvider for Win32BatteryProvider {
    fn details(&self) -> BatteryDetails {
        get_battery_details()
    }

    fn health_percent(&self) -> Option<u8> {
        get_battery_health_percent()
    }
}

pub struct Win32PowerProvider;

impl PowerProvider for Win32PowerProvider {
    fn list_plans(&self) -> Vec<PowerPlanEntry> {
        list_power_plans()
    }

    fn set_active_plan(&self, guid: &str) -> bool {
        set_active_power_plan(guid)
    }

    fn active_mode(&self) -> PowerMode {
        get_active_power_mode()
    }

    fn set_mode(&self, mode: PowerMode) -> bool {
        set_power_mode(mode)
    }

    fn is_hibernate_supported(&self) -> bool {
        is_hibernate_supported()
    }

    fn is_keep_awake(&self) -> bool {
        is_awake_enabled()
    }

    fn set_keep_awake(&self, enabled: bool) {
        set_awake_enabled(enabled);
    }
}

pub struct Win32MicrophoneProvider;

impl MicrophoneActivityProvider for Win32MicrophoneProvider {
    fn query_usage(&self) -> MicrophoneUsageState {
        query_microphone_usage_now()
    }
}

impl MicrophoneProvider for Win32MicrophoneProvider {
    fn active_apps(&self) -> Vec<String> {
        self.query_usage()
            .apps
            .into_iter()
            .map(|a| a.display_name)
            .collect()
    }

    fn is_in_use(&self) -> bool {
        let u = self.query_usage();
        u.active || u.unknown_active || !u.apps.is_empty()
    }
}

pub struct Win32MediaProvider;

impl MediaProvider for Win32MediaProvider {
    fn snapshot(&self) -> Option<MediaTrackInfo> {
        query_primary_media_with_artwork().map(|s| s.info)
    }

    fn play_pause(&self, source_app: &str) {
        control_media_session(source_app, MediaControlCmd::TogglePlayPause);
    }

    fn next(&self, source_app: &str) {
        control_media_session(source_app, MediaControlCmd::Next);
    }

    fn previous(&self, source_app: &str) {
        control_media_session(source_app, MediaControlCmd::Previous);
    }

    fn seek_secs(&self, source_app: &str, position_secs: u32) {
        seek_media_session(source_app, position_secs);
    }
}

pub struct Win32NotificationProvider;

impl NotificationProvider for Win32NotificationProvider {
    fn is_listener_available(&self) -> bool {
        is_user_notification_listener_available()
    }

    fn open_notification_center(&self) {
        open_windows_notification_center();
    }

    fn open_settings(&self) {
        open_notifications_settings();
    }
}

// ---------------------------------------------------------------------------
// Deterministic Mock Providers for Automated Unit/Logic Testing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct MockWifiState {
    pub enabled: bool,
    pub networks: Vec<WifiNetwork>,
    pub expected_password: String,
    pub scan_count: u32,
}

pub struct MockWifiProvider {
    pub state: Mutex<MockWifiState>,
}

impl WifiProvider for MockWifiProvider {
    fn cached_networks(&self) -> Vec<WifiNetwork> {
        self.state
            .lock()
            .map(|g| g.networks.clone())
            .unwrap_or_default()
    }

    fn scan_and_list(&self) -> Vec<WifiNetwork> {
        let Ok(mut g) = self.state.lock() else {
            return Vec::new();
        };
        g.scan_count += 1;
        if g.enabled {
            g.networks.clone()
        } else {
            Vec::new()
        }
    }

    fn is_enabled(&self) -> bool {
        self.state.lock().map(|g| g.enabled).unwrap_or(false)
    }

    fn set_enabled(&self, enabled: bool) -> bool {
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        g.enabled = enabled;
        if !enabled {
            for net in &mut g.networks {
                net.connected = false;
            }
        }
        true
    }

    fn connect_with_password(
        &self,
        ssid: &str,
        password: &str,
        _security: &str,
    ) -> Result<(), WifiConnectError> {
        let Ok(mut g) = self.state.lock() else {
            return Err(WifiConnectError::Failed(1));
        };
        if !g.enabled {
            return Err(WifiConnectError::Failed(2));
        }
        if password.len() < 8 || password != g.expected_password {
            return Err(WifiConnectError::AuthFailed);
        }
        let mut found = false;
        for net in &mut g.networks {
            if net.ssid == ssid {
                net.connected = true;
                net.saved = true;
                found = true;
            } else {
                net.connected = false;
            }
        }
        if found {
            Ok(())
        } else {
            Err(WifiConnectError::NotFound)
        }
    }

    fn disconnect(&self) -> bool {
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        for net in &mut g.networks {
            net.connected = false;
        }
        true
    }

    fn forget(&self, ssid: &str) -> bool {
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        let mut changed = false;
        for net in &mut g.networks {
            if net.ssid == ssid && (net.saved || net.connected) {
                net.saved = false;
                net.connected = false;
                changed = true;
            }
        }
        changed
    }
}

#[derive(Debug, Clone)]
pub struct MockBluetoothState {
    pub enabled: bool,
    pub devices: Vec<BtDeviceInfo>,
    pub inquiry_calls: u32,
}

pub struct MockBluetoothProvider {
    pub state: Mutex<MockBluetoothState>,
}

impl BluetoothProvider for MockBluetoothProvider {
    fn cached_devices(&self) -> Vec<BtDeviceInfo> {
        self.state
            .lock()
            .map(|g| g.devices.clone())
            .unwrap_or_default()
    }

    fn list_devices(&self, inquiry: bool) -> Vec<BtDeviceInfo> {
        let Ok(mut g) = self.state.lock() else {
            return Vec::new();
        };
        if inquiry {
            g.inquiry_calls += 1;
        }
        if g.enabled {
            g.devices.clone()
        } else {
            Vec::new()
        }
    }

    fn is_enabled(&self) -> bool {
        self.state.lock().map(|g| g.enabled).unwrap_or(false)
    }

    fn set_enabled(&self, enabled: bool) -> bool {
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        g.enabled = enabled;
        true
    }

    fn set_connected(&self, address: u64, connect: bool) -> bool {
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        if let Some(dev) = g.devices.iter_mut().find(|d| d.address == address) {
            dev.state = if connect {
                crate::bluetooth::BtConnectionState::Connected
            } else {
                crate::bluetooth::BtConnectionState::Paired
            };
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone)]
pub struct MockAudioState {
    pub master_vol: f32,
    pub muted: bool,
    pub outputs: Vec<AudioOutputDevice>,
    pub inputs: Vec<AudioOutputDevice>,
    pub apps: Vec<AppAudioSession>,
}

pub struct MockAudioProvider {
    pub state: Mutex<MockAudioState>,
}

impl AudioProvider for MockAudioProvider {
    fn master_volume(&self) -> f32 {
        self.state.lock().map(|g| g.master_vol).unwrap_or(0.5)
    }

    fn set_master_volume(&self, level: f32) {
        if let Ok(mut g) = self.state.lock() {
            g.master_vol = level.clamp(0.0, 1.0);
        }
    }

    fn is_muted(&self) -> bool {
        self.state.lock().map(|g| g.muted).unwrap_or(false)
    }

    fn set_muted(&self, muted: bool) {
        if let Ok(mut g) = self.state.lock() {
            g.muted = muted;
        }
    }

    fn output_devices(&self) -> Vec<AudioOutputDevice> {
        self.state
            .lock()
            .map(|g| g.outputs.clone())
            .unwrap_or_default()
    }

    fn input_devices(&self) -> Vec<AudioOutputDevice> {
        self.state
            .lock()
            .map(|g| g.inputs.clone())
            .unwrap_or_default()
    }

    fn set_default_output(&self, id: &str) -> bool {
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        if !g.outputs.iter().any(|d| d.id == id) {
            return false;
        }
        for d in &mut g.outputs {
            d.is_default = d.id == id;
        }
        true
    }

    fn set_default_input(&self, id: &str) -> bool {
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        if !g.inputs.iter().any(|d| d.id == id) {
            return false;
        }
        for d in &mut g.inputs {
            d.is_default = d.id == id;
        }
        true
    }

    fn app_sessions(&self) -> Vec<AppAudioSession> {
        self.state
            .lock()
            .map(|g| g.apps.clone())
            .unwrap_or_default()
    }

    fn set_app_volume(&self, app_key: &str, level: f32) {
        if let Ok(mut g) = self.state.lock() {
            if let Some(app) = g.apps.iter_mut().find(|a| a.key == app_key) {
                app.volume = level.clamp(0.0, 1.0);
            }
        }
    }

    fn set_app_mute(&self, app_key: &str, muted: bool) {
        if let Ok(mut g) = self.state.lock() {
            if let Some(app) = g.apps.iter_mut().find(|a| a.key == app_key) {
                app.muted = muted;
            }
        }
    }
}

pub struct MockBatteryProvider {
    pub details: BatteryDetails,
    pub health: Option<u8>,
}

impl BatteryProvider for MockBatteryProvider {
    fn details(&self) -> BatteryDetails {
        self.details.clone()
    }

    fn health_percent(&self) -> Option<u8> {
        self.health
    }
}

#[derive(Debug, Clone)]
pub struct MockPowerState {
    pub plans: Vec<PowerPlanEntry>,
    pub mode: PowerMode,
    pub hibernate_supported: bool,
    pub keep_awake: bool,
}

pub struct MockPowerProvider {
    pub state: Mutex<MockPowerState>,
}

impl PowerProvider for MockPowerProvider {
    fn list_plans(&self) -> Vec<PowerPlanEntry> {
        self.state
            .lock()
            .map(|g| g.plans.clone())
            .unwrap_or_default()
    }

    fn set_active_plan(&self, guid: &str) -> bool {
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        if !g.plans.iter().any(|p| p.guid == guid) {
            return false;
        }
        for p in &mut g.plans {
            p.is_active = p.guid == guid;
        }
        true
    }

    fn active_mode(&self) -> PowerMode {
        self.state
            .lock()
            .map(|g| g.mode)
            .unwrap_or(PowerMode::Balanced)
    }

    fn set_mode(&self, mode: PowerMode) -> bool {
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        g.mode = mode;
        true
    }

    fn is_hibernate_supported(&self) -> bool {
        self.state
            .lock()
            .map(|g| g.hibernate_supported)
            .unwrap_or(false)
    }

    fn is_keep_awake(&self) -> bool {
        self.state.lock().map(|g| g.keep_awake).unwrap_or(false)
    }

    fn set_keep_awake(&self, enabled: bool) {
        if let Ok(mut g) = self.state.lock() {
            g.keep_awake = enabled;
        }
    }
}

pub struct MockMicProviderAdapter {
    pub usage: MicrophoneUsageState,
}

impl MicrophoneActivityProvider for MockMicProviderAdapter {
    fn query_usage(&self) -> MicrophoneUsageState {
        self.usage.clone()
    }
}

impl MicrophoneProvider for MockMicProviderAdapter {
    fn active_apps(&self) -> Vec<String> {
        self.usage
            .apps
            .iter()
            .map(|a| a.display_name.clone())
            .collect()
    }

    fn is_in_use(&self) -> bool {
        self.usage.active || self.usage.unknown_active || !self.usage.apps.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct MockMediaState {
    pub track: Option<MediaTrackInfo>,
}

pub struct MockMediaProvider {
    pub state: Mutex<MockMediaState>,
}

impl MediaProvider for MockMediaProvider {
    fn snapshot(&self) -> Option<MediaTrackInfo> {
        self.state.lock().ok().and_then(|g| g.track.clone())
    }

    fn play_pause(&self, _source_app: &str) {
        if let Ok(mut g) = self.state.lock() {
            if let Some(ref mut t) = g.track {
                t.is_playing = !t.is_playing;
            }
        }
    }

    fn next(&self, _source_app: &str) {
        if let Ok(mut g) = self.state.lock() {
            if let Some(ref mut t) = g.track {
                t.position_secs = 0;
                t.title = format!("{} (Next)", t.title);
            }
        }
    }

    fn previous(&self, _source_app: &str) {
        if let Ok(mut g) = self.state.lock() {
            if let Some(ref mut t) = g.track {
                t.position_secs = 0;
            }
        }
    }

    fn seek_secs(&self, _source_app: &str, position_secs: u32) {
        if let Ok(mut g) = self.state.lock() {
            if let Some(ref mut t) = g.track {
                t.position_secs = position_secs.min(t.duration_secs.max(position_secs));
            }
        }
    }
}

#[derive(Debug, Default)]
pub struct MockNotificationState {
    pub listener_available: bool,
    pub opened_center: u32,
    pub opened_settings: u32,
}

pub struct MockNotificationProvider {
    pub state: Mutex<MockNotificationState>,
}

impl NotificationProvider for MockNotificationProvider {
    fn is_listener_available(&self) -> bool {
        self.state
            .lock()
            .map(|g| g.listener_available)
            .unwrap_or(false)
    }

    fn open_notification_center(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.opened_center += 1;
        }
    }

    fn open_settings(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.opened_settings += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bluetooth::{BtConnectionState, BtDeviceType};
    use crate::microphone::ActiveMicApp;

    #[test]
    fn mock_wifi_provider_covers_cache_connect_errors_and_forget() {
        let wifi = MockWifiProvider {
            state: Mutex::new(MockWifiState {
                enabled: true,
                networks: vec![
                    WifiNetwork {
                        ssid: "Home5G".into(),
                        signal_pct: 90,
                        secured: true,
                        security_type: "WPA2".into(),
                        saved: true,
                        connected: true,
                    },
                    WifiNetwork {
                        ssid: "Office".into(),
                        signal_pct: 72,
                        secured: true,
                        security_type: "WPA3".into(),
                        saved: false,
                        connected: false,
                    },
                ],
                expected_password: "correct_password_1".into(),
                scan_count: 0,
            }),
        };

        assert_eq!(wifi.cached_networks().len(), 2);
        assert_eq!(
            wifi.connect_with_password("Office", "wrongpass", "WPA3"),
            Err(WifiConnectError::AuthFailed)
        );
        assert!(wifi
            .connect_with_password("Office", "correct_password_1", "WPA3")
            .is_ok());
        let nets = wifi.scan_and_list();
        assert!(nets
            .iter()
            .any(|n| n.ssid == "Office" && n.connected && n.saved));
        assert!(nets.iter().any(|n| n.ssid == "Home5G" && !n.connected));
        assert!(wifi.forget("Office"));
        assert!(!wifi
            .cached_networks()
            .iter()
            .any(|n| n.ssid == "Office" && (n.saved || n.connected)));
        assert!(wifi.disconnect());
        assert!(!wifi.cached_networks().iter().any(|n| n.connected));
    }

    #[test]
    fn mock_bluetooth_provider_preserves_none_battery_and_toggles_connection() {
        let bt = MockBluetoothProvider {
            state: Mutex::new(MockBluetoothState {
                enabled: true,
                devices: vec![
                    BtDeviceInfo {
                        address: 0xAA_BB_CC_DD_EE_01,
                        name: "WH-1000XM5".into(),
                        device_type: BtDeviceType::Audio,
                        state: BtConnectionState::Connected,
                        battery_pct: Some(85),
                    },
                    BtDeviceInfo {
                        address: 0xAA_BB_CC_DD_EE_02,
                        name: "MX Master".into(),
                        device_type: BtDeviceType::Input,
                        state: BtConnectionState::Paired,
                        battery_pct: None,
                    },
                ],
                inquiry_calls: 0,
            }),
        };

        let cached = bt.cached_devices();
        assert_eq!(cached[0].battery_pct, Some(85));
        assert_eq!(cached[1].battery_pct, None);
        assert!(bt.set_connected(0xAA_BB_CC_DD_EE_02, true));
        assert_eq!(bt.list_devices(true)[1].state, BtConnectionState::Connected);
        assert!(bt.set_connected(0xAA_BB_CC_DD_EE_01, false));
        assert_eq!(bt.cached_devices()[0].state, BtConnectionState::Paired);
    }

    #[test]
    fn mock_audio_provider_clamps_volume_and_isolates_app_mixer() {
        let audio = MockAudioProvider {
            state: Mutex::new(MockAudioState {
                master_vol: 0.4,
                muted: false,
                outputs: vec![
                    AudioOutputDevice {
                        id: "out-1".into(),
                        name: "Speakers".into(),
                        is_default: true,
                    },
                    AudioOutputDevice {
                        id: "out-2".into(),
                        name: "Headphones".into(),
                        is_default: false,
                    },
                ],
                inputs: vec![AudioOutputDevice {
                    id: "in-1".into(),
                    name: "USB Mic".into(),
                    is_default: true,
                }],
                apps: vec![AppAudioSession {
                    key: "spotify.exe".into(),
                    name: "Spotify".into(),
                    exe_path: String::new(),
                    volume: 0.8,
                    muted: false,
                    is_active: true,
                    peak: 0.2,
                    is_system_sounds: false,
                    pids: Vec::new(),
                    routed_device_id: None,
                }],
            }),
        };

        audio.set_master_volume(1.7);
        assert_eq!(audio.master_volume(), 1.0);
        audio.set_muted(true);
        assert!(audio.is_muted());
        assert!(audio.set_default_output("out-2"));
        assert!(
            audio
                .output_devices()
                .iter()
                .find(|d| d.id == "out-2")
                .unwrap()
                .is_default
        );
        audio.set_app_volume("spotify.exe", -0.5);
        audio.set_app_mute("spotify.exe", true);
        let app = &audio.app_sessions()[0];
        assert_eq!(app.volume, 0.0);
        assert!(app.muted);
    }

    #[test]
    fn mock_battery_power_mic_media_and_notifications_behave_deterministically() {
        let desktop_battery = MockBatteryProvider {
            details: BatteryDetails {
                present: false,
                percent: 100,
                is_charging: false,
                ac_online: true,
                battery_saver: false,
                remaining_secs: None,
                time_to_full_secs: None,
                power_rate_mw: None,
                remaining_capacity_mwh: None,
                max_capacity_mwh: None,
                power_mode: PowerMode::Balanced,
                screen_timeout_dc_min: 10,
                sleep_timeout_dc_min: 30,
                battery_saver_threshold: 20,
            },
            health: None,
        };
        assert!(!desktop_battery.details().present);
        assert_eq!(desktop_battery.health_percent(), None);

        let power = MockPowerProvider {
            state: Mutex::new(MockPowerState {
                plans: vec![
                    PowerPlanEntry {
                        guid: "bal".into(),
                        name: "Balanced".into(),
                        is_active: true,
                    },
                    PowerPlanEntry {
                        guid: "perf".into(),
                        name: "High performance".into(),
                        is_active: false,
                    },
                ],
                mode: PowerMode::Balanced,
                hibernate_supported: false,
                keep_awake: false,
            }),
        };
        assert!(power.set_active_plan("perf"));
        assert!(
            power
                .list_plans()
                .iter()
                .find(|p| p.guid == "perf")
                .unwrap()
                .is_active
        );
        assert!(!power.is_hibernate_supported());
        power.set_keep_awake(true);
        assert!(power.is_keep_awake());

        let mic = MockMicProviderAdapter {
            usage: MicrophoneUsageState {
                active: true,
                apps: vec![ActiveMicApp {
                    display_name: "Discord".into(),
                    is_packaged: false,
                }],
                unknown_active: false,
            },
        };
        assert!(mic.is_in_use());
        assert_eq!(mic.active_apps(), vec!["Discord"]);

        let media = MockMediaProvider {
            state: Mutex::new(MockMediaState {
                track: Some(MediaTrackInfo {
                    title: "Track A".into(),
                    artist: "Artist".into(),
                    is_playing: true,
                    duration_secs: 200,
                    position_secs: 15,
                    ..Default::default()
                }),
            }),
        };
        media.play_pause("spotify.exe");
        assert!(!media.snapshot().unwrap().is_playing);
        media.seek_secs("spotify.exe", 95);
        assert_eq!(media.snapshot().unwrap().position_secs, 95);

        let notif = MockNotificationProvider {
            state: Mutex::new(MockNotificationState::default()),
        };
        assert!(!notif.is_listener_available());
        notif.open_notification_center();
        notif.open_settings();
        let st = notif.state.lock().unwrap();
        assert_eq!(st.opened_center, 1);
        assert_eq!(st.opened_settings, 1);
    }
}
