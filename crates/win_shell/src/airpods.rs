//! Battery of Apple / Beats earphones, which Windows does not report.
//!
//! The earphones broadcast a BLE "proximity pairing" message (company `0x004C`, type `0x07`)
//! with the charge of each bud and the case. The format is not published by Apple; the field
//! layout follows community reverse engineering, so every field is validated and anything
//! unexpected is ignored. Scanning is passive and runs only while such a device is connected.

use glass_core::{PartBattery, PodsBattery};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Devices::Bluetooth::Advertisement::{
    BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher,
    BluetoothLEAdvertisementWatcherStatus, BluetoothLEManufacturerData, BluetoothLEScanningMode,
};
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Storage::Streams::DataReader;

const APPLE_COMPANY_ID: u16 = 0x004C;
const PROXIMITY_TYPE: u8 = 0x07;
/// Weaker packets are most likely somebody else's earphones.
const MIN_RSSI_DBM: i16 = -75;
/// A different sender replaces the current one only when it is clearly closer or the current
/// one went silent (the earphones rotate their random address).
const SENDER_SWITCH_MARGIN_DB: i16 = 8;
const SENDER_STALE_AFTER: Duration = Duration::from_secs(8);
/// Pausing a player is worth more certainty than showing a number: only a close sender counts.
const MIN_EAR_RSSI_DBM: i16 = -65;

/// Apple / Beats product ids that send the proximity message. `true` = single battery.
const MODELS: &[(u16, bool)] = &[
    (0x2002, false), // AirPods 1
    (0x2003, false), // Powerbeats 3
    (0x2005, false), // BeatsX
    (0x2006, true),  // Beats Solo 3
    (0x2009, true),  // Beats Studio 3
    (0x200A, true),  // AirPods Max
    (0x200B, false), // Powerbeats Pro
    (0x200C, true),  // Beats Solo Pro
    (0x200E, false), // AirPods Pro
    (0x200F, false), // AirPods 2
    (0x2010, false), // Beats Flex
    (0x2011, false), // Beats Studio Buds
    (0x2012, false), // Beats Fit Pro
    (0x2013, false), // AirPods 3
    (0x2014, false), // AirPods Pro 2
    (0x2016, false), // Beats Studio Buds+
    (0x2017, true),  // Beats Studio Pro
    (0x2019, false), // AirPods 4
    (0x201B, false), // AirPods 4 (ANC)
    (0x201F, true),  // AirPods Max (USB-C)
    (0x2024, false), // AirPods Pro 2 (USB-C)
    (0x2027, false), // AirPods Pro 3
];

pub fn is_proximity_model(product_id: u16) -> bool {
    MODELS.iter().any(|(id, _)| *id == product_id)
}

pub(crate) fn has_single_battery(product_id: u16) -> bool {
    MODELS
        .iter()
        .any(|(id, single)| *id == product_id && *single)
}

fn part(nibble: u8, charging: bool) -> Option<PartBattery> {
    // 0..=10 is tens of percent, 15 means "unknown".
    (nibble <= 10).then_some(PartBattery {
        pct: nibble * 10,
        charging,
    })
}

/// Parses Apple manufacturer data (bytes after the company id) into `(product id, battery)`.
pub fn parse_proximity(data: &[u8]) -> Option<(u16, PodsBattery)> {
    if data.len() < 8 || data[0] != PROXIMITY_TYPE || usize::from(data[1]) + 2 > data.len() {
        return None;
    }
    let product_id = u16::from_le_bytes([data[3], data[4]]);
    if !is_proximity_model(product_id) {
        return None;
    }
    let status = data[5];
    // Bit 5 says which bud sent the packet; its fields come first.
    let flipped = status & 0x20 == 0;
    let (hi, lo) = (data[6] >> 4, data[6] & 0x0F);
    let (flags, case) = (data[7] >> 4, data[7] & 0x0F);
    let (left_n, right_n) = if flipped { (hi, lo) } else { (lo, hi) };
    let (left_bit, right_bit) = if flipped { (0x2, 0x1) } else { (0x1, 0x2) };

    let battery = if has_single_battery(product_id) {
        PodsBattery {
            single: part(lo, flags & 0x1 != 0),
            ..Default::default()
        }
    } else {
        PodsBattery {
            left: part(left_n, flags & left_bit != 0),
            right: part(right_n, flags & right_bit != 0),
            case: part(case, flags & 0x4 != 0),
            single: None,
        }
    };
    (!battery.is_empty()).then_some((product_id, battery))
}

