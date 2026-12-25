//! Battery of 2.4 GHz mice on a USB receiver, which Windows does not report.
//!
//! Receivers built on CompX chips (GamePro, ATK / VXE and others) expose a vendor HID
//! collection that answers 16-byte commands under report id 8. The protocol is not
//! published; it follows community reverse engineering. Only the two read-only queries
//! below are ever sent, and only to a collection that matches the expected shape.

use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW,
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_SUCCESS,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
    HidD_GetProductString, HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS,
    PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::Threading::CreateEventW;
use windows::Win32::System::IO::{
    CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED,
};

/// CompX reference vendor id and ATK's own.
const VENDOR_IDS: &[u16] = &[0x3554, 0x373B];
const REPORT_ID: u8 = 0x08;
const REPORT_LEN: usize = 17;
const CMD_ONLINE: u8 = 0x03;
const CMD_BATTERY: u8 = 0x04;
const REPLY_TIMEOUT: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DongleMouse {
    pub vendor_id: u16,
    pub product_id: u16,
    pub name: String,
    pub pct: u8,
    pub charging: bool,
}

/// A command with the checksum that makes all bytes add up to `0x55`.
fn command(id: u8) -> [u8; REPORT_LEN] {
    let mut report = [0u8; REPORT_LEN];
    report[0] = REPORT_ID;
    report[1] = id;
    let sum = report.iter().fold(0u8, |a, &b| a.wrapping_add(b));
    report[REPORT_LEN - 1] = 0x55u8.wrapping_sub(sum);
    report
}

/// Payload of a successful reply to `id`, or `None` for other reports and errors.
fn payload(reply: &[u8], id: u8) -> Option<&[u8]> {
    (reply.len() >= REPORT_LEN && reply[0] == REPORT_ID && reply[1] == id && reply[2] == 0)
        .then(|| &reply[6..REPORT_LEN - 1])
}

