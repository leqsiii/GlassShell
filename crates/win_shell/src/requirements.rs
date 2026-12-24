//! What Windows has to have switched on for the whole shell to work.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD,
};
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SendNotifyMessageW, SystemParametersInfoW, HWND_BROADCAST, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
    SPI_GETCLIENTAREAANIMATION, SPI_SETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    WM_SETTINGCHANGE,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SystemState {
    pub search_service: bool,
    pub recent_history: bool,
    pub transparency: bool,
    pub animations: bool,
}

/// A per-user DWORD; Windows treats a missing one as switched on.
fn user_flag(key: PCWSTR, value: PCWSTR) -> bool {
    let mut data = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `data` and `size` describe one DWORD.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            value,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        )
    };
    status.0 != 0 || data != 0
}

fn service_running(name: PCWSTR) -> bool {
    // SAFETY: handles are only used while open and closed before returning.
    unsafe {
        let Ok(manager) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) else {
            return false;
        };
        let mut running = false;
        if let Ok(service) = OpenServiceW(manager, name, SERVICE_QUERY_STATUS) {
            let mut status = SERVICE_STATUS::default();
            running = QueryServiceStatus(service, &mut status).is_ok()
                && status.dwCurrentState == SERVICE_RUNNING;
            let _ = CloseServiceHandle(service);
        }
        let _ = CloseServiceHandle(manager);
        running
    }
}

fn animations_enabled() -> bool {
    let mut on = windows::Win32::Foundation::BOOL(1);
    // SAFETY: the parameter is one BOOL.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_err() || on.as_bool()
}

/// Windows' own "Transparency effects" switch, for the current user.
pub fn set_transparency(on: bool) -> Result<(), String> {
    if crate::package::blocks_registry_write("Transparency effects") {
        return Err("The Store package cannot change transparency effects".into());
    }
    let value = u32::from(on);
    // SAFETY: `value` is one DWORD and the strings are static.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("EnableTransparency"),
            REG_DWORD.0,
            Some(&value as *const u32 as *const core::ffi::c_void),
            std::mem::size_of::<u32>() as u32,
        )
    };
    if status.0 != 0 {
        return Err(format!("registry error {}", status.0));
    }
    // Tells Windows and open programs to repaint.
    // SAFETY: a static string that outlives the notification.
    unsafe {
        SendNotifyMessageW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
        )
    }
    .map_err(|e| e.to_string())
}

/// Windows' own "Animation effects" switch.
pub fn set_animations(on: bool) -> Result<(), String> {
    // SAFETY: this parameter takes the BOOL itself in the pointer argument.
    unsafe {
        SystemParametersInfoW(
            SPI_SETCLIENTAREAANIMATION,
            0,
            Some(usize::from(on) as *mut core::ffi::c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
    .map_err(|e| e.to_string())
}

pub fn system_state() -> SystemState {
    SystemState {
        search_service: service_running(w!("WSearch")),
        recent_history: user_flag(
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            w!("Start_TrackDocs"),
        ),
        transparency: user_flag(
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("EnableTransparency"),
        ),
        animations: animations_enabled(),
    }
}
