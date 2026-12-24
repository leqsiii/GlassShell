//! The Microsoft Store (MSIX) build of GlassShell.
//!
//! The same `glass_shell.exe` runs as the portable app and inside the Store package. Windows gives a
//! packaged process an identity, and this module is the only place that asks for it. In a package:
//! the install folder is read-only, Windows starts the app through a startup task instead of the
//! `Run` key, and the Store installs the updates.

use crate::com_guard::ComApartmentGuard;
use crate::system_ops::{shell_exec, AutostartStatus};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows::core::{HSTRING, PWSTR};
use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;

/// `TaskId` of the startup task in `packaging/msix/AppxManifest.xml`.
pub const STARTUP_TASK_ID: &str = "GlassShellStartup";

/// Opens the Store page that lists and installs updates.
pub fn open_store_updates() {
    shell_exec("open", "ms-windows-store://downloadsandupdates", "");
}

/// Opens the list of apps in Windows Settings, where the user removes a packaged app.
pub fn open_installed_apps() {
    shell_exec("open", "ms-settings:appsfeatures", "");
}

/// The family name of the package this process runs in, `None` for the portable app.
pub fn package_family_name() -> Option<&'static str> {
    static NAME: OnceLock<Option<String>> = OnceLock::new();
    NAME.get_or_init(read_package_family_name).as_deref()
}

/// `true` when Windows started this process from the Store package.
pub fn is_packaged() -> bool {
    package_family_name().is_some()
}

fn read_package_family_name() -> Option<String> {
    let mut len = 0u32;
    // SAFETY: a null buffer with length 0 asks only for the needed length.
    let needed = unsafe { GetCurrentPackageFamilyName(&mut len, PWSTR::null()) };
    // A process without a package answers `APPMODEL_ERROR_NO_PACKAGE`.
    if needed != ERROR_INSUFFICIENT_BUFFER || len == 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    // SAFETY: `buf` holds `len` UTF-16 units, the length Windows has just asked for.
    let got = unsafe { GetCurrentPackageFamilyName(&mut len, PWSTR(buf.as_mut_ptr())) };
    if got != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let name = String::from_utf16_lossy(&buf[..end]);
    (!name.is_empty()).then_some(name)
}

/// `true` in the package, where a registry write lands in a private copy that Windows never reads and
/// that would then hide the real value from us. The caller leaves the setting alone.
pub(crate) fn blocks_registry_write(what: &str) -> bool {
    let blocked = is_packaged();
    if blocked {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Warn,
            "package",
            &format!("{what} not changed: the Store package cannot write it"),
        );
    }
    blocked
}

/// The data folder of the package. Windows deletes it together with the app.
pub fn packaged_data_root() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(data_root_of(Path::new(&local), package_family_name()?))
}

fn data_root_of(local_app_data: &Path, family_name: &str) -> PathBuf {
    local_app_data
        .join("Packages")
        .join(family_name)
        .join("LocalState")
}

fn status_of(state: StartupTaskState) -> AutostartStatus {
    match state {
        StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy => AutostartStatus::Enabled,
        // Switched off in Task Manager, in Windows Settings or by a policy: the app cannot undo it.
        StartupTaskState::DisabledByUser | StartupTaskState::DisabledByPolicy => {
            AutostartStatus::DisabledByTaskManager
        }
        _ => AutostartStatus::Disabled,
    }
}

/// Runs `job` with the startup task on a worker thread: waiting for WinRT on the UI thread would
/// pump its messages.
fn with_startup_task<T: Send + 'static>(
    job: impl FnOnce(&StartupTask) -> windows::core::Result<T> + Send + 'static,
) -> Result<T, String> {
    std::thread::Builder::new()
        .name("glass-startup-task".into())
        .spawn(move || {
            let _com = ComApartmentGuard::init_mta()
                .map_err(|hr| format!("StartupTask COM: 0x{:08X}", hr.0))?;
            StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK_ID))
                .and_then(|op| op.get())
                .and_then(|task| job(&task))
                .map_err(|e| format!("StartupTask failed: {e}"))
        })
        .map_err(|e| format!("StartupTask thread: {e}"))?
        .join()
        .map_err(|_| "StartupTask thread panicked".to_string())?
}

pub(crate) fn startup_task_status() -> Result<AutostartStatus, String> {
    with_startup_task(|task| task.State()).map(status_of)
}

pub(crate) fn set_startup_task(enabled: bool) -> Result<(), String> {
    if !enabled {
        return with_startup_task(|task| task.Disable());
    }
    let state = with_startup_task(|task| task.RequestEnableAsync()?.get())?;
    match status_of(state) {
        AutostartStatus::Enabled => Ok(()),
        _ => Err("Windows keeps the startup task off, see Startup apps in Windows Settings".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_run_has_no_package() {
        assert!(!is_packaged());
        assert_eq!(packaged_data_root(), None);
    }

    #[test]
    fn data_lives_in_the_folder_windows_removes_with_the_app() {
        assert_eq!(
            data_root_of(
                Path::new(r"C:\Users\a\AppData\Local"),
                "leqsiii.GlassShell_x"
            ),
            PathBuf::from(r"C:\Users\a\AppData\Local\Packages\leqsiii.GlassShell_x\LocalState")
        );
    }

    #[test]
    fn a_task_the_user_switched_off_is_not_reported_as_enabled() {
        for (state, want) in [
            (StartupTaskState::Enabled, AutostartStatus::Enabled),
            (StartupTaskState::EnabledByPolicy, AutostartStatus::Enabled),
            (StartupTaskState::Disabled, AutostartStatus::Disabled),
            (
                StartupTaskState::DisabledByUser,
                AutostartStatus::DisabledByTaskManager,
            ),
            (
                StartupTaskState::DisabledByPolicy,
                AutostartStatus::DisabledByTaskManager,
            ),
        ] {
            assert_eq!(status_of(state), want);
        }
    }

    /// The Store refused `unvirtualizedResources`, and virtualization cannot be off without it.
    #[test]
    fn the_manifest_does_not_ask_to_leave_virtualization() {
        let manifest = include_str!("../../../packaging/msix/AppxManifest.xml");
        assert!(!manifest.contains("unvirtualizedResources"));
        assert!(!manifest.contains("WriteVirtualization"));
    }

    /// The manifest and the code must name the same task, or autostart silently does nothing.
    #[test]
    fn the_manifest_declares_the_startup_task() {
        let manifest = include_str!("../../../packaging/msix/AppxManifest.xml");
        assert!(manifest.contains(&format!("TaskId=\"{STARTUP_TASK_ID}\"")));
        assert!(manifest.contains("Enabled=\"false\""));
    }
}
