//! Which app a window belongs to.

use super::*;

#[derive(Debug, Clone, Default)]
pub struct WindowShellIdentity {
    pub aumid: String,
    pub relaunch_command: String,
    pub relaunch_display_name: String,
}

#[derive(Clone)]
pub(super) struct CachedWindowIdentity {
    pub(super) exe_path: String,
    pub(super) exe_name: String,
    pub(super) shell_id: WindowShellIdentity,
    pub(super) first_seen: Instant,
}

pub(super) const MAX_WINDOW_IDENTITY_CACHE: usize = 256;

pub(super) const WINDOW_IDENTITY_SETTLE_WINDOW: Duration = Duration::from_secs(3);

pub(super) static WINDOW_IDENTITY_CACHE: OnceLock<
    Mutex<HashMap<(isize, u32), CachedWindowIdentity>>,
> = OnceLock::new();

pub(super) fn window_identity_cache() -> &'static Mutex<HashMap<(isize, u32), CachedWindowIdentity>>
{
    WINDOW_IDENTITY_CACHE.get_or_init(|| Mutex::new(HashMap::with_capacity(64)))
}

pub(crate) fn clear_window_identity_cache() {
    if let Ok(mut guard) = window_identity_cache().lock() {
        guard.clear();
    }
}

/// Resolves or returns cached `(exe_path, exe_name, WindowShellIdentity)` for `(hwnd, raw_pid)`.
/// Newly created windows whose `aumid` is still empty or hosted inside `ApplicationFrameHost.exe`
/// are re-probed for up to 3 seconds so late `SetCurrentProcessExplicitAppUserModelID` / UWP child
/// attachment is captured, while steady-state refreshes do zero `OpenProcess` or COM calls.
pub(super) fn resolve_window_identity_cached(
    hwnd: HWND,
    raw_pid: u32,
    fallback_title: &str,
) -> (String, String, WindowShellIdentity) {
    let hwnd_val = hwnd.0 as isize;
    let key = (hwnd_val, raw_pid);
    let mut prior_first_seen = None;

    if hwnd_val != 0 && raw_pid != 0 {
        if let Ok(guard) = window_identity_cache().lock() {
            if let Some(cached) = guard.get(&key) {
                let is_frame_host = cached
                    .exe_path
                    .rsplit(['\\', '/'])
                    .next()
                    .is_some_and(|n| n.eq_ignore_ascii_case("applicationframehost.exe"));
                let needs_reprobe = (cached.shell_id.aumid.is_empty() || is_frame_host)
                    && cached.first_seen.elapsed() < WINDOW_IDENTITY_SETTLE_WINDOW;
                if !needs_reprobe {
                    let exe_name = if cached.exe_name.is_empty() {
                        fallback_title.to_string()
                    } else {
                        cached.exe_name.clone()
                    };
                    return (cached.exe_path.clone(), exe_name, cached.shell_id.clone());
                }
                prior_first_seen = Some(cached.first_seen);
            }
        }
    }

    let (effective_pid, exe_path) = resolve_effective_window_pid_and_exe(hwnd);
    let stem = Path::new(&exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let shell_id = query_window_shell_identity(hwnd, effective_pid);

    if hwnd_val != 0 && raw_pid != 0 {
        if let Ok(mut guard) = window_identity_cache().lock() {
            if guard.len() >= MAX_WINDOW_IDENTITY_CACHE && !guard.contains_key(&key) {
                guard.clear();
            }
            guard.insert(
                key,
                CachedWindowIdentity {
                    exe_path: exe_path.clone(),
                    exe_name: stem.clone(),
                    shell_id: shell_id.clone(),
                    first_seen: prior_first_seen.unwrap_or_else(Instant::now),
                },
            );
        }
    }

    let exe_name = if stem.is_empty() {
        fallback_title.to_string()
    } else {
        stem
    };
    (exe_path, exe_name, shell_id)
}

/// Reads the authoritative Windows taskbar identity properties (`PKEY_AppUserModel_ID`,
/// `PKEY_AppUserModel_RelaunchCommand`, `PKEY_AppUserModel_RelaunchDisplayNameResource`)
/// directly from `hwnd`, falling back to `GetApplicationUserModelId(effective_pid)` for packaged
/// MSIX/UWP apps hosted inside `ApplicationFrameHost.exe`.
pub(crate) fn query_window_shell_identity(hwnd: HWND, effective_pid: u32) -> WindowShellIdentity {
    let mut id = WindowShellIdentity::default();
    if !hwnd.0.is_null() {
        // SAFETY: `SHGetPropertyStoreForWindow` reads in-process window properties without
        // blocking on the target window's message queue; COM interface drops on exit.
        unsafe {
            if let Ok(store) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(hwnd) {
                if let Some(aumid) = crate::shortcut::prop_store_string(
                    &store,
                    &crate::shortcut::PKEY_APP_USER_MODEL_ID,
                ) {
                    id.aumid = aumid;
                }
                if let Some(cmd) = crate::shortcut::prop_store_string(
                    &store,
                    &crate::shortcut::PKEY_APP_USER_MODEL_RELAUNCH_COMMAND,
                ) {
                    id.relaunch_command = cmd;
                }
                if let Some(name) = crate::shortcut::prop_store_string(
                    &store,
                    &crate::shortcut::PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE,
                ) {
                    // Skip unexpanded `@dll,-id` resource references on hot paths.
                    if !name.starts_with('@') {
                        id.relaunch_display_name = name;
                    }
                }
            }
        }
    }
    if id.aumid.is_empty() && effective_pid != 0 {
        if let Some(pkg_aumid) = query_pid_aumid(effective_pid) {
            id.aumid = pkg_aumid;
        }
    }
    id
}

/// Resolves `(effective_pid, exe_path)` for `hwnd` in a single pass, descending into the hosted
/// child window when `hwnd` is owned by `ApplicationFrameHost.exe`.
pub(super) fn resolve_effective_window_pid_and_exe(hwnd: HWND) -> (u32, String) {
    // SAFETY: Queries window PID and child window PID synchronously (no `SendMessage`).
    unsafe {
        let mut raw_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut raw_pid));
        let Some(raw_path) = get_pid_exe_path(raw_pid) else {
            return (raw_pid, String::new());
        };
        let is_frame_host = raw_path
            .rsplit(['\\', '/'])
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case("applicationframehost.exe"));
        if is_frame_host {
            let mut probe = UwpChildPidProbe {
                host_pid: raw_pid,
                found_pid: 0,
            };
            let _ = EnumChildWindows(
                hwnd,
                Some(enum_uwp_child_pid_cb),
                LPARAM(&mut probe as *mut UwpChildPidProbe as isize),
            );
            if probe.found_pid != 0 {
                if let Some(child_path) = get_pid_exe_path(probe.found_pid) {
                    return (probe.found_pid, child_path);
                }
                return (probe.found_pid, raw_path);
            }
        }
        (raw_pid, raw_path)
    }
}

