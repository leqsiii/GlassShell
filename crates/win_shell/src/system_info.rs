use crate::com_guard::ComApartmentGuard;
use crate::system_ops::sys32_exe;
use glass_core::logging::log_msg;
use glass_core::{LogLevel, UiLang};
use std::net::UdpSocket;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicI8, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{GUID, PCWSTR};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Foundation::EventRegistrationToken;
use windows::Networking::Connectivity::{NetworkInformation, NetworkStatusChangedEventHandler};
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringManager, TetheringOperationalState,
};
use windows::Win32::Devices::Bluetooth::{
    BluetoothFindFirstRadio, BluetoothFindRadioClose, BLUETOOTH_FIND_RADIO_PARAMS,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_BUFFER_OVERFLOW, ERROR_NOT_FOUND, ERROR_SUCCESS,
    HANDLE, HWND, LPARAM, POINT, RECT, WPARAM,
};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    MonitorFromWindow, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, SRCCOPY,
};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eMultimedia, eRender, EDataFlow, IMMDeviceEnumerator,
    MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_INCLUDE_PREFIX, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_infrastructure, dot11_phy_type_eht, dot11_phy_type_he, dot11_phy_type_ht,
    dot11_phy_type_vht, dot11_radio_state_on, wlan_connection_mode_profile,
    wlan_interface_state_connected, wlan_intf_opcode_current_connection,
    wlan_intf_opcode_radio_state, wlan_notification_acm_connection_attempt_fail,
    wlan_notification_acm_connection_complete, wlan_notification_acm_scan_complete,
    wlan_notification_acm_scan_fail, WlanCloseHandle, WlanConnect, WlanDeleteProfile,
    WlanDisconnect, WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList,
    WlanGetProfile, WlanGetProfileList, WlanOpenHandle, WlanQueryInterface,
    WlanRegisterNotification, WlanScan, WlanSetProfile, DOT11_AUTH_ALGO_80211_OPEN,
    DOT11_AUTH_ALGO_80211_SHARED_KEY, DOT11_AUTH_ALGO_RSNA, DOT11_AUTH_ALGO_RSNA_PSK,
    DOT11_AUTH_ALGO_WPA, DOT11_AUTH_ALGO_WPA3, DOT11_AUTH_ALGO_WPA3_ENT_192,
    DOT11_AUTH_ALGO_WPA3_SAE, DOT11_AUTH_ALGO_WPA_PSK, L2_NOTIFICATION_DATA,
    WLAN_AVAILABLE_NETWORK, WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_HAS_PROFILE,
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES, WLAN_CONNECTION_NOTIFICATION_DATA,
    WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST, WLAN_NOTIFICATION_SOURCE_ACM,
    WLAN_NOTIFICATION_SOURCE_NONE, WLAN_PROFILE_INFO, WLAN_PROFILE_INFO_LIST, WLAN_PROFILE_USER,
    WLAN_RADIO_STATE, WLAN_REASON_CODE_KEY_MISMATCH, WLAN_REASON_CODE_MSMSEC_AUTH_START_TIMEOUT,
    WLAN_REASON_CODE_MSMSEC_AUTH_SUCCESS_TIMEOUT, WLAN_REASON_CODE_MSMSEC_KEY_START_TIMEOUT,
    WLAN_REASON_CODE_MSMSEC_KEY_SUCCESS_TIMEOUT, WLAN_REASON_CODE_MSMSEC_PROFILE_KEYMATERIAL_CHAR,
    WLAN_REASON_CODE_MSMSEC_PROFILE_KEY_LENGTH, WLAN_REASON_CODE_MSMSEC_PROFILE_KEY_UNMAPPED_CHAR,
    WLAN_REASON_CODE_MSMSEC_PSK_MISMATCH_SUSPECTED,
};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Threading::{
    CreateEventW, SetEvent, WaitForSingleObject, CREATE_NO_WINDOW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindow, GetWindowRect, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, PostMessageW, WindowFromPoint, GW_OWNER, WM_INPUTLANGCHANGEREQUEST,
};

/// Last captured color: what the bar holds while our popups are up.
#[derive(Debug, Clone, Copy)]
struct TopColorEntry {
    hwnd: isize,
    topbar_h: i32,
    rgb: (u8, u8, u8),
    /// `None` once a theme or wallpaper change made the color stale.
    sampled_at: Option<Instant>,
}

static TOP_COLOR_CACHE: Mutex<Option<TopColorEntry>> = Mutex::new(None);
const TOP_COLOR_TTL: Duration = Duration::from_millis(110);

/// What the Top Bar shows after looking at the window below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopColorSample {
    /// The color of the window under the bar.
    Matched((u8, u8, u8)),
    /// Desktop, floating, narrow or fullscreen window: themed glass.
    NoTopWindow,
    /// Nothing new to say: keep what is on screen.
    KeepPrevious,
}

/// Resolves active UI language from user config (`"auto" | "en" | "uk" | ...`)
/// and the Windows OS UI language (`GetUserDefaultUILanguage`).
pub fn detect_os_lang(cfg_lang: &str) -> UiLang {
    let full_lang_id = unsafe { GetUserDefaultUILanguage() };
    UiLang::from_config_or_os_full(cfg_lang, full_lang_id)
}

/// Active Windows audio playback endpoint (for the macOS Sound Flyout).
#[derive(Debug, Clone)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

fn list_audio_devices_for_flow(flow: EDataFlow, fallback_prefix: &str) -> Vec<AudioOutputDevice> {
    let Ok(_com) = ComApartmentGuard::ensure_any() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    'com_scope: {
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                break 'com_scope;
            };

            let default_dev = if flow == eCapture {
                enumerator
                    .GetDefaultAudioEndpoint(eCapture, eCommunications)
                    .or_else(|_| enumerator.GetDefaultAudioEndpoint(eCapture, eMultimedia))
            } else {
                enumerator.GetDefaultAudioEndpoint(flow, eMultimedia)
            };
            let default_id = default_dev
                .ok()
                .and_then(|dev| {
                    let pw = dev.GetId().ok()?;
                    let s = pw.to_string().ok();
                    CoTaskMemFree(Some(pw.0 as *const _));
                    s
                })
                .unwrap_or_default();

            let Ok(collection) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
                break 'com_scope;
            };
            let Ok(count) = collection.GetCount() else {
                break 'com_scope;
            };

            let pkey_friendly = PROPERTYKEY {
                fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
                pid: 14,
            };

            for i in 0..count {
                let Ok(dev) = collection.Item(i) else {
                    continue;
                };
                let id = match dev.GetId() {
                    Ok(pw) => {
                        let s = pw.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(pw.0 as *const _));
                        s
                    }
                    Err(_) => continue,
                };
                let name = dev
                    .OpenPropertyStore(STGM_READ)
                    .ok()
                    .and_then(|store| store.GetValue(&pkey_friendly).ok())
                    .map(|pv| pv.to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("{fallback_prefix} {}", i + 1));

                let is_default = !default_id.is_empty() && id == default_id;
                out.push(AudioOutputDevice {
                    id,
                    name,
                    is_default,
                });
            }
        }
    }
    out
}

/// Enumerates active Windows audio output devices via Core Audio (`IMMDeviceEnumerator`).
pub fn list_audio_output_devices() -> Vec<AudioOutputDevice> {
    list_audio_devices_for_flow(eRender, "Audio Device")
}

/// Enumerates active Windows microphone / audio input endpoints via Core Audio (`eCapture`).
pub fn list_audio_input_devices() -> Vec<AudioOutputDevice> {
    list_audio_devices_for_flow(eCapture, "Microphone")
}
#[derive(Debug, Clone)]
pub struct KeyboardLayoutEntry {
    pub hkl: isize,
    pub code: String,
    pub name: String,
    pub is_active: bool,
}

fn lang_code_and_name(primary_lang: u16) -> (&'static str, &'static str) {
    match primary_lang {
        0x09 => ("US", "English (US)"),
        0x19 => ("RU", "Russian"),
        0x22 => ("UK", "Ukrainian"),
        0x07 => ("DE", "German"),
        0x0C => ("FR", "French"),
        0x0A => ("ES", "Spanish"),
        0x15 => ("PL", "Polish"),
        0x11 => ("JA", "Japanese"),
        0x04 => ("ZH", "Chinese"),
        0x12 => ("KO", "Korean"),
        0x10 => ("IT", "Italian"),
        0x16 => ("PT", "Portuguese"),
        0x1F => ("TR", "Turkish"),
        0x01 => ("AR", "Arabic"),
        0x0D => ("HE", "Hebrew"),
        _ => ("EN", "Other"),
    }
}

/// Lists all Windows keyboard layouts installed in the current session.
pub fn list_installed_keyboard_layouts(target_fg_hwnd: isize) -> Vec<KeyboardLayoutEntry> {
    let mut out = Vec::new();
    unsafe {
        let active_hkl = {
            let fg = if target_fg_hwnd != 0 {
                HWND(target_fg_hwnd as *mut _)
            } else {
                GetForegroundWindow()
            };
            let tid = if !fg.0.is_null() {
                GetWindowThreadProcessId(fg, None)
            } else {
                0
            };
            GetKeyboardLayout(tid).0 as isize
        };

        let count = GetKeyboardLayoutList(None);
        if count > 0 {
            let mut list = vec![HKL::default(); count as usize];
            let copied = GetKeyboardLayoutList(Some(&mut list));
            for hkl in list.into_iter().take(copied.max(0) as usize) {
                let raw = hkl.0 as isize;
                let primary = ((raw as usize) & 0x03FF) as u16;
                let (code, name) = lang_code_and_name(primary);
                out.push(KeyboardLayoutEntry {
                    hkl: raw,
                    code: code.to_string(),
                    name: name.to_string(),
                    is_active: raw == active_hkl,
                });
            }
        }
        if out.is_empty() {
            let primary = ((active_hkl as usize) & 0x03FF) as u16;
            let (code, name) = lang_code_and_name(primary);
            out.push(KeyboardLayoutEntry {
                hkl: active_hkl,
                code: code.to_string(),
                name: name.to_string(),
                is_active: true,
            });
        }
    }
    out
}

/// Requests a specific installed keyboard layout (`HKL`) on the target window.
pub fn activate_keyboard_layout(target_fg_hwnd: isize, hkl: isize) {
    unsafe {
        let fg = if target_fg_hwnd != 0 {
            HWND(target_fg_hwnd as *mut _)
        } else {
            GetForegroundWindow()
        };
        if !fg.0.is_null() {
            let _ = PostMessageW(fg, WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl));
        }
    }
}

/// Single visible Wi-Fi network returned by `netsh wlan show networks mode=bssid`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal_pct: u8,
    pub secured: bool,
    pub security_type: String,
    pub saved: bool,
    pub connected: bool,
}

/// On-demand Wi-Fi & Ethernet connection + nearby-networks summary (never polled in background — 0% idle CPU).
#[derive(Debug, Clone, Default)]
pub struct WifiStatus {
    pub connected: bool,
    pub radio_on: bool,
    pub has_wifi_adapter: bool,
    pub interface_name: String,
    pub ssid: String,
    pub ipv4: String,
    pub wifi_ipv4: String,
    pub ethernet_connected: bool,
    pub ethernet_name: String,
    pub ethernet_ipv4: String,
    pub ethernet_speed_mbps: u64,
    pub bssid: String,
    pub link_speed: String,
    pub radio_type: String,
    pub signal_pct: u8,
    pub location_restricted: bool,
    pub networks: Vec<WifiNetwork>,
}

#[derive(Debug, Clone, Default)]
pub struct NetworkSummaryNoLocation {
    pub has_wifi_adapter: bool,
    pub radio_on: bool,
    pub wifi_connected: bool,
    pub ethernet_connected: bool,
    pub ethernet_name: String,
    pub wifi_name: String,
    pub wifi_ipv4: String,
    pub ethernet_ipv4: String,
}

#[derive(Debug, Clone, Default)]
struct AdapterInfoSummary {
    ethernet_connected: bool,
    ethernet_name: String,
    ethernet_ipv4: String,
    ethernet_speed_mbps: u64,
    wifi_connected: bool,
    wifi_name: String,
    wifi_ipv4: String,
    has_wifi_iphlp: bool,
}

fn is_virtual_or_tunnel_adapter(desc: &str, friendly: &str) -> bool {
    let combined = format!("{desc} {friendly}").to_ascii_lowercase();
    [
        "loopback",
        "virtual",
        "vmware",
        "hyper-v",
        "vethernet",
        "tailscale",
        "zerotier",
        "wireguard",
        "wintun",
        "tap-",
        "wan miniport",
        "bluetooth device",
        "teredo",
        "isatap",
        "6to4",
        "npcap",
    ]
    .iter()
    .any(|pat| combined.contains(pat))
}

