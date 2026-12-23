//! Timers and stopwatches that survive a restart: `Data/Config/clock_state.txt`.
//!
//! One line per widget that has something to remember. A running clock is stored once, with the
//! wall-clock time of the save, so nothing is written while it ticks.

use crate::state::ClockRuntimeState;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const FILE_NAME: &str = "clock_state.txt";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SavedClock {
    saved_at_ms: u64,
    total_secs: u32,
    remaining_ms: u64,
    timer_running: bool,
    timer_finished: bool,
    sw_elapsed_ms: u64,
    sw_running: bool,
    laps_ms: Vec<u64>,
}

pub(crate) type SavedClocks = BTreeMap<u64, SavedClock>;

pub(crate) fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

impl SavedClock {
    /// `None` for an untouched clock: there is nothing to bring back.
    pub(crate) fn capture(c: &ClockRuntimeState, now_ms: u64) -> Option<Self> {
        let now = Instant::now();
        let remaining_ms = match c.timer_deadline {
            Some(deadline) if c.timer_running => {
                u64::try_from(deadline.saturating_duration_since(now).as_millis())
                    .unwrap_or(u64::MAX)
            }
            _ => c.timer_remaining_ms,
        };
        // The stopwatch advances on ticks; add what has passed since the last one.
        let since_tick = if c.sw_running {
            u64::try_from(now.saturating_duration_since(c.last_tick).as_millis()).unwrap_or(0)
        } else {
            0
        };
        let untouched = !c.timer_running
            && !c.timer_finished
            && !c.sw_running
            && c.sw_elapsed_ms == 0
            && remaining_ms == u64::from(c.timer_total_secs) * 1000;
        (!untouched).then(|| Self {
            saved_at_ms: now_ms,
            total_secs: c.timer_total_secs,
            remaining_ms,
            timer_running: c.timer_running,
            timer_finished: c.timer_finished,
            sw_elapsed_ms: c.sw_elapsed_ms.saturating_add(since_tick),
            sw_running: c.sw_running,
            laps_ms: c.sw_laps_ms.clone(),
        })
    }

    /// The clock as it stands now. A countdown that ran out meanwhile comes back with a
    /// millisecond left, so the next tick finishes it and rings as usual.
    pub(crate) fn restore(&self, now_ms: u64) -> ClockRuntimeState {
        let away = now_ms.saturating_sub(self.saved_at_ms);
        let mut c = ClockRuntimeState::new(self.total_secs);
        c.timer_finished = self.timer_finished;
        c.timer_running = self.timer_running;
        c.timer_remaining_ms = if self.timer_running {
            self.remaining_ms.saturating_sub(away).max(1)
        } else {
            self.remaining_ms
        };
        c.timer_deadline = self
            .timer_running
            .then(|| c.last_tick + Duration::from_millis(c.timer_remaining_ms));
        c.sw_running = self.sw_running;
        c.sw_elapsed_ms = self
            .sw_elapsed_ms
            .saturating_add(if self.sw_running { away } else { 0 });
        c.sw_laps_ms = self.laps_ms.clone();
        c
    }
}

pub(crate) fn encode(clocks: &SavedClocks) -> String {
    clocks
        .iter()
        .map(|(id, c)| {
            let laps: Vec<String> = c.laps_ms.iter().map(u64::to_string).collect();
            format!(
                "{id} {} {} {} {} {} {} {} {}\n",
                c.saved_at_ms,
                c.total_secs,
                c.remaining_ms,
                u8::from(c.timer_running),
                u8::from(c.timer_finished),
                c.sw_elapsed_ms,
                u8::from(c.sw_running),
                laps.join(",")
            )
        })
        .collect()
}

