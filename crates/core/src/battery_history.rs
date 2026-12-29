//! Charge history of wireless devices and the time left that follows from it.

use crate::config::LogLevel;
use crate::i18n::UiLang;
use crate::logging::log_msg;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const BATTERY_HISTORY_FILE: &str = "battery_history.toml";

const MAX_DEVICES: usize = 16;
const MAX_SAMPLES: usize = 200;
const KEEP_SECS: u64 = 7 * 24 * 3600;
/// An unchanged level is stored again after this long, so flat stretches count as time.
const HEARTBEAT_SECS: u64 = 20 * 60;
/// A longer silence means the device was off or nobody was reading: it says nothing.
const MAX_GAP_SECS: u64 = 45 * 60;
/// An estimate needs this much observed discharge.
const MIN_DROP_PCT: u64 = 10;
const MIN_SPAN_SECS: u64 = 30 * 60;
const MAX_ESTIMATE_SECS: u64 = 999 * 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Sample {
    t: u64,
    pct: u8,
    #[serde(default)]
    charging: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct History {
    #[serde(default)]
    devices: BTreeMap<String, Vec<Sample>>,
}

impl History {
    /// Returns `true` when the reading was worth storing.
    fn push(&mut self, key: &str, pct: u8, charging: bool, now: u64) -> bool {
        if pct > 100 {
            return false;
        }
        let samples = self.devices.entry(key.to_string()).or_default();
        // A clock set back leaves samples from the future behind.
        samples.retain(|s| s.t <= now && now - s.t <= KEEP_SECS);
        if let Some(last) = samples.last() {
            if last.pct == pct && last.charging == charging && now - last.t < HEARTBEAT_SECS {
                return false;
            }
        }
        samples.push(Sample {
            t: now,
            pct,
            charging,
        });
        if samples.len() > MAX_SAMPLES {
            samples.drain(..samples.len() - MAX_SAMPLES);
        }
        while self.devices.len() > MAX_DEVICES {
            let oldest = self
                .devices
                .iter()
                .min_by_key(|(_, s)| s.last().map_or(0, |s| s.t))
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => self.devices.remove(&k),
                None => break,
            };
        }
        true
    }

    /// Seconds until empty at the average drain seen, or `None` when the history cannot tell:
    /// charging, no recent reading, or too little discharge observed.
    fn time_left(&self, key: &str, now: u64) -> Option<u32> {
        let samples = self.devices.get(key)?;
        let last = samples.last()?;
        // `last.t > now`: the clock was set back, so the age of the reading is unknown.
        if last.charging || last.pct == 0 || last.t > now || now - last.t > MAX_GAP_SECS {
            return None;
        }
        let (mut drop, mut span) = (0u64, 0u64);
        // Counted from the lowest level of the stretch: 80, 79, 80, 79 is 1% of drain, not 2%.
        // Bluetooth says nothing about charging: a level going up is the only sign of it.
        let mut rising = false;
        let mut low = samples.first()?.pct;
        for pair in samples.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let dt = b.t.saturating_sub(a.t);
            if dt > MAX_GAP_SECS || a.charging || b.charging {
                rising = false;
                low = b.pct;
                continue;
            }
            if b.pct > low.saturating_add(2) {
                rising = true;
                // Earphones report in steps of 10: only more than one step up starts a new stretch.
                if b.pct > low.saturating_add(10) {
                    low = b.pct;
                }
                continue;
            } else if b.pct < low {
                rising = false;
            }
            drop += u64::from(low.saturating_sub(b.pct));
            low = low.min(b.pct);
            span += dt;
        }
        if rising || drop < MIN_DROP_PCT || span < MIN_SPAN_SECS {
            return None;
        }
        let left = u64::from(last.pct) * span / drop;
        (left <= MAX_ESTIMATE_SECS).then_some(left as u32)
    }
}

static STORE: Mutex<Option<History>> = Mutex::new(None);
/// One writer at a time: the UI thread and the mouse probe share one `.tmp` file.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn file() -> std::path::PathBuf {
    crate::paths::current_paths()
        .config_dir()
        .join(BATTERY_HISTORY_FILE)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The file as `T`, or the default. Anything but a missing file is logged.
pub(crate) fn read_toml<T: serde::de::DeserializeOwned + Default>(path: &Path, tag: &str) -> T {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
            let e = crate::config::toml_error(&text, &e);
            log_msg(LogLevel::Warn, tag, &format!("Damaged file: {e}"));
            T::default()
        }),
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                log_msg(LogLevel::Warn, tag, &format!("File not read: {e}"));
            }
            T::default()
        }
    }
}

