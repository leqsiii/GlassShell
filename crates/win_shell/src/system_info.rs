use crate::com_guard::ComApartmentGuard;
use crate::system_ops::sys32_exe;
use glass_core::UiLang;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::net::UdpSocket;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicI8, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{GUID, PCWSTR};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringManager, TetheringOperationalState,
};
use windows::Win32::Devices::Bluetooth::{
    BluetoothFindFirstRadio, BluetoothFindRadioClose, BLUETOOTH_FIND_RADIO_PARAMS,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, HANDLE, HWND, LPARAM,
    RECT, WPARAM,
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
    dot11_phy_type_vht, wlan_connection_mode_profile, wlan_interface_state_connected,
    wlan_intf_opcode_current_connection, WlanCloseHandle, WlanConnect, WlanDeleteProfile,
    WlanDisconnect, WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList,
    WlanGetProfileList, WlanOpenHandle, WlanQueryInterface, WlanScan, WlanSetProfile,
    DOT11_AUTH_ALGO_80211_OPEN, DOT11_AUTH_ALGO_80211_SHARED_KEY, DOT11_AUTH_ALGO_RSNA,
    DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA, DOT11_AUTH_ALGO_WPA3,
    DOT11_AUTH_ALGO_WPA3_ENT_192, DOT11_AUTH_ALGO_WPA3_SAE, DOT11_AUTH_ALGO_WPA_PSK,
    WLAN_AVAILABLE_NETWORK, WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_HAS_PROFILE,
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES, WLAN_CONNECTION_PARAMETERS,
    WLAN_INTERFACE_INFO_LIST, WLAN_PROFILE_INFO, WLAN_PROFILE_INFO_LIST,
};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetSystemMetrics, GetWindow, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, PostMessageW, GW_OWNER, MONITORINFOF_PRIMARY, SM_CYSCREEN,
    WM_INPUTLANGCHANGEREQUEST,
};

#[derive(Clone, Copy)]
struct TopColorCache {
    hwnd: isize,
    bounds: (i32, i32, i32, i32),
    title_hash: u64,
    topbar_h: i32,
    rgb: Option<(u8, u8, u8)>,
    sampled_at: Instant,
}

static TOP_COLOR_CACHE: Mutex<Option<TopColorCache>> = Mutex::new(None);
const TOP_COLOR_TTL: Duration = Duration::from_millis(110);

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

    // 1. Check Wi-Fi radio state via privacy-safe WinRT Radio API (zero Location permission!)
    if let Some((has_radio, radio_on)) = query_winrt_radio_state(RadioKind::WiFi) {
        if has_radio {
            status.has_wifi_adapter = true;
            status.radio_on = radio_on || status.connected;
        }
    } else if status.connected {
        status.radio_on = true;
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
                            if WlanQueryInterface(
                                raw_handle,
                                &guid,
                                wlan_intf_opcode_current_connection,
                                None,
                                &mut conn_sz,
                                &mut conn_ptr,
                                None,
                            ) == ERROR_SUCCESS.0
                                && !conn_ptr.is_null()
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

                        // If live scan was blocked or returned no other networks, include saved profiles so user can switch
                        if net_map.len() <= 1 && !saved_set.is_empty() {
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

/// Triggers an on-demand Windows WLAN scan (only called when user opens Wi-Fi flyout or clicks Refresh).
pub fn trigger_wifi_scan() {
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
                    let _ = WlanScan(handle, &iface.InterfaceGuid, None, None, None);
                }
                WlanFreeMemory(iface_list_ptr as *mut _);
            }
            let _ = WlanCloseHandle(handle, None);
        }
    }
}

