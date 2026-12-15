use crate::system_info::query_bluetooth_radio_state;
use std::collections::HashMap;
use std::sync::Mutex;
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
    Audio,
    Input,
    Phone,
    Computer,
    Other,
}

impl BtDeviceType {
    pub fn short_tag(self) -> &'static str {
        match self {
            Self::Audio => "AUD",
            Self::Input => "HID",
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

const CR_SUCCESS: u32 = 0;
const CM_GETIDLIST_FILTER_PRESENT: u32 = 0x0000_0100;
const CM_LOCATE_DEVNODE_NORMAL: u32 = 0x0000_0000;
const DEVPROP_TYPE_BYTE: u32 = 0x0000_0003;
const DEVPROP_TYPE_UINT32: u32 = 0x0000_0007;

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
    match major {
        0x01 => BtDeviceType::Computer,
        0x02 => BtDeviceType::Phone,
        0x04 => BtDeviceType::Audio,
        0x05 => BtDeviceType::Input,
        _ => BtDeviceType::Other,
    }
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

/// Queries OS-reported Bluetooth battery percentages (GATT `0x180F`/`0x2A19` or HFP) via `cfgmgr32.dll`.
/// Never invents percentages: returns only entries present on active connected device nodes.
fn query_os_bluetooth_battery_map() -> HashMap<String, u8> {
    let mut map = HashMap::new();
    unsafe {
        let Ok(hmod) = LoadLibraryExW(w!("cfgmgr32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        else {
            return map;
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
            return map;
        };
        let Some(p_list) = GetProcAddress(hmod, windows::core::s!("CM_Get_Device_ID_ListW")) else {
            return map;
        };
        let Some(p_locate) = GetProcAddress(hmod, windows::core::s!("CM_Locate_DevNodeW")) else {
            return map;
        };
        let Some(p_prop) = GetProcAddress(hmod, windows::core::s!("CM_Get_DevNode_PropertyW"))
        else {
            return map;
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
            return map;
        }
        let mut buf = vec![0u16; list_len as usize];
        if get_list(
            PCWSTR::null(),
            buf.as_mut_ptr(),
            list_len,
            CM_GETIDLIST_FILTER_PRESENT,
        ) != CR_SUCCESS
        {
            return map;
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
                                map.entry(mac).or_insert(pct);
                            }
                        }
                    }
                }
            }
        }
    }
    map
}

/// Enumerates paired / remembered / connected Windows Bluetooth devices natively via Win32 Bluetooth APIs.
/// Battery percentages are attached strictly from live OS GATT/HFP properties when connected.
pub fn list_bluetooth_devices(allow_inquiry: bool) -> Vec<BtDeviceInfo> {
    let (_avail, radio_on) = query_bluetooth_radio_state();
    if !radio_on {
        update_bt_devices_cache(Vec::new());
        return Vec::new();
    }

    let bat_map = query_os_bluetooth_battery_map();
    let mut devices = Vec::new();

    unsafe {
        let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
            fReturnAuthenticated: true.into(),
            fReturnRemembered: true.into(),
            fReturnUnknown: false.into(),
            fReturnConnected: true.into(),
            fIssueInquiry: allow_inquiry.into(),
            cTimeoutMultiplier: if allow_inquiry { 2 } else { 0 },
            hRadio: HANDLE::default(),
        };
        let mut info = BLUETOOTH_DEVICE_INFO {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        let Ok(h_find) = BluetoothFindFirstDevice(&params, &mut info) else {
            update_bt_devices_cache(Vec::new());
            return Vec::new();
        };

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
                let connected = info.fConnected.as_bool();
                let state = if connected {
                    BtConnectionState::Connected
                } else if info.fAuthenticated.as_bool() || info.fRemembered.as_bool() {
                    BtConnectionState::Paired
                } else {
                    BtConnectionState::Disconnected
                };
                let mac_hex = format_bt_mac_hex(addr);
                let battery_pct = if connected {
                    bat_map.get(&mac_hex).copied()
                } else {
                    None
                };
                devices.push(BtDeviceInfo {
                    address: addr,
                    name,
                    device_type: classify_bt_cod(info.ulClassofDevice),
                    state,
                    battery_pct,
                });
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

    devices.sort_by(|a, b| {
        let rank = |s: BtConnectionState| match s {
            BtConnectionState::Connected => 0u8,
            BtConnectionState::Paired => 1u8,
            BtConnectionState::Disconnected => 2u8,
        };
        rank(a.state)
            .cmp(&rank(b.state))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    update_bt_devices_cache(devices.clone());
    devices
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
        ok_sink || ok_hfp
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
    fn classifies_bluetooth_cod_and_extracts_mac() {
        // Audio/Video major class = 0x04 -> shifted by 8 = 0x0400
        assert_eq!(classify_bt_cod(0x240404), BtDeviceType::Audio);
        // Peripheral (HID) major class = 0x05 -> 0x0500
        assert_eq!(classify_bt_cod(0x000580), BtDeviceType::Input);
        // Phone major class = 0x02
        assert_eq!(classify_bt_cod(0x5A020C), BtDeviceType::Phone);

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
