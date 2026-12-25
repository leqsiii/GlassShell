//! One focus round of the Glass Island: 25 minutes of work, then a 5 minute break with the music
//! paused. It has its own thread only while it runs; the islands show it in their timer row.
//!
//! shortcut: fixed lengths and a single round, add settings and repeats when someone asks.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use glass_win_shell::{
    control_media_session_async, control_media_session_async_notify, MediaControlCmd,
};

use crate::glass_island::{
    is_glass_island_enabled, latest_glass_island_media, refresh_glass_island_timer,
    IslandTimerCommand, IslandTimerSnapshot,
};

const WORK: Duration = Duration::from_secs(25 * 60);
const BREAK: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPhase {
    Work,
    Break,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    BreakStarted,
    Done,
}

struct Focus {
    /// Tells this round from a later one when the player answers.
    started: Instant,
    phase: FocusPhase,
    /// Time left at `since`, or now while paused.
    left: Duration,
    /// `None` while paused.
    since: Option<Instant>,
    /// The player that has confirmed the pause this round asked for.
    paused_player: Option<String>,
}

impl Focus {
    fn new(now: Instant) -> Self {
        Self {
            started: now,
            phase: FocusPhase::Work,
            left: WORK,
            since: Some(now),
            paused_player: None,
        }
    }

    fn remaining(&self, now: Instant) -> Duration {
        let spent = self
            .since
            .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        self.left.saturating_sub(spent)
    }

    fn toggle_pause(&mut self, now: Instant) {
        self.left = self.remaining(now);
        self.since = match self.since {
            Some(_) => None,
            None => Some(now),
        };
    }

    fn advance(&mut self, now: Instant) -> Option<Step> {
        if !self.remaining(now).is_zero() {
            return None;
        }
        if self.phase == FocusPhase::Break {
            return Some(Step::Done);
        }
        self.phase = FocusPhase::Break;
        self.left = BREAK;
        self.since = Some(now);
        Some(Step::BreakStarted)
    }

    fn snapshot(&self, now: Instant) -> IslandTimerSnapshot {
        let total = match self.phase {
            FocusPhase::Work => WORK,
            FocusPhase::Break => BREAK,
        };
        IslandTimerSnapshot {
            is_stopwatch: false,
            running: self.since.is_some(),
            finished: false,
            // Rounded up: the last second reads 0:01, not 0:00.
            display_secs: self.remaining(now).as_millis().div_ceil(1000) as u32,
            total_secs: total.as_secs() as u32,
            focus: Some(self.phase),
        }
    }
}

struct State {
    focus: Option<Focus>,
    thread_alive: bool,
    thread: Option<std::thread::JoinHandle<()>>,
}

static STATE: Mutex<State> = Mutex::new(State {
    focus: None,
    thread_alive: false,
    thread: None,
});
static WAKE: Condvar = Condvar::new();
/// A text key the app has not shown yet, and how to wake its loop.
static NOTICE: Mutex<Option<&'static str>> = Mutex::new(None);
static WAKER: Mutex<Option<fn()>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The app says how to wake its loop when there is a notice to take.
pub fn set_focus_waker(wake: fn()) {
    *lock(&WAKER) = Some(wake);
}

/// The text key of a finished phase, once.
pub fn take_focus_notice() -> Option<&'static str> {
    lock(&NOTICE).take()
}

pub fn focus_timer_active() -> bool {
    lock(&STATE).focus.is_some()
}

pub(crate) fn focus_snapshot() -> Option<IslandTimerSnapshot> {
    lock(&STATE)
        .focus
        .as_ref()
        .map(|f| f.snapshot(Instant::now()))
}

/// Ends the round and starts the music it paused. `false` when no round runs. A paused round ends
/// only this way: its thread sleeps until it is woken.
pub(crate) fn stop_focus_timer() -> bool {
    let mut state = lock(&STATE);
    let Some(focus) = state.focus.take() else {
        return false;
    };
    drop(state);
    resume_music(&focus);
    WAKE.notify_all();
    refresh_glass_island_timer();
    true
}

