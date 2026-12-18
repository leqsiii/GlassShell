use crate::appbar::{
    record_snapshot_into, restore_work_areas_from_snapshots, MonitorWorkAreaSnapshot,
};
use crate::taskbar::{force_restore_taskbar, is_valid_work_area, reset_primary_work_area};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP,
    CREATE_NO_WINDOW, INFINITE, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, IsIconic, PeekMessageW, ShowWindow, SystemParametersInfoW, MSG, PM_NOREMOVE,
    SM_CXSCREEN, SM_CYSCREEN, SPIF_SENDCHANGE, SPI_SETWORKAREA, SW_RESTORE, SW_SHOW,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenWindowRecovery {
    pub hwnd: isize,
    pub pid: u32,
    pub class_name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrashRecoveryState {
    pub work_area: Option<[i32; 4]>,
    pub screen: Option<[i32; 2]>,
    pub taskbar_visible: Option<bool>,
    pub taskbar_was_autohide: Option<bool>,
    pub monitor_work_areas: Vec<MonitorWorkAreaSnapshot>,
    pub hidden_windows: Vec<HiddenWindowRecovery>,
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
    if let Some(ah) = state.taskbar_was_autohide {
        out.push_str(&format!("taskbar_autohide={}\n", if ah { 1 } else { 0 }));
    }
    for snap in &state.monitor_work_areas {
        let [ml, mt, mr, mb] = snap.monitor_rect;
        let [wl, wt, wr, wb] = snap.work_area;
        out.push_str(&format!(
            "monitor_work_area={ml},{mt},{mr},{mb}|{wl},{wt},{wr},{wb}\n"
        ));
    }
    for win in &state.hidden_windows {
        let clean_class: String = win
            .class_name
            .chars()
            .filter(|c| *c != '\r' && *c != '\n')
            .collect();
        if win.hwnd != 0 && win.pid != 0 && !clean_class.is_empty() {
            out.push_str(&format!(
                "hidden_window={}|{}|{clean_class}\n",
                win.hwnd, win.pid
            ));
        }
    }
    out
}

fn parse_rect4(raw: &str) -> Option<[i32; 4]> {
    let nums: Vec<i32> = raw
        .split(',')
        .filter_map(|p| p.trim().parse::<i32>().ok())
        .collect();
    if nums.len() == 4 {
        Some([nums[0], nums[1], nums[2], nums[3]])
    } else {
        None
    }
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
                if let Some(r) = parse_rect4(v) {
                    st.work_area = Some(r);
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
            "taskbar_autohide" => {
                st.taskbar_was_autohide = match v.trim() {
                    "1" | "true" => Some(true),
                    "0" | "false" => Some(false),
                    _ => None,
                };
            }
            "monitor_work_area" => {
                if let Some((mon_s, work_s)) = v.split_once('|') {
                    if let (Some(monitor_rect), Some(work_area)) =
                        (parse_rect4(mon_s), parse_rect4(work_s))
                    {
                        let _ = record_snapshot_into(
                            &mut st.monitor_work_areas,
                            MonitorWorkAreaSnapshot {
                                monitor_rect,
                                work_area,
                            },
                        );
                    }
                }
            }
            "hidden_window" => {
                let mut parts = v.splitn(3, '|');
                let Some(hwnd_s) = parts.next() else {
                    continue;
                };
                let Some(pid_s) = parts.next() else {
                    continue;
                };
                let Some(class_s) = parts.next() else {
                    continue;
                };
                let class_name = class_s.trim();
                if let (Ok(hwnd), Ok(pid)) =
                    (hwnd_s.trim().parse::<isize>(), pid_s.trim().parse::<u32>())
                {
                    if hwnd != 0 && pid != 0 && !class_name.is_empty() {
                        let entry = HiddenWindowRecovery {
                            hwnd,
                            pid,
                            class_name: class_name.to_string(),
                        };
                        if !st.hidden_windows.contains(&entry) {
                            st.hidden_windows.push(entry);
                        }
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

pub fn update_recovery_shell_state(
    work_area: [i32; 4],
    screen: [i32; 2],
    taskbar_visible: bool,
    taskbar_was_autohide: Option<bool>,
) {
    if let Ok(mut guard) = recovery_store().lock() {
        guard.work_area = Some(work_area);
        guard.screen = Some(screen);
        guard.taskbar_visible = Some(taskbar_visible);
        if taskbar_was_autohide.is_some() {
            guard.taskbar_was_autohide = taskbar_was_autohide;
        }
        persist_recovery_snapshot(&guard);
    }
}

pub fn update_recovery_taskbar_autohide(was_autohide: bool) {
    if let Ok(mut guard) = recovery_store().lock() {
        if guard.taskbar_was_autohide.is_none() {
            guard.taskbar_was_autohide = Some(was_autohide);
            persist_recovery_snapshot(&guard);
        }
    }
}

pub fn update_recovery_monitor_work_areas(snapshots: &[MonitorWorkAreaSnapshot]) {
    if let Ok(mut guard) = recovery_store().lock() {
        guard.monitor_work_areas = snapshots.to_vec();
        persist_recovery_snapshot(&guard);
    }
}

pub fn update_recovery_hidden_windows(windows: &[HiddenWindowRecovery]) {
    if let Ok(mut guard) = recovery_store().lock() {
        guard.hidden_windows = windows.to_vec();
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
            for win in &rec.hidden_windows {
                let hwnd = HWND(win.hwnd as *mut _);
                if crate::windows_tracker::matches_window_identity(hwnd, win.pid, &win.class_name) {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                }
            }
        }
    }

    if let Some(ref rec) = saved {
        if let Some(was_ah) = rec.taskbar_was_autohide {
            crate::taskbar::restore_taskbar_autohide(was_ah);
        }
    }
    force_restore_taskbar();

    let mut primary_work_area_restored = false;
    if let Some(ref rec) = saved {
        if !rec.monitor_work_areas.is_empty() {
            primary_work_area_restored = restore_work_areas_from_snapshots(&rec.monitor_work_areas);
        }
        if !primary_work_area_restored {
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
                        primary_work_area_restored = true;
                    }
                }
            }
        }
    }
    if !primary_work_area_restored {
        reset_primary_work_area();
    }

    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(path.with_extension("tmp"));
}

/// Returns the ordered process creation flag attempts for spawning `--watchdog <pid>`:
/// 1) `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB`
/// 2) `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP` (safe fallback when Job disallows breakaway).
pub fn watchdog_creation_flag_attempts() -> [u32; 2] {
    [
        CREATE_NO_WINDOW.0 | CREATE_NEW_PROCESS_GROUP.0 | CREATE_BREAKAWAY_FROM_JOB.0,
        CREATE_NO_WINDOW.0 | CREATE_NEW_PROCESS_GROUP.0,
    ]
}

fn spawn_watchdog_with_fallback<F, T, E>(mut spawn_attempt: F) -> Result<T, E>
where
    F: FnMut(u32) -> Result<T, E>,
{
    let attempts = watchdog_creation_flag_attempts();
    match spawn_attempt(attempts[0]) {
        Ok(v) => Ok(v),
        Err(_) => spawn_attempt(attempts[1]),
    }
}

/// Spawns a zero-CPU kernel-sleeping watchdog child process (`glass_shell.exe --watchdog <pid>`).
/// Tries `CREATE_BREAKAWAY_FROM_JOB` first so process-tree termination cannot silently kill recovery,
/// falling back cleanly if the parent Job object disallows breakaway.
pub fn spawn_watchdog_for_current_process() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let pid = std::process::id().to_string();
    let _ = spawn_watchdog_with_fallback(|flags| {
        Command::new(&exe)
            .args(["--watchdog", &pid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
    });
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
            taskbar_was_autohide: Some(false),
            monitor_work_areas: vec![
                MonitorWorkAreaSnapshot {
                    monitor_rect: [0, 0, 1920, 1080],
                    work_area: [0, 0, 1920, 1032],
                },
                MonitorWorkAreaSnapshot {
                    monitor_rect: [-1920, 0, 0, 1080],
                    work_area: [-1920, 0, 0, 1040],
                },
            ],
            hidden_windows: vec![
                HiddenWindowRecovery {
                    hwnd: 123456,
                    pid: 4200,
                    class_name: "Chrome_WidgetWin_1".into(),
                },
                HiddenWindowRecovery {
                    hwnd: 789012,
                    pid: 8800,
                    class_name: "Custom|Class Name".into(),
                },
            ],
        };
        let serialized = serialize_recovery_state(&orig);
        let noisy = format!(
            "{serialized}\njunk_without_eq\nhidden_hwnd=999999\nhidden_window=notanumber|1|Cls\nhidden_window=123456|0|Cls\nhidden_window=123456|4200|\nhidden_window=123456|4200|Chrome_WidgetWin_1\nmonitor_work_area=0,0,1920,1080|0,28,1920,1032\nmonitor_work_area=bad|line\n"
        );
        let parsed = parse_recovery_state(&noisy);
        assert_eq!(parsed, orig);
    }

    #[test]
    fn watchdog_spawn_uses_breakaway_first_and_falls_back_on_error() {
        let attempts = watchdog_creation_flag_attempts();
        assert_ne!(attempts[0] & CREATE_BREAKAWAY_FROM_JOB.0, 0);
        assert_ne!(attempts[0] & CREATE_NO_WINDOW.0, 0);
        assert_ne!(attempts[0] & CREATE_NEW_PROCESS_GROUP.0, 0);
        assert_eq!(attempts[1] & CREATE_BREAKAWAY_FROM_JOB.0, 0);
        assert_ne!(attempts[1] & CREATE_NO_WINDOW.0, 0);

        // When breakaway succeeds, fallback is not invoked.
        let mut seen_ok = Vec::new();
        let res_ok: Result<&str, &str> = spawn_watchdog_with_fallback(|flags| {
            seen_ok.push(flags);
            Ok("spawned")
        });
        assert_eq!(res_ok, Ok("spawned"));
        assert_eq!(seen_ok, vec![attempts[0]]);

        // When Job denies breakaway, fallback without CREATE_BREAKAWAY_FROM_JOB runs.
        let mut seen_fb = Vec::new();
        let res_fb: Result<&str, &str> = spawn_watchdog_with_fallback(|flags| {
            seen_fb.push(flags);
            if flags & CREATE_BREAKAWAY_FROM_JOB.0 != 0 {
                Err("access_denied")
            } else {
                Ok("fallback_ok")
            }
        });
        assert_eq!(res_fb, Ok("fallback_ok"));
        assert_eq!(seen_fb, vec![attempts[0], attempts[1]]);
    }
}
