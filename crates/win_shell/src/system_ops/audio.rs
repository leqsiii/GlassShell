//! Master volume and the default microphone.

use super::*;

thread_local! {
    static AUDIO_ENUM: RefCell<Option<IMMDeviceEnumerator>> = const { RefCell::new(None) };
}

/// Releases thread-local COM Core Audio enumerators before `OleUninitialize` / `CoUninitialize`.
pub fn shutdown_audio_thread_locals() {
    AUDIO_ENUM.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            *g = None;
        }
    });
}

pub(super) fn with_audio_endpoint<T>(
    pick_device: impl Fn(&IMMDeviceEnumerator) -> windows::core::Result<IMMDevice>,
    f: impl Fn(&IAudioEndpointVolume) -> Option<T>,
) -> Option<T> {
    let Ok(com) = ComApartmentGuard::ensure_any() else {
        return None;
    };
    let res = {
        unsafe {
            let mut out = None;
            for attempt in 0..2 {
                let enumerator = if !com.owns_apartment() {
                    let (cached, old_to_drop) = AUDIO_ENUM.with(|cell| {
                        let Ok(mut guard) = cell.try_borrow_mut() else {
                            return (None, None);
                        };
                        if attempt == 1 {
                            (None, guard.take())
                        } else {
                            (guard.clone(), None)
                        }
                    });
                    // Drop any stale COM proxy strictly outside the `RefCell` borrow.
                    drop(old_to_drop);
                    if let Some(en) = cached {
                        Some(en)
                    } else {
                        let created = CoCreateInstance::<_, IMMDeviceEnumerator>(
                            &MMDeviceEnumerator,
                            None,
                            CLSCTX_ALL,
                        )
                        .ok();
                        if let Some(ref en) = created {
                            AUDIO_ENUM.with(|cell| {
                                if let Ok(mut guard) = cell.try_borrow_mut() {
                                    if guard.is_none() {
                                        *guard = Some(en.clone());
                                    }
                                }
                            });
                        }
                        created
                    }
                } else {
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()
                };
                let Some(enumerator) = enumerator else {
                    break;
                };
                if let Ok(device) = pick_device(&enumerator) {
                    if let Ok(endpoint) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                    {
                        out = f(&endpoint);
                        break;
                    }
                }
            }
            out
        }
    };
    drop(com);
    res
}

pub(super) fn with_default_audio_endpoint<T>(
    f: impl Fn(&IAudioEndpointVolume) -> Option<T>,
) -> Option<T> {
    with_audio_endpoint(
        |enumerator| unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) },
        f,
    )
}

/// Reads master output volume (`0.0..=1.0`, `is_muted`) via Windows Core Audio COM.
pub fn get_master_volume() -> Option<(f32, bool)> {
    with_default_audio_endpoint(|endpoint| unsafe {
        let level = endpoint.GetMasterVolumeLevelScalar().ok()?;
        let muted = endpoint.GetMute().ok()?.as_bool();
        Some((level.clamp(0.0, 1.0), muted))
    })
}

pub fn set_master_volume(level: f32) {
    let clamped = level.clamp(0.0, 1.0);
    let pct = (clamped * 100.0).round() as u8;
    crate::hardware_events::note_local_volume_change(pct, false);
    let _ = with_default_audio_endpoint(|endpoint| unsafe {
        let _ = endpoint.SetMasterVolumeLevelScalar(
            clamped,
            &crate::hardware_events::GLASSSHELL_AUDIO_EVENT_CTX,
        );
        Some(())
    });
}

pub fn toggle_master_mute() {
    let _ = with_default_audio_endpoint(|endpoint| unsafe {
        if let Ok(muted) = endpoint.GetMute() {
            let next = !muted.as_bool();
            let pct = endpoint
                .GetMasterVolumeLevelScalar()
                .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8)
                .unwrap_or(0);
            crate::hardware_events::note_local_volume_change(pct, next);
            let _ = endpoint.SetMute(next, &crate::hardware_events::GLASSSHELL_AUDIO_EVENT_CTX);
        }
        Some(())
    });
}

/// A key that changes the output volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeKey {
    Up,
    Down,
    Mute,
}

/// Percent per key press, the same as in Windows.
pub(super) const VOLUME_KEY_STEP: u8 = 2;

/// What a volume key makes of `(percent, muted)`. The keys walk an even grid and "up" also brings
/// the sound back, like in Windows.
pub(super) fn volume_after_key(pct: u8, muted: bool, key: VolumeKey) -> (u8, bool) {
    let step = VOLUME_KEY_STEP;
    let pct = pct.min(100);
    match key {
        VolumeKey::Up => ((pct / step * step + step).min(100), false),
        VolumeKey::Down => (pct.div_ceil(step).saturating_sub(1) * step, muted),
        VolumeKey::Mute => (pct, !muted),
    }
}