pub(super) type GetAppUserModelIdFn = unsafe extern "system" fn(HANDLE, *mut u32, *mut u16) -> i32;

pub(super) fn load_get_aumid_fn() -> Option<GetAppUserModelIdFn> {
    static FN: OnceLock<Option<GetAppUserModelIdFn>> = OnceLock::new();
    *FN.get_or_init(|| {
        // SAFETY: `kernel32.dll` is always loaded in Win32 processes; symbol signature matches
        // Windows `GetApplicationUserModelId(HANDLE, UINT32*, PWSTR)`.
        unsafe {
            let hmod = GetModuleHandleW(w!("kernel32.dll")).ok()?;
            let proc = GetProcAddress(hmod, s!("GetApplicationUserModelId"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                GetAppUserModelIdFn,
            >(proc))
        }
    })
}

pub(crate) fn query_pid_aumid(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let f = load_get_aumid_fn()?;
    // SAFETY: Opens limited-info process handle, calls `GetApplicationUserModelId` with a
    // fixed stack buffer, and closes the handle before returning.
    unsafe {
        let hproc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let rc = f(hproc, &mut len, buf.as_mut_ptr());
        let _ = CloseHandle(hproc);
        if rc == 0 && len > 1 {
            let end = (len as usize).min(buf.len()).saturating_sub(1);
            let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }
}

/// Reads explicit `PKEY_AppUserModel_RelaunchIconResource` from `hwnd` (expanding `%VAR%` tokens)
/// so PWAs, Electron apps, and custom launchers render their authentic per-window icon.
pub(crate) fn query_window_relaunch_icon(hwnd: HWND) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    // SAFETY: In-process window property read via `SHGetPropertyStoreForWindow`; COM interface drops on exit.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
        let raw = crate::shortcut::prop_store_string(
            &store,
            &crate::shortcut::PKEY_APP_USER_MODEL_RELAUNCH_ICON_RESOURCE,
        )?;
        let expanded = crate::shortcut::expand_cmd_env_vars(&raw);
        (!expanded.trim().is_empty()).then_some(expanded)
    }
}

/// Resolves the `AppUserModelId` for `hwnd` (checking per-window `PKEY_AppUserModel_ID` first,
/// then packaged process AUMID on the hosted UWP child PID when owned by `ApplicationFrameHost.exe`).
pub(crate) fn query_window_aumid(hwnd: HWND) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    let (effective_pid, _) = resolve_effective_window_pid_and_exe(hwnd);
    let id = query_window_shell_identity(hwnd, effective_pid);
    (!id.aumid.is_empty()).then_some(id.aumid)
}

pub(super) fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub(super) fn get_window_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

pub(super) fn get_class_name(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let copied = GetClassNameW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

pub(crate) fn get_pid_exe_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);
        if ok.is_ok() && size > 0 {
            Some(String::from_utf16_lossy(&buf[..size as usize]))
        } else {
            None
        }
    }
}

pub(super) fn get_process_exe_path(hwnd: HWND) -> Option<String> {
    let (_, path) = resolve_effective_window_pid_and_exe(hwnd);
    (!path.is_empty()).then_some(path)
}
