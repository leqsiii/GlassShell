use crate::taskbar::{force_restore_taskbar, is_valid_work_area, reset_primary_work_area};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, INFINITE,
    PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, IsIconic, IsWindow, PeekMessageW, ShowWindow, SystemParametersInfoW, MSG,
    PM_NOREMOVE, SM_CXSCREEN, SM_CYSCREEN, SPIF_SENDCHANGE, SPI_SETWORKAREA, SW_RESTORE, SW_SHOW,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrashRecoveryState {
    pub work_area: Option<[i32; 4]>,
    pub screen: Option<[i32; 2]>,
    pub taskbar_visible: Option<bool>,
    pub hidden_hwnds: Vec<isize>,
}

static RECOVERY_STATE: OnceLock<Mutex<CrashRecoveryState>> = OnceLock::new();

fn recovery_store() -> &'static Mutex<CrashRecoveryState> {
    RECOVERY_STATE.get_or_init(|| Mutex::new(CrashRecoveryState::default()))
}

fn recovery_file_path(pid: u32) -> PathBuf {
    std::env::temp_dir().join(format!("glass_shell_recovery_{pid}.txt"))
}

pub fn serialize_recovery_state(state: &CrashRecoveryState) -> String {
    let mut out = String::new();
    if let Some([l, t, r, b]) = state.work_area {
        out.push_str(&format!("work_area={l},{t},{r},{b}\n"));
    }
    if let Some([w, h]) = state.screen {
        out.push_str(&format!("screen={w},{h}\n"));
    }
    if let Some(vis) = state.taskbar_visible {
        out.push_str(&format!("taskbar_visible={}\n", if vis { 1 } else { 0 }));
    }
    for &hwnd in &state.hidden_hwnds {
        if hwnd != 0 {
            out.push_str(&format!("hidden_hwnd={hwnd}\n"));
        }
    }
    out
}

pub fn parse_recovery_state(text: &str) -> CrashRecoveryState {
    let mut st = CrashRecoveryState::default();
    for line in text.lines() {
        let trimmed = line.trim();
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        match k.trim() {
            "work_area" => {
                let nums: Vec<i32> = v
                    .split(',')
                    .filter_map(|p| p.trim().parse::<i32>().ok())
                    .collect();
                if nums.len() == 4 {
                    st.work_area = Some([nums[0], nums[1], nums[2], nums[3]]);
                }
            }
            "screen" => {
                let nums: Vec<i32> = v
                    .split(',')
                    .filter_map(|p| p.trim().parse::<i32>().ok())
                    .collect();
                if nums.len() == 2 {
                    st.screen = Some([nums[0], nums[1]]);
                }
            }
            "taskbar_visible" => {
                st.taskbar_visible = match v.trim() {
                    "1" | "true" => Some(true),
                    "0" | "false" => Some(false),
                    _ => None,
                };
            }
            "hidden_hwnd" => {
                if let Ok(hwnd) = v.trim().parse::<isize>() {
                    if hwnd != 0 && !st.hidden_hwnds.contains(&hwnd) {
                        st.hidden_hwnds.push(hwnd);
                    }
                }
            }
            _ => {}
        }
    }
    st
}

fn persist_recovery_snapshot(state: &CrashRecoveryState) {
    let path = recovery_file_path(std::process::id());
    let tmp = path.with_extension("tmp");
    let body = serialize_recovery_state(state);
    if fs::write(&tmp, body).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn update_recovery_shell_state(work_area: [i32; 4], screen: [i32; 2], taskbar_visible: bool) {
    if let Ok(mut guard) = recovery_store().lock() {
        guard.work_area = Some(work_area);
        guard.screen = Some(screen);
        guard.taskbar_visible = Some(taskbar_visible);
        persist_recovery_snapshot(&guard);
    }
}

pub fn update_recovery_hidden_hwnds(hwnds: &[isize]) {
    if let Ok(mut guard) = recovery_store().lock() {
        guard.hidden_hwnds = hwnds.to_vec();
        persist_recovery_snapshot(&guard);
    }
}

pub fn cleanup_recovery_state_for_current_process() {
    let path = recovery_file_path(std::process::id());
    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(path.with_extension("tmp"));
}

fn perform_crash_recovery_for_pid(target_pid: u32) {
    let path = recovery_file_path(target_pid);
    let saved = fs::read_to_string(&path)
        .ok()
        .map(|txt| parse_recovery_state(&txt));

    if let Some(ref rec) = saved {
        unsafe {
            for &raw_hwnd in &rec.hidden_hwnds {
                let hwnd = HWND(raw_hwnd as *mut _);
                if IsWindow(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                }
            }
        }
    }

    force_restore_taskbar();

    let mut work_area_restored = false;
    if let Some(ref rec) = saved {
        if let (Some([l, t, r, b]), Some([sw, sh])) = (rec.work_area, rec.screen) {
            unsafe {
                let cur_w = GetSystemMetrics(SM_CXSCREEN);
                let cur_h = GetSystemMetrics(SM_CYSCREEN);
                let rect = RECT {
                    left: l,
                    top: t,
                    right: r,
                    bottom: b,
                };
                if sw == cur_w && sh == cur_h && is_valid_work_area(rect, cur_w, cur_h) {
                    let _ = SystemParametersInfoW(
                        SPI_SETWORKAREA,
                        0,
                        Some(&rect as *const _ as *mut _),
                        SPIF_SENDCHANGE,
                    );
                    work_area_restored = true;
                }
            }
        }
    }
    if !work_area_restored {
        reset_primary_work_area();
    }

    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(path.with_extension("tmp"));
}

/// Spawns a zero-CPU kernel-sleeping watchdog child process (`glass_shell.exe --watchdog <pid>`).
/// Tries `CREATE_BREAKAWAY_FROM_JOB` first so process-tree termination cannot silently kill recovery.
pub fn spawn_watchdog_for_current_process() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let pid = std::process::id().to_string();
    let breakaway_res = Command::new(&exe)
        .args(["--watchdog", &pid])
        .creation_flags(CREATE_NO_WINDOW.0 | CREATE_BREAKAWAY_FROM_JOB.0)
        .spawn();
    if breakaway_res.is_err() {
        let _ = Command::new(exe)
            .args(["--watchdog", &pid])
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn();
    }
}

/// Entry point when launched with `--watchdog <pid>`.
/// Blocks inside the Windows kernel (`WaitForSingleObject`) with 0.0% CPU usage until `target_pid` exits.
pub fn run_watchdog_loop(target_pid: u32) {
    unsafe {
        // Signal Windows User32 immediately that GUI startup finished so IDC_APPSTARTING never shows.
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);

        let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, target_pid) else {
            perform_crash_recovery_for_pid(target_pid);
            return;
        };

        let _ = WaitForSingleObject(handle, INFINITE);
        let _ = CloseHandle(handle);

        // Main process exited (gracefully or killed via Task Manager): guarantee full Windows shell recovery
        perform_crash_recovery_for_pid(target_pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_state_roundtrip_and_malformed_lines() {
        let orig = CrashRecoveryState {
            work_area: Some([0, 0, 1920, 1032]),
            screen: Some([1920, 1080]),
            taskbar_visible: Some(true),
            hidden_hwnds: vec![123456, 789012],
        };
        let serialized = serialize_recovery_state(&orig);
        let noisy = format!("{serialized}\njunk_without_eq\nhidden_hwnd=notanumber\nhidden_hwnd=123456\n");
        let parsed = parse_recovery_state(&noisy);
        assert_eq!(parsed, orig);
    }
}