/// Does what the key asks for. Returns the new state, `None` when there is no output device.
pub fn press_volume_key(key: VolumeKey) -> Option<(u8, bool)> {
    with_default_audio_endpoint(|endpoint| {
        // SAFETY: calls on a live endpoint with a context that outlives them.
        unsafe {
            let own = &crate::hardware_events::GLASSSHELL_AUDIO_EVENT_CTX;
            let level = endpoint.GetMasterVolumeLevelScalar().ok()?;
            let was = (
                (level.clamp(0.0, 1.0) * 100.0).round() as u8,
                endpoint.GetMute().ok()?.as_bool(),
            );
            let next = volume_after_key(was.0, was.1, key);
            crate::hardware_events::note_local_volume_change(next.0, next.1);
            if next.0 != was.0 {
                endpoint
                    .SetMasterVolumeLevelScalar(f32::from(next.0) / 100.0, own)
                    .ok()?;
            }
            if next.1 != was.1 {
                endpoint.SetMute(next.1, own).ok()?;
            }
            Some(next)
        }
    })
}

pub(super) fn with_default_mic_endpoint<T>(
    f: impl Fn(&IAudioEndpointVolume) -> Option<T>,
) -> Option<T> {
    with_audio_endpoint(
        |enumerator| unsafe {
            enumerator
                .GetDefaultAudioEndpoint(eCapture, eCommunications)
                .or_else(|_| enumerator.GetDefaultAudioEndpoint(eCapture, eConsole))
        },
        f,
    )
}

/// Non-blocking cached mirror of the default microphone mute state (`0 = unknown, 1 = live, 2 = muted`).
pub(super) static CACHED_MIC_MUTED: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(0);

/// Returns the last known microphone mute state without touching COM (safe on UI render paths).
pub fn cached_mic_muted() -> Option<bool> {
    match CACHED_MIC_MUTED.load(std::sync::atomic::Ordering::Acquire) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// Reads default microphone input volume (`0.0..=1.0`, `is_muted`) via Core Audio `eCapture`.
pub fn get_master_mic_volume() -> Option<(f32, bool)> {
    let res = with_default_mic_endpoint(|endpoint| unsafe {
        let level = endpoint.GetMasterVolumeLevelScalar().ok()?;
        let muted = endpoint.GetMute().ok()?.as_bool();
        Some((level.clamp(0.0, 1.0), muted))
    });
    if let Some((_, muted)) = res {
        CACHED_MIC_MUTED.store(
            if muted { 2 } else { 1 },
            std::sync::atomic::Ordering::Release,
        );
    }
    res
}

pub fn set_master_mic_volume(level: f32) {
    let clamped = level.clamp(0.0, 1.0);
    let _ = with_default_mic_endpoint(|endpoint| unsafe {
        let _ = endpoint.SetMasterVolumeLevelScalar(clamped, std::ptr::null());
        if clamped > 0.001 {
            let _ = endpoint.SetMute(false, std::ptr::null());
            CACHED_MIC_MUTED.store(1, std::sync::atomic::Ordering::Release);
        }
        Some(())
    });
}

/// Sets default microphone mute explicitly and updates [`cached_mic_muted`].
pub fn set_master_mic_mute(muted: bool) -> bool {
    let ok = with_default_mic_endpoint(|endpoint| unsafe {
        endpoint.SetMute(muted, std::ptr::null()).ok()?;
        Some(())
    })
    .is_some();
    if ok {
        CACHED_MIC_MUTED.store(
            if muted { 2 } else { 1 },
            std::sync::atomic::Ordering::Release,
        );
    }
    ok
}

/// Toggles default microphone mute and returns the new muted state (`Some(true)` = muted).
pub fn toggle_master_mic_mute_returning() -> Option<bool> {
    let next = with_default_mic_endpoint(|endpoint| unsafe {
        let muted = endpoint.GetMute().ok()?.as_bool();
        let target = !muted;
        endpoint.SetMute(target, std::ptr::null()).ok()?;
        Some(target)
    });
    if let Some(m) = next {
        CACHED_MIC_MUTED.store(if m { 2 } else { 1 }, std::sync::atomic::Ordering::Release);
    }
    next
}

pub fn toggle_master_mic_mute() {
    let _ = toggle_master_mic_mute_returning();
}