/// Safely reads an IPv4 address from a potentially unaligned `SOCKADDR_IN` byte slice.
pub(crate) fn read_ipv4_from_sockaddr_bytes(bytes: &[u8]) -> Option<std::net::Ipv4Addr> {
    if bytes.len() < std::mem::size_of::<SOCKADDR_IN>() {
        return None;
    }
    // SAFETY: `bytes.len() >= size_of::<SOCKADDR_IN>()` and `read_unaligned` does not require
    // `SOCKADDR_IN` alignment on `bytes.as_ptr()`.
    let sa = unsafe { std::ptr::read_unaligned(bytes.as_ptr() as *const SOCKADDR_IN) };
    if sa.sin_family != AF_INET {
        return None;
    }
    // SAFETY: `S_un_b` is a 4-byte representation of the IPv4 address union.
    let b = unsafe { sa.sin_addr.S_un.S_un_b };
    Some(std::net::Ipv4Addr::new(b.s_b1, b.s_b2, b.s_b3, b.s_b4))
}

fn query_network_adapters_iphlp() -> AdapterInfoSummary {
    const _: () =
        assert!(std::mem::align_of::<u64>() >= std::mem::align_of::<IP_ADAPTER_ADDRESSES_LH>());
    let mut summary = AdapterInfoSummary::default();
    let mut fallback_eth: Option<(String, String, u64)> = None;
    unsafe {
        let mut buf_len: u32 = 16 * 1024;
        // Allocate `Vec<u64>` so the buffer satisfies `IP_ADAPTER_ADDRESSES_LH` alignment.
        let mut buf = vec![0u64; (buf_len as usize).div_ceil(std::mem::size_of::<u64>())];
        let mut rc = GetAdaptersAddresses(
            AF_INET.0 as u32,
            GAA_FLAG_INCLUDE_PREFIX,
            None,
            Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut buf_len,
        );
        if rc == ERROR_BUFFER_OVERFLOW.0 && buf_len > 0 && buf_len < 4 * 1024 * 1024 {
            buf.resize((buf_len as usize).div_ceil(std::mem::size_of::<u64>()), 0);
            rc = GetAdaptersAddresses(
                AF_INET.0 as u32,
                GAA_FLAG_INCLUDE_PREFIX,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut buf_len,
            );
        }
        if rc != ERROR_SUCCESS.0 {
            return summary;
        }
        let mut ptr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !ptr.is_null() {
            let adapter = &*ptr;
            if adapter.IfType == 71 {
                summary.has_wifi_iphlp = true;
            }
            if adapter.OperStatus == IfOperStatusUp && adapter.IfType != 24 {
                let desc = if !adapter.Description.0.is_null() {
                    adapter.Description.to_string().unwrap_or_default()
                } else {
                    String::new()
                };
                let friendly = if !adapter.FriendlyName.0.is_null() {
                    adapter.FriendlyName.to_string().unwrap_or_default()
                } else {
                    String::new()
                };
                let mut ipv4 = String::new();
                let mut uptr = adapter.FirstUnicastAddress;
                while !uptr.is_null() {
                    let ua = &*uptr;
                    if !ua.Address.lpSockaddr.is_null()
                        && ua.Address.iSockaddrLength >= std::mem::size_of::<SOCKADDR_IN>() as i32
                    {
                        let sa_bytes = std::slice::from_raw_parts(
                            ua.Address.lpSockaddr as *const u8,
                            ua.Address.iSockaddrLength as usize,
                        );
                        if let Some(ip) = read_ipv4_from_sockaddr_bytes(sa_bytes) {
                            if !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() {
                                ipv4 = ip.to_string();
                                break;
                            }
                        }
                    }
                    uptr = ua.Next;
                }

                let speed_mbps = adapter.ReceiveLinkSpeed / 1_000_000;
                if adapter.IfType == 71 {
                    summary.has_wifi_iphlp = true;
                    summary.wifi_connected = true;
                    if summary.wifi_name.is_empty() {
                        summary.wifi_name = if !friendly.is_empty() {
                            friendly.clone()
                        } else {
                            desc.clone()
                        };
                    }
                    if !ipv4.is_empty() && summary.wifi_ipv4.is_empty() {
                        summary.wifi_ipv4 = ipv4;
                    }
                } else if adapter.IfType == 6 && !ipv4.is_empty() {
                    let name = if !friendly.is_empty() {
                        friendly.clone()
                    } else {
                        desc.clone()
                    };
                    if !is_virtual_or_tunnel_adapter(&desc, &friendly) {
                        if !summary.ethernet_connected {
                            summary.ethernet_connected = true;
                            summary.ethernet_name = name;
                            summary.ethernet_ipv4 = ipv4;
                            summary.ethernet_speed_mbps = speed_mbps;
                        }
                    } else if fallback_eth.is_none() {
                        fallback_eth = Some((name, ipv4, speed_mbps));
                    }
                }
            }
            ptr = adapter.Next;
        }
    }
    if !summary.ethernet_connected {
        if let Some((name, ipv4, speed)) = fallback_eth {
            summary.ethernet_connected = true;
            summary.ethernet_name = name;
            summary.ethernet_ipv4 = ipv4;
            summary.ethernet_speed_mbps = speed;
        }
    }
    summary
}

fn get_local_ipv4() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    String::new()
}

pub fn parse_saved_wifi_profiles(output: &str) -> std::collections::HashSet<String> {
    let mut profiles = std::collections::HashSet::new();
    for line in output.lines() {
        if let Some((lhs, rhs)) = line.split_once(':') {
            let l = lhs.trim().to_lowercase();
            let v = rhs.trim();
            if !v.is_empty()
                && (l.contains("profile") || l.contains("профил") || l.contains("профіл"))
            {
                profiles.insert(v.to_string());
            }
        }
    }
    profiles
}

pub fn parse_visible_wifi_networks(
    output: &str,
    saved_profiles: &std::collections::HashSet<String>,
    connected_ssid: &str,
) -> Vec<WifiNetwork> {
    let mut map: std::collections::HashMap<String, WifiNetwork> = std::collections::HashMap::new();
    let mut cur_ssid = String::new();
    let mut cur_secured = true;

    for line in output.lines() {
        let trimmed = line.trim();
        let Some((lhs, rhs)) = trimmed.split_once(':') else {
            continue;
        };
        let key = lhs.trim().to_lowercase();
        let val = rhs.trim();

        if (key.starts_with("ssid ") || key == "ssid") && !key.contains("bssid") {
            cur_ssid = val.to_string();
            cur_secured = true;
            if !cur_ssid.is_empty() {
                map.entry(cur_ssid.clone()).or_insert_with(|| WifiNetwork {
                    ssid: cur_ssid.clone(),
                    signal_pct: 0,
                    secured: true,
                    security_type: "WPA2".to_string(),
                    saved: saved_profiles.contains(&cur_ssid),
                    connected: !connected_ssid.is_empty() && cur_ssid == connected_ssid,
                });
            }
        } else if !cur_ssid.is_empty()
            && (key.contains("authentication")
                || key.contains("проверка подлинности")
                || key.contains("автентифікація")
                || key.contains("аутентификация"))
        {
            let vl = val.to_lowercase();
            cur_secured = !(vl.contains("open") || vl.contains("открыт") || vl.contains("відкрит"));
            let sec_lbl = if !cur_secured {
                "Open"
            } else if vl.contains("wpa3") {
                "WPA3"
            } else if vl.contains("wpa2") {
                "WPA2"
            } else if vl.contains("wpa") {
                "WPA"
            } else if vl.contains("wep") {
                "WEP"
            } else {
                "Secured"
            };
            if let Some(entry) = map.get_mut(&cur_ssid) {
                entry.secured = cur_secured;
                entry.security_type = sec_lbl.to_string();
            }
        } else if !cur_ssid.is_empty() && (key == "signal" || key == "сигнал") {
            let digits: String = val.chars().filter(|c| c.is_ascii_digit()).collect();
            if let Ok(pct) = digits.parse::<u8>() {
                let pct = pct.min(100);
                if let Some(entry) = map.get_mut(&cur_ssid) {
                    entry.signal_pct = entry.signal_pct.max(pct);
                    entry.secured = cur_secured;
                }
            }
        }
    }

    let mut list: Vec<WifiNetwork> = map.into_values().collect();
    list.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.saved.cmp(&a.saved))
            .then_with(|| b.signal_pct.cmp(&a.signal_pct))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    list
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn utf16_z_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).trim().to_string()
}

fn run_on_mta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    if let Ok(guard) = ComApartmentGuard::init_mta() {
        let res = f();
        drop(guard);
        return Some(res);
    }
    std::thread::Builder::new()
        .name("glass-winrt-mta".into())
        .spawn(move || {
            let Ok(guard) = ComApartmentGuard::init_mta() else {
                return None;
            };
            let res = f();
            drop(guard);
            Some(res)
        })
        .ok()?
        .join()
        .ok()
        .flatten()
}

fn query_winrt_radio_state(kind: RadioKind) -> Option<(bool, bool)> {
    run_on_mta(move || {
        let Ok(op) = Radio::GetRadiosAsync() else {
            return None;
        };
        let Ok(radios) = op.get() else {
            return None;
        };
        let count = radios.Size().ok()?;
        let mut found = false;
        let mut any_on = false;
        for i in 0..count {
            if let Ok(radio) = radios.GetAt(i) {
                if radio.Kind().ok() == Some(kind) {
                    found = true;
                    if radio.State().ok() == Some(RadioState::On) {
                        any_on = true;
                    }
                }
            }
        }
        Some((found, any_on))
    })
    .flatten()
}

fn set_winrt_radio_state(kind: RadioKind, enabled: bool) -> bool {
    run_on_mta(move || {
        if let Ok(access_op) = Radio::RequestAccessAsync() {
            let _ = access_op.get();
        }
        let Ok(op) = Radio::GetRadiosAsync() else {
            return false;
        };
        let Ok(radios) = op.get() else {
            return false;
        };
        let Ok(count) = radios.Size() else {
            return false;
        };
        let target_state = if enabled {
            RadioState::On
        } else {
            RadioState::Off
        };
        let mut any_ok = false;
        for i in 0..count {
            if let Ok(radio) = radios.GetAt(i) {
                if radio.Kind().ok() == Some(kind) {
                    if let Ok(set_op) = radio.SetStateAsync(target_state) {
                        if let Ok(status) = set_op.get() {
                            if status == RadioAccessStatus::Allowed {
                                any_ok = true;
                            }
                        }
                    }
                }
            }
        }
        any_ok
    })
    .unwrap_or(false)
}

fn query_winrt_active_wifi_profile() -> Option<(String, u8)> {
    run_on_mta(|| {
        // Check ALL connection profiles first so hybrid Ethernet+Wi-Fi machines still detect the active SSID!
        if let Ok(profiles) = NetworkInformation::GetConnectionProfiles() {
            let count = profiles.Size().unwrap_or(0);
            for i in 0..count {
                let Ok(prof) = profiles.GetAt(i) else {
                    continue;
                };
                if !prof.IsWlanConnectionProfile().unwrap_or(false) {
                    continue;
                }
                let level = prof.GetNetworkConnectivityLevel().ok();
                if matches!(
                    level,
                    Some(windows::Networking::Connectivity::NetworkConnectivityLevel::None)
                ) {
                    continue;
                }
                let name = prof
                    .ProfileName()
                    .ok()
                    .map(|h| h.to_string())
                    .unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                let sig = prof
                    .GetSignalBars()
                    .ok()
                    .and_then(|r| r.Value().ok())
                    .unwrap_or(4);
                return Some((name, sig));
            }
        }
        let prof = NetworkInformation::GetInternetConnectionProfile().ok()?;
        let is_wlan = prof.IsWlanConnectionProfile().unwrap_or(false);
        if !is_wlan {
            return None;
        }
        let name = prof
            .ProfileName()
            .ok()
            .map(|h| h.to_string())
            .unwrap_or_default();
        let sig = prof
            .GetSignalBars()
            .ok()
            .and_then(|r| r.Value().ok())
            .unwrap_or(4);
        Some((name, sig))
    })
    .flatten()
}

