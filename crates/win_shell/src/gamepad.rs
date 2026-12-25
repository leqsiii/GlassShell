//! Battery of wireless XInput gamepads. Windows reports four levels, not a percentage.

use std::sync::Mutex;
use windows::Win32::UI::Input::XboxController::{
    XInputGetBatteryInformation, BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL_EMPTY, BATTERY_LEVEL_FULL,
    BATTERY_LEVEL_LOW, BATTERY_LEVEL_MEDIUM, BATTERY_TYPE_ALKALINE, BATTERY_TYPE_NIMH,
    XINPUT_BATTERY_INFORMATION, XUSER_MAX_COUNT,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadLevel {
    Empty,
    Low,
    Medium,
    Full,
}

impl PadLevel {
    /// Where the ring stops. `Empty` and `Low` fall under the low battery threshold.
    pub fn ring_pct(self) -> u8 {
        match self {
            Self::Empty => 5,
            Self::Low => 20,
            Self::Medium => 60,
            Self::Full => 100,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Empty => "bat.level_empty",
            Self::Low => "bat.level_low",
            Self::Medium => "bat.level_medium",
            Self::Full => "bat.level_full",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gamepad {
    /// XInput slot, 0 to 3.
    pub slot: u8,
    pub level: PadLevel,
}

static CACHE: Mutex<Vec<Gamepad>> = Mutex::new(Vec::new());

/// Only a gamepad running on its own cells: a wired one has no charge to show.
fn read(slot: u8) -> Option<Gamepad> {
    let mut info = XINPUT_BATTERY_INFORMATION::default();
    // SAFETY: the out structure is owned here; an empty slot returns an error code.
    let result =
        unsafe { XInputGetBatteryInformation(u32::from(slot), BATTERY_DEVTYPE_GAMEPAD, &mut info) };
    if result != 0
        || !(info.BatteryType == BATTERY_TYPE_ALKALINE || info.BatteryType == BATTERY_TYPE_NIMH)
    {
        return None;
    }
    let level = match info.BatteryLevel {
        BATTERY_LEVEL_EMPTY => PadLevel::Empty,
        BATTERY_LEVEL_LOW => PadLevel::Low,
        BATTERY_LEVEL_MEDIUM => PadLevel::Medium,
        BATTERY_LEVEL_FULL => PadLevel::Full,
        _ => return None,
    };
    Some(Gamepad { slot, level })
}

/// Reads all slots. Returns `true` when the list changed. Call it off the UI thread.
pub fn refresh_gamepads() -> bool {
    let pads: Vec<Gamepad> = (0..XUSER_MAX_COUNT as u8).filter_map(read).collect();
    let Ok(mut cache) = CACHE.lock() else {
        return false;
    };
    let changed = *cache != pads;
    *cache = pads;
    changed
}

/// The last reading.
pub fn gamepads() -> Vec<Gamepad> {
    CACHE.lock().map(|c| c.clone()).unwrap_or_default()
}

/// Leaves out one pad per percentage Bluetooth already lists, the one whose level is closest:
/// XInput cannot tell which slot is which device, and one controller must not show twice.
pub fn without_listed(mut pads: Vec<Gamepad>, listed_over_bluetooth: &[u8]) -> Vec<Gamepad> {
    for &pct in listed_over_bluetooth {
        let closest = (0..pads.len()).min_by_key(|&i| pads[i].level.ring_pct().abs_diff(pct));
        if let Some(i) = closest {
            pads.remove(i);
        }
    }
    pads
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_the_pad_that_matches_the_bluetooth_level() {
        let pad = |slot, level| Gamepad { slot, level };
        let dongle = pad(0, PadLevel::Full);
        let bluetooth = pad(1, PadLevel::Low);
        assert_eq!(without_listed(vec![dongle, bluetooth], &[25]), vec![dongle]);
        assert!(without_listed(vec![dongle], &[25, 90]).is_empty());
    }
}
