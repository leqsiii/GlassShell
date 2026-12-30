//! Which windows are on a virtual desktop that is not shown now.
//!
//! The shell cloaks them, but it cloaks suspended Store apps of the current desktop the same way.
//! Only COM tells them apart, and it can pump messages, so a worker asks and the Dock gets a message
//! when the answer changes.

use super::notify_window_list_changed;
use crate::com_guard::ComApartmentGuard;
use crate::system_ops::read_reg_dword;
use glass_core::{config::LogLevel, logging::log_msg, LatestValueWorker};
use std::collections::HashSet;
use std::sync::{mpsc, Mutex, Once, OnceLock, PoisonError};
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};

static WORKER: OnceLock<LatestValueWorker<Vec<isize>>> = OnceLock::new();
static NOT_ELSEWHERE: Mutex<Option<HashSet<isize>>> = Mutex::new(None);

/// Longest wait for one action of the user. The answer normally takes a few milliseconds; it is
/// late only when Explorer hangs.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(150);

/// Windows Settings > System > Multitasking > "On the taskbar, show all the open windows".
pub(super) fn taskbar_lists_all_desktops() -> bool {
    lists_all_desktops(read_filter(w!("VirtualDesktopTaskbarFilter")))
}

/// The same page > "Show all open windows when I press Alt+Tab".
pub(super) fn alt_tab_lists_all_desktops() -> bool {
    lists_all_desktops(read_filter(w!("VirtualDesktopAltTabFilter")))
}

fn read_filter(name: PCWSTR) -> Option<u32> {
    read_reg_dword(
        HKEY_CURRENT_USER,
        w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
        name,
    )
}

/// Without the value Windows shows the current desktop only.
fn lists_all_desktops(filter: Option<u32>) -> bool {
    filter == Some(0)
}

/// Cloaked windows that the last answer did not place on another desktop. A window nobody asked
/// about yet is not here: after a switch of desktops its icon stays instead of blinking.
pub(super) fn windows_not_on_other_desktops() -> HashSet<isize> {
    NOT_ELSEWHERE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_default()
}

/// Asks Windows about the cloaked windows. The Dock reads the list again if the answer changed.
pub(super) fn ask_where_windows_are(cloaked: Vec<isize>) {
    if cloaked.is_empty() {
        return;
    }
    WORKER
        .get_or_init(|| LatestValueWorker::spawn("glass-desktops", answer))
        .submit(cloaked);
}

/// The cloaked windows that are not on another desktop, asked now. All of them if Windows does not
/// answer in time, so the list is the one of the current desktop.
pub(super) fn not_on_other_desktops_now(cloaked: Vec<isize>) -> HashSet<isize> {
    let (tx, rx) = mpsc::channel();
    let asked = cloaked.clone();
    let spawned = std::thread::Builder::new()
        .name("glass-desktops-now".into())
        .spawn(move || {
            // The receiver is gone after the timeout.
            let _ = tx.send(not_elsewhere_or_all(asked));
        });
    let answer = spawned
        .map_err(|e| e.to_string())
        .and_then(|_| rx.recv_timeout(ANSWER_TIMEOUT).map_err(|e| e.to_string()));
    answer.unwrap_or_else(|e| {
        log_msg(
            LogLevel::Warn,
            "windows",
            &format!("Windows of other virtual desktops are left out: {e}"),
        );
        cloaked.into_iter().collect()
    })
}

fn not_elsewhere_or_all(cloaked: Vec<isize>) -> HashSet<isize> {
    find_not_elsewhere(&cloaked).unwrap_or_else(|e| {
        static LOGGED: Once = Once::new();
        LOGGED.call_once(|| {
            log_msg(
                LogLevel::Warn,
                "windows",
                &format!("Only windows of the current virtual desktop are known: {e}"),
            );
        });
        cloaked.into_iter().collect()
    })
}

fn answer(cloaked: Vec<isize>) {
    let not_elsewhere = not_elsewhere_or_all(cloaked);
    let changed = {
        let mut known = NOT_ELSEWHERE.lock().unwrap_or_else(PoisonError::into_inner);
        let changed = known.as_ref() != Some(&not_elsewhere);
        *known = Some(not_elsewhere);
        changed
    };
    if changed {
        notify_window_list_changed();
    }
}

fn find_not_elsewhere(cloaked: &[isize]) -> windows::core::Result<HashSet<isize>> {
    let _com = ComApartmentGuard::ensure_any()?;
    // SAFETY: COM is initialized on this thread until `_com` drops, after `manager`.
    let manager: IVirtualDesktopManager =
        unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER)? };
    Ok(cloaked
        .iter()
        .copied()
        // SAFETY: Read-only query; a closed window makes it fail, and then it is nowhere.
        .filter(|&hwnd| unsafe {
            !manager
                .IsWindowOnCurrentVirtualDesktop(HWND(hwnd as *mut _))
                .is_ok_and(|here| !here.as_bool())
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_multitasking_setting_of_windows() {
        assert!(lists_all_desktops(Some(0)));
        assert!(!lists_all_desktops(Some(1)));
        assert!(!lists_all_desktops(None));
    }

    #[test]
    fn a_window_windows_does_not_know_is_not_on_another_desktop() {
        // Also when COM fails, as it does without a desktop session, or the answer is late.
        assert_eq!(not_elsewhere_or_all(vec![0]), HashSet::from([0]));
        assert_eq!(not_on_other_desktops_now(vec![0]), HashSet::from([0]));
    }
}