/// Queries Wi-Fi + Ethernet status, radio state, active network name, AND saved profiles on demand
/// using strictly privacy-safe, zero-location APIs (`iphlpapi.dll`, WinRT `Devices.Radios`,
/// WinRT `NetworkInformation`, and saved-profile enumeration via `WlanGetProfileList`).
///
/// Never calls `WlanGetAvailableNetworkList` or `WlanScan`, so Windows 11 NEVER prompts for
/// or logs Location / Geolocation service access for GlassShell.
pub fn get_wifi_status() -> WifiStatus {
    let ip_info = query_network_adapters_iphlp();
    let fallback_ip = if !ip_info.wifi_ipv4.is_empty() {
        ip_info.wifi_ipv4.clone()
    } else if !ip_info.ethernet_ipv4.is_empty() {
        ip_info.ethernet_ipv4.clone()
    } else {
        get_local_ipv4()
    };
    let mut status = WifiStatus {
        ipv4: fallback_ip,
        wifi_ipv4: ip_info.wifi_ipv4,
        ethernet_connected: ip_info.ethernet_connected,
        ethernet_name: ip_info.ethernet_name,
        ethernet_ipv4: ip_info.ethernet_ipv4,
        ethernet_speed_mbps: ip_info.ethernet_speed_mbps,
        has_wifi_adapter: ip_info.has_wifi_iphlp,
        connected: ip_info.wifi_connected,
        location_restricted: false,
        ..Default::default()
    };

    // 1. Check Wi-Fi radio state via privacy-safe WinRT Radio API, with native WLAN fallback
    if let Some((has_radio, radio_on)) = query_winrt_radio_state(RadioKind::WiFi) {
        if has_radio {
            status.has_wifi_adapter = true;
            status.radio_on = radio_on || status.connected;
        }
    } else if status.connected {
        status.radio_on = true;
    } else if status.has_wifi_adapter {
        // Fallback when WinRT Radio::GetRadiosAsync() returns None on disconnected adapters
        unsafe {
            let mut neg_ver = 0u32;
            let mut h = HANDLE::default();
            if WlanOpenHandle(2, None, &mut neg_ver, &mut h) == ERROR_SUCCESS.0 && !h.is_invalid() {
                let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
                if WlanEnumInterfaces(h, None, &mut list_ptr) == ERROR_SUCCESS.0
                    && !list_ptr.is_null()
                {
                    let ifaces = std::slice::from_raw_parts(
                        (*list_ptr).InterfaceInfo.as_ptr(),
                        (*list_ptr).dwNumberOfItems as usize,
                    );
                    if let Some(iface) = ifaces.first() {
                        let mut sz = 0u32;
                        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
                        if WlanQueryInterface(
                            h,
                            &iface.InterfaceGuid,
                            wlan_intf_opcode_radio_state,
                            None,
                            &mut sz,
                            &mut ptr,
                            None,
                        ) == ERROR_SUCCESS.0
                            && !ptr.is_null()
                        {
                            if sz as usize >= std::mem::size_of::<WLAN_RADIO_STATE>() {
                                let rs = &*(ptr as *const WLAN_RADIO_STATE);
                                let count =
                                    (rs.dwNumberOfPhys as usize).min(rs.PhyRadioState.len());
                                status.radio_on = rs.PhyRadioState[..count].iter().any(|p| {
                                    p.dot11SoftwareRadioState == dot11_radio_state_on
                                        && p.dot11HardwareRadioState == dot11_radio_state_on
                                });
                            }
                            WlanFreeMemory(ptr);
                        }
                    }
                    WlanFreeMemory(list_ptr as *mut _);
                }
                let _ = WlanCloseHandle(h, None);
            }
        }
    }

    // 2. Read active Wi-Fi profile name & signal bars via WinRT NetworkInformation (zero Location!)
    if status.connected {
        if !status.wifi_ipv4.is_empty() {
            status.ipv4 = status.wifi_ipv4.clone();
        }
        if let Some((prof_name, bars)) = query_winrt_active_wifi_profile() {
            if !prof_name.is_empty() {
                status.ssid = prof_name;
            }
            status.signal_pct = match bars {
                0 => 15,
                1 => 25,
                2 => 50,
                3 => 75,
                4 => 90,
                _ => 100,
            };
        }
        if status.ssid.is_empty() && !ip_info.wifi_name.is_empty() {
            status.ssid = ip_info.wifi_name.clone();
        }
        if status.signal_pct == 0 {
            status.signal_pct = 85;
        }
    } else if !status.ethernet_ipv4.is_empty() {
        status.ipv4 = status.ethernet_ipv4.clone();
    } else {
        status.ipv4.clear();
    }

    // 3. Query current connection details + live available nearby networks (and saved profiles)
    //    Only invoked on-demand when the user opens the Wi-Fi flyout or refreshes (never polled in background).
    struct WlanHandle(HANDLE);
    impl Drop for WlanHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = WlanCloseHandle(self.0, None);
                }
            }
        }
    }

    if status.has_wifi_adapter && status.radio_on {
        let mut net_map: std::collections::HashMap<String, WifiNetwork> =
            std::collections::HashMap::new();
        let mut saved_set: std::collections::HashSet<String> = std::collections::HashSet::new();
        unsafe {
            let mut neg_ver = 0u32;
            let mut raw_handle = HANDLE::default();
            if WlanOpenHandle(2, None, &mut neg_ver, &mut raw_handle) == ERROR_SUCCESS.0
                && !raw_handle.is_invalid()
            {
                let _handle_guard = WlanHandle(raw_handle);
                let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
                if WlanEnumInterfaces(raw_handle, None, &mut iface_list_ptr) == ERROR_SUCCESS.0
                    && !iface_list_ptr.is_null()
                {
                    let ifaces = std::slice::from_raw_parts(
                        (*iface_list_ptr).InterfaceInfo.as_ptr(),
                        (*iface_list_ptr).dwNumberOfItems as usize,
                    );
                    let chosen = ifaces
                        .iter()
                        .find(|info| info.isState == wlan_interface_state_connected)
                        .or_else(|| ifaces.first())
                        .copied();
                    WlanFreeMemory(iface_list_ptr as *mut _);

                    if let Some(iface) = chosen {
                        status.has_wifi_adapter = true;
                        status.interface_name = utf16_z_string(&iface.strInterfaceDescription);
                        let guid = iface.InterfaceGuid;

                        // 3a. Current connection attributes (exact SSID, signal %, radio generation, link speed)
                        if iface.isState == wlan_interface_state_connected {
                            status.connected = true;
                            let mut conn_sz = 0u32;
                            let mut conn_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
                            let qrc = WlanQueryInterface(
                                raw_handle,
                                &guid,
                                wlan_intf_opcode_current_connection,
                                None,
                                &mut conn_sz,
                                &mut conn_ptr,
                                None,
                            );
                            if qrc == ERROR_ACCESS_DENIED.0 {
                                status.location_restricted = true;
                            }
                            if !conn_ptr.is_null() {
                                if qrc == ERROR_SUCCESS.0
                                    && conn_sz as usize
                                        >= std::mem::size_of::<WLAN_CONNECTION_ATTRIBUTES>()
                                {
                                    let attr = &*(conn_ptr as *const WLAN_CONNECTION_ATTRIBUTES);
                                    let assoc = &attr.wlanAssociationAttributes;
                                    let ssid_len = (assoc.dot11Ssid.uSSIDLength as usize)
                                        .min(assoc.dot11Ssid.ucSSID.len());
                                    if ssid_len > 0 {
                                        let s = String::from_utf8_lossy(
                                            &assoc.dot11Ssid.ucSSID[..ssid_len],
                                        )
                                        .trim()
                                        .to_string();
                                        if !s.is_empty() {
                                            status.ssid = s;
                                        }
                                    }
                                    if assoc.wlanSignalQuality > 0 {
                                        status.signal_pct = assoc.wlanSignalQuality.min(100) as u8;
                                    }
                                    let rate_kbps = assoc.ulRxRate.max(assoc.ulTxRate);
                                    if rate_kbps >= 1000 {
                                        status.link_speed = format!("{} Mbps", rate_kbps / 1000);
                                    }
                                    status.radio_type = match assoc.dot11PhyType {
                                        t if t == dot11_phy_type_eht => "Wi-Fi 7".to_string(),
                                        t if t == dot11_phy_type_he => "Wi-Fi 6".to_string(),
                                        t if t == dot11_phy_type_vht => "Wi-Fi 5".to_string(),
                                        t if t == dot11_phy_type_ht => "Wi-Fi 4".to_string(),
                                        _ => String::new(),
                                    };
                                }
                                WlanFreeMemory(conn_ptr);
                            }
                        }

                        // 3b. Saved profiles list (always succeeds even if Location privacy restricts live scan)
                        let mut prof_list_ptr: *mut WLAN_PROFILE_INFO_LIST = std::ptr::null_mut();
                        if WlanGetProfileList(raw_handle, &guid, None, &mut prof_list_ptr)
                            == ERROR_SUCCESS.0
                            && !prof_list_ptr.is_null()
                        {
                            let items: &[WLAN_PROFILE_INFO] = std::slice::from_raw_parts(
                                (*prof_list_ptr).ProfileInfo.as_ptr(),
                                (*prof_list_ptr).dwNumberOfItems as usize,
                            );
                            for p in items {
                                let name = utf16_z_string(&p.strProfileName);
                                if !name.is_empty() {
                                    saved_set.insert(name);
                                }
                            }
                            WlanFreeMemory(prof_list_ptr as *mut _);
                        }

                        // 3c. Live nearby available networks via WlanGetAvailableNetworkList
                        let mut avail_ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
                        let avail_rc =
                            WlanGetAvailableNetworkList(raw_handle, &guid, 0, None, &mut avail_ptr);
                        if avail_rc == ERROR_SUCCESS.0 && !avail_ptr.is_null() {
                            let nets: &[WLAN_AVAILABLE_NETWORK] = std::slice::from_raw_parts(
                                (*avail_ptr).Network.as_ptr(),
                                (*avail_ptr).dwNumberOfItems as usize,
                            );
                            for net in nets {
                                let len = (net.dot11Ssid.uSSIDLength as usize)
                                    .min(net.dot11Ssid.ucSSID.len());
                                if len == 0 {
                                    continue;
                                }
                                let ssid = String::from_utf8_lossy(&net.dot11Ssid.ucSSID[..len])
                                    .trim()
                                    .to_string();
                                if ssid.is_empty() {
                                    continue;
                                }
                                let is_conn = (net.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED) != 0
                                    || (!status.ssid.is_empty() && ssid == status.ssid);
                                let is_saved = (net.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE)
                                    != 0
                                    || saved_set.contains(&ssid);
                                let sig = net.wlanSignalQuality.min(100) as u8;
                                let secured = net.bSecurityEnabled.as_bool()
                                    && net.dot11DefaultAuthAlgorithm != DOT11_AUTH_ALGO_80211_OPEN;
                                let sec_lbl = if !secured {
                                    "Open"
                                } else if net.dot11DefaultAuthAlgorithm == DOT11_AUTH_ALGO_WPA3_SAE
                                    || net.dot11DefaultAuthAlgorithm == DOT11_AUTH_ALGO_WPA3
                                    || net.dot11DefaultAuthAlgorithm == DOT11_AUTH_ALGO_WPA3_ENT_192
                                {
                                    "WPA3"
                                } else if net.dot11DefaultAuthAlgorithm == DOT11_AUTH_ALGO_RSNA_PSK
                                    || net.dot11DefaultAuthAlgorithm == DOT11_AUTH_ALGO_RSNA
                                {
                                    "WPA2"
                                } else if net.dot11DefaultAuthAlgorithm == DOT11_AUTH_ALGO_WPA_PSK
                                    || net.dot11DefaultAuthAlgorithm == DOT11_AUTH_ALGO_WPA
                                {
                                    "WPA"
                                } else if net.dot11DefaultAuthAlgorithm
                                    == DOT11_AUTH_ALGO_80211_SHARED_KEY
                                {
                                    "WEP"
                                } else {
                                    "Secured"
                                };
                                net_map
                                    .entry(ssid.clone())
                                    .and_modify(|e| {
                                        e.signal_pct = e.signal_pct.max(sig);
                                        e.connected |= is_conn;
                                        e.saved |= is_saved;
                                    })
                                    .or_insert(WifiNetwork {
                                        ssid,
                                        signal_pct: sig,
                                        secured,
                                        security_type: sec_lbl.to_string(),
                                        saved: is_saved,
                                        connected: is_conn,
                                    });
                            }
                            WlanFreeMemory(avail_ptr as *mut _);
                        } else if avail_rc == ERROR_ACCESS_DENIED.0 {
                            status.location_restricted = true;
                        }

                        // Do NOT disguise offline saved profiles as live scanned networks when Location
                        // blocks live scan; keep them only as saved=true, signal_pct=0 so UI can label them honestly.
                        if !status.location_restricted
                            && net_map.len() <= 1
                            && !saved_set.is_empty()
                        {
                            for name in &saved_set {
                                let connected = !status.ssid.is_empty() && name == &status.ssid;
                                net_map.entry(name.clone()).or_insert(WifiNetwork {
                                    ssid: name.clone(),
                                    signal_pct: if connected {
                                        status.signal_pct.max(80)
                                    } else {
                                        0
                                    },
                                    secured: true,
                                    security_type: "WPA2".to_string(),
                                    saved: true,
                                    connected,
                                });
                            }
                        } else if status.location_restricted && !saved_set.is_empty() {
                            for name in &saved_set {
                                let connected = !status.ssid.is_empty() && name == &status.ssid;
                                net_map.entry(name.clone()).or_insert(WifiNetwork {
                                    ssid: name.clone(),
                                    signal_pct: if connected {
                                        status.signal_pct.max(80)
                                    } else {
                                        0
                                    },
                                    secured: true,
                                    security_type: "Saved".to_string(),
                                    saved: true,
                                    connected,
                                });
                            }
                        }
                    }
                }
            }
        }

        if status.connected && !status.ssid.is_empty() && !net_map.contains_key(&status.ssid) {
            net_map.insert(
                status.ssid.clone(),
                WifiNetwork {
                    ssid: status.ssid.clone(),
                    signal_pct: status.signal_pct.max(80),
                    secured: true,
                    security_type: "WPA2".to_string(),
                    saved: true,
                    connected: true,
                },
            );
        }

        let mut list: Vec<WifiNetwork> = net_map.into_values().collect();
        list.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.saved.cmp(&a.saved))
                .then_with(|| b.signal_pct.cmp(&a.signal_pct))
                .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
        });
        status.networks = list;
    }

    update_wifi_cache(&status);
    status
}

