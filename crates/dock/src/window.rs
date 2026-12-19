use crate::drop_target::{extract_paths_from_hdrop, DockDropTarget, DropCallbacks};
use crate::model::{DockItemKind, DockModel};
use crate::preview::DwmPreviewPopup;
use crate::renderer::DockRenderer;
use glass_core::{resolve_dock_monitor_index, AppConfig, DockConfig, PinnedApp, ThemeConfig};
use glass_gfx::{
    apply_backdrop_ex, apply_rounded_window_region, compute_backdrop_inset_for_os,
    defer_window_pos_pair, dismiss_active_modal, dpi_from_wm_dpichanged, is_windows_11_or_newer,
    paint_transparent_backdrop, show_glass_popover_themed_rtl, BackdropStyle, GfxSurface,
    PopoverAnchor, PopoverEntry, RoundedBlurBackdrop,
};
use glass_win_shell::{
    activate_or_toggle_window, capture_window_snapshot, check_desktop_and_dock_overlap,
    close_all_windows, close_window, enforce_taskbar_hidden, enumerate_app_windows,
    enumerate_monitors, handle_end_session_window_msg, hide_window_to_tray,
    is_any_window_maximized_or_overlapping_dock, is_energy_saver_effective,
    is_foreground_fullscreen, is_on_desktop, is_protected_system_process, launch_app,
    launch_app_as_admin, open_file_location, open_paths_with_app, open_recycle_bin,
    open_start_menu, parse_energy_saver_broadcast, resolve_dropped_path, restore_and_focus_window,
    restore_taskbar, terminate_app_process, trigger_haptic, BottomAppBarGuard, HapticCue,
    MonitorDescriptor, PowerSettingNotifyGuard, TaskbarGuard, WinXAction, WindowInfo,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, InvalidateRect, SetWindowRgn, HRGN};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{RegisterDragDrop, RevokeDragDrop};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, Shell_NotifyIconW, HDROP, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD,
    NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos,
    GetWindow, IsWindow, IsWindowVisible, KillTimer, LoadCursorW, LoadIconW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetCursor,
    SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, CW_USEDEFAULT, GW_HWNDNEXT,
    HMENU, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDI_APPLICATION, LWA_ALPHA, MSGFLT_ALLOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOREDRAW, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE,
    SW_SHOWNOACTIVATE, WINDOWPOS, WM_APP, WM_CANCELMODE, WM_CAPTURECHANGED, WM_COPYDATA,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_ENDSESSION, WM_ERASEBKGND,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_POWERBROADCAST,
    WM_QUERYENDSESSION, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_TIMER, WM_USER,
    WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

pub const WM_APP_WINDOWS_CHANGED: u32 = WM_APP + 1;
const WM_APP_DEFERRED_DOCK_RCLICK: u32 = WM_APP + 2;
const WM_APP_DOCK_ICON_READY: u32 = WM_APP + 205;
const WM_TRAY_ICON: u32 = WM_USER + 100;
const WM_COPYGLOBALDATA: u32 = 0x0049;
const TIMER_AUTOHIDE_ID: usize = 88;
const TIMER_REVEAL_ID: usize = 89;
const TIMER_PREVIEW_SHOW_ID: usize = 90;
const TIMER_WATCHDOG_ID: usize = 91;
const TIMER_BACKDROP_SETTLE_ID: usize = 93;
const TIMER_DRAG_ACTIVATE_ID: usize = 94;
const DRAG_HOVER_ACTIVATE_MS: u32 = 380;

static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

/// Adaptive watchdog policy: arms the 750ms timer ONLY while the pointer is hovering the Dock
/// or the Dock is edge-revealed (to guard dropped `WM_MOUSELEAVE`), and disarms it completely at idle.
pub(crate) const fn compute_dock_watchdog_interval_ms(
    enabled: bool,
    fullscreen_hidden: bool,
    tracking_mouse: bool,
    edge_revealed: bool,
) -> Option<u32> {
    if enabled && !fullscreen_hidden && (tracking_mouse || edge_revealed) {
        Some(750)
    } else {
        None
    }
}

fn compute_backdrop_pill_px(
    pill_rect_dip: (f32, f32, f32, f32),
    corner_radius_dip: f32,
    dpi: f32,
) -> (f32, f32, f32, f32, f32) {
    let scale = (dpi / 96.0).max(1.0);
    let radius_dip = corner_radius_dip.min(pill_rect_dip.3 * 0.48);
    (
        pill_rect_dip.0 * scale + 0.5,
        pill_rect_dip.1 * scale + 0.5,
        (pill_rect_dip.2 * scale - 1.0).max(1.0),
        (pill_rect_dip.3 * scale - 1.0).max(1.0),
        (radius_dip * scale - 0.5).max(0.0),
    )
}

// Start Menu Win+X Power User IDs (matching user Screenshot 2)
const WINX_PROGRAMS: usize = 2001;
const WINX_MOBILITY: usize = 2002;
const WINX_POWER: usize = 2003;
const WINX_EVENT: usize = 2004;
const WINX_SYSTEM: usize = 2005;
const WINX_DEVMAN: usize = 2006;
const WINX_NET: usize = 2007;
const WINX_DISK: usize = 2008;
const WINX_COMPMGMT: usize = 2009;
const WINX_PWSH: usize = 2010;
const WINX_PWSH_ADMIN: usize = 2011;
const WINX_TASKMGR: usize = 2012;
const WINX_CONTROL: usize = 2013;
const WINX_EXPLORER: usize = 2014;
const WINX_SEARCH: usize = 2015;
const WINX_RUN: usize = 2016;
const WINX_DESKTOP: usize = 2017;
const WINX_REMOVE_START: usize = 2018;
const WINX_REMOVE_LAUNCHPAD: usize = 2019;
const WINX_OPEN_LAUNCHPAD: usize = 2020;

// General Dock Context Menu IDs
const CMD_ACTIVATE: usize = 1001;
const CMD_LAUNCH_NEW: usize = 1002;
const CMD_PIN_TOGGLE: usize = 1003;
const CMD_CLOSE_WIN: usize = 1004;
const CMD_OPEN_SETTINGS: usize = 1005;
const CMD_OPEN_SPOTLIGHT: usize = 1006;
const CMD_OPEN_LAUNCHPAD: usize = 1007;
const CMD_TOGGLE_TASKBAR: usize = 1008;
const CMD_TOGGLE_AUTOHIDE: usize = 1009;
const CMD_EMPTY_RECYCLE_BIN: usize = 1010;
const CMD_REMOVE_SEARCH: usize = 1011;
const CMD_HIDE_TO_TRAY: usize = 1012;
const CMD_ADD_SEPARATOR: usize = 1013;
const CMD_REMOVE_SEPARATOR: usize = 1014;
const CMD_OPEN_LOCATION: usize = 1015;
const CMD_RUN_AS_ADMIN: usize = 1016;
const CMD_CLOSE_ALL_WINS: usize = 1017;
const CMD_FORCE_QUIT: usize = 1018;
const CMD_OPEN_DOCK_SETTINGS: usize = 1019;
const CMD_TOGGLE_MAGNIFICATION: usize = 1020;
const CMD_OPEN_WIDGETS: usize = 1021;
const CMD_SHOW_DESKTOP: usize = 1022;
const CMD_DISABLE_DOCK: usize = 1023;

fn dock_item_executable_path(item: &crate::model::DockItem) -> Option<String> {
    let candidate = match &item.kind {
        DockItemKind::Pinned { path, .. } if !path.is_empty() => Some(path.clone()),
        DockItemKind::RunningApp { exe_path } if !exe_path.is_empty() => Some(exe_path.clone()),
        DockItemKind::MinimizedWindow { exe_path, .. } if !exe_path.is_empty() => {
            Some(exe_path.clone())
        }
        _ => None,
    };
    candidate.or_else(|| {
        item.windows
            .iter()
            .find(|w| !w.exe_path.is_empty())
            .map(|w| w.exe_path.clone())
    })
}

fn dock_item_has_real_file_path(item: &crate::model::DockItem) -> bool {
    dock_item_executable_path(item).is_some_and(|p| !p.is_empty() && !p.starts_with("shell:"))
}

fn dock_item_can_force_quit(item: &crate::model::DockItem) -> bool {
    if item.primary_hwnd().is_none() {
        return false;
    }
    match dock_item_executable_path(item) {
        Some(p) if !p.starts_with("shell:") => !is_protected_system_process(&p),
        _ => true,
    }
}

#[derive(Debug, Clone)]
pub enum DockAction {
    OpenLaunchpad,
    OpenSpotlight,
    OpenSettings,
    OpenDockSettings,
    OpenWidgetGallery,
    ExportBackup,
    ImportBackup,
    RestartApp,
    ConfigChanged(AppConfig),
    TopBarRefresh,
    Quit,
}

/// Tracks OLE drag hover across both `dock_hwnd` and `edge_trigger_hwnd` so
/// `drag_active` can never get stuck `true` when leaving the edge trigger without entering the Dock.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DockDragState {
    over_dock: bool,
    over_edge: bool,
}

impl DockDragState {
    pub(crate) fn on_dock_enter_or_over(&mut self) {
        self.over_dock = true;
    }

    pub(crate) fn on_edge_enter_or_over(&mut self) {
        self.over_edge = true;
    }

    /// Returns `true` when neither the Dock nor the edge trigger is hovered by a drag anymore.
    pub(crate) fn on_dock_leave(&mut self) -> bool {
        self.over_dock = false;
        !self.is_active()
    }

    /// Returns `true` when neither the Dock nor the edge trigger is hovered by a drag anymore.
    pub(crate) fn on_edge_leave(&mut self) -> bool {
        self.over_edge = false;
        !self.is_active()
    }

    pub(crate) fn on_drop(&mut self) {
        self.over_dock = false;
        self.over_edge = false;
    }

    pub(crate) fn is_active(&self) -> bool {
        self.over_dock || self.over_edge
    }
}

fn resolve_dock_monitor(cfg: &DockConfig) -> MonitorDescriptor {
    let monitors = enumerate_monitors();
    if monitors.is_empty() {
        let b = glass_gfx::monitor_from_cursor();
        return MonitorDescriptor {
            hmonitor: b.hmonitor,
            rect: b.rect,
            work_rect: b.work_rect,
            is_primary: b.is_primary,
            dpi: b.dpi.round() as u32,
        };
    }
    let idx = resolve_dock_monitor_index(cfg.monitor_mode, cfg.monitor_index, monitors.len());
    monitors[idx]
}

/// Bottom work-area reservation is only active when the Dock is genuinely pinned (always visible).
/// In auto-hide or smart-hide-on-overlap modes it stays disabled so maximized windows use the full
/// screen and never flicker/relayout on hover.
pub fn should_dock_reserve_work_area(cfg: &DockConfig) -> bool {
    cfg.enabled && cfg.reserve_work_area && !cfg.auto_hide && !cfg.auto_hide_maximized
}

struct DockHostState {
    dock_hwnd: HWND,
    backdrop_hwnd: HWND,
    composition_blur: Option<RoundedBlurBackdrop>,
    edge_trigger_hwnd: HWND,
    surface: GfxSurface,
    model: DockModel,
    renderer: DockRenderer,
    preview: Option<DwmPreviewPopup>,
    taskbar_guard: TaskbarGuard,
    bottom_appbar: Option<BottomAppBarGuard>,
    _power_notify: Option<PowerSettingNotifyGuard>,
    action_callback: Box<dyn FnMut(DockAction)>,
    dpi: f32,
    monitor_rect: RECT,
    screen_w_px: i32,
    screen_h_px: i32,
    overlay_x_px: i32,
    overlay_y_px: i32,
    overlay_w_px: i32,
    overlay_h_px: i32,
    tracking_mouse: bool,
    on_desktop: bool,
    has_maximized_or_overlapping: bool,
    edge_revealed: bool,
    drag_active: bool,
    drag_state: DockDragState,
    drag_hover_item_idx: Option<usize>,
    drag_hover_activated_idx: Option<usize>,
    press_origin_item_idx: Option<usize>,
    press_captured: bool,
    reorder_candidate_pinned_idx: Option<usize>,
    reorder_press_x_dip: f32,
    reorder_press_y_dip: f32,
    reorder_dragging: bool,
    reorder_moved: bool,
    menu_open: bool,
    dock_slid_hidden: bool,
    dock_window_visible: bool,
    backdrop_shown: bool,
    backdrop_recreate_pending: bool,
    backdrop_recreate_force: bool,
    battery_saver_active: bool,
    reveal_timer_armed: bool,
    watchdog_armed: bool,
    is_expanded: bool,
    needs_render: bool,
    animating: bool,
    last_frame: Instant,
    last_cache_prune: Instant,
    last_pill_rect_px: (i32, i32, i32, i32),
    last_pill_rect_dip: (f32, f32, f32, f32),
    last_pill_radius_px: i32,
    last_hit_rgn_px: Option<(i32, i32, i32, i32)>,
    pending_preview_id: Option<String>,
    pending_preview_windows: Vec<WindowInfo>,
    pending_preview_anchor: (i32, i32),
}

thread_local! {
    static HOST: RefCell<Option<DockHostState>> = const { RefCell::new(None) };
}

fn dip_to_px(dip: f32, dpi: f32) -> i32 {
    (dip * dpi / 96.0).round() as i32
}

fn px_to_dip(px: i32, dpi: f32) -> f32 {
    px as f32 * 96.0 / dpi
}

impl DockHostState {
    fn resting_reserved_height_px(&self) -> i32 {
        let cfg = &self.model.config.dock;
        let h_dip = (cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin).max(24.0);
        dip_to_px(h_dip, self.dpi).max(24)
    }

    fn sync_bottom_appbar(&mut self) {
        if should_dock_reserve_work_area(&self.model.config.dock) {
            let h_px = self.resting_reserved_height_px();
            if let Some(ref mut guard) = self.bottom_appbar {
                guard.update_rect(self.monitor_rect, h_px);
            } else {
                self.bottom_appbar = Some(BottomAppBarGuard::register_on_rect(
                    self.dock_hwnd,
                    self.monitor_rect,
                    h_px,
                ));
            }
        } else {
            self.bottom_appbar = None;
        }
    }

    fn prune_caches_now(&mut self) {
        let active_keys: Vec<String> = self
            .model
            .items
            .iter()
            .filter(|it| !it.is_separator() && !it.icon_key.is_empty())
            .map(|it| it.icon_key.clone())
            .collect();
        let refs: Vec<&str> = active_keys.iter().map(|s| s.as_str()).collect();
        self.renderer.prune_caches(&refs);
        self.last_cache_prune = Instant::now();
    }