/// Damaged lines are skipped, the rest still load.
pub(crate) fn decode(text: &str) -> SavedClocks {
    fn line(l: &str) -> Option<(u64, SavedClock)> {
        let mut f = l.split(' ');
        let mut num = || f.next()?.parse::<u64>().ok();
        let (id, saved_at_ms, total, remaining_ms) = (num()?, num()?, num()?, num()?);
        let (timer_running, timer_finished) = (num()? != 0, num()? != 0);
        let (sw_elapsed_ms, sw_running) = (num()?, num()? != 0);
        let laps_ms = f
            .next()
            .unwrap_or_default()
            .split(',')
            .filter_map(|v| v.parse().ok())
            .take(8)
            .collect();
        let total_secs = u32::try_from(total).ok()?.clamp(1, 86_400);
        Some((
            id,
            SavedClock {
                saved_at_ms,
                total_secs,
                remaining_ms: remaining_ms.min(u64::from(total_secs) * 1000),
                timer_running,
                timer_finished,
                sw_elapsed_ms,
                sw_running,
                laps_ms,
            },
        ))
    }
    text.lines().filter_map(line).collect()
}

fn warn(what: &str, e: &std::io::Error) {
    glass_core::logging::log_msg(
        glass_core::LogLevel::Warn,
        "widgets",
        &format!("{what}: {e}"),
    );
}

pub(crate) fn load(config_dir: &Path) -> SavedClocks {
    match std::fs::read_to_string(config_dir.join(FILE_NAME)) {
        Ok(text) => decode(&text),
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                warn("Saved timers not read", &e);
            }
            SavedClocks::new()
        }
    }
}

pub(crate) fn save(config_dir: &Path, clocks: &SavedClocks) {
    if glass_core::AppConfig::is_uninstalling() {
        return;
    }
    let path = config_dir.join(FILE_NAME);
    let tmp = path.with_extension("tmp");
    let written = std::fs::create_dir_all(config_dir)
        .and_then(|()| std::fs::write(&tmp, encode(clocks)))
        .and_then(|()| std::fs::rename(&tmp, &path));
    if let Err(e) = written {
        warn("Timers not saved", &e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(c: &ClockRuntimeState, away_ms: u64) -> ClockRuntimeState {
        let saved = SavedClock::capture(c, 1_000_000).expect("worth saving");
        let clocks: SavedClocks = [(7, saved)].into();
        decode(&encode(&clocks))[&7].restore(1_000_000 + away_ms)
    }

    #[test]
    fn untouched_clock_is_not_saved() {
        assert_eq!(SavedClock::capture(&ClockRuntimeState::new(60), 1), None);
    }

    #[test]
    fn running_countdown_loses_the_time_away() {
        let mut c = ClockRuntimeState::new(60);
        c.toggle_timer();
        let back = round_trip(&c, 20_000);
        assert!(back.timer_running);
        assert!((39_000..=40_000).contains(&back.timer_remaining_ms));
    }

    #[test]
    fn countdown_that_ran_out_away_finishes_on_the_next_tick() {
        let mut c = ClockRuntimeState::new(60);
        c.toggle_timer();
        let mut back = round_trip(&c, 3_600_000);
        let (_, finished) = back.tick(Instant::now() + Duration::from_millis(5));
        assert!(finished && back.timer_finished);
    }

    #[test]
    fn stopwatch_keeps_running_and_keeps_its_laps() {
        let mut c = ClockRuntimeState::new(60);
        c.toggle_stopwatch();
        c.sw_elapsed_ms = 5_000;
        c.sw_laps_ms = vec![4_000, 2_000];
        let back = round_trip(&c, 10_000);
        assert!(back.sw_running);
        assert!((15_000..16_000).contains(&back.sw_elapsed_ms));
        assert_eq!(back.sw_laps_ms, vec![4_000, 2_000]);
    }

    #[test]
    fn damaged_lines_are_skipped() {
        let clocks = decode("nonsense\n3 1 60 30000 0 0 0 0 \n4 1\n");
        assert_eq!(clocks.keys().copied().collect::<Vec<_>>(), vec![3]);
    }
}