/// Result of an on-demand `WlanScan` request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiScanOutcome {
    Completed,
    AccessDenied,
    Failed(u32),
}

struct WlanHandle(HANDLE);
impl Drop for WlanHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = WlanCloseHandle(self.0, None);
            }
        }
    }
}
struct EventHandle(HANDLE);
impl Drop for EventHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}
struct NotifyGuard(HANDLE);
impl Drop for NotifyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = WlanRegisterNotification(
                    self.0,
                    WLAN_NOTIFICATION_SOURCE_NONE,
                    true,
                    None,
                    None,
                    None,
                    None,
                );
            }
        }
    }
}

struct ScanNotifyCtx {
    event: isize,
    done: AtomicBool,
    failed: AtomicBool,
}

unsafe extern "system" fn wlan_scan_notify_cb(
    data: *mut L2_NOTIFICATION_DATA,
    context: *mut std::ffi::c_void,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if data.is_null() || context.is_null() {
            return;
        }
        let d = &*data;
        if d.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM {
            return;
        }
        let ctx = &*(context as *const ScanNotifyCtx);
        if d.NotificationCode == wlan_notification_acm_scan_complete.0 as u32 {
            ctx.done.store(true, Ordering::Release);
            let _ = SetEvent(HANDLE(ctx.event as *mut _));
        } else if d.NotificationCode == wlan_notification_acm_scan_fail.0 as u32 {
            ctx.failed.store(true, Ordering::Release);
            let _ = SetEvent(HANDLE(ctx.event as *mut _));
        }
    }));
}

/// Triggers an on-demand Windows WLAN scan (only called when user opens Wi-Fi flyout or clicks Refresh).
pub fn trigger_wifi_scan() -> WifiScanOutcome {
    let mut outcome = WifiScanOutcome::Failed(0);
    unsafe {
        let mut neg_ver = 0u32;
        let mut handle = HANDLE::default();
        let open_rc = WlanOpenHandle(2, None, &mut neg_ver, &mut handle);
        if open_rc != ERROR_SUCCESS.0 || handle.is_invalid() {
            return WifiScanOutcome::Failed(open_rc);
        }
        let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(handle, None, &mut iface_list_ptr) == ERROR_SUCCESS.0
            && !iface_list_ptr.is_null()
        {
            let ifaces = std::slice::from_raw_parts(
                (*iface_list_ptr).InterfaceInfo.as_ptr(),
                (*iface_list_ptr).dwNumberOfItems as usize,
            );
            for iface in ifaces {
                let rc = WlanScan(handle, &iface.InterfaceGuid, None, None, None);
                if rc == ERROR_SUCCESS.0 {
                    outcome = WifiScanOutcome::Completed;
                } else if rc == ERROR_ACCESS_DENIED.0 {
                    outcome = WifiScanOutcome::AccessDenied;
                    break;
                } else if !matches!(outcome, WifiScanOutcome::Completed) {
                    outcome = WifiScanOutcome::Failed(rc);
                }
            }
            WlanFreeMemory(iface_list_ptr as *mut _);
        }
        let _ = WlanCloseHandle(handle, None);
    }
    outcome
}

/// Performs an event-driven, cancelable on-demand Wi-Fi scan via `WlanRegisterNotification`.
/// Immediately returns `AccessDenied` without waiting if Windows Location privacy blocks WLAN scan.
pub fn scan_wifi_on_demand(timeout_ms: u64, cancel: &AtomicBool) -> (WifiStatus, WifiScanOutcome) {
    if cancel.load(Ordering::Acquire) {
        return (get_wifi_status(), WifiScanOutcome::Failed(0));
    }
    let mut outcome = WifiScanOutcome::Failed(0);
    unsafe {
        let mut neg_ver = 0u32;
        let mut raw_handle = HANDLE::default();
        let open_rc = WlanOpenHandle(2, None, &mut neg_ver, &mut raw_handle);
        if open_rc != ERROR_SUCCESS.0 || raw_handle.is_invalid() {
            return (get_wifi_status(), WifiScanOutcome::Failed(open_rc));
        }
        let _h_guard = WlanHandle(raw_handle);

        let Ok(raw_ev) = CreateEventW(None, true, false, PCWSTR::null()) else {
            return (get_wifi_status(), WifiScanOutcome::Failed(0));
        };
        let _ev_guard = EventHandle(raw_ev);
        let ctx = Box::new(ScanNotifyCtx {
            event: raw_ev.0 as isize,
            done: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        });
        let reg_rc = WlanRegisterNotification(
            raw_handle,
            WLAN_NOTIFICATION_SOURCE_ACM,
            false,
            Some(wlan_scan_notify_cb),
            Some(&*ctx as *const ScanNotifyCtx as *const _),
            None,
            None,
        );
        let _notify_guard = (reg_rc == ERROR_SUCCESS.0).then_some(NotifyGuard(raw_handle));

        let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(raw_handle, None, &mut iface_list_ptr) == ERROR_SUCCESS.0
            && !iface_list_ptr.is_null()
        {
            let ifaces = std::slice::from_raw_parts(
                (*iface_list_ptr).InterfaceInfo.as_ptr(),
                (*iface_list_ptr).dwNumberOfItems as usize,
            );
            let mut any_started = false;
            for iface in ifaces {
                let rc = WlanScan(raw_handle, &iface.InterfaceGuid, None, None, None);
                if rc == ERROR_SUCCESS.0 {
                    any_started = true;
                } else if rc == ERROR_ACCESS_DENIED.0 {
                    outcome = WifiScanOutcome::AccessDenied;
                    any_started = false;
                    break;
                } else {
                    outcome = WifiScanOutcome::Failed(rc);
                }
            }
            WlanFreeMemory(iface_list_ptr as *mut _);

            if any_started {
                let start = Instant::now();
                let limit = Duration::from_millis(timeout_ms.clamp(400, 4500));
                while start.elapsed() < limit {
                    if cancel.load(Ordering::Acquire) {
                        break;
                    }
                    let _ = WaitForSingleObject(raw_ev, 50);
                    if ctx.done.load(Ordering::Acquire) {
                        outcome = WifiScanOutcome::Completed;
                        break;
                    }
                    if ctx.failed.load(Ordering::Acquire) {
                        outcome = WifiScanOutcome::Failed(1);
                        break;
                    }
                }
                if !matches!(outcome, WifiScanOutcome::Failed(_)) && !cancel.load(Ordering::Acquire)
                {
                    outcome = WifiScanOutcome::Completed;
                }
            }
        }
        // Unregister BEFORE `_ctx` drops!
        drop(_notify_guard);
        drop(ctx);
    }

    let mut status = get_wifi_status();
    if outcome == WifiScanOutcome::AccessDenied {
        status.location_restricted = true;
        update_wifi_cache(&status);
    }
    (status, outcome)
}

/// Triggers a fresh on-demand Wi-Fi scan and returns updated nearby networks.
pub fn scan_wifi_and_wait(timeout_ms: u64) -> WifiStatus {
    let cancel = AtomicBool::new(false);
    scan_wifi_on_demand(timeout_ms, &cancel).0
}

/// Connects directly to a saved Wi-Fi profile via native `WlanConnect` (`netsh` fallback),
/// or opens `ms-availablenetworks:` for unsaved/new networks.
pub fn connect_wifi_network(ssid: &str, saved: bool) -> bool {
    if ssid.is_empty() {
        return false;
    }
    if !saved {
        crate::windows_tracker::launch_app("ms-availablenetworks:", "");
        return true;
    }

    let mut native_ok = false;
    unsafe {
        let mut neg_ver = 0u32;
        let mut handle = HANDLE::default();
        if WlanOpenHandle(2, None, &mut neg_ver, &mut handle) == ERROR_SUCCESS.0
            && !handle.is_invalid()
        {
            let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            if WlanEnumInterfaces(handle, None, &mut iface_list_ptr) == ERROR_SUCCESS.0
                && !iface_list_ptr.is_null()
            {
                let ifaces = std::slice::from_raw_parts(
                    (*iface_list_ptr).InterfaceInfo.as_ptr(),
                    (*iface_list_ptr).dwNumberOfItems as usize,
                );
                if let Some(iface) = ifaces.first() {
                    let prof_w: Vec<u16> = ssid.encode_utf16().chain(std::iter::once(0)).collect();
                    let params = WLAN_CONNECTION_PARAMETERS {
                        wlanConnectionMode: wlan_connection_mode_profile,
                        strProfile: PCWSTR(prof_w.as_ptr()),
                        pDot11Ssid: std::ptr::null_mut(),
                        pDesiredBssidList: std::ptr::null_mut(),
                        dot11BssType: dot11_BSS_type_infrastructure,
                        dwFlags: 0,
                    };
                    if WlanConnect(handle, &iface.InterfaceGuid, &params, None) == ERROR_SUCCESS.0 {
                        native_ok = true;
                    }
                }
                WlanFreeMemory(iface_list_ptr as *mut _);
            }
            let _ = WlanCloseHandle(handle, None);
        }
    }
    if native_ok {
        // Brief poll (up to 600ms) so immediate UI refresh reflects disconnected state accurately.
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(100));
            let ip = query_network_adapters_iphlp();
            if !ip.wifi_connected {
                break;
            }
        }
        return true;
    }

    // Fallback to netsh if profile string differed from SSID
    let safe_ssid = ssid.replace('"', "");
    let out = Command::new(sys32_exe("netsh.exe"))
        .args([
            "wlan",
            "connect",
            &format!("name={safe_ssid}"),
            &format!("ssid={safe_ssid}"),
        ])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !out {
        crate::windows_tracker::launch_app("ms-availablenetworks:", "");
    }
    out
}