/// Starts a round, or stops the running one. Returns `true` when a round now runs.
pub fn toggle_focus_timer() -> bool {
    if stop_focus_timer() {
        return false;
    }
    let mut state = lock(&STATE);
    state.focus = Some(Focus::new(Instant::now()));
    if !state.thread_alive {
        match std::thread::Builder::new()
            .name("glass-focus-timer".into())
            .spawn(|| {
                // A panic must not leave a round that no thread counts down.
                if std::panic::catch_unwind(run).is_err() {
                    let mut state = lock(&STATE);
                    state.thread_alive = false;
                    let focus = state.focus.take();
                    drop(state);
                    if let Some(focus) = focus {
                        resume_music(&focus);
                    }
                    refresh_glass_island_timer();
                    glass_core::logging::log_msg(
                        glass_core::config::LogLevel::Error,
                        "focus",
                        "timer thread panicked",
                    );
                }
            }) {
            Ok(thread) => {
                state.thread_alive = true;
                state.thread = Some(thread);
            }
            Err(e) => {
                state.focus = None;
                glass_core::logging::log_msg(
                    glass_core::config::LogLevel::Error,
                    "focus",
                    &format!("timer thread failed to start: {e}"),
                );
                return false;
            }
        }
    }
    drop(state);
    WAKE.notify_all();
    refresh_glass_island_timer();
    true
}

/// The pause and reset buttons of the timer row. `false` when no round runs, so the command
/// belongs to the clock widget.
pub(crate) fn focus_command(cmd: IslandTimerCommand) -> bool {
    if cmd == IslandTimerCommand::Reset {
        return stop_focus_timer();
    }
    let mut state = lock(&STATE);
    let Some(focus) = state.focus.as_mut() else {
        return false;
    };
    focus.toggle_pause(Instant::now());
    drop(state);
    WAKE.notify_all();
    refresh_glass_island_timer();
    true
}

/// For shutdown, after `stop_focus_timer`: the thread must not outlive the island it reports to.
pub(crate) fn join_focus_thread() {
    let thread = lock(&STATE).thread.take();
    if thread.is_some_and(|t| t.join().is_err()) {
        glass_core::logging::log_msg(
            glass_core::config::LogLevel::Error,
            "focus",
            "timer thread did not end cleanly",
        );
    }
}