    fn mark_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
        self.needs_render = true;
    }

    fn cancel_reorder_drag(&mut self, commit: bool) {
        let was_moved = self.reorder_moved;
        self.reorder_candidate_pinned_idx = None;
        self.reorder_dragging = false;
        self.reorder_moved = false;
        self.drag_active = false;
        self.drag_state.on_drop();
        self.model.dragging_pinned_idx = None;
        self.model.drag_cursor_x = None;
        unsafe {
            let _ = ReleaseCapture();
        }
        if commit && was_moved {
            let _ = self.model.config.save();
            let cfg = self.model.config.clone();
            (self.action_callback)(DockAction::ConfigChanged(cfg));
        }
        self.mark_animating();
    }

    fn dock_resting_top_px(&self) -> i32 {
        let cfg = &self.model.config.dock;
        let pill_h_dip = cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 6.0;
        self.monitor_rect.bottom - dip_to_px(pill_h_dip, self.dpi)
    }

    /// Dynamically adapts Dock, Backdrop, Edge Trigger, and Preview whenever monitor layout,
    /// configured target monitor, resolution, or DPI scaling changes. Returns `true` when changed.
    fn recompute_display_metrics(&mut self, force: bool) -> bool {
        let mon = resolve_dock_monitor(&self.model.config.dock);
        let screen_w = mon.width().max(320);
        let screen_h = mon.height().max(240);
        let dpi = (mon.dpi as f32).max(96.0);
        let changed = force
            || mon.rect != self.monitor_rect
            || screen_w != self.screen_w_px
            || screen_h != self.screen_h_px
            || (dpi - self.dpi).abs() > 0.5;
        if !changed {
            return false;
        }

        self.monitor_rect = mon.rect;
        self.screen_w_px = screen_w;
        self.screen_h_px = screen_h;
        self.dpi = dpi;
        self.overlay_x_px = 0;
        self.overlay_y_px = 0;
        self.overlay_w_px = 0;
        self.overlay_h_px = 0;
        self.last_pill_rect_px = (0, 0, 0, 0);
        self.last_pill_radius_px = 0;
        self.last_hit_rgn_px = None;

        self.cancel_pending_preview();
        if let Some(ref p) = self.preview {
            p.hide();
        }
        self.model.preview_visible = false;

        if self.dock_slid_hidden
            && !self.model.is_fullscreen_hidden
            && self.model.config.dock.enabled
        {
            self.arm_edge_trigger(true);
        }
        self.sync_overlay_bounds(self.is_expanded);
        self.sync_bottom_appbar();
        self.refresh_windows_inner(true);
        true
    }

    /// Keeps `dock_hwnd` at a FIXED full expanded height so hovering/unhovering NEVER resizes
    /// the DXGI swapchain or moves `dock_hwnd` vertically (completely eliminating the 1ms ghost
    /// copy above the dock and rapid hover blinking!).
    /// Input click-through above the resting dock is handled cleanly by `sync_dock_hit_region`.
    fn sync_overlay_bounds(&mut self, expanded: bool) {
        let cfg = &self.model.config.dock;
        let max_w_dip = self
            .model
            .max_possible_pill_width()
            .min(px_to_dip(self.screen_w_px, self.dpi) - 16.0);
        // Always allocate the full expanded height so hover NEVER calls SetWindowPos / ResizeBuffers!
        let full_h_dip = (cfg.max_icon_size + cfg.bottom_margin + 64.0)
            .max(cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 44.0);

        let new_w_px = dip_to_px(max_w_dip, self.dpi).max(200);
        let new_h_px = dip_to_px(full_h_dip, self.dpi).max(80);
        let new_x_px = self.monitor_rect.left + (self.screen_w_px - new_w_px) / 2;
        let new_y_px = self.monitor_rect.bottom - new_h_px;

        self.is_expanded = expanded;

        if new_w_px != self.overlay_w_px
            || new_h_px != self.overlay_h_px
            || new_x_px != self.overlay_x_px
            || new_y_px != self.overlay_y_px
        {
            self.overlay_x_px = new_x_px;
            self.overlay_y_px = new_y_px;
            self.overlay_w_px = new_w_px;
            self.overlay_h_px = new_h_px;
            if self.last_hit_rgn_px.is_some() {
                self.last_hit_rgn_px = None;
                unsafe {
                    let _ = SetWindowRgn(self.dock_hwnd, HRGN::default(), true);
                }
            }

            let _ = self
                .surface
                .resize(new_w_px as u32, new_h_px as u32, self.dpi);
            // Render fresh content BEFORE resizing/moving the HWND so DWM never stretches stale pixels!
            let canvas_w = px_to_dip(new_w_px, self.dpi);
            let canvas_h = px_to_dip(new_h_px, self.dpi);
            let (_, metrics) = self.model.update_and_layout(0.001, canvas_w, canvas_h);
            let effective_blur = self.effective_blur_enabled();
            if let Err(e) = self.renderer.draw(
                &self.surface,
                &self.model,
                &metrics,
                self.dock_hwnd,
                WM_APP_DOCK_ICON_READY,
                effective_blur,
            ) {
                if self
                    .surface
                    .recover_after_error(self.dock_hwnd, e.code().0)
                    .unwrap_or(false)
                {
                    self.renderer.clear_gpu_bitmaps();
                    self.needs_render = true;
                }
            }

            unsafe {
                if self.composition_blur.is_some() {
                    defer_window_pos_pair(
                        (
                            self.dock_hwnd,
                            HWND_TOPMOST,
                            new_x_px,
                            new_y_px,
                            new_w_px,
                            new_h_px,
                            SWP_NOACTIVATE | SWP_NOREDRAW,
                        ),
                        (
                            self.backdrop_hwnd,
                            self.dock_hwnd,
                            new_x_px,
                            new_y_px,
                            new_w_px,
                            new_h_px,
                            SWP_NOACTIVATE | SWP_NOREDRAW,
                        ),
                    );
                } else {
                    let _ = SetWindowPos(
                        self.dock_hwnd,
                        HWND_TOPMOST,
                        new_x_px,
                        new_y_px,
                        new_w_px,
                        new_h_px,
                        SWP_NOACTIVATE | SWP_NOREDRAW,
                    );
                }
            }
        }

        self.sync_dock_hit_region(expanded);
    }

    /// Updates ONLY the Win32 hit-test/clip region of `dock_hwnd` (zero swapchain resize, zero move):
    /// - Expanded (hover/drag/animating): `None` -> full overlay active for magnified icons & tooltips
    /// - Resting idle: tight rectangle around the resting pill so clicks above the Dock pass through to apps!
    fn sync_dock_hit_region(&mut self, expanded: bool) {
        if self.overlay_w_px <= 0 || self.overlay_h_px <= 0 {
            return;
        }
        let any_magnified = self.model.items.iter().any(|it| {
            !it.is_separator() && it.size_spring.value > self.model.config.dock.icon_size + 0.5
        });
        let preview_open = self
            .preview
            .as_ref()
            .map(|p| p.is_visible())
            .unwrap_or(false);
        let keep_unclipped = expanded
            || any_magnified
            || preview_open
            || self.model.mouse_x.is_some()
            || self.model.drop_hover_x.is_some();

        if keep_unclipped {
            if self.last_hit_rgn_px.is_some() {
                self.last_hit_rgn_px = None;
                unsafe {
                    let _ = SetWindowRgn(self.dock_hwnd, HRGN::default(), true);
                }
            }
            return;
        }
        let cfg = &self.model.config.dock;
        let pill_w_dip = self
            .last_pill_rect_dip
            .2
            .max(self.model.resting_pill_width());
        let pill_h_dip = cfg.icon_size + cfg.padding_y * 2.0 + 4.0;
        let canvas_w_dip = px_to_dip(self.overlay_w_px, self.dpi);
        let pill_left_dip = if self.last_pill_rect_dip.2 > 1.0 {
            self.last_pill_rect_dip.0
        } else {
            (canvas_w_dip - pill_w_dip) * 0.5
        };

        let l = (dip_to_px(pill_left_dip - 16.0, self.dpi)).max(0);
        let r = (dip_to_px(pill_left_dip + pill_w_dip + 16.0, self.dpi)).min(self.overlay_w_px);
        let active_h_px = dip_to_px(pill_h_dip + cfg.bottom_margin + 18.0, self.dpi);
        let t = (self.overlay_h_px - active_h_px).max(0);
        let b = self.overlay_h_px;

        let next = Some((l, t, r, b));
        if next != self.last_hit_rgn_px {
            self.last_hit_rgn_px = next;
            unsafe {
                let rgn = CreateRectRgn(l, t, r, b);
                if !rgn.0.is_null() && SetWindowRgn(self.dock_hwnd, rgn, true) == 0 {
                    let _ = windows::Win32::Graphics::Gdi::DeleteObject(rgn);
                }
            }
        }
    }

    fn refresh_battery_saver_state(&mut self) -> bool {
        let next = if self.model.config.battery.reduce_effects_on_battery_saver {
            is_energy_saver_effective()
        } else {
            false
        };
        self.set_battery_saver_active(next)
    }

    fn set_battery_saver_active(&mut self, next: bool) -> bool {
        let old_blur = self.effective_blur_enabled();
        let changed = next != self.battery_saver_active;
        self.battery_saver_active = next;
        if changed {
            let new_blur = self.effective_blur_enabled();
            if new_blur != old_blur {
                self.apply_blur_backdrop_transition(new_blur, self.model.config.theme.dark_mode);
                if let Some(ref p) = self.preview {
                    p.update_settings_themed_ex(
                        &self.model.config.dock,
                        &self.model.config.theme,
                        new_blur,
                    );
                }
            }
        }
        changed
    }

    fn apply_blur_backdrop_transition(&mut self, blur: bool, dark: bool) {
        if self.composition_blur.is_none() {
            apply_backdrop_ex(
                self.backdrop_hwnd,
                if blur {
                    BackdropStyle::BlurBehind
                } else {
                    BackdropStyle::None
                },
                dark,
                true,
            );
            unsafe {
                if blur
                    && self.model.config.dock.enabled
                    && !self.model.is_fullscreen_hidden
                    && !self.dock_slid_hidden
                {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_SHOWNOACTIVATE);
                } else {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                    self.backdrop_shown = false;
                }
            }
        } else if !blur {
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            if self.backdrop_shown {
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.backdrop_shown = false;
            self.cancel_backdrop_recreate();
        }
        self.last_pill_rect_px = (0, 0, 0, 0);
        self.last_pill_radius_px = 0;
        self.needs_render = true;
    }

    fn effective_blur_enabled(&self) -> bool {
        self.model.config.effective_blur(self.battery_saver_active)
    }

    fn is_backdrop_active(&self) -> bool {
        self.model.config.dock.enabled
            && self.dock_window_visible
            && !self.dock_slid_hidden
            && !self.model.is_fullscreen_hidden
            && self.backdrop_shown
            && self.effective_blur_enabled()
    }

    /// Guarantees `backdrop_hwnd` is strictly below `dock_hwnd` in the TOPMOST Z-order band so
    /// the blur layer can NEVER float in front of `dock_hwnd` and blur the Dock icons.
    fn ensure_backdrop_below_dock(&self) {
        if !self.is_backdrop_active()
            || self.dock_hwnd.0.is_null()
            || self.backdrop_hwnd.0.is_null()
        {
            return;
        }
        unsafe {
            if !IsWindowVisible(self.dock_hwnd).as_bool() {
                return;
            }
            let next_below = GetWindow(self.dock_hwnd, GW_HWNDNEXT).unwrap_or_default();
            if next_below == self.backdrop_hwnd {
                return;
            }
            let _ = SetWindowPos(
                self.dock_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
            );
            let _ = SetWindowPos(
                self.backdrop_hwnd,
                self.dock_hwnd,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
            );
        }
    }

    fn cancel_backdrop_recreate(&mut self) {
        if self.backdrop_recreate_pending {
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_BACKDROP_SETTLE_ID);
            }
            self.backdrop_recreate_pending = false;
            self.backdrop_recreate_force = false;
        }
    }

    fn schedule_backdrop_zorder_settle(&mut self, delay_ms: u32) {
        if self.model.config.dock.enabled
            && !self.model.is_fullscreen_hidden
            && self.effective_blur_enabled()
        {
            self.backdrop_recreate_pending = true;
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_BACKDROP_SETTLE_ID, delay_ms, None);
            }
        }
    }

    fn schedule_backdrop_recreate(&mut self, delay_ms: u32) {
        if self.model.config.dock.enabled
            && !self.model.is_fullscreen_hidden
            && self.effective_blur_enabled()
        {
            self.backdrop_recreate_pending = true;
            self.backdrop_recreate_force = true;
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_BACKDROP_SETTLE_ID, delay_ms, None);
            }
        }
    }

    fn settle_backdrop_window(&mut self, force_recreate: bool) {
        if !self.is_backdrop_active()
            || self.overlay_w_px <= 0
            || self.overlay_h_px <= 0
            || self.last_pill_rect_dip.2 <= 1.0
            || self.last_pill_rect_dip.3 <= 1.0
        {
            return;
        }
        let backdrop_valid =
            !self.backdrop_hwnd.0.is_null() && unsafe { IsWindow(self.backdrop_hwnd).as_bool() };
        if self.composition_blur.is_some() && !force_recreate && backdrop_valid {
            // Avoid destroying and recreating WinRT Composition targets/brushes on ordinary
            // window transitions or Dock clicks (which leaks/churns GPU shader & visual memory).
            self.ensure_backdrop_below_dock();
            return;
        }
        self.recreate_backdrop_window();
    }

    fn recreate_backdrop_window(&mut self) {
        if !self.is_backdrop_active()
            || self.overlay_w_px <= 0
            || self.overlay_h_px <= 0
            || self.last_pill_rect_dip.2 <= 1.0
            || self.last_pill_rect_dip.3 <= 1.0
        {
            return;
        }
        if self.composition_blur.is_some() {
            unsafe {
                let Ok(hinstance) = GetModuleHandleW(None) else {
                    return;
                };
                let Ok(new_hwnd) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOPMOST,
                    w!("GlassShellBackdrop"),
                    w!(""),
                    WS_POPUP,
                    self.overlay_x_px,
                    self.overlay_y_px,
                    self.overlay_w_px,
                    self.overlay_h_px,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                ) else {
                    return;
                };
                let Ok(mut new_cb) = RoundedBlurBackdrop::new(new_hwnd, 26.0) else {
                    let _ = DestroyWindow(new_hwnd);
                    return;
                };
                let (x_px, y_px, w_px, h_px, r_px) = compute_backdrop_pill_px(
                    self.last_pill_rect_dip,
                    self.effective_dock_radius_dip(self.last_pill_rect_dip.3),
                    self.dpi,
                );
                new_cb.update_pill(x_px, y_px, w_px, h_px, r_px);
                let _ = SetWindowPos(
                    self.dock_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
                );
                let _ = SetWindowPos(
                    new_hwnd,
                    self.dock_hwnd,
                    self.overlay_x_px,
                    self.overlay_y_px,
                    self.overlay_w_px,
                    self.overlay_h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let old_cb = self.composition_blur.replace(new_cb);
                let old_hwnd = std::mem::replace(&mut self.backdrop_hwnd, new_hwnd);
                drop(old_cb);
                if !old_hwnd.0.is_null() {
                    let _ = DestroyWindow(old_hwnd);
                }
                self.ensure_backdrop_below_dock();
            }
        } else {
            self.ensure_backdrop_below_dock();
            unsafe {
                let _ = InvalidateRect(self.backdrop_hwnd, None, false);
            }
        }
    }

    fn effective_dock_radius_dip(&self, pill_h_dip: f32) -> f32 {
        let tokens = glass_gfx::DesignTokens::from_theme(&self.model.config.theme);
        tokens.radii.for_dock(
            self.model.config.theme.dock_sync_radius,
            self.model.config.dock.corner_radius,
            pill_h_dip,
        )
    }

    fn sync_backdrop_window(
        &mut self,
        pill_left_dip: f32,
        pill_top_dip: f32,
        pill_w_dip: f32,
        pill_h_dip: f32,
    ) {
        self.last_pill_rect_dip = (pill_left_dip, pill_top_dip, pill_w_dip, pill_h_dip);

        if !self.effective_blur_enabled()
            || !self.dock_window_visible
            || self.model.is_fullscreen_hidden
            || self.dock_slid_hidden
        {
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            if self.backdrop_shown {
                self.backdrop_shown = false;
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.cancel_backdrop_recreate();
            return;
        }

        let x = self.overlay_x_px + dip_to_px(pill_left_dip, self.dpi);
        let y = self.overlay_y_px + dip_to_px(pill_top_dip, self.dpi);
        let w = dip_to_px(pill_w_dip, self.dpi).max(4);
        let full_h = dip_to_px(pill_h_dip, self.dpi).max(4);
        let visible_h = (self.monitor_rect.bottom - y).min(full_h);
        if visible_h <= 2 {
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            if self.backdrop_shown {
                self.backdrop_shown = false;
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.cancel_backdrop_recreate();
            return;
        }

        let h = visible_h;
        let radius_dip = self.effective_dock_radius_dip(pill_h_dip);
        if let Some(ref mut cb) = self.composition_blur {
            if !self.backdrop_shown {
                self.backdrop_shown = true;
                unsafe {
                    let _ = SetWindowPos(
                        self.dock_hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
                    );
                    let _ = SetWindowPos(
                        self.backdrop_hwnd,
                        self.dock_hwnd,
                        self.overlay_x_px,
                        self.overlay_y_px,
                        self.overlay_w_px,
                        self.overlay_h_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
            let (x_px, y_px, w_px, h_px, r_px) =
                compute_backdrop_pill_px(self.last_pill_rect_dip, radius_dip, self.dpi);
            cb.update_pill(x_px, y_px, w_px, h_px, r_px);
            self.ensure_backdrop_below_dock();
            return;
        }

        let radius_px = dip_to_px(radius_dip, self.dpi).max(0);
        let (inset_x, inset_y, needs_win10_rgn) =
            compute_backdrop_inset_for_os(radius_px, self.dpi, is_windows_11_or_newer());
        let bx = x + inset_x;
        let by = y + inset_y;
        let bw = w - inset_x * 2;
        let bh = h - inset_y * 2;
        if bw <= 2 || bh <= 2 {
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if self.backdrop_shown {
                self.backdrop_shown = false;
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.cancel_backdrop_recreate();
            return;
        }

        if !self.backdrop_shown
            || (bx, by, bw, bh) != self.last_pill_rect_px
            || radius_px != self.last_pill_radius_px
        {
            let size_or_rad_changed = (bw, bh)
                != (self.last_pill_rect_px.2, self.last_pill_rect_px.3)
                || radius_px != self.last_pill_radius_px;
            if needs_win10_rgn && (!self.backdrop_shown || size_or_rad_changed) {
                if radius_px > 0 {
                    apply_rounded_window_region(self.backdrop_hwnd, bw, bh, radius_px);
                } else {
                    unsafe {
                        let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(
                            self.backdrop_hwnd,
                            None,
                            true,
                        );
                    }
                }
            }
            let flags = if self.backdrop_shown {
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOREDRAW
            } else {
                SWP_NOACTIVATE | SWP_SHOWWINDOW
            };
            self.last_pill_rect_px = (bx, by, bw, bh);
            self.last_pill_radius_px = radius_px;
            self.backdrop_shown = true;
            unsafe {
                let _ = SetWindowPos(self.backdrop_hwnd, self.dock_hwnd, bx, by, bw, bh, flags);
            }
        }
    }

    fn cancel_pending_preview(&mut self) {
        if self.pending_preview_id.take().is_some() {
            self.pending_preview_windows.clear();
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_PREVIEW_SHOW_ID);
            }
        }
    }

    fn update_dwm_preview(&mut self) {
        if self.preview.is_none() {
            self.model.preview_visible = false;
            return;
        }
        if !self
            .model
            .config
            .performance
            .profile
            .allow_live_previews(self.model.config.dock.show_window_previews)
            || self.model.is_fullscreen_hidden
            || self.dock_slid_hidden
            || self.drag_active
            || self.reorder_dragging
            || self.menu_open
        {
            self.cancel_pending_preview();
            if let Some(ref preview) = self.preview {
                preview.hide();
            }
            self.model.preview_visible = false;
            return;
        }
        if let Some(idx) = self.model.hovered_index {
            if let Some(item) = self.model.items.get(idx).cloned() {
                if !item.windows.is_empty()
                    && !matches!(item.kind, DockItemKind::MinimizedWindow { .. })
                {
                    let anchor_x_px = self.overlay_x_px + dip_to_px(item.layout_cx, self.dpi);
                    let anchor_top_px = self.overlay_y_px
                        + dip_to_px(item.layout_bottom - item.layout_size - 10.0, self.dpi);

                    let cur_group = self.preview.as_ref().and_then(|p| p.current_group_key());
                    let is_vis = self
                        .preview
                        .as_ref()
                        .map(|p| p.is_visible())
                        .unwrap_or(false);

                    // Already showing this exact app's preview -> keep open & cancel hide timer
                    if cur_group.as_deref() == Some(item.id.as_str()) {
                        self.cancel_pending_preview();
                        if let Some(ref preview) = self.preview {
                            preview.show_for_windows(
                                &item.id,
                                &item.windows,
                                anchor_x_px,
                                anchor_top_px,
                            );
                            self.model.preview_visible = preview.is_visible();
                        }
                        return;
                    }

                    // Already armed timer for this exact app -> just keep anchor/windows fresh
                    if self.pending_preview_id.as_deref() == Some(item.id.as_str()) {
                        self.pending_preview_windows = item.windows;
                        self.pending_preview_anchor = (anchor_x_px, anchor_top_px);
                        self.model.preview_visible = is_vis;
                        return;
                    }

                    // Arm balanced configurable hover delay (snappier when scrubbing between open previews)
                    let base_delay = self.model.config.dock.preview_show_delay_ms;
                    let delay = if is_vis {
                        base_delay.min(120)
                    } else {
                        base_delay
                    };

                    if delay <= 10 {
                        self.cancel_pending_preview();
                        if let Some(ref preview) = self.preview {
                            preview.show_for_windows(
                                &item.id,
                                &item.windows,
                                anchor_x_px,
                                anchor_top_px,
                            );
                            self.model.preview_visible = preview.is_visible();
                        }
                    } else {
                        self.pending_preview_id = Some(item.id);
                        self.pending_preview_windows = item.windows;
                        self.pending_preview_anchor = (anchor_x_px, anchor_top_px);
                        unsafe {
                            let _ = SetTimer(
                                self.dock_hwnd,
                                TIMER_PREVIEW_SHOW_ID,
                                delay.clamp(10, 2000),
                                None,
                            );
                        }
                        self.model.preview_visible = is_vis;
                    }
                    return;
                }
            }
        }
        self.cancel_pending_preview();
        if let Some(ref preview) = self.preview {
            if !preview.is_cursor_over_preview() {
                preview.schedule_hide_if_left();
            }
            self.model.preview_visible = preview.is_visible();
        }
    }

    fn fire_pending_preview(&mut self) {
        let Some(target_id) = self.pending_preview_id.take() else {
            return;
        };
        let wins = std::mem::take(&mut self.pending_preview_windows);
        let (ax, ay) = self.pending_preview_anchor;
        if self.model.is_fullscreen_hidden
            || self.dock_slid_hidden
            || self.drag_active
            || self.menu_open
            || !self.model.config.dock.show_window_previews
        {
            return;
        }
        // Only show if cursor is still hovering that exact icon!
        let still_hovered = self
            .model
            .hovered_index
            .and_then(|i| self.model.items.get(i))
            .map(|it| it.id == target_id && !it.windows.is_empty())
            .unwrap_or(false);
        if !still_hovered {
            return;
        }
        if let Some(ref preview) = self.preview {
            preview.show_for_windows(&target_id, &wins, ax, ay);
            self.model.preview_visible = preview.is_visible();
            self.needs_render = true;
        }
    }

    fn hide_slide_distance_dip(&self) -> f32 {
        let cfg = &self.model.config.dock;
        cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 18.0
    }

    fn is_point_in_active_dock_dip(&self, x_dip: f32, y_dip: f32) -> bool {
        let cfg = &self.model.config.dock;
        let canvas_w = px_to_dip(self.overlay_w_px, self.dpi);
        let canvas_h = px_to_dip(self.overlay_h_px, self.dpi);
        let pill_w = self
            .last_pill_rect_dip
            .2
            .max(self.model.resting_pill_width());
        let pill_l = (canvas_w - pill_w) * 0.5;
        let pill_h = cfg.icon_size + cfg.padding_y * 2.0 + 4.0;
        let active_h = if self.tracking_mouse || self.is_expanded {
            cfg.max_icon_size + cfg.bottom_margin + 24.0
        } else {
            pill_h + cfg.bottom_margin + 12.0
        };
        let dist_from_bottom = canvas_h - y_dip;
        if x_dip >= pill_l - 14.0
            && x_dip <= pill_l + pill_w + 14.0
            && dist_from_bottom >= 0.0
            && dist_from_bottom <= active_h
        {
            return true;
        }
        self.model.hit_test_icon(x_dip, y_dip).is_some()
    }

    fn is_cursor_in_dock_or_bottom_edge(&self) -> bool {
        let mut pt = POINT::default();
        unsafe {
            if GetCursorPos(&mut pt).is_err() {
                return false;
            }
        }
        let in_bottom_edge = pt.x >= self.monitor_rect.left
            && pt.x <= self.monitor_rect.right
            && pt.y >= self.monitor_rect.bottom - 6
            && pt.y <= self.monitor_rect.bottom;
        let in_dock = if !self.dock_slid_hidden {
            let cfg = &self.model.config.dock;
            let pill_w_dip = self
                .last_pill_rect_dip
                .2
                .max(self.model.resting_pill_width());
            let pill_w_px = dip_to_px(pill_w_dip, self.dpi);
            let pill_left_px = self.monitor_rect.left + (self.screen_w_px - pill_w_px) / 2;
            let active_h_dip = if self.tracking_mouse || self.is_expanded {
                cfg.max_icon_size + cfg.bottom_margin + 24.0
            } else {
                cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 16.0
            };
            let active_h_px = dip_to_px(active_h_dip, self.dpi);
            pt.x >= pill_left_px - 14
                && pt.x <= pill_left_px + pill_w_px + 14
                && pt.y >= self.monitor_rect.bottom - active_h_px
                && pt.y <= self.monitor_rect.bottom
        } else {
            false
        };
        let in_preview = self
            .preview
            .as_ref()
            .map(|p| p.is_cursor_over_preview())
            .unwrap_or(false);
        in_bottom_edge || in_dock || in_preview
    }

    fn arm_edge_trigger(&mut self, show: bool) {
        unsafe {
            if show {
                let trig_w = (self.screen_w_px as f32 * 0.85).round() as i32;
                let trig_x = self.monitor_rect.left + (self.screen_w_px - trig_w) / 2;
                let trig_h = 4;
                let _ = SetWindowPos(
                    self.edge_trigger_hwnd,
                    HWND_TOPMOST,
                    trig_x,
                    self.monitor_rect.bottom - trig_h,
                    trig_w,
                    trig_h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                self.reveal_timer_armed = false;
                let _ = KillTimer(self.edge_trigger_hwnd, TIMER_REVEAL_ID);
                let _ = ShowWindow(self.edge_trigger_hwnd, SW_HIDE);
            }
        }
    }

    /// Evaluates smart macOS / MyDockFinder Auto-Hide:
    /// - Fullscreen game / F11 / video -> everything hidden (including bottom edge trigger)
    /// - Desktop (Win+D / wallpaper focus / all windows minimized) -> ALWAYS visible (when enabled)
    /// - Maximized or overlapping window (or auto_hide=true) -> smoothly slides off-screen, reappears on bottom edge hover or Desktop drag-drop
    fn evaluate_auto_hide(&mut self) {
        if self.model.is_fullscreen_hidden || !self.model.config.dock.enabled {
            self.arm_edge_trigger(false);
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                p.hide();
            }
            self.model.preview_visible = false;
            self.dock_window_visible = false;
            self.backdrop_shown = false;
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            self.cancel_backdrop_recreate();
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID);
                let _ = ShowWindow(self.dock_hwnd, SW_HIDE);
                let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
            }
            return;
        }

        let cfg = &self.model.config.dock;
        let preview_hover = self
            .preview
            .as_ref()
            .map(|p| p.is_cursor_over_preview())
            .unwrap_or(false);

        let auto_hide_active =
            cfg.auto_hide || (cfg.auto_hide_maximized && self.has_maximized_or_overlapping);

        let should_be_visible = !auto_hide_active
            || (cfg.always_show_on_desktop
                && self.on_desktop
                && !self.has_maximized_or_overlapping)
            || self.tracking_mouse
            || self.edge_revealed
            || self.drag_active
            || self.menu_open
            || preview_hover;

        if should_be_visible {
            self.arm_edge_trigger(false);
            if self.dock_slid_hidden || !self.dock_window_visible {
                if self.taskbar_guard.is_hidden() {
                    enforce_taskbar_hidden();
                }
                let was_slid_hidden = self.dock_slid_hidden;
                self.dock_slid_hidden = false;
                self.dock_window_visible = true;
                self.backdrop_shown = false;
                self.last_pill_rect_px = (0, 0, 0, 0);
                self.last_pill_radius_px = 0;
                if was_slid_hidden {
                    let hide_dist = self.hide_slide_distance_dip();
                    self.model.visible_slide.snap(hide_dist);
                    let canvas_w = px_to_dip(self.overlay_w_px, self.dpi);
                    let canvas_h = px_to_dip(self.overlay_h_px, self.dpi);
                    let (_, metrics) = self.model.update_and_layout(0.001, canvas_w, canvas_h);
                    let effective_blur = self.effective_blur_enabled();
                    if let Err(e) = self.renderer.draw(
                        &self.surface,
                        &self.model,
                        &metrics,
                        self.dock_hwnd,
                        WM_APP_DOCK_ICON_READY,
                        effective_blur,
                    ) {
                        if self
                            .surface
                            .recover_after_error(self.dock_hwnd, e.code().0)
                            .unwrap_or(false)
                        {
                            self.renderer.clear_gpu_bitmaps();
                            self.needs_render = true;
                        }
                    }
                    unsafe {
                        let _ = SetWindowPos(
                            self.dock_hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                    self.sync_backdrop_window(
                        metrics.pill_left,
                        metrics.pill_top,
                        metrics.pill_width,
                        metrics.pill_height,
                    );
                } else {
                    unsafe {
                        let _ = SetWindowPos(
                            self.dock_hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                }
                self.ensure_backdrop_below_dock();
                self.mark_animating();
            }
            if (self.model.visible_slide.target - 0.0).abs() > 0.1 {
                self.model.visible_slide.set_target(0.0);
                self.mark_animating();
            }
        } else {
            // Immediately close DWM preview the moment Dock decides to hide so preview
            // NEVER lingers on screen after the Dock slides away!
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                if p.is_visible() {
                    p.hide();
                }
            }
            self.model.preview_visible = false;

            let hide_dist = self.hide_slide_distance_dip();
            if !self.dock_window_visible && !self.dock_slid_hidden {
                self.dock_slid_hidden = true;
                self.arm_edge_trigger(true);
            } else if self.dock_slid_hidden {
                // Re-arm bottom edge trigger (e.g. after returning from fullscreen game/video)
                self.arm_edge_trigger(true);
            } else if (self.model.visible_slide.target - hide_dist).abs() > 0.1 {
                self.model.visible_slide.set_target(hide_dist);
                self.mark_animating();
            }
        }
    }

    fn render_step(&mut self) {
        if self.model.is_fullscreen_hidden
            || !self.model.config.dock.enabled
            || self.dock_slid_hidden
        {
            self.animating = false;
            self.needs_render = false;
            return;
        }

        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.045);
        self.last_frame = now;

        let canvas_w = px_to_dip(self.overlay_w_px, self.dpi);
        let canvas_h = px_to_dip(self.overlay_h_px, self.dpi);

        let (still_animating, metrics) = self.model.update_and_layout(dt, canvas_w, canvas_h);

        let effective_blur = self.effective_blur_enabled();
        if let Err(e) = self.renderer.draw(
            &self.surface,
            &self.model,
            &metrics,
            self.dock_hwnd,
            WM_APP_DOCK_ICON_READY,
            effective_blur,
        ) {
            if self
                .surface
                .recover_after_error(self.dock_hwnd, e.code().0)
                .unwrap_or(false)
            {
                self.renderer.clear_gpu_bitmaps();
                self.needs_render = true;
            }
        }
        self.sync_backdrop_window(
            metrics.pill_left,
            metrics.pill_top,
            metrics.pill_width,
            metrics.pill_height,
        );
        self.update_dwm_preview();

        self.animating = still_animating;
        self.needs_render = false;

        // If auto-hide slide-out finished (or pill cleared bottom edge) -> hide dock & arm 4px edge trigger!
        let hide_dist = self.hide_slide_distance_dip();
        if self.model.visible_slide.target >= hide_dist - 1.0
            && (!still_animating || metrics.pill_top >= canvas_h + 2.0)
        {
            self.model.visible_slide.snap(hide_dist);
            self.animating = false;
            self.dock_slid_hidden = true;
            self.dock_window_visible = false;
            self.backdrop_shown = false;
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            self.cancel_backdrop_recreate();
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                p.hide();
            }
            self.model.preview_visible = false;
            self.prune_caches_now();
            glass_gfx::trim_gpu_memory();
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID);
                let _ = ShowWindow(self.dock_hwnd, SW_HIDE);
                let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
            }
            self.arm_edge_trigger(true);
            return;
        }

        if !still_animating && !self.is_expanded {
            self.sync_dock_hit_region(false);
        }

        if !still_animating
            && self.model.mouse_x.is_none()
            && self.model.drop_hover_x.is_none()
            && self.is_expanded
        {
            // Shrink ONLY the hit-test region (no SetWindowPos, no swapchain resize, zero flicker!)
            self.is_expanded = false;
            self.sync_dock_hit_region(false);
        }
    }

    fn refresh_windows(&mut self) {
        self.refresh_windows_inner(false);
    }

    fn refresh_windows_inner(&mut self, force_redraw: bool) {
        if self.last_cache_prune.elapsed() >= Duration::from_secs(60) {
            self.prune_caches_now();
        }
        let fullscreen = self.model.config.dock.auto_hide_fullscreen && is_foreground_fullscreen();
        let fs_changed = fullscreen != self.model.is_fullscreen_hidden;
        if fs_changed {
            self.model.is_fullscreen_hidden = fullscreen;
            if fullscreen {
                self.tracking_mouse = false;
                self.edge_revealed = false;
                self.model.set_mouse_position(None);
                self.cancel_pending_preview();
                if let Some(ref p) = self.preview {
                    p.hide();
                }
                self.model.preview_visible = false;
                self.prune_caches_now();
                glass_gfx::trim_gpu_memory();
            }
        }

        let live = enumerate_app_windows();
        let prev_on_desktop = self.on_desktop;
        let prev_max = self.has_maximized_or_overlapping;
        self.on_desktop = is_on_desktop(&live);
        self.has_maximized_or_overlapping =
            is_any_window_maximized_or_overlapping_dock(&live, self.dock_resting_top_px());

        let active_min_hwnds: Vec<isize> = live
            .iter()
            .filter(|w| w.is_minimized)
            .map(|w| w.hwnd)
            .collect();
        self.renderer.prune_minimized_thumbs(&active_min_hwnds);

        let items_changed = self.model.sync_windows(&live);
        let mut hover_reset = false;
        if !self.menu_open
            && !self.drag_active
            && (self.tracking_mouse || self.edge_revealed)
            && !self.is_cursor_in_dock_or_bottom_edge()
        {
            self.tracking_mouse = false;
            self.edge_revealed = false;
            self.model.set_mouse_position(None);
            hover_reset = true;
        }
        let prev_slide_target = self.model.visible_slide.target;
        let prev_hidden = self.dock_slid_hidden;
        self.evaluate_auto_hide();
        let hide_changed = prev_hidden != self.dock_slid_hidden
            || (prev_slide_target - self.model.visible_slide.target).abs() > 0.1
            || prev_on_desktop != self.on_desktop
            || prev_max != self.has_maximized_or_overlapping;

        // Only resize/repaint when visible items or hide state ACTUALLY changed -> zero idle twitching!
        if (force_redraw || items_changed || fs_changed || hide_changed || hover_reset)
            && !self.model.is_fullscreen_hidden
            && self.model.config.dock.enabled
            && !self.dock_slid_hidden
        {
            self.sync_overlay_bounds(self.is_expanded);
            self.mark_animating();
        }
        let desktop_transition = prev_on_desktop != self.on_desktop
            || prev_max != self.has_maximized_or_overlapping
            || fs_changed
            || hide_changed;
        if desktop_transition {
            self.schedule_backdrop_zorder_settle(380);
        }
    }

    /// Lightweight check for window move/resize/fullscreen changes without forcing a dock redraw.
    fn check_window_bounds_lightweight(&mut self) {
        if !self.model.config.dock.enabled {
            return;
        }
        if self.last_cache_prune.elapsed() >= Duration::from_secs(60) {
            self.prune_caches_now();
        }
        let fullscreen = self.model.config.dock.auto_hide_fullscreen && is_foreground_fullscreen();
        if fullscreen != self.model.is_fullscreen_hidden {
            self.refresh_windows_inner(false);
            return;
        }
        if self.model.is_fullscreen_hidden || self.menu_open || self.drag_active {
            return;
        }
        let prev_on_desk = self.on_desktop;
        let prev_max_cov = self.has_maximized_or_overlapping;
        let (on_desk, max_cov) = check_desktop_and_dock_overlap(self.dock_resting_top_px());
        let desktop_transition = on_desk != prev_on_desk || max_cov != prev_max_cov;
        if desktop_transition {
            self.on_desktop = on_desk;
            self.has_maximized_or_overlapping = max_cov;
            self.evaluate_auto_hide();
            self.schedule_backdrop_zorder_settle(380);
        }
    }

    fn sync_watchdog_timer(&mut self) {
        let desired = compute_dock_watchdog_interval_ms(
            self.model.config.dock.enabled,
            self.model.is_fullscreen_hidden,
            self.tracking_mouse,
            self.edge_revealed,
        );
        match (desired, self.watchdog_armed) {
            (Some(ms), false) => {
                unsafe {
                    let _ = SetTimer(self.dock_hwnd, TIMER_WATCHDOG_ID, ms, None);
                }
                self.watchdog_armed = true;
            }
            (None, true) => {
                unsafe {
                    let _ = KillTimer(self.dock_hwnd, TIMER_WATCHDOG_ID);
                }
                self.watchdog_armed = false;
            }
            _ => {}
        }
    }

    /// Adaptive hover/edge watchdog (only armed while hovering or edge-revealed; disarmed at idle).
    fn watchdog_tick(&mut self) {
        if self.taskbar_guard.is_hidden() {
            enforce_taskbar_hidden();
        }
        if !self.model.config.dock.enabled {
            self.sync_watchdog_timer();
            return;
        }
        self.recompute_display_metrics(false);
        if self.refresh_battery_saver_state() {
            self.mark_animating();
        }

        if self.last_cache_prune.elapsed() >= Duration::from_secs(60) {
            self.prune_caches_now();
        }
        let fullscreen = self.model.config.dock.auto_hide_fullscreen && is_foreground_fullscreen();
        if fullscreen != self.model.is_fullscreen_hidden {
            self.refresh_windows_inner(false);
            self.sync_watchdog_timer();
            return;
        }
        if self.model.is_fullscreen_hidden {
            self.sync_watchdog_timer();
            return;
        }

        // Catch dropped WM_MOUSELEAVE or stuck edge_revealed
        if !self.menu_open
            && !self.drag_active
            && (self.tracking_mouse || self.edge_revealed)
            && !self.is_cursor_in_dock_or_bottom_edge()
        {
            self.tracking_mouse = false;
            self.edge_revealed = false;
            self.model.set_mouse_position(None);
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                p.schedule_hide_if_left();
            }
            self.evaluate_auto_hide();
            self.sync_watchdog_timer();
            self.mark_animating();
            return;
        }

        // Always heal any external Win32/DWM Z-order drift so backdrop never covers dock icons
        self.ensure_backdrop_below_dock();

        // Catch maximize/unmaximize/window-drag over dock
        if !self.dock_slid_hidden && !self.menu_open && !self.drag_active {
            let (on_desk, max_cov) = check_desktop_and_dock_overlap(self.dock_resting_top_px());
            if on_desk != self.on_desktop || max_cov != self.has_maximized_or_overlapping {
                self.on_desktop = on_desk;
                self.has_maximized_or_overlapping = max_cov;
                self.evaluate_auto_hide();
            }
        }
        self.sync_watchdog_timer();
    }

    fn apply_config(&mut self, cfg: AppConfig) {
        let old_hide = self.model.config.dock.hide_windows_taskbar;
        let old_blur = self.effective_blur_enabled();
        let old_dark = self.model.config.theme.dark_mode;
        let old_enabled = self.model.config.dock.enabled;
        let old_mon_mode = self.model.config.dock.monitor_mode;
        let old_mon_idx = self.model.config.dock.monitor_index;
        let old_budget = self.model.config.performance.memory_budget();
        let system_buttons_changed = self.model.config.dock.show_start_button
            != cfg.dock.show_start_button
            || self.model.config.dock.show_launchpad_button != cfg.dock.show_launchpad_button
            || self.model.config.dock.show_search_button != cfg.dock.show_search_button;
        let dark = cfg.theme.dark_mode;
        let enabled = cfg.dock.enabled;
        let reenable_tx =
            plan_dock_enabled_transition(old_enabled, enabled, self.model.is_fullscreen_hidden);
        let monitor_changed =
            old_mon_mode != cfg.dock.monitor_mode || old_mon_idx != cfg.dock.monitor_index;
        if system_buttons_changed {
            self.press_origin_item_idx = None;
            self.reorder_candidate_pinned_idx = None;
            self.reorder_dragging = false;
            self.reorder_moved = false;
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_hit_rgn_px = None;
        }
        if !cfg.dock.enabled {
            // Never strand Windows taskbar hidden when the user disables GlassShell Dock.
            self.taskbar_guard.set_hidden(false);
        } else if old_hide != cfg.dock.hide_windows_taskbar
            || reenable_tx.map(|t| t.sync_taskbar_hidden).unwrap_or(false)
        {
            self.taskbar_guard.set_hidden(cfg.dock.hide_windows_taskbar);
        }
        self.model.visible_slide.config = glass_core::SpringConfig::scaled_slide(
            cfg.dock.slide_speed * cfg.animations.effective_intensity(),
        );
        self.model.config = cfg;
        let budget = self.model.config.performance.memory_budget();
        if old_budget != budget {
            self.renderer.update_memory_budget(budget);
        }
        self.refresh_battery_saver_state();
        let blur = self.effective_blur_enabled();
        let backdrop_dirty = old_blur != blur || old_dark != dark || old_enabled != enabled;
        if self.composition_blur.is_none() && backdrop_dirty {
            apply_backdrop_ex(
                self.backdrop_hwnd,
                if blur {
                    BackdropStyle::BlurBehind
                } else {
                    BackdropStyle::None
                },
                dark,
                true,
            );
        } else if !blur {
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            if self.backdrop_shown {
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.backdrop_shown = false;
        }
        if let Some(ref p) = self.preview {
            p.update_settings_themed_ex(&self.model.config.dock, &self.model.config.theme, blur);
        }
        if backdrop_dirty {
            unsafe {
                if !enabled {
                    if let Some(ref mut cb) = self.composition_blur {
                        cb.set_visible(false);
                    }
                    self.backdrop_shown = false;
                    self.dock_window_visible = false;
                    self.tracking_mouse = false;
                    self.edge_revealed = false;
                    if self.watchdog_armed {
                        let _ = KillTimer(self.dock_hwnd, TIMER_WATCHDOG_ID);
                        self.watchdog_armed = false;
                    }
                    let _ = ShowWindow(self.dock_hwnd, SW_HIDE);
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                    glass_gfx::trim_gpu_memory();
                } else if let Some(tx) = reenable_tx {
                    if tx.clear_slid_hidden {
                        self.dock_slid_hidden = false;
                    }
                    if tx.force_edge_reveal {
                        self.edge_revealed = true;
                    }
                    self.backdrop_shown = false;
                    self.last_pill_rect_px = (0, 0, 0, 0);
                    self.last_pill_radius_px = 0;
                    if tx.show_immediately {
                        self.dock_window_visible = true;
                        let anim_on = self.model.config.animations.enabled
                            && !self.model.config.animations.reduced_motion;
                        if anim_on {
                            let hide_dist = self.hide_slide_distance_dip();
                            self.model.visible_slide.snap(hide_dist);
                        } else {
                            self.model.visible_slide.snap(0.0);
                        }
                        self.model.visible_slide.set_target(0.0);
                        let _ = SetWindowPos(
                            self.dock_hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                } else if !self.model.is_fullscreen_hidden && !self.dock_slid_hidden {
                    self.dock_window_visible = true;
                    let _ = ShowWindow(self.dock_hwnd, SW_SHOWNOACTIVATE);
                    if blur && self.composition_blur.is_none() {
                        let _ = ShowWindow(self.backdrop_hwnd, SW_SHOWNOACTIVATE);
                    } else if !blur {
                        let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                    }
                }
            }
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
        }
        if !enabled || !blur {
            self.cancel_backdrop_recreate();
        }
        if monitor_changed {
            self.recompute_display_metrics(true);
            self.schedule_backdrop_recreate(180);
        } else {
            self.sync_bottom_appbar();
            self.refresh_windows_inner(true);
        }
        if let Some(tx) = reenable_tx {
            if tx.show_immediately {
                self.sync_overlay_bounds(false);
                self.mark_animating();
                self.render_step();
            }
        }
    }

    fn capture_minimized_thumb_if_enabled(&mut self, hwnd: isize) {
        if !self.model.config.dock.show_minimized_windows || self.model.is_fullscreen_hidden {
            return;
        }
        if let Some(snap) = capture_window_snapshot(hwnd, 240, 160) {
            self.renderer
                .store_minimized_snapshot(&self.surface, hwnd, &snap);
        }
    }

    fn handle_left_click(&mut self, x_dip: f32, y_dip: f32) {
        if let Some(idx) = self.model.hit_test_icon(x_dip, y_dip) {
            self.model.trigger_bounce(idx);
            self.mark_animating();

            let item = self.model.items[idx].clone();
            match &item.kind {
                DockItemKind::StartMenu => open_start_menu(),
                DockItemKind::Launchpad => (self.action_callback)(DockAction::OpenLaunchpad),
                DockItemKind::Search => (self.action_callback)(DockAction::OpenSpotlight),
                DockItemKind::Calendar => WinXAction::WindowsSettings.execute(),
                DockItemKind::RecycleBin => open_recycle_bin(),
                DockItemKind::MinimizedWindow { hwnd, .. } => {
                    activate_or_toggle_window(*hwnd);
                    self.schedule_backdrop_zorder_settle(380);
                }
                DockItemKind::Pinned { path, args } => {
                    if let Some(hwnd) = item.primary_hwnd() {
                        if item.is_active() {
                            self.capture_minimized_thumb_if_enabled(hwnd);
                        }
                        activate_or_toggle_window(hwnd);
                    } else {
                        launch_app(path, args);
                    }
                    self.schedule_backdrop_zorder_settle(380);
                }
                DockItemKind::RunningApp { .. } => {
                    if let Some(hwnd) = item.primary_hwnd() {
                        if item.is_active() {
                            self.capture_minimized_thumb_if_enabled(hwnd);
                        }
                        activate_or_toggle_window(hwnd);
                        self.schedule_backdrop_zorder_settle(380);
                    }
                }
                DockItemKind::Separator | DockItemKind::UserSeparator { .. } => {}
            }
        }
    }

    fn handle_middle_click(&mut self, x_dip: f32, y_dip: f32) {
        if let Some(idx) = self.model.hit_test_context_item(x_dip, y_dip) {
            let item = self.model.items[idx].clone();
            match &item.kind {
                DockItemKind::Pinned { path, args } => {
                    self.model.trigger_bounce(idx);
                    self.mark_animating();
                    launch_app(path, args);
                }
                DockItemKind::RunningApp { exe_path } if !exe_path.is_empty() => {
                    self.model.trigger_bounce(idx);
                    self.mark_animating();
                    launch_app(exe_path, "");
                }
                DockItemKind::RecycleBin => {
                    self.model.trigger_bounce(idx);
                    self.mark_animating();
                    open_recycle_bin();
                }
                _ => {}
            }
        }
    }

    fn handle_drag_over_screen(&mut self, screen_x: i32) {
        self.drag_active = true;
        self.edge_revealed = true;
        self.cancel_pending_preview();
        if let Some(ref p) = self.preview {
            p.hide();
        }
        self.model.preview_visible = false;
        self.sync_overlay_bounds(true);
        self.evaluate_auto_hide();
        let x_dip = px_to_dip(screen_x - self.overlay_x_px, self.dpi);
        self.model.set_mouse_position(Some(x_dip));

        // Detect whether cursor is hovering directly over a Dock app icon during OLE drag
        let hit_item_idx = self.model.items.iter().enumerate().find_map(|(i, it)| {
            if it.is_separator() {
                return None;
            }
            let half = (it.layout_size * 0.55).max(18.0);
            ((x_dip - it.layout_cx).abs() <= half).then_some(i)
        });

        let hover_is_running_app = hit_item_idx
            .and_then(|i| self.model.items.get(i))
            .map(|it| {
                it.is_running()
                    || matches!(
                        it.kind,
                        DockItemKind::MinimizedWindow { .. }
                            | DockItemKind::Pinned { .. }
                            | DockItemKind::RunningApp { .. }
                    )
            })
            .unwrap_or(false);

        // Only show pin-insertion gap bar when NOT hovering squarely over a running app
        self.model.drop_hover_x = if hover_is_running_app {
            None
        } else {
            Some(x_dip)
        };

        if hit_item_idx != self.drag_hover_item_idx {
            self.drag_hover_item_idx = hit_item_idx;
            self.drag_hover_activated_idx = None;
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_DRAG_ACTIVATE_ID);
            }
            if let Some(idx) = hit_item_idx {
                if let Some(it) = self.model.items.get(idx) {
                    let has_window = it.primary_hwnd().is_some()
                        || matches!(it.kind, DockItemKind::MinimizedWindow { .. });
                    if has_window {
                        unsafe {
                            let _ = SetTimer(
                                self.dock_hwnd,
                                TIMER_DRAG_ACTIVATE_ID,
                                DRAG_HOVER_ACTIVATE_MS,
                                None,
                            );
                        }
                    }
                }
            }
        }
        self.mark_animating();
    }

    fn fire_drag_hover_activate(&mut self) {
        if !self.drag_active {
            return;
        }
        let Some(idx) = self.drag_hover_item_idx else {
            return;
        };
        if self.drag_hover_activated_idx == Some(idx) {
            return;
        }
        let Some(item) = self.model.items.get(idx).cloned() else {
            return;
        };
        let target_hwnd = match &item.kind {
            DockItemKind::MinimizedWindow { hwnd, .. } => Some(*hwnd),
            _ => item.primary_hwnd(),
        };
        if let Some(hwnd) = target_hwnd {
            self.drag_hover_activated_idx = Some(idx);
            self.model.trigger_bounce(idx);
            self.mark_animating();
            restore_and_focus_window(hwnd);
        }
    }

    fn handle_drag_leave(&mut self) {
        self.drag_active = false;
        self.drag_hover_item_idx = None;
        self.drag_hover_activated_idx = None;
        self.model.drop_hover_x = None;
        self.model.set_mouse_position(None);
        unsafe {
            let _ = KillTimer(self.dock_hwnd, TIMER_DRAG_ACTIVATE_ID);
        }
        self.mark_animating();
        if self.model.config.dock.auto_hide || self.model.config.dock.auto_hide_maximized {
            let delay = self.model.config.dock.auto_hide_delay_ms.clamp(80, 1500);
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID, delay, None);
            }
        }
    }

    fn handle_dropped_paths(&mut self, screen_x: i32, paths: Vec<String>) {
        self.drag_active = false;
        self.drag_state.on_drop();
        self.drag_hover_item_idx = None;
        self.drag_hover_activated_idx = None;
        unsafe {
            let _ = KillTimer(self.dock_hwnd, TIMER_DRAG_ACTIVATE_ID);
        }
        let x_dip = px_to_dip(screen_x - self.overlay_x_px, self.dpi);
        self.model.drop_hover_x = None;
        self.model.set_mouse_position(None);

        // If dropped directly onto an existing app icon with document/media/folder files
        // (i.e. not pinning a new .exe/.lnk shortcut), open those files directly in that app!
        let all_pin_shortcuts = !paths.is_empty()
            && paths.iter().all(|p| {
                let lower = p.to_ascii_lowercase();
                lower.ends_with(".exe") || lower.ends_with(".lnk") || lower.ends_with(".url")
            });

        let direct_hit_app = self.model.items.iter().enumerate().find_map(|(i, it)| {
            let half = (it.layout_size * 0.45).max(16.0);
            if (x_dip - it.layout_cx).abs() > half {
                return None;
            }
            match &it.kind {
                DockItemKind::Pinned { path, .. } if !path.is_empty() => Some((i, path.clone())),
                DockItemKind::RunningApp { exe_path } if !exe_path.is_empty() => {
                    Some((i, exe_path.clone()))
                }
                _ => None,
            }
        });

        if !all_pin_shortcuts {
            if let Some((idx, app_exe)) = direct_hit_app {
                self.model.trigger_bounce(idx);
                self.mark_animating();
                open_paths_with_app(&app_exe, &paths);
                if self.model.config.dock.auto_hide || self.model.config.dock.auto_hide_maximized {
                    let delay = self.model.config.dock.auto_hide_delay_ms.clamp(120, 1500);
                    unsafe {
                        let _ = SetTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID, delay, None);
                    }
                }
                return;
            }
        }

        let mut insert_idx = self.model.drop_insert_pinned_index(x_dip);

        let mut added_any = false;
        let mut bounce_paths = Vec::new();
        for raw in paths {
            if let Some(resolved) = resolve_dropped_path(&raw) {
                let entry = PinnedApp {
                    name: resolved.name,
                    path: resolved.path.clone(),
                    args: resolved.args,
                    icon_path: resolved.icon_path,
                };
                if self.model.pin_app_entry(entry, Some(insert_idx)).is_some() {
                    added_any = true;
                    insert_idx += 1;
                    bounce_paths.push(resolved.path);
                }
            }
        }

        if added_any {
            trigger_haptic(HapticCue::Snap);
            let cfg = self.model.config.clone();
            self.refresh_windows();
            // Bounce newly pinned icons for joyful macOS feedback!
            for bp in &bounce_paths {
                if let Some(i) = self.model.items.iter().position(|it| {
                    matches!(&it.kind, DockItemKind::Pinned { path, .. } if path.eq_ignore_ascii_case(bp))
                }) {
                    self.model.trigger_bounce(i);
                }
            }
            self.mark_animating();
            (self.action_callback)(DockAction::ConfigChanged(cfg));
        } else {
            self.mark_animating();
        }

        if self.model.config.dock.auto_hide || self.model.config.dock.auto_hide_maximized {
            let delay = self.model.config.dock.auto_hide_delay_ms.clamp(120, 1500);
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID, delay, None);
            }
        }
    }

    fn prepare_context_menu(
        &mut self,
        x_dip: f32,
        y_dip: f32,
    ) -> (
        i32,
        i32,
        ThemeConfig,
        bool,
        Option<crate::model::DockItem>,
        Vec<PopoverEntry>,
    ) {
        if let Some(ref mut p) = self.preview {
            p.hide();
        }

        let hit_idx = if x_dip >= 0.0 {
            self.model.hit_test_context_item(x_dip, y_dip)
        } else {
            None
        };
        let hit_item = hit_idx.and_then(|i| self.model.items.get(i).cloned());

        let (anchor_x, anchor_y) = if let Some(ref item) = hit_item {
            let ax = self.overlay_x_px + dip_to_px(item.layout_cx, self.dpi);
            let ay = self.overlay_y_px
                + dip_to_px(item.layout_bottom - item.layout_size - 6.0, self.dpi);
            (ax, ay)
        } else {
            let mut pt = windows::Win32::Foundation::POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            (pt.x, pt.y - 8)
        };

        let theme = self.model.config.theme.clone();
        let lang = glass_win_shell::detect_os_lang(&self.model.config.general.language);

        if let Some(ref item) = hit_item {
            if matches!(item.kind, DockItemKind::StartMenu | DockItemKind::Launchpad) {
                let is_lp = matches!(item.kind, DockItemKind::Launchpad);
                let mut entries = Vec::with_capacity(24);
                if is_lp {
                    entries.push(PopoverEntry::Item {
                        id: WINX_OPEN_LAUNCHPAD,
                        label: lang.t("dock.open_launchpad").into(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Separator);
                }
                entries.extend([
                    PopoverEntry::Item {
                        id: WINX_PROGRAMS,
                        label: lang.t("dock.programs_features").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_MOBILITY,
                        label: lang.t("dock.mobility_center").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_POWER,
                        label: lang.t("dock.power_options").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_EVENT,
                        label: lang.t("dock.event_viewer").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_SYSTEM,
                        label: lang.t("theme.system").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_DEVMAN,
                        label: lang.t("dock.device_manager").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_NET,
                        label: lang.t("dock.network_connections").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_DISK,
                        label: lang.t("dock.disk_management").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_COMPMGMT,
                        label: lang.t("dock.computer_management").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_PWSH,
                        label: "Windows PowerShell".into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_PWSH_ADMIN,
                        label: lang.t("dock.powershell_admin").into(),
                        danger: false,
                    },
                    PopoverEntry::Separator,
                    PopoverEntry::Item {
                        id: WINX_TASKMGR,
                        label: lang.t("dock.task_manager").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_CONTROL,
                        label: lang.t("dock.control_panel").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_EXPLORER,
                        label: lang.t("dock.file_explorer").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_SEARCH,
                        label: lang.t("dock.search").into(),
                        danger: false,
                    },
                    PopoverEntry::Item {
                        id: WINX_RUN,
                        label: lang.t("dock.run").into(),
                        danger: false,
                    },
                    PopoverEntry::Separator,
                    PopoverEntry::Item {
                        id: WINX_DESKTOP,
                        label: lang.t("dock.desktop").into(),
                        danger: false,
                    },
                    PopoverEntry::Separator,
                    PopoverEntry::Item {
                        id: if is_lp {
                            WINX_REMOVE_LAUNCHPAD
                        } else {
                            WINX_REMOVE_START
                        },
                        label: lang.t("dock.remove_from_dock").into(),
                        danger: true,
                    },
                ]);
                return (anchor_x, anchor_y, theme, true, hit_item, entries);
            }
        }

        let mut entries = Vec::new();
        if let Some(ref item) = hit_item {
            match &item.kind {
                DockItemKind::Pinned { .. } => {
                    let has_real_path = dock_item_has_real_file_path(item);
                    if item.is_running() {
                        entries.push(PopoverEntry::Item {
                            id: CMD_ACTIVATE,
                            label: lang.t("dock.show_minimize").into(),
                            danger: false,
                        });
                        entries.push(PopoverEntry::Item {
                            id: CMD_LAUNCH_NEW,
                            label: lang.t("dock.new_window").into(),
                            danger: false,
                        });
                        entries.push(PopoverEntry::Item {
                            id: CMD_HIDE_TO_TRAY,
                            label: lang.t("dock.hide_to_tray").into(),
                            danger: false,
                        });
                        entries.push(PopoverEntry::Separator);
                        if has_real_path {
                            entries.push(PopoverEntry::Item {
                                id: CMD_OPEN_LOCATION,
                                label: lang.t("lp.open_location").into(),
                                danger: false,
                            });
                            entries.push(PopoverEntry::Item {
                                id: CMD_RUN_AS_ADMIN,
                                label: lang.t("lp.run_admin").into(),
                                danger: false,
                            });
                        }
                        entries.push(PopoverEntry::Item {
                            id: CMD_PIN_TOGGLE,
                            label: lang.t("dock.remove_from_dock").into(),
                            danger: false,
                        });
                        entries.push(PopoverEntry::Separator);
                        if item.windows.len() > 1 {
                            entries.push(PopoverEntry::Item {
                                id: CMD_CLOSE_ALL_WINS,
                                label: format!(
                                    "{} ({})",
                                    lang.t("dock.close_all_windows"),
                                    item.windows.len()
                                ),
                                danger: false,
                            });
                        } else {
                            entries.push(PopoverEntry::Item {
                                id: CMD_CLOSE_WIN,
                                label: lang.t("dock.close_window").into(),
                                danger: false,
                            });
                        }
                        if dock_item_can_force_quit(item) {
                            entries.push(PopoverEntry::Item {
                                id: CMD_FORCE_QUIT,
                                label: lang.t("dock.force_quit").into(),
                                danger: true,
                            });
                        }
                    } else {
                        entries.push(PopoverEntry::Item {
                            id: CMD_LAUNCH_NEW,
                            label: lang.t("common.open_verb").into(),
                            danger: false,
                        });
                        if has_real_path {
                            entries.push(PopoverEntry::Item {
                                id: CMD_RUN_AS_ADMIN,
                                label: lang.t("lp.run_admin").into(),
                                danger: false,
                            });
                            entries.push(PopoverEntry::Item {
                                id: CMD_OPEN_LOCATION,
                                label: lang.t("lp.open_location").into(),
                                danger: false,
                            });
                        }
                        entries.push(PopoverEntry::Separator);
                        entries.push(PopoverEntry::Item {
                            id: CMD_PIN_TOGGLE,
                            label: lang.t("dock.remove_from_dock").into(),
                            danger: true,
                        });
                    }
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                DockItemKind::RunningApp { .. } => {
                    let has_real_path = dock_item_has_real_file_path(item);
                    entries.push(PopoverEntry::Item {
                        id: CMD_ACTIVATE,
                        label: lang.t("dock.show_minimize").into(),
                        danger: false,
                    });
                    if dock_item_executable_path(item).is_some() {
                        entries.push(PopoverEntry::Item {
                            id: CMD_LAUNCH_NEW,
                            label: lang.t("dock.new_window").into(),
                            danger: false,
                        });
                    }
                    entries.push(PopoverEntry::Item {
                        id: CMD_HIDE_TO_TRAY,
                        label: lang.t("dock.hide_to_tray").into(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Separator);
                    if has_real_path {
                        entries.push(PopoverEntry::Item {
                            id: CMD_OPEN_LOCATION,
                            label: lang.t("lp.open_location").into(),
                            danger: false,
                        });
                        entries.push(PopoverEntry::Item {
                            id: CMD_RUN_AS_ADMIN,
                            label: lang.t("lp.run_admin").into(),
                            danger: false,
                        });
                    }
                    entries.push(PopoverEntry::Item {
                        id: CMD_PIN_TOGGLE,
                        label: lang.t("dock.keep_in_dock").into(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Separator);
                    if item.windows.len() > 1 {
                        entries.push(PopoverEntry::Item {
                            id: CMD_CLOSE_ALL_WINS,
                            label: format!(
                                "{} ({})",
                                lang.t("dock.close_all_windows"),
                                item.windows.len()
                            ),
                            danger: false,
                        });
                    } else {
                        entries.push(PopoverEntry::Item {
                            id: CMD_CLOSE_WIN,
                            label: lang.t("dock.close_window").into(),
                            danger: false,
                        });
                    }
                    if dock_item_can_force_quit(item) {
                        entries.push(PopoverEntry::Item {
                            id: CMD_FORCE_QUIT,
                            label: lang.t("dock.force_quit").into(),
                            danger: true,
                        });
                    }
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                DockItemKind::MinimizedWindow { .. } => {
                    let has_real_path = dock_item_has_real_file_path(item);
                    entries.push(PopoverEntry::Item {
                        id: CMD_ACTIVATE,
                        label: lang.t("dock.restore_window").into(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Item {
                        id: CMD_HIDE_TO_TRAY,
                        label: lang.t("dock.hide_to_tray").into(),
                        danger: false,
                    });
                    if has_real_path {
                        entries.push(PopoverEntry::Separator);
                        entries.push(PopoverEntry::Item {
                            id: CMD_OPEN_LOCATION,
                            label: lang.t("lp.open_location").into(),
                            danger: false,
                        });
                    }
                    entries.push(PopoverEntry::Separator);
                    entries.push(PopoverEntry::Item {
                        id: CMD_CLOSE_WIN,
                        label: lang.t("dock.close_window").into(),
                        danger: false,
                    });
                    if dock_item_can_force_quit(item) {
                        entries.push(PopoverEntry::Item {
                            id: CMD_FORCE_QUIT,
                            label: lang.t("dock.force_quit").into(),
                            danger: true,
                        });
                    }
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                DockItemKind::Search => {
                    entries.push(PopoverEntry::Item {
                        id: CMD_OPEN_SPOTLIGHT,
                        label: lang.t("dock.spotlight_menu").into(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Separator);
                    entries.push(PopoverEntry::Item {
                        id: CMD_REMOVE_SEARCH,
                        label: lang.t("dock.remove_from_dock").into(),
                        danger: true,
                    });
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                DockItemKind::RecycleBin => {
                    entries.push(PopoverEntry::Item {
                        id: CMD_ACTIVATE,
                        label: lang.t("dock.open_trash").into(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Separator);
                    entries.push(PopoverEntry::Item {
                        id: CMD_EMPTY_RECYCLE_BIN,
                        label: lang.t("tb.empty_trash").into(),
                        danger: true,
                    });
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                DockItemKind::UserSeparator { .. } => {
                    entries.push(PopoverEntry::Item {
                        id: CMD_REMOVE_SEPARATOR,
                        label: lang.t("dock.remove_sep").into(),
                        danger: true,
                    });
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                _ => {}
            }
        }

        // Empty Dock background menu: logical groups (Dock -> Workspace -> System)
        let auto_hide_on = self.model.config.dock.auto_hide;
        let ah_lbl = if auto_hide_on {
            format!("✓  {}", lang.t("dock_cfg.auto_hide"))
        } else {
            lang.t("dock_cfg.auto_hide").to_string()
        };
        entries.push(PopoverEntry::Item {
            id: CMD_TOGGLE_AUTOHIDE,
            label: ah_lbl,
            danger: false,
        });
        let mag_on = self.model.config.dock.max_icon_size > self.model.config.dock.icon_size + 1.0;
        let mag_lbl = if mag_on {
            format!("✓  {}", lang.t("dock_cfg.magnification"))
        } else {
            lang.t("dock_cfg.magnification").to_string()
        };
        entries.push(PopoverEntry::Item {
            id: CMD_TOGGLE_MAGNIFICATION,
            label: mag_lbl,
            danger: false,
        });
        entries.push(PopoverEntry::Item {
            id: CMD_ADD_SEPARATOR,
            label: lang.t("dock.add_sep").into(),
            danger: false,
        });
        entries.push(PopoverEntry::Item {
            id: CMD_OPEN_DOCK_SETTINGS,
            label: lang.t("dock.dock_settings").into(),
            danger: false,
        });
        entries.push(PopoverEntry::Separator);
        entries.push(PopoverEntry::Item {
            id: CMD_OPEN_WIDGETS,
            label: lang.t("widgets.menu_open").into(),
            danger: false,
        });
        entries.push(PopoverEntry::Item {
            id: CMD_SHOW_DESKTOP,
            label: lang.t("dock.show_desktop").into(),
            danger: false,
        });
        entries.push(PopoverEntry::Separator);
        entries.push(PopoverEntry::Item {
            id: CMD_TOGGLE_TASKBAR,
            label: if self.taskbar_guard.is_hidden() {
                lang.t("dock.show_taskbar")
            } else {
                lang.t("dock.hide_taskbar")
            }
            .into(),
            danger: false,
        });
        entries.push(PopoverEntry::Item {
            id: CMD_OPEN_SETTINGS,
            label: lang.t("dock.settings_menu").into(),
            danger: false,
        });
        entries.push(PopoverEntry::Item {
            id: CMD_DISABLE_DOCK,
            label: if self.model.config.dock.enabled {
                lang.t("dock.disable_dock")
            } else {
                lang.t("dock.enable_dock")
            }
            .into(),
            danger: false,
        });

        (anchor_x, anchor_y, theme, false, hit_item, entries)
    }

    fn execute_winx_command(&mut self, cmd: usize) {
        match cmd {
            WINX_OPEN_LAUNCHPAD => (self.action_callback)(DockAction::OpenLaunchpad),
            WINX_PROGRAMS => WinXAction::ProgramsAndFeatures.execute(),
            WINX_MOBILITY => WinXAction::MobilityCenter.execute(),
            WINX_POWER => WinXAction::PowerOptions.execute(),
            WINX_EVENT => WinXAction::EventViewer.execute(),
            WINX_SYSTEM => WinXAction::System.execute(),
            WINX_DEVMAN => WinXAction::DeviceManager.execute(),
            WINX_NET => WinXAction::NetworkConnections.execute(),
            WINX_DISK => WinXAction::DiskManagement.execute(),
            WINX_COMPMGMT => WinXAction::ComputerManagement.execute(),
            WINX_PWSH => WinXAction::PowerShell.execute(),
            WINX_PWSH_ADMIN => WinXAction::PowerShellAdmin.execute(),
            WINX_TASKMGR => WinXAction::TaskManager.execute(),
            WINX_CONTROL => WinXAction::ControlPanel.execute(),
            WINX_EXPLORER => WinXAction::FileExplorer.execute(),
            WINX_SEARCH => (self.action_callback)(DockAction::OpenSpotlight),
            WINX_RUN => WinXAction::RunDialog.execute(),
            WINX_DESKTOP => WinXAction::ShowDesktop.execute(),
            WINX_REMOVE_START => {
                self.model.config.dock.show_start_button = false;
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.refresh_windows();
                (self.action_callback)(DockAction::ConfigChanged(cfg));
            }
            WINX_REMOVE_LAUNCHPAD => {
                self.model.config.dock.show_launchpad_button = false;
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.refresh_windows();
                (self.action_callback)(DockAction::ConfigChanged(cfg));
            }
            _ => {}
        }
    }

    fn execute_menu_command(&mut self, cmd_id: usize, hit_item: Option<crate::model::DockItem>) {
        match cmd_id {
            CMD_ACTIVATE => {
                if let Some(item) = hit_item {
                    if matches!(item.kind, DockItemKind::RecycleBin) {
                        open_recycle_bin();
                    } else if let Some(hwnd) = item.primary_hwnd() {
                        activate_or_toggle_window(hwnd);
                    }
                }
            }
            CMD_LAUNCH_NEW => {
                if let Some(item) = hit_item {
                    match &item.kind {
                        DockItemKind::Pinned { path, args } => launch_app(path, args),
                        _ => {
                            if let Some(exe) = dock_item_executable_path(&item) {
                                launch_app(&exe, "");
                            }
                        }
                    }
                }
            }
            CMD_OPEN_LOCATION => {
                if let Some(item) = hit_item {
                    if let Some(path) = dock_item_executable_path(&item) {
                        open_file_location(&path);
                    }
                }
            }
            CMD_RUN_AS_ADMIN => {
                if let Some(item) = hit_item {
                    if let Some(path) = dock_item_executable_path(&item) {
                        launch_app_as_admin(&path);
                    }
                }
            }
            CMD_PIN_TOGGLE => {
                if let Some(item) = hit_item {
                    match item.kind {
                        DockItemKind::Pinned { path, args } => {
                            self.model.unpin_app_entry(&path, &args);
                            trigger_haptic(HapticCue::Snap);
                            let cfg = self.model.config.clone();
                            self.refresh_windows();
                            (self.action_callback)(DockAction::ConfigChanged(cfg));
                        }
                        DockItemKind::RunningApp { exe_path } if !exe_path.is_empty() => {
                            self.model.pin_app(item.label, exe_path);
                            trigger_haptic(HapticCue::Snap);
                            let cfg = self.model.config.clone();
                            self.refresh_windows();
                            (self.action_callback)(DockAction::ConfigChanged(cfg));
                        }
                        _ => {}
                    }
                }
            }
            CMD_CLOSE_WIN => {
                if let Some(item) = hit_item {
                    if let Some(hwnd) = item.primary_hwnd() {
                        close_window(hwnd);
                    }
                }
            }
            CMD_CLOSE_ALL_WINS => {
                if let Some(item) = hit_item {
                    let hwnds: Vec<isize> = item.windows.iter().map(|w| w.hwnd).collect();
                    close_all_windows(&hwnds);
                }
            }
            CMD_FORCE_QUIT => {
                if let Some(item) = hit_item {
                    if let Some(hwnd) = item.primary_hwnd() {
                        if terminate_app_process(hwnd) {
                            self.refresh_windows_inner(true);
                        }
                    }
                }
            }
            CMD_ADD_SEPARATOR => {
                let insert_at = hit_item.and_then(|item| {
                    if let DockItemKind::Pinned { path, .. } = item.kind {
                        self.model
                            .config
                            .dock
                            .pinned_apps
                            .iter()
                            .position(|p| p.path.eq_ignore_ascii_case(&path))
                            .map(|idx| idx + 1)
                    } else if let DockItemKind::UserSeparator { pinned_idx } = item.kind {
                        Some(pinned_idx + 1)
                    } else {
                        None
                    }
                });
                self.model.add_separator(insert_at);
                let cfg = self.model.config.clone();
                self.refresh_windows();
                (self.action_callback)(DockAction::ConfigChanged(cfg));
            }
            CMD_REMOVE_SEPARATOR => {
                if let Some(item) = hit_item {
                    if let DockItemKind::UserSeparator { pinned_idx } = item.kind {
                        self.model.remove_separator(pinned_idx);
                        let cfg = self.model.config.clone();
                        self.refresh_windows();
                        (self.action_callback)(DockAction::ConfigChanged(cfg));
                    }
                }
            }
            CMD_HIDE_TO_TRAY => {
                if let Some(item) = hit_item {
                    if let Some(hwnd) = item.primary_hwnd() {
                        if hide_window_to_tray(hwnd).is_some() {
                            self.refresh_windows_inner(true);
                            (self.action_callback)(DockAction::TopBarRefresh);
                        }
                    }
                }
            }
            CMD_OPEN_SETTINGS => (self.action_callback)(DockAction::OpenSettings),
            CMD_DISABLE_DOCK => {
                // Clone before toggling so `apply_config` sees `old_enabled != new_enabled`
                // and properly hides/restores the Dock HWND, backdrop, and Windows taskbar.
                let mut cfg = self.model.config.clone();
                cfg.dock.enabled = !cfg.dock.enabled;
                let _ = cfg.save();
                (self.action_callback)(DockAction::ConfigChanged(cfg));
            }
            CMD_OPEN_DOCK_SETTINGS => (self.action_callback)(DockAction::OpenDockSettings),
            CMD_OPEN_WIDGETS => (self.action_callback)(DockAction::OpenWidgetGallery),
            CMD_SHOW_DESKTOP => WinXAction::ShowDesktop.execute(),
            CMD_TOGGLE_MAGNIFICATION => {
                let icon_sz = self.model.config.dock.icon_size;
                let mag_on = self.model.config.dock.max_icon_size > icon_sz + 1.0;
                self.model.config.dock.max_icon_size = if mag_on {
                    icon_sz
                } else {
                    (icon_sz * 1.48)
                        .round()
                        .clamp(icon_sz + 12.0, (icon_sz + 12.0).max(128.0))
                };
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.render_step();
                (self.action_callback)(DockAction::ConfigChanged(cfg));
            }
            CMD_OPEN_SPOTLIGHT => (self.action_callback)(DockAction::OpenSpotlight),
            CMD_OPEN_LAUNCHPAD => (self.action_callback)(DockAction::OpenLaunchpad),
            CMD_TOGGLE_TASKBAR => {
                let next = !self.taskbar_guard.is_hidden();
                self.taskbar_guard.set_hidden(next);
                self.model.config.dock.hide_windows_taskbar = next;
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                (self.action_callback)(DockAction::ConfigChanged(cfg));
            }
            CMD_TOGGLE_AUTOHIDE => {
                self.model.config.dock.auto_hide = !self.model.config.dock.auto_hide;
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.evaluate_auto_hide();
                (self.action_callback)(DockAction::ConfigChanged(cfg));
            }
            CMD_EMPTY_RECYCLE_BIN => {
                let _ = glass_win_shell::empty_recycle_bin();
            }
            CMD_REMOVE_SEARCH => {
                self.model.config.dock.show_search_button = false;
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.refresh_windows();
                (self.action_callback)(DockAction::ConfigChanged(cfg));
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn backdrop_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        backdrop_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn backdrop_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_WINDOWPOSCHANGING => {
            if lparam.0 != 0 {
                let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                if (wp.flags & SWP_NOZORDER).0 == 0 {
                    HOST.with(|cell| {
                        if let Ok(guard) = cell.try_borrow() {
                            if let Some(host) = guard.as_ref() {
                                if !host.dock_hwnd.0.is_null()
                                    && IsWindowVisible(host.dock_hwnd).as_bool()
                                {
                                    wp.hwndInsertAfter = host.dock_hwnd;
                                }
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            paint_transparent_backdrop(hwnd);
            LRESULT(0)
        }
        _ => {
            let tc = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
            if tc != 0 && msg == tc {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            if host.taskbar_guard.is_hidden() {
                                enforce_taskbar_hidden();
                            }
                            add_tray_icon(host.dock_hwnd);
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

unsafe extern "system" fn edge_trigger_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        edge_trigger_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn edge_trigger_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        let delay = host.model.config.dock.reveal_delay_ms;
                        if delay <= 10 {
                            if host.taskbar_guard.is_hidden() {
                                enforce_taskbar_hidden();
                            }
                            host.reveal_timer_armed = false;
                            host.edge_revealed = true;
                            host.evaluate_auto_hide();
                            host.sync_watchdog_timer();
                            let hide_ms = host.model.config.dock.auto_hide_delay_ms.clamp(50, 1500);
                            let _ = SetTimer(host.dock_hwnd, TIMER_AUTOHIDE_ID, hide_ms, None);
                        } else if !host.reveal_timer_armed {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            host.reveal_timer_armed = true;
                            let _ = SetTimer(hwnd, TIMER_REVEAL_ID, delay.clamp(10, 800), None);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let _ = KillTimer(hwnd, TIMER_REVEAL_ID);
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        host.reveal_timer_armed = false;
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_REVEAL_ID {
                let _ = KillTimer(hwnd, TIMER_REVEAL_ID);
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.reveal_timer_armed = false;
                            if host.is_cursor_in_dock_or_bottom_edge() {
                                if host.taskbar_guard.is_hidden() {
                                    enforce_taskbar_hidden();
                                }
                                host.edge_revealed = true;
                                host.evaluate_auto_hide();
                                host.sync_watchdog_timer();
                                let hide_ms =
                                    host.model.config.dock.auto_hide_delay_ms.clamp(50, 1500);
                                let _ = SetTimer(host.dock_hwnd, TIMER_AUTOHIDE_ID, hide_ms, None);
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        _ => {
            let tc = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
            if tc != 0 && msg == tc {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            if host.taskbar_guard.is_hidden() {
                                enforce_taskbar_hidden();
                            }
                            add_tray_icon(host.dock_hwnd);
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

fn open_dock_context_menu_safe(x_px: i32, y_px: i32, from_tray: bool) {
    // 1. Lock dock open (`menu_open = true`) and prepare menu data, then IMMEDIATELY release
    //    the HOST RefCell borrow before entering the modal popover message loop!
    let prepared = HOST.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return None;
        };
        let host = guard.as_mut()?;
        host.menu_open = true;
        unsafe {
            let _ = KillTimer(host.dock_hwnd, TIMER_AUTOHIDE_ID);
        }
        let (xd, yd) = if from_tray {
            (-1.0, -1.0)
        } else {
            (px_to_dip(x_px, host.dpi), px_to_dip(y_px, host.dpi))
        };
        let rtl = glass_win_shell::detect_os_lang(&host.model.config.general.language).is_rtl();
        Some((host.prepare_context_menu(xd, yd), rtl))
    });

    let Some(((ax, ay, theme, is_winx, hit_item, entries), rtl)) = prepared else {
        return;
    };

    // 2. Run modal macOS glass popover with NO active RefCell borrows!
    let selected =
        show_glass_popover_themed_rtl(ax, ay, PopoverAnchor::AboveDock, &theme, rtl, entries);

    // 3. Always release menu lock & dispatch chosen command
    HOST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(host) = guard.as_mut() {
                host.menu_open = false;
                if let Some(cmd) = selected {
                    if is_winx {
                        host.execute_winx_command(cmd);
                    } else {
                        host.execute_menu_command(cmd, hit_item);
                    }
                }
                if host.model.config.dock.auto_hide || host.model.config.dock.auto_hide_maximized {
                    let delay = host.model.config.dock.auto_hide_delay_ms.clamp(50, 1500);
                    unsafe {
                        let _ = SetTimer(host.dock_hwnd, TIMER_AUTOHIDE_ID, delay, None);
                    }
                }
            }
        }
    });
}

struct DockHostDropCallbacks;

impl DropCallbacks for DockHostDropCallbacks {
    fn on_drag_enter(&self, screen_x: i32, _screen_y: i32) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.drag_state.on_dock_enter_or_over();
                    host.handle_drag_over_screen(screen_x);
                }
            }
        });
    }

    fn on_drag_over(&self, screen_x: i32, _screen_y: i32) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.drag_state.on_dock_enter_or_over();
                    host.handle_drag_over_screen(screen_x);
                }
            }
        });
    }

    fn on_drag_leave(&self) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    if host.drag_state.on_dock_leave() {
                        host.handle_drag_leave();
                    }
                }
            }
        });
    }

    fn on_drop(&self, screen_x: i32, _screen_y: i32, paths: Vec<String>) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.handle_dropped_paths(screen_x, paths);
                }
            }
        });
    }
}

struct EdgeDropCallbacks;

impl DropCallbacks for EdgeDropCallbacks {
    fn on_drag_enter(&self, screen_x: i32, _screen_y: i32) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.drag_state.on_edge_enter_or_over();
                    host.handle_drag_over_screen(screen_x);
                }
            }
        });
    }

    fn on_drag_over(&self, screen_x: i32, _screen_y: i32) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.drag_state.on_edge_enter_or_over();
                    host.handle_drag_over_screen(screen_x);
                }
            }
        });
    }

    fn on_drag_leave(&self) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    if host.drag_state.on_edge_leave() {
                        host.handle_drag_leave();
                    }
                }
            }
        });
    }

    fn on_drop(&self, screen_x: i32, _screen_y: i32, paths: Vec<String>) {
        HOST.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.handle_dropped_paths(screen_x, paths);
                }
            }
        });
    }
}