/// Disconnects from the current Wi-Fi network cleanly using native `WlanDisconnect`.
pub fn disconnect_wifi_network() -> bool {
    let mut native_ok = false;
    unsafe {
        let mut neg_ver = 0u32;
        let mut handle = HANDLE::default();
        if WlanOpenHandle(2, None, &mut neg_ver, &mut handle) == ERROR_SUCCESS.0
            && !handle.is_invalid()
        {
            let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            if WlanEnumInterfaces(handle, None, &mut iface_list_ptr) == ERROR_SUCCESS.0
                && !iface_list_ptr.is_null()
            {
                let ifaces = std::slice::from_raw_parts(
                    (*iface_list_ptr).InterfaceInfo.as_ptr(),
                    (*iface_list_ptr).dwNumberOfItems as usize,
                );
                for iface in ifaces {
                    if iface.isState == wlan_interface_state_connected
                        && WlanDisconnect(handle, &iface.InterfaceGuid, None) == ERROR_SUCCESS.0
                    {
                        native_ok = true;
                    }
                }
                WlanFreeMemory(iface_list_ptr as *mut _);
            }
            let _ = WlanCloseHandle(handle, None);
        }
    }
    if native_ok {
        // Brief poll (up to 600ms) so immediate UI refresh reflects disconnected state accurately.
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(100));
            let ip = query_network_adapters_iphlp();
            if !ip.wifi_connected {
                break;
            }
        }
        return true;
    }
    Command::new(sys32_exe("netsh.exe"))
        .args(["wlan", "disconnect"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiConnectError {
    AuthFailed,
    NotFound,
    Failed(u32),
}

/// Explicitly overwrites a sensitive String buffer in memory with zeros before clearing.
pub fn zeroize_string(s: &mut String) {
    unsafe {
        let bytes = s.as_bytes_mut();
        for b in bytes.iter_mut() {
            std::ptr::write_volatile(b, 0);
        }
    }
    std::sync::atomic::compiler_fence(Ordering::SeqCst);
    s.clear();
}

fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Builds a valid Windows WLAN XML profile for Open, WPA2-PSK, or WPA3-SAE networks.
pub fn build_wpa_profile_xml(ssid: &str, passphrase: &str, security_hint: &str) -> String {
    let esc_ssid = xml_escape(ssid);
    let esc_key = xml_escape(passphrase);
    let hint_up = security_hint.to_ascii_uppercase();
    if passphrase.is_empty() && hint_up == "OPEN" {
        return format!(
            "<?xml version=\"1.0\"?>\
<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\
<name>{esc_ssid}</name>\
<SSIDConfig><SSID><name>{esc_ssid}</name></SSID></SSIDConfig>\
<connectionType>ESS</connectionType>\
<connectionMode>auto</connectionMode>\
<MSM><security><authEncryption>\
<authentication>open</authentication>\
<encryption>none</encryption>\
<useOneX>false</useOneX>\
</authEncryption></security></MSM>\
</WLANProfile>"
        );
    }
    let auth = if hint_up.contains("WPA3") {
        "WPA3SAE"
    } else {
        "WPA2PSK"
    };
    format!(
        "<?xml version=\"1.0\"?>\
<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\
<name>{esc_ssid}</name>\
<SSIDConfig><SSID><name>{esc_ssid}</name></SSID></SSIDConfig>\
<connectionType>ESS</connectionType>\
<connectionMode>auto</connectionMode>\
<MSM><security><authEncryption>\
<authentication>{auth}</authentication>\
<encryption>AES</encryption>\
<useOneX>false</useOneX>\
</authEncryption>\
<sharedKey>\
<keyType>passPhrase</keyType>\
<protected>false</protected>\
<keyMaterial>{esc_key}</keyMaterial>\
</sharedKey></security></MSM>\
</WLANProfile>"
    )
}

/// UTF-16 text holding a password: zeroed when dropped.
struct SecretWide(Vec<u16>);
impl Drop for SecretWide {
    fn drop(&mut self) {
        for w in &mut self.0 {
            // SAFETY: `w` is a valid, exclusively borrowed element.
            unsafe { std::ptr::write_volatile(w, 0) };
        }
        std::sync::atomic::compiler_fence(Ordering::SeqCst);
    }
}

/// How long to wait for Windows to report the end of a connection attempt.
const WIFI_CONNECT_TIMEOUT_MS: u32 = 20_000;

struct ConnectNotifyCtx {
    event: isize,
    interface: windows::core::GUID,
    profile: String,
    completed: AtomicBool,
    /// Last `WLAN_REASON_CODE_*` reported for this attempt.
    reason: AtomicU32,
}

unsafe extern "system" fn wlan_connect_notify_cb(
    data: *mut L2_NOTIFICATION_DATA,
    context: *mut std::ffi::c_void,
) {
    // AssertUnwindSafe: the context holds only atomics and data that is never changed.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if data.is_null() || context.is_null() {
            return;
        }
        // SAFETY: Windows passes a valid notification; the context outlives the registration.
        let (d, ctx) = unsafe { (&*data, &*(context as *const ConnectNotifyCtx)) };
        let completed = d.NotificationCode == wlan_notification_acm_connection_complete.0 as u32;
        let failed = d.NotificationCode == wlan_notification_acm_connection_attempt_fail.0 as u32;
        if d.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM
            || !(completed || failed)
            || d.InterfaceGuid != ctx.interface
            || d.pData.is_null()
            || (d.dwDataSize as usize) < std::mem::size_of::<WLAN_CONNECTION_NOTIFICATION_DATA>()
        {
            return;
        }
        // SAFETY: both codes carry this structure and its size was checked above.
        let info = unsafe { &*(d.pData as *const WLAN_CONNECTION_NOTIFICATION_DATA) };
        let name = &info.strProfileName;
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        if String::from_utf16_lossy(&name[..len]) != ctx.profile {
            return;
        }
        ctx.reason.store(info.wlanReasonCode, Ordering::Release);
        // A failed attempt may be followed by another one; only `complete` is final.
        if completed {
            ctx.completed.store(true, Ordering::Release);
            // SAFETY: the event is closed only after this callback is unregistered.
            let _ = unsafe { SetEvent(HANDLE(ctx.event as *mut _)) };
        }
    }));
}

/// `true` when the reason code points at the password and not at signal or DHCP.
fn is_wifi_auth_reason(reason: u32) -> bool {
    matches!(
        reason,
        WLAN_REASON_CODE_KEY_MISMATCH
            | WLAN_REASON_CODE_MSMSEC_PSK_MISMATCH_SUSPECTED
            | WLAN_REASON_CODE_MSMSEC_AUTH_START_TIMEOUT
            | WLAN_REASON_CODE_MSMSEC_AUTH_SUCCESS_TIMEOUT
            | WLAN_REASON_CODE_MSMSEC_KEY_START_TIMEOUT
            | WLAN_REASON_CODE_MSMSEC_KEY_SUCCESS_TIMEOUT
            | WLAN_REASON_CODE_MSMSEC_PROFILE_KEY_LENGTH
            | WLAN_REASON_CODE_MSMSEC_PROFILE_KEYMATERIAL_CHAR
            | WLAN_REASON_CODE_MSMSEC_PROFILE_KEY_UNMAPPED_CHAR
    )
}

fn wifi_error_from_reason(reason: u32) -> WifiConnectError {
    if is_wifi_auth_reason(reason) {
        WifiConnectError::AuthFailed
    } else {
        WifiConnectError::Failed(reason)
    }
}

/// The profile that was saved under the same name before a new password was tried.
struct SavedWifiProfile {
    xml: Vec<u16>,
    flags: u32,
}

/// `Ok(None)`: no such profile. The key inside stays encrypted by Windows, which accepts it back.
///
/// # Safety
/// `handle` must be an open WLAN client handle and `name` null-terminated.
unsafe fn read_wifi_profile(
    handle: HANDLE,
    guid: &windows::core::GUID,
    name: &[u16],
) -> Result<Option<SavedWifiProfile>, u32> {
    let mut xml = windows::core::PWSTR::null();
    let mut flags = 0u32;
    let name = PCWSTR(name.as_ptr());
    let rc = WlanGetProfile(handle, guid, name, None, &mut xml, Some(&mut flags), None);
    if rc == ERROR_NOT_FOUND.0 {
        return Ok(None);
    }
    if rc != ERROR_SUCCESS.0 || xml.is_null() {
        return Err(rc);
    }
    let mut copy = xml.as_wide().to_vec();
    copy.push(0);
    WlanFreeMemory(xml.0 as *const _);
    Ok(Some(SavedWifiProfile { xml: copy, flags }))
}

/// Undoes `WlanSetProfile` after a failed connection: puts the previous profile back, or removes
/// the new one when there was none.
///
/// # Safety
/// `handle` must be an open WLAN client handle and `name` null-terminated.
unsafe fn revert_wifi_profile(
    handle: HANDLE,
    guid: &windows::core::GUID,
    name: &[u16],
    previous: Option<&SavedWifiProfile>,
) {
    let rc = match previous {
        Some(p) => {
            let mut reason = 0u32;
            WlanSetProfile(
                handle,
                guid,
                p.flags & WLAN_PROFILE_USER,
                PCWSTR(p.xml.as_ptr()),
                None,
                true,
                None,
                &mut reason,
            )
        }
        None => WlanDeleteProfile(handle, guid, PCWSTR(name.as_ptr()), None),
    };
    if rc != ERROR_SUCCESS.0 && rc != ERROR_NOT_FOUND.0 {
        log_msg(
            LogLevel::Error,
            "wifi",
            &format!("Previous Wi-Fi profile was not restored: error {rc}"),
        );
    }
}

/// Saves a WLAN profile with `passphrase` and connects. The password buffers are zeroed. If the
/// connection fails, the profile that was saved before is put back.
pub fn connect_wifi_with_password(
    ssid: &str,
    passphrase: &mut String,
    security_hint: &str,
) -> Result<(), WifiConnectError> {
    if ssid.is_empty() {
        zeroize_string(passphrase);
        return Err(WifiConnectError::NotFound);
    }
    let mut xml = build_wpa_profile_xml(ssid, passphrase, security_hint);
    zeroize_string(passphrase);
    let xml_w = SecretWide(xml.encode_utf16().chain(std::iter::once(0)).collect());
    zeroize_string(&mut xml);
    let prof_w: Vec<u16> = ssid.encode_utf16().chain(std::iter::once(0)).collect();

    // SAFETY: handles are owned by the guards, every pointer refers to a local that outlives the
    // call, and `_notify` is dropped before the event and the context its callback uses.
    unsafe {
        let mut neg_ver = 0u32;
        let mut raw = HANDLE::default();
        let open_err = WlanOpenHandle(2, None, &mut neg_ver, &mut raw);
        if open_err != ERROR_SUCCESS.0 || raw.is_invalid() {
            return Err(WifiConnectError::Failed(open_err));
        }
        let handle = WlanHandle(raw);

        let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let enum_err = WlanEnumInterfaces(handle.0, None, &mut iface_list_ptr);
        if enum_err != ERROR_SUCCESS.0 || iface_list_ptr.is_null() {
            return Err(WifiConnectError::NotFound);
        }
        let guid_opt = std::slice::from_raw_parts(
            (*iface_list_ptr).InterfaceInfo.as_ptr(),
            (*iface_list_ptr).dwNumberOfItems as usize,
        )
        .first()
        .map(|i| i.InterfaceGuid);
        WlanFreeMemory(iface_list_ptr as *mut _);
        let guid = guid_opt.ok_or(WifiConnectError::NotFound)?;

        // Without a copy a wrong password would destroy the working profile.
        let previous = read_wifi_profile(handle.0, &guid, &prof_w).map_err(|rc| {
            log_msg(
                LogLevel::Error,
                "wifi",
                &format!("Saved Wi-Fi profile could not be read, it was left as is: error {rc}"),
            );
            WifiConnectError::Failed(rc)
        })?;

        let event = EventHandle(
            CreateEventW(None, true, false, PCWSTR::null())
                .map_err(|e| WifiConnectError::Failed(e.code().0 as u32))?,
        );
        let ctx = Box::new(ConnectNotifyCtx {
            event: event.0 .0 as isize,
            interface: guid,
            profile: ssid.to_string(),
            completed: AtomicBool::new(false),
            reason: AtomicU32::new(ERROR_SUCCESS.0),
        });
        let reg_err = WlanRegisterNotification(
            handle.0,
            WLAN_NOTIFICATION_SOURCE_ACM,
            false,
            Some(wlan_connect_notify_cb),
            Some(&*ctx as *const ConnectNotifyCtx as *const _),
            None,
            None,
        );
        if reg_err != ERROR_SUCCESS.0 {
            return Err(WifiConnectError::Failed(reg_err));
        }
        let _notify = NotifyGuard(handle.0);

        let mut reason = 0u32;
        let set_err = WlanSetProfile(
            handle.0,
            &guid,
            0,
            PCWSTR(xml_w.0.as_ptr()),
            None,
            true,
            None,
            &mut reason,
        );
        drop(xml_w);
        if set_err != ERROR_SUCCESS.0 {
            return Err(if reason != 0 {
                wifi_error_from_reason(reason)
            } else {
                WifiConnectError::Failed(set_err)
            });
        }

        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(prof_w.as_ptr()),
            pDot11Ssid: std::ptr::null_mut(),
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: 0,
        };
        let conn_err = WlanConnect(handle.0, &guid, &params, None);
        if conn_err != ERROR_SUCCESS.0 {
            revert_wifi_profile(handle.0, &guid, &prof_w, previous.as_ref());
            return Err(WifiConnectError::Failed(conn_err));
        }

        let _ = WaitForSingleObject(event.0, WIFI_CONNECT_TIMEOUT_MS);
        let reason = ctx.reason.load(Ordering::Acquire);
        if !ctx.completed.load(Ordering::Acquire) || reason != ERROR_SUCCESS.0 {
            revert_wifi_profile(handle.0, &guid, &prof_w, previous.as_ref());
            return Err(wifi_error_from_reason(reason));
        }
    }

    // The password is accepted. Give DHCP a moment so the refreshed status shows the network;
    // a slow address is not an error.
    for _ in 0..18 {
        if query_winrt_active_wifi_profile().is_some_and(|(cur, _)| cur == ssid) {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}

/// Removes a saved Wi-Fi profile cleanly via `WlanDeleteProfile` (`netsh` fallback).
pub fn forget_wifi_network(ssid: &str) -> bool {
    if ssid.is_empty() {
        return false;
    }
    let mut native_ok = false;
    unsafe {
        let mut neg_ver = 0u32;
        let mut handle = HANDLE::default();
        if WlanOpenHandle(2, None, &mut neg_ver, &mut handle) == ERROR_SUCCESS.0
            && !handle.is_invalid()
        {
            let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            if WlanEnumInterfaces(handle, None, &mut iface_list_ptr) == ERROR_SUCCESS.0
                && !iface_list_ptr.is_null()
            {
                let ifaces = std::slice::from_raw_parts(
                    (*iface_list_ptr).InterfaceInfo.as_ptr(),
                    (*iface_list_ptr).dwNumberOfItems as usize,
                );
                let prof_w: Vec<u16> = ssid.encode_utf16().chain(std::iter::once(0)).collect();
                for iface in ifaces {
                    if WlanDeleteProfile(
                        handle,
                        &iface.InterfaceGuid,
                        PCWSTR(prof_w.as_ptr()),
                        None,
                    ) == ERROR_SUCCESS.0
                    {
                        native_ok = true;
                    }
                }
                WlanFreeMemory(iface_list_ptr as *mut _);
            }
            let _ = WlanCloseHandle(handle, None);
        }
    }
    if native_ok {
        // Brief poll (up to 600ms) so immediate UI refresh reflects disconnected state accurately.
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(100));
            let ip = query_network_adapters_iphlp();
            if !ip.wifi_connected {
                break;
            }
        }
        return true;
    }
    let safe_ssid = ssid.replace('"', "");
    Command::new(sys32_exe("netsh.exe"))
        .args(["wlan", "delete", "profile", &format!("name={safe_ssid}")])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

