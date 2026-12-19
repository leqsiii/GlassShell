use std::sync::OnceLock;
use windows::core::HRESULT;
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::System::Com::{
    CoIncrementMTAUsage, CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
    COINIT_MULTITHREADED,
};

static PROCESS_MTA_COOKIE: OnceLock<bool> = OnceLock::new();

/// Pins the process-wide Windows Multi-Threaded Apartment via `CoIncrementMTAUsage` so that
/// `windows-core`'s process-global `FactoryCache` WinRT activation factories never become
/// dangling pointers when transient worker threads drop [`ComApartmentGuard`] and call
/// `CoUninitialize`.
pub fn ensure_process_mta_alive() -> bool {
    *PROCESS_MTA_COOKIE.get_or_init(|| {
        // SAFETY: `CoIncrementMTAUsage` is thread-safe and idempotent; keeping the cookie for
        // process lifetime prevents WinRT DLLs cached in static `FactoryCache` slots from unloading.
        unsafe { CoIncrementMTAUsage().is_ok() }
    })
}

/// Classifies the `HRESULT` returned by `CoInitializeEx`.
///
/// - `S_OK` / `S_FALSE` -> `Ok(true)` (caller owns a reference and must `CoUninitialize` on drop)
/// - `RPC_E_CHANGED_MODE` -> `Ok(false)` (thread is already initialized in another apartment mode;
///   MUST NOT call `CoUninitialize`)
/// - Any other error -> `Err(hr)`
pub fn classify_coinit_hr(hr: HRESULT) -> Result<bool, HRESULT> {
    if hr == S_OK || hr == S_FALSE {
        Ok(true)
    } else if hr == RPC_E_CHANGED_MODE {
        Ok(false)
    } else {
        Err(hr)
    }
}

/// RAII guard for COM apartment initialization on the current thread.
/// Intentionally `!Send + !Sync` because `CoUninitialize` must run on the exact thread
/// that called `CoInitializeEx`.
pub struct ComApartmentGuard {
    should_uninit: bool,
    _not_send_sync: std::marker::PhantomData<*mut ()>,
}

impl ComApartmentGuard {
    /// Initializes COM in Multi-Threaded Apartment (`COINIT_MULTITHREADED`) mode.
    ///
    /// Returns `Ok` only when `CoInitializeEx` returns `S_OK` or `S_FALSE`.
    /// Returns `Err(RPC_E_CHANGED_MODE)` if the thread is already initialized as STA.
    pub fn init_mta() -> Result<Self, HRESULT> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
                _not_send_sync: std::marker::PhantomData,
            })
        } else {
            Err(hr)
        }
    }

    /// Initializes COM in Single-Threaded Apartment (`COINIT_APARTMENTTHREADED`) mode.
    ///
    /// Returns `Ok` only when `CoInitializeEx` returns `S_OK` or `S_FALSE`.
    /// Returns `Err(RPC_E_CHANGED_MODE)` if the thread is already initialized as MTA.
    pub fn init_sta() -> Result<Self, HRESULT> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
                _not_send_sync: std::marker::PhantomData,
            })
        } else {
            Err(hr)
        }
    }

    /// Ensures COM is initialized on the current thread, preferring MTA (`COINIT_MULTITHREADED`).
    ///
    /// If the thread already has an STA apartment (`RPC_E_CHANGED_MODE`), returns
    /// `Ok(Self { should_uninit: false })` without altering or uninitializing the existing apartment.
    pub fn ensure_any() -> Result<Self, HRESULT> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let should_uninit = classify_coinit_hr(hr)?;
        Ok(Self {
            should_uninit,
            _not_send_sync: std::marker::PhantomData,
        })
    }

    /// Ensures COM is initialized on the current thread, preferring STA (`COINIT_APARTMENTTHREADED`),
    /// which is required by Shell COM APIs (`SHCreateItemFromParsingName`, `SHGetFileInfoW`,
    /// `SHGetKnownFolderItem`, `IShellItemImageFactory`).
    ///
    /// If the thread already has an MTA apartment (`RPC_E_CHANGED_MODE`), returns
    /// `Ok(Self { should_uninit: false })` without altering or uninitializing the existing apartment.
    pub fn ensure_sta() -> Result<Self, HRESULT> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let should_uninit = classify_coinit_hr(hr)?;
        Ok(Self {
            should_uninit,
            _not_send_sync: std::marker::PhantomData,
        })
    }

    /// Returns `true` if this guard owns a `CoInitializeEx` reference and will call
    /// `CoUninitialize` on drop.
    pub fn owns_apartment(&self) -> bool {
        self.should_uninit
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::E_FAIL;

    #[test]
    fn classify_coinit_hr_handles_ok_false_changed_mode_and_error() {
        assert_eq!(classify_coinit_hr(S_OK), Ok(true));
        assert_eq!(classify_coinit_hr(S_FALSE), Ok(true));
        assert_eq!(classify_coinit_hr(HRESULT(0x80010106u32 as i32)), Ok(false));
        assert_eq!(classify_coinit_hr(E_FAIL), Err(E_FAIL));
    }

    #[test]
    fn mta_guard_initializes_and_cleans_up_on_worker_thread() {
        std::thread::spawn(|| {
            let guard = ComApartmentGuard::init_mta().expect("MTA init on fresh worker thread");
            assert!(guard.owns_apartment());
            drop(guard);

            // After dropping the only MTA guard, the thread has no COM apartment again,
            // so initializing STA on this same thread must succeed with S_OK.
            let sta_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            assert_eq!(sta_hr, S_OK);
            unsafe { CoUninitialize() };
        })
        .join()
        .expect("worker thread");
    }

    #[test]
    fn changed_mode_does_not_uninitialize_existing_sta_apartment() {
        std::thread::spawn(|| {
            let sta_guard = ComApartmentGuard::init_sta().expect("STA init on fresh thread");
            assert!(sta_guard.owns_apartment());

            let any_guard = ComApartmentGuard::ensure_any()
                .expect("ensure_any must succeed on an existing STA thread");
            assert!(!any_guard.owns_apartment());
            drop(any_guard);

            // STA must still be active after dropping ensure_any guard.
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            assert_eq!(hr, S_FALSE);
            unsafe { CoUninitialize() };

            drop(sta_guard);
        })
        .join()
        .expect("worker thread");
    }
}
