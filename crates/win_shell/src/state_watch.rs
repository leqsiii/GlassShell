//! Event-driven watcher for system switches that Windows changes without telling the shell:
//! night light, airplane mode, the Wi-Fi / Bluetooth radios and the wallpaper. Zero polling: one thread sleeps
//! on registry change events and `Radio.StateChanged`.

use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use glass_core::logging::log_msg;
use glass_core::LogLevel;
use windows::core::{w, IInspectable, PCWSTR};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_SUCCESS, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{
    RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
};
use windows::Win32::System::Threading::{
    CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Airplane mode flips the registry first and the radios a moment later: wait until the changes
/// stop arriving before reading, so one user action is reported once.
const SETTLE_MS: u32 = 700;

const NIGHT_LIGHT_KEY: PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate"
);
const RADIO_KEY: PCWSTR = w!(r"SYSTEM\CurrentControlSet\Control\RadioManagement");
const WALLPAPER_KEY: PCWSTR = w!(r"Control Panel\Desktop");

/// `None` means the state cannot be read on this machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SystemToggles {
    pub night_light: Option<bool>,
    pub airplane: Option<bool>,
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

/// One switch that moved between two readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleChange {
    NightLight(bool),
    Airplane(bool),
    Wifi(bool),
    Bluetooth(bool),
}

/// Lists what changed. Airplane mode drags both radios with it, so it is reported alone.
pub fn toggle_changes(old: SystemToggles, new: SystemToggles) -> Vec<ToggleChange> {
    fn moved(a: Option<bool>, b: Option<bool>) -> Option<bool> {
        match (a, b) {
            (Some(a), Some(b)) if a != b => Some(b),
            _ => None,
        }
    }
    let mut out = Vec::new();
    if let Some(on) = moved(old.night_light, new.night_light) {
        out.push(ToggleChange::NightLight(on));
    }
    if let Some(on) = moved(old.airplane, new.airplane) {
        out.push(ToggleChange::Airplane(on));
        return out;
    }
    if let Some(on) = moved(old.wifi, new.wifi) {
        out.push(ToggleChange::Wifi(on));
    }
    if let Some(on) = moved(old.bluetooth, new.bluetooth) {
        out.push(ToggleChange::Bluetooth(on));
    }
    out
}

pub(crate) struct Event(HANDLE);

// SAFETY: An event handle may be waited on and signalled from any thread; only `Drop` closes it.
unsafe impl Send for Event {}
// SAFETY: As above; `&Event` only signals or reads the handle value.
unsafe impl Sync for Event {}

impl Event {
    pub(crate) fn new() -> Option<Self> {
        // SAFETY: Unnamed auto-reset event, closed by `Drop`.
        unsafe { CreateEventW(None, false, false, None).ok().map(Self) }
    }

    pub(crate) fn set(raw: isize) {
        // SAFETY: Signalling a handle; a stale one only makes the call fail.
        if unsafe { SetEvent(HANDLE(raw as *mut _)) }.is_err() {
            log_msg(LogLevel::Debug, "toggles", "could not signal the watcher");
        }
    }

    pub(crate) fn raw(&self) -> isize {
        self.0 .0 as isize
    }

    pub(crate) fn handle(&self) -> HANDLE {
        self.0
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: Closes the handle this wrapper owns.
        if unsafe { CloseHandle(self.0) }.is_err() {
            log_msg(
                LogLevel::Debug,
                "toggles",
                "could not close a watcher event",
            );
        }
    }
}

pub(crate) struct Key(HKEY);

impl Key {
    pub(crate) fn open(root: HKEY, path: PCWSTR) -> Option<Self> {
        let mut key = HKEY::default();
        // SAFETY: Opens a key for change notifications only; closed by `Drop`.
        let rc = unsafe { RegOpenKeyExW(root, path, 0, KEY_NOTIFY, &mut key) };
        (rc == ERROR_SUCCESS).then_some(Self(key))
    }

