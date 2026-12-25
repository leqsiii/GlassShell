//! Pauses the players when an earbud comes out and resumes them when it goes back.
//! One worker thread, started by the first change: with the feature off there is none.

use crate::com_guard::{ensure_process_mta_alive, ComApartmentGuard};
use crate::system_info::list_audio_output_devices;
use glass_core::config::LogLevel;
use glass_core::logging::log_msg;
use glass_core::EarPause;
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

/// A change in the number of buds worn, and the name Windows gives the earphones.
struct Change {
    before: u8,
    after: u8,
    device_name: String,
}

static WORKER: Mutex<Option<(Sender<Change>, JoinHandle<()>)>> = Mutex::new(None);
/// Workers told to stop that may still be talking to a player.
static STOPPING: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Forgets what was paused and lets the worker end. Never blocks.
pub fn stop_ear_pause() {
    let Some((tx, handle)) = WORKER.lock().ok().and_then(|mut g| g.take()) else {
        return;
    };
    drop(tx);
    if let Ok(mut stopping) = STOPPING.lock() {
        stopping.retain(|h| !h.is_finished());
        stopping.push(handle);
    }
}

/// Exit only: waits, bounded, for the workers to leave COM.
pub fn shutdown_ear_pause() {
    stop_ear_pause();
    let Ok(mut stopping) = STOPPING.lock() else {
        return;
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    for handle in stopping.drain(..) {
        while !handle.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if !handle.is_finished() {
            log_msg(LogLevel::Warn, "ear", "A player did not answer before exit");
        } else if handle.join().is_err() {
            log_msg(LogLevel::Warn, "ear", "The worker had panicked");
        }
    }
}

/// Cheap to call from the UI thread: the work happens on `glass-ear-pause`.
pub fn on_worn_change(before: u8, after: u8, device_name: &str) {
    let Ok(mut slot) = WORKER.lock() else {
        return;
    };
    if slot.is_none() {
        let (tx, rx) = channel::<Change>();
        let spawned = std::thread::Builder::new()
            .name("glass-ear-pause".into())
            .spawn(move || {
                if !ensure_process_mta_alive() {
                    log_msg(LogLevel::Warn, "ear", "No process MTA");
                }
                let _com = match ComApartmentGuard::init_mta() {
                    Ok(com) => com,
                    Err(e) => {
                        log_msg(LogLevel::Warn, "ear", &format!("No COM: {e}"));
                        return;
                    }
                };
                let mut state = EarPause::default();
                for change in rx {
                    if let Err(e) = apply(&mut state, &change) {
                        log_msg(LogLevel::Warn, "ear", &format!("Player control: {e}"));
                    }
                }
            });
        match spawned {
            Ok(handle) => *slot = Some((tx, handle)),
            Err(e) => log_msg(LogLevel::Warn, "ear", &format!("No worker: {e}")),
        }
    }
    if let Some((tx, _)) = slot.as_ref() {
        let sent = tx.send(Change {
            before,
            after,
            device_name: device_name.to_string(),
        });
        if sent.is_err() {
            *slot = None;
        }
    }
}

/// Sound must be going to these earphones: taking a bud out while the speakers play pauses nothing.
fn plays_through(device_name: &str) -> bool {
    !device_name.is_empty()
        && list_audio_output_devices()
            .iter()
            .any(|d| d.is_default && names_endpoint(&d.name, device_name))
}

/// Endpoints read like `Headphones (2- AirPods Hands-Free)`: the device name must be the whole
/// name, so `AirPods` does not match `AirPods Pro`.
fn names_endpoint(endpoint: &str, device: &str) -> bool {
    endpoint.match_indices(device).any(|(at, _)| {
        let (before, after) = (&endpoint[..at], &endpoint[at + device.len()..]);
        (before.is_empty() || before.ends_with('(') || before.ends_with("- "))
            && (after.is_empty()
                || [")", " Hands-Free", " Stereo", " - "]
                    .iter()
                    .any(|end| after.starts_with(end)))
    })
}

/// One broken player is logged and skipped, so the others still count.
fn sessions_with(status: Status) -> windows::core::Result<Vec<(String, Session)>> {
    let list = Manager::RequestAsync()?.get()?.GetSessions()?;
    let mut out = Vec::new();
    for i in 0..list.Size()?.min(24) {
        let read = list.GetAt(i).and_then(|session| {
            if session.GetPlaybackInfo()?.PlaybackStatus()? != status {
                return Ok(None);
            }
            Ok(Some((session.SourceAppUserModelId()?.to_string(), session)))
        });
        match read {
            Ok(found) => out.extend(found),
            Err(e) => log_msg(LogLevel::Warn, "ear", &format!("Player not read: {e}")),
        }
    }
    Ok(out)
}

fn apply(state: &mut EarPause, change: &Change) -> windows::core::Result<()> {
    if change.after < change.before {
        if !plays_through(&change.device_name) {
            return Ok(());
        }
        let mut paused = Vec::new();
        for (id, session) in sessions_with(Status::Playing)? {
            match session.TryPauseAsync().and_then(|op| op.get()) {
                Ok(true) => paused.push(id),
                Ok(false) => {}
                Err(e) => log_msg(LogLevel::Warn, "ear", &format!("Player not paused: {e}")),
            }
        }
        state.paused(paused, change.before, Instant::now());
    } else {
        // Sound moved to the speakers meanwhile: resuming would play out loud.
        if !plays_through(&change.device_name) {
            return Ok(());
        }
        let ids = state.take_resume(change.after, Instant::now());
        if ids.is_empty() {
            return Ok(());
        }
        // Still paused only: a player the user has started or closed is left alone.
        for (id, session) in sessions_with(Status::Paused)? {
            if !ids.contains(&id) {
                continue;
            }
            match session.TryPlayAsync().and_then(|op| op.get()) {
                Ok(true) => {}
                Ok(false) => log_msg(LogLevel::Info, "ear", "A player refused to resume"),
                Err(e) => log_msg(LogLevel::Warn, "ear", &format!("Player not resumed: {e}")),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::names_endpoint;

    #[test]
    fn matches_the_whole_device_name_only() {
        assert!(names_endpoint("Headphones (AirPods)", "AirPods"));
        assert!(names_endpoint("Headset (2- AirPods Hands-Free)", "AirPods"));
        assert!(!names_endpoint("Headphones (AirPods Pro)", "AirPods"));
        assert!(!names_endpoint("Speakers (Realtek Audio)", "AirPods"));
    }
}