/// How many buds are in ears. The two status bits swap sides with the sending bud, their count
/// does not. `None` for over-ear models, whose bits are not known.
pub fn parse_worn(data: &[u8]) -> Option<u8> {
    let (product_id, _) = parse_proximity(data)?;
    (!has_single_battery(product_id)).then(|| (data[5] & 0x0A).count_ones() as u8)
}

#[derive(Default)]
struct ScanState {
    wanted: Vec<u16>,
    /// Latest reading per product id with its sender.
    readings: Vec<Reading>,
}

struct Reading {
    product_id: u16,
    sender: u64,
    rssi: i16,
    seen: Instant,
    battery: PodsBattery,
    worn: Option<u8>,
}

impl ScanState {
    /// Only from the sender `accept` follows. Returns `true` when the count changed.
    fn accept_worn(&mut self, product_id: u16, sender: u64, rssi: i16, worn: Option<u8>) -> bool {
        if rssi < MIN_EAR_RSSI_DBM || worn.is_none() {
            return false;
        }
        let Some(r) = self
            .readings
            .iter_mut()
            .find(|r| r.product_id == product_id && r.sender == sender)
        else {
            return false;
        };
        let changed = r.worn != worn;
        r.worn = worn;
        changed
    }

    /// Returns `true` when what the UI would show has changed.
    fn accept(
        &mut self,
        product_id: u16,
        sender: u64,
        rssi: i16,
        now: Instant,
        battery: PodsBattery,
    ) -> bool {
        if rssi < MIN_RSSI_DBM || !self.wanted.contains(&product_id) {
            return false;
        }
        let Some(r) = self
            .readings
            .iter_mut()
            .find(|r| r.product_id == product_id)
        else {
            self.readings.push(Reading {
                product_id,
                sender,
                rssi,
                seen: now,
                battery,
                worn: None,
            });
            return true;
        };
        if r.sender != sender
            && now.duration_since(r.seen) < SENDER_STALE_AFTER
            && rssi < r.rssi.saturating_add(SENDER_SWITCH_MARGIN_DB)
        {
            return false;
        }
        let merged = battery.filled_from(&r.battery);
        let changed = merged != r.battery;
        (r.sender, r.rssi, r.seen, r.battery) = (sender, rssi, now, merged);
        changed
    }
}

static STATE: Mutex<Option<ScanState>> = Mutex::new(None);
static WATCHER: Mutex<Option<(BluetoothLEAdvertisementWatcher, EventRegistrationToken)>> =
    Mutex::new(None);

/// Latest battery reading for a product id, while it is being watched.
pub fn pods_battery(product_id: u16) -> Option<PodsBattery> {
    let guard = STATE.lock().ok()?;
    let state = guard.as_ref()?;
    state
        .readings
        .iter()
        .find(|r| r.product_id == product_id)
        .map(|r| r.battery)
}

/// The reading of a product id heard within the last scan window: safe to store as history.
pub fn fresh_pods_battery(product_id: u16) -> Option<PodsBattery> {
    let guard = STATE.lock().ok()?;
    let state = guard.as_ref()?;
    state
        .readings
        .iter()
        .find(|r| r.product_id == product_id && r.seen.elapsed() <= glass_core::PODS_SCAN_WINDOW)
        .map(|r| r.battery)
}

/// Buds in ears, while the scan runs.
pub fn pods_worn(product_id: u16) -> Option<u8> {
    let guard = STATE.lock().ok()?;
    let state = guard.as_ref()?;
    state
        .readings
        .iter()
        .find(|r| r.product_id == product_id)
        .and_then(|r| r.worn)
}

/// Sets who is listened to and forgets the devices that left. Starts no scan.
pub fn set_pods_wanted(product_ids: &[u16]) {
    if let Ok(mut guard) = STATE.lock() {
        let state = guard.get_or_insert_with(ScanState::default);
        state.wanted = product_ids.to_vec();
        state
            .readings
            .retain(|r| product_ids.contains(&r.product_id));
    }
}

