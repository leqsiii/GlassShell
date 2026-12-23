//! Event-driven CoreAudio volume/mute & default-device rebind listener (0% idle CPU, zero polling).
//!
//! Subscribes to Windows CoreAudio `IAudioEndpointVolumeCallback` on the active default render
//! endpoint (`eRender`, `eMultimedia`) AND `IMMNotificationClient` so plugging/unplugging
//! headphones (such as AirPods) automatically rebinds the volume callback to the new default
//! audio endpoint. Suppresses GlassShell-initiated adjustments cleanly via both the CoreAudio
//! `guidEventContext` (`GLASSSHELL_AUDIO_EVENT_CTX`) and a short monotonic timestamp guard.

use crate::com_guard::ComApartmentGuard;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{implement, GUID, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, E_FAIL, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW};

/// Dedicated CoreAudio event-context GUID passed by GlassShell's own volume/mute mutations so
/// `IAudioEndpointVolumeCallback::OnNotify` suppresses self-originated echoes reliably.
pub const GLASSSHELL_AUDIO_EVENT_CTX: GUID =
    GUID::from_u128(0x6D4A_81E4_92C1_4E72_9B53_47F1_C2A8_93D0);

const LOCAL_SUPPRESS_WINDOW_MS: u64 = 320;
const HARDWARE_EVENT_FLAG_VALID: u32 = 1 << 16;
const HARDWARE_EVENT_FLAG_MUTED: u32 = 1 << 8;

static MONO_EPOCH: OnceLock<Instant> = OnceLock::new();
static LOCAL_VOL_SUPPRESS_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static LOCAL_VOL_SUPPRESS_PACKED: AtomicU32 = AtomicU32::new(0);
static LOCAL_BRIGHT_SUPPRESS_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static LATEST_HW_VOLUME_PACKED: AtomicU32 = AtomicU32::new(0);

#[inline]
fn monotonic_ms() -> u64 {
    MONO_EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// Records that GlassShell itself initiated a volume or mute change (Top Bar wheel, Control
/// Center slider, Sound flyout) so the CoreAudio hardware listener suppresses duplicate pills.
pub fn note_local_volume_change(pct: u8, muted: bool) {
    let packed = HARDWARE_EVENT_FLAG_VALID
        | if muted { HARDWARE_EVENT_FLAG_MUTED } else { 0 }
        | (pct.min(100) as u32);
    LOCAL_VOL_SUPPRESS_PACKED.store(packed, Ordering::Release);
    LOCAL_VOL_SUPPRESS_UNTIL_MS.store(
        monotonic_ms().saturating_add(LOCAL_SUPPRESS_WINDOW_MS),
        Ordering::Release,
    );
}

/// Records that GlassShell itself initiated a brightness change (Top Bar wheel, Control Center
/// slider) so `GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS` suppresses duplicate status pills.
pub fn note_local_brightness_change(_pct: u8) {
    LOCAL_BRIGHT_SUPPRESS_UNTIL_MS.store(monotonic_ms().saturating_add(450), Ordering::Release);
}

/// Returns `true` when an incoming Windows brightness broadcast matches a recent GlassShell write.
pub fn should_suppress_local_brightness() -> bool {
    monotonic_ms() <= LOCAL_BRIGHT_SUPPRESS_UNTIL_MS.load(Ordering::Acquire)
}

/// Consumes the latest hardware-originated `(volume_pct, muted)` update pushed by CoreAudio.
pub fn take_latest_hardware_volume() -> Option<(u8, bool)> {
    let packed = LATEST_HW_VOLUME_PACKED.swap(0, Ordering::AcqRel);
    if (packed & HARDWARE_EVENT_FLAG_VALID) == 0 {
        return None;
    }
    let pct = (packed & 0xFF).min(100) as u8;
    let muted = (packed & HARDWARE_EVENT_FLAG_MUTED) != 0;
    Some((pct, muted))
}

/// Pure, deterministic state machine governing default-device rebinds, self-originated event
/// suppression, and duplicate `(pct, muted)` coalescing.
#[derive(Debug, Default)]
pub struct AudioRebindTracker {
    bound_device_id: Option<String>,
    rebind_count: u64,
    last_emitted: Option<(u8, bool)>,
    local_suppress_until: Option<Instant>,
}

impl AudioRebindTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bound_device_id(&self) -> Option<&str> {
        self.bound_device_id.as_deref()
    }

    pub fn rebind_count(&self) -> u64 {
        self.rebind_count
    }

    /// Marks a local GlassShell volume change to guard against drivers that omit `guidEventContext`.
    pub fn note_local_change(&mut self, now: Instant) {
        self.local_suppress_until = Some(now + Duration::from_millis(LOCAL_SUPPRESS_WINDOW_MS));
    }

    /// Evaluates whether a default render endpoint change requires unbinding the old endpoint
    /// and rebinding `IAudioEndpointVolumeCallback` to `new_device_id`.
    pub fn on_default_device_changed(&mut self, new_device_id: Option<&str>) -> bool {
        let norm = new_device_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        if norm == self.bound_device_id {
            return false;
        }
        self.bound_device_id = norm;
        self.rebind_count = self.rebind_count.saturating_add(1);
        // Reset last_emitted on device switch so the first hardware press on AirPods/speakers emits cleanly.
        self.last_emitted = None;
        true
    }

    /// Decides whether an incoming `IAudioEndpointVolumeCallback::OnNotify` event should surface
    /// a hardware status update.
    pub fn should_emit(&mut self, pct: u8, muted: bool, event_ctx: GUID, now: Instant) -> bool {
        let clamped_pct = pct.min(100);
        if event_ctx == GLASSSHELL_AUDIO_EVENT_CTX {
            self.last_emitted = Some((clamped_pct, muted));
            return false;
        }
        if let Some(until) = self.local_suppress_until {
            if now <= until {
                self.last_emitted = Some((clamped_pct, muted));
                return false;
            }
        }
        if self.last_emitted == Some((clamped_pct, muted)) {
            return false;
        }
        self.last_emitted = Some((clamped_pct, muted));
        true
    }
}