/// Replaces `path` in one step, so a crash never leaves half a file.
pub(crate) fn write_replace(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

fn with_store<R>(f: impl FnOnce(&mut History) -> R) -> Option<R> {
    let mut guard = STORE.lock().ok()?;
    let history = guard.get_or_insert_with(|| {
        // A missing or damaged file is an empty history: it fills up again by itself.
        read_toml(&file(), "battery")
    });
    Some(f(history))
}

/// Adds a fresh reading. Never pass a cached value: it would read as "not draining".
pub fn record_battery(key: &str, pct: u8, charging: bool) {
    if crate::config::AppConfig::is_uninstalling() {
        return;
    }
    if with_store(|h| h.push(key, pct, charging, now_secs())) != Some(true) {
        return;
    }
    // Written outside `STORE`: the widgets read it while they draw. The snapshot is taken
    // under `WRITE_LOCK`, so an older one can never replace a newer one.
    let _writing = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(text) = with_store(|h| toml::to_string(h)) else {
        return;
    };
    let saved = text
        .map_err(std::io::Error::other)
        .and_then(|s| write_replace(&file(), &s));
    if let Err(e) = saved {
        log_msg(
            LogLevel::Warn,
            "battery",
            &format!("History not saved: {e}"),
        );
    }
}

/// Estimated seconds until the device is empty.
pub fn battery_time_left(key: &str) -> Option<u32> {
    with_store(|h| h.time_left(key, now_secs())).flatten()
}

/// Hours and minutes such as `5h 20m`; empty when unknown or under a minute.
pub fn format_remaining_duration(secs: Option<u32>, lang: UiLang) -> String {
    match secs {
        Some(s) if s > 60 => {
            let (h, m) = (s / 3600, (s % 3600) / 60);
            let key = if h > 0 { "bat.dur_hm" } else { "bat.dur_m" };
            lang.t(key)
                .replace("{h}", &h.to_string())
                .replace("{m}", &m.to_string())
        }
        _ => String::new(),
    }
}

pub fn bt_battery_key(address: u64) -> String {
    format!("bt:{address:012X}")
}

pub fn hid_battery_key(vendor_id: u16, product_id: u16) -> String {
    format!("hid:{vendor_id:04X}:{product_id:04X}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60;

    #[test]
    fn jitter_is_not_drain_and_a_rising_level_gives_no_estimate() {
        let mut h = History::default();
        for i in 0..30u64 {
            h.push("j", 80 - (i % 2) as u8, false, i * 5 * 60);
        }
        assert_eq!(h.time_left("j", 29 * 5 * 60), None, "1% of drain, not 15%");
        for i in 0..10u64 {
            h.push("c", 80 - 3 * i as u8, false, i * 10 * 60);
        }
        assert!(h.time_left("c", 90 * 60).is_some());
        h.push("c", 58, false, 100 * 60);
        assert_eq!(h.time_left("c", 100 * 60), None, "on a charger");
    }

    #[test]
    fn estimates_from_steady_drain() {
        let mut h = History::default();
        // 1% every 10 minutes for two hours.
        for i in 0..=12u64 {
            h.push("m", 80 - i as u8, false, 1_000 + i * 10 * MIN);
        }
        let now = 1_000 + 120 * MIN;
        assert_eq!(h.time_left("m", now), Some(68 * 10 * 60));
        assert_eq!(h.time_left("m", now + 46 * MIN), None, "stale");
    }

    #[test]
    fn ignores_charging_gaps_and_too_little_data() {
        let mut h = History::default();
        h.push("m", 50, false, 0);
        h.push("m", 45, false, 20 * MIN);
        assert_eq!(h.time_left("m", 20 * MIN), None, "5% is not enough");
        // Three hours off: the fall across the gap is not drain.
        h.push("m", 20, false, 200 * MIN);
        h.push("m", 15, false, 220 * MIN);
        assert_eq!(h.time_left("m", 220 * MIN), Some(15 * 240));
        h.push("m", 16, true, 230 * MIN);
        assert_eq!(h.time_left("m", 230 * MIN), None, "charging");
    }

    #[test]
    fn a_full_charge_does_not_hide_the_estimate_and_a_slow_rise_adds_no_time() {
        let mut h = History::default();
        for i in 0..=6u64 {
            h.push("m", 80 - 2 * i as u8, false, i * 10 * MIN);
        }
        h.push("m", 90, true, 70 * MIN);
        h.push("m", 100, true, 80 * MIN);
        h.push("m", 100, false, 90 * MIN);
        h.push("m", 100, false, 110 * MIN);
        assert!(h.time_left("m", 110 * MIN).is_some());
        // Bluetooth on a charger: no flag, only the level goes up.
        for (i, pct) in [80, 68, 73, 78, 67].into_iter().enumerate() {
            h.push("b", pct, false, i as u64 * 40 * MIN);
        }
        // 12% then 1% of drain over two intervals of 40 minutes; the rise counts for nothing.
        assert_eq!(h.time_left("b", 160 * MIN), Some(67 * 80 * 60 / 13));
    }

    #[test]
    fn stores_changes_and_heartbeats_only() {
        let mut h = History::default();
        assert!(h.push("m", 50, false, 0));
        assert!(!h.push("m", 50, false, MIN));
        assert!(h.push("m", 50, false, 20 * MIN));
        assert!(!h.push("m", 101, false, 30 * MIN));
        for i in 0..20u64 {
            h.push(&format!("d{i}"), 10, false, 40 * MIN + i);
        }
        assert_eq!(h.devices.len(), MAX_DEVICES);
        assert!(!h.devices.contains_key("m"), "the oldest device goes first");
    }
}