/// Scans while `product_ids` (the connected Apple / Beats devices) is not empty, and stops
/// otherwise. `on_change` runs on a WinRT pool thread and must only post a message.
pub fn watch_pods(
    product_ids: &[u16],
    on_change: Arc<dyn Fn() + Send + Sync>,
) -> windows::core::Result<()> {
    set_pods_wanted(product_ids);
    if product_ids.is_empty() {
        stop_pods_watch();
        return Ok(());
    }
    let Ok(mut slot) = WATCHER.lock() else {
        return Ok(());
    };
    if let Some((running, _)) = slot.as_ref() {
        // A radio switch-off or sleep aborts the watcher; build a new one then.
        if running.Status()? == BluetoothLEAdvertisementWatcherStatus::Started {
            return Ok(());
        }
        let _ = slot.take();
    }
    let watcher = new_watcher()?;
    let token = watcher.Received(&TypedEventHandler::new(
        move |_, args: &Option<BluetoothLEAdvertisementReceivedEventArgs>| {
            let _ = catch_unwind(AssertUnwindSafe(|| {
                let Some(args) = args else { return };
                let Some((sender, rssi, data)) = read_apple_packet(args) else {
                    return;
                };
                let Some((product_id, battery)) = parse_proximity(&data) else {
                    return;
                };
                let changed = STATE.lock().ok().is_some_and(|mut g| {
                    g.as_mut().is_some_and(|s| {
                        let battery = s.accept(product_id, sender, rssi, Instant::now(), battery);
                        let worn = s.accept_worn(product_id, sender, rssi, parse_worn(&data));
                        battery || worn
                    })
                });
                if changed {
                    on_change();
                }
            }));
            Ok(())
        },
    ))?;
    watcher.Start()?;
    *slot = Some((watcher, token));
    Ok(())
}

/// Stops scanning. Safe to call repeatedly; must run before the process leaves WinRT.
pub fn stop_pods_watch() {
    let taken = WATCHER.lock().ok().and_then(|mut g| g.take());
    if let Some((watcher, token)) = taken {
        // Teardown only: a watcher aborted by a radio switch-off refuses Stop().
        let _ = watcher.Stop();
        let _ = watcher.RemoveReceived(token);
    }
    // Who wears what is unknown once nobody listens. After `Stop`, so that a packet on the
    // WinRT thread cannot write the old value back.
    if let Ok(mut guard) = STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.readings.iter_mut().for_each(|r| r.worn = None);
        }
    }
}

fn new_watcher() -> windows::core::Result<BluetoothLEAdvertisementWatcher> {
    let watcher = BluetoothLEAdvertisementWatcher::new()?;
    watcher.SetScanningMode(BluetoothLEScanningMode::Passive)?;
    let apple = BluetoothLEManufacturerData::new()?;
    apple.SetCompanyId(APPLE_COMPANY_ID)?;
    watcher
        .AdvertisementFilter()?
        .Advertisement()?
        .ManufacturerData()?
        .Append(&apple)?;
    Ok(watcher)
}

