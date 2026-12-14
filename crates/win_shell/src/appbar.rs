use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, MONITORINFOF_PRIMARY, SM_CXSCREEN};

/// Physical display descriptor used for multi-monitor TopBar orchestration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorDescriptor {
    pub hmonitor: isize,
    pub rect: RECT,
    pub is_primary: bool,
    pub dpi: u32,
}

impl MonitorDescriptor {
    pub fn width(&self) -> i32 {
        (self.rect.right - self.rect.left).max(1)
    }

    pub fn height(&self) -> i32 {
        (self.rect.bottom - self.rect.top).max(1)
    }
}

unsafe extern "system" fn collect_monitor_cb(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _lprect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let out = &mut *(lparam.0 as *mut Vec<MonitorDescriptor>);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmonitor, &mut mi).as_bool() {
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let _ = GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        out.push(MonitorDescriptor {
            hmonitor: hmonitor.0 as isize,
            rect: mi.rcMonitor,
            is_primary: (mi.dwFlags & MONITORINFOF_PRIMARY) != 0,
            dpi: dpi_x.max(96),
        });
    }
    BOOL(1)
}

/// Enumerates all currently attached physical monitors (primary monitor first, then left-to-right).
pub fn enumerate_monitors() -> Vec<MonitorDescriptor> {
    let mut list: Vec<MonitorDescriptor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(collect_monitor_cb),
            LPARAM(&mut list as *mut Vec<MonitorDescriptor> as isize),
        );
    }
    list.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| a.rect.left.cmp(&b.rect.left))
            .then_with(|| a.rect.top.cmp(&b.rect.top))
    });
    list
}

/// Reserves the top edge of a monitor for the macOS-style Finder Bar
/// so maximized windows sit cleanly underneath it (matching macOS behavior).
pub struct TopAppBarGuard {
    hwnd: HWND,
    registered: bool,
}

impl TopAppBarGuard {
    pub fn register(hwnd: HWND, height_px: i32) -> Self {
        let mut guard = Self {
            hwnd,
            registered: false,
        };
        guard.update_height(height_px);
        guard
    }

    pub fn register_on_rect(hwnd: HWND, monitor_rect: RECT, height_px: i32) -> Self {
        let mut guard = Self {
            hwnd,
            registered: false,
        };
        guard.update_rect(monitor_rect, height_px);
        guard
    }

    pub fn update_height(&mut self, height_px: i32) {
        let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(320);
        let screen_h = (height_px.max(20)).saturating_mul(2);
        self.update_rect(
            RECT {
                left: 0,
                top: 0,
                right: screen_w,
                bottom: screen_h,
            },
            height_px,
        );
    }

    pub fn update_rect(&mut self, monitor_rect: RECT, height_px: i32) {
        unsafe {
            let h = height_px.max(20);
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                uEdge: ABE_TOP,
                rc: RECT {
                    left: monitor_rect.left,
                    top: monitor_rect.top,
                    right: monitor_rect.right,
                    bottom: monitor_rect.top + h,
                },
                ..Default::default()
            };

            if !self.registered {
                SHAppBarMessage(ABM_NEW, &mut abd);
                self.registered = true;
            }
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            abd.rc.left = monitor_rect.left;
            abd.rc.right = monitor_rect.right;
            abd.rc.bottom = abd.rc.top + h;
            SHAppBarMessage(ABM_SETPOS, &mut abd);
        }
        crate::taskbar::enforce_taskbar_hidden();
    }

    pub fn unregister(&mut self) {
        if self.registered {
            unsafe {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    hWnd: self.hwnd,
                    ..Default::default()
                };
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
            self.registered = false;
        }
    }
}

impl Drop for TopAppBarGuard {
    fn drop(&mut self) {
        self.unregister();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_at_least_one_valid_primary_monitor() {
        let monitors = enumerate_monitors();
        assert!(!monitors.is_empty(), "Expected at least one monitor");
        assert!(monitors[0].width() >= 320);
        assert!(monitors[0].height() >= 200);
        assert!(monitors[0].dpi >= 96);
    }
}