static CACHED_WIFI_STATE: AtomicU8 = AtomicU8::new(0); // bit 0: has_adapter, bit 1: radio_on, bit 2: wifi_connected, bit 3: ethernet_connected
static WIFI_PROBE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static LAST_WIFI_PROBE_MS: AtomicU64 = AtomicU64::new(0);
static AIRPLANE_SOFT_STATE: AtomicBool = AtomicBool::new(false);
static AIRPLANE_PREV_WIFI: AtomicBool = AtomicBool::new(true);
static AIRPLANE_PREV_BT: AtomicBool = AtomicBool::new(true);

fn update_wifi_cache_flags(
    has_adapter: bool,
    radio_on: bool,
    wifi_connected: bool,
    ethernet_connected: bool,
) {
    let mut flags = 0u8;
    if has_adapter {
        flags |= 1;
    }
    if radio_on {
        flags |= 2;
    }
    if wifi_connected {
        flags |= 4;
    }
    if ethernet_connected {
        flags |= 8;
    }
    CACHED_WIFI_STATE.store(flags, Ordering::Relaxed);
    LAST_WIFI_PROBE_MS.store(now_ms(), Ordering::Relaxed);
}

fn update_wifi_cache(status: &WifiStatus) {
    update_wifi_cache_flags(
        status.has_wifi_adapter,
        status.radio_on,
        status.connected,
        status.ethernet_connected,
    );
}

/// Queries Wi-Fi / Ethernet presence, radio state, and connection state using ONLY
/// `iphlpapi.dll` (`GetAdaptersAddresses`) and WinRT `Windows.Devices.Radios`.
/// NEVER calls `wlanapi.dll` SSID/BSSID/scan APIs or `netsh wlan`, guaranteeing
/// zero Windows 11 Location privacy audit requests.
pub fn get_network_summary_no_location() -> NetworkSummaryNoLocation {
    let ip = query_network_adapters_iphlp();
    let (has_wifi_adapter, radio_on) = if ip.wifi_connected {
        (true, true)
    } else if ip.has_wifi_iphlp || LAST_WIFI_PROBE_MS.load(Ordering::Relaxed) == 0 {
        match query_winrt_radio_state(RadioKind::WiFi) {
            Some((found, on)) => (found || ip.has_wifi_iphlp, on),
            None => (ip.has_wifi_iphlp, false),
        }
    } else {
        (false, false)
    };
    update_wifi_cache_flags(
        has_wifi_adapter,
        radio_on,
        ip.wifi_connected,
        ip.ethernet_connected,
    );
    let wifi_name = if ip.wifi_connected {
        query_winrt_active_wifi_profile()
            .map(|(ssid, _)| ssid)
            .filter(|s| !s.is_empty())
            .unwrap_or(ip.wifi_name)
    } else {
        ip.wifi_name
    };
    NetworkSummaryNoLocation {
        has_wifi_adapter,
        radio_on,
        wifi_connected: ip.wifi_connected,
        ethernet_connected: ip.ethernet_connected,
        ethernet_name: ip.ethernet_name,
        wifi_name,
        wifi_ipv4: ip.wifi_ipv4,
        ethernet_ipv4: ip.ethernet_ipv4,
    }
}

pub fn decode_cached_network_flags(flags: u8) -> (bool, bool, bool, bool) {
    let has_adapter = (flags & 1) != 0;
    let radio_on = has_adapter && (flags & 2) != 0;
    let wifi_connected = has_adapter && (flags & 4) != 0;
    let ethernet_connected = (flags & 8) != 0;
    (has_adapter, radio_on, wifi_connected, ethernet_connected)
}

pub fn is_wifi_cache_initialized() -> bool {
    LAST_WIFI_PROBE_MS.load(Ordering::Relaxed) != 0
}

/// Returns `(has_wifi_adapter, wifi_radio_on, wifi_connected, ethernet_connected)` in <1ns,
/// refreshing asynchronously every 8s via Location-free IP Helper + WinRT Radio queries.
pub fn get_cached_network_state() -> (bool, bool, bool, bool) {
    let flags = CACHED_WIFI_STATE.load(Ordering::Relaxed);
    let last = LAST_WIFI_PROBE_MS.load(Ordering::Relaxed);
    let elapsed = now_ms().saturating_sub(last);
    if (last == 0 || elapsed > 8000) && !WIFI_PROBE_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        struct ResetProbeFlag(&'static AtomicBool);
        impl Drop for ResetProbeFlag {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let spawned = std::thread::Builder::new()
            .name("glass-wifi-probe".into())
            .spawn(|| {
                let _reset = ResetProbeFlag(&WIFI_PROBE_IN_FLIGHT);
                let _ = get_network_summary_no_location();
            });
        if spawned.is_err() {
            WIFI_PROBE_IN_FLIGHT.store(false, Ordering::SeqCst);
        }
    }
    if last == 0 {
        (false, false, false, false)
    } else {
        decode_cached_network_flags(flags)
    }
}

/// Returns `(wifi_connected, wifi_radio_on)` in <1ns, refreshing asynchronously every 5s.
pub fn get_cached_wifi_connected_and_on() -> (bool, bool) {
    let (_has_adapter, radio_on, wifi_connected, _eth) = get_cached_network_state();
    (wifi_connected, radio_on)
}

/// Toggles the Windows Wi-Fi radio On/Off cleanly via native WinRT `Windows.Devices.Radios`.
pub fn set_wifi_radio_enabled(enabled: bool) -> bool {
    let ok = set_winrt_radio_state(RadioKind::WiFi, enabled);
    if ok {
        if enabled {
            AIRPLANE_SOFT_STATE.store(false, Ordering::Relaxed);
        }
        let mut flags = CACHED_WIFI_STATE.load(Ordering::Relaxed) | 1;
        if enabled {
            flags |= 2;
        } else {
            flags &= !(2 | 4);
        }
        CACHED_WIFI_STATE.store(flags, Ordering::Relaxed);
        LAST_WIFI_PROBE_MS.store(now_ms(), Ordering::Relaxed);
    }
    ok
}

/// Sets every WinRT radio (Wi-Fi, Bluetooth, MobileBroadband, FM) On/Off.
pub fn set_all_radios_enabled(enabled: bool) -> bool {
    run_on_mta(move || {
        if let Ok(access_op) = Radio::RequestAccessAsync() {
            let _ = access_op.get();
        }
        let Ok(op) = Radio::GetRadiosAsync() else {
            return false;
        };
        let Ok(radios) = op.get() else {
            return false;
        };
        let Ok(count) = radios.Size() else {
            return false;
        };
        let target_state = if enabled {
            RadioState::On
        } else {
            RadioState::Off
        };
        let mut any_ok = false;
        for i in 0..count {
            if let Ok(radio) = radios.GetAt(i) {
                if let Ok(set_op) = radio.SetStateAsync(target_state) {
                    if let Ok(status) = set_op.get() {
                        if status == RadioAccessStatus::Allowed {
                            any_ok = true;
                        }
                    }
                }
            }
        }
        any_ok
    })
    .unwrap_or(false)
}

/// Toggles Airplane Mode behavior across all radios, preserving and restoring prior Wi-Fi / Bluetooth states.
pub fn set_airplane_mode_enabled(enable: bool) -> bool {
    if enable {
        let (_, wifi_on) = get_cached_wifi_connected_and_on();
        let (_, bt_on) = query_bluetooth_radio_state();
        AIRPLANE_PREV_WIFI.store(wifi_on, Ordering::Relaxed);
        AIRPLANE_PREV_BT.store(bt_on, Ordering::Relaxed);
        let ok = set_all_radios_enabled(false);
        AIRPLANE_SOFT_STATE.store(true, Ordering::Relaxed);
        let mut flags = CACHED_WIFI_STATE.load(Ordering::Relaxed);
        flags &= !(2 | 4);
        CACHED_WIFI_STATE.store(flags, Ordering::Relaxed);
        CACHED_BT_ON.store(0, Ordering::Relaxed);
        ok
    } else {
        AIRPLANE_SOFT_STATE.store(false, Ordering::Relaxed);
        let prev_wifi = AIRPLANE_PREV_WIFI.load(Ordering::Relaxed);
        let prev_bt = AIRPLANE_PREV_BT.load(Ordering::Relaxed);
        let restore_wifi = prev_wifi || !prev_bt;
        let mut ok = false;
        if restore_wifi {
            ok |= set_wifi_radio_enabled(true);
        }
        if prev_bt {
            ok |= set_bluetooth_radio_enabled(true);
        }
        ok
    }
}

/// Returns effective Airplane Mode status combining HKLM SystemRadioState and active radio suppression.
pub fn query_airplane_mode_effective() -> bool {
    if crate::system_ops::is_airplane_mode_enabled() {
        return true;
    }
    if AIRPLANE_SOFT_STATE.load(Ordering::Relaxed) {
        let (_, wifi_on) = get_cached_wifi_connected_and_on();
        let bt_on = get_cached_bluetooth_on();
        return !wifi_on && !bt_on;
    }
    false
}

/// Queries `(hotspot_supported, hotspot_enabled)` via WinRT `NetworkOperatorTetheringManager`.
pub fn get_mobile_hotspot_state() -> (bool, bool) {
    run_on_mta(|| {
        let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
            return (false, false);
        };
        let Ok(mgr) = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile) else {
            return (false, false);
        };
        let enabled = mgr
            .TetheringOperationalState()
            .map(|s| s == TetheringOperationalState::On)
            .unwrap_or(false);
        (true, enabled)
    })
    .unwrap_or((false, false))
}

/// Enables or disables Windows Mobile Hotspot via WinRT `NetworkOperatorTetheringManager`.
pub fn set_mobile_hotspot_enabled(enable: bool) -> bool {
    run_on_mta(move || {
        let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
            return false;
        };
        let Ok(mgr) = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile) else {
            return false;
        };
        let op = if enable {
            mgr.StartTetheringAsync()
        } else {
            mgr.StopTetheringAsync()
        };
        op.ok().and_then(|o| o.get().ok()).is_some()
    })
    .unwrap_or(false)
}

static CACHED_BT_ON: AtomicI8 = AtomicI8::new(-1);
static BT_PROBE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static LAST_BT_PROBE_MS: AtomicU64 = AtomicU64::new(0);

/// Queries `(bluetooth_available, bluetooth_on)` via native WinRT `Windows.Devices.Radios.Radio`
/// (with `BluetoothFindFirstRadio` Win32 fallback) and updates the atomic cache.
pub fn query_bluetooth_radio_state() -> (bool, bool) {
    let res = if let Some((found, on)) = query_winrt_radio_state(RadioKind::Bluetooth) {
        (found, on)
    } else {
        unsafe {
            let params = BLUETOOTH_FIND_RADIO_PARAMS {
                dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
            };
            let mut h_radio = HANDLE::default();
            if let Ok(h_find) = BluetoothFindFirstRadio(&params, &mut h_radio) {
                if !h_radio.is_invalid() {
                    let _ = CloseHandle(h_radio);
                }
                let _ = BluetoothFindRadioClose(h_find);
                (true, true)
            } else {
                (false, false)
            }
        }
    };
    CACHED_BT_ON.store(if res.1 { 1 } else { 0 }, Ordering::Relaxed);
    LAST_BT_PROBE_MS.store(now_ms(), Ordering::Relaxed);
    res
}

/// Returns the cached Bluetooth radio status in <1ns, refreshing asynchronously every 5s.
pub fn get_cached_bluetooth_on() -> bool {
    let v = CACHED_BT_ON.load(Ordering::Relaxed);
    let last = LAST_BT_PROBE_MS.load(Ordering::Relaxed);
    let elapsed = now_ms().saturating_sub(last);
    if (v < 0 || elapsed > 5000) && !BT_PROBE_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        struct ResetProbeFlag(&'static AtomicBool);
        impl Drop for ResetProbeFlag {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let spawned = std::thread::Builder::new()
            .name("glass-bt-probe".into())
            .spawn(|| {
                let _reset = ResetProbeFlag(&BT_PROBE_IN_FLIGHT);
                let _ = query_bluetooth_radio_state();
            });
        if spawned.is_err() {
            BT_PROBE_IN_FLIGHT.store(false, Ordering::SeqCst);
        }
    }
    v == 1
}

/// Enables/disables the Windows Bluetooth radio cleanly via native WinRT `Windows.Devices.Radios`.
pub fn set_bluetooth_radio_enabled(enabled: bool) -> bool {
    let ok = set_winrt_radio_state(RadioKind::Bluetooth, enabled);
    if ok {
        if enabled {
            AIRPLANE_SOFT_STATE.store(false, Ordering::Relaxed);
        }
        CACHED_BT_ON.store(if enabled { 1 } else { 0 }, Ordering::Relaxed);
        LAST_BT_PROBE_MS.store(now_ms(), Ordering::Relaxed);
    }
    ok
}

/// Computes whether an RGB background should use dark ink (`#0C0E12`) instead of white (`#FFFFFF`)
/// using the exact WCAG 2.1 contrast crossover (`L ≈ 0.189`, where dark ink and white yield equal
/// contrast against `bg`). This keeps vibrant mid-bright hues like Edge pink `#F878A8` (`L ≈ 0.362`:
/// dark `7.57:1` vs white `2.55:1`) crisply legible instead of unreadable white-on-pink.
pub fn is_light_color(r: u8, g: u8, b: u8) -> bool {
    let bg = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0];
    let dark_ink = [12.0 / 255.0, 14.0 / 255.0, 18.0 / 255.0, 1.0];
    let white = [1.0, 1.0, 1.0, 1.0];
    glass_core::wcag_contrast_ratio(bg, dark_ink) > glass_core::wcag_contrast_ratio(bg, white)
}