unsafe extern "system" fn dock_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        dock_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn dock_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let _ = SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        let x_dip = px_to_dip(x_px, host.dpi);
                        let y_dip = px_to_dip(y_px, host.dpi);
                        let hit_icon = host.model.hit_test_icon(x_dip, y_dip);
                        host.press_origin_item_idx = hit_icon;
                        if host.model.pressed_index != hit_icon {
                            host.model.pressed_index = hit_icon;
                            host.mark_animating();
                        }
                        let mut should_capture = hit_icon.is_some();
                        if let Some(item_idx) = host.model.hit_test_context_item(x_dip, y_dip) {
                            if let Some(pi) = host.model.pinned_index_for_item(item_idx) {
                                host.reorder_candidate_pinned_idx = Some(pi);
                                host.reorder_press_x_dip = x_dip;
                                host.reorder_press_y_dip = y_dip;
                                host.reorder_dragging = false;
                                host.reorder_moved = false;
                                should_capture = true;
                            }
                        }
                        host.press_captured = should_capture;
                        if should_capture {
                            let _ = SetCapture(hwnd);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        let x_dip = px_to_dip(x_px, host.dpi);
                        let y_dip = px_to_dip(y_px, host.dpi);
                        if let Some(cur_pi) = host.reorder_candidate_pinned_idx {
                            if !host.reorder_dragging
                                && ((x_dip - host.reorder_press_x_dip).abs() >= 6.0
                                    || (y_dip - host.reorder_press_y_dip).abs() >= 8.0)
                            {
                                host.reorder_dragging = true;
                                host.drag_active = true;
                                host.model.pressed_index = None;
                                host.press_origin_item_idx = None;
                                host.cancel_pending_preview();
                                if let Some(ref p) = host.preview {
                                    p.hide();
                                }
                                host.model.preview_visible = false;
                                host.model.dragging_pinned_idx = Some(cur_pi);
                            }
                            if host.reorder_dragging {
                                host.model.drag_cursor_x = Some(x_dip);
                                host.model.set_mouse_position(Some(x_dip));
                                let next_pi = host.model.reorder_target_for_x(x_dip, cur_pi);
                                if next_pi != cur_pi && host.model.move_pinned_item(cur_pi, next_pi)
                                {
                                    host.reorder_candidate_pinned_idx = Some(next_pi);
                                    host.model.dragging_pinned_idx = Some(next_pi);
                                    host.reorder_moved = true;
                                }
                                host.mark_animating();
                                return;
                            }
                        }
                        if let Some(orig) = host.press_origin_item_idx {
                            let next_pressed = (host.model.hit_test_icon(x_dip, y_dip)
                                == Some(orig))
                            .then_some(orig);
                            if host.model.pressed_index != next_pressed {
                                host.model.pressed_index = next_pressed;
                                host.mark_animating();
                            }
                        }
                        if host.is_point_in_active_dock_dip(x_dip, y_dip) {
                            let just_entered = !host.tracking_mouse;
                            if just_entered {
                                let mut tme = TRACKMOUSEEVENT {
                                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    dwHoverTime: 0,
                                };
                                let _ = TrackMouseEvent(&mut tme);
                                host.tracking_mouse = true;
                                host.edge_revealed = true;
                                host.sync_watchdog_timer();
                                host.sync_overlay_bounds(true);
                                host.evaluate_auto_hide();
                                if (host.model.config.dock.auto_hide
                                    || host.model.config.dock.auto_hide_maximized)
                                    && !host.menu_open
                                {
                                    let watch_ms =
                                        host.model.config.dock.auto_hide_delay_ms.clamp(120, 400);
                                    let _ = SetTimer(hwnd, TIMER_AUTOHIDE_ID, watch_ms, None);
                                }
                            }
                            let moved_enough = host
                                .model
                                .mouse_x
                                .map(|prev| (prev - x_dip).abs() >= 0.25)
                                .unwrap_or(true);
                            if just_entered || host.animating || moved_enough {
                                host.model.set_mouse_position(Some(x_dip));
                                host.mark_animating();
                            }
                        } else if host.tracking_mouse {
                            host.tracking_mouse = false;
                            host.sync_watchdog_timer();
                            host.model.set_mouse_position(None);
                            host.cancel_pending_preview();
                            if let Some(ref p) = host.preview {
                                p.schedule_hide_if_left();
                            }
                            if (host.model.config.dock.auto_hide
                                || host.model.config.dock.auto_hide_maximized)
                                && !host.menu_open
                            {
                                let delay =
                                    host.model.config.dock.auto_hide_delay_ms.clamp(50, 1500);
                                let _ = SetTimer(hwnd, TIMER_AUTOHIDE_ID, delay, None);
                            }
                            host.mark_animating();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        host.tracking_mouse = false;
                        host.model.pressed_index = None;
                        host.sync_watchdog_timer();
                        host.model.set_mouse_position(None);
                        host.cancel_pending_preview();
                        if let Some(ref p) = host.preview {
                            p.schedule_hide_if_left();
                        }
                        if (host.model.config.dock.auto_hide
                            || host.model.config.dock.auto_hide_maximized)
                            && !host.menu_open
                        {
                            let delay = host.model.config.dock.auto_hide_delay_ms.clamp(50, 1500);
                            let _ = SetTimer(hwnd, TIMER_AUTOHIDE_ID, delay, None);
                        }
                        host.mark_animating();
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_AUTOHIDE_ID {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            if !host.menu_open
                                && !host.drag_active
                                && !host.is_cursor_in_dock_or_bottom_edge()
                            {
                                let _ = KillTimer(hwnd, TIMER_AUTOHIDE_ID);
                                host.tracking_mouse = false;
                                host.edge_revealed = false;
                                host.sync_watchdog_timer();
                                host.model.set_mouse_position(None);
                                host.cancel_pending_preview();
                                host.evaluate_auto_hide();
                                host.mark_animating();
                            } else if (!host.model.config.dock.auto_hide
                                && !host.model.config.dock.auto_hide_maximized)
                                || host.dock_slid_hidden
                            {
                                let _ = KillTimer(hwnd, TIMER_AUTOHIDE_ID);
                            }
                        }
                    }
                });
            } else if wparam.0 == TIMER_PREVIEW_SHOW_ID {
                let _ = KillTimer(hwnd, TIMER_PREVIEW_SHOW_ID);
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.fire_pending_preview();
                        }
                    }
                });
            } else if wparam.0 == TIMER_WATCHDOG_ID {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.watchdog_tick();
                        }
                    }
                });
            } else if wparam.0 == TIMER_DRAG_ACTIVATE_ID {
                let _ = KillTimer(hwnd, TIMER_DRAG_ACTIVATE_ID);
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.fire_drag_hover_activate();
                        }
                    }
                });
            } else if wparam.0 == TIMER_BACKDROP_SETTLE_ID {
                let _ = KillTimer(hwnd, TIMER_BACKDROP_SETTLE_ID);
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.backdrop_recreate_pending = false;
                            let force_recreate = std::mem::take(&mut host.backdrop_recreate_force);
                            host.settle_backdrop_window(force_recreate);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let paths = extract_paths_from_hdrop(hdrop);
            DragFinish(hdrop);
            if !paths.is_empty() {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            host.handle_dropped_paths(pt.x, paths);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = dismiss_active_modal();
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        let had_pressed = host.model.pressed_index.take().is_some();
                        let press_origin = host.press_origin_item_idx.take();
                        let was_captured = host.press_captured;
                        host.press_captured = false;
                        if host.reorder_dragging {
                            host.cancel_reorder_drag(true);
                            if (host.model.config.dock.auto_hide
                                || host.model.config.dock.auto_hide_maximized)
                                && !host.menu_open
                            {
                                let delay =
                                    host.model.config.dock.auto_hide_delay_ms.clamp(80, 1500);
                                let _ = SetTimer(hwnd, TIMER_AUTOHIDE_ID, delay, None);
                            }
                            return;
                        }
                        if host.reorder_candidate_pinned_idx.take().is_some() || was_captured {
                            host.reorder_moved = false;
                            let _ = ReleaseCapture();
                        }
                        let x_dip = px_to_dip(x_px, host.dpi);
                        let y_dip = px_to_dip(y_px, host.dpi);
                        let canceled = press_origin
                            .map(|orig| host.model.hit_test_icon(x_dip, y_dip) != Some(orig))
                            .unwrap_or(false);
                        if had_pressed {
                            host.mark_animating();
                        }
                        if !canceled {
                            host.handle_left_click(x_dip, y_dip);
                        }
                        if (host.model.config.dock.auto_hide
                            || host.model.config.dock.auto_hide_maximized)
                            && !host.menu_open
                        {
                            let delay = host.model.config.dock.auto_hide_delay_ms.clamp(80, 1500);
                            let _ = SetTimer(hwnd, TIMER_AUTOHIDE_ID, delay, None);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        host.press_captured = false;
                        host.press_origin_item_idx = None;
                        if host.model.pressed_index.take().is_some() {
                            host.mark_animating();
                        }
                        if host.reorder_dragging || host.reorder_candidate_pinned_idx.is_some() {
                            host.cancel_reorder_drag(true);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let _ = dismiss_active_modal();
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        let x_dip = px_to_dip(x_px, host.dpi);
                        let y_dip = px_to_dip(y_px, host.dpi);
                        host.handle_middle_click(x_dip, y_dip);
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if dismiss_active_modal() {
                let _ = PostMessageW(hwnd, WM_APP_DEFERRED_DOCK_RCLICK, wparam, lparam);
            } else {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                open_dock_context_menu_safe(x_px, y_px, false);
            }
            LRESULT(0)
        }
        WM_APP_DEFERRED_DOCK_RCLICK => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            open_dock_context_menu_safe(x_px, y_px, false);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = dpi_from_wm_dpichanged(wparam, lparam).map(|(d, _)| d);
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        if let Some(d) = new_dpi {
                            host.dpi = d;
                        }
                        host.recompute_display_metrics(true);
                        host.schedule_backdrop_recreate(260);
                        if host.taskbar_guard.is_hidden() {
                            enforce_taskbar_hidden();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        host.recompute_display_metrics(true);
                        host.schedule_backdrop_recreate(260);
                        if host.taskbar_guard.is_hidden() {
                            enforce_taskbar_hidden();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        if host.recompute_display_metrics(false) {
                            host.schedule_backdrop_recreate(260);
                        }
                        if host.taskbar_guard.is_hidden() {
                            enforce_taskbar_hidden();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_DOCK_ICON_READY => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        if host.renderer.drain_ready_icons(&host.surface) {
                            host.mark_animating();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            let parsed = parse_energy_saver_broadcast(wparam.0, lparam.0);
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        let changed = match parsed {
                            Some(true) => {
                                let effective =
                                    host.model.config.battery.reduce_effects_on_battery_saver;
                                host.set_battery_saver_active(effective)
                            }
                            Some(false) | None => host.refresh_battery_saver_state(),
                        };
                        if changed {
                            host.mark_animating();
                        }
                    }
                }
            });
            LRESULT(1)
        }
        WM_APP_WINDOWS_CHANGED => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(host) = guard.as_mut() {
                        host.refresh_windows();
                    }
                }
            });
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let mouse_msg = lparam.0 as u32;
            if mouse_msg == WM_RBUTTONUP || mouse_msg == WM_LBUTTONUP {
                open_dock_context_menu_safe(0, 0, true);
            }
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGED => {
            HOST.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(host) = guard.as_ref() {
                        host.ensure_backdrop_below_dock();
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_QUERYENDSESSION | WM_ENDSESSION => {
            LRESULT(handle_end_session_window_msg(msg, wparam.0).unwrap_or(0))
        }
        WM_DESTROY => {
            restore_taskbar();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            let tc = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
            if tc != 0 && msg == tc {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(host) = guard.as_mut() {
                            if host.taskbar_guard.is_hidden() {
                                enforce_taskbar_hidden();
                            }
                            add_tray_icon(host.dock_hwnd);
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

fn add_tray_icon(hwnd: HWND) {
    unsafe {
        let hicon = GetModuleHandleW(None)
            .ok()
            .and_then(|hinst| LoadIconW(hinst, glass_gfx::APP_ICON_RES_ID).ok())
            .or_else(|| LoadIconW(None, IDI_APPLICATION).ok())
            .unwrap_or_default();
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY_ICON,
            hIcon: hicon,
            ..Default::default()
        };
        let tip: Vec<u16> = "GlassShell (Right-click for settings & exit)"
            .encode_utf16()
            .collect();
        let len = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..len].copy_from_slice(&tip[..len]);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    unsafe {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

/// Controller owned by the main GlassShell shell coordinator so Dock, TopBar, Spotlight, Launchpad,
/// and Settings share one unified zero-idle Win32 event loop.
pub struct DockController {
    pub hwnd: HWND,
    backdrop_hwnd: HWND,
    edge_trigger_hwnd: HWND,
}

impl DockController {
    pub fn create(
        config: AppConfig,
        action_callback: Box<dyn FnMut(DockAction)>,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;

            let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

            let backdrop_class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(backdrop_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: arrow,
                lpszClassName: w!("GlassShellBackdrop"),
                ..Default::default()
            };
            RegisterClassExW(&backdrop_class);

            let edge_class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(edge_trigger_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: arrow,
                lpszClassName: w!("GlassShellEdgeTrigger"),
                ..Default::default()
            };
            RegisterClassExW(&edge_class);

            let app_icon = windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                hinstance,
                glass_gfx::APP_ICON_RES_ID,
            )
            .unwrap_or_default();
            let dock_class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(dock_wnd_proc),
                hInstance: hinstance.into(),
                hIcon: app_icon,
                hIconSm: app_icon,
                hCursor: arrow,
                lpszClassName: w!("GlassShellDock"),
                ..Default::default()
            };
            RegisterClassExW(&dock_class);

            let mon = resolve_dock_monitor(&config.dock);
            let screen_w_px = mon.width().max(320);
            let screen_h_px = mon.height().max(240);

            struct HwndGuard(HWND);
            impl HwndGuard {
                fn hwnd(&self) -> HWND {
                    self.0
                }
                fn take(mut self) -> HWND {
                    let h = self.0;
                    self.0 = HWND::default();
                    h
                }
            }
            impl Drop for HwndGuard {
                fn drop(&mut self) {
                    if !self.0 .0.is_null() {
                        unsafe {
                            let _ = DestroyWindow(self.0);
                        }
                    }
                }
            }

            // 3px invisible bottom-edge trigger for zero-CPU auto-hide wake-up
            let edge_trigger_guard = HwndGuard(CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("GlassShellEdgeTrigger"),
                w!(""),
                WS_POPUP,
                mon.rect.left,
                mon.rect.bottom - 3,
                screen_w_px,
                3,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )?);
            let _ =
                SetLayeredWindowAttributes(edge_trigger_guard.hwnd(), COLORREF(0), 1, LWA_ALPHA);

            let initial_backdrop_guard = HwndGuard(CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST,
                w!("GlassShellBackdrop"),
                w!(""),
                WS_POPUP,
                0,
                0,
                100,
                60,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )?);

            let (backdrop_guard, composition_blur) =
                match RoundedBlurBackdrop::new(initial_backdrop_guard.hwnd(), 26.0) {
                    Ok(cb) => (initial_backdrop_guard, Some(cb)),
                    Err(_) => {
                        drop(initial_backdrop_guard);
                        let fallback_guard = HwndGuard(CreateWindowExW(
                            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                            w!("GlassShellBackdrop"),
                            w!(""),
                            WS_POPUP,
                            0,
                            0,
                            100,
                            60,
                            HWND::default(),
                            HMENU::default(),
                            hinstance,
                            None,
                        )?);
                        apply_backdrop_ex(
                            fallback_guard.hwnd(),
                            if config.theme.blur_enabled {
                                BackdropStyle::BlurBehind
                            } else {
                                BackdropStyle::None
                            },
                            config.theme.dark_mode,
                            true,
                        );
                        (fallback_guard, None)
                    }
                };

            let dock_guard = HwndGuard(CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("GlassShellDock"),
                w!("GlassShell"),
                WS_POPUP,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                600,
                80,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )?);

            let dpi = (mon.dpi as f32).max(96.0);
            let hide_tb = config.dock.enabled && config.dock.hide_windows_taskbar;
            let dark = config.theme.dark_mode;
            let taskbar_guard = TaskbarGuard::new(hide_tb);

            let battery_saver_active = if config.battery.reduce_effects_on_battery_saver {
                is_energy_saver_effective()
            } else {
                false
            };
            let initial_blur = config.effective_blur(battery_saver_active);

            let preview = DwmPreviewPopup::new_themed(&config.dock, &config.theme);
            if let Some(ref p) = preview {
                p.update_settings_themed_ex(&config.dock, &config.theme, initial_blur);
            }
            let _dark = dark;
            let surface = GfxSurface::new_with_options(
                dock_guard.hwnd(),
                600,
                80,
                dpi,
                config.performance.hardware_acceleration,
            )?;
            let edge_trigger_hwnd = edge_trigger_guard.take();
            let backdrop_hwnd = backdrop_guard.take();
            let dock_hwnd = dock_guard.take();
            let power_notify = PowerSettingNotifyGuard::register_energy_saver(dock_hwnd);
            let model = DockModel::new(config);
            let renderer = DockRenderer::new();

            let mut state = DockHostState {
                dock_hwnd,
                backdrop_hwnd,
                composition_blur,
                edge_trigger_hwnd,
                surface,
                model,
                renderer,
                preview,
                taskbar_guard,
                bottom_appbar: None,
                _power_notify: power_notify,
                action_callback,
                dpi,
                monitor_rect: mon.rect,
                screen_w_px,
                screen_h_px,
                overlay_x_px: 0,
                overlay_y_px: 0,
                overlay_w_px: 0,
                overlay_h_px: 0,
                tracking_mouse: false,
                on_desktop: true,
                has_maximized_or_overlapping: false,
                edge_revealed: false,
                drag_active: false,
                drag_state: DockDragState::default(),
                drag_hover_item_idx: None,
                drag_hover_activated_idx: None,
                press_origin_item_idx: None,
                press_captured: false,
                reorder_candidate_pinned_idx: None,
                reorder_press_x_dip: 0.0,
                reorder_press_y_dip: 0.0,
                reorder_dragging: false,
                reorder_moved: false,
                menu_open: false,
                dock_slid_hidden: false,
                dock_window_visible: false,
                backdrop_shown: false,
                backdrop_recreate_pending: false,
                backdrop_recreate_force: false,
                battery_saver_active,
                reveal_timer_armed: false,
                watchdog_armed: false,
                is_expanded: false,
                needs_render: true,
                animating: false,
                last_frame: Instant::now(),
                last_cache_prune: Instant::now(),
                last_pill_rect_px: (0, 0, 0, 0),
                last_pill_rect_dip: (0.0, 0.0, 0.0, 0.0),
                last_pill_radius_px: 0,
                last_hit_rgn_px: None,
                pending_preview_id: None,
                pending_preview_windows: Vec::new(),
                pending_preview_anchor: (0, 0),
            };

            state.refresh_windows();
            if state.model.config.dock.enabled {
                state.sync_overlay_bounds(false);
                state.sync_bottom_appbar();

                if !state.dock_slid_hidden && !state.model.is_fullscreen_hidden {
                    state.dock_window_visible = true;
                    let _ = SetWindowPos(
                        dock_hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                state.render_step();
                state.ensure_backdrop_below_dock();
            } else {
                let _ = ShowWindow(dock_hwnd, SW_HIDE);
                let _ = ShowWindow(backdrop_hwnd, SW_HIDE);
            }
            add_tray_icon(dock_hwnd);

            // Enable Desktop-to-Dock Drag & Drop (OLE IDropTarget + WM_DROPFILES fallback)
            let dock_drop_target = DockDropTarget::new(DockHostDropCallbacks);
            let _ = RegisterDragDrop(dock_hwnd, &dock_drop_target);
            let edge_drop_target = DockDropTarget::new(EdgeDropCallbacks);
            let _ = RegisterDragDrop(edge_trigger_hwnd, &edge_drop_target);
            DragAcceptFiles(dock_hwnd, true);
            let _ = ChangeWindowMessageFilterEx(dock_hwnd, WM_DROPFILES, MSGFLT_ALLOW, None);
            let _ = ChangeWindowMessageFilterEx(dock_hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
            let _ = ChangeWindowMessageFilterEx(dock_hwnd, WM_COPYGLOBALDATA, MSGFLT_ALLOW, None);

            // Register Explorer TaskbarCreated broadcast so taskbar hiding & tray icon recover
            // event-driven without any permanent 750ms idle polling timer.
            TASKBAR_CREATED_MSG.store(
                RegisterWindowMessageW(w!("TaskbarCreated")),
                Ordering::Relaxed,
            );
            state.sync_watchdog_timer();

            HOST.with(|c| *c.borrow_mut() = Some(state));

            Ok(Self {
                hwnd: dock_hwnd,
                backdrop_hwnd,
                edge_trigger_hwnd,
            })
        }
    }

    pub fn is_animating(&self) -> bool {
        HOST.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|h| h.animating || h.needs_render))
                .unwrap_or(false)
        })
    }

    pub fn step_frame(&self) {
        HOST.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.render_step();
                }
            }
        });
    }

    pub fn refresh_windows(&self) {
        HOST.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.refresh_windows();
                }
            }
        });
    }

    pub fn check_window_bounds(&self) {
        HOST.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.check_window_bounds_lightweight();
                }
            }
        });
    }

    pub fn apply_config(&self, cfg: AppConfig) {
        HOST.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.apply_config(cfg);
                }
            }
        });
    }

    /// Captures a minimized-dock thumbnail when a window is minimized externally (e.g. titlebar `-`),
    /// only if `show_minimized_windows` is enabled.
    pub fn on_external_minimize_start(&self, hwnd: isize) {
        HOST.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(host) = guard.as_mut() {
                    host.capture_minimized_thumb_if_enabled(hwnd);
                }
            }
        });
    }
}

