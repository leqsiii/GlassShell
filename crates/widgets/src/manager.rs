use crate::gallery::{show_widget_gallery_ex, widget_size_label};
use crate::grid_overlay::{compute_smart_snap, WidgetGuideOverlay, WidgetRectDip};
use crate::note_editor::show_note_editor;
use crate::pinned_thumb::{PinnedLiveStatus, PinnedThumbHost};
use crate::renderer::{clear_widget_font_cache, render_widget, WidgetRenderContext};
use crate::settings_modal::{show_widget_settings_modal_live, WidgetSettingsFollowUp};
use crate::state::{
    clock_bg_timer_badge_rect, collect_sibling_images, decode_image_bounded, format_timer_hms,
    hit_test_widget_ex, pin_center_pick_rect, query_battery_snapshot, rect_contains,
    CalcRuntimeState, ClockRuntimeState, WidgetHitAction, CALC_KEYS,
};
use crate::timer_input::show_custom_timer_dialog;
use glass_core::{
    toggle_note_checklist_line, AppConfig, ClockWidgetMode, UiLang, WeatherConfig,
    WidgetCapacityStatus, WidgetInstance, WidgetKind, WidgetSize, WidgetsConfig,
};
use glass_gfx::{
    dpi_from_wm_dpichanged, is_windows_11_or_newer, monitor_from_point,
    show_glass_popover_themed_rtl, DesignTokens, GfxSurface, GlassBackdropWindow, IconBitmap,
    MonitorBounds, PopoverAnchor, PopoverEntry, RoundedBlurBackdrop,
};
use glass_win_shell::{
    attach_desktop_popup_owner_1x1, control_media_session_async, copy_text_to_clipboard,
    detach_desktop_popup_owner, detect_os_lang, discover_desktop_host, enumerate_app_windows,
    enumerate_monitors, fetch_weather_forecast, get_cached_weather, is_energy_saver_effective,
    monitor_device_name_for_hmonitor, open_battery_settings, open_windows_notification_center,
    parse_energy_saver_broadcast, pick_image_path, query_primary_media_with_artwork,
    restore_and_focus_window, should_strip_external_hide, store_cached_weather, BatteryDetails,
    DesktopHostInfo, LocalDateTime, MediaControlCmd, MediaTrackInfo, PowerSettingNotifyGuard,
    WeatherSnapshot,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowRect, IsWindow,
    IsWindowVisible, KillTimer, LoadCursorW, PostMessageW, RegisterClassExW, RegisterWindowMessageW,
    SetCursor, SetTimer, SetWindowPos, SetWindowTextW, ShowWindow, HMENU, HTCLIENT, HWND_BOTTOM,
    HWND_MESSAGE, HWND_TOPMOST, IDC_ARROW, IDC_SIZEALL, MA_NOACTIVATE, SET_WINDOW_POS_FLAGS,
    SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, SW_SHOWNOACTIVATE, WINDOWPOS, WM_APP, WM_CAPTURECHANGED, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WM_WINDOWPOSCHANGING, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
};

const WM_APP_WIDGET_WEATHER_READY: u32 = WM_APP + 131;
const WM_APP_WIDGETS_MEDIA: u32 = WM_APP + 772;
const TIMER_FAST_TICK_ID: usize = 701;
const TIMER_SLOW_TICK_ID: usize = 702;
const TIMER_CLOCK_SEC_ID: usize = 703;
const TIMER_CALC_COPIED_ID: usize = 704;
const TIMER_STACK_SAVE_ID: usize = 705;

// Context menu command IDs
const CMD_SIZE_BASE: usize = 100;
const CMD_WIDGET_SETTINGS: usize = 200;
const CMD_CLOCK_CLOCK: usize = 201;
const CMD_CLOCK_TIMER: usize = 202;
const CMD_CLOCK_SW: usize = 203;
const CMD_NOTE_EDIT: usize = 210;
const CMD_PHOTO_PICK: usize = 220;
const CMD_PHOTO_NEXT: usize = 221;
const CMD_WEATHER_REFRESH: usize = 230;
const CMD_BAT_SETTINGS: usize = 240;
const CMD_NOTIF_CENTER: usize = 250;
const CMD_PIN_PICK: usize = 260;
const CMD_PIN_TOPMOST: usize = 261;
const CMD_OPEN_GALLERY: usize = 301;
const CMD_TOGGLE_LOCK: usize = 302;
const CMD_REMOVE_WIDGET: usize = 303;
const CMD_PIN_WIN_BASE: usize = 1000;

#[link(name = "user32")]
extern "system" {
    fn MessageBeep(utype: u32) -> i32;
}

