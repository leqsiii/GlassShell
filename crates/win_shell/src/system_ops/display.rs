//! Projection mode, HDR and the current display mode.

use super::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};

/// Current multi-display projection topology reported by Windows Display Configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayTopology {
    Internal,
    Clone,
    Extend,
    External,
    Unknown,
}

/// Queries the current Windows display projection topology via `QueryDisplayConfig`.
pub fn get_display_topology() -> DisplayTopology {
    unsafe {
        let mut num_paths = 0u32;
        let mut num_modes = 0u32;
        if GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &mut num_paths, &mut num_modes)
            .is_err()
        {
            return DisplayTopology::Unknown;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths.max(1) as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes.max(1) as usize];
        let mut topo = DISPLAYCONFIG_TOPOLOGY_ID::default();
        if QueryDisplayConfig(
            QDC_DATABASE_CURRENT,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            Some(&mut topo),
        )
        .is_err()
        {
            return DisplayTopology::Unknown;
        }
        if topo == DISPLAYCONFIG_TOPOLOGY_INTERNAL {
            DisplayTopology::Internal
        } else if topo == DISPLAYCONFIG_TOPOLOGY_CLONE {
            DisplayTopology::Clone
        } else if topo == DISPLAYCONFIG_TOPOLOGY_EXTEND {
            DisplayTopology::Extend
        } else if topo == DISPLAYCONFIG_TOPOLOGY_EXTERNAL {
            DisplayTopology::External
        } else {
            DisplayTopology::Unknown
        }
    }
}

/// Applies a Windows display projection topology using `DisplaySwitch.exe`.
pub fn set_display_topology(mode: DisplayTopology) -> bool {
    let arg = match mode {
        DisplayTopology::Internal => "/internal",
        DisplayTopology::Clone => "/clone",
        DisplayTopology::Extend => "/extend",
        DisplayTopology::External => "/external",
        DisplayTopology::Unknown => return false,
    };
    Command::new(sys32_exe("DisplaySwitch.exe"))
        .arg(arg)
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .is_ok()
}

pub(super) fn find_primary_display_path_index(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
) -> Option<usize> {
    if paths.is_empty() {
        return None;
    }
    for (idx, path) in paths.iter().enumerate() {
        let mode_idx = unsafe { path.sourceInfo.Anonymous.modeInfoIdx };
        if mode_idx != u32::MAX {
            if let Some(mode) = modes.get(mode_idx as usize) {
                if mode.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
                    let pos = unsafe { mode.Anonymous.sourceMode.position };
                    if pos.x == 0 && pos.y == 0 {
                        return Some(idx);
                    }
                }
            }
        }
    }
    Some(0)
}

/// Returns `(hdr_supported, hdr_enabled)` on the primary display via `DisplayConfigGetDeviceInfo`.
pub fn get_primary_hdr_state() -> (bool, bool) {
    unsafe {
        let mut num_paths = 0u32;
        let mut num_modes = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut num_paths, &mut num_modes)
            .is_err()
        {
            return (false, false);
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths.max(1) as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes.max(1) as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            None,
        )
        .is_err()
        {
            return (false, false);
        }
        let active_paths = &paths[..num_paths as usize];
        let active_modes = &modes[..num_modes as usize];
        let primary_idx = find_primary_display_path_index(active_paths, active_modes);
        for idx in primary_idx
            .into_iter()
            .chain((0..active_paths.len()).filter(move |&i| Some(i) != primary_idx))
        {
            let path = &active_paths[idx];
            let mut info = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            info.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                size: std::mem::size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            };
            if DisplayConfigGetDeviceInfo(&mut info.header) == 0 {
                let bits = info.Anonymous.value;
                let supported = (bits & 0x1) != 0;
                let enabled = (bits & 0x2) != 0;
                return (supported, enabled);
            }
        }
        (false, false)
    }
}

/// Enables or disables Windows HDR on the primary active display via `DisplayConfigSetDeviceInfo`.
pub fn set_primary_hdr_enabled(enabled: bool) -> bool {
    unsafe {
        let mut num_paths = 0u32;
        let mut num_modes = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut num_paths, &mut num_modes)
            .is_err()
        {
            return false;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths.max(1) as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes.max(1) as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            None,
        )
        .is_err()
        {
            return false;
        }
        let active_paths = &paths[..num_paths as usize];
        let active_modes = &modes[..num_modes as usize];
        let primary_idx = find_primary_display_path_index(active_paths, active_modes);
        for idx in primary_idx
            .into_iter()
            .chain((0..active_paths.len()).filter(move |&i| Some(i) != primary_idx))
        {
            let path = &active_paths[idx];
            let mut set_hdr = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE::default();
            set_hdr.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
                size: std::mem::size_of::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            };
            set_hdr.Anonymous.value = if enabled { 1 } else { 0 };
            if DisplayConfigSetDeviceInfo(&set_hdr.header) == 0 {
                return true;
            }
        }
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayModeInfo {
    pub width: u32,
    pub height: u32,
    pub scale_pct: u32,
}

/// Physical resolution (pixels) of the primary monitor, matching the Top Bar runtime.
pub fn topbar_primary_resolution() -> (u32, u32) {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if !hmon.is_invalid() {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let width = (mi.rcMonitor.right - mi.rcMonitor.left).max(0) as u32;
                let height = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(0) as u32;
                if width > 0 && height > 0 {
                    return (width, height);
                }
            }
        }
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut dm).as_bool() {
            return (dm.dmPelsWidth, dm.dmPelsHeight);
        }
        (0, 0)
    }
}

/// Maximum usable TopBar width (DIP) for the current primary monitor.
pub fn topbar_monitor_max_width_dip() -> f32 {
    unsafe {
        let (width_px, _) = topbar_primary_resolution();
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut dpi_x = 0u32;
        let mut dpi_y = 0u32;
        let dpi = if !hmon.is_invalid()
            && GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
            && dpi_x > 0
        {
            dpi_x
        } else {
            GetDpiForSystem().max(96)
        };
        let dpi_f = dpi.max(96) as f32;
        let dip = width_px as f32 * 96.0 / dpi_f;
        if dip.is_finite() && dip > 0.0 {
            dip.clamp(
                glass_core::TOPBAR_USABLE_WIDTH_MIN,
                glass_core::TOPBAR_USABLE_WIDTH_MAX,
            )
        } else {
            glass_core::TOPBAR_USABLE_WIDTH_DEFAULT
        }
    }
}

/// Primary display resolution and DPI scaling %.
pub fn get_current_display_info() -> DisplayModeInfo {
    unsafe {
        let mut cur = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let mut dpi_x = 0u32;
        let mut dpi_y = 0u32;
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let dpi = if !hmon.is_invalid()
            && GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
            && dpi_x > 0
        {
            dpi_x
        } else {
            GetDpiForSystem()
        };
        let scale_pct = ((dpi as f32 / 96.0) * 100.0).round() as u32;
        if !EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut cur).as_bool() {
            return DisplayModeInfo {
                width: 0,
                height: 0,
                scale_pct: scale_pct.max(100),
            };
        }
        DisplayModeInfo {
            width: cur.dmPelsWidth,
            height: cur.dmPelsHeight,
            scale_pct: scale_pct.max(100),
        }
    }
}