impl Drop for DockController {
    fn drop(&mut self) {
        remove_tray_icon(self.hwnd);
        let active_backdrop = HOST
            .with(|c| {
                c.try_borrow_mut()
                    .ok()
                    .and_then(|mut g| g.take())
                    .map(|h| h.backdrop_hwnd)
            })
            .unwrap_or(self.backdrop_hwnd);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_AUTOHIDE_ID);
            let _ = KillTimer(self.hwnd, TIMER_PREVIEW_SHOW_ID);
            let _ = KillTimer(self.hwnd, TIMER_WATCHDOG_ID);
            let _ = KillTimer(self.hwnd, TIMER_BACKDROP_SETTLE_ID);
            if !self.hwnd.0.is_null() {
                let _ = RevokeDragDrop(self.hwnd);
                let _ = DestroyWindow(self.hwnd);
            }
            if !active_backdrop.0.is_null() {
                let _ = DestroyWindow(active_backdrop);
            }
            if !self.edge_trigger_hwnd.0.is_null() {
                let _ = RevokeDragDrop(self.edge_trigger_hwnd);
                let _ = DestroyWindow(self.edge_trigger_hwnd);
            }
        }
        restore_taskbar();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DockEnabledTransition {
    pub sync_taskbar_hidden: bool,
    pub clear_slid_hidden: bool,
    pub force_edge_reveal: bool,
    pub show_immediately: bool,
}