fn play_timer_finished_chime() {
    // SAFETY: Standard Win32 user32.dll non-blocking system notification sound (MB_ICONASTERISK).
    unsafe {
        let _ = MessageBeep(0x0000_0040);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetTimerSnapshot {
    pub is_stopwatch: bool,
    pub running: bool,
    pub finished: bool,
    pub display_secs: u32,
    pub total_secs: u32,
}

#[derive(Debug, Clone)]
pub enum WidgetsAction {
    /// Emits strictly the widget-owned config slice (and optional weather city update)
    /// so widget interactions can never overwrite concurrent Settings/Dock/TopBar changes.
    ConfigChanged(WidgetsConfig, Option<WeatherConfig>),
    TimerFinished(String),
    TimerSnapshot(Option<WidgetTimerSnapshot>),
}

enum WidgetBackdrop {
    Win11(RoundedBlurBackdrop),
    Win10(GlassBackdropWindow),
    None,
}

struct LiveWidget {
    id: u64,
    hwnd: HWND,
    /// Declared BEFORE `surface` so D2D bitmap resources drop while the device context is still alive.
    photo_bitmap: Option<IconBitmap>,
    surface: GfxSurface,
    backdrop: WidgetBackdrop,
    dpi: f32,
    w_dip: f32,
    h_dip: f32,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    hovered: bool,
    tracking_mouse: bool,
    hovered_action: Option<WidgetHitAction>,
    pressed_action: Option<WidgetHitAction>,
    locked_click_body: bool,
    dragging: bool,
    drag_start_cursor: POINT,
    drag_start_win: POINT,
    drag_moved: bool,
    clock_state: ClockRuntimeState,
    photo_files: Vec<PathBuf>,
    photo_idx: usize,
    photo_loaded_path: String,
    photo_last_advance: Instant,
    cal_month_offset: i32,
    calc_state: CalcRuntimeState,
    pinned_thumb: Option<PinnedThumbHost>,
    pin_status: PinnedLiveStatus,
    topmost: bool,
    hmonitor: isize,
    monitor_device: String,
    attached_desktop_owner: isize,
}

impl LiveWidget {
    fn z_after(&self) -> HWND {
        if self.topmost {
            HWND_TOPMOST
        } else {
            HWND_BOTTOM
        }
    }

    fn pin_live(&self) -> bool {
        self.pin_status == PinnedLiveStatus::Live
    }

    fn ensure_backdrop_for(&mut self, blur_enabled: bool, dark: bool, blur_sigma: f32) {
        if blur_enabled && matches!(self.backdrop, WidgetBackdrop::None) {
            self.backdrop = if is_windows_11_or_newer() {
                match RoundedBlurBackdrop::new(self.hwnd, blur_sigma) {
                    Ok(rb) => WidgetBackdrop::Win11(rb),
                    Err(_) => GlassBackdropWindow::new_with_blur(dark, true)
                        .map(WidgetBackdrop::Win10)
                        .unwrap_or(WidgetBackdrop::None),
                }
            } else {
                GlassBackdropWindow::new_with_blur(dark, true)
                    .map(WidgetBackdrop::Win10)
                    .unwrap_or(WidgetBackdrop::None)
            };
        }
        if let WidgetBackdrop::Win10(ref bd) = self.backdrop {
            bd.set_blur_enabled(blur_enabled, dark);
        }
    }

    fn sync_backdrop(&mut self, radius_dip: f32, visible: bool) {
        let effective_vis = visible && !self.pin_live();
        let rad_px = (radius_dip * self.dpi / 96.0).round();
        let z_after = self.z_after();
        match &mut self.backdrop {
            WidgetBackdrop::Win11(rb) => {
                if effective_vis {
                    rb.update_pill(0.0, 0.0, self.w_px as f32, self.h_px as f32, rad_px);
                } else {
                    rb.set_visible(false);
                }
            }
            WidgetBackdrop::Win10(bd) => {
                if effective_vis {
                    bd.sync_pair_rounded(
                        self.hwnd,
                        z_after,
                        self.x_px,
                        self.y_px,
                        self.w_px,
                        self.h_px,
                        rad_px as i32,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        true,
                    );
                } else {
                    bd.hide();
                }
            }
            WidgetBackdrop::None => {}
        }
    }

    fn sync_pinned_thumb(
        &mut self,
        inst: &WidgetInstance,
        radius_dip: f32,
        widget_opacity: f32,
        visible: bool,
    ) {
        if inst.kind != WidgetKind::PinnedWindow {
            self.pin_status = PinnedLiveStatus::Unconfigured;
            self.topmost = false;
            return;
        }
        self.topmost = inst.pinned_topmost;
        if self.pinned_thumb.is_none() {
            self.pinned_thumb = PinnedThumbHost::new();
        }
        let rad_px = (radius_dip * self.dpi / 96.0).round() as i32;
        self.pin_status = self
            .pinned_thumb
            .as_mut()
            .map(|p| {
                p.sync_live(
                    self.hwnd,
                    &inst.pinned_exe_path,
                    &inst.pinned_title_hint,
                    self.x_px,
                    self.y_px,
                    self.w_px,
                    self.h_px,
                    rad_px,
                    widget_opacity,
                    self.topmost,
                    visible,
                )
            })
            .unwrap_or(PinnedLiveStatus::Closed);
    }

    fn hide_window(&mut self) {
        let _hide_guard = WidgetInternalHideGuard::enter();
        if let Some(ref mut p) = self.pinned_thumb {
            p.hide();
        }
        match &mut self.backdrop {
            WidgetBackdrop::Win11(rb) => rb.set_visible(false),
            WidgetBackdrop::Win10(bd) => bd.hide(),
            WidgetBackdrop::None => {}
        }
        // SAFETY: `self.hwnd` is an owned live widget window; `WidgetInternalHideGuard` authorizes
        // this intentional hide inside `WM_WINDOWPOSCHANGING`.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn show_window(&mut self, radius_dip: f32, blur_enabled: bool) {
        let z_after = self.z_after();
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                z_after,
                self.x_px,
                self.y_px,
                self.w_px,
                self.h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        self.sync_backdrop(radius_dip, blur_enabled);
    }

    fn load_photo_if_needed(&mut self, configured_path: &str) {
        if configured_path.trim().is_empty() {
            self.photo_files.clear();
            self.photo_idx = 0;
            self.photo_loaded_path.clear();
            self.photo_bitmap = None;
            return;
        }
        if self.photo_loaded_path == configured_path && self.photo_bitmap.is_some() {
            return;
        }
        let (files, idx) = collect_sibling_images(configured_path);
        self.photo_files = files;
        self.photo_idx = idx;
        self.photo_loaded_path = configured_path.to_string();
        self.photo_last_advance = Instant::now();
        self.decode_current_photo();
    }

    fn decode_current_photo(&mut self) {
        let Some(path) = self.photo_files.get(self.photo_idx) else {
            self.photo_bitmap = None;
            return;
        };
        if let Some((w, h, bgra)) = decode_image_bounded(path, 512) {
            self.photo_bitmap = self.surface.create_icon_bitmap(w, h, &bgra).ok();
        } else {
            self.photo_bitmap = None;
        }
    }

    fn cycle_photo(&mut self, delta: isize) -> bool {
        if self.photo_files.len() <= 1 {
            return false;
        }
        let len = self.photo_files.len() as isize;
        self.photo_idx = (self.photo_idx as isize + delta).rem_euclid(len) as usize;
        self.photo_last_advance = Instant::now();
        self.decode_current_photo();
        true
    }
}

type WeatherKey = (i32, i32, bool);

fn weather_key(lat: f64, lon: f64, use_f: bool) -> WeatherKey {
    (
        (lat * 1000.0).round() as i32,
        (lon * 1000.0).round() as i32,
        use_f,
    )
}

struct WidgetsHost {
    coord_hwnd: HWND,
    _power_notify: Option<PowerSettingNotifyGuard>,
    desktop_host: Option<DesktopHostInfo>,
    energy_saver_active: bool,
    config: AppConfig,
    tokens: DesignTokens,
    lang: UiLang,
    fullscreen_hidden: bool,
    pause_all_occluded: bool,
    occluded_monitors: HashSet<String>,
    occluded_hmonitors: HashSet<isize>,
    live: HashMap<isize, LiveWidget>,
    guide_overlay: Option<WidgetGuideOverlay>,
    now: LocalDateTime,
    battery: BatteryDetails,
    cached_media: Option<MediaTrackInfo>,
    weather_map: HashMap<WeatherKey, WeatherSnapshot>,
    last_weather_fetch: HashMap<WeatherKey, Instant>,
    weather_fetching: bool,
    fast_timer_active: bool,
    clock_sec_timer_active: bool,
    slow_timer_active: bool,
    callback: Box<dyn FnMut(WidgetsAction)>,
}

enum DeferredModal {
    None,
    ContextMenu {
        widget_id: u64,
        screen_x: i32,
        screen_y: i32,
    },
    WidgetSettings {
        widget_id: u64,
    },
    NoteEditor {
        widget_id: u64,
    },
    TimerCustomInput {
        widget_id: u64,
    },
    PhotoPicker {
        widget_id: u64,
    },
    PinPickWindow {
        widget_id: u64,
        screen_x: i32,
        screen_y: i32,
    },
    OpenGallery,
    OpenBatterySettings,
    OpenNotificationCenter,
}

static PENDING_WEATHER_BATCH: Mutex<Vec<(WeatherKey, WeatherSnapshot)>> = Mutex::new(Vec::new());
static PENDING_WIDGET_MEDIA: Mutex<Option<Option<MediaTrackInfo>>> = Mutex::new(None);
static MEDIA_FETCH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static WIDGETS_ALIVE: AtomicBool = AtomicBool::new(false);
static INTERNAL_HIDE_DEPTH: AtomicUsize = AtomicUsize::new(0);
static TASKBAR_CREATED_MSG: OnceLock<u32> = OnceLock::new();

fn taskbar_created_msg() -> u32 {
    *TASKBAR_CREATED_MSG.get_or_init(|| {
        // SAFETY: Registers the well-known Explorer shell restart broadcast message name.
        unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
    })
}

fn is_widget_internal_hide_allowed() -> bool {
    INTERNAL_HIDE_DEPTH.load(Ordering::Acquire) > 0
}

struct WidgetInternalHideGuard;

impl WidgetInternalHideGuard {
    fn enter() -> Self {
        INTERNAL_HIDE_DEPTH.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for WidgetInternalHideGuard {
    fn drop(&mut self) {
        INTERNAL_HIDE_DEPTH.fetch_sub(1, Ordering::AcqRel);
    }
}

thread_local! {
    static WIDGETS_HOST: RefCell<Option<WidgetsHost>> = const { RefCell::new(None) };
    static WIDGET_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
    static COORD_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
}

fn resolve_lang(cfg: &AppConfig) -> UiLang {
    detect_os_lang(&cfg.general.language)
}

fn monitor_index_for_bounds(mon: &MonitorBounds) -> usize {
    let mons = enumerate_monitors();
    if mons.is_empty() {
        return 0;
    }
    if let Some(pos) = mons.iter().position(|m| m.hmonitor == mon.hmonitor) {
        return pos;
    }
    let cx = (mon.rect.left + mon.rect.right) / 2;
    let cy = (mon.rect.top + mon.rect.bottom) / 2;
    mons.iter()
        .position(|m| {
            cx >= m.rect.left && cx < m.rect.right && cy >= m.rect.top && cy < m.rect.bottom
        })
        .unwrap_or(0)
}

fn resolve_widget_rect_px(inst: &WidgetInstance, _hint_dpi: f32) -> (i32, i32, i32, i32, f32) {
    let (w_dip, h_dip) = inst.size.dimensions_dip();
    let mons = enumerate_monitors();
    let mon_bounds = if let Some(m) = mons
        .get(inst.monitor_index)
        .or_else(|| mons.iter().find(|m| m.is_primary))
        .or_else(|| mons.first())
    {
        let center = POINT {
            x: (m.rect.left + m.rect.right) / 2,
            y: (m.rect.top + m.rect.bottom) / 2,
        };
        monitor_from_point(center)
    } else {
        monitor_from_point(POINT { x: 0, y: 0 })
    };
    let dpi = mon_bounds.dpi.max(96.0);
    let scale = dpi / 96.0;
    let w_px = (w_dip * scale).round().max(1.0) as i32;
    let h_px = (h_dip * scale).round().max(1.0) as i32;
    // Store & resolve `(x_dip, y_dip)` relative to target monitor's `work_rect` origin so
    // mixed-DPI & negative-coordinate multi-monitor setups never teleport widgets.
    let raw_x = mon_bounds.work_rect.left + (inst.x_dip * scale).round() as i32;
    let raw_y = mon_bounds.work_rect.top + (inst.y_dip * scale).round() as i32;
    let x_px = raw_x.clamp(
        mon_bounds.work_rect.left,
        (mon_bounds.work_rect.right - w_px).max(mon_bounds.work_rect.left),
    );
    let y_px = raw_y.clamp(
        mon_bounds.work_rect.top,
        (mon_bounds.work_rect.bottom - h_px).max(mon_bounds.work_rect.top),
    );
    (x_px, y_px, w_px, h_px, dpi)
}

fn hit_test_live_widget(
    inst: &WidgetInstance,
    lw: &LiveWidget,
    x: f32,
    y: f32,
    hovered: bool,
) -> Option<WidgetHitAction> {
    if inst.active_stack_kind() == WidgetKind::Clock
        && inst.clock_mode != ClockWidgetMode::Timer
        && (lw.clock_state.timer_running || lw.clock_state.timer_finished)
    {
        if let Some(br) = clock_bg_timer_badge_rect(inst, lw.w_dip, lw.h_dip) {
            if rect_contains(br, x, y) {
                return Some(WidgetHitAction::ClockMode(ClockWidgetMode::Timer));
            }
        }
    }
    if inst.kind == WidgetKind::PinnedWindow
        && !lw.pin_live()
        && rect_contains(pin_center_pick_rect(lw.w_dip, lw.h_dip), x, y)
    {
        return Some(WidgetHitAction::PinPickWindow);
    }
    hit_test_widget_ex(inst, lw.w_dip, lw.h_dip, x, y, hovered)
}

impl WidgetsHost {
    fn is_visible(&self) -> bool {
        self.config.widgets.enabled
            && !((self.fullscreen_hidden || self.pause_all_occluded)
                && self.config.widgets.hide_in_fullscreen)
    }

    fn is_widget_visible_on(&self, hmonitor: isize, monitor_device: &str, topmost: bool) -> bool {
        if !self.config.widgets.enabled {
            return false;
        }
        if !self.config.widgets.hide_in_fullscreen {
            return true;
        }
        if self.fullscreen_hidden || self.pause_all_occluded {
            return false;
        }
        if topmost {
            return true;
        }
        if hmonitor != 0 && self.occluded_hmonitors.contains(&hmonitor) {
            return false;
        }
        if !monitor_device.is_empty() && self.occluded_monitors.contains(monitor_device) {
            return false;
        }
        true
    }

    fn refresh_desktop_host_attachment(&mut self) {
        self.desktop_host = discover_desktop_host();
        let Some(host) = self.desktop_host else {
            return;
        };
        for lw in self.live.values_mut() {
            if lw.topmost {
                if lw.attached_desktop_owner != 0 {
                    detach_desktop_popup_owner(lw.hwnd);
                    lw.attached_desktop_owner = 0;
                }
            } else if lw.attached_desktop_owner != host.owner_hwnd
                && attach_desktop_popup_owner_1x1(
                    lw.hwnd, &host, lw.x_px, lw.y_px, lw.w_px, lw.h_px,
                )
            {
                lw.attached_desktop_owner = host.owner_hwnd;
            }
        }
    }

    fn emit_config_changed(&mut self, weather_changed: bool) {
        let widgets_cfg = self.config.widgets.clone();
        let weather_opt = weather_changed.then(|| self.config.topbar.weather.clone());
        (self.callback)(WidgetsAction::ConfigChanged(widgets_cfg, weather_opt));
    }

    fn emit_timer_snapshot(&mut self) {
        let active_timer = self.live.values().find_map(|lw| {
            let inst = self.config.widgets.items.iter().find(|w| {
                w.id == lw.id
                    && (w.kind == WidgetKind::Clock
                        || (w.kind == WidgetKind::Stack
                            && w.stack_items.contains(&WidgetKind::Clock)))
            })?;
            if !lw.clock_state.has_background_activity() && !lw.clock_state.timer_finished {
                return None;
            }
            let is_sw = inst.clock_mode == ClockWidgetMode::Stopwatch
                && !lw.clock_state.timer_running
                && !lw.clock_state.timer_finished;
            let display_secs = if is_sw {
                (lw.clock_state.sw_elapsed_ms / 1_000) as u32
            } else {
                lw.clock_state.timer_remaining_ms.div_ceil(1_000) as u32
            };
            Some(WidgetTimerSnapshot {
                is_stopwatch: is_sw,
                running: lw.clock_state.timer_running || lw.clock_state.sw_running,
                finished: lw.clock_state.timer_finished,
                display_secs,
                total_secs: lw.clock_state.timer_total_secs,
            })
        });
        (self.callback)(WidgetsAction::TimerSnapshot(active_timer));
    }

    fn find_hwnd_by_id(&self, id: u64) -> Option<isize> {
        self.live
            .iter()
            .find(|(_, lw)| lw.id == id)
            .map(|(k, _)| *k)
    }

    fn widget_instance(&self, id: u64) -> Option<&WidgetInstance> {
        self.config.widgets.items.iter().find(|w| w.id == id)
    }

    fn widget_instance_mut(&mut self, id: u64) -> Option<&mut WidgetInstance> {
        self.config.widgets.items.iter_mut().find(|w| w.id == id)
    }

    fn sync_timers(&mut self) {
        let has_visible_widgets = self.is_visible() && !self.live.is_empty();
        // Background timer & stopwatch MUST keep ticking even when switched to Clock tab
        // or while desktop widgets are temporarily hidden (e.g. fullscreen app/game).
        let needs_fast = self
            .live
            .values()
            .any(|lw| lw.clock_state.has_background_activity());
        let needs_clock_sec = has_visible_widgets
            && self.live.values().any(|lw| {
                self.config
                    .widgets
                    .items
                    .iter()
                    .find(|w| w.id == lw.id)
                    .map(|inst| {
                        inst.active_stack_kind() == WidgetKind::Clock
                            && inst.clock_mode == ClockWidgetMode::Clock
                            && inst.clock_show_seconds
                    })
                    .unwrap_or(false)
            });
        let needs_slow = has_visible_widgets;

        unsafe {
            if needs_fast && !self.fast_timer_active {
                let _ = SetTimer(self.coord_hwnd, TIMER_FAST_TICK_ID, 200, None);
                self.fast_timer_active = true;
            } else if !needs_fast && self.fast_timer_active {
                let _ = KillTimer(self.coord_hwnd, TIMER_FAST_TICK_ID);
                self.fast_timer_active = false;
            }

            if needs_clock_sec && !self.clock_sec_timer_active {
                let _ = SetTimer(self.coord_hwnd, TIMER_CLOCK_SEC_ID, 1_000, None);
                self.clock_sec_timer_active = true;
            } else if !needs_clock_sec && self.clock_sec_timer_active {
                let _ = KillTimer(self.coord_hwnd, TIMER_CLOCK_SEC_ID);
                self.clock_sec_timer_active = false;
            }

            if needs_slow && !self.slow_timer_active {
                let _ = SetTimer(self.coord_hwnd, TIMER_SLOW_TICK_ID, 15_000, None);
                self.slow_timer_active = true;
            } else if !needs_slow && self.slow_timer_active {
                let _ = KillTimer(self.coord_hwnd, TIMER_SLOW_TICK_ID);
                self.slow_timer_active = false;
            }
        }
    }

    fn resolve_widget_weather_target<'a>(
        &'a self,
        inst: &'a WidgetInstance,
    ) -> (Option<(f64, f64)>, &'a str, bool) {
        let wcfg = &self.config.topbar.weather;
        let use_f = inst.use_fahrenheit.unwrap_or(wcfg.use_fahrenheit);
        if let (Some(lat), Some(lon)) = (inst.weather_lat_override, inst.weather_lon_override) {
            if lat.is_finite() && lon.is_finite() {
                let name = if inst.city_override.trim().is_empty() {
                    wcfg.city_name.as_str()
                } else {
                    inst.city_override.as_str()
                };
                return (Some((lat, lon)), name, use_f);
            }
        }
        if !inst.city_override.trim().is_empty() {
            if let Some(saved) = wcfg
                .saved_cities
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(inst.city_override.trim()))
            {
                if saved.latitude.is_finite() && saved.longitude.is_finite() {
                    return (
                        Some((saved.latitude, saved.longitude)),
                        saved.name.as_str(),
                        use_f,
                    );
                }
            }
        }
        let coords = if !wcfg.city_name.trim().is_empty()
            && wcfg.latitude.is_finite()
            && wcfg.longitude.is_finite()
        {
            Some((wcfg.latitude, wcfg.longitude))
        } else {
            None
        };
        let name = if inst.city_override.trim().is_empty() {
            wcfg.city_name.as_str()
        } else {
            inst.city_override.as_str()
        };
        (coords, name, use_f)
    }

    fn trigger_weather_fetch(&mut self, force: bool) {
        let has_weather_consumer = self.config.widgets.items.iter().any(|w| {
            matches!(w.kind, WidgetKind::Weather | WidgetKind::Notifications)
                || (w.kind == WidgetKind::Stack && w.stack_items.contains(&WidgetKind::Weather))
        });
        if !has_weather_consumer {
            return;
        }

        let wcfg = &self.config.topbar.weather;
        let mut targets: Vec<(f64, f64, bool)> = Vec::new();
        let mut push_target = |lat: f64, lon: f64, use_f: bool| {
            if !lat.is_finite() || !lon.is_finite() {
                return;
            }
            let k = weather_key(lat, lon, use_f);
            if !targets.iter().any(|&(a, b, f)| weather_key(a, b, f) == k) {
                targets.push((lat, lon, use_f));
            }
        };

        // TopBar primary city (used by Notifications & widgets following TopBar)
        if !wcfg.city_name.trim().is_empty()
            && wcfg.latitude.is_finite()
            && wcfg.longitude.is_finite()
        {
            push_target(wcfg.latitude, wcfg.longitude, wcfg.use_fahrenheit);
        }

        for inst in &self.config.widgets.items {
            if inst.kind == WidgetKind::Weather
                || (inst.kind == WidgetKind::Stack
                    && inst.stack_items.contains(&WidgetKind::Weather))
            {
                let use_f = inst.use_fahrenheit.unwrap_or(wcfg.use_fahrenheit);
                if inst.weather_multi_city {
                    for city in &wcfg.saved_cities {
                        push_target(city.latitude, city.longitude, use_f);
                    }
                } else if let (Some((lat, lon)), _, f) = self.resolve_widget_weather_target(inst) {
                    push_target(lat, lon, f);
                }
            }
        }

        if targets.is_empty() {
            return;
        }

        // Hydrate immediately from the shared in-process weather cache when not forcing refresh
        let mut hydrated_any = false;
        let mut to_fetch: Vec<(f64, f64, bool)> = Vec::new();
        let now = Instant::now();
        for (lat, lon, use_f) in targets {
            let k = weather_key(lat, lon, use_f);
            if !force {
                if let Some(cached) = get_cached_weather(lat, lon, use_f) {
                    if !self.weather_map.contains_key(&k) {
                        hydrated_any = true;
                    }
                    self.weather_map.insert(k, cached);
                    continue;
                }
                if let Some(last) = self.last_weather_fetch.get(&k) {
                    if last.elapsed() < Duration::from_secs(20 * 60)
                        && self.weather_map.contains_key(&k)
                    {
                        continue;
                    }
                }
            }
            to_fetch.push((lat, lon, use_f));
        }

        if hydrated_any {
            self.render_all();
        }

        if to_fetch.is_empty() || self.weather_fetching {
            return;
        }

        self.weather_fetching = true;
        for &(lat, lon, use_f) in &to_fetch {
            self.last_weather_fetch
                .insert(weather_key(lat, lon, use_f), now);
        }
        let coord_raw = self.coord_hwnd.0 as isize;
        std::thread::spawn(move || {
            struct WeatherDoneGuard(isize);
            impl Drop for WeatherDoneGuard {
                fn drop(&mut self) {
                    if WIDGETS_ALIVE.load(Ordering::SeqCst) {
                        unsafe {
                            let hwnd = HWND(self.0 as *mut _);
                            if IsWindow(hwnd).as_bool() {
                                let _ = PostMessageW(
                                    hwnd,
                                    WM_APP_WIDGET_WEATHER_READY,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                }
            }
            let _done_guard = WeatherDoneGuard(coord_raw);
            let mut results = Vec::with_capacity(to_fetch.len());
            for (lat, lon, use_f) in to_fetch {
                if !WIDGETS_ALIVE.load(Ordering::SeqCst) {
                    return;
                }
                let snap = if !force {
                    get_cached_weather(lat, lon, use_f).or_else(|| {
                        fetch_weather_forecast(lat, lon, use_f).ok().inspect(|s| {
                            store_cached_weather(lat, lon, s.clone());
                        })
                    })
                } else {
                    fetch_weather_forecast(lat, lon, use_f).ok().inspect(|s| {
                        store_cached_weather(lat, lon, s.clone());
                    })
                };
                if let Some(s) = snap {
                    results.push((weather_key(lat, lon, use_f), s));
                }
            }
            if !WIDGETS_ALIVE.load(Ordering::SeqCst) {
                return;
            }
            if !results.is_empty() {
                if let Ok(mut g) = PENDING_WEATHER_BATCH.lock() {
                    g.extend(results);
                }
            }
        });
    }

    fn reconcile_windows(&mut self) {
        if !self.config.widgets.enabled {
            if !self.live.is_empty() {
                self.destroy_all_windows();
                glass_gfx::trim_gpu_memory();
            } else {
                self.sync_timers();
            }
            return;
        }
        let visible = self.is_visible();
        if !visible || self.config.widgets.locked {
            if let Some(ref mut ov) = self.guide_overlay {
                ov.hide_and_release();
            }
        }
        let blur_enabled = self.tokens.effects.blur_enabled;
        let dark_mode = self.tokens.dark;
        let blur_sigma = self.tokens.effects.blur_sigma;
        let widget_opacity = self.config.widgets.opacity;
        let wanted_ids: Vec<u64> = self.config.widgets.items.iter().map(|w| w.id).collect();

        // Remove deleted widgets cleanly (drop GfxSurface/Backdrop BEFORE DestroyWindow!)
        let to_remove: Vec<isize> = self
            .live
            .iter()
            .filter(|(_, lw)| !wanted_ids.contains(&lw.id))
            .map(|(k, _)| *k)
            .collect();
        if !to_remove.is_empty() {
            if let Some(ref mut ov) = self.guide_overlay {
                ov.hide_and_release();
            }
        }
        for raw in to_remove {
            if let Some(lw) = self.live.remove(&raw) {
                let _hide_guard = WidgetInternalHideGuard::enter();
                let hwnd = lw.hwnd;
                drop(lw);
                unsafe {
                    if IsWindow(hwnd).as_bool() {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
        }

        // Create missing widgets & update existing geometry/photos
        let items_clone = self.config.widgets.items.clone();
        let desktop_host = self.desktop_host;
        for inst in &items_clone {
            let (w_dip, h_dip) = inst.size.dimensions_dip();
            let needs_photo = inst.kind == WidgetKind::Photos
                || (inst.kind == WidgetKind::Stack
                    && inst.stack_items.contains(&WidgetKind::Photos));
            if let Some(raw) = self.find_hwnd_by_id(inst.id) {
                let (x_px, y_px, w_px, h_px, dpi) = {
                    let hint = self.live.get(&raw).map(|l| l.dpi).unwrap_or(96.0);
                    resolve_widget_rect_px(inst, hint)
                };
                let mon_bounds = monitor_from_point(POINT {
                    x: x_px + w_px / 2,
                    y: y_px + h_px / 2,
                });
                let mon_dev = monitor_device_name_for_hmonitor(mon_bounds.hmonitor)
                    .unwrap_or_default();
                let want_topmost =
                    inst.kind == WidgetKind::PinnedWindow && inst.pinned_topmost;
                let widget_visible =
                    self.is_widget_visible_on(mon_bounds.hmonitor, &mon_dev, want_topmost);

                if let Some(lw) = self.live.get_mut(&raw) {
                    let size_changed =
                        lw.w_px != w_px || lw.h_px != h_px || (lw.dpi - dpi).abs() > 0.5;
                    let pos_changed = lw.x_px != x_px || lw.y_px != y_px;
                    lw.dpi = dpi;
                    lw.w_dip = w_dip;
                    lw.h_dip = h_dip;
                    lw.x_px = x_px;
                    lw.y_px = y_px;
                    lw.w_px = w_px;
                    lw.h_px = h_px;
                    lw.hmonitor = mon_bounds.hmonitor;
                    lw.monitor_device = mon_dev;
                    if want_topmost {
                        if lw.attached_desktop_owner != 0 {
                            detach_desktop_popup_owner(lw.hwnd);
                            lw.attached_desktop_owner = 0;
                        }
                    } else if let Some(host) = desktop_host {
                        if lw.attached_desktop_owner != host.owner_hwnd
                            && attach_desktop_popup_owner_1x1(
                                lw.hwnd, &host, x_px, y_px, w_px, h_px,
                            )
                        {
                            lw.attached_desktop_owner = host.owner_hwnd;
                        }
                    }
                    if size_changed {
                        let _ = lw.surface.resize(w_px as u32, h_px as u32, dpi);
                    }
                    lw.ensure_backdrop_for(blur_enabled, dark_mode, blur_sigma);
                    if needs_photo {
                        lw.load_photo_if_needed(&inst.photo_path);
                    }
                    let w_rad = inst.size.corner_radius_for(self.tokens.radii.scale);
                    if widget_visible {
                        // Sync pinned thumb AFTER checking visibility so `defer_window_pos_pair`
                        // keeps `overlay_hwnd` strictly above `thumb_hwnd` without z-order inversion.
                        lw.sync_pinned_thumb(inst, w_rad, widget_opacity, true);
                        if lw.pin_live() {
                            lw.sync_backdrop(w_rad, false);
                        } else {
                            let already_visible = unsafe { IsWindowVisible(lw.hwnd).as_bool() };
                            if size_changed || pos_changed || !already_visible {
                                lw.show_window(w_rad, blur_enabled);
                            } else {
                                lw.sync_backdrop(w_rad, blur_enabled);
                            }
                        }
                    } else {
                        lw.hide_window();
                    }
                }
            } else if let Some(mut lw) = self.create_widget_window(inst) {
                if needs_photo {
                    lw.load_photo_if_needed(&inst.photo_path);
                }
                let w_rad = inst.size.corner_radius_for(self.tokens.radii.scale);
                let raw = lw.hwnd.0 as isize;
                let widget_visible =
                    self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost);
                if widget_visible {
                    lw.sync_pinned_thumb(inst, w_rad, widget_opacity, true);
                    if lw.pin_live() {
                        lw.sync_backdrop(w_rad, false);
                    } else {
                        lw.show_window(w_rad, blur_enabled);
                    }
                } else {
                    lw.hide_window();
                }
                self.live.insert(raw, lw);
            }
        }

        if visible {
            self.render_all();
            self.trigger_weather_fetch(false);
            self.trigger_media_fetch();
        }
        self.sync_timers();
        if self.live.is_empty() {
            clear_widget_font_cache();
            glass_gfx::trim_gpu_memory();
        }
    }

    fn trigger_media_fetch(&self) {
        let needs_media = self.config.widgets.items.iter().any(|w| {
            w.kind == WidgetKind::Media
                || (w.kind == WidgetKind::Notifications && w.notif_show_media)
                || (w.kind == WidgetKind::Stack && w.stack_items.contains(&WidgetKind::Media))
        });
        if !needs_media || MEDIA_FETCH_IN_FLIGHT.swap(true, Ordering::SeqCst) {
            return;
        }
        let hwnd_raw = self.coord_hwnd.0 as isize;
        std::thread::spawn(move || {
            struct MediaInFlightGuard;
            impl Drop for MediaInFlightGuard {
                fn drop(&mut self) {
                    MEDIA_FETCH_IN_FLIGHT.store(false, Ordering::Release);
                }
            }
            let _guard = MediaInFlightGuard;
            let track = query_primary_media_with_artwork().map(|m| m.info);
            if WIDGETS_ALIVE.load(Ordering::Acquire) {
                if let Ok(mut g) = PENDING_WIDGET_MEDIA.lock() {
                    *g = Some(track);
                }
                unsafe {
                    let h = HWND(hwnd_raw as *mut _);
                    if IsWindow(h).as_bool() {
                        let _ = PostMessageW(h, WM_APP_WIDGETS_MEDIA, WPARAM(0), LPARAM(0));
                    }
                }
            }
        });
    }

    fn create_widget_window(&self, inst: &WidgetInstance) -> Option<LiveWidget> {
        unsafe {
            let hinst = GetModuleHandleW(None).ok()?;
            WIDGET_CLASS_REG.with(|reg| {
                if let Ok(mut r) = reg.try_borrow_mut() {
                    if !*r {
                        let wc = WNDCLASSEXW {
                            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                            lpfnWndProc: Some(widget_wnd_proc),
                            hInstance: hinst.into(),
                            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                            lpszClassName: w!("GlassShellDesktopWidget"),
                            ..Default::default()
                        };
                        if RegisterClassExW(&wc) != 0 {
                            *r = true;
                        }
                    }
                }
            });

            let primary_dpi = monitor_from_point(POINT { x: 0, y: 0 }).dpi;
            let (w_dip, h_dip) = inst.size.dimensions_dip();
            let (x_px, y_px, w_px, h_px, dpi) = resolve_widget_rect_px(inst, primary_dpi);
            let mon_bounds = monitor_from_point(POINT {
                x: x_px + w_px / 2,
                y: y_px + h_px / 2,
            });
            let monitor_device =
                monitor_device_name_for_hmonitor(mon_bounds.hmonitor).unwrap_or_default();
            let topmost = inst.kind == WidgetKind::PinnedWindow && inst.pinned_topmost;

            // Win11 24H2/25H2 Raised Desktop 1x1 layered-safe sequence:
            // create at (x_px, y_px, 1, 1) on the target display, attach to the discovered
            // desktop host, then resize to (w_px, h_px) with SWP_FRAMECHANGED.
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("GlassShellDesktopWidget"),
                w!("GlassShell Widget"),
                WS_POPUP,
                x_px,
                y_px,
                1,
                1,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            )
            .ok()?;

            let mut attached_desktop_owner = 0isize;
            let resized = if !topmost {
                if let Some(ref host) = self.desktop_host {
                    let ok = attach_desktop_popup_owner_1x1(hwnd, host, x_px, y_px, w_px, h_px);
                    if ok {
                        attached_desktop_owner = host.owner_hwnd;
                    }
                    ok
                } else {
                    false
                }
            } else {
                false
            };
            if !resized {
                let z = if topmost { HWND_TOPMOST } else { HWND_BOTTOM };
                let _ = SetWindowPos(
                    hwnd,
                    z,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }

            let backdrop = if self.tokens.effects.blur_enabled {
                if is_windows_11_or_newer() {
                    match RoundedBlurBackdrop::new(hwnd, self.tokens.effects.blur_sigma) {
                        Ok(rb) => WidgetBackdrop::Win11(rb),
                        Err(_) => GlassBackdropWindow::new_with_blur(self.tokens.dark, true)
                            .map(WidgetBackdrop::Win10)
                            .unwrap_or(WidgetBackdrop::None),
                    }
                } else {
                    GlassBackdropWindow::new_with_blur(self.tokens.dark, true)
                        .map(WidgetBackdrop::Win10)
                        .unwrap_or(WidgetBackdrop::None)
                }
            } else {
                WidgetBackdrop::None
            };

            let Ok(surface) = GfxSurface::new(hwnd, w_px as u32, h_px as u32, dpi) else {
                let _hide_guard = WidgetInternalHideGuard::enter();
                drop(backdrop);
                let _ = DestroyWindow(hwnd);
                return None;
            };
            let _ = SetWindowTextW(hwnd, w!("GlassShell Desktop Widget"));

            Some(LiveWidget {
                id: inst.id,
                hwnd,
                photo_bitmap: None,
                surface,
                backdrop,
                dpi,
                w_dip,
                h_dip,
                x_px,
                y_px,
                w_px,
                h_px,
                hovered: false,
                tracking_mouse: false,
                hovered_action: None,
                pressed_action: None,
                locked_click_body: false,
                dragging: false,
                drag_start_cursor: POINT::default(),
                drag_start_win: POINT::default(),
                drag_moved: false,
                clock_state: ClockRuntimeState::new(inst.timer_preset_secs),
                photo_files: Vec::new(),
                photo_idx: 0,
                photo_loaded_path: String::new(),
                photo_last_advance: Instant::now(),
                cal_month_offset: 0,
                calc_state: CalcRuntimeState::default(),
                pinned_thumb: if inst.kind == WidgetKind::PinnedWindow {
                    PinnedThumbHost::new()
                } else {
                    None
                },
                pin_status: PinnedLiveStatus::Unconfigured,
                topmost,
                hmonitor: mon_bounds.hmonitor,
                monitor_device,
                attached_desktop_owner,
            })
        }
    }

    fn render_widget_by_hwnd(&mut self, hwnd_raw: isize) {
        if !self.is_visible() {
            return;
        }
        let Some(wid) = self.live.get(&hwnd_raw).map(|lw| lw.id) else {
            return;
        };
        let Some(inst) = self.widget_instance(wid).cloned() else {
            return;
        };

        let (coords_opt, city_name, use_f) = self.resolve_widget_weather_target(&inst);
        let city_owned = city_name.to_string();
        let single_weather = coords_opt.and_then(|(lat, lon)| {
            let k = weather_key(lat, lon, use_f);
            self.weather_map
                .get(&k)
                .cloned()
                .or_else(|| get_cached_weather(lat, lon, use_f))
        });

        let mut multi_city_weather: Vec<(String, Option<WeatherSnapshot>)> = Vec::new();
        if inst.active_stack_kind() == WidgetKind::Weather && inst.weather_multi_city {
            let wcfg = &self.config.topbar.weather;
            if wcfg.saved_cities.is_empty() && !wcfg.city_name.trim().is_empty() {
                let k = weather_key(wcfg.latitude, wcfg.longitude, use_f);
                let snap = self
                    .weather_map
                    .get(&k)
                    .cloned()
                    .or_else(|| get_cached_weather(wcfg.latitude, wcfg.longitude, use_f));
                multi_city_weather.push((wcfg.city_name.clone(), snap));
            } else {
                for city in &wcfg.saved_cities {
                    let k = weather_key(city.latitude, city.longitude, use_f);
                    let snap = self
                        .weather_map
                        .get(&k)
                        .cloned()
                        .or_else(|| get_cached_weather(city.latitude, city.longitude, use_f));
                    multi_city_weather.push((city.name.clone(), snap));
                }
            }
        }

        let err_hr = {
            let Some(lw) = self.live.get(&hwnd_raw) else {
                return;
            };
            let rc = WidgetRenderContext {
                instance: &inst,
                width: lw.w_dip,
                height: lw.h_dip,
                opacity: self.config.widgets.opacity,
                cal_month_offset: lw.cal_month_offset,
                hovered: lw.hovered,
                hovered_action: lw.hovered_action,
                dragging: lw.dragging,
                locked: self.config.widgets.locked,
                lang: self.lang,
                tokens: &self.tokens,
                now: &self.now,
                clock_24h: self.config.topbar.clock_24h,
                clock_state: &lw.clock_state,
                battery: &self.battery,
                media: self.cached_media.as_ref(),
                weather: single_weather.as_ref(),
                weather_city: &city_owned,
                multi_city_weather: &multi_city_weather,
                photo_bitmap: lw.photo_bitmap.as_ref(),
                photo_count: lw.photo_files.len(),
                calc_state: &lw.calc_state,
                pin_status: lw.pin_status,
            };
            render_widget(&lw.surface, &rc).err().map(|e| e.code().0)
        };
        if let Some(hr) = err_hr {
            if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                lw.photo_bitmap = None;
                if lw.surface.recover_after_error(lw.hwnd, hr).is_ok() {
                    clear_widget_font_cache();
                    if !lw.photo_loaded_path.is_empty() {
                        lw.decode_current_photo();
                    }
                    let rc = WidgetRenderContext {
                        instance: &inst,
                        width: lw.w_dip,
                        height: lw.h_dip,
                        opacity: self.config.widgets.opacity,
                        cal_month_offset: lw.cal_month_offset,
                        hovered: lw.hovered,
                        hovered_action: lw.hovered_action,
                        dragging: lw.dragging,
                        locked: self.config.widgets.locked,
                        lang: self.lang,
                        tokens: &self.tokens,
                        now: &self.now,
                        clock_24h: self.config.topbar.clock_24h,
                        clock_state: &lw.clock_state,
                        battery: &self.battery,
                        media: self.cached_media.as_ref(),
                        weather: single_weather.as_ref(),
                        weather_city: &city_owned,
                        multi_city_weather: &multi_city_weather,
                        photo_bitmap: lw.photo_bitmap.as_ref(),
                        photo_count: lw.photo_files.len(),
                        calc_state: &lw.calc_state,
                        pin_status: lw.pin_status,
                    };
                    let _ = render_widget(&lw.surface, &rc);
                }
            }
        }
    }

    fn render_all(&mut self) {
        let keys: Vec<isize> = self.live.keys().copied().collect();
        for k in keys {
            self.render_widget_by_hwnd(k);
        }
    }

    fn handle_widget_action(&mut self, hwnd_raw: isize, act: WidgetHitAction) -> DeferredModal {
        let Some(widget_id) = self.live.get(&hwnd_raw).map(|lw| lw.id) else {
            return DeferredModal::None;
        };
        match act {
            WidgetHitAction::ClockMode(mode) => {
                if let Some(inst) = self.widget_instance_mut(widget_id) {
                    inst.clock_mode = mode;
                }
                self.emit_config_changed(false);
                self.sync_timers();
                self.emit_timer_snapshot();
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::TimerToggle => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.clock_state.toggle_timer();
                }
                self.sync_timers();
                self.emit_timer_snapshot();
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::TimerReset => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.clock_state.reset_timer();
                }
                self.sync_timers();
                self.emit_timer_snapshot();
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::TimerPreset(secs) => {
                if let Some(inst) = self.widget_instance_mut(widget_id) {
                    inst.timer_preset_secs = secs;
                }
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.clock_state.set_timer_preset(secs);
                }
                self.emit_config_changed(false);
                self.sync_timers();
                self.emit_timer_snapshot();
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::TimerEditCustom => DeferredModal::TimerCustomInput { widget_id },
            WidgetHitAction::StopwatchToggle => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.clock_state.toggle_stopwatch();
                }
                self.sync_timers();
                self.emit_timer_snapshot();
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::StopwatchLap => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.clock_state.lap_stopwatch();
                }
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::StopwatchReset => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.clock_state.reset_stopwatch();
                }
                self.sync_timers();
                self.emit_timer_snapshot();
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::OpenSettings => DeferredModal::WidgetSettings { widget_id },
            WidgetHitAction::NotesEdit => DeferredModal::NoteEditor { widget_id },
            WidgetHitAction::PhotoPick => DeferredModal::PhotoPicker { widget_id },
            WidgetHitAction::PhotoPrev => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    if lw.cycle_photo(-1) {
                        self.render_widget_by_hwnd(hwnd_raw);
                    }
                }
                DeferredModal::None
            }
            WidgetHitAction::PhotoNext => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    if lw.cycle_photo(1) {
                        self.render_widget_by_hwnd(hwnd_raw);
                    }
                }
                DeferredModal::None
            }
            WidgetHitAction::WeatherRefresh => {
                self.trigger_weather_fetch(true);
                DeferredModal::None
            }
            WidgetHitAction::BatteryOpenSettings => DeferredModal::OpenBatterySettings,
            WidgetHitAction::NotificationsOpenCenter => DeferredModal::OpenNotificationCenter,
            WidgetHitAction::NoteToggleCheck(line_idx) => {
                let updated = self
                    .widget_instance(widget_id)
                    .and_then(|inst| toggle_note_checklist_line(&inst.note_text, line_idx));
                if let Some(new_text) = updated {
                    if let Some(inst) = self.widget_instance_mut(widget_id) {
                        inst.note_text = new_text;
                    }
                    self.emit_config_changed(false);
                    self.render_widget_by_hwnd(hwnd_raw);
                }
                DeferredModal::None
            }
            WidgetHitAction::CalendarPrevMonth => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.cal_month_offset = (lw.cal_month_offset - 1).clamp(-120, 120);
                }
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::CalendarNextMonth => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.cal_month_offset = (lw.cal_month_offset + 1).clamp(-120, 120);
                }
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::CalendarToday => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.cal_month_offset = 0;
                }
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::MediaPrev => {
                let src = self
                    .cached_media
                    .as_ref()
                    .map(|m| m.source_app.as_str())
                    .unwrap_or("");
                control_media_session_async(src, MediaControlCmd::Previous);
                DeferredModal::None
            }
            WidgetHitAction::MediaPlayPause => {
                let src = self
                    .cached_media
                    .as_ref()
                    .map(|m| m.source_app.as_str())
                    .unwrap_or("");
                control_media_session_async(src, MediaControlCmd::TogglePlayPause);
                DeferredModal::None
            }
            WidgetHitAction::MediaNext => {
                let src = self
                    .cached_media
                    .as_ref()
                    .map(|m| m.source_app.as_str())
                    .unwrap_or("");
                control_media_session_async(src, MediaControlCmd::Next);
                DeferredModal::None
            }
            WidgetHitAction::StackPrev => {
                if let Some(inst) = self.widget_instance_mut(widget_id) {
                    if !inst.stack_items.is_empty() {
                        let len = inst.stack_items.len();
                        inst.stack_index = (inst.stack_index + len - 1) % len;
                    }
                }
                self.sync_timers();
                self.emit_config_changed(false);
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::StackNext => {
                if let Some(inst) = self.widget_instance_mut(widget_id) {
                    if !inst.stack_items.is_empty() {
                        inst.stack_index = (inst.stack_index + 1) % inst.stack_items.len();
                    }
                }
                self.sync_timers();
                self.emit_config_changed(false);
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::CalcKey(idx) => {
                if let Some(key) = CALC_KEYS.get(idx as usize).copied() {
                    if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                        lw.calc_state.press_key(key);
                    }
                    self.render_widget_by_hwnd(hwnd_raw);
                }
                DeferredModal::None
            }
            WidgetHitAction::CalcCopyResult => {
                let mut copied = false;
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    if !lw.calc_state.is_error {
                        let val = lw.calc_state.display.clone();
                        if !val.is_empty() && copy_text_to_clipboard(&val) {
                            lw.calc_state.copied_at = Some(Instant::now());
                            copied = true;
                        }
                    }
                }
                if copied {
                    unsafe {
                        let _ = SetTimer(self.coord_hwnd, TIMER_CALC_COPIED_ID, 950, None);
                    }
                    self.render_widget_by_hwnd(hwnd_raw);
                }
                DeferredModal::None
            }
            WidgetHitAction::PinPickWindow => {
                let mut cur = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut cur);
                }
                DeferredModal::PinPickWindow {
                    widget_id,
                    screen_x: cur.x,
                    screen_y: cur.y,
                }
            }
            WidgetHitAction::PinFocusWindow => {
                let src = self
                    .live
                    .get(&hwnd_raw)
                    .and_then(|lw| lw.pinned_thumb.as_ref())
                    .map(|p| p.active_source_hwnd())
                    .unwrap_or(0);
                if src != 0 {
                    restore_and_focus_window(src);
                }
                DeferredModal::None
            }
            WidgetHitAction::PinToggleTopmost => {
                if let Some(inst) = self.widget_instance_mut(widget_id) {
                    inst.pinned_topmost = !inst.pinned_topmost;
                }
                self.reconcile_windows();
                self.emit_config_changed(false);
                DeferredModal::None
            }
            WidgetHitAction::ResizeNext => {
                if !self.config.widgets.locked {
                    if let Some(inst) = self.widget_instance_mut(widget_id) {
                        let cur_idx = WidgetSize::ALL
                            .iter()
                            .position(|&s| s == inst.size)
                            .unwrap_or(0);
                        inst.size = WidgetSize::ALL[(cur_idx + 1) % WidgetSize::ALL.len()];
                    }
                    self.reconcile_windows();
                    self.emit_config_changed(false);
                }
                DeferredModal::None
            }
        }
    }

    fn destroy_all_windows(&mut self) {
        unsafe {
            if self.fast_timer_active {
                let _ = KillTimer(self.coord_hwnd, TIMER_FAST_TICK_ID);
                self.fast_timer_active = false;
            }
            if self.clock_sec_timer_active {
                let _ = KillTimer(self.coord_hwnd, TIMER_CLOCK_SEC_ID);
                self.clock_sec_timer_active = false;
            }
            if self.slow_timer_active {
                let _ = KillTimer(self.coord_hwnd, TIMER_SLOW_TICK_ID);
                self.slow_timer_active = false;
            }
            let _ = KillTimer(self.coord_hwnd, TIMER_CALC_COPIED_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_STACK_SAVE_ID);
        }
        (self.callback)(WidgetsAction::TimerSnapshot(None));
        self.guide_overlay = None;
        let _hide_guard = WidgetInternalHideGuard::enter();
        let entries: Vec<(isize, LiveWidget)> = self.live.drain().collect();
        for (_, lw) in entries {
            let hwnd = lw.hwnd;
            drop(lw);
            unsafe {
                if IsWindow(hwnd).as_bool() {
                    let _ = DestroyWindow(hwnd);
                }
            }
        }
        clear_widget_font_cache();
    }
}