struct OwnedKernelEvent(isize);
impl OwnedKernelEvent {
    #[inline]
    fn as_handle(&self) -> HANDLE {
        HANDLE(self.0 as *mut _)
    }
}
impl Drop for OwnedKernelEvent {
    fn drop(&mut self) {
        if self.0 != 0 && self.0 != -1 {
            // SAFETY: Closes owned kernel event created via `CreateEventW`.
            unsafe {
                let _ = CloseHandle(self.as_handle());
            }
            self.0 = 0;
        }
    }
}

struct SharedAudioCbState {
    notify_hwnd: isize,
    notify_msg: u32,
    alive: AtomicBool,
    rebind_event_raw: usize,
    tracker: Mutex<AudioRebindTracker>,
}

#[implement(IAudioEndpointVolumeCallback)]
struct EndpointVolumeCb {
    shared: Arc<SharedAudioCbState>,
}

#[allow(non_snake_case)]
impl IAudioEndpointVolumeCallback_Impl for EndpointVolumeCb_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if pnotify.is_null() || !self.shared.alive.load(Ordering::Acquire) {
                return Ok(());
            }
            // SAFETY: CoreAudio passes a valid `AUDIO_VOLUME_NOTIFICATION_DATA` pointer for the callback duration.
            let (scalar, muted, ctx) = unsafe {
                let data = &*pnotify;
                (
                    data.fMasterVolume,
                    data.bMuted.as_bool(),
                    data.guidEventContext,
                )
            };
            if !scalar.is_finite() {
                return Ok(());
            }
            let pct = (scalar.clamp(0.0, 1.0) * 100.0).round() as u8;
            let now = Instant::now();
            let suppress_local =
                monotonic_ms() <= LOCAL_VOL_SUPPRESS_UNTIL_MS.load(Ordering::Acquire);
            let should_emit = if let Ok(mut tr) = self.shared.tracker.lock() {
                if suppress_local {
                    tr.note_local_change(now);
                }
                tr.should_emit(pct, muted, ctx, now)
            } else {
                false
            };
            if !should_emit {
                return Ok(());
            }
            let packed = HARDWARE_EVENT_FLAG_VALID
                | if muted { HARDWARE_EVENT_FLAG_MUTED } else { 0 }
                | (pct as u32);
            LATEST_HW_VOLUME_PACKED.store(packed, Ordering::Release);
            let raw = self.shared.notify_hwnd;
            if raw != 0 {
                // SAFETY: `IsWindow` validates target HWND before asynchronous `PostMessageW`.
                unsafe {
                    let h = HWND(raw as *mut _);
                    if IsWindow(h).as_bool() {
                        let _ = PostMessageW(h, self.shared.notify_msg, WPARAM(0), LPARAM(0));
                    }
                }
            }
            Ok(())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }
}