    pub(crate) fn arm(&self, event: &Event) {
        // SAFETY: Both handles outlive the watcher loop that re-arms them.
        let rc = unsafe {
            RegNotifyChangeKeyValue(
                self.0,
                true,
                REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME,
                event.0,
                true,
            )
        };
        if rc != ERROR_SUCCESS {
            log_msg(
                LogLevel::Warn,
                "toggles",
                &format!("registry watch failed: {}", rc.0),
            );
        }
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: Closes the key this wrapper owns.
        if unsafe { RegCloseKey(self.0) } != ERROR_SUCCESS {
            log_msg(LogLevel::Debug, "toggles", "could not close a watched key");
        }
    }
}

struct Radios(Vec<(Radio, Option<EventRegistrationToken>)>);

impl Radios {
    fn subscribe(signal: isize) -> Self {
        let radios = Radio::GetRadiosAsync().and_then(|op| op.get());
        let Ok(radios) = radios else {
            log_msg(LogLevel::Warn, "toggles", "radio list is not available");
            return Self(Vec::new());
        };
        let mut out = Vec::new();
        for i in 0..radios.Size().unwrap_or(0) {
            let Ok(radio) = radios.GetAt(i) else {
                continue;
            };
            let handler = TypedEventHandler::<Radio, IInspectable>::new(move |_, _| {
                Event::set(signal);
                Ok(())
            });
            let token = radio.StateChanged(&handler);
            if token.is_err() {
                log_msg(LogLevel::Warn, "toggles", "radio state events refused");
            }
            out.push((radio, token.ok()));
        }
        Self(out)
    }

    fn is_on(&self, kind: RadioKind) -> Option<bool> {
        let mut found = None;
        for (radio, _) in &self.0 {
            if radio.Kind().ok() == Some(kind) {
                let on = radio.State().ok() == Some(RadioState::On);
                found = Some(found.unwrap_or(false) || on);
            }
        }
        found
    }
}

impl Drop for Radios {
    fn drop(&mut self) {
        for (radio, token) in &self.0 {
            if let Some(token) = token {
                if radio.RemoveStateChanged(*token).is_err() {
                    log_msg(LogLevel::Debug, "toggles", "radio handler not removed");
                }
            }
        }
    }
}

fn read_toggles(radios: &Radios) -> SystemToggles {
    SystemToggles {
        night_light: crate::system_ops::is_night_light_enabled(),
        airplane: Some(crate::system_ops::is_airplane_mode_enabled()),
        wifi: radios.is_on(RadioKind::WiFi),
        bluetooth: radios.is_on(RadioKind::Bluetooth),
    }
}

/// Stops and joins the watcher thread on drop.
pub struct SystemToggleWatcher {
    stop: Event,
    pending: Arc<Mutex<Vec<ToggleChange>>>,
    thread: Option<JoinHandle<()>>,
}

impl SystemToggleWatcher {
    /// Posts `msg` to `notify_hwnd` whenever a watched switch changes, and `wallpaper_msg` for the
    /// wallpaper: `IDesktopWallpaper` changes it without a `WM_SETTINGCHANGE`.
    pub fn start(notify_hwnd: isize, msg: u32, wallpaper_msg: u32) -> Option<Self> {
        let stop = Event::new()?;
        let pending = Arc::new(Mutex::new(Vec::new()));
        let shared = Arc::clone(&pending);
        let stop_raw = stop.raw();
        let thread = std::thread::Builder::new()
            .name("glass-toggle-watch".into())
            .spawn(move || watch(stop_raw, notify_hwnd, [msg, wallpaper_msg], &shared))
            .ok()?;
        Some(Self {
            stop,
            pending,
            thread: Some(thread),
        })
    }

