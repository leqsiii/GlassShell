//! Focus Assist, accessibility and other system toggles.

use super::*;

pub(super) const FOCUS_NOTIF_SUBKEY: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings");
const FOCUS_TOASTS_VALUE: PCWSTR = w!("NOC_GLOBAL_SETTING_TOASTS_ENABLED");

/// Returns `true` when global toast notifications are disabled (`NOC_GLOBAL_SETTING_TOASTS_ENABLED == 0`).
pub fn is_focus_dnd_active() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            FOCUS_NOTIF_SUBKEY,
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut val: u32 = 1;
        let mut size = std::mem::size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            FOCUS_TOASTS_VALUE,
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok && val == 0
    }
}

pub fn open_hotspot_settings() {
    shell_exec("open", "ms-settings:network-mobilehotspot", "");
}

pub fn open_camera_settings() {
    shell_exec("open", "ms-settings:camera", "");
}

pub fn open_camera_app() {
    shell_exec("open", "microsoft.windows.camera:", "");
}

pub fn open_location_privacy_settings() {
    shell_exec("open", "ms-settings:privacy-location", "");
}

pub fn open_airplane_mode_settings() {
    shell_exec("open", "ms-settings:network-airplanemode", "");
}

pub fn open_accessibility_settings() {
    shell_exec("open", "ms-settings:easeofaccess", "");
}

pub fn open_color_filters_settings() {
    shell_exec("open", "ms-settings:easeofaccess-colorfilter", "");
}

pub fn open_high_contrast_settings() {
    shell_exec("open", "ms-settings:easeofaccess-highcontrast", "");
}

pub fn open_captions_settings() {
    shell_exec("open", "ms-settings:easeofaccess-closedcaptioning", "");
}

pub fn open_narrator_settings() {
    shell_exec("open", "ms-settings:easeofaccess-narrator", "");
}

pub fn launch_magnifier() {
    let exe = sys32_exe("Magnify.exe");
    shell_exec("open", &exe, "");
}

pub fn is_magnifier_running() -> bool {
    unsafe {
        FindWindowW(w!("MagUIClass"), PCWSTR::null())
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
            || FindWindowW(w!("Screen Magnifier Window"), PCWSTR::null())
                .map(|h| !h.0.is_null())
                .unwrap_or(false)
    }
}

pub fn toggle_magnifier() -> bool {
    if is_magnifier_running() {
        send_key_chord(VK_LWIN, VK_ESCAPE);
        false
    } else {
        launch_magnifier();
        true
    }
}

pub fn is_live_captions_running() -> bool {
    unsafe {
        FindWindowW(w!("LiveCaptionsDesktopWindow"), PCWSTR::null())
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
    }
}

pub fn toggle_live_captions() -> bool {
    if get_windows_build_number() >= 22621 {
        let was = is_live_captions_running();
        send_win_ctrl_vk(b'L' as u16);
        !was
    } else {
        open_captions_settings();
        false
    }
}

pub fn is_high_contrast_enabled() -> bool {
    unsafe {
        let mut hc = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut _ as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            return (hc.dwFlags & HCF_HIGHCONTRASTON) != HIGHCONTRASTW_FLAGS(0);
        }
    }
    false
}

pub fn toggle_high_contrast() -> bool {
    unsafe {
        let mut hc = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let _ = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut _ as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let enable = (hc.dwFlags & HCF_HIGHCONTRASTON) == HIGHCONTRASTW_FLAGS(0);
        if enable {
            hc.dwFlags |= HCF_HIGHCONTRASTON;
        } else {
            hc.dwFlags &= !HCF_HIGHCONTRASTON;
        }
        if SystemParametersInfoW(
            SPI_SETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut _ as *mut core::ffi::c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .is_ok()
        {
            return enable;
        }
        open_high_contrast_settings();
        enable
    }
}

pub fn is_narrator_running() -> bool {
    unsafe {
        FindWindowW(w!("NarratorHelperWindow"), PCWSTR::null())
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
    }
}

pub fn toggle_narrator() -> bool {
    let was = is_narrator_running();
    send_win_ctrl_vk(VK_RETURN.0);
    !was
}

pub fn is_osk_running() -> bool {
    unsafe {
        FindWindowW(w!("OSKMainClass"), PCWSTR::null())
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
            || FindWindowW(w!("IPTip_Main_Window"), PCWSTR::null())
                .map(|h| !h.0.is_null())
                .unwrap_or(false)
    }
}

pub fn toggle_osk() -> bool {
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("OSKMainClass"), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                return false;
            }
        }
    }
    open_osk();
    true
}

/// Whether Win+Ctrl+C can switch the filters. The Store package cannot turn the shortcut on.
pub fn color_filters_switchable() -> bool {
    !crate::package::is_packaged()
        || read_reg_dword(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\ColorFiltering"),
            w!("HotkeyEnabled"),
        ) == Some(1)
}

pub fn toggle_color_filters() -> bool {
    let was = is_color_filters_enabled();
    if !color_filters_switchable() {
        // Only Windows can switch the shortcut on for the package, so the user does it there.
        open_color_filters_settings();
        return was;
    }
    if !crate::package::is_packaged() {
        enable_color_filter_shortcut();
    }
    send_win_ctrl_vk(b'C' as u16);
    !was
}

/// Win+Ctrl+C works only while Windows allows it.
pub(super) fn enable_color_filter_shortcut() {
    unsafe {
        let mut hkey = HKEY::default();
        let mut disp = Default::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\ColorFiltering"),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            Some(&mut disp),
        )
        .is_ok()
        {
            let hot_bytes = 1u32.to_le_bytes();
            let _ = RegSetValueExW(hkey, w!("HotkeyEnabled"), 0, REG_DWORD, Some(&hot_bytes));
            let _ = RegCloseKey(hkey);
        }
    }
}

pub fn is_airplane_mode_enabled() -> bool {
    read_reg_dword(
        HKEY_LOCAL_MACHINE,
        w!(r"SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState"),
        w!(""),
    )
    .map(|v| v == 1)
    .unwrap_or(false)
}

pub fn is_color_filters_enabled() -> bool {
    read_reg_dword(
        HKEY_CURRENT_USER,
        w!(r"Software\Microsoft\ColorFiltering"),
        w!("Active"),
    )
    .map(|v| v == 1)
    .unwrap_or(false)
}