#[implement(IMMNotificationClient)]
struct DefaultDeviceCb {
    shared: Arc<SharedAudioCbState>,
}

#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for DefaultDeviceCb_Impl {
    fn OnDeviceStateChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _dwnewstate: DEVICE_STATE,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        pwstrdefaultdeviceid: &PCWSTR,
    ) -> windows::core::Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if !self.shared.alive.load(Ordering::Acquire) {
                return Ok(());
            }
            if flow == eRender && role == eMultimedia {
                // SAFETY: CoreAudio provides a null-terminated UTF-16 string or null pointer.
                let dev_id = if pwstrdefaultdeviceid.is_null() {
                    None
                } else {
                    unsafe { pwstrdefaultdeviceid.to_string().ok() }
                };
                let need_rebind = self
                    .shared
                    .tracker
                    .lock()
                    .map(|mut tr| tr.on_default_device_changed(dev_id.as_deref()))
                    .unwrap_or(true);
                if need_rebind && self.shared.rebind_event_raw != 0 {
                    // SAFETY: `rebind_event_raw` is valid for the lifetime of the worker thread.
                    unsafe {
                        let _ = SetEvent(HANDLE(self.shared.rebind_event_raw as *mut _));
                    }
                }
            }
            Ok(())
        }))
        .unwrap_or_else(|_| Err(windows::core::Error::from(E_FAIL)))
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

fn read_device_id(enumerator: &IMMDeviceEnumerator) -> Option<(IAudioEndpointVolume, String)> {
    // SAFETY: Runs inside an initialized MTA COM apartment on `glass-audio-events`.
    unsafe {
        let dev = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;
        let id_pw = dev.GetId().ok()?;
        let id_str = id_pw.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id_pw.0 as *const _));
        let ep = dev
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()?;
        Some((ep, id_str))
    }
}