    /// Takes the changes seen since the last call, oldest first.
    pub fn drain(&self) -> Vec<ToggleChange> {
        std::mem::take(&mut *self.pending.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Drop for SystemToggleWatcher {
    fn drop(&mut self) {
        Event::set(self.stop.raw());
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                log_msg(LogLevel::Warn, "toggles", "watcher thread panicked");
            }
        }
    }
}

fn watch(stop_raw: isize, notify_hwnd: isize, msgs: [u32; 2], pending: &Mutex<Vec<ToggleChange>>) {
    // SAFETY: COM apartment for this thread, released after every WinRT object is dropped.
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
        log_msg(LogLevel::Warn, "toggles", "COM initialization failed");
        return;
    }
    watch_in_apartment(stop_raw, notify_hwnd, msgs, pending);
    // SAFETY: Pairs with the successful `CoInitializeEx` above.
    unsafe { CoUninitialize() };
}

fn watch_in_apartment(
    stop_raw: isize,
    notify_hwnd: isize,
    [msg, wallpaper_msg]: [u32; 2],
    pending: &Mutex<Vec<ToggleChange>>,
) {
    let notify = |msg: u32| {
        // SAFETY: Posting to the shell's listener window; no pointers are passed.
        let posted =
            unsafe { PostMessageW(HWND(notify_hwnd as *mut _), msg, WPARAM(0), LPARAM(0)) };
        if posted.is_err() {
            log_msg(LogLevel::Warn, "toggles", "could not notify the shell");
        }
    };
    let Some(changed) = Event::new() else {
        log_msg(LogLevel::Warn, "toggles", "no event for the watcher");
        return;
    };
    let keys: Vec<Key> = [
        Key::open(HKEY_CURRENT_USER, NIGHT_LIGHT_KEY),
        Key::open(HKEY_LOCAL_MACHINE, RADIO_KEY),
        Key::open(HKEY_CURRENT_USER, WALLPAPER_KEY),
    ]
    .into_iter()
    .flatten()
    .collect();
    // One event serves every source: what moved is found by comparing readings.
    for key in &keys {
        key.arm(&changed);
    }
    let radios = Radios::subscribe(changed.raw());
    let mut last = read_toggles(&radios);
    let mut last_wallpaper = crate::wallpaper::windows_wallpaper_mark();

    let handles = [HANDLE(stop_raw as *mut _), changed.0];
    loop {
        // SAFETY: Both handles are valid for the lifetime of the loop.
        if unsafe { WaitForMultipleObjects(&handles, false, INFINITE) }.0 != WAIT_OBJECT_0.0 + 1 {
            return;
        }
        // SAFETY: Same handle; returns as soon as a further change arrives.
        while unsafe { WaitForSingleObject(changed.0, SETTLE_MS) } == WAIT_OBJECT_0 {}
        // A registry notification fires once: re-arm before reading so no write is missed.
        for key in &keys {
            key.arm(&changed);
        }
        let wallpaper = crate::wallpaper::windows_wallpaper_mark();
        if wallpaper != last_wallpaper {
            last_wallpaper = wallpaper;
            notify(wallpaper_msg);
        }
        let now = read_toggles(&radios);
        let changes = toggle_changes(last, now);
        last = now;
        if changes.is_empty() {
            continue;
        }
        pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(changes);
        notify(msg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn airplane_mode_is_reported_alone_and_unknown_states_stay_silent() {
        let before = SystemToggles {
            night_light: None,
            airplane: Some(false),
            wifi: Some(true),
            bluetooth: Some(true),
        };
        let airplane = SystemToggles {
            night_light: Some(true),
            airplane: Some(true),
            wifi: Some(false),
            bluetooth: Some(false),
        };
        assert_eq!(
            toggle_changes(before, airplane),
            vec![ToggleChange::Airplane(true)]
        );
        let bt_off = SystemToggles {
            bluetooth: Some(false),
            ..before
        };
        assert_eq!(
            toggle_changes(before, bt_off),
            vec![ToggleChange::Bluetooth(false)]
        );
        assert!(toggle_changes(SystemToggles::default(), before).is_empty());
    }
}