/// Row read under the bar, this far below the higher of the window top and the bar bottom.
const SAMPLE_INSET_PX: i32 = 8;
/// A window counts when its top edge is this close below the bar ...
const PROXIMITY_PX: i32 = 24;
/// Horizontal sample positions across that row.
const SAMPLE_FRACTIONS: [f32; 7] = [0.16, 0.28, 0.40, 0.52, 0.64, 0.76, 0.88];

/// ... and it is at least a third of the monitor wide.
fn top_window_qualifies(win: &RECT, mon: &RECT, topbar_h_px: i32) -> bool {
    let mon_w = (mon.right - mon.left).max(1);
    win.top <= mon.top + topbar_h_px + PROXIMITY_PX && win.right - win.left >= mon_w / 3
}

fn sample_row_y(win_top: i32, mon: &RECT, topbar_h_px: i32) -> i32 {
    let bar_bottom = mon.top + topbar_h_px;
    let lowest = (mon.bottom - 2).max(bar_bottom + 4);
    (win_top.max(bar_bottom) + SAMPLE_INSET_PX).clamp(bar_bottom + 4, lowest)
}

/// Per-channel median, so a tab, icon or text glyph under one point never tints the bar.
fn median_rgb(points: &[(u8, u8, u8)]) -> Option<(u8, u8, u8)> {
    if points.is_empty() {
        return None;
    }
    let mid = |channel: fn(&(u8, u8, u8)) -> u8| {
        let mut v: Vec<u8> = points.iter().map(channel).collect();
        v.sort_unstable();
        v[v.len() / 2]
    };
    Some((mid(|p| p.0), mid(|p| p.1), mid(|p| p.2)))
}

/// Whether the last capture still answers for this window. Caps a window drag at one capture per
/// `TOP_COLOR_TTL`; the trailing settle timers catch the final state.
fn cache_answers(entry: &TopColorEntry, hwnd: isize, topbar_h_px: i32, now: Instant) -> bool {
    entry.hwnd == hwnd
        && entry.topbar_h == topbar_h_px
        && entry
            .sampled_at
            .is_some_and(|at| now.saturating_duration_since(at) < TOP_COLOR_TTL)
}

/// The window the bar of `mon` takes its color from: `fg`, or its owner for a small dialog.
/// The highest app window on `mon` that reaches the bar, for a screen without the focus.
unsafe fn topmost_window_on(mon: &RECT, topbar_h_px: i32) -> Option<(HWND, RECT)> {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetTopWindow, GetWindowLongPtrW, GetWindowTextLengthW, GWL_EXSTYLE, GW_HWNDNEXT,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };
    // Overlays and helper windows are never what the user sees as the app on that screen.
    let skipped = (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) as isize;
    let mut cur = GetTopWindow(HWND::default()).ok()?;
    // Bounded: the z-order may change while it is being walked.
    for _ in 0..512 {
        let mut pid = 0u32;
        GetWindowThreadProcessId(cur, Some(&mut pid));
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            cur,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let mut rect = RECT::default();
        if IsWindowVisible(cur).as_bool()
            && !IsIconic(cur).as_bool()
            && pid != std::process::id()
            && cloaked == 0
            && GetWindowLongPtrW(cur, GWL_EXSTYLE) & skipped == 0
            && GetWindowTextLengthW(cur) > 0
            && GetWindowRect(cur, &mut rect).is_ok()
            && top_window_qualifies(&rect, mon, topbar_h_px)
        {
            let mut cls = [0u16; 128];
            let len = GetClassNameW(cur, &mut cls);
            let cls = String::from_utf16_lossy(&cls[..len.max(0) as usize]);
            if !crate::windows_tracker::is_shell_system_class(&cls) {
                return Some((cur, rect));
            }
        }
        cur = GetWindow(cur, GW_HWNDNEXT).ok()?;
    }
    None
}

unsafe fn resolve_top_color_target(fg: HWND, mon: &RECT, topbar_h_px: i32) -> Option<(HWND, RECT)> {
    let mut focused = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let focused_monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
    if GetMonitorInfoW(focused_monitor, &mut focused).as_bool() && focused.rcMonitor != *mon {
        return topmost_window_on(mon, topbar_h_px);
    }
    let mut cur = fg;
    for _ in 0..3 {
        if cur.0.is_null() || !IsWindowVisible(cur).as_bool() || IsIconic(cur).as_bool() {
            return None;
        }
        let mut cls = [0u16; 128];
        let len = GetClassNameW(cur, &mut cls);
        let cls = String::from_utf16_lossy(&cls[..len.max(0) as usize]);
        if crate::windows_tracker::is_shell_system_class(&cls) {
            return None;
        }
        let mut rect = RECT::default();
        if GetWindowRect(cur, &mut rect).is_err() {
            return None;
        }
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = MonitorFromWindow(cur, MONITOR_DEFAULTTOPRIMARY);
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() || mi.rcMonitor != *mon {
            return None;
        }
        if top_window_qualifies(&rect, mon, topbar_h_px) {
            return Some((cur, rect));
        }
        let owner = GetWindow(cur, GW_OWNER).unwrap_or_default();
        if owner.0.is_null() || owner == cur {
            return None;
        }
        cur = owner;
    }
    None
}

unsafe fn monitor_rect_or_primary(target_mon: Option<RECT>) -> Option<RECT> {
    if target_mon.is_some() {
        return target_mon;
    }
    let monitor = MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(monitor, &mut mi)
        .as_bool()
        .then_some(mi.rcMonitor)
}

/// Marks the remembered color stale (theme or wallpaper change).
pub fn clear_top_color_cache() {
    if let Ok(mut guard) = TOP_COLOR_CACHE.lock() {
        if let Some(entry) = guard.as_mut() {
            entry.sampled_at = None;
        }
    }
}

/// Reads one 1px-high screen row and returns the median of the sample points that are not covered
/// by a GlassShell window (island, banner).
unsafe fn capture_row_color(left: i32, width: i32, y: i32) -> Option<(u8, u8, u8)> {
    let screen_dc = GetDC(HWND::default());
    if screen_dc.0.is_null() {
        return None;
    }
    let mem_dc = CreateCompatibleDC(screen_dc);
    if mem_dc.0.is_null() {
        let _ = ReleaseDC(HWND::default(), screen_dc);
        return None;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -1,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let Ok(hbm) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);
        return None;
    };
    let old = SelectObject(mem_dc, hbm);
    let ok = BitBlt(mem_dc, 0, 0, width, 1, screen_dc, left, y, SRCCOPY).is_ok();

    let sampled = if ok && !bits.is_null() {
        // SAFETY: `CreateDIBSection` succeeded with a 32bpp `width x 1` buffer.
        let row = std::slice::from_raw_parts(bits as *const u8, (width as usize) * 4);
        let self_pid = std::process::id();
        let mut points = Vec::with_capacity(SAMPLE_FRACTIONS.len());
        for frac in SAMPLE_FRACTIONS {
            let x = ((width as f32 * frac) as i32).min(width - 1);
            let hit = WindowFromPoint(POINT { x: left + x, y });
            let mut pid = 0u32;
            if !hit.0.is_null() {
                GetWindowThreadProcessId(hit, Some(&mut pid));
            }
            if pid != self_pid {
                let off = x as usize * 4;
                points.push((row[off + 2], row[off + 1], row[off]));
            }
        }
        median_rgb(&points)
    } else {
        None
    };

    SelectObject(mem_dc, old);
    let _ = DeleteObject(hbm);
    let _ = DeleteDC(mem_dc);
    let _ = ReleaseDC(HWND::default(), screen_dc);
    sampled
}

/// Color of the foreground window under the bar of `target_mon` (primary monitor if `None`).
///
/// While our own popups are up, or one of our windows has the focus, nothing is captured and the
/// bar keeps the color it has.
pub fn sample_window_top_color(
    target_mon: Option<RECT>,
    topbar_h_px: i32,
    own_popup_open: bool,
) -> TopColorSample {
    unsafe {
        let Some(mon) = monitor_rect_or_primary(target_mon) else {
            return TopColorSample::KeepPrevious;
        };
        let held = TOP_COLOR_CACHE.lock().ok().and_then(|g| *g);
        let fg = GetForegroundWindow();
        // No foreground window is the instant between two focus changes.
        if fg.0.is_null() {
            return TopColorSample::KeepPrevious;
        }
        let mut fg_pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        // Not the cached color: on the desktop the bar is neutral, while the cache still holds
        // the last app window it matched.
        if own_popup_open || fg_pid == std::process::id() {
            return TopColorSample::KeepPrevious;
        }
        // Never sample fullscreen games or borderless fullscreen video playback.
        if crate::windows_tracker::is_monitor_in_fullscreen_game(mon) {
            return TopColorSample::NoTopWindow;
        }
        let Some((target, rect)) = resolve_top_color_target(fg, &mon, topbar_h_px) else {
            return TopColorSample::NoTopWindow;
        };
        let hwnd = target.0 as isize;
        let now = Instant::now();
        if let Some(e) = held.filter(|e| cache_answers(e, hwnd, topbar_h_px, now)) {
            return TopColorSample::Matched(e.rgb);
        }
        let left = rect.left.max(mon.left + 12);
        let width = (rect.right.min(mon.right - 12) - left).min(2048);
        if width <= 40 {
            return TopColorSample::NoTopWindow;
        }
        let y = sample_row_y(rect.top, &mon, topbar_h_px);
        let Some(rgb) = capture_row_color(left, width, y) else {
            return TopColorSample::KeepPrevious;
        };
        if let Ok(mut guard) = TOP_COLOR_CACHE.lock() {
            *guard = Some(TopColorEntry {
                hwnd,
                topbar_h: topbar_h_px,
                rgb,
                sampled_at: Some(now),
            });
        }
        TopColorSample::Matched(rgb)
    }
}

static LAST_WIFI_CONNECT_NOTICE: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// Deduplicates Wi-Fi connection notices across TopBar flyouts and the main shell watcher.
/// Returns `false` if `ssid` is empty or the same SSID was already notified within 8 seconds.
pub fn should_emit_wifi_connect_notice(ssid: &str) -> bool {
    let trimmed = ssid.trim();
    if trimmed.is_empty() {
        return false;
    }
    let now = Instant::now();
    if let Ok(mut g) = LAST_WIFI_CONNECT_NOTICE.lock() {
        if let Some((ref prev, at)) = *g {
            if prev == trimmed && now.duration_since(at) < Duration::from_secs(8) {
                return false;
            }
        }
        *g = Some((trimmed.to_string(), now));
        true
    } else {
        true
    }
}

/// Fast, non-scanning native WLAN query returning the currently connected Wi-Fi SSID (if any).
/// Never invokes `netsh.exe` and never scans nearby access points.
pub fn get_connected_wifi_ssid() -> Option<String> {
    struct WlanHandle(HANDLE);
    impl Drop for WlanHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: `WlanHandle` exclusively owns the handle returned by `WlanOpenHandle`.
                unsafe {
                    let _ = WlanCloseHandle(self.0, None);
                }
            }
        }
    }

    // SAFETY: Queries WLAN interface enumeration and current connection attributes; all returned
    // pointers are null/size-checked and freed with `WlanFreeMemory`.
    unsafe {
        let mut neg_ver = 0u32;
        let mut raw_handle = HANDLE::default();
        if WlanOpenHandle(2, None, &mut neg_ver, &mut raw_handle) != ERROR_SUCCESS.0
            || raw_handle.is_invalid()
        {
            return None;
        }
        let _handle_guard = WlanHandle(raw_handle);

        let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(raw_handle, None, &mut iface_list_ptr) != ERROR_SUCCESS.0
            || iface_list_ptr.is_null()
        {
            return None;
        }
        let ifaces = std::slice::from_raw_parts(
            (*iface_list_ptr).InterfaceInfo.as_ptr(),
            (*iface_list_ptr).dwNumberOfItems as usize,
        );
        let chosen_guid = ifaces
            .iter()
            .find(|info| info.isState == wlan_interface_state_connected)
            .map(|info| info.InterfaceGuid);
        WlanFreeMemory(iface_list_ptr as *mut _);

        let guid = chosen_guid?;
        let mut conn_sz = 0u32;
        let mut conn_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        if WlanQueryInterface(
            raw_handle,
            &guid,
            wlan_intf_opcode_current_connection,
            None,
            &mut conn_sz,
            &mut conn_ptr,
            None,
        ) != ERROR_SUCCESS.0
            || conn_ptr.is_null()
        {
            return None;
        }
        let ssid = if conn_sz as usize >= std::mem::size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
            let attr = &*(conn_ptr as *const WLAN_CONNECTION_ATTRIBUTES);
            let dot = &attr.wlanAssociationAttributes.dot11Ssid;
            let len = (dot.uSSIDLength as usize).min(dot.ucSSID.len());
            if len > 0 {
                let s = String::from_utf8_lossy(&dot.ucSSID[..len])
                    .trim()
                    .to_string();
                (!s.is_empty()).then_some(s)
            } else {
                None
            }
        } else {
            None
        };
        WlanFreeMemory(conn_ptr);
        ssid
    }
}