fn parse_battery(reply: &[u8]) -> Option<(u8, bool)> {
    let data = payload(reply, CMD_BATTERY)?;
    (data[0] <= 100).then_some((data[0], data[1] == 1))
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by CreateFileW / CreateEventW and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct Collection {
    handle: Handle,
    vendor_id: u16,
    product_id: u16,
    product: String,
}

fn hid_interface_paths() -> Vec<Vec<u16>> {
    // SAFETY: the buffer is sized by the matching size query and outlives the call.
    unsafe {
        let guid = HidD_GetHidGuid();
        let mut len = 0u32;
        if CM_Get_Device_Interface_List_SizeW(
            &mut len,
            &guid,
            PCWSTR::null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        ) != CR_SUCCESS
        {
            return Vec::new();
        }
        let mut buf = vec![0u16; len as usize];
        if CM_Get_Device_Interface_ListW(
            &guid,
            PCWSTR::null(),
            &mut buf,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        ) != CR_SUCCESS
        {
            return Vec::new();
        }
        buf.split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(|s| s.iter().copied().chain([0]).collect())
            .collect()
    }
}

/// Opens `path` if it is the command collection of a supported receiver.
fn open_command_collection(path: &[u16]) -> Option<Collection> {
    let lower = String::from_utf16_lossy(path).to_ascii_lowercase();
    if !VENDOR_IDS
        .iter()
        .any(|v| lower.contains(&format!("vid_{v:04x}")))
    {
        return None;
    }
    // SAFETY: `path` is NUL-terminated; every output struct is sized as the API expects.
    unsafe {
        let handle = Handle(
            CreateFileW(
                PCWSTR(path.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                HANDLE::default(),
            )
            .ok()?,
        );
        let mut attrs = HIDD_ATTRIBUTES {
            Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        if !HidD_GetAttributes(handle.0, &mut attrs).as_bool() {
            return None;
        }
        let mut preparsed = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(handle.0, &mut preparsed).as_bool() {
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        let status = HidP_GetCaps(preparsed, &mut caps);
        let _ = HidD_FreePreparsedData(preparsed);
        if status != HIDP_STATUS_SUCCESS
            || caps.UsagePage < 0xFF00
            || usize::from(caps.InputReportByteLength) != REPORT_LEN
            || usize::from(caps.OutputReportByteLength) != REPORT_LEN
        {
            return None;
        }
        let mut name = [0u16; 126];
        let product = if HidD_GetProductString(
            handle.0,
            name.as_mut_ptr().cast(),
            std::mem::size_of_val(&name) as u32,
        )
        .as_bool()
        {
            let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            String::from_utf16_lossy(&name[..end]).trim().to_string()
        } else {
            String::new()
        };
        Some(Collection {
            handle,
            vendor_id: attrs.VendorID,
            product_id: attrs.ProductID,
            product,
        })
    }
}

/// Sends one query and returns the first report that answers it.
fn query(col: &Collection, id: u8) -> Option<[u8; REPORT_LEN]> {
    let request = command(id);
    // SAFETY: each OVERLAPPED and its buffer live until the operation has completed or
    // has been cancelled and drained.
    unsafe {
        let event = Handle(CreateEventW(None, true, false, PCWSTR::null()).ok()?);
        let mut ov = OVERLAPPED {
            hEvent: event.0,
            ..Default::default()
        };
        let mut done = 0u32;
        let started = WriteFile(col.handle.0, Some(&request), None, Some(&mut ov));
        if started.is_err() && windows::core::Error::from_win32().code() != pending() {
            return None;
        }
        if GetOverlappedResultEx(col.handle.0, &ov, &mut done, 400, false).is_err() {
            abort(col.handle.0, &ov);
            return None;
        }
        let deadline = Instant::now() + REPLY_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            let mut reply = [0u8; REPORT_LEN];
            let mut ov = OVERLAPPED {
                hEvent: event.0,
                ..Default::default()
            };
            let started = ReadFile(col.handle.0, Some(&mut reply), None, Some(&mut ov));
            if started.is_err() && windows::core::Error::from_win32().code() != pending() {
                return None;
            }
            let ms = left.as_millis() as u32;
            if GetOverlappedResultEx(col.handle.0, &ov, &mut done, ms, false).is_err() {
                abort(col.handle.0, &ov);
                return None;
            }
            // The receiver also pushes events on this collection; skip them.
            if reply[1] == id {
                return Some(reply);
            }
        }
    }
}

fn pending() -> windows::core::HRESULT {
    windows::Win32::Foundation::ERROR_IO_PENDING.to_hresult()
}

/// Cancels a pending operation and waits until the kernel has let go of its buffers.
///
/// # Safety
/// `ov` must belong to an operation issued on `handle`.
unsafe fn abort(handle: HANDLE, ov: &OVERLAPPED) {
    let _ = CancelIoEx(handle, Some(ov));
    let mut done = 0u32;
    let _ = GetOverlappedResult(handle, ov, &mut done, true);
}

/// Retail name of a receiver we know; otherwise what the receiver calls itself.
fn display_name(vendor_id: u16, product_id: u16, product: &str) -> String {
    match (vendor_id, product_id) {
        (0x3554, 0xF517) => "GamePro Asgard Odin".to_string(),
        _ if !product.is_empty() => product.to_string(),
        _ => "2.4G Mouse".to_string(),
    }
}

static CACHE: Mutex<Vec<DongleMouse>> = Mutex::new(Vec::new());

/// Mice with a known charge, as of the last [`refresh_dongle_mice`].
pub fn dongle_mice() -> Vec<DongleMouse> {
    CACHE.lock().map(|c| c.clone()).unwrap_or_default()
}

/// Outcome of one pass over the receivers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MouseRefresh {
    /// What the UI would show has changed.
    pub changed: bool,
    /// A receiver is plugged in whose mouse has never answered; worth asking again soon.
    pub silent: bool,
    /// A supported receiver is plugged in, so polling has a point.
    pub present: bool,
    /// Mice that answered in this pass, not remembered values.
    pub fresh: Vec<DongleMouse>,
}

/// Reads every plugged-in receiver.
/// A mouse that sleeps keeps its last reading until the receiver is unplugged.
/// Blocks for up to about a second per receiver, so call it from a worker thread.
pub fn refresh_dongle_mice() -> MouseRefresh {
    let previous = dongle_mice();
    let mut mice: Vec<DongleMouse> = Vec::new();
    let mut fresh = Vec::new();
    let mut silent = false;
    let mut present = false;
    for col in hid_interface_paths()
        .iter()
        .filter_map(|p| open_command_collection(p))
    {
        let known =
            |m: &DongleMouse| (m.vendor_id, m.product_id) == (col.vendor_id, col.product_id);
        present = true;
        let answer = read_mouse(&col);
        fresh.extend(answer.clone());
        let reading = answer.or_else(|| previous.iter().find(|m| known(m)).cloned());
        match reading {
            Some(mouse) if !mice.iter().any(known) => mice.push(mouse),
            Some(_) => {}
            None => silent = true,
        }
    }
    let changed = mice != previous;
    if let Ok(mut c) = CACHE.lock() {
        *c = mice;
    }
    MouseRefresh {
        changed,
        silent,
        present,
        fresh,
    }
}

/// `None` when the mouse is asleep or off: the receiver then only holds stale numbers.
fn read_mouse(col: &Collection) -> Option<DongleMouse> {
    let online = query(col, CMD_ONLINE)?;
    if payload(&online, CMD_ONLINE)?[0] != 1 {
        return None;
    }
    let (pct, charging) = parse_battery(&query(col, CMD_BATTERY)?)?;
    Some(DongleMouse {
        vendor_id: col.vendor_id,
        product_id: col.product_id,
        name: display_name(col.vendor_id, col.product_id, &col.product),
        pct,
        charging,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_commands_and_parses_replies() {
        let c = command(CMD_BATTERY);
        assert_eq!((c[0], c[1], c[16]), (8, 4, 0x49));
        assert_eq!(c.iter().fold(0u8, |a, &b| a.wrapping_add(b)), 0x55);

        let mut reply = [0u8; REPORT_LEN];
        reply[..8].copy_from_slice(&[8, 4, 0, 0, 0, 2, 76, 1]);
        assert_eq!(parse_battery(&reply), Some((76, true)));
        reply[2] = 1;
        assert_eq!(parse_battery(&reply), None, "error status");
        reply[2] = 0;
        reply[6] = 200;
        assert_eq!(parse_battery(&reply), None, "impossible level");
    }

    /// `cargo test -p glass_win_shell probe_dongle_mice -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a supported mouse receiver"]
    fn probe_dongle_mice() {
        for col in hid_interface_paths()
            .iter()
            .filter_map(|p| open_command_collection(p))
        {
            println!(
                "{:04X}:{:04X} {:?}",
                col.vendor_id, col.product_id, col.product
            );
            println!("  online  {:02X?}", query(&col, CMD_ONLINE));
            println!("  battery {:02X?}", query(&col, CMD_BATTERY));
        }
        refresh_dongle_mice();
        println!("{:?}", dongle_mice());
    }
}