impl Drop for WidgetsHost {
    fn drop(&mut self) {
        self.destroy_all_windows();
    }
}

fn execute_deferred_modal(modal: DeferredModal) {
    match modal {
        DeferredModal::None => {}
        DeferredModal::OpenBatterySettings => {
            open_battery_settings();
        }
        DeferredModal::OpenNotificationCenter => {
            open_windows_notification_center();
        }
        DeferredModal::OpenGallery => {
            open_widget_gallery_modal();
        }
        DeferredModal::NoteEditor { widget_id } => {
            let snapshot = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let host = g.as_ref()?;
                    let inst = host.widget_instance(widget_id)?;
                    Some((
                        inst.note_title.clone(),
                        inst.note_text.clone(),
                        host.lang,
                        host.config.theme.clone(),
                    ))
                })
            });
            if let Some((title, body, lang, theme)) = snapshot {
                if let Some((new_title, new_body)) = show_note_editor(&title, &body, lang, &theme) {
                    WIDGETS_HOST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(host) = g.as_mut() {
                                if let Some(inst) = host.widget_instance_mut(widget_id) {
                                    inst.note_title = new_title;
                                    inst.note_text = new_body;
                                }
                                host.emit_config_changed(false);
                                if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                    host.render_widget_by_hwnd(raw);
                                }
                            }
                        }
                    });
                }
            }
        }
        DeferredModal::TimerCustomInput { widget_id } => {
            let snapshot = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let host = g.as_ref()?;
                    let inst = host.widget_instance(widget_id)?;
                    let cur_secs = host
                        .find_hwnd_by_id(widget_id)
                        .and_then(|raw| {
                            host.live
                                .get(&raw)
                                .map(|lw| lw.clock_state.timer_total_secs)
                        })
                        .unwrap_or(inst.timer_preset_secs);
                    Some((cur_secs, host.lang, host.config.theme.clone()))
                })
            });
            if let Some((cur_secs, lang, theme)) = snapshot {
                if let Some(out) = show_custom_timer_dialog(cur_secs, lang, &theme) {
                    WIDGETS_HOST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(host) = g.as_mut() {
                                if let Some(inst) = host.widget_instance_mut(widget_id) {
                                    inst.timer_preset_secs = out.secs;
                                    inst.clock_mode = ClockWidgetMode::Timer;
                                }
                                if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                    if let Some(lw) = host.live.get_mut(&raw) {
                                        lw.clock_state.set_timer_custom(out.secs, out.auto_start);
                                    }
                                    host.sync_timers();
                                    host.emit_timer_snapshot();
                                    host.render_widget_by_hwnd(raw);
                                }
                                host.emit_config_changed(false);
                            }
                        }
                    });
                }
            }
        }
        DeferredModal::WidgetSettings { widget_id } => {
            let snapshot = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let host = g.as_ref()?;
                    let inst = host.widget_instance(widget_id)?.clone();
                    Some((
                        inst,
                        host.config.topbar.weather.clone(),
                        host.lang,
                        host.config.theme.clone(),
                    ))
                })
            });
            let Some((inst, weather_cfg, lang, theme)) = snapshot else {
                return;
            };
            let mut on_live = |live_inst: &WidgetInstance| {
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(host) = g.as_mut() {
                            let old_preset = host
                                .widget_instance(widget_id)
                                .map(|w| w.timer_preset_secs)
                                .unwrap_or(live_inst.timer_preset_secs);
                            let size_changed = host
                                .widget_instance(widget_id)
                                .map(|w| w.size != live_inst.size)
                                .unwrap_or(false);
                            if let Some(slot) = host.widget_instance_mut(widget_id) {
                                *slot = live_inst.clone();
                            }
                            if old_preset != live_inst.timer_preset_secs {
                                if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                    if let Some(lw) = host.live.get_mut(&raw) {
                                        lw.clock_state
                                            .set_timer_preset(live_inst.timer_preset_secs);
                                    }
                                }
                            }
                            if size_changed {
                                host.reconcile_windows();
                            } else if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                host.sync_timers();
                                host.render_widget_by_hwnd(raw);
                            }
                        }
                    }
                });
            };
            let Some(outcome) = show_widget_settings_modal_live(
                &inst,
                &weather_cfg,
                lang,
                &theme,
                Some(&mut on_live),
            ) else {
                return;
            };
            let next_modal = WIDGETS_HOST.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else {
                    return DeferredModal::None;
                };
                let Some(host) = g.as_mut() else {
                    return DeferredModal::None;
                };
                let mut config_dirty = false;
                let mut weather_dirty = false;
                if let Some(added_city) = outcome.added_city {
                    let select_primary = host.config.topbar.weather.city_name.trim().is_empty();
                    host.config
                        .topbar
                        .weather
                        .add_or_select_city(added_city, select_primary);
                    config_dirty = true;
                    weather_dirty = true;
                }
                if outcome.follow_up == WidgetSettingsFollowUp::RemoveWidget {
                    host.config.widgets.remove_widget(widget_id);
                    host.reconcile_windows();
                    host.emit_timer_snapshot();
                    host.emit_config_changed(weather_dirty);
                    return DeferredModal::None;
                }
                if outcome.changed {
                    let new_preset = outcome.instance.timer_preset_secs;
                    let is_weather = outcome.instance.kind == WidgetKind::Weather
                        || (outcome.instance.kind == WidgetKind::Stack
                            && outcome.instance.stack_items.contains(&WidgetKind::Weather));
                    let old_preset = host
                        .widget_instance(widget_id)
                        .map(|w| w.timer_preset_secs)
                        .unwrap_or(new_preset);
                    if let Some(slot) = host.widget_instance_mut(widget_id) {
                        *slot = outcome.instance;
                    }
                    if old_preset != new_preset {
                        if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                            if let Some(lw) = host.live.get_mut(&raw) {
                                lw.clock_state.set_timer_preset(new_preset);
                            }
                        }
                    }
                    host.config.widgets.validate_and_clamp();
                    host.reconcile_windows();
                    host.emit_timer_snapshot();
                    if is_weather {
                        host.trigger_weather_fetch(false);
                    }
                    config_dirty = true;
                }
                if config_dirty {
                    host.emit_config_changed(weather_dirty);
                }
                match outcome.follow_up {
                    WidgetSettingsFollowUp::EditNote => DeferredModal::NoteEditor { widget_id },
                    WidgetSettingsFollowUp::PickPhoto => DeferredModal::PhotoPicker { widget_id },
                    WidgetSettingsFollowUp::None | WidgetSettingsFollowUp::RemoveWidget => {
                        DeferredModal::None
                    }
                }
            });
            execute_deferred_modal(next_modal);
        }
        DeferredModal::PhotoPicker { widget_id } => {
            // Pass HWND::default() instead of the HWND_BOTTOM desktop widget so the native
            // Windows file dialog always opens cleanly in the foreground.
            if let Some(path) = pick_image_path(HWND::default()) {
                let path_str = path.to_string_lossy().to_string();
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(host) = g.as_mut() {
                            if let Some(inst) = host.widget_instance_mut(widget_id) {
                                inst.photo_path = path_str.clone();
                            }
                            if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                if let Some(lw) = host.live.get_mut(&raw) {
                                    lw.load_photo_if_needed(&path_str);
                                }
                                host.render_widget_by_hwnd(raw);
                            }
                            host.emit_config_changed(false);
                        }
                    }
                });
            }
        }
        DeferredModal::PinPickWindow {
            widget_id,
            screen_x,
            screen_y,
        } => {
            let meta = WIDGETS_HOST.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|h| (h.lang, h.config.theme.clone())))
            });
            let Some((lang, theme)) = meta else {
                return;
            };
            let wins = enumerate_app_windows();
            let mut entries = Vec::with_capacity(wins.len().min(24));
            let picked_wins: Vec<_> = wins.into_iter().take(24).collect();
            for (i, win) in picked_wins.iter().enumerate() {
                let title = if win.title.trim().is_empty() {
                    std::path::Path::new(&win.exe_path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("App")
                        .to_string()
                } else {
                    let mut s: String = win.title.chars().take(46).collect();
                    if win.title.chars().count() > 46 {
                        s.push('…');
                    }
                    s
                };
                entries.push(PopoverEntry::Item {
                    id: CMD_PIN_WIN_BASE + i,
                    label: title,
                    danger: false,
                });
            }
            if entries.is_empty() {
                return;
            }
            let Some(cmd) = show_glass_popover_themed_rtl(
                screen_x,
                screen_y,
                PopoverAnchor::BelowTopBar,
                &theme,
                lang.is_rtl(),
                entries,
            ) else {
                return;
            };
            if cmd >= CMD_PIN_WIN_BASE {
                if let Some(chosen) = picked_wins.get(cmd - CMD_PIN_WIN_BASE) {
                    let exe_path = chosen.exe_path.clone();
                    let title_hint = chosen.title.chars().take(40).collect::<String>();
                    WIDGETS_HOST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(host) = g.as_mut() {
                                if let Some(inst) = host.widget_instance_mut(widget_id) {
                                    inst.pinned_exe_path = exe_path;
                                    inst.pinned_title_hint = title_hint;
                                }
                                host.reconcile_windows();
                                host.emit_config_changed(false);
                            }
                        }
                    });
                }
            }
        }
        DeferredModal::ContextMenu {
            widget_id,
            screen_x,
            screen_y,
        } => {
            let menu_info = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let host = g.as_ref()?;
                    let inst = host.widget_instance(widget_id)?.clone();
                    Some((
                        inst,
                        host.config.widgets.locked,
                        host.lang,
                        host.config.theme.clone(),
                    ))
                })
            });
            let Some((inst, locked, lang, theme)) = menu_info else {
                return;
            };
            let mut entries = Vec::new();
            entries.push(PopoverEntry::Item {
                id: CMD_WIDGET_SETTINGS,
                label: lang.t("widgets.settings_title").to_string(),
                danger: false,
            });
            entries.push(PopoverEntry::Separator);
            for (i, &sz) in WidgetSize::ALL.iter().enumerate() {
                let mark = if inst.size == sz { "✓ " } else { "   " };
                entries.push(PopoverEntry::Item {
                    id: CMD_SIZE_BASE + i,
                    label: format!("{mark}{}", widget_size_label(sz, lang)),
                    danger: false,
                });
            }
            entries.push(PopoverEntry::Separator);
            match inst.active_stack_kind() {
                WidgetKind::Clock => {
                    for (id, mode, key) in [
                        (
                            CMD_CLOCK_CLOCK,
                            ClockWidgetMode::Clock,
                            "widgets.clock_tab_clock",
                        ),
                        (
                            CMD_CLOCK_TIMER,
                            ClockWidgetMode::Timer,
                            "widgets.clock_tab_timer",
                        ),
                        (
                            CMD_CLOCK_SW,
                            ClockWidgetMode::Stopwatch,
                            "widgets.clock_stopwatch",
                        ),
                    ] {
                        let mark = if inst.clock_mode == mode {
                            "✓ "
                        } else {
                            "   "
                        };
                        entries.push(PopoverEntry::Item {
                            id,
                            label: format!("{mark}{}", lang.t(key)),
                            danger: false,
                        });
                    }
                    entries.push(PopoverEntry::Separator);
                }
                WidgetKind::Notes => {
                    entries.push(PopoverEntry::Item {
                        id: CMD_NOTE_EDIT,
                        label: lang.t("widgets.notes_edit_title").to_string(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Separator);
                }
                WidgetKind::Photos => {
                    entries.push(PopoverEntry::Item {
                        id: CMD_PHOTO_PICK,
                        label: lang.t("widgets.photos_pick").to_string(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Item {
                        id: CMD_PHOTO_NEXT,
                        label: lang.t("widgets.photos_next").to_string(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Separator);
                }
                WidgetKind::Weather => {
                    entries.push(PopoverEntry::Item {
                        id: CMD_WEATHER_REFRESH,
                        label: lang.t("common.refresh").to_string(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Separator);
                }
                WidgetKind::Battery => {
                    entries.push(PopoverEntry::Item {
                        id: CMD_BAT_SETTINGS,
                        label: lang.t("bat.open_win_settings").to_string(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Separator);
                }
                WidgetKind::Notifications => {
                    entries.push(PopoverEntry::Item {
                        id: CMD_NOTIF_CENTER,
                        label: lang.t("widgets.notif_open_center").to_string(),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Separator);
                }
                WidgetKind::PinnedWindow => {
                    entries.push(PopoverEntry::Item {
                        id: CMD_PIN_PICK,
                        label: lang.t("widgets.pick_window").to_string(),
                        danger: false,
                    });
                    let mark = if inst.pinned_topmost { "✓ " } else { "   " };
                    entries.push(PopoverEntry::Item {
                        id: CMD_PIN_TOPMOST,
                        label: format!("{mark}{}", lang.t("widgets.pin_topmost")),
                        danger: false,
                    });
                    entries.push(PopoverEntry::Separator);
                }
                WidgetKind::Calendar
                | WidgetKind::Media
                | WidgetKind::Stack
                | WidgetKind::Calculator => {}
            }
            entries.push(PopoverEntry::Item {
                id: CMD_OPEN_GALLERY,
                label: lang.t("widgets.add_more").to_string(),
                danger: false,
            });
            entries.push(PopoverEntry::Item {
                id: CMD_TOGGLE_LOCK,
                label: if locked {
                    lang.t("widgets.unlock_positions").to_string()
                } else {
                    lang.t("widgets.lock_positions").to_string()
                },
                danger: false,
            });
            entries.push(PopoverEntry::Separator);
            entries.push(PopoverEntry::Item {
                id: CMD_REMOVE_WIDGET,
                label: lang.t("widgets.remove").to_string(),
                danger: true,
            });

            let Some(cmd) = show_glass_popover_themed_rtl(
                screen_x,
                screen_y,
                PopoverAnchor::BelowTopBar,
                &theme,
                lang.is_rtl(),
                entries,
            ) else {
                return;
            };

            let follow_up = WIDGETS_HOST.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else {
                    return DeferredModal::None;
                };
                let Some(host) = g.as_mut() else {
                    return DeferredModal::None;
                };
                if (CMD_SIZE_BASE..CMD_SIZE_BASE + WidgetSize::ALL.len()).contains(&cmd) {
                    let sz = WidgetSize::ALL[cmd - CMD_SIZE_BASE];
                    if let Some(w) = host.widget_instance_mut(widget_id) {
                        w.size = sz;
                    }
                    host.reconcile_windows();
                    host.emit_config_changed(false);
                    return DeferredModal::None;
                }
                match cmd {
                    CMD_WIDGET_SETTINGS => DeferredModal::WidgetSettings { widget_id },
                    CMD_CLOCK_CLOCK | CMD_CLOCK_TIMER | CMD_CLOCK_SW => {
                        let mode = match cmd {
                            CMD_CLOCK_TIMER => ClockWidgetMode::Timer,
                            CMD_CLOCK_SW => ClockWidgetMode::Stopwatch,
                            _ => ClockWidgetMode::Clock,
                        };
                        if let Some(w) = host.widget_instance_mut(widget_id) {
                            w.clock_mode = mode;
                        }
                        host.emit_config_changed(false);
                        host.sync_timers();
                        host.emit_timer_snapshot();
                        if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                            host.render_widget_by_hwnd(raw);
                        }
                        DeferredModal::None
                    }
                    CMD_NOTE_EDIT => DeferredModal::NoteEditor { widget_id },
                    CMD_PHOTO_PICK => DeferredModal::PhotoPicker { widget_id },
                    CMD_PHOTO_NEXT => {
                        if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                            if let Some(lw) = host.live.get_mut(&raw) {
                                if lw.cycle_photo(1) {
                                    host.render_widget_by_hwnd(raw);
                                }
                            }
                        }
                        DeferredModal::None
                    }
                    CMD_WEATHER_REFRESH => {
                        host.trigger_weather_fetch(true);
                        DeferredModal::None
                    }
                    CMD_BAT_SETTINGS => DeferredModal::OpenBatterySettings,
                    CMD_NOTIF_CENTER => DeferredModal::OpenNotificationCenter,
                    CMD_PIN_PICK => DeferredModal::PinPickWindow {
                        widget_id,
                        screen_x,
                        screen_y,
                    },
                    CMD_PIN_TOPMOST => {
                        if let Some(w) = host.widget_instance_mut(widget_id) {
                            w.pinned_topmost = !w.pinned_topmost;
                        }
                        host.reconcile_windows();
                        host.emit_config_changed(false);
                        DeferredModal::None
                    }
                    CMD_OPEN_GALLERY => DeferredModal::OpenGallery,
                    CMD_TOGGLE_LOCK => {
                        host.config.widgets.locked = !host.config.widgets.locked;
                        if host.config.widgets.locked {
                            if let Some(ref mut ov) = host.guide_overlay {
                                ov.hide_and_release();
                            }
                        }
                        host.emit_config_changed(false);
                        host.render_all();
                        DeferredModal::None
                    }
                    CMD_REMOVE_WIDGET => {
                        host.config.widgets.remove_widget(widget_id);
                        host.reconcile_windows();
                        host.emit_timer_snapshot();
                        host.emit_config_changed(false);
                        DeferredModal::None
                    }
                    _ => DeferredModal::None,
                }
            });
            execute_deferred_modal(follow_up);
        }
    }
}

fn open_widget_gallery_modal() {
    let snap = WIDGETS_HOST.with(|c| {
        c.try_borrow().ok().and_then(|g| {
            let host = g.as_ref()?;
            let mut eff_theme = host.config.theme.clone();
            eff_theme.blur_enabled = host.tokens.effects.blur_enabled;
            Some((
                host.config.widgets.clone(),
                host.lang,
                eff_theme,
                host.config.general.confirm_destructive_actions,
            ))
        })
    });
    let Some((cur_widgets, lang, theme, confirm_destructive)) = snap else {
        return;
    };
    let outcome = show_widget_gallery_ex(&cur_widgets, lang, &theme, confirm_destructive);
    let has_changes = !outcome.added.is_empty() || outcome.updated_config.is_some();
    if !has_changes {
        return;
    }
    WIDGETS_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(host) = g.as_mut() {
                if let Some(updated) = outcome.updated_config {
                    host.config.widgets = updated;
                }
                let mon = glass_gfx::monitor_from_cursor();
                let mon_idx = monitor_index_for_bounds(&mon);
                let scale = 96.0 / mon.dpi.max(96.0);
                let work_w_dip =
                    ((mon.work_rect.right - mon.work_rect.left) as f32 * scale).max(640.0);
                let work_h_dip =
                    ((mon.work_rect.bottom - mon.work_rect.top) as f32 * scale).max(480.0);
                for (kind, size) in outcome.added {
                    if host
                        .config
                        .widgets
                        .check_can_add_on_monitor(kind, size, mon_idx, work_w_dip, work_h_dip)
                        != WidgetCapacityStatus::Allowed
                    {
                        continue;
                    }
                    host.config.widgets.enabled = true;
                    host.config.widgets.add_widget_on_monitor(
                        kind,
                        size,
                        mon_idx,
                        20.0,
                        20.0,
                        work_w_dip - 20.0,
                        work_h_dip - 20.0,
                    );
                }
                host.config.widgets.validate_and_clamp();
                host.reconcile_windows();
                host.emit_timer_snapshot();
                host.emit_config_changed(false);
            }
        }
    });
}

unsafe extern "system" fn coord_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        coord_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn coord_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_POWERBROADCAST => {
            let parsed = parse_energy_saver_broadcast(wparam.0, lparam.0);
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        let next = parsed.unwrap_or_else(|| {
                            if host.config.battery.reduce_effects_on_battery_saver {
                                is_energy_saver_effective()
                            } else {
                                false
                            }
                        });
                        if next != host.energy_saver_active {
                            host.energy_saver_active = next;
                            let eff_blur = host.config.effective_blur(next);
                            host.tokens = DesignTokens::from_theme_with_system(
                                &host.config.theme,
                                &host.config.animations,
                                host.config.theme.dark_mode,
                                false,
                                !eff_blur,
                            );
                            host.reconcile_windows();
                            host.render_all();
                        }
                    }
                }
            });
            LRESULT(1)
        }
        WM_APP_WIDGET_WEATHER_READY => {
            let batch: Vec<(WeatherKey, WeatherSnapshot)> = PENDING_WEATHER_BATCH
                .lock()
                .ok()
                .map(|mut g| g.drain(..).collect())
                .unwrap_or_default();
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        host.weather_fetching = false;
                        if !batch.is_empty() {
                            for (k, snap) in batch {
                                host.weather_map.insert(k, snap);
                            }
                            host.render_all();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_WIDGETS_MEDIA => {
            let next_media = PENDING_WIDGET_MEDIA.lock().ok().and_then(|mut g| g.take());
            if let Some(track) = next_media {
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(host) = g.as_mut() {
                            if host.cached_media != track {
                                host.cached_media = track;
                                let notif_hwnds: Vec<isize> = host
                                    .live
                                    .iter()
                                    .filter(|(_, lw)| {
                                        host.config.widgets.items.iter().any(|w| {
                                            w.id == lw.id
                                                && (matches!(
                                                    w.kind,
                                                    WidgetKind::Notifications | WidgetKind::Media
                                                ) || (w.kind == WidgetKind::Stack
                                                    && w.stack_items.contains(&WidgetKind::Media)))
                                        })
                                    })
                                    .map(|(&raw, _)| raw)
                                    .collect();
                                for raw in notif_hwnds {
                                    host.render_widget_by_hwnd(raw);
                                }
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let id = wparam.0;
            let mut play_chime = false;
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        if id == TIMER_CALC_COPIED_ID {
                            let _ = KillTimer(hwnd, TIMER_CALC_COPIED_ID);
                            let mut to_redraw = Vec::new();
                            for (&raw, lw) in host.live.iter_mut() {
                                if let Some(ts) = lw.calc_state.copied_at {
                                    if ts.elapsed().as_millis() >= 900 {
                                        lw.calc_state.copied_at = None;
                                        to_redraw.push(raw);
                                    }
                                }
                            }
                            for raw in to_redraw {
                                host.render_widget_by_hwnd(raw);
                            }
                            return;
                        }
                        if id == TIMER_STACK_SAVE_ID {
                            let _ = KillTimer(hwnd, TIMER_STACK_SAVE_ID);
                            host.emit_config_changed(false);
                            return;
                        }
                        if id == TIMER_FAST_TICK_ID {
                            // Always tick running timers/stopwatches even if widgets are hidden
                            // (e.g. fullscreen app) or switched to Clock mode.
                            let now_inst = Instant::now();
                            let mut to_redraw = Vec::new();
                            let mut finished_toasts = Vec::new();
                            for (&raw, lw) in host.live.iter_mut() {
                                let is_clock = host
                                    .config
                                    .widgets
                                    .items
                                    .iter()
                                    .find(|w| w.id == lw.id)
                                    .map(|w| {
                                        w.kind == WidgetKind::Clock
                                            || (w.kind == WidgetKind::Stack
                                                && w.stack_items.contains(&WidgetKind::Clock))
                                    })
                                    .unwrap_or(false);
                                if is_clock && lw.clock_state.has_background_activity() {
                                    let (changed, finished) = lw.clock_state.tick(now_inst);
                                    if changed {
                                        to_redraw.push(raw);
                                    }
                                    if finished {
                                        finished_toasts.push(format!(
                                            "{} ({})",
                                            host.lang.t("widgets.timer_finished_toast"),
                                            format_timer_hms(lw.clock_state.timer_total_secs)
                                        ));
                                    }
                                }
                            }
                            if host.is_visible() {
                                for raw in to_redraw {
                                    host.render_widget_by_hwnd(raw);
                                }
                            }
                            if !finished_toasts.is_empty() {
                                play_chime = true;
                                host.sync_timers();
                                for msg in finished_toasts {
                                    (host.callback)(WidgetsAction::TimerFinished(msg));
                                }
                            }
                            host.emit_timer_snapshot();
                            return;
                        }
                        if !host.is_visible() {
                            host.sync_timers();
                            return;
                        }
                        if id == TIMER_CLOCK_SEC_ID {
                            let next_now = LocalDateTime::now();
                            let sec_changed = next_now.second != host.now.second
                                || next_now.minute != host.now.minute
                                || next_now.hour != host.now.hour;
                            host.now = next_now;
                            if sec_changed {
                                let clock_hwnds: Vec<isize> = host
                                    .live
                                    .iter()
                                    .filter(|(_, lw)| {
                                        host.config
                                            .widgets
                                            .items
                                            .iter()
                                            .find(|w| w.id == lw.id)
                                            .map(|w| {
                                                w.active_stack_kind() == WidgetKind::Clock
                                                    && w.clock_mode == ClockWidgetMode::Clock
                                                    && w.clock_show_seconds
                                            })
                                            .unwrap_or(false)
                                    })
                                    .map(|(&raw, _)| raw)
                                    .collect();
                                for raw in clock_hwnds {
                                    host.render_widget_by_hwnd(raw);
                                }
                            }
                        } else if id == TIMER_SLOW_TICK_ID {
                            let next_now = LocalDateTime::now();
                            let time_changed = next_now.minute != host.now.minute
                                || next_now.hour != host.now.hour
                                || next_now.day != host.now.day;
                            host.now = next_now;

                            let next_bat = query_battery_snapshot();
                            let bat_changed = next_bat.percent != host.battery.percent
                                || next_bat.is_charging != host.battery.is_charging
                                || next_bat.battery_saver != host.battery.battery_saver;
                            host.battery = next_bat;

                            // Advance Photos slideshow widgets when their configured interval elapses
                            let mut photo_redrawn = Vec::new();
                            for (&raw, lw) in host.live.iter_mut() {
                                let interval_mins = host
                                    .config
                                    .widgets
                                    .items
                                    .iter()
                                    .find(|w| {
                                        w.id == lw.id && w.active_stack_kind() == WidgetKind::Photos
                                    })
                                    .map(|w| w.photo_interval_mins)
                                    .unwrap_or(0);
                                if interval_mins > 0
                                    && lw.photo_files.len() > 1
                                    && lw.photo_last_advance.elapsed()
                                        >= Duration::from_secs(interval_mins as u64 * 60)
                                    && lw.cycle_photo(1)
                                {
                                    photo_redrawn.push(raw);
                                }
                            }

                            if time_changed || bat_changed {
                                host.render_all();
                            } else {
                                for raw in photo_redrawn {
                                    host.render_widget_by_hwnd(raw);
                                }
                            }
                            let pin_ids: Vec<(isize, u64)> = host
                                .live
                                .iter()
                                .filter(|(_, lw)| lw.pinned_thumb.is_some())
                                .map(|(&raw, lw)| (raw, lw.id))
                                .collect();
                            let widget_opacity = host.config.widgets.opacity;
                            for (raw, wid) in pin_ids {
                                if let Some(inst) = host
                                    .config
                                    .widgets
                                    .items
                                    .iter()
                                    .find(|w| w.id == wid)
                                    .cloned()
                                {
                                    let rad = inst.size.corner_radius_for(host.tokens.radii.scale);
                                    let changed = host
                                        .live
                                        .get_mut(&raw)
                                        .map(|lw| {
                                            let prev = lw.pin_status;
                                            lw.sync_pinned_thumb(&inst, rad, widget_opacity, true);
                                            if prev != lw.pin_status {
                                                lw.sync_backdrop(
                                                    rad,
                                                    host.tokens.effects.blur_enabled,
                                                );
                                                true
                                            } else {
                                                false
                                            }
                                        })
                                        .unwrap_or(false);
                                    if changed {
                                        host.render_widget_by_hwnd(raw);
                                    }
                                }
                            }
                            host.trigger_weather_fetch(false);
                            host.trigger_media_fetch();
                        }
                    }
                }
            });
            if play_chime {
                play_timer_finished_chime();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn widget_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        widget_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn widget_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let raw = hwnd.0 as isize;
    let tb_msg = taskbar_created_msg();
    if (tb_msg != 0 && msg == tb_msg) || msg == WM_DISPLAYCHANGE {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    host.refresh_desktop_host_attachment();
                }
            }
        });
        if msg == WM_DISPLAYCHANGE {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_WINDOWPOSCHANGING => {
            // Keep desktop widgets pinned to the bottom desktop z-order unless a PinnedWindow opts into topmost,
            // and block external shell reshuffles (Win11 24H2+ Raised Desktop / Win+D) from applying SWP_HIDEWINDOW.
            if lparam.0 != 0 {
                // SAFETY: `lparam` is a valid non-null `*mut WINDOWPOS` provided by Win32 `WM_WINDOWPOSCHANGING`.
                let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                wp.flags |= SWP_NOACTIVATE;
                if should_strip_external_hide(is_widget_internal_hide_allowed(), wp.flags.0) {
                    wp.flags = SET_WINDOW_POS_FLAGS(wp.flags.0 & !SWP_HIDEWINDOW.0);
                }
                if (wp.flags.0 & SWP_NOZORDER.0) == 0 {
                    // Preserve caller's hwndInsertAfter when re-entrant from our own SetWindowPos.
                    let z_override = WIDGETS_HOST.with(|c| {
                        c.try_borrow().ok().and_then(|g| {
                            let lw = g.as_ref()?.live.get(&raw)?;
                            Some(if lw.topmost {
                                HWND_TOPMOST
                            } else {
                                HWND_BOTTOM
                            })
                        })
                    });
                    if let Some(z) = z_override {
                        wp.hwndInsertAfter = z;
                    }
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let dragging = WIDGETS_HOST.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref()?.live.get(&raw).map(|lw| lw.dragging))
                        .unwrap_or(false)
                });
                let cursor_id = if dragging { IDC_SIZEALL } else { IDC_ARROW };
                let _ = SetCursor(LoadCursorW(None, cursor_id).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(host) = g.as_mut() {
                            let inst_opt = host
                                .live
                                .get(&raw)
                                .and_then(|lw| host.widget_instance(lw.id).cloned());
                            let opacity = host.config.widgets.opacity;
                            let blur_en = host.tokens.effects.blur_enabled;
                            let visible = host.is_visible();
                            if let Some(lw) = host.live.get_mut(&raw) {
                                let rad = inst_opt
                                    .as_ref()
                                    .map(|w| w.size.corner_radius_for(host.tokens.radii.scale))
                                    .unwrap_or(22.0);
                                lw.dpi = new_dpi;
                                lw.x_px = r.left;
                                lw.y_px = r.top;
                                lw.w_px = (lw.w_dip * new_dpi / 96.0).round().max(1.0) as i32;
                                lw.h_px = (lw.h_dip * new_dpi / 96.0).round().max(1.0) as i32;
                                let _ = lw.surface.resize(lw.w_px as u32, lw.h_px as u32, new_dpi);
                                if let Some(ref inst) = inst_opt {
                                    if inst.kind == WidgetKind::PinnedWindow {
                                        lw.sync_pinned_thumb(inst, rad, opacity, visible);
                                    }
                                }
                                if lw.pin_live() {
                                    lw.sync_backdrop(rad, false);
                                } else {
                                    lw.show_window(rad, blur_en);
                                }
                            }
                            host.render_widget_by_hwnd(raw);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut deferred_move: Option<(i32, i32)> = None;
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        let mut need_render = false;
                        if let Some(lw) = host.live.get_mut(&raw) {
                            if !lw.tracking_mouse {
                                let mut tme = TRACKMOUSEEVENT {
                                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    dwHoverTime: 0,
                                };
                                let _ = TrackMouseEvent(&mut tme);
                                lw.tracking_mouse = true;
                            }
                            if !lw.hovered {
                                lw.hovered = true;
                                need_render = true;
                            }
                            if lw.dragging {
                                let mut cur = POINT::default();
                                if GetCursorPos(&mut cur).is_ok() {
                                    let dx = cur.x - lw.drag_start_cursor.x;
                                    let dy = cur.y - lw.drag_start_cursor.y;
                                    if dx.abs() > 3 || dy.abs() > 3 {
                                        lw.drag_moved = true;
                                    }
                                    if lw.drag_moved {
                                        let nx_raw = lw.drag_start_win.x + dx;
                                        let ny_raw = lw.drag_start_win.y + dy;
                                        let center = POINT {
                                            x: nx_raw + lw.w_px / 2,
                                            y: ny_raw + lw.h_px / 2,
                                        };
                                        let mon = monitor_from_point(center);
                                        let scale = (mon.dpi / 96.0).max(0.75);
                                        let work_w_dip = (mon.work_rect.right - mon.work_rect.left)
                                            as f32
                                            / scale;
                                        let work_h_dip = (mon.work_rect.bottom - mon.work_rect.top)
                                            as f32
                                            / scale;
                                        let raw_x_dip =
                                            (nx_raw - mon.work_rect.left) as f32 / scale;
                                        let raw_y_dip = (ny_raw - mon.work_rect.top) as f32 / scale;
                                        let my_id = lw.id;
                                        let w_dip = lw.w_dip;
                                        let h_dip = lw.h_dip;
                                        let others: Vec<WidgetRectDip> = host
                                            .live
                                            .values()
                                            .filter(|o| {
                                                if o.id == my_id {
                                                    return false;
                                                }
                                                let oc = POINT {
                                                    x: o.x_px + o.w_px / 2,
                                                    y: o.y_px + o.h_px / 2,
                                                };
                                                monitor_from_point(oc).hmonitor == mon.hmonitor
                                            })
                                            .map(|o| {
                                                WidgetRectDip::from_xywh(
                                                    (o.x_px - mon.work_rect.left) as f32 / scale,
                                                    (o.y_px - mon.work_rect.top) as f32 / scale,
                                                    o.w_dip,
                                                    o.h_dip,
                                                )
                                            })
                                            .collect();
                                        let snap = compute_smart_snap(
                                            raw_x_dip,
                                            raw_y_dip,
                                            w_dip,
                                            h_dip,
                                            &others,
                                            work_w_dip,
                                            work_h_dip,
                                            host.config.widgets.grid_size_dip,
                                            host.config.widgets.snap_to_grid,
                                        );
                                        let nx = mon.work_rect.left
                                            + (snap.x_dip * scale).round() as i32;
                                        let ny =
                                            mon.work_rect.top + (snap.y_dip * scale).round() as i32;
                                        if let Some(lw_m) = host.live.get_mut(&raw) {
                                            lw_m.x_px = nx;
                                            lw_m.y_px = ny;
                                        }
                                        if host.config.widgets.show_grid_overlay {
                                            let rad = host
                                                .config
                                                .widgets
                                                .items
                                                .iter()
                                                .find(|w| w.id == my_id)
                                                .map(|w| {
                                                    w.size
                                                        .corner_radius_for(host.tokens.radii.scale)
                                                })
                                                .unwrap_or(22.0);
                                            if host.guide_overlay.is_none() {
                                                host.guide_overlay = WidgetGuideOverlay::new();
                                            }
                                            if let Some(ref mut ov) = host.guide_overlay {
                                                ov.render_guides(
                                                    mon.work_rect,
                                                    mon.dpi,
                                                    WidgetRectDip::from_xywh(
                                                        snap.x_dip, snap.y_dip, w_dip, h_dip,
                                                    ),
                                                    rad,
                                                    &snap,
                                                    host.config.widgets.grid_size_dip,
                                                    host.config.widgets.snap_to_grid,
                                                    &host.tokens,
                                                );
                                            }
                                        }
                                        deferred_move = Some((nx, ny));
                                    }
                                }
                            } else if let Some(inst) = host
                                .config
                                .widgets
                                .items
                                .iter()
                                .find(|w| w.id == lw.id)
                                .cloned()
                            {
                                let x = x_px as f32 * 96.0 / lw.dpi;
                                let y = y_px as f32 * 96.0 / lw.dpi;
                                let next = hit_test_live_widget(&inst, lw, x, y, lw.hovered);
                                if next != lw.hovered_action {
                                    lw.hovered_action = next;
                                    need_render = true;
                                }
                            }
                        }
                        if need_render {
                            host.render_widget_by_hwnd(raw);
                        }
                    }
                }
            });
            if let Some((nx, ny)) = deferred_move {
                let z_after = WIDGETS_HOST.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref()?.live.get(&raw).map(|lw| lw.z_after()))
                        .unwrap_or(HWND_BOTTOM)
                });
                let _ = SetWindowPos(hwnd, z_after, nx, ny, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(host) = g.as_mut() {
                            if let Some(inst) = host
                                .live
                                .get(&raw)
                                .and_then(|lw| host.widget_instance(lw.id).cloned())
                            {
                                let rad = inst.size.corner_radius_for(host.tokens.radii.scale);
                                let blur_en = host.tokens.effects.blur_enabled;
                                if let Some(lw) = host.live.get_mut(&raw) {
                                    let rad_px = (rad * lw.dpi / 96.0).round() as i32;
                                    if inst.kind == WidgetKind::PinnedWindow {
                                        if let Some(ref mut p) = lw.pinned_thumb {
                                            p.reposition_only(
                                                hwnd, nx, ny, lw.w_px, lw.h_px, rad_px, lw.topmost,
                                            );
                                        }
                                    }
                                    if let WidgetBackdrop::Win10(ref bd) = lw.backdrop {
                                        if !lw.pin_live() {
                                            bd.sync_pair_rounded(
                                                hwnd,
                                                lw.z_after(),
                                                nx,
                                                ny,
                                                lw.w_px,
                                                lw.h_px,
                                                rad_px,
                                                SWP_NOACTIVATE,
                                                blur_en,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        if let Some(lw) = host.live.get_mut(&raw) {
                            lw.tracking_mouse = false;
                            if !lw.dragging {
                                lw.pressed_action = None;
                            }
                            if lw.hovered || lw.hovered_action.is_some() {
                                lw.hovered = false;
                                lw.hovered_action = None;
                                host.render_widget_by_hwnd(raw);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut need_capture = false;
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        let locked = host.config.widgets.locked;
                        if let Some(lw) = host.live.get_mut(&raw) {
                            let inst = host
                                .config
                                .widgets
                                .items
                                .iter()
                                .find(|w| w.id == lw.id)
                                .cloned();
                            let x = x_px as f32 * 96.0 / lw.dpi;
                            let y = y_px as f32 * 96.0 / lw.dpi;
                            let act = inst
                                .as_ref()
                                .and_then(|i| hit_test_live_widget(i, lw, x, y, lw.hovered));
                            if act.is_some() {
                                // Do NOT call SetCapture() for button clicks on WS_EX_NOACTIVATE +
                                // HWND_BOTTOM widgets: Windows fires WM_CAPTURECHANGED on non-foreground
                                // windows before WM_LBUTTONUP, which previously swallowed every click.
                                lw.pressed_action = act;
                                lw.locked_click_body = false;
                                lw.dragging = false;
                                need_capture = false;
                            } else if !locked {
                                let mut cur = POINT::default();
                                let mut wr = RECT::default();
                                let _ = GetCursorPos(&mut cur);
                                let _ = GetWindowRect(hwnd, &mut wr);
                                lw.pressed_action = None;
                                lw.locked_click_body = false;
                                lw.dragging = true;
                                lw.drag_moved = false;
                                lw.drag_start_cursor = cur;
                                lw.drag_start_win = POINT {
                                    x: wr.left,
                                    y: wr.top,
                                };
                                need_capture = true;
                                host.render_widget_by_hwnd(raw);
                            } else {
                                lw.pressed_action = None;
                                lw.locked_click_body = true;
                                lw.dragging = false;
                            }
                        }
                    }
                }
            });
            if need_capture {
                // Call SetCapture AFTER releasing WIDGETS_HOST borrow (it can synchronously send WM_CAPTURECHANGED).
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            // IMPORTANT: Process drag completion & clicks BEFORE ReleaseCapture(), because
            // ReleaseCapture() synchronously dispatches WM_CAPTURECHANGED.
            let mut was_dragging = false;
            let modal = WIDGETS_HOST.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else {
                    return DeferredModal::None;
                };
                let Some(host) = g.as_mut() else {
                    return DeferredModal::None;
                };
                let mut result = DeferredModal::None;
                if let Some(lw) = host.live.get_mut(&raw) {
                    let widget_id = lw.id;
                    if lw.dragging {
                        was_dragging = true;
                        let moved = lw.drag_moved;
                        lw.dragging = false;
                        lw.drag_moved = false;
                        if moved {
                            if let Some(ref mut ov) = host.guide_overlay {
                                ov.hide_and_release();
                            }
                            let center = POINT {
                                x: lw.x_px + lw.w_px / 2,
                                y: lw.y_px + lw.h_px / 2,
                            };
                            let mon = monitor_from_point(center);
                            let mon_idx = monitor_index_for_bounds(&mon);
                            let snapped_x = lw.x_px.clamp(
                                mon.work_rect.left,
                                (mon.work_rect.right - lw.w_px).max(mon.work_rect.left),
                            );
                            let snapped_y = lw.y_px.clamp(
                                mon.work_rect.top,
                                (mon.work_rect.bottom - lw.h_px).max(mon.work_rect.top),
                            );
                            lw.x_px = snapped_x;
                            lw.y_px = snapped_y;
                            let final_x_dip =
                                (snapped_x - mon.work_rect.left) as f32 * 96.0 / mon.dpi;
                            let final_y_dip =
                                (snapped_y - mon.work_rect.top) as f32 * 96.0 / mon.dpi;
                            let rad = host
                                .config
                                .widgets
                                .items
                                .iter()
                                .find(|w| w.id == widget_id)
                                .map(|w| w.size.corner_radius_for(host.tokens.radii.scale))
                                .unwrap_or(22.0);
                            if !lw.pin_live() {
                                lw.show_window(rad, host.tokens.effects.blur_enabled);
                            }
                            if let Some(inst) = host.widget_instance_mut(widget_id) {
                                inst.monitor_index = mon_idx;
                                inst.x_dip = final_x_dip;
                                inst.y_dip = final_y_dip;
                            }
                            if let Some(inst) = host.widget_instance(widget_id).cloned() {
                                if inst.kind == WidgetKind::PinnedWindow {
                                    let visible = host.is_visible();
                                    let opacity = host.config.widgets.opacity;
                                    if let Some(lw_m) = host.live.get_mut(&raw) {
                                        lw_m.sync_pinned_thumb(&inst, rad, opacity, visible);
                                    }
                                }
                            }
                            host.emit_config_changed(false);
                        } else if let Some(inst) = host.widget_instance(widget_id) {
                            match inst.active_stack_kind() {
                                WidgetKind::Notes => {
                                    result = DeferredModal::NoteEditor { widget_id };
                                }
                                WidgetKind::Photos if inst.photo_path.trim().is_empty() => {
                                    result = DeferredModal::PhotoPicker { widget_id };
                                }
                                _ => {}
                            }
                        }
                        host.render_widget_by_hwnd(raw);
                    } else if let Some(pressed) = lw.pressed_action.take() {
                        let x = x_px as f32 * 96.0 / lw.dpi;
                        let y = y_px as f32 * 96.0 / lw.dpi;
                        let hit_now = host
                            .config
                            .widgets
                            .items
                            .iter()
                            .find(|w| w.id == widget_id)
                            .and_then(|i| hit_test_live_widget(i, lw, x, y, true));
                        if hit_now == Some(pressed) {
                            result = host.handle_widget_action(raw, pressed);
                        }
                    } else if lw.locked_click_body {
                        lw.locked_click_body = false;
                        if let Some(inst) = host.widget_instance(widget_id) {
                            match inst.active_stack_kind() {
                                WidgetKind::Notes => {
                                    result = DeferredModal::NoteEditor { widget_id };
                                }
                                WidgetKind::Photos if inst.photo_path.trim().is_empty() => {
                                    result = DeferredModal::PhotoPicker { widget_id };
                                }
                                _ => {}
                            }
                        }
                    }
                }
                result
            });
            if was_dragging {
                let _ = ReleaseCapture();
            }
            execute_deferred_modal(modal);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let mut cur = POINT::default();
            let _ = GetCursorPos(&mut cur);
            let modal = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let host = g.as_ref()?;
                    let lw = host.live.get(&raw)?;
                    Some(DeferredModal::ContextMenu {
                        widget_id: lw.id,
                        screen_x: cur.x,
                        screen_y: cur.y,
                    })
                })
            });
            if let Some(m) = modal {
                execute_deferred_modal(m);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        let wid = host.live.get(&raw).map(|lw| lw.id);
                        if let Some(wid) = wid {
                            let mut changed = false;
                            if let Some(inst) = host.widget_instance_mut(wid) {
                                if inst.kind == WidgetKind::Stack && inst.stack_items.len() > 1 {
                                    let len = inst.stack_items.len();
                                    inst.stack_index = if delta < 0 {
                                        (inst.stack_index + 1) % len
                                    } else {
                                        (inst.stack_index + len - 1) % len
                                    };
                                    changed = true;
                                }
                            }
                            if changed {
                                host.sync_timers();
                                let _ = SetTimer(host.coord_hwnd, TIMER_STACK_SAVE_ID, 600, None);
                                host.render_widget_by_hwnd(raw);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        if let Some(ref mut ov) = host.guide_overlay {
                            ov.hide_and_release();
                        }
                        let mut saved_pos = None;
                        if let Some(lw) = host.live.get_mut(&raw) {
                            let was_drag = lw.dragging;
                            let moved = lw.drag_moved;
                            lw.dragging = false;
                            lw.drag_moved = false;
                            if was_drag && moved {
                                let center = POINT {
                                    x: lw.x_px + lw.w_px / 2,
                                    y: lw.y_px + lw.h_px / 2,
                                };
                                let mon = monitor_from_point(center);
                                let mon_idx = monitor_index_for_bounds(&mon);
                                saved_pos = Some((
                                    lw.id,
                                    mon_idx,
                                    (lw.x_px - mon.work_rect.left) as f32 * 96.0 / mon.dpi,
                                    (lw.y_px - mon.work_rect.top) as f32 * 96.0 / mon.dpi,
                                ));
                            }
                            if was_drag {
                                host.render_widget_by_hwnd(raw);
                            }
                        }
                        if let Some((wid, mon_idx, fx, fy)) = saved_pos {
                            if let Some(inst) = host.widget_instance_mut(wid) {
                                inst.monitor_index = mon_idx;
                                inst.x_dip = fx;
                                inst.y_dip = fy;
                            }
                            host.emit_config_changed(false);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Manages all native macOS 27 Liquid Glass desktop widgets on the STA UI thread.
pub struct WidgetsController {
    coord_hwnd: HWND,
}

impl WidgetsController {
    pub fn create(
        config: AppConfig,
        callback: Box<dyn FnMut(WidgetsAction)>,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None)?;
            COORD_CLASS_REG.with(|reg| {
                if let Ok(mut r) = reg.try_borrow_mut() {
                    if !*r {
                        let wc = WNDCLASSEXW {
                            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                            lpfnWndProc: Some(coord_wnd_proc),
                            hInstance: hinst.into(),
                            lpszClassName: w!("GlassShellWidgetsCoord"),
                            ..Default::default()
                        };
                        if RegisterClassExW(&wc) != 0 {
                            *r = true;
                        }
                    }
                }
            });

            let coord_hwnd = CreateWindowExW(
                Default::default(),
                w!("GlassShellWidgetsCoord"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                HMENU::default(),
                hinst,
                None,
            )?;

            let power_notify = PowerSettingNotifyGuard::register_energy_saver(coord_hwnd);
            let energy_saver_active = if config.battery.reduce_effects_on_battery_saver {
                is_energy_saver_effective()
            } else {
                false
            };
            let eff_blur = config.effective_blur(energy_saver_active);
            let tokens = DesignTokens::from_theme_with_system(
                &config.theme,
                &config.animations,
                config.theme.dark_mode,
                false,
                !eff_blur,
            );
            let lang = resolve_lang(&config);
            let desktop_host = discover_desktop_host();
            let mut host = WidgetsHost {
                coord_hwnd,
                _power_notify: power_notify,
                desktop_host,
                energy_saver_active,
                config,
                tokens,
                lang,
                fullscreen_hidden: false,
                pause_all_occluded: false,
                occluded_monitors: HashSet::new(),
                occluded_hmonitors: HashSet::new(),
                live: HashMap::new(),
                guide_overlay: None,
                now: LocalDateTime::now(),
                battery: query_battery_snapshot(),
                cached_media: None,
                weather_map: HashMap::new(),
                last_weather_fetch: HashMap::new(),
                weather_fetching: false,
                fast_timer_active: false,
                clock_sec_timer_active: false,
                slow_timer_active: false,
                callback,
            };
            WIDGETS_ALIVE.store(true, Ordering::SeqCst);
            host.reconcile_windows();
            WIDGETS_HOST.with(|c| *c.borrow_mut() = Some(host));
            Ok(Self { coord_hwnd })
        }
    }

    pub fn apply_config(&self, config: AppConfig) {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    let weather_changed = host.config.topbar.weather.city_name
                        != config.topbar.weather.city_name
                        || host.config.topbar.weather.use_fahrenheit
                            != config.topbar.weather.use_fahrenheit
                        || host.config.topbar.weather.saved_cities
                            != config.topbar.weather.saved_cities;
                    host.energy_saver_active = if config.battery.reduce_effects_on_battery_saver {
                        is_energy_saver_effective()
                    } else {
                        false
                    };
                    let eff_blur = config.effective_blur(host.energy_saver_active);
                    host.tokens = DesignTokens::from_theme_with_system(
                        &config.theme,
                        &config.animations,
                        config.theme.dark_mode,
                        false,
                        !eff_blur,
                    );
                    host.lang = resolve_lang(&config);
                    host.config = config;
                    host.reconcile_windows();
                    if weather_changed {
                        host.trigger_weather_fetch(false);
                    }
                }
            }
        });
    }

    pub fn set_fullscreen_hidden(&self, hidden: bool) {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    if host.fullscreen_hidden != hidden {
                        host.fullscreen_hidden = hidden;
                        host.reconcile_windows();
                    }
                }
            }
        });
    }

    /// Updates per-monitor occlusion state from `PerMonitorOcclusionEngine`, hiding only widgets
    /// on occluded monitors while keeping widgets on visible monitors alive.
    pub fn set_occlusion_state(
        &self,
        paused_monitors: &HashSet<String>,
        paused_hmonitors: &HashSet<isize>,
        pause_all: bool,
    ) {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    let changed = host.pause_all_occluded != pause_all
                        || host.occluded_monitors != *paused_monitors
                        || host.occluded_hmonitors != *paused_hmonitors;
                    if changed {
                        host.pause_all_occluded = pause_all;
                        host.occluded_monitors = paused_monitors.clone();
                        host.occluded_hmonitors = paused_hmonitors.clone();
                        host.reconcile_windows();
                    }
                }
            }
        });
    }

    pub fn open_gallery(&self) {
        open_widget_gallery_modal();
    }

    pub fn refresh_notifications(&self) {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    let targets: Vec<isize> = host
                        .live
                        .iter()
                        .filter(|(_, lw)| {
                            host.config.widgets.items.iter().any(|w| {
                                w.id == lw.id
                                    && (w.kind == WidgetKind::Notifications
                                        || (w.kind == WidgetKind::Stack
                                            && w.stack_items.contains(&WidgetKind::Notifications)))
                            })
                        })
                        .map(|(&raw, _)| raw)
                        .collect();
                    for raw in targets {
                        host.render_widget_by_hwnd(raw);
                    }
                }
            }
        });
    }
}

impl Drop for WidgetsController {
    fn drop(&mut self) {
        WIDGETS_ALIVE.store(false, Ordering::SeqCst);
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(mut host) = g.take() {
                    host.destroy_all_windows();
                }
            }
        });
        if let Ok(mut pw) = PENDING_WEATHER_BATCH.lock() {
            pw.clear();
        }
        if let Ok(mut pm) = PENDING_WIDGET_MEDIA.lock() {
            *pm = None;
        }
        unsafe {
            if IsWindow(self.coord_hwnd).as_bool() {
                let _ = DestroyWindow(self.coord_hwnd);
            }
        }
    }
}

pub fn shutdown_widgets_caches() {
    clear_widget_font_cache();
    if let Ok(mut pw) = PENDING_WEATHER_BATCH.lock() {
        pw.clear();
    }
    if let Ok(mut pm) = PENDING_WIDGET_MEDIA.lock() {
        *pm = None;
    }
}