fn plan_dock_enabled_transition(
    old_enabled: bool,
    new_enabled: bool,
    is_fullscreen_hidden: bool,
) -> Option<DockEnabledTransition> {
    if !old_enabled && new_enabled {
        Some(DockEnabledTransition {
            sync_taskbar_hidden: true,
            clear_slid_hidden: true,
            force_edge_reveal: true,
            show_immediately: !is_fullscreen_hidden,
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_reserves_work_area_only_when_pinned_visible() {
        let mut cfg = DockConfig::default();
        // Default has auto_hide=true & auto_hide_maximized=true -> no bottom reservation.
        assert!(!should_dock_reserve_work_area(&cfg));

        // Turning off only auto_hide while auto_hide_maximized stays on -> still no reservation.
        cfg.auto_hide = false;
        assert!(!should_dock_reserve_work_area(&cfg));

        // Pinned visible with reserve_work_area=true -> reserve exact resting height.
        cfg.auto_hide_maximized = false;
        cfg.reserve_work_area = true;
        assert!(should_dock_reserve_work_area(&cfg));

        // Explicit opt-out -> no reservation.
        cfg.reserve_work_area = false;
        assert!(!should_dock_reserve_work_area(&cfg));

        // Disabled dock -> no reservation.
        cfg.reserve_work_area = true;
        cfg.enabled = false;
        assert!(!should_dock_reserve_work_area(&cfg));
    }

    #[test]
    fn compute_backdrop_pill_px_scales_and_clamps_radius() {
        let (x, y, w, h, r) = compute_backdrop_pill_px((10.0, 20.0, 200.0, 50.0), 30.0, 96.0);
        assert_eq!((x, y, w, h), (10.5, 20.5, 199.0, 49.0));
        assert!(
            (r - 23.5).abs() < 1e-4,
            "corner radius should clamp to 0.48 * h = 24 - 0.5"
        );

        let (x2, y2, w2, h2, r2) = compute_backdrop_pill_px((10.0, 20.0, 200.0, 60.0), 20.0, 144.0);
        assert_eq!((x2, y2, w2, h2), (15.5, 30.5, 299.0, 89.0));
        assert!((r2 - 29.5).abs() < 1e-4);
    }

    #[test]
    fn dock_watchdog_interval_is_none_at_idle_and_750ms_while_hovering() {
        assert_eq!(
            compute_dock_watchdog_interval_ms(true, false, false, false),
            None
        );
        assert_eq!(
            compute_dock_watchdog_interval_ms(true, true, true, true),
            None
        );
        assert_eq!(
            compute_dock_watchdog_interval_ms(false, false, true, false),
            None
        );
        assert_eq!(
            compute_dock_watchdog_interval_ms(true, false, true, false),
            Some(750)
        );
        assert_eq!(
            compute_dock_watchdog_interval_ms(true, false, false, true),
            Some(750)
        );
    }

    #[test]
    fn edge_drag_leave_resets_drag_active_and_handles_edge_to_dock_handoff() {
        let mut ds = DockDragState::default();
        assert!(!ds.is_active());

        // Case 1: Enter edge trigger, then leave without entering Dock -> resets cleanly
        ds.on_edge_enter_or_over();
        assert!(ds.is_active());
        assert!(ds.on_edge_leave());
        assert!(!ds.is_active());

        // Case 2: Enter edge trigger, move onto Dock, then edge fires leave -> stays active until Dock leaves
        ds.on_edge_enter_or_over();
        ds.on_dock_enter_or_over();
        assert!(!ds.on_edge_leave());
        assert!(ds.is_active());
        assert!(ds.on_dock_leave());
        assert!(!ds.is_active());

        // Case 3: Drop clears both flags immediately
        ds.on_edge_enter_or_over();
        ds.on_dock_enter_or_over();
        ds.on_drop();
        assert!(!ds.is_active());
    }

    #[test]
    fn dock_context_menu_does_not_use_broken_wifi_open_network_key() {
        let src = include_str!("window.rs");
        assert!(
            !src.contains("lang.t(\"wifi.open_network\")"),
            "Dock context menu must use common.open_verb, never wifi.open_network"
        );
        assert_ne!(
            glass_core::UiLang::En.t("common.open_verb"),
            "common.open_verb"
        );
    }

    #[test]
    fn dock_reenable_transition_forces_sync_and_immediate_reveal() {
        assert_eq!(plan_dock_enabled_transition(false, false, false), None);
        assert_eq!(plan_dock_enabled_transition(true, true, false), None);
        assert_eq!(plan_dock_enabled_transition(true, false, false), None);

        let tx = plan_dock_enabled_transition(false, true, false)
            .expect("re-enabling dock must plan reveal transition");
        assert!(tx.sync_taskbar_hidden);
        assert!(tx.clear_slid_hidden);
        assert!(tx.force_edge_reveal);
        assert!(tx.show_immediately);

        let tx_fs = plan_dock_enabled_transition(false, true, true)
            .expect("re-enabling dock in fullscreen must still reset hidden flags");
        assert!(tx_fs.sync_taskbar_hidden);
        assert!(tx_fs.clear_slid_hidden);
        assert!(tx_fs.force_edge_reveal);
        assert!(!tx_fs.show_immediately);
    }
}
