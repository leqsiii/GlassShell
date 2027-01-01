//! Read-only detection of the Windows 11 "Xbox mode" (Gaming Full Screen Experience).
//!
//! `gamemode.dll` only exists on recent Windows 11 builds and is exposed through the
//! `api-ms-win-gaming-experience-l1-1-0` API set. Everything is resolved at runtime so old
//! Windows versions and toolchains keep working: when the API set or any export is missing,
//! detection degrades to a silent no-op. This module never activates or changes the experience.
//!
//! All entry points assume the calling thread has initialized COM/OLE (STA), as the app does for
//! its UI thread (`OleInitialize(None)` in `crates/app/src/main.rs`). The notification callback
//! only posts a message; callers query [`gaming_fse_active`] on the UI thread receiving it.

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::OnceLock;

use glass_core::logging::log_msg;
use glass_core::LogLevel;
use windows::core::{s, w, HRESULT, PCSTR};
use windows::Win32::Foundation::{BOOL, HANDLE, HMODULE, HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const GAMING_EXPERIENCE_API_SET: PCSTR =
    PCSTR(c"api-ms-win-gaming-experience-l1-1-0".as_ptr().cast());

type FnIsApiSetImplemented = unsafe extern "system" fn(PCSTR) -> BOOL;
type FnIsGamingFseSupported = unsafe extern "system" fn() -> BOOL;
type FnIsGamingFseActive = unsafe extern "system" fn() -> BOOL;
type GamingFseChangeRoutine = unsafe extern "system" fn(*mut c_void);
type FnRegisterGamingFseChangeNotification =
    unsafe extern "system" fn(GamingFseChangeRoutine, *mut c_void, *mut HANDLE) -> HRESULT;
type FnUnregisterGamingFseChangeNotification = unsafe extern "system" fn(HANDLE);

struct GamingFseApi {
    _gamemode: HMODULE,
    is_supported: FnIsGamingFseSupported,
    is_active: FnIsGamingFseActive,
    register: FnRegisterGamingFseChangeNotification,
    unregister: FnUnregisterGamingFseChangeNotification,
}

// SAFETY: Loaded System32 DLL handle and exported function pointers stay valid for the process
// lifetime inside `OnceLock`. The caller must have initialized COM (STA) on the calling thread.
unsafe impl Send for GamingFseApi {}
unsafe impl Sync for GamingFseApi {}

static GAMING_FSE_API: OnceLock<Option<GamingFseApi>> = OnceLock::new();
static REGISTER_FAILURE_LOGGED: OnceLock<()> = OnceLock::new();

/// Runtime precheck: the API set is only present on Windows 11 builds that ship Xbox mode.
fn gaming_experience_api_set_present() -> bool {
    // SAFETY: `kernelbase.dll` is a loaded system module for the process lifetime; the export
    // name and contract name are NUL-terminated literals.
    let Ok(kernelbase) = (unsafe { GetModuleHandleW(w!("kernelbase.dll")) }) else {
        return false;
    };
    // SAFETY: exact export name resolved against a valid module handle.
    let Some(is_implemented) = (unsafe { GetProcAddress(kernelbase, s!("IsApiSetImplemented")) })
    else {
        return false;
    };
    // SAFETY: `IsApiSetImplemented` matches the documented `BOOL WINAPI IsApiSetImplemented(PCSTR)`
    // signature.
    let is_implemented: FnIsApiSetImplemented = unsafe {
        std::mem::transmute::<unsafe extern "system" fn() -> isize, FnIsApiSetImplemented>(
            is_implemented,
        )
    };
    // SAFETY: `GAMING_EXPERIENCE_API_SET` is a valid NUL-terminated ASCII contract name.
    unsafe { is_implemented(GAMING_EXPERIENCE_API_SET) }.as_bool()
}

fn load_gaming_fse_api() -> Option<&'static GamingFseApi> {
    GAMING_FSE_API
        .get_or_init(|| {
            if !gaming_experience_api_set_present() {
                return None;
            }
            // SAFETY: loads a System32 DLL only; the handle stays resident for the process lifetime
            // because a registered callback must keep the module loaded.
            let Ok(gamemode) = (unsafe {
                LoadLibraryExW(w!("gamemode.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            }) else {
                log_msg(
                    LogLevel::Warn,
                    "xbox_mode",
                    "gamemode.dll could not be loaded; Xbox mode detection disabled",
                );
                return None;
            };

            // SAFETY: valid module handle and NUL-terminated export names from `gamingexperience.h`.
            let exports = unsafe {
                (
                    GetProcAddress(gamemode, s!("IsGamingFullScreenExperienceSupported")),
                    GetProcAddress(gamemode, s!("IsGamingFullScreenExperienceActive")),
                    GetProcAddress(
                        gamemode,
                        s!("RegisterGamingFullScreenExperienceChangeNotification"),
                    ),
                    GetProcAddress(
                        gamemode,
                        s!("UnregisterGamingFullScreenExperienceChangeNotification"),
                    ),
                )
            };
            let (
                Some(is_supported),
                Some(is_active),
                Some(register),
                Some(unregister),
            ) = exports
            else {
                log_msg(
                    LogLevel::Warn,
                    "xbox_mode",
                    "gamemode.dll exports missing; Xbox mode detection disabled",
                );
                return None;
            };

            // SAFETY: each pointer came from `GetProcAddress` with the exact documented export name
            // and matches the declared `extern "system"` ABI.
            let (is_supported, is_active, register, unregister) = unsafe {
                (
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnIsGamingFseSupported>(
                        is_supported,
                    ),
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnIsGamingFseActive>(
                        is_active,
                    ),
                    std::mem::transmute::<
                        unsafe extern "system" fn() -> isize,
                        FnRegisterGamingFseChangeNotification,
                    >(register),
                    std::mem::transmute::<
                        unsafe extern "system" fn() -> isize,
                        FnUnregisterGamingFseChangeNotification,
                    >(unregister),
                )
            };

            Some(GamingFseApi {
                _gamemode: gamemode,
                is_supported,
                is_active,
                register,
                unregister,
            })
        })
        .as_ref()
}

fn supported_by(api: &GamingFseApi) -> bool {
    // SAFETY: `is_supported` is the resolved `IsGamingFullScreenExperienceSupported` export.
    unsafe { (api.is_supported)().as_bool() }
}

/// `true` when this Windows build ships the Xbox mode API and reports it as supported.
///
/// Callers must be on a COM-initialized thread (the app's STA UI thread after `OleInitialize`).
pub fn gaming_fse_supported() -> bool {
    let Some(api) = load_gaming_fse_api() else {
        return false;
    };
    supported_by(api)
}

fn active_from<F: FnOnce() -> bool>(api: Option<&GamingFseApi>, is_active: F) -> bool {
    let Some(api) = api else {
        return false;
    };
    if !supported_by(api) {
        return false;
    }
    is_active()
}

/// `true` only when Xbox mode is supported and currently active. Never calls the active export
/// on builds that do not support it.
///
/// Callers must be on a COM-initialized thread (the app's STA UI thread after `OleInitialize`).
pub fn gaming_fse_active() -> bool {
    let api = load_gaming_fse_api();
    active_from(api, || {
        // SAFETY: support was confirmed first and `is_active` is the resolved
        // `IsGamingFullScreenExperienceActive` export.
        unsafe { (api.unwrap().is_active)().as_bool() }
    })
}

#[repr(C)]
struct CallbackContext {
    hwnd: HWND,
    message: u32,
}

unsafe extern "system" fn gaming_fse_changed(context: *mut c_void) {
    // Callback runs on a system notification thread: never unwind across the boundary.
    let guarded = catch_unwind(AssertUnwindSafe(|| {
        if context.is_null() {
            return;
        }
        // SAFETY: `context` points to the boxed `CallbackContext` kept alive by
        // `GamingFseWatcher` until `UnregisterGamingFullScreenExperienceChangeNotification`.
        let ctx = unsafe { &*(context.cast::<CallbackContext>()) };
        // SAFETY: the message carries no pointers; failure cannot be logged safely here.
        let _ = unsafe { PostMessageW(ctx.hwnd, ctx.message, WPARAM(0), LPARAM(0)) };
    }));
    let _ = guarded;
}

/// Keeps a change notification registered. Dropping it unregisters and releases its context.
pub struct GamingFseWatcher {
    registration: HANDLE,
    api: &'static GamingFseApi,
    context: *mut CallbackContext,
}

impl Drop for GamingFseWatcher {
    fn drop(&mut self) {
        // SAFETY: `registration` came from `RegisterGamingFullScreenExperienceChangeNotification`
        // and is unregistered exactly once here.
        unsafe { (self.api.unregister)(self.registration) };
        // SAFETY: after unregistration returns the system no longer invokes the callback, and
        // `context` came from `Box::into_raw`.
        unsafe { drop(Box::from_raw(self.context)) };
    }
}

/// Registers a change notification that posts `message` to `target_hwnd`.
///
/// The callback carries no state: callers should call [`gaming_fse_active`] when the message
/// arrives. Returns `None` when Xbox mode is unavailable or registration fails.
pub fn register_gaming_fse_watcher(target_hwnd: HWND, message: u32) -> Option<GamingFseWatcher> {
    if target_hwnd.0.is_null() {
        return None;
    }
    let api = load_gaming_fse_api()?;
    if !supported_by(api) {
        return None;
    }

    let context = Box::into_raw(Box::new(CallbackContext {
        hwnd: target_hwnd,
        message,
    }));
    let mut registration = HANDLE::default();
    // SAFETY: callback and boxed context stay valid until the watcher is dropped, and the API
    // expects a pointer to a handle that it fills in.
    let hr = unsafe { (api.register)(gaming_fse_changed, context.cast(), &mut registration) };
    if hr.is_err() || registration.0.is_null() {
        REGISTER_FAILURE_LOGGED.get_or_init(|| {
            log_msg(
                LogLevel::Warn,
                "xbox_mode",
                "Xbox mode change notification registration failed",
            );
        });
        // SAFETY: registration failed, so no callback can observe the context.
        unsafe { drop(Box::from_raw(context)) };
        return None;
    }

    Some(GamingFseWatcher {
        registration,
        api,
        context,
    })
}

#[cfg(test)]
fn unsupported_api() -> &'static GamingFseApi {
    unsafe extern "system" fn is_supported() -> BOOL {
        BOOL(0)
    }
    unsafe extern "system" fn is_active() -> BOOL {
        BOOL(0)
    }
    unsafe extern "system" fn register(
        _: GamingFseChangeRoutine,
        _: *mut c_void,
        _: *mut HANDLE,
    ) -> HRESULT {
        HRESULT(0x8000_4005u32 as i32)
    }
    unsafe extern "system" fn unregister(_: HANDLE) {}

    static API: OnceLock<GamingFseApi> = OnceLock::new();
    API.get_or_init(|| GamingFseApi {
        _gamemode: HMODULE::default(),
        is_supported,
        is_active,
        register,
        unregister,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_implies_supported_without_panicking() {
        // The live gamemode exports must not run on raw libtest parallel workers. Exercise the
        // pure fallback and support-gate rules with a stub API only.
        assert!(!active_from(None, || true));
        assert!(!active_from(Some(unsupported_api()), || {
            panic!("active export must not be called")
        }));
    }

    #[test]
    fn register_rejects_null_window_without_panicking() {
        assert!(register_gaming_fse_watcher(HWND::default(), 0).is_none());
    }
}