fn read_apple_packet(
    args: &BluetoothLEAdvertisementReceivedEventArgs,
) -> Option<(u64, i16, Vec<u8>)> {
    let sections = args.Advertisement().ok()?.ManufacturerData().ok()?;
    for i in 0..sections.Size().ok()? {
        let section = sections.GetAt(i).ok()?;
        if section.CompanyId().ok()? != APPLE_COMPANY_ID {
            continue;
        }
        let buffer = section.Data().ok()?;
        let len = buffer.Length().ok()? as usize;
        if len == 0 || len > 64 {
            continue;
        }
        let mut data = vec![0u8; len];
        DataReader::FromBuffer(&buffer)
            .ok()?
            .ReadBytes(&mut data)
            .ok()?;
        return Some((
            args.BluetoothAddress().ok()?,
            args.RawSignalStrengthInDBm().ok()?,
            data,
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(status: u8, pods: u8, case: u8) -> Vec<u8> {
        let mut d = vec![0x07, 0x19, 0x01, 0x24, 0x20, status, pods, case];
        d.resize(27, 0);
        d
    }

    #[test]
    fn parses_buds_case_and_charging() {
        let (id, b) = parse_proximity(&packet(0x20, 0x8F, 0x49)).expect("packet");
        assert_eq!(id, 0x2024);
        assert_eq!(b.right, part(8, false));
        assert_eq!(b.left, None);
        assert_eq!(b.case, part(9, true));
        assert_eq!(b.headline_pct(), Some(80));
        // Same packet sent by the other bud swaps the sides.
        let (_, f) = parse_proximity(&packet(0x00, 0x8F, 0x49)).expect("packet");
        assert_eq!(f.left, part(8, false));
        assert_eq!(f.right, None);
    }

    #[test]
    fn counts_buds_in_ears() {
        // Bits 1 and 3 are the two buds, whichever of them sent the packet.
        assert_eq!(parse_worn(&packet(0x2B, 0x88, 0x49)), Some(2));
        assert_eq!(parse_worn(&packet(0x02, 0x88, 0x49)), Some(1));
        assert_eq!(parse_worn(&packet(0x28, 0x88, 0x49)), Some(1));
        assert_eq!(parse_worn(&packet(0x20, 0x88, 0x49)), Some(0));
        let mut s = ScanState {
            wanted: vec![0x2024],
            ..Default::default()
        };
        let (_, b) = parse_proximity(&packet(0x20, 0x88, 0x49)).expect("packet");
        assert!(s.accept(0x2024, 1, -50, Instant::now(), b));
        assert!(s.accept_worn(0x2024, 1, -50, Some(2)));
        assert!(!s.accept_worn(0x2024, 1, -50, Some(2)));
        assert!(!s.accept_worn(0x2024, 2, -50, Some(0)), "another sender");
        assert!(!s.accept_worn(0x2024, 1, -70, Some(0)), "too weak");
    }

    #[test]
    fn rejects_foreign_and_short_data() {
        assert!(parse_proximity(&[0x07, 0x19, 0x01]).is_none());
        assert!(parse_proximity(&[0x10, 0x05, 0, 0, 0, 0, 0, 0]).is_none());
        assert!(parse_proximity(&packet(0x20, 0xFF, 0x0F)).is_none());
    }

    #[test]
    fn keeps_the_nearest_sender_and_last_known_case() {
        let mut s = ScanState {
            wanted: vec![0x2024],
            ..Default::default()
        };
        let t = Instant::now();
        let (_, first) = parse_proximity(&packet(0x20, 0x8F, 0x09)).expect("packet");
        let (_, no_case) = parse_proximity(&packet(0x20, 0x7F, 0x0F)).expect("packet");
        assert!(s.accept(0x2024, 1, -50, t, first));
        assert!(!s.accept(0x2024, 2, -55, t, no_case), "neighbour ignored");
        assert!(!s.accept(0x2024, 3, -90, t, no_case), "too far");
        assert!(s.accept(0x2024, 1, -50, t, no_case));
        assert_eq!(s.readings[0].battery.case, part(9, false));
        assert_eq!(s.readings[0].battery.right, part(7, false));
    }

    /// Hardware probe, run by hand with connected earphones:
    /// `cargo test -p glass_win_shell probe_nearby_pods -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a Bluetooth radio and earphones nearby"]
    fn probe_nearby_pods() {
        let watcher = new_watcher().expect("watcher");
        let seen = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let sink = seen.clone();
        watcher
            .Received(&TypedEventHandler::new(
                move |_, args: &Option<BluetoothLEAdvertisementReceivedEventArgs>| {
                    let Some((_, rssi, data)) = args.as_ref().and_then(read_apple_packet) else {
                        return Ok(());
                    };
                    let head = data[..data.len().min(9)].to_vec();
                    if let Ok(mut seen) = sink.lock() {
                        if data.first() == Some(&PROXIMITY_TYPE) && !seen.contains(&head) {
                            println!(
                                "rssi {rssi} head {head:02X?} -> {:?}",
                                parse_proximity(&data)
                            );
                            seen.push(head);
                        }
                    }
                    Ok(())
                },
            ))
            .expect("subscribe");
        watcher.Start().expect("start");
        std::thread::sleep(Duration::from_secs(20));
        watcher.Stop().expect("stop");
        println!("status {:?}", watcher.Status());
    }
}
