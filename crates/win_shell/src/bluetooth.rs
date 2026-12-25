use crate::airpods::{has_single_battery, is_proximity_model, pods_battery};
use crate::system_info::query_bluetooth_radio_state;
use glass_core::{DeviceGlyph, PodsBattery};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Devices::Bluetooth::{
    BluetoothFindDeviceClose, BluetoothFindFirstDevice, BluetoothFindNextDevice,
    BluetoothSetServiceState, BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS,
    BLUETOOTH_SERVICE_DISABLE, BLUETOOTH_SERVICE_ENABLE,
};
use windows::Win32::Foundation::{FreeLibrary, ERROR_SUCCESS, HANDLE};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtDeviceType {
    Headphones,
    Speaker,
    Audio,
    Mouse,
    Keyboard,
    Gamepad,
    Input,
    Phone,
    Computer,
    Other,
}

impl BtDeviceType {
    pub fn short_tag(self) -> &'static str {
        match self {
            Self::Headphones | Self::Speaker | Self::Audio => "AUD",
            Self::Mouse | Self::Keyboard | Self::Gamepad | Self::Input => "HID",
            Self::Phone => "PHN",
            Self::Computer => "PC",
            Self::Other => "BT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtConnectionState {
    Connected,
    Paired,
    Disconnected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtDeviceInfo {
    pub address: u64,
    pub name: String,
    pub device_type: BtDeviceType,
    pub state: BtConnectionState,
    pub battery_pct: Option<u8>,
    pub paired: bool,
    /// Apple / Beats product id, when the device is one.
    pub apple_pid: Option<u16>,
    /// Per-bud and case charge read from the device's own broadcast.
    pub pods: Option<PodsBattery>,
}

impl BtDeviceInfo {
    /// The user's name for the device, or the one Windows reports. `name` stays the Windows one:
    /// icons and audio endpoints are matched by it.
    pub fn display_name(&self) -> String {
        glass_core::device_name_override(self.address).unwrap_or_else(|| self.name.clone())
    }

    /// Which icon stands for this device; Apple / Beats buds are told apart by product id.
    pub fn glyph(&self) -> DeviceGlyph {
        if let Some(pid) = self.apple_pid.filter(|&p| is_proximity_model(p)) {
            return if has_single_battery(pid) {
                DeviceGlyph::Headset
            } else {
                DeviceGlyph::Earbuds
            };
        }
        match self.device_type {
            BtDeviceType::Headphones | BtDeviceType::Audio => {
                if self.name.to_ascii_lowercase().contains("buds") {
                    DeviceGlyph::Earbuds
                } else {
                    DeviceGlyph::Headset
                }
            }
            BtDeviceType::Speaker => DeviceGlyph::Speaker,
            BtDeviceType::Mouse => DeviceGlyph::Mouse,
            BtDeviceType::Keyboard | BtDeviceType::Input => DeviceGlyph::Keyboard,
            BtDeviceType::Gamepad => DeviceGlyph::Gamepad,
            BtDeviceType::Phone => DeviceGlyph::Phone,
            BtDeviceType::Computer => DeviceGlyph::Computer,
            BtDeviceType::Other => DeviceGlyph::Other,
        }
    }

    /// Takes the latest broadcast reading of a connected Apple / Beats device.
    fn refresh_pods(&mut self) {
        let pods = self
            .apple_pid
            .filter(|_| self.state == BtConnectionState::Connected)
            .and_then(pods_battery);
        if let Some(p) = pods {
            self.battery_pct = p.headline_pct().or(self.battery_pct);
        }
        self.pods = pods;
    }
}

/// Product id from a PNP instance id such as `..._VID&0001004C_PID&2024\...`.
fn extract_apple_pid(instance_id: &str) -> Option<u16> {
    let upper = instance_id.to_ascii_uppercase();
    let rest = ["004C_PID&", "05AC_PID&"]
        .iter()
        .find_map(|tag| upper.split_once(tag).map(|(_, r)| r))?;
    u16::from_str_radix(rest.get(..4)?, 16).ok()
}

/// Product ids of connected devices whose battery has to be read over the air.
pub fn connected_pods_product_ids(devices: &[BtDeviceInfo]) -> Vec<u16> {
    devices
        .iter()
        .filter(|d| d.state == BtConnectionState::Connected)
        .filter_map(|d| d.apple_pid)
        .filter(|&id| is_proximity_model(id))
        .collect()
}

/// Folds new broadcast readings into the cached list; `Some` when something changed.
pub fn refresh_cached_pods() -> Option<Vec<BtDeviceInfo>> {
    let mut guard = CACHED_BT_DEVICES.lock().ok()?;
    let devices = guard.as_mut()?;
    let before = devices.clone();
    devices.iter_mut().for_each(BtDeviceInfo::refresh_pods);
    (*devices != before).then(|| devices.clone())
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DevPropKey {
    fmtid: GUID,
    pid: u32,
}

// DEVPKEY_Bluetooth_Battery: {104EA319-6EE2-4701-BD47-8DDBF425BBE5}, pid 2
// Populated natively by Windows Bluetooth GATT Battery Service (0x180F/0x2A19) and HFP drivers.
const DEVPKEY_BLUETOOTH_BATTERY: DevPropKey = DevPropKey {
    fmtid: GUID::from_values(
        0x104EA319,
        0x6EE2,
        0x4701,
        [0xBD, 0x47, 0x8D, 0xDB, 0xF4, 0x25, 0xBB, 0xE5],
    ),
    pid: 2,
};

// DEVPKEY_Device_FriendlyName: {A45C254E-DF1C-4EFD-8020-67D146A850E0}, pid 14
const DEVPKEY_DEVICE_FRIENDLY_NAME: DevPropKey = DevPropKey {
    fmtid: GUID::from_values(
        0xA45C254E,
        0xDF1C,
        0x4EFD,
        [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
    ),
    pid: 14,
};
// DEVPKEY_Device_IsConnected: {83DA6326-97A6-4088-9453-A1923F573B29}, pid 15
const DEVPKEY_DEVICE_IS_CONNECTED: DevPropKey = DevPropKey {
    fmtid: GUID::from_values(
        0x83DA6326,
        0x97A6,
        0x4088,
        [0x94, 0x53, 0xA1, 0x92, 0x3F, 0x57, 0x3B, 0x29],
    ),
    pid: 15,
};

const CR_SUCCESS: u32 = 0;
const CM_GETIDLIST_FILTER_PRESENT: u32 = 0x0000_0100;
const CM_LOCATE_DEVNODE_NORMAL: u32 = 0x0000_0000;
const DEVPROP_TYPE_BYTE: u32 = 0x0000_0003;
const DEVPROP_TYPE_UINT32: u32 = 0x0000_0007;
const DEVPROP_TYPE_BOOLEAN: u32 = 0x0000_0011;
const DEVPROP_TYPE_STRING: u32 = 0x0000_0012;

const AUDIO_SINK_SERVICE_UUID: GUID = GUID::from_values(
    0x0000110B,
    0x0000,
    0x1000,
    [0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB],
);
const HANDSFREE_SERVICE_UUID: GUID = GUID::from_values(
    0x0000111E,
    0x0000,
    0x1000,
    [0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB],
);

static CACHED_BT_DEVICES: Mutex<Option<Vec<BtDeviceInfo>>> = Mutex::new(None);

/// Classifies a Bluetooth Class of Device (CoD) `ulClassofDevice` into a clean UI device type.
pub fn classify_bt_cod(ul_class: u32) -> BtDeviceType {
    let major = (ul_class >> 8) & 0x1F;
    let minor = (ul_class >> 2) & 0x3F;
    match major {
        0x01 => BtDeviceType::Computer,
        0x02 => BtDeviceType::Phone,
        0x04 => match minor {
            0x01 | 0x02 | 0x06 => BtDeviceType::Headphones,
            0x05 | 0x08 | 0x0A => BtDeviceType::Speaker,
            _ => BtDeviceType::Audio,
        },
        0x05 => match minor & 0x30 {
            0x10 => BtDeviceType::Keyboard,
            0x20 => BtDeviceType::Mouse,
            _ => match minor & 0x0F {
                0x01 | 0x02 => BtDeviceType::Gamepad,
                _ => BtDeviceType::Input,
            },
        },
        _ => BtDeviceType::Other,
    }
}

/// Refines a Bluetooth device icon type using friendly name hints (especially for BLE devices whose CoD is 0).
pub fn classify_bt_device_name(base: BtDeviceType, name: &str) -> BtDeviceType {
    if !matches!(
        base,
        BtDeviceType::Other | BtDeviceType::Input | BtDeviceType::Audio
    ) {
        return base;
    }
    let l = name.to_ascii_lowercase();
    if l.contains("mouse") || l.contains("trackpad") || l.contains("mx master") {
        BtDeviceType::Mouse
    } else if l.contains("keyboard") || l.contains("keychron") || l.contains("kbd") {
        BtDeviceType::Keyboard
    } else if l.contains("xbox")
        || l.contains("dualsense")
        || l.contains("dualshock")
        || l.contains("controller")
        || l.contains("gamepad")
        || l.contains("joy-con")
    {
        BtDeviceType::Gamepad
    } else if l.contains("airpod")
        || l.contains("buds")
        || l.contains("headphone")
        || l.contains("headset")
        || l.contains("wh-1000")
        || l.contains("wf-1000")
        || l.contains("bose qc")
        || l.contains("beats")
    {
        BtDeviceType::Headphones
    } else if l.contains("speaker") || l.contains("jbl ") || l.contains("soundlink") {
        BtDeviceType::Speaker
    } else if l.contains("iphone")
        || l.contains("pixel")
        || l.contains("galaxy")
        || l.contains("phone")
    {
        BtDeviceType::Phone
    } else {
        base
    }
}

struct BleDeviceNode {
    address: u64,
    name: String,
    connected: bool,
    battery_pct: Option<u8>,
}

fn parse_bt_mac_u64(mac_hex: &str) -> Option<u64> {
    if mac_hex.len() != 12 {
        return None;
    }
    u64::from_str_radix(mac_hex, 16).ok().filter(|&a| a != 0)
}

/// Formats a 48-bit Bluetooth address (`u64`) as lowercase 12-hex-digit MAC without separators.
pub fn format_bt_mac_hex(addr: u64) -> String {
    format!("{:012x}", addr & 0x0000_FFFF_FFFF_FFFF)
}

/// Extracts a 12-hex Bluetooth MAC address from a Windows PNP device instance ID when present.
pub fn extract_bt_mac_from_instance_id(instance_id: &str) -> Option<String> {
    let upper = instance_id.to_ascii_uppercase();
    if !(upper.starts_with("BTH") || upper.contains("DEV_")) {
        return None;
    }
    for seg in upper.split(['\\', '&', '_']) {
        let hex_only: String = seg.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if hex_only.len() == 12 && !hex_only.chars().all(|c| c == '0') {
            return Some(hex_only.to_ascii_lowercase());
        }
    }
    None
}

type OsBtNodes = (
    HashMap<String, u8>,
    Vec<BleDeviceNode>,
    HashMap<String, u16>,
);

/// Queries OS-reported Bluetooth battery percentages (GATT `0x180F`/`0x2A19` or HFP) AND
/// paired BLE (`BTHLE\DEV_`) devices via `cfgmgr32.dll` (zero new dependencies).
fn query_os_bt_batteries_and_ble() -> OsBtNodes {
    let mut map = HashMap::new();
    let mut apple_pids: HashMap<String, u16> = HashMap::new();
    let mut ble_nodes: Vec<BleDeviceNode> = Vec::new();
    let mut seen_ble: HashSet<String> = HashSet::new();
    unsafe {
        let Ok(hmod) = LoadLibraryExW(w!("cfgmgr32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        else {
            return (map, ble_nodes, apple_pids);
        };
        struct LibGuard(windows::Win32::Foundation::HMODULE);
        impl Drop for LibGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = FreeLibrary(self.0);
                }
            }
        }
        let _guard = LibGuard(hmod);

        type FnGetListSize = unsafe extern "system" fn(*mut u32, PCWSTR, u32) -> u32;
        type FnGetList = unsafe extern "system" fn(PCWSTR, *mut u16, u32, u32) -> u32;
        type FnLocate = unsafe extern "system" fn(*mut u32, PCWSTR, u32) -> u32;
        type FnGetProp = unsafe extern "system" fn(
            u32,
            *const DevPropKey,
            *mut u32,
            *mut u8,
            *mut u32,
            u32,
        ) -> u32;

        let Some(p_size) = GetProcAddress(hmod, windows::core::s!("CM_Get_Device_ID_List_SizeW"))
        else {
            return (map, ble_nodes, apple_pids);
        };
        let Some(p_list) = GetProcAddress(hmod, windows::core::s!("CM_Get_Device_ID_ListW")) else {
            return (map, ble_nodes, apple_pids);
        };
        let Some(p_locate) = GetProcAddress(hmod, windows::core::s!("CM_Locate_DevNodeW")) else {
            return (map, ble_nodes, apple_pids);
        };
        let Some(p_prop) = GetProcAddress(hmod, windows::core::s!("CM_Get_DevNode_PropertyW"))
        else {
            return (map, ble_nodes, apple_pids);
        };

        let get_size: FnGetListSize = std::mem::transmute(p_size);
        let get_list: FnGetList = std::mem::transmute(p_list);
        let locate: FnLocate = std::mem::transmute(p_locate);
        let get_prop: FnGetProp = std::mem::transmute(p_prop);

        let mut list_len = 0u32;
        if get_size(&mut list_len, PCWSTR::null(), CM_GETIDLIST_FILTER_PRESENT) != CR_SUCCESS
            || list_len == 0
            || list_len > 2_000_000
        {
            return (map, ble_nodes, apple_pids);
        }
        let mut buf = vec![0u16; list_len as usize];
        if get_list(
            PCWSTR::null(),
            buf.as_mut_ptr(),
            list_len,
            CM_GETIDLIST_FILTER_PRESENT,
        ) != CR_SUCCESS
        {
            return (map, ble_nodes, apple_pids);
        }

        let mut start = 0usize;
        while start < buf.len() {
            let Some(rel_end) = buf[start..].iter().position(|&c| c == 0) else {
                break;
            };
            if rel_end == 0 {
                break;
            }
            let slice = &buf[start..start + rel_end];
            let id = String::from_utf16_lossy(slice);
            start += rel_end + 1;

            if let Some(mac) = extract_bt_mac_from_instance_id(&id) {
                if let Some(pid) = extract_apple_pid(&id) {
                    apple_pids.insert(mac.clone(), pid);
                }
                let id_w: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
                let mut dev_inst = 0u32;
                if locate(
                    &mut dev_inst,
                    PCWSTR(id_w.as_ptr()),
                    CM_LOCATE_DEVNODE_NORMAL,
                ) == CR_SUCCESS
                {
                    let mut prop_type = 0u32;
                    let mut raw = [0u8; 4];
                    let mut raw_len = raw.len() as u32;
                    let mut dev_bat: Option<u8> = None;
                    if get_prop(
                        dev_inst,
                        &DEVPKEY_BLUETOOTH_BATTERY,
                        &mut prop_type,
                        raw.as_mut_ptr(),
                        &mut raw_len,
                        0,
                    ) == CR_SUCCESS
                    {
                        let pct_opt = if prop_type == DEVPROP_TYPE_BYTE && raw_len >= 1 {
                            Some(raw[0])
                        } else if prop_type == DEVPROP_TYPE_UINT32 && raw_len >= 4 {
                            let val = u32::from_le_bytes(raw);
                            (val <= 100).then_some(val as u8)
                        } else {
                            None
                        };
                        if let Some(pct) = pct_opt {
                            if pct <= 100 {
                                dev_bat = Some(pct);
                                map.entry(mac.clone()).or_insert(pct);
                            }
                        }
                    }

                    // Capture root BLE paired devices (BTHLE\DEV_XXXXXXXXXXXX\...)
                    let id_up = id.to_ascii_uppercase();
                    if id_up.starts_with(r"BTHLE\DEV_") && seen_ble.insert(mac.clone()) {
                        let mut name_buf = [0u16; 128];
                        let mut name_len = (name_buf.len() * 2) as u32;
                        let mut nt = 0u32;
                        let name = if get_prop(
                            dev_inst,
                            &DEVPKEY_DEVICE_FRIENDLY_NAME,
                            &mut nt,
                            name_buf.as_mut_ptr() as *mut u8,
                            &mut name_len,
                            0,
                        ) == CR_SUCCESS
                            && nt == DEVPROP_TYPE_STRING
                            && name_len >= 2
                        {
                            let u16_len = (name_len as usize / 2).min(name_buf.len());
                            let end = name_buf[..u16_len]
                                .iter()
                                .position(|&c| c == 0)
                                .unwrap_or(u16_len);
                            String::from_utf16_lossy(&name_buf[..end])
                                .trim()
                                .to_string()
                        } else {
                            String::new()
                        };
                        if !name.is_empty() {
                            let mut conn_raw = [0u8; 4];
                            let mut conn_len = 1u32;
                            let mut ct = 0u32;
                            let connected = get_prop(
                                dev_inst,
                                &DEVPKEY_DEVICE_IS_CONNECTED,
                                &mut ct,
                                conn_raw.as_mut_ptr(),
                                &mut conn_len,
                                0,
                            ) == CR_SUCCESS
                                && ct == DEVPROP_TYPE_BOOLEAN
                                && conn_raw[0] != 0;
                            if let Some(address) = parse_bt_mac_u64(&mac) {
                                ble_nodes.push(BleDeviceNode {
                                    address,
                                    name,
                                    connected,
                                    battery_pct: dev_bat,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    (map, ble_nodes, apple_pids)
}

/// Enumerates paired Classic + BLE Bluetooth devices and optionally performs an on-demand
/// nearby discovery inquiry (`fReturnUnknown: true`), honoring `cancel` between passes.
pub fn list_bluetooth_devices_cancelable(
    allow_inquiry: bool,
    cancel: &AtomicBool,
) -> Vec<BtDeviceInfo> {
    let (_avail, radio_on) = query_bluetooth_radio_state();
    if !radio_on {
        update_bt_devices_cache(Vec::new());
        return Vec::new();
    }

    let (bat_map, ble_nodes, apple_pids) = query_os_bt_batteries_and_ble();
    let mut devices: Vec<BtDeviceInfo> = Vec::new();
    let mut seen_macs: HashSet<String> = HashSet::new();

    // Pass 1: Fast paired Classic devices (< 20 ms)
    unsafe {
        let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
            fReturnAuthenticated: true.into(),
            fReturnRemembered: true.into(),
            fReturnUnknown: false.into(),
            fReturnConnected: true.into(),
            fIssueInquiry: false.into(),
            cTimeoutMultiplier: 0,
            hRadio: HANDLE::default(),
        };
        let mut info = BLUETOOTH_DEVICE_INFO {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        if let Ok(h_find) = BluetoothFindFirstDevice(&params, &mut info) {
            loop {
                let name_len = info
                    .szName
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szName.len());
                let name = String::from_utf16_lossy(&info.szName[..name_len])
                    .trim()
                    .to_string();
                let addr = info.Address.Anonymous.ullLong;
                if !name.is_empty() && addr != 0 {
                    let mac_hex = format_bt_mac_hex(addr);
                    if seen_macs.insert(mac_hex.clone()) {
                        let connected = info.fConnected.as_bool();
                        let state = if connected {
                            BtConnectionState::Connected
                        } else {
                            BtConnectionState::Paired
                        };
                        let battery_pct = if connected {
                            bat_map.get(&mac_hex).copied()
                        } else {
                            None
                        };
                        let dev_type =
                            classify_bt_device_name(classify_bt_cod(info.ulClassofDevice), &name);
                        devices.push(BtDeviceInfo {
                            address: addr,
                            name,
                            device_type: dev_type,
                            state,
                            battery_pct,
                            paired: true,
                            apple_pid: None,
                            pods: None,
                        });
                    }
                }

                info = BLUETOOTH_DEVICE_INFO {
                    dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                    ..Default::default()
                };
                if BluetoothFindNextDevice(h_find, &mut info).is_err() {
                    break;
                }
            }
            let _ = BluetoothFindDeviceClose(h_find);
        }
    }

    // Merge paired BLE devices (mice, keyboards, LE Audio earbuds, controllers)
    for ble in ble_nodes {
        let mac_hex = format_bt_mac_hex(ble.address);
        if seen_macs.insert(mac_hex.clone()) {
            let battery_pct = if ble.connected {
                ble.battery_pct.or_else(|| bat_map.get(&mac_hex).copied())
            } else {
                None
            };
            let dev_type = classify_bt_device_name(BtDeviceType::Other, &ble.name);
            devices.push(BtDeviceInfo {
                address: ble.address,
                name: ble.name,
                device_type: dev_type,
                state: if ble.connected {
                    BtConnectionState::Connected
                } else {
                    BtConnectionState::Paired
                },
                battery_pct,
                paired: true,
                apple_pid: None,
                pods: None,
            });
        }
    }

    // Pass 2: On-demand nearby unpaired inquiry ONLY when requested and not canceled!
    if allow_inquiry && !cancel.load(Ordering::Acquire) {
        unsafe {
            let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
                fReturnAuthenticated: false.into(),
                fReturnRemembered: false.into(),
                fReturnUnknown: true.into(),
                fReturnConnected: false.into(),
                fIssueInquiry: true.into(),
                cTimeoutMultiplier: 2,
                hRadio: HANDLE::default(),
            };
            let mut info = BLUETOOTH_DEVICE_INFO {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                ..Default::default()
            };
            if let Ok(h_find) = BluetoothFindFirstDevice(&params, &mut info) {
                loop {
                    if cancel.load(Ordering::Acquire) {
                        break;
                    }
                    let name_len = info
                        .szName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(info.szName.len());
                    let name = String::from_utf16_lossy(&info.szName[..name_len])
                        .trim()
                        .to_string();
                    let addr = info.Address.Anonymous.ullLong;
                    if !name.is_empty() && addr != 0 {
                        let mac_hex = format_bt_mac_hex(addr);
                        if seen_macs.insert(mac_hex) {
                            let dev_type = classify_bt_device_name(
                                classify_bt_cod(info.ulClassofDevice),
                                &name,
                            );
                            devices.push(BtDeviceInfo {
                                address: addr,
                                name,
                                device_type: dev_type,
                                state: BtConnectionState::Disconnected,
                                battery_pct: None,
                                paired: false,
                                apple_pid: None,
                                pods: None,
                            });
                        }
                    }

                    info = BLUETOOTH_DEVICE_INFO {
                        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                        ..Default::default()
                    };
                    if BluetoothFindNextDevice(h_find, &mut info).is_err() {
                        break;
                    }
                }
                let _ = BluetoothFindDeviceClose(h_find);
            }
        }
    }

    for d in &mut devices {
        d.apple_pid = apple_pids.get(&format_bt_mac_hex(d.address)).copied();
        d.refresh_pods();
    }

    devices.sort_by(|a, b| {
        let rank = |d: &BtDeviceInfo| match (d.paired, d.state) {
            (true, BtConnectionState::Connected) => 0u8,
            (true, BtConnectionState::Paired) => 1u8,
            (true, BtConnectionState::Disconnected) => 2u8,
            (false, _) => 3u8,
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    update_bt_devices_cache(devices.clone());
    devices
}

/// Enumerates paired / remembered / connected Windows Bluetooth devices natively via Win32 Bluetooth APIs.
/// Battery percentages are attached strictly from live OS GATT/HFP properties when connected.
pub fn list_bluetooth_devices(allow_inquiry: bool) -> Vec<BtDeviceInfo> {
    let cancel = AtomicBool::new(false);
    list_bluetooth_devices_cancelable(allow_inquiry, &cancel)
}

/// Attempts one-click service connection/disconnection for Bluetooth audio profiles.
/// Returns `true` only when Windows reports `ERROR_SUCCESS`; otherwise caller falls back honestly.
pub fn request_bluetooth_device_connect(address: u64, connect: bool) -> bool {
    if address == 0 {
        return false;
    }
    let flags = if connect {
        BLUETOOTH_SERVICE_ENABLE
    } else {
        BLUETOOTH_SERVICE_DISABLE
    };
    unsafe {
        let mut info = BLUETOOTH_DEVICE_INFO {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        info.Address.Anonymous.ullLong = address;
        let ok_sink =
            BluetoothSetServiceState(HANDLE::default(), &info, &AUDIO_SINK_SERVICE_UUID, flags)
                == ERROR_SUCCESS.0;
        let ok_hfp =
            BluetoothSetServiceState(HANDLE::default(), &info, &HANDSFREE_SERVICE_UUID, flags)
                == ERROR_SUCCESS.0;
        let ok = ok_sink || ok_hfp;
        if ok {
            // Brief settle pause so subsequent list refresh reflects actual connected state.
            std::thread::sleep(Duration::from_millis(380));
        }
        ok
    }
}

pub fn update_bt_devices_cache(devices: Vec<BtDeviceInfo>) {
    if let Ok(mut g) = CACHED_BT_DEVICES.lock() {
        *g = Some(devices);
    }
}

pub fn get_cached_bt_devices() -> Option<Vec<BtDeviceInfo>> {
    CACHED_BT_DEVICES.lock().ok().and_then(|g| g.clone())
}

pub fn has_connected_bt_device_cached() -> bool {
    CACHED_BT_DEVICES
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref()
                .map(|v| v.iter().any(|d| d.state == BtConnectionState::Connected))
        })
        .unwrap_or(false)
}

/// Clears cached Bluetooth device discovery snapshots.
pub fn clear_bt_device_cache() {
    if let Ok(mut guard) = CACHED_BT_DEVICES.lock() {
        *guard = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_apple_product_id_from_service_nodes() {
        assert_eq!(
            extract_apple_pid(
                r"BTHENUM\{0000110B}_VID&0001004C_PID&2024\7&1&0&AABBCCDDEEFF_C00000000"
            ),
            Some(0x2024)
        );
        assert_eq!(extract_apple_pid(r"BTHENUM\DEV_AABBCCDDEEFF\8&1"), None);
    }

    #[test]
    fn classifies_bluetooth_cod_and_extracts_mac() {
        // Audio/Video major class = 0x04 -> shifted by 8 = 0x0400, minor 0x06 = Headphones
        assert_eq!(classify_bt_cod(0x240418), BtDeviceType::Headphones);
        // Peripheral (HID) major class = 0x05, minor 0x20 = Mouse -> 0x0580
        assert_eq!(classify_bt_cod(0x000580), BtDeviceType::Mouse);
        assert_eq!(classify_bt_cod(0x000540), BtDeviceType::Keyboard);
        // Phone major class = 0x02
        assert_eq!(classify_bt_cod(0x5A020C), BtDeviceType::Phone);
        assert_eq!(
            classify_bt_device_name(BtDeviceType::Other, "MX Master 3S"),
            BtDeviceType::Mouse
        );
        assert_eq!(
            classify_bt_device_name(BtDeviceType::Other, "Keychron K2"),
            BtDeviceType::Keyboard
        );

        let mac = format_bt_mac_hex(0x0011_2233_4455_6677);
        assert_eq!(mac, "223344556677");

        assert_eq!(
            extract_bt_mac_from_instance_id(
                r"BTHENUM\DEV_AABBCCDDEEFF\8&1234&0&BLUETOOTHDEVICE_AABBCCDDEEFF"
            ),
            Some("aabbccddeeff".to_string())
        );
        assert_eq!(
            extract_bt_mac_from_instance_id(r"BTHLE\DEV_112233445566\7&ABCD"),
            Some("112233445566".to_string())
        );
        assert_eq!(
            extract_bt_mac_from_instance_id(r"USB\VID_045E&PID_070F\1234"),
            None
        );
    }
}