/// Event-driven CoreAudio hardware volume & default-device monitor (0% idle CPU, zero polling).
pub struct HardwareAudioMonitor {
    alive: Arc<AtomicBool>,
    stop_event: OwnedKernelEvent,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl HardwareAudioMonitor {
    /// Starts the zero-polling CoreAudio listener thread posting `notify_msg` to `notify_hwnd`
    /// whenever an external volume or mute change occurs on the active default render endpoint.
    pub fn start(notify_hwnd: isize, notify_msg: u32) -> Option<Self> {
        if notify_hwnd == 0 {
            return None;
        }
        // SAFETY: Creates two unnamed auto-reset kernel events owned cleanly by RAII wrappers.
        let (stop_ev, rebind_ev) = unsafe {
            let s = CreateEventW(None, true, false, None).ok()?;
            let r = match CreateEventW(None, false, false, None) {
                Ok(ev) => ev,
                Err(_) => {
                    let _ = CloseHandle(s);
                    return None;
                }
            };
            (
                OwnedKernelEvent(s.0 as isize),
                OwnedKernelEvent(r.0 as isize),
            )
        };
        let stop_raw = stop_ev.0 as usize;
        let rebind_raw = rebind_ev.0 as usize;
        let alive = Arc::new(AtomicBool::new(true));
        let shared = Arc::new(SharedAudioCbState {
            notify_hwnd,
            notify_msg,
            alive: AtomicBool::new(true),
            rebind_event_raw: rebind_raw,
            tracker: Mutex::new(AudioRebindTracker::new()),
        });
        let alive_worker = alive.clone();

        let thread_res = std::thread::Builder::new()
            .name("glass-audio-events".into())
            .spawn(move || {
                let _rebind_guard = rebind_ev;
                let Ok(_com) = ComApartmentGuard::init_mta() else {
                    return;
                };
                // SAFETY: Initializes CoreAudio enumerator + callbacks inside MTA apartment and
                // unregisters every callback cleanly before thread exit.
                unsafe {
                    let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(
                        &MMDeviceEnumerator,
                        None,
                        CLSCTX_ALL,
                    ) else {
                        return;
                    };
                    let dev_cb: IMMNotificationClient = DefaultDeviceCb {
                        shared: shared.clone(),
                    }
                    .into();
                    let _ = enumerator.RegisterEndpointNotificationCallback(&dev_cb);

                    let vol_cb: IAudioEndpointVolumeCallback = EndpointVolumeCb {
                        shared: shared.clone(),
                    }
                    .into();

                    let mut bound_ep: Option<IAudioEndpointVolume> = None;
                    let bind_current = |ep_slot: &mut Option<IAudioEndpointVolume>| {
                        if let Some(old) = ep_slot.take() {
                            let _ = old.UnregisterControlChangeNotify(&vol_cb);
                        }
                        if let Some((ep, id_str)) = read_device_id(&enumerator) {
                            if let Ok(mut tr) = shared.tracker.lock() {
                                tr.bound_device_id = Some(id_str);
                                if let (Ok(lv), Ok(mt)) =
                                    (ep.GetMasterVolumeLevelScalar(), ep.GetMute())
                                {
                                    let p = (lv.clamp(0.0, 1.0) * 100.0).round() as u8;
                                    tr.last_emitted = Some((p, mt.as_bool()));
                                }
                            }
                            if ep.RegisterControlChangeNotify(&vol_cb).is_ok() {
                                *ep_slot = Some(ep);
                            }
                        }
                    };
                    bind_current(&mut bound_ep);

                    let handles = [HANDLE(stop_raw as *mut _), HANDLE(rebind_raw as *mut _)];
                    while alive_worker.load(Ordering::Acquire) {
                        let wr = WaitForMultipleObjects(&handles, false, INFINITE);
                        if wr == WAIT_OBJECT_0 {
                            break;
                        }
                        if wr.0 == WAIT_OBJECT_0.0 + 1 {
                            bind_current(&mut bound_ep);
                        } else {
                            break;
                        }
                    }

                    shared.alive.store(false, Ordering::Release);
                    if let Some(old) = bound_ep.take() {
                        let _ = old.UnregisterControlChangeNotify(&vol_cb);
                    }
                    let _ = enumerator.UnregisterEndpointNotificationCallback(&dev_cb);
                }
            });

        match thread_res {
            Ok(handle) => Some(Self {
                alive,
                stop_event: stop_ev,
                handle: Some(handle),
            }),
            Err(_) => None,
        }
    }
}

impl Drop for HardwareAudioMonitor {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        if self.stop_event.0 != 0 && self.stop_event.0 != -1 {
            // SAFETY: Signals shutdown event so the worker exits `WaitForMultipleObjects` immediately.
            unsafe {
                let _ = SetEvent(self.stop_event.as_handle());
            }
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_rebind_tracker_rebinds_on_device_switch_and_suppresses_local_echoes() {
        let mut tr = AudioRebindTracker::new();
        let t0 = Instant::now();

        // Initial bind to built-in speakers.
        assert!(tr.on_default_device_changed(Some("{0.0.0.00000000}.{speakers}")));
        assert_eq!(tr.rebind_count(), 1);
        // Same device notification is a no-op.
        assert!(!tr.on_default_device_changed(Some("{0.0.0.00000000}.{speakers}")));
        assert_eq!(tr.rebind_count(), 1);

        // External hardware key press (foreign GUID) emits cleanly, duplicate value coalesces.
        let foreign_ctx = GUID::from_u128(0x1111_2222_3333_4444_5555_6666_7777_8888);
        assert!(tr.should_emit(68, false, foreign_ctx, t0));
        assert!(!tr.should_emit(68, false, foreign_ctx, t0 + Duration::from_millis(20)));
        assert!(tr.should_emit(70, false, foreign_ctx, t0 + Duration::from_millis(40)));

        // GlassShell Top Bar scroll wheel uses `GLASSSHELL_AUDIO_EVENT_CTX` -> suppressed!
        assert!(!tr.should_emit(
            72,
            false,
            GLASSSHELL_AUDIO_EVENT_CTX,
            t0 + Duration::from_millis(50)
        ));

        // Timestamp fallback guard also suppresses driver echo within window.
        tr.note_local_change(t0 + Duration::from_millis(100));
        assert!(!tr.should_emit(74, false, foreign_ctx, t0 + Duration::from_millis(200)));
        // After window expires, hardware keys emit again.
        assert!(tr.should_emit(76, false, foreign_ctx, t0 + Duration::from_millis(600)));

        // Plugging in AirPods triggers default-device rebind and clears duplicate cache.
        assert!(tr.on_default_device_changed(Some("{0.0.0.00000000}.{airpods-pro}")));
        assert_eq!(tr.rebind_count(), 2);
        assert_eq!(tr.bound_device_id(), Some("{0.0.0.00000000}.{airpods-pro}"));
        assert!(tr.should_emit(76, false, foreign_ctx, t0 + Duration::from_millis(700)));
    }
}