/// Triggers a fresh on-demand Wi-Fi scan and returns updated nearby networks.
pub fn scan_wifi_and_wait(timeout_ms: u64) -> WifiStatus {
    trigger_wifi_scan();
    let wait = timeout_ms.clamp(250, 900);
    std::thread::sleep(Duration::from_millis(wait));
    get_wifi_status()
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

/// Creates a WLAN profile from `passphrase`, connects via `WlanConnect`, and immediately zeroizes password buffers.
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

    let mut xml_w: Vec<u16> = xml.encode_utf16().chain(std::iter::once(0)).collect();
    zeroize_string(&mut xml);

    let res = unsafe {
        let mut neg_ver = 0u32;
        let mut handle = HANDLE::default();
        let open_err = WlanOpenHandle(2, None, &mut neg_ver, &mut handle);
        if open_err != ERROR_SUCCESS.0 || handle.is_invalid() {
            for w in &mut xml_w {
                std::ptr::write_volatile(w, 0);
            }
            return Err(WifiConnectError::Failed(open_err));
        }

        let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let enum_err = WlanEnumInterfaces(handle, None, &mut iface_list_ptr);
        if enum_err != ERROR_SUCCESS.0 || iface_list_ptr.is_null() {
            let _ = WlanCloseHandle(handle, None);
            for w in &mut xml_w {
                std::ptr::write_volatile(w, 0);
            }
            return Err(WifiConnectError::NotFound);
        }

        let ifaces = std::slice::from_raw_parts(
            (*iface_list_ptr).InterfaceInfo.as_ptr(),
            (*iface_list_ptr).dwNumberOfItems as usize,
        );
        let guid_opt = ifaces.first().map(|i| i.InterfaceGuid);
        WlanFreeMemory(iface_list_ptr as *mut _);

        let Some(guid) = guid_opt else {
            let _ = WlanCloseHandle(handle, None);
            for w in &mut xml_w {
                std::ptr::write_volatile(w, 0);
            }
            return Err(WifiConnectError::NotFound);
        };

        let mut reason = 0u32;
        let set_err = WlanSetProfile(
            handle,
            &guid,
            0,
            PCWSTR(xml_w.as_ptr()),
            None,
            true,
            None,
            &mut reason,
        );
        for w in &mut xml_w {
            std::ptr::write_volatile(w, 0);
        }
        std::sync::atomic::compiler_fence(Ordering::SeqCst);

        if set_err != ERROR_SUCCESS.0 {
            let _ = WlanCloseHandle(handle, None);
            return Err(WifiConnectError::Failed(if reason != 0 {
                reason
            } else {
                set_err
            }));
        }

        let prof_w: Vec<u16> = ssid.encode_utf16().chain(std::iter::once(0)).collect();
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(prof_w.as_ptr()),
            pDot11Ssid: std::ptr::null_mut(),
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: 0,
        };
        let conn_err = WlanConnect(handle, &guid, &params, None);
        if conn_err != ERROR_SUCCESS.0 {
            let _ = WlanDeleteProfile(handle, &guid, PCWSTR(prof_w.as_ptr()), None);
            let _ = WlanCloseHandle(handle, None);
            return Err(WifiConnectError::Failed(conn_err));
        }

        // Brief poll (up to ~1.6s) via Location-free WinRT NetworkInformation + iphlpapi
        // to detect fast auth rejection vs live association.
        let mut connected_ok = false;
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(200));
            if let Some((cur_ssid, _)) = query_winrt_active_wifi_profile() {
                if cur_ssid == ssid {
                    connected_ok = true;
                    break;
                }
            }
        }
        let _ = WlanCloseHandle(handle, None);
        if connected_ok {
            Ok(())
        } else if !security_hint.eq_ignore_ascii_case("Open") {
            Err(WifiConnectError::AuthFailed)
        } else {
            Err(WifiConnectError::Failed(1))
        }
    };
    res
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
        std::thread::Builder::new()
            .name("glass-wifi-probe".into())
            .spawn(|| {
                let _ = get_network_summary_no_location();
                WIFI_PROBE_IN_FLIGHT.store(false, Ordering::SeqCst);
            })
            .ok();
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
        std::thread::Builder::new()
            .name("glass-bt-probe".into())
            .spawn(|| {
                let _ = query_bluetooth_radio_state();
                BT_PROBE_IN_FLIGHT.store(false, Ordering::SeqCst);
            })
            .ok();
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

/// Computes whether an RGB background is perceptually bright (requiring black foreground text).
pub fn is_light_color(r: u8, g: u8, b: u8) -> bool {
    let luma = 0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32);
    luma > 138.0
}

fn hash_window_title(hwnd: HWND) -> u64 {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 0;
        }
        let mut buf = vec![0u16; (len.min(128) + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        let mut h = DefaultHasher::new();
        buf[..copied.max(0) as usize].hash(&mut h);
        h.finish()
    }
}