fn run() {
    let mut state = lock(&STATE);
    loop {
        let now = Instant::now();
        let Some(focus) = state.focus.as_mut() else {
            break;
        };
        // An island that was switched off has nowhere to show or stop the round.
        if !is_glass_island_enabled() {
            let ended = state.focus.take();
            drop(state);
            if let Some(focus) = ended {
                resume_music(&focus);
            }
            state = lock(&STATE);
            continue;
        }
        let step = focus.advance(now);
        let round = focus.started;
        let ended = match step {
            Some(Step::Done) => state.focus.take(),
            _ => None,
        };
        drop(state);
        match step {
            Some(Step::BreakStarted) => pause_music(round),
            Some(Step::Done) => {
                if let Some(focus) = &ended {
                    resume_music(focus);
                }
            }
            None => {}
        }
        if let Some(step) = step {
            post_notice(match step {
                Step::BreakStarted => "island.focus_over",
                Step::Done => "island.break_over",
            });
        }
        refresh_glass_island_timer();
        state = lock(&STATE);
        // Read after the lock is back: a button pressed meanwhile has already notified.
        let Some(focus) = state.focus.as_ref() else {
            break;
        };
        // Wake at the next whole second of the countdown; a paused round waits for a button.
        let wait = focus.since.map(|_| {
            let left = focus.remaining(Instant::now()).as_millis() as u64;
            // Nothing left: the phase ended while the lock was away, so do not sleep on it.
            Duration::from_millis(match (left, left % 1000) {
                (0, _) => 0,
                (_, 0) => 1000,
                (_, ms) => ms,
            })
        });
        state = match wait {
            Some(wait) => {
                WAKE.wait_timeout(state, wait)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
            None => WAKE.wait(state).unwrap_or_else(PoisonError::into_inner),
        };
    }
    state.thread_alive = false;
    drop(state);
    refresh_glass_island_timer();
}

fn post_notice(key: &'static str) {
    *lock(&NOTICE) = Some(key);
    if let Some(wake) = *lock(&WAKER) {
        wake();
    }
}

/// Pauses what plays now. Only a player that did pause is started again.
fn pause_music(round: Instant) {
    let Some(media) = latest_glass_island_media().filter(|m| m.is_playing && m.play_pause_enabled)
    else {
        return;
    };
    let player = media.source_app.clone();
    let on_done = move |paused: bool| {
        if paused && !remember_paused(&mut lock(&STATE).focus, round, &player) {
            // The round ended before the player answered.
            play_again(&player);
        }
    };
    control_media_session_async_notify(
        &media.source_app,
        MediaControlCmd::Pause,
        Some(Box::new(on_done)),
    );
}

/// `false` when the round that asked for the pause is over.
fn remember_paused(focus: &mut Option<Focus>, round: Instant, player: &str) -> bool {
    let Some(focus) = focus.as_mut().filter(|f| f.started == round) else {
        return false;
    };
    focus.paused_player = Some(player.to_string());
    true
}

fn resume_music(focus: &Focus) {
    if let Some(player) = &focus.paused_player {
        play_again(player);
    }
}

/// Not when another player is on now. `Play` cannot stop music the user started again.
fn play_again(player: &str) {
    if latest_glass_island_media().is_none_or(|m| !m.is_playing || m.source_app == player) {
        control_media_session_async(player, MediaControlCmd::Play);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_the_island_off_ends_a_paused_round() {
        let mut focus = Focus::new(Instant::now());
        focus.toggle_pause(Instant::now());
        lock(&STATE).focus = Some(focus);
        crate::apply_glass_island_config(false, &Default::default(), false, true);
        assert!(!focus_timer_active());

        // So does hiding the timers: the row with the buttons is gone.
        lock(&STATE).focus = Some(Focus::new(Instant::now()));
        let mut cfg = glass_core::config::GlassIslandConfig::default();
        crate::set_glass_island_config_snapshot(cfg.clone());
        assert!(focus_timer_active());
        cfg.show_timers = false;
        crate::set_glass_island_config_snapshot(cfg);
        assert!(!focus_timer_active());
    }

    #[test]
    fn a_pause_confirmed_after_the_round_belongs_to_nobody() {
        let start = Instant::now();
        let mut focus = Some(Focus::new(start));
        assert!(focus.as_ref().unwrap().paused_player.is_none());
        assert!(remember_paused(&mut focus, start, "player"));
        assert_eq!(
            focus.as_ref().unwrap().paused_player.as_deref(),
            Some("player")
        );
        let mut next = Some(Focus::new(start + Duration::from_secs(1)));
        assert!(!remember_paused(&mut next, start, "player"));
        assert!(next.unwrap().paused_player.is_none());
        assert!(!remember_paused(&mut None, start, "player"));
    }

    #[test]
    fn a_round_goes_from_work_to_break_and_a_pause_does_not_count() {
        let start = Instant::now();
        let mut focus = Focus::new(start);
        let minute = Duration::from_secs(60);

        focus.toggle_pause(start + minute * 10);
        assert_eq!(focus.advance(start + minute * 60), None);
        focus.toggle_pause(start + minute * 60);
        assert_eq!(focus.snapshot(start + minute * 60).display_secs, 15 * 60);

        assert_eq!(focus.advance(start + minute * 74), None);
        assert_eq!(focus.advance(start + minute * 75), Some(Step::BreakStarted));
        assert_eq!(focus.snapshot(start + minute * 75).total_secs, 5 * 60);
        assert_eq!(focus.advance(start + minute * 80), Some(Step::Done));
    }
}