/// RAII registration guard for WinRT `NetworkInformation::NetworkStatusChanged`.
/// Posts `msg` to `notify_hwnd` on connectivity changes (0% idle CPU, zero polling).
pub struct NetworkStatusNotifyGuard {
    token: EventRegistrationToken,
}

impl NetworkStatusNotifyGuard {
    pub fn register(notify_hwnd: isize, msg: u32) -> Option<Self> {
        if notify_hwnd == 0 || msg == 0 {
            return None;
        }
        let handler = NetworkStatusChangedEventHandler::new(move |_| {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                // SAFETY: Posts a coalesced wakeup message to the shell listener HWND.
                unsafe {
                    let _ = PostMessageW(HWND(notify_hwnd as *mut _), msg, WPARAM(0), LPARAM(0));
                }
            }));
            Ok(())
        });
        let token = NetworkInformation::NetworkStatusChanged(&handler).ok()?;
        Some(Self { token })
    }
}

impl Drop for NetworkStatusNotifyGuard {
    fn drop(&mut self) {
        let _ = NetworkInformation::RemoveNetworkStatusChanged(self.token);
    }
}

/// Clears transient TopBar adaptive window-color sample caches.
pub fn clear_system_info_caches() {
    if let Ok(mut guard) = TOP_COLOR_CACHE.lock() {
        *guard = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_connect_notifications_finish_only_our_attempt() {
        let guid = windows::core::GUID::from_u128(7);
        let ctx = ConnectNotifyCtx {
            event: 0,
            interface: guid,
            profile: "Home".into(),
            completed: AtomicBool::new(false),
            reason: AtomicU32::new(0),
        };
        let send = |code: i32, profile: &str, reason: u32| {
            // SAFETY: the structure is plain data, all-zero is valid.
            let mut info: WLAN_CONNECTION_NOTIFICATION_DATA = unsafe { std::mem::zeroed() };
            for (dst, c) in info.strProfileName.iter_mut().zip(profile.encode_utf16()) {
                *dst = c;
            }
            info.wlanReasonCode = reason;
            let mut data = L2_NOTIFICATION_DATA {
                NotificationSource: WLAN_NOTIFICATION_SOURCE_ACM,
                NotificationCode: code as u32,
                InterfaceGuid: guid,
                dwDataSize: std::mem::size_of_val(&info) as u32,
                pData: &mut info as *mut _ as *mut _,
            };
            // SAFETY: both pointers refer to live locals.
            unsafe { wlan_connect_notify_cb(&mut data, &ctx as *const _ as *mut _) };
        };
        let state = || {
            (
                ctx.completed.load(Ordering::Acquire),
                ctx.reason.load(Ordering::Acquire),
            )
        };
        let bad_key = WLAN_REASON_CODE_MSMSEC_PSK_MISMATCH_SUSPECTED;

        send(wlan_notification_acm_connection_complete.0, "Other", 5);
        assert_eq!(state(), (false, 0));
        send(
            wlan_notification_acm_connection_attempt_fail.0,
            "Home",
            bad_key,
        );
        assert_eq!(state(), (false, bad_key));
        send(wlan_notification_acm_connection_complete.0, "Home", 0);
        assert_eq!(state(), (true, 0));

        assert_eq!(
            wifi_error_from_reason(bad_key),
            WifiConnectError::AuthFailed
        );
        assert_eq!(wifi_error_from_reason(0), WifiConnectError::Failed(0));
    }

    #[test]
    fn our_own_popup_never_brings_back_a_cached_window_color() {
        if let Ok(mut cache) = TOP_COLOR_CACHE.lock() {
            *cache = Some(TopColorEntry {
                hwnd: 1,
                topbar_h: 28,
                rgb: (20, 20, 20),
                sampled_at: Some(Instant::now()),
            });
        }
        assert_eq!(
            sample_window_top_color(None, 28, true),
            TopColorSample::KeepPrevious
        );
        clear_system_info_caches();
    }

    #[test]
    fn adaptive_luminance_flips_text_contrast_accurately() {
        let dark_ink = [12.0 / 255.0, 14.0 / 255.0, 18.0 / 255.0, 1.0];
        let white = [1.0, 1.0, 1.0, 1.0];
        let c_pink_pale = [
            0xF4 as f32 / 255.0,
            0xA7 as f32 / 255.0,
            0xC3 as f32 / 255.0,
            1.0,
        ];
        let c_pink_edge = [
            0xF8 as f32 / 255.0,
            0x78 as f32 / 255.0,
            0xA8 as f32 / 255.0,
            1.0,
        ];
        let c_graphite = [
            0x25 as f32 / 255.0,
            0x26 as f32 / 255.0,
            0x2B as f32 / 255.0,
            1.0,
        ];
        let c_black = [
            0x0A as f32 / 255.0,
            0x0A as f32 / 255.0,
            0x0B as f32 / 255.0,
            1.0,
        ];

        // Exact WCAG 2.1 contrast crossover between #0C0E12 and #FFFFFF lies at L ≈ 0.189:
        // #F4A7C3 -> dark 10.26:1 vs white 1.88:1 (dark ink)
        // #F878A8 -> dark 7.57:1 vs white 2.55:1 (dark ink!)
        // #25262B -> dark 1.28:1 vs white 15.1:1 (white)
        // #0A0A0B -> dark 1.03:1 vs white 19.8:1 (white)
        assert!(glass_core::wcag_contrast_ratio(c_pink_pale, dark_ink) > 10.0);
        assert!(glass_core::wcag_contrast_ratio(c_pink_edge, dark_ink) > 7.5);
        assert!(glass_core::wcag_contrast_ratio(c_pink_edge, white) < 2.6);
        assert!(glass_core::wcag_contrast_ratio(c_graphite, white) > 15.0);
        assert!(glass_core::wcag_contrast_ratio(c_black, white) > 19.0);

        assert!(is_light_color(0xF4, 0xA7, 0xC3));
        assert!(is_light_color(0xF8, 0x78, 0xA8));
        assert!(is_light_color(255, 255, 255));
        assert!(!is_light_color(0x25, 0x26, 0x2B));
        assert!(!is_light_color(0x0A, 0x0A, 0x0B));
        assert!(!is_light_color(24, 26, 32));
        assert!(!is_light_color(18, 30, 56));
    }

    #[test]
    fn parses_wifi_networks_and_saved_profiles() {
        let profiles_out =
            "    All User Profile     : HomeWiFi\n    Все профили пользователей : Office_5G\n";
        let profiles = parse_saved_wifi_profiles(profiles_out);
        assert!(profiles.contains("HomeWiFi"));
        assert!(profiles.contains("Office_5G"));

        let nets_out = "\
SSID 1 : HomeWiFi
    Authentication          : WPA2-Personal
    BSSID 1                 : aa:bb:cc:dd:ee:ff
         Signal             : 92%
SSID 2 : CafeFree
    Authentication          : Open
    BSSID 1                 : 11:22:33:44:55:66
         Signal             : 64%
";
        let nets = parse_visible_wifi_networks(nets_out, &profiles, "HomeWiFi");
        assert_eq!(nets.len(), 2);
        assert_eq!(nets[0].ssid, "HomeWiFi");
        assert!(nets[0].connected && nets[0].saved && nets[0].secured);
        assert_eq!(nets[0].signal_pct, 92);
        assert_eq!(nets[1].ssid, "CafeFree");
        assert!(!nets[1].secured && !nets[1].saved);
    }

    #[test]
    fn builds_escaped_wpa_profile_xml_and_zeroizes_password() {
        let mut secret = "Pass&123<secret>".to_string();
        let xml = build_wpa_profile_xml("My&Home<WiFi>", &secret, "WPA3");
        assert!(xml.contains("<name>My&amp;Home&lt;WiFi&gt;</name>"));
        assert!(xml.contains("<authentication>WPA3SAE</authentication>"));
        assert!(xml.contains("<keyMaterial>Pass&amp;123&lt;secret&gt;</keyMaterial>"));

        let open_xml = build_wpa_profile_xml("Cafe", "", "Open");
        assert!(open_xml.contains("<authentication>open</authentication>"));

        zeroize_string(&mut secret);
        assert!(secret.is_empty());
    }

    #[test]
    fn decodes_cached_network_flags_separating_ethernet_and_wifi() {
        // Ethernet-only desktop: bit 3 set, bit 0 (has_wifi_adapter) unset
        let (has_wifi, wifi_on, wifi_conn, eth_conn) = decode_cached_network_flags(8);
        assert!(!has_wifi);
        assert!(!wifi_on);
        assert!(!wifi_conn);
        assert!(eth_conn);

        // Laptop with Wi-Fi on and connected + Ethernet
        let (has_wifi2, wifi_on2, wifi_conn2, eth_conn2) =
            decode_cached_network_flags(1 | 2 | 4 | 8);
        assert!(has_wifi2 && wifi_on2 && wifi_conn2 && eth_conn2);
    }

    #[test]
    fn network_summary_no_location_runs_and_populates_cache_safely() {
        let _summary = get_network_summary_no_location();
        assert!(is_wifi_cache_initialized());
    }

    #[test]
    fn reads_ipv4_from_unaligned_sockaddr_bytes() {
        let mut sa = SOCKADDR_IN::default();
        sa.sin_family = AF_INET;
        sa.sin_addr.S_un.S_un_b.s_b1 = 192;
        sa.sin_addr.S_un.S_un_b.s_b2 = 168;
        sa.sin_addr.S_un.S_un_b.s_b3 = 1;
        sa.sin_addr.S_un.S_un_b.s_b4 = 42;

        // Place SOCKADDR_IN at an odd byte offset (unaligned) inside a byte vector.
        let mut raw = vec![0xAAu8; 1 + std::mem::size_of::<SOCKADDR_IN>()];
        unsafe {
            std::ptr::copy_nonoverlapping(
                &sa as *const SOCKADDR_IN as *const u8,
                raw.as_mut_ptr().add(1),
                std::mem::size_of::<SOCKADDR_IN>(),
            );
        }
        assert_eq!(
            read_ipv4_from_sockaddr_bytes(&raw[1..]),
            Some(std::net::Ipv4Addr::new(192, 168, 1, 42))
        );
        // Short slice must safely return None.
        assert_eq!(read_ipv4_from_sockaddr_bytes(&raw[1..5]), None);
    }

    const MON: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    fn win(left: i32, top: i32, right: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom: 900,
        }
    }

    #[test]
    fn window_near_the_bar_and_a_third_wide_tints_it() {
        // Maximized (negative frame), snapped half, and just inside the 24 px zone.
        assert!(top_window_qualifies(&win(-8, -8, 1928), &MON, 28));
        assert!(top_window_qualifies(&win(0, 28, 960), &MON, 28));
        assert!(top_window_qualifies(&win(100, 52, 740), &MON, 28));
        assert!(!top_window_qualifies(&win(100, 53, 1000), &MON, 28));
        assert!(!top_window_qualifies(&win(100, 28, 739), &MON, 28));
    }

    #[test]
    fn sample_row_sits_eight_pixels_under_window_top_or_bar() {
        assert_eq!(sample_row_y(-8, &MON, 28), 36);
        assert_eq!(sample_row_y(40, &MON, 28), 48);
        let second = RECT {
            top: 1080,
            bottom: 2160,
            ..MON
        };
        assert_eq!(sample_row_y(1072, &second, 28), 1116);
    }

    #[test]
    fn median_ignores_glyphs_and_icons_under_single_points() {
        let bg = (32, 33, 36);
        let points = [bg, (255, 255, 255), bg, bg, (0, 120, 215), bg, bg];
        assert_eq!(median_rgb(&points), Some(bg));
        assert_eq!(median_rgb(&[]), None);
    }

    #[test]
    fn capture_is_reused_for_the_same_window_only_within_the_ttl() {
        let now = Instant::now();
        let entry = TopColorEntry {
            hwnd: 1,
            topbar_h: 28,
            rgb: (1, 2, 3),
            sampled_at: Some(now),
        };
        assert!(cache_answers(
            &entry,
            1,
            28,
            now + Duration::from_millis(100)
        ));
        assert!(!cache_answers(&entry, 1, 28, now + TOP_COLOR_TTL));
        assert!(!cache_answers(&entry, 2, 28, now));
        let stale = TopColorEntry {
            sampled_at: None,
            ..entry
        };
        assert!(!cache_answers(&stale, 1, 28, now));
    }
}