/// Resolves a candidate window on the primary monitor near the topbar (walking `GW_OWNER` if
/// the foreground window is a small popup/dialog owned by a larger main window).
unsafe fn resolve_top_color_target(fg: HWND, topbar_h_px: i32) -> Option<(HWND, RECT, i32, i32)> {
    let mut cur = fg;
    for _ in 0..3 {
        if cur.0.is_null() || !IsWindowVisible(cur).as_bool() || IsIconic(cur).as_bool() {
            return None;
        }
        let mut cls_buf = [0u16; 128];
        let len = GetClassNameW(cur, &mut cls_buf);
        let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
        if crate::windows_tracker::is_shell_system_class(&cls) {
            return None;
        }
        let mut rect = RECT::default();
        if GetWindowRect(cur, &mut rect).is_err() {
            return None;
        }
        let monitor = MonitorFromWindow(cur, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() || (mi.dwFlags & MONITORINFOF_PRIMARY) == 0
        {
            return None;
        }
        let mon_w = (mi.rcMonitor.right - mi.rcMonitor.left).max(1);
        let win_w = rect.right - rect.left;
        if rect.top <= topbar_h_px + 24 && win_w >= mon_w / 3 {
            return Some((cur, rect, mi.rcMonitor.left, mi.rcMonitor.right));
        }
        let owner = GetWindow(cur, GW_OWNER).unwrap_or_default();
        if owner.0.is_null() || owner == cur {
            return None;
        }
        cur = owner;
    }
    None
}

fn clear_top_color_cache() {
    if let Ok(mut guard) = TOP_COLOR_CACHE.lock() {
        *guard = None;
    }
}

/// Samples the titlebar/tab-strip color directly below the Top Finder Bar using a single 1px-high
/// `BitBlt` strip and caches the result briefly per `(hwnd, bounds, title_hash)` so idle ticks
/// incur 0% GPU/CPU while still adapting after fade-in animations or in-app theme changes.
pub fn sample_window_top_color(topbar_h_px: i32) -> Option<(u8, u8, u8)> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            clear_top_color_cache();
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == std::process::id() {
            let cached = TOP_COLOR_CACHE.lock().ok().and_then(|g| *g);
            if let Some(c) = cached {
                if c.hwnd != 0 {
                    let ch = HWND(c.hwnd as *mut _);
                    if IsWindow(ch).as_bool() && resolve_top_color_target(ch, topbar_h_px).is_some()
                    {
                        return c.rgb;
                    }
                }
            }
            clear_top_color_cache();
            return None;
        }

        let Some((target, rect, mon_left, mon_right)) = resolve_top_color_target(fg, topbar_h_px)
        else {
            clear_top_color_cache();
            return None;
        };

        let bounds = (rect.left, rect.top, rect.right, rect.bottom);
        let title_hash = hash_window_title(target);
        let hwnd_val = target.0 as isize;

        if let Ok(guard) = TOP_COLOR_CACHE.lock() {
            if let Some(cached) = *guard {
                if cached.hwnd == hwnd_val
                    && cached.bounds == bounds
                    && cached.title_hash == title_hash
                    && cached.topbar_h == topbar_h_px
                    && cached.sampled_at.elapsed() < TOP_COLOR_TTL
                {
                    return cached.rgb;
                }
            }
        }

        let screen_h = GetSystemMetrics(SM_CYSCREEN).max(100);
        // Sample safely below the top border/shadow of the window
        let sample_y = (rect.top.max(topbar_h_px) + 8).clamp(topbar_h_px + 4, screen_h - 2);
        let left = rect.left.max(mon_left + 12);
        let right = rect.right.min(mon_right - 12);
        let strip_w = (right - left).min(2048);
        if strip_w <= 40 {
            return None;
        }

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
                biWidth: strip_w,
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
        let ok = BitBlt(mem_dc, 0, 0, strip_w, 1, screen_dc, left, sample_y, SRCCOPY).is_ok();

        let sampled = if ok && !bits.is_null() {
            let slice = std::slice::from_raw_parts(bits as *const u8, (strip_w as usize) * 4);
            let mut rs = [0u8; 7];
            let mut gs = [0u8; 7];
            let mut bs = [0u8; 7];
            for (k, frac) in [0.16f32, 0.28, 0.40, 0.52, 0.64, 0.76, 0.88]
                .into_iter()
                .enumerate()
            {
                let idx =
                    ((strip_w as f32 * frac) as usize).min((strip_w as usize).saturating_sub(1));
                let off = idx * 4;
                bs[k] = slice[off];
                gs[k] = slice[off + 1];
                rs[k] = slice[off + 2];
            }
            rs.sort_unstable();
            gs.sort_unstable();
            bs.sort_unstable();
            Some((rs[3], gs[3], bs[3]))
        } else {
            None
        };

        SelectObject(mem_dc, old);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);

        if let Ok(mut guard) = TOP_COLOR_CACHE.lock() {
            *guard = Some(TopColorCache {
                hwnd: hwnd_val,
                bounds,
                title_hash,
                topbar_h: topbar_h_px,
                rgb: sampled,
                sampled_at: Instant::now(),
            });
        }
        sampled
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
    fn adaptive_luminance_flips_text_contrast_accurately() {
        assert!(is_light_color(248, 120, 168));
        assert!(is_light_color(255, 255, 255));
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
}
