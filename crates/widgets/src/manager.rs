mod lifecycle;
mod media;
mod modal;
mod suspend;
mod weather;
mod wndproc;

use crate::clock_store;
use crate::gallery::{show_widget_gallery_ex, widget_size_label};
use crate::grid_overlay::{
    compute_smart_snap, hide_edit_mode_toolbar, is_edit_toolbar_open, query_live_dock_rect_px,
    show_edit_mode_toolbar, update_edit_mode_toolbar, EditToolbarAction, SnapResult,
    WidgetGuideOverlay, WidgetRectDip,
};
use crate::note_editor::show_note_editor;
use crate::pinned_thumb::{PinnedLiveStatus, PinnedThumbHost};
use crate::renderer::{
    clear_widget_font_cache, render_media_frame, render_widget, CardLayer, MediaLayers,
    WidgetRenderContext,
};
use crate::settings_modal::{show_widget_settings_modal_live, WidgetSettingsFollowUp};
use crate::state::{
    collect_notification_items, collect_sibling_images, decode_image_bounded, edit_remove_rect,
    edit_resize_rect, format_timer_hms, hit_test_widget_ex, media_card_layout,
    pin_center_pick_rect, query_battery_snapshot, rect_contains, shift_year_month,
    widget_lyrics_rect, CalcRuntimeState, CalendarGrid, ClockRuntimeState, WidgetHitAction,
    CALC_KEYS,
};
use crate::timer_input::show_custom_timer_dialog;
use glass_core::{
    can_merge_into_stack, toggle_note_checklist_line, AppConfig, ClockWidgetMode, Spring, UiLang,
    WeatherConfig, WidgetCapacityStatus, WidgetInstance, WidgetKind, WidgetSize, WidgetsConfig,
};
use glass_gfx::{
    dpi_from_wm_dpichanged, has_native_blur, monitor_from_point, show_glass_popover_themed_rtl,
    DesignTokens, GfxSurface, GlassBackdropWindow, IconBitmap, MonitorBounds, PopoverAnchor,
    PopoverEntry, RoundedBlurBackdrop,
};
use glass_win_shell::{
    attach_desktop_popup_owner_1x1, audio_viz_frame, audio_viz_hibernate_if_unused,
    audio_viz_is_quiet, audio_viz_set_client, control_media_session_async, copy_text_to_clipboard,
    detach_desktop_popup_owner, detect_os_lang, discover_desktop_host, enumerate_app_windows,
    enumerate_monitors, fetch_weather_forecast, focus_media_source_window, get_cached_weather,
    is_energy_saver_effective, lyrics_for, monitor_device_name_for_hmonitor, open_battery_settings,
    open_windows_notification_center, parse_energy_saver_broadcast, pick_image_path,
    request_clear_all_bridged_notifications, request_dismiss_bridged_notification,
    restore_and_focus_window, sample_viz_bars, seek_media_session, should_strip_external_hide,
    store_cached_weather, BatteryDetails, DesktopHostInfo, LocalDateTime, LyricsState,
    MediaControlCmd, MediaSessionItem, MediaTrackInfo, PowerSettingNotifyGuard, WeatherSnapshot,
    VIZ_CLIENT_WIDGET,
};
use modal::{execute_deferred_modal, open_widget_gallery_modal};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowRect, IsWindow,
    IsWindowVisible, KillTimer, LoadCursorW, PostMessageW, RegisterClassExW,
    RegisterWindowMessageW, SetCursor, SetTimer, SetWindowPos, SetWindowTextW, ShowWindow, HMENU,
    HTCLIENT, HWND_BOTTOM, HWND_MESSAGE, HWND_TOPMOST, IDC_ARROW, IDC_SIZEALL, IDC_SIZENWSE,
    MA_NOACTIVATE, SET_WINDOW_POS_FLAGS, SPI_SETDESKWALLPAPER, SWP_FRAMECHANGED, SWP_HIDEWINDOW,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE,
    WINDOWPOS, WM_APP, WM_CAPTURECHANGED, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_POWERBROADCAST, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SETTINGCHANGE, WM_TIMER, WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
};
use wndproc::{coord_wnd_proc, widget_wnd_proc};

const WM_APP_WIDGET_WEATHER_READY: u32 = WM_APP + 131;
const WM_APP_WIDGETS_MEDIA: u32 = WM_APP + 772;
const TIMER_FAST_TICK_ID: usize = 701;
const TIMER_SLOW_TICK_ID: usize = 702;
const TIMER_CLOCK_SEC_ID: usize = 703;
const TIMER_CALC_COPIED_ID: usize = 704;
const TIMER_STACK_SAVE_ID: usize = 705;
const TIMER_MEDIA_VIZ_ID: usize = 706;
const TIMER_MEDIA_REFRESH_ID: usize = 707;
/// Moves the progress bar of a playing track once a second.
const TIMER_MEDIA_TICK_ID: usize = 708;
/// One shot, at the next lyric line or word of a media card.
const TIMER_MEDIA_LYRIC_ID: usize = 709;
/// One shot, at the next local midnight, while a calendar is on screen.
const TIMER_DAY_ID: usize = 710;
const MEDIA_VIZ_REST_BAR: f32 = 0.14;

// Context menu command IDs
const CMD_SIZE_BASE: usize = 100;
const CMD_WIDGET_SETTINGS: usize = 200;
const CMD_PHOTO_NEXT: usize = 221;
const CMD_PIN_PICK: usize = 260;
const CMD_PIN_TOPMOST: usize = 261;
const CMD_REMOVE_WIDGET: usize = 303;
const CMD_EDIT_LAYOUT: usize = 304;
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

/// Where a dragged widget will land, in DIP relative to the monitor's work area.
#[derive(Clone, Copy)]
struct DropSlot {
    x: f32,
    y: f32,
    /// Dropping here joins this widget in a Smart Stack.
    merge: Option<u64>,
}

struct LiveWidget {
    id: u64,
    hwnd: HWND,
    /// Declared BEFORE `surface` so D2D bitmap resources drop while the device context is still alive.
    photo_bitmap: Option<IconBitmap>,
    /// Declared BEFORE `surface` so cached Media album art drops before the D2D context.
    media_art_bitmap: Option<IconBitmap>,
    /// The still part of a playing media card, declared BEFORE `surface` as well.
    media_layers: Option<MediaLayers>,
    surface: GfxSurface,
    backdrop: WidgetBackdrop,
    backdrop_sigma: f32,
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
    /// Drag on the progress bar of a media card: where it would seek to, `0..=1`.
    seek_drag: Option<f32>,
    cal_selected: Option<u32>,
    /// Notification cards cleared here, and the row opened to its full text.
    notif_hidden: Vec<String>,
    notif_open: Option<u8>,
    dragging: bool,
    drag_start_cursor: POINT,
    drag_start_win: POINT,
    drag_moved: bool,
    drop_slot: Option<DropSlot>,
    /// Corner drag in progress: the size it would leave the widget at.
    resizing: Option<WidgetSize>,
    /// Window position in px on its way to the settled place.
    glide: Option<(Spring, Spring)>,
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
    last_rgn_key: (i32, i32, i32),
}

impl LiveWidget {
    /// Applies a cached rounded `HRGN` with `+2px` pad so transparent corner pixels never
    /// eat desktop icon clicks. Calls `DeleteObject` strictly when `SetWindowRgn == 0`.
    fn sync_rounded_rgn(&mut self, radius_dip: f32) {
        let rad_px = (radius_dip * self.dpi / 96.0).round().max(0.0) as i32;
        let key = (self.w_px, self.h_px, rad_px);
        if key == self.last_rgn_key || self.w_px <= 4 || self.h_px <= 4 {
            return;
        }
        self.last_rgn_key = key;
        let diam =
            glass_gfx::compute_flush_window_aa_rgn_diam(self.w_px, self.h_px, rad_px, self.dpi);
        // SAFETY: `self.hwnd` is an owned live widget window; Windows takes ownership of `rgn`
        // whenever `SetWindowRgn` returns non-zero, so we only delete it when it returns `0`.
        unsafe {
            let rgn = CreateRoundRectRgn(0, 0, self.w_px + 3, self.h_px + 3, diam, diam);
            if !rgn.0.is_null() && SetWindowRgn(self.hwnd, rgn, false) == 0 {
                let _ = DeleteObject(rgn);
            }
        }
    }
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
        if !blur_enabled {
            if !matches!(self.backdrop, WidgetBackdrop::None) {
                self.backdrop = WidgetBackdrop::None;
                self.backdrop_sigma = 0.0;
            }
            return;
        }
        let need_rebuild_sigma = matches!(self.backdrop, WidgetBackdrop::Win11(_))
            && (self.backdrop_sigma - blur_sigma).abs() > 0.25;
        if matches!(self.backdrop, WidgetBackdrop::None) || need_rebuild_sigma {
            self.backdrop = if has_native_blur() {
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
            self.backdrop_sigma = if matches!(self.backdrop, WidgetBackdrop::None) {
                0.0
            } else {
                blur_sigma
            };
        }
        match &mut self.backdrop {
            WidgetBackdrop::Win11(rb) => rb.set_dark(dark),
            WidgetBackdrop::Win10(bd) => bd.set_blur_enabled(true, dark),
            WidgetBackdrop::None => {}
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
        desktop_host: Option<&glass_win_shell::DesktopHostInfo>,
        radius_dip: f32,
        widget_opacity: f32,
        visible: bool,
    ) {
        if inst.kind != WidgetKind::PinnedWindow {
            self.pin_status = PinnedLiveStatus::Unconfigured;
            self.topmost = false;
            return;
        }
        let prev_live = self.pin_live();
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
                    desktop_host,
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
        if prev_live != self.pin_live() {
            self.sync_backdrop(radius_dip, visible);
        }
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

    /// Moves the window with everything attached to it, without a repaint.
    fn move_to(&mut self, nx: i32, ny: i32, radius_dip: f32, blur_enabled: bool) {
        if (self.x_px, self.y_px) == (nx, ny) {
            return;
        }
        (self.x_px, self.y_px) = (nx, ny);
        let z_after = self.z_after();
        let rad_px = (radius_dip * self.dpi / 96.0).round() as i32;
        let flags = SWP_NOSIZE | SWP_NOACTIVATE;
        if let Err(e) = unsafe { SetWindowPos(self.hwnd, z_after, nx, ny, 0, 0, flags) } {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Warn,
                "widgets",
                &format!("move failed: {e}"),
            );
        }
        if let Some(ref mut p) = self.pinned_thumb {
            p.reposition_only(
                self.hwnd,
                nx,
                ny,
                self.w_px,
                self.h_px,
                rad_px,
                self.topmost,
            );
        }
        if let WidgetBackdrop::Win10(ref bd) = self.backdrop {
            if !self.pin_live() {
                bd.sync_pair_rounded(
                    self.hwnd,
                    z_after,
                    nx,
                    ny,
                    self.w_px,
                    self.h_px,
                    rad_px,
                    SWP_NOACTIVATE,
                    blur_enabled,
                );
            }
        }
    }

    fn show_window(&mut self, radius_dip: f32, blur_enabled: bool) {
        self.sync_rounded_rgn(radius_dip);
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
    /// The opposite appearance, for widgets whose wallpaper patch calls for it.
    flipped_tokens: DesignTokens,
    /// Desktop picture thumbnail (`w, h, BGRA`) the widgets are judged against.
    wallpaper: Option<(u32, u32, Vec<u8>)>,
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
    cached_media_art_key: String,
    /// The picture on screen is not the one of `cached_media_art_key` yet.
    media_art_pending: bool,
    cached_media_art_bgra: Option<(u32, u32, Vec<u8>)>,
    cached_media_accent: Option<D2D1_COLOR_F>,
    power_paused: bool,
    /// Hard shell suspension (Xbox Full Screen Experience).
    shell_suspended: bool,
    media_viz_client_on: bool,
    media_viz_timer_on: bool,
    media_tick_on: bool,
    lyric_timer_on: bool,
    media_viz_bars: [f32; 24],
    media_viz_phase: f32,
    media_viz_pulse: f32,
    media_viz_last_tick: Instant,
    weather_map: HashMap<WeatherKey, WeatherSnapshot>,
    last_weather_fetch: HashMap<WeatherKey, Instant>,
    weather_fetching: bool,
    /// Failed cities: when to try again and how many tries failed in a row.
    weather_retry: HashMap<WeatherKey, (Instant, u32)>,
    saved_clocks: clock_store::SavedClocks,
    fast_timer_ms: u32,
    clock_sec_timer_active: bool,
    slow_timer_active: bool,
    day_timer_on: bool,
    last_emitted_timer_snapshot: Option<WidgetTimerSnapshot>,
    glide_last_tick: Instant,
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
    EnterEditMode,
    OpenBatterySettings,
    OpenNotificationCenter,
    FocusMediaApp {
        source: String,
        title: String,
    },
}

static PENDING_WEATHER_BATCH: Mutex<Vec<(WeatherKey, Option<WeatherSnapshot>)>> =
    Mutex::new(Vec::new());

/// Pause before trying a city again after `failures` failed requests in a row:
/// 30 s, doubling up to 15 min.
fn weather_retry_delay(failures: u32) -> Duration {
    let secs = 30u64 << failures.saturating_sub(1).min(5);
    Duration::from_secs(secs.min(900))
}
static PENDING_WIDGET_MEDIA: Mutex<Option<Option<MediaSessionItem>>> = Mutex::new(None);
static WIDGET_COVER: glass_win_shell::CoverRequest = glass_win_shell::CoverRequest::new();
static WIDGETS_ALIVE: AtomicBool = AtomicBool::new(false);

fn build_widget_tokens(cfg: &AppConfig, energy_saver_active: bool) -> DesignTokens {
    let eff_blur = cfg.effective_blur(energy_saver_active);
    let os_reduced = glass_gfx::global_motion().reduced_motion;
    DesignTokens::from_theme_with_system(
        &cfg.theme,
        &cfg.animations,
        cfg.theme.dark_mode,
        os_reduced,
        !eff_blur,
    )
}

fn build_flipped_tokens(cfg: &AppConfig, energy_saver_active: bool) -> DesignTokens {
    let mut cfg = cfg.clone();
    let dark = !cfg.theme.dark_mode;
    cfg.theme.dark_mode = dark;
    cfg.theme.mode = Some(if dark {
        glass_core::ThemeMode::Dark
    } else {
        glass_core::ThemeMode::Light
    });
    build_widget_tokens(&cfg, energy_saver_active)
}

fn media_art_key(track: &MediaTrackInfo) -> String {
    if !track.has_track() {
        return String::new();
    }
    track.cover_key()
}

/// Extracts a restrained dominant cover accent using a 12-bin HSV histogram,
/// ignoring near-black, near-white, desaturated, and transparent pixels.
fn extract_media_accent(w: u32, h: u32, bgra: &[u8]) -> Option<D2D1_COLOR_F> {
    let px_count = (w as usize).checked_mul(h as usize)?;
    if px_count == 0 || bgra.len() < px_count.checked_mul(4)? {
        return None;
    }
    let stride = (px_count / 512).max(1);
    let mut weight_sum = [0.0_f32; 12];
    let mut r_sum = [0.0_f32; 12];
    let mut g_sum = [0.0_f32; 12];
    let mut b_sum = [0.0_f32; 12];

    for idx in (0..px_count).step_by(stride) {
        let off = idx * 4;
        let a = bgra[off + 3] as f32 / 255.0;
        if a < 0.5 {
            continue;
        }
        // Un-premultiply BGRA8 safely
        let b = (bgra[off] as f32 / 255.0 / a).clamp(0.0, 1.0);
        let g = (bgra[off + 1] as f32 / 255.0 / a).clamp(0.0, 1.0);
        let r = (bgra[off + 2] as f32 / 255.0 / a).clamp(0.0, 1.0);
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let delta = max_c - min_c;
        if max_c < 0.16 || max_c > 0.96 || delta < 0.10 {
            continue;
        }
        let sat = delta / max_c;
        if sat < 0.22 {
            continue;
        }
        let hue = if (max_c - r).abs() < 1e-4 {
            ((g - b) / delta).rem_euclid(6.0)
        } else if (max_c - g).abs() < 1e-4 {
            ((b - r) / delta) + 2.0
        } else {
            ((r - g) / delta) + 4.0
        };
        let bin = ((hue * 2.0).floor() as usize).min(11);
        let weight = sat * (0.4 + 0.6 * (1.0 - (max_c - 0.62).abs()));
        weight_sum[bin] += weight;
        r_sum[bin] += r * weight;
        g_sum[bin] += g * weight;
        b_sum[bin] += b * weight;
    }

    let (best_bin, &best_w) = weight_sum
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))?;
    if best_w <= 0.5 {
        return None;
    }
    let mut r = r_sum[best_bin] / best_w;
    let mut g = g_sum[best_bin] / best_w;
    let mut b = b_sum[best_bin] / best_w;
    // Clamp saturation & value gently so text contrast & liquid-glass restraint remain crisp
    let avg = (r + g + b) / 3.0;
    let sat_scale = 0.84_f32;
    r = (avg + (r - avg) * sat_scale).clamp(0.18, 0.95);
    g = (avg + (g - avg) * sat_scale).clamp(0.18, 0.95);
    b = (avg + (b - avg) * sat_scale).clamp(0.18, 0.95);
    let peak = r.max(g).max(b);
    if peak < 0.58 {
        let boost = 0.58 / peak.max(0.01);
        r = (r * boost).clamp(0.0, 0.95);
        g = (g * boost).clamp(0.0, 0.95);
        b = (b * boost).clamp(0.0, 0.95);
    }
    Some(D2D1_COLOR_F { r, g, b, a: 1.0 })
}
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

fn widgets_shell_suspended() -> bool {
    WIDGETS_HOST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|h| h.shell_suspended))
            .unwrap_or(false)
    })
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

/// Where on the progress bar of a media card `x` points, `0..=1`.
fn seek_fraction(size: WidgetSize, w: f32, h: f32, x: f32) -> f32 {
    let track = media_card_layout(size, w, h).track;
    ((x - track.left) / (track.right - track.left).max(1.0)).clamp(0.0, 1.0)
}

fn hit_test_live_widget(
    inst: &WidgetInstance,
    lw: &LiveWidget,
    x: f32,
    y: f32,
    hovered: bool,
    lyrics: bool,
) -> Option<WidgetHitAction> {
    if is_edit_toolbar_open() {
        // While editing, the content rests: grab anywhere to move, "−" to remove, corner to resize.
        return if rect_contains(edit_remove_rect(), x, y) {
            Some(WidgetHitAction::EditRemove)
        } else if inst.kind.supported_sizes().len() > 1
            && rect_contains(edit_resize_rect(lw.w_dip, lw.h_dip), x, y)
        {
            Some(WidgetHitAction::ResizeNext)
        } else {
            None
        };
    }
    if inst.kind == WidgetKind::PinnedWindow
        && !lw.pin_live()
        && rect_contains(pin_center_pick_rect(lw.w_dip, lw.h_dip), x, y)
    {
        return Some(WidgetHitAction::PinPickWindow);
    }
    if hovered
        && lyrics
        && inst.has_lyrics_view()
        && rect_contains(widget_lyrics_rect(inst, lw.w_dip), x, y)
    {
        return Some(WidgetHitAction::MediaLyrics);
    }
    hit_test_widget_ex(inst, lw.w_dip, lw.h_dip, x, y, hovered)
}

impl WidgetsHost {
    /// "Lock positions" guards against accidental drags; Edit Mode is a deliberate act.
    fn is_locked(&self) -> bool {
        self.config.widgets.locked && !is_edit_toolbar_open()
    }

    /// Moves the saved place of a widget to the closest one that is on screen and free.
    fn settle_widget(&mut self, id: u64) {
        let Some(inst) = self.widget_instance(id).cloned() else {
            return;
        };
        // Its monitor is unplugged: keep the saved place for when the monitor returns.
        if inst.monitor_index >= enumerate_monitors().len() {
            return;
        }
        let (x_px, y_px, w_px, h_px, dpi) = resolve_widget_rect_px(&inst, 96.0);
        let mon = monitor_from_point(POINT {
            x: x_px + w_px / 2,
            y: y_px + h_px / 2,
        });
        let to_dip = |px: i32| px as f32 * 96.0 / dpi;
        let (x, y) = (
            to_dip(x_px - mon.work_rect.left),
            to_dip(y_px - mon.work_rect.top),
        );
        let spot = self.config.widgets.nearest_free_spot(
            id,
            x,
            y,
            to_dip(mon.work_rect.right - mon.work_rect.left),
            to_dip(mon.work_rect.bottom - mon.work_rect.top),
        );
        // A full desktop has no free place: overlapping beats refusing the drop.
        let (x, y) = spot.unwrap_or((x, y));
        if let Some(inst) = self.widget_instance_mut(id) {
            inst.x_dip = x;
            inst.y_dip = y;
        }
    }

    /// Lets the window spring from where it is to its saved place (at once with Reduced Motion).
    fn start_glide(&mut self, raw: isize) {
        let m = self.tokens.motion;
        if !m.enabled {
            return;
        }
        if let Some(lw) = self.live.get_mut(&raw) {
            lw.glide = Some((
                Spring::new(lw.x_px as f32, m.snappy_preset(true)),
                Spring::new(lw.y_px as f32, m.snappy_preset(true)),
            ));
        }
        self.glide_last_tick = Instant::now();
    }

    fn set_widget_size(&mut self, id: u64, size: WidgetSize) {
        if let Some(inst) = self.widget_instance_mut(id) {
            inst.size = size;
        }
        self.settle_widget(id);
        if let Some(raw) = self.find_hwnd_by_id(id) {
            self.start_glide(raw);
        }
        self.reconcile_windows();
        self.emit_config_changed(false);
    }

    /// Ends a drag (released, or capture lost): joins a stack or settles into the shown slot.
    fn finish_drag(&mut self, raw: isize) {
        if let Some(ref mut ov) = self.guide_overlay {
            ov.hide_and_release();
        }
        let Some(lw) = self.live.get_mut(&raw) else {
            return;
        };
        let id = lw.id;
        let slot = lw.drop_slot.take();
        let mon = monitor_from_point(POINT {
            x: lw.x_px + lw.w_px / 2,
            y: lw.y_px + lw.h_px / 2,
        });
        let to_dip = |px: i32| px as f32 * 96.0 / mon.dpi.max(96.0);
        let slot = slot.unwrap_or(DropSlot {
            x: to_dip(lw.x_px - mon.work_rect.left),
            y: to_dip(lw.y_px - mon.work_rect.top),
            merge: None,
        });
        let mon_idx = monitor_index_for_bounds(&mon);
        if let Some(inst) = self.widget_instance_mut(id) {
            inst.monitor_index = mon_idx;
            inst.x_dip = slot.x;
            inst.y_dip = slot.y;
        }
        let merged = slot
            .merge
            .and_then(|target| self.config.widgets.merge_widgets_into_stack(id, target));
        if merged.is_none() {
            self.settle_widget(id);
            self.start_glide(raw);
        }
        self.reconcile_windows();
        self.emit_config_changed(false);
    }

    /// One frame of every settling widget. Returns whether any is still moving.
    fn step_glides(&mut self) -> bool {
        let now = Instant::now();
        let dt = (now - self.glide_last_tick).as_secs_f32().min(1.0 / 30.0);
        self.glide_last_tick = now;
        let motion = self.tokens.motion;
        let blur_enabled = self.tokens.effects.blur_enabled;
        let radii_scale = self.tokens.radii.scale;
        let mut moving = false;
        for lw in self.live.values_mut() {
            let Some((mut sx, mut sy)) = lw.glide.take() else {
                continue;
            };
            let busy_x = motion.step_spring(&mut sx, dt);
            let busy_y = motion.step_spring(&mut sy, dt);
            let (nx, ny) = (sx.value.round() as i32, sy.value.round() as i32);
            if busy_x || busy_y {
                lw.glide = Some((sx, sy));
                moving = true;
            }
            let radius = self
                .config
                .widgets
                .items
                .iter()
                .find(|w| w.id == lw.id)
                .map(|w| w.size.corner_radius_for(radii_scale))
                .unwrap_or(glass_core::R_WIDGET);
            lw.move_to(nx, ny, radius, blur_enabled);
        }
        moving
    }

    fn is_visible(&self) -> bool {
        suspend::widget_shell_visible(
            self.config.widgets.enabled,
            self.config.widgets.hide_in_fullscreen,
            self.fullscreen_hidden,
            self.pause_all_occluded,
            self.shell_suspended,
        )
    }

    fn is_widget_visible_on(&self, hmonitor: isize, monitor_device: &str, topmost: bool) -> bool {
        if !self.config.widgets.enabled || self.shell_suspended {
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

    /// The clock widget the Island speaks for: a finished or running one before a paused one,
    /// the oldest among equals so the choice does not jump between widgets.
    fn island_timer_widget(&self) -> Option<isize> {
        self.live
            .iter()
            .filter_map(|(&raw, lw)| {
                let c = &lw.clock_state;
                let paused_timer = c.timer_remaining_ms < u64::from(c.timer_total_secs) * 1000;
                let rank = if c.timer_finished {
                    0
                } else if c.has_background_activity() {
                    1
                } else if paused_timer || c.sw_elapsed_ms > 0 {
                    2
                } else {
                    return None;
                };
                Some(((rank, lw.id), raw))
            })
            .min()
            .map(|(_, raw)| raw)
    }

    /// Whether the Island shows this widget's stopwatch rather than its countdown.
    fn shows_stopwatch(&self, lw: &LiveWidget) -> bool {
        let c = &lw.clock_state;
        if c.timer_finished || c.timer_running {
            return false;
        }
        if c.sw_running {
            return true;
        }
        let prefers = self
            .config
            .widgets
            .items
            .iter()
            .any(|w| w.id == lw.id && w.clock_mode == ClockWidgetMode::Stopwatch);
        let paused_timer = c.timer_remaining_ms < u64::from(c.timer_total_secs) * 1000;
        c.sw_elapsed_ms > 0 && (prefers || !paused_timer)
    }

    fn emit_timer_snapshot(&mut self) {
        self.emit_timer_snapshot_ex(true);
    }

    /// Writes timers and stopwatches down when one was started, stopped or reset. A widget
    /// without a window keeps its entry; a removed widget loses it.
    fn persist_clocks(&mut self) {
        let now = clock_store::now_unix_ms();
        let mut next = self.saved_clocks.clone();
        next.retain(|id, _| self.config.widgets.items.iter().any(|w| w.id == *id));
        for lw in self.live.values() {
            match clock_store::SavedClock::capture(&lw.clock_state, now) {
                Some(saved) => next.insert(lw.id, saved),
                None => next.remove(&lw.id),
            };
        }
        if next != self.saved_clocks {
            self.saved_clocks = next;
            clock_store::save(
                &glass_core::paths::current_paths().config_dir(),
                &self.saved_clocks,
            );
        }
    }

    fn emit_timer_snapshot_ex(&mut self, force: bool) {
        // Forced calls follow a user action.
        if force {
            self.persist_clocks();
        }
        let shown = self
            .island_timer_widget()
            .and_then(|raw| self.live.get(&raw));
        let active_timer = shown.map(|lw| {
            let is_sw = self.shows_stopwatch(lw);
            let display_secs = if is_sw {
                (lw.clock_state.sw_elapsed_ms / 1_000) as u32
            } else {
                lw.clock_state.timer_remaining_ms.div_ceil(1_000) as u32
            };
            WidgetTimerSnapshot {
                is_stopwatch: is_sw,
                running: if is_sw {
                    lw.clock_state.sw_running
                } else {
                    lw.clock_state.timer_running
                },
                finished: !is_sw && lw.clock_state.timer_finished,
                display_secs,
                total_secs: lw.clock_state.timer_total_secs,
            }
        });
        if !force && active_timer == self.last_emitted_timer_snapshot {
            return;
        }
        self.last_emitted_timer_snapshot = active_timer.clone();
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
        if self.shell_suspended {
            self.stop_shell_timers();
            return;
        }
        let base_visible = !self.power_paused && self.is_visible() && !self.live.is_empty();
        // Background timer & stopwatch keep ticking while hidden (e.g. fullscreen app/game) at a
        // relaxed 1s cadence, and suspend cleanly during session lock / display off.
        let needs_fast = !self.power_paused
            && self
                .live
                .values()
                .any(|lw| lw.clock_state.has_background_activity());
        let any_visible_fast = base_visible
            && self.live.values().any(|lw| {
                lw.clock_state.has_background_activity()
                    && self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost)
            });
        // Screen off or locked: nothing to draw, but a countdown still has to ring on time.
        let ring_in_ms = self
            .power_paused
            .then(|| {
                let now = Instant::now();
                self.live
                    .values()
                    .filter(|lw| lw.clock_state.timer_running)
                    .filter_map(|lw| lw.clock_state.timer_deadline)
                    .map(|d| d.saturating_duration_since(now).as_millis())
                    .min()
            })
            .flatten();
        let desired_fast_ms = if let Some(ms) = ring_in_ms {
            u32::try_from(ms).unwrap_or(u32::MAX).clamp(200, 3_600_000)
        } else if !needs_fast {
            0
        } else if any_visible_fast {
            200
        } else {
            1_000
        };
        let needs_clock_sec = base_visible
            && self.live.values().any(|lw| {
                self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost)
                    && self
                        .config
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
        // Strict zero-idle rule: arm 15s slow telemetry timer ONLY when dynamic live widgets
        // (`Clock`, `Weather`, `Battery`, `Media`, `Notifications`, or active `PinnedWindow`)
        // are unoccluded on their monitor. Static `Notes`/`Calculator`/`Photos`/`Calendar` wake 0 timers!
        let needs_slow = base_visible
            && self.live.values().any(|lw| {
                self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost)
                    && self
                        .config
                        .widgets
                        .items
                        .iter()
                        .find(|w| w.id == lw.id)
                        .map(needs_slow_timer_for_widget)
                        .unwrap_or(false)
            });
        let needs_day = base_visible
            && self.live.values().any(|lw| {
                self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost)
                    && self
                        .widget_instance(lw.id)
                        .is_some_and(|w| w.active_stack_kind() == WidgetKind::Calendar)
            });

        unsafe {
            if desired_fast_ms > 0 && self.fast_timer_ms != desired_fast_ms {
                let _ = SetTimer(self.coord_hwnd, TIMER_FAST_TICK_ID, desired_fast_ms, None);
                self.fast_timer_ms = desired_fast_ms;
            } else if desired_fast_ms == 0 && self.fast_timer_ms != 0 {
                let _ = KillTimer(self.coord_hwnd, TIMER_FAST_TICK_ID);
                self.fast_timer_ms = 0;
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
            if needs_day && !self.day_timer_on {
                let wait = ms_to_next_day(&LocalDateTime::now());
                self.day_timer_on = SetTimer(self.coord_hwnd, TIMER_DAY_ID, wait, None) != 0;
                if !self.day_timer_on {
                    glass_core::logging::log_msg(
                        glass_core::LogLevel::Warn,
                        "widgets",
                        "The calendar has no midnight timer",
                    );
                }
            } else if !needs_day && self.day_timer_on {
                let _ = KillTimer(self.coord_hwnd, TIMER_DAY_ID);
                self.day_timer_on = false;
            }
        }
    }

    /// Takes the time once for all widgets and repaints those that show what has changed. Every
    /// timer goes through here, so none of them can hide a new minute or day from the others.
    fn advance_clock(&mut self) {
        let next = LocalDateTime::now();
        let prev = std::mem::replace(&mut self.now, next);
        let stale: Vec<isize> = self
            .live
            .iter()
            .filter(|(_, lw)| {
                self.widget_instance(lw.id)
                    .is_some_and(|w| shows_time_change(w, &prev, &self.now))
            })
            .map(|(&raw, _)| raw)
            .collect();
        for raw in stale {
            self.render_widget_by_hwnd(raw);
        }
    }

    /// Takes one card off a Notifications widget, or all of them.
    fn clear_notifications(&mut self, hwnd_raw: isize, slot: Option<u8>) {
        let Some(id) = self.live.get(&hwnd_raw).map(|lw| lw.id) else {
            return;
        };
        let Some(inst) = self.widget_instance(id).cloned() else {
            return;
        };
        let (coords, _, fahrenheit) = self.resolve_widget_weather_target(&inst);
        let weather = coords.and_then(|(lat, lon)| get_cached_weather(lat, lon, fahrenheit));
        let items = collect_notification_items(
            &inst,
            self.lang,
            &self.battery,
            weather.as_ref(),
            "",
            self.cached_media.as_ref(),
        );
        let Some(lw) = self.live.get_mut(&hwnd_raw) else {
            return;
        };
        let opened = lw.notif_open.take().map(usize::from);
        let shown: Vec<_> = items
            .into_iter()
            .filter(|i| !i.is_placeholder && !lw.notif_hidden.contains(&i.key))
            .collect();
        // With a card open, its "×" sits in the first row.
        let only = slot.map(|s| opened.unwrap_or(usize::from(s)));
        if only.is_none() && shown.iter().any(|i| i.bridge_id.is_some()) {
            request_clear_all_bridged_notifications();
        }
        for (i, item) in shown.into_iter().enumerate() {
            if only.is_some_and(|o| o != i) {
                continue;
            }
            if let (Some(bridge), Some(_)) = (item.bridge_id, only) {
                request_dismiss_bridged_notification(bridge);
            }
            lw.notif_hidden.push(item.key);
        }
        // Keys of long-gone cards are dropped.
        let spare = lw.notif_hidden.len().saturating_sub(32);
        lw.notif_hidden.drain(..spare);
        self.render_widget_by_hwnd(hwnd_raw);
    }

    /// The edit toolbar is opaque, like Settings.
    fn toolbar_tokens(&self) -> DesignTokens {
        DesignTokens::solid_window(&self.config.theme)
    }

    /// A click on a side strip: the next card of a stack.
    fn turn_widget_page(&mut self, hwnd_raw: isize, widget_id: u64, forward: bool) {
        let kind = self
            .widget_instance_mut(widget_id)
            .and_then(|inst| inst.turn_page(forward).then(|| inst.active_stack_kind()));
        if let Some(kind) = kind {
            self.emit_config_changed(false);
            self.on_stack_cycled(hwnd_raw, kind);
        }
    }

    fn on_stack_cycled(&mut self, hwnd_raw: isize, new_kind: WidgetKind) {
        // The kept picture of a music card belongs to the page that is left.
        self.drop_media_layers();
        self.stop_lyric_timer();
        self.sync_timers();
        self.sync_media_viz();
        if new_kind == WidgetKind::Weather {
            self.trigger_weather_fetch(false);
        } else if new_kind == WidgetKind::Media {
            self.trigger_media_fetch();
        }
        self.render_widget_by_hwnd(hwnd_raw);
        self.arm_lyric_timer();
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
            WidgetHitAction::TimerEditCustom => DeferredModal::TimerCustomInput { widget_id },
            WidgetHitAction::TimerPreset(secs) => {
                let secs = u32::from(secs);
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
                    if lw.clock_state.sw_running {
                        lw.clock_state.lap_stopwatch();
                    } else {
                        lw.clock_state.reset_stopwatch();
                    }
                }
                self.persist_clocks();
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
            WidgetHitAction::NoteNext => {
                if let Some(inst) = self.widget_instance_mut(widget_id) {
                    inst.show_next_note();
                    self.emit_config_changed(false);
                    self.render_widget_by_hwnd(hwnd_raw);
                }
                DeferredModal::None
            }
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
                    lw.cal_selected = None;
                    lw.cal_month_offset = (lw.cal_month_offset - 1).clamp(-120, 120);
                }
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::CalendarNextMonth => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.cal_selected = None;
                    lw.cal_month_offset = (lw.cal_month_offset + 1).clamp(-120, 120);
                }
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::CalendarToday => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.cal_selected = None;
                    lw.cal_month_offset = 0;
                }
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::CalendarCell(idx) => {
                let inst = self.widget_instance(widget_id).cloned();
                if let (Some(inst), Some(lw)) = (inst, self.live.get_mut(&hwnd_raw)) {
                    let now = LocalDateTime::now();
                    let (year, month) =
                        shift_year_month(now.year.into(), now.month.into(), lw.cal_month_offset);
                    let grid =
                        CalendarGrid::new_with_start(year, month, None, inst.calendar_sunday_first);
                    // A second press, or a press outside the month, clears the choice.
                    let day = grid.cells.get(usize::from(idx)).copied().flatten();
                    lw.cal_selected = day.filter(|d| lw.cal_selected != Some(*d));
                }
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::MediaShuffle => {
                if let Some(m) = self.cached_media.as_mut().filter(|m| m.shuffle_supported) {
                    control_media_session_async(&m.source_app, MediaControlCmd::ToggleShuffle);
                    m.is_shuffle = !m.is_shuffle;
                    self.drop_media_layers();
                    self.schedule_media_refresh();
                }
                DeferredModal::None
            }
            WidgetHitAction::MediaRepeat => {
                if let Some(m) = self.cached_media.as_ref().filter(|m| m.repeat_supported) {
                    control_media_session_async(&m.source_app, MediaControlCmd::CycleRepeat);
                    self.schedule_media_refresh();
                }
                DeferredModal::None
            }
            WidgetHitAction::NotificationToggle(slot) => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.notif_open = if lw.notif_open.is_some() {
                        None
                    } else {
                        Some(slot)
                    };
                }
                self.render_widget_by_hwnd(hwnd_raw);
                DeferredModal::None
            }
            WidgetHitAction::NotificationDismiss(slot) => {
                self.clear_notifications(hwnd_raw, Some(slot));
                DeferredModal::None
            }
            WidgetHitAction::NotificationsClear => {
                self.clear_notifications(hwnd_raw, None);
                DeferredModal::None
            }
            // Handled by the press and release themselves.
            WidgetHitAction::MediaSeek => DeferredModal::None,
            WidgetHitAction::MediaOpenApp => match self.cached_media.as_ref() {
                Some(m) => DeferredModal::FocusMediaApp {
                    source: m.source_app.clone(),
                    title: m.title.clone(),
                },
                None => DeferredModal::None,
            },
            WidgetHitAction::MediaPrev => {
                if let Some(m) = self.cached_media.as_ref().filter(|m| m.prev_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::Previous);
                    self.schedule_media_refresh();
                }
                DeferredModal::None
            }
            WidgetHitAction::MediaPlayPause => {
                if let Some(m) = self.cached_media.as_ref().filter(|m| m.play_pause_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::TogglePlayPause);
                    self.schedule_media_refresh();
                }
                DeferredModal::None
            }
            WidgetHitAction::MediaNext => {
                if let Some(m) = self.cached_media.as_ref().filter(|m| m.next_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::Next);
                    self.schedule_media_refresh();
                }
                DeferredModal::None
            }
            WidgetHitAction::StackPrev => {
                self.turn_widget_page(hwnd_raw, widget_id, false);
                DeferredModal::None
            }
            WidgetHitAction::StackNext => {
                self.turn_widget_page(hwnd_raw, widget_id, true);
                DeferredModal::None
            }
            WidgetHitAction::MediaLyrics => {
                if let Some(inst) = self.widget_instance_mut(widget_id) {
                    inst.media_lyrics = !inst.media_lyrics;
                    self.emit_config_changed(false);
                    self.on_stack_cycled(hwnd_raw, WidgetKind::Media);
                }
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
            WidgetHitAction::PinUnpin => {
                if let Some(inst) = self.widget_instance_mut(widget_id) {
                    inst.pinned_exe_path.clear();
                    inst.pinned_title_hint.clear();
                }
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    if let Some(ref mut p) = lw.pinned_thumb {
                        p.unregister();
                    }
                    lw.pin_status = PinnedLiveStatus::Unconfigured;
                }
                self.reconcile_windows();
                self.emit_config_changed(false);
                DeferredModal::None
            }
            WidgetHitAction::PinRefresh => {
                if let Some(inst) = self.widget_instance(widget_id).cloned() {
                    let rad = inst.size.corner_radius_for(self.tokens.radii.scale);
                    let visible = self.is_visible();
                    let opacity = self.config.widgets.opacity;
                    let dh = self.desktop_host;
                    if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                        lw.sync_pinned_thumb(&inst, dh.as_ref(), rad, opacity, visible);
                    }
                    self.render_widget_by_hwnd(hwnd_raw);
                }
                DeferredModal::None
            }
            WidgetHitAction::ResizeNext => {
                if !self.is_locked() {
                    if let Some(inst) = self.widget_instance(widget_id) {
                        let next = inst.kind.next_supported_size(inst.size);
                        self.set_widget_size(widget_id, next);
                    }
                }
                DeferredModal::None
            }
            WidgetHitAction::EditRemove => {
                self.config.widgets.remove_widget(widget_id);
                self.reconcile_windows();
                self.emit_timer_snapshot();
                self.emit_config_changed(false);
                DeferredModal::None
            }
        }
    }
}

impl Drop for WidgetsHost {
    fn drop(&mut self) {
        self.destroy_all_windows();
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
            let energy_saver_active = is_energy_saver_effective();
            let tokens = build_widget_tokens(&config, energy_saver_active);
            let flipped_tokens = build_flipped_tokens(&config, energy_saver_active);
            let lang = resolve_lang(&config);
            let desktop_host = discover_desktop_host();
            let mut host = WidgetsHost {
                coord_hwnd,
                _power_notify: power_notify,
                desktop_host,
                energy_saver_active,
                config,
                tokens,
                flipped_tokens,
                wallpaper: glass_win_shell::wallpaper::desktop_background_thumbnail(),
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
                cached_media_art_key: String::new(),
                media_art_pending: false,
                cached_media_art_bgra: None,
                cached_media_accent: None,
                power_paused: false,
                shell_suspended: false,
                media_viz_client_on: false,
                media_viz_timer_on: false,
                media_tick_on: false,
                lyric_timer_on: false,
                media_viz_bars: [MEDIA_VIZ_REST_BAR; 24],
                media_viz_phase: 0.0,
                media_viz_pulse: 0.0,
                media_viz_last_tick: Instant::now(),
                weather_map: HashMap::new(),
                last_weather_fetch: HashMap::new(),
                weather_fetching: false,
                weather_retry: HashMap::new(),
                saved_clocks: clock_store::load(&glass_core::paths::current_paths().config_dir()),
                fast_timer_ms: 0,
                clock_sec_timer_active: false,
                slow_timer_active: false,
                day_timer_on: false,
                last_emitted_timer_snapshot: None,
                glide_last_tick: Instant::now(),
                callback,
            };
            host.leave_lyrics_pages();
            WIDGETS_ALIVE.store(true, Ordering::SeqCst);
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    *g = Some(host);
                }
            });
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(h) = g.as_mut() {
                        h.reconcile_windows();
                        h.sync_timers();
                        h.emit_timer_snapshot_ex(false);
                    }
                }
            });
            Ok(Self { coord_hwnd })
        }
    }

    pub fn apply_config(&self, config: AppConfig) {
        apply_widgets_config_global(config);
    }

    /// Call after the wallpaper changed. The broadcast alone is not enough: it can arrive while the
    /// widgets are busy asking Windows for the picture, and then it is lost.
    pub fn refresh_wallpaper(&self) {
        refresh_widgets_wallpaper_global();
    }

    /// Pushes an immediate SMTC track update (e.g. from `TopBarAction::MediaChanged`),
    /// avoiding the 15-second slow-tick lag and fetching artwork only when the track changed.
    pub fn update_media(&self, track: Option<MediaTrackInfo>) {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    host.apply_media_update(track, None, false);
                }
            }
        });
    }

    /// Places every widget again after monitors, resolution or scale changed, and repaints. A widget
    /// whose monitor is gone moves to the primary one; its saved place is kept for its return.
    pub fn handle_display_change(&self) {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    for lw in host.live.values_mut() {
                        // Windows may have moved the window itself: compare with its real place.
                        let mut rc = RECT::default();
                        // SAFETY: `lw.hwnd` is owned by this thread.
                        if unsafe { GetWindowRect(lw.hwnd, &mut rc) }.is_ok() {
                            lw.x_px = rc.left;
                            lw.y_px = rc.top;
                        }
                    }
                    host.refresh_desktop_host_attachment();
                    host.reconcile_windows();
                }
            }
        });
    }

    /// Suspends/resumes widget timers and releases `VIZ_CLIENT_WIDGET` during session lock or display off.
    pub fn set_power_paused(&self, paused: bool) {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    if host.power_paused != paused {
                        host.power_paused = paused;
                        host.sync_timers();
                        host.sync_media_viz();
                        host.stop_lyric_timer();
                        if !paused && host.is_visible() {
                            host.now = LocalDateTime::now();
                            host.render_all();
                        }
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

    /// Hard shell suspension for Xbox Full Screen Experience: hides every widget window and
    /// stops all timers/animations/audio lease. Idempotent and safe in any UI state.
    pub fn set_shell_suspended(&self, suspended: bool) {
        let host = WIDGETS_HOST.with(|c| {
            let Ok(mut g) = c.try_borrow_mut() else {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "widgets",
                    "Shell suspension skipped: widgets are busy",
                );
                return None;
            };
            let host = g.as_ref()?;
            if host.shell_suspended == suspended {
                return None;
            }
            g.take()
        });
        let Some(mut host) = host else {
            return;
        };
        if suspended {
            host.suspend_shell();
        } else {
            host.resume_shell();
        }
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(host);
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

    /// The user or Windows moved the clock, or changed the time zone.
    pub fn clock_changed(&self) {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    host.advance_clock();
                    if std::mem::take(&mut host.day_timer_on) {
                        // SAFETY: a timer of our own window.
                        let _ = unsafe { KillTimer(host.coord_hwnd, TIMER_DAY_ID) };
                    }
                    host.sync_timers();
                }
            }
        });
    }

    /// Repaints Battery widgets after a wireless device or its charge changed.
    pub fn refresh_batteries(&self) {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    let targets: Vec<isize> = host
                        .live
                        .iter()
                        .filter(|(_, lw)| {
                            host.config.widgets.items.iter().any(|w| {
                                w.id == lw.id
                                    && (w.kind == WidgetKind::Battery
                                        || (w.kind == WidgetKind::Stack
                                            && w.stack_items.contains(&WidgetKind::Battery)))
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
        audio_viz_set_client(VIZ_CLIENT_WIDGET, false);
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

/// [`WidgetsController::apply_config`] for code that runs while a popup holds the main loop.
pub fn apply_widgets_config_global(config: AppConfig) {
    WIDGETS_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(host) = g.as_mut() {
                let weather_changed = host.config.topbar.weather.city_name
                    != config.topbar.weather.city_name
                    || host.config.topbar.weather.use_fahrenheit
                        != config.topbar.weather.use_fahrenheit
                    || host.config.topbar.weather.saved_cities
                        != config.topbar.weather.saved_cities;
                host.energy_saver_active = is_energy_saver_effective();
                host.tokens = build_widget_tokens(&config, host.energy_saver_active);
                host.flipped_tokens = build_flipped_tokens(&config, host.energy_saver_active);
                host.wallpaper = glass_win_shell::wallpaper::desktop_background_thumbnail();
                host.lang = resolve_lang(&config);
                host.config = config;
                host.leave_lyrics_pages();
                host.reconcile_windows();
                host.sync_media_viz();
                if weather_changed {
                    host.trigger_weather_fetch(false);
                }
            }
        }
    });
}

/// [`WidgetsController::refresh_wallpaper`] for code that runs while a popup holds the main loop.
pub fn refresh_widgets_wallpaper_global() {
    WIDGETS_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(host) = g.as_mut() {
                host.refresh_wallpaper();
            }
        }
    });
}

pub fn is_widgets_animating_global() -> bool {
    WIDGETS_HOST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| {
                g.as_ref().map(|h| {
                    !h.shell_suspended
                        && (h.live.values().any(|lw| lw.glide.is_some())
                            || (h.wants_media_viz() && !audio_viz_is_quiet()))
                })
            })
            .unwrap_or(false)
    })
}

/// `true` while a widget moves, not merely plays its visualizer.
pub fn widgets_need_every_frame_global() -> bool {
    WIDGETS_HOST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| {
                g.as_ref()
                    .map(|h| !h.shell_suspended && h.live.values().any(|lw| lw.glide.is_some()))
            })
            .unwrap_or(false)
    })
}

pub fn step_widgets_frame_global() -> bool {
    WIDGETS_HOST.with(|c| {
        c.try_borrow_mut()
            .ok()
            .and_then(|mut g| {
                let host = g.as_mut()?;
                if host.shell_suspended {
                    return Some(false);
                }
                let gliding = host.step_glides();
                if !host.wants_media_viz() {
                    host.sync_media_viz();
                    return Some(gliding);
                }
                host.refresh_media_viz_tick();
                Some(gliding || host.wants_media_viz() && !audio_viz_is_quiet())
            })
            .unwrap_or(false)
    })
}

pub fn shutdown_widgets_caches() {
    hide_edit_mode_toolbar();
    audio_viz_set_client(VIZ_CLIENT_WIDGET, false);
    clear_widget_font_cache();
    if let Ok(mut pw) = PENDING_WEATHER_BATCH.lock() {
        pw.clear();
    }
    if let Ok(mut pm) = PENDING_WIDGET_MEDIA.lock() {
        *pm = None;
    }
}

/// Time to the next local midnight. At most half a day: a change to or from summer time falls into
/// the first half and is counted by the second.
fn ms_to_next_day(now: &LocalDateTime) -> u32 {
    let passed = u32::from(now.hour) * 3600 + u32::from(now.minute) * 60 + u32::from(now.second);
    86_400u32.saturating_sub(passed).clamp(1, 43_200) * 1000
}

/// Whether `inst` looks different at `to` than it did at `from`.
fn shows_time_change(inst: &WidgetInstance, from: &LocalDateTime, to: &LocalDateTime) -> bool {
    let day = (from.year, from.month, from.day) != (to.year, to.month, to.day);
    let minute = day || (from.hour, from.minute) != (to.hour, to.minute);
    match inst.active_stack_kind() {
        WidgetKind::Clock => {
            inst.clock_mode == ClockWidgetMode::Clock
                && (minute || (inst.clock_show_seconds && from.second != to.second))
        }
        WidgetKind::Calendar => day,
        _ => false,
    }
}

/// Returns `true` only when a widget needs the periodic `15 s` telemetry/time timer.
/// Static widgets (`Notes`, `Calculator`, `Photos`, `Calendar`, unconfigured `PinnedWindow`)
/// produce strictly `0` idle timer wakeups.
pub fn needs_slow_timer_for_widget(inst: &WidgetInstance) -> bool {
    match inst.kind {
        WidgetKind::Stack => inst.active_stack_kind().is_dynamic_live_widget(),
        WidgetKind::PinnedWindow => !inst.pinned_exe_path.trim().is_empty(),
        other => other.is_dynamic_live_widget(),
    }
}

/// Interactive timer control hook driven from the Glass Island Devices tab.
/// Pass `toggle_pause = true` to Pause/Resume, or `false` to Reset.
pub fn control_active_widget_timer(toggle_pause: bool) {
    WIDGETS_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(host) = g.as_mut() {
                let target_hwnd = host.island_timer_widget();
                if let Some(raw) = target_hwnd {
                    let is_sw = host
                        .live
                        .get(&raw)
                        .is_some_and(|lw| host.shows_stopwatch(lw));
                    if let Some(lw) = host.live.get_mut(&raw) {
                        if toggle_pause {
                            if is_sw {
                                lw.clock_state.toggle_stopwatch();
                            } else {
                                lw.clock_state.toggle_timer();
                            }
                        } else if is_sw {
                            lw.clock_state.reset_stopwatch();
                        } else {
                            lw.clock_state.reset_timer();
                        }
                    }
                    host.sync_timers();
                    host.emit_timer_snapshot_ex(true);
                    host.render_widget_by_hwnd(raw);
                }
            }
        }
    });
}

/// Opens the floating Desktop Edit Mode capsule toolbar (`Card 7C`, `R_COMPACT = 18 DIP`).
/// Guarantees `>= 16 DIP` clearance above `dock_top_px` when supplied.
pub fn enter_desktop_edit_mode(dock_top_px: Option<i32>) {
    let snap = WIDGETS_HOST.with(|c| {
        c.try_borrow().ok().and_then(|g| {
            g.as_ref()
                .map(|h| (h.config.widgets.clone(), h.toolbar_tokens(), h.lang))
        })
    });
    let Some((cfg, tokens, lang)) = snap else {
        return;
    };
    show_edit_mode_toolbar(
        cfg,
        tokens,
        lang,
        dock_top_px,
        Box::new(|act| match act {
            EditToolbarAction::AddWidget => {
                leave_desktop_edit_mode();
                open_widget_gallery_modal();
                // Adding is one step of editing: come back to it.
                enter_desktop_edit_mode(None);
            }
            EditToolbarAction::Done => {
                leave_desktop_edit_mode();
            }
            EditToolbarAction::ClearAll => {
                let clear_snap = WIDGETS_HOST.with(|c| {
                    c.try_borrow().ok().and_then(|g| {
                        g.as_ref().map(|h| {
                            let mut theme = h.config.theme.clone();
                            theme.blur_enabled = h.tokens.effects.blur_enabled;
                            (theme, h.lang, h.config.widgets.items.len())
                        })
                    })
                });
                if let Some((theme, lang, count)) = clear_snap {
                    if count > 0 {
                        let ok = glass_gfx::show_macos_confirm_dialog(
                            &glass_gfx::ConfirmDialogOptions {
                                title: lang.t("widgets.clear_all"),
                                message: lang.t("widgets.clear_all_confirm"),
                                confirm_label: lang.t("widgets.clear_all"),
                                cancel_label: lang.t("common.cancel"),
                                danger: true,
                                icon: glass_gfx::ConfirmDialogIcon::AppQuit,
                                rtl: lang.is_rtl(),
                                theme: &theme,
                            },
                        );
                        if ok {
                            WIDGETS_HOST.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(h) = g.as_mut() {
                                        h.config.widgets.items.clear();
                                        h.reconcile_windows();
                                        h.emit_timer_snapshot();
                                        h.emit_config_changed(false);
                                        update_edit_mode_toolbar(
                                            h.config.widgets.clone(),
                                            h.toolbar_tokens(),
                                            h.lang,
                                        );
                                    }
                                }
                            });
                        }
                    }
                }
            }
            EditToolbarAction::ToggleSnap => {
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(h) = g.as_mut() {
                            let on = !h.config.widgets.snap_to_grid;
                            h.config.widgets.snap_to_grid = on;
                            h.config.widgets.show_grid_overlay = on;
                            h.emit_config_changed(false);
                            update_edit_mode_toolbar(
                                h.config.widgets.clone(),
                                h.toolbar_tokens(),
                                h.lang,
                            );
                        }
                    }
                });
            }
        }),
    );
    repaint_all_widgets();
}

/// Closes the toolbar and takes the edit controls off the widgets.
fn leave_desktop_edit_mode() {
    hide_edit_mode_toolbar();
    repaint_all_widgets();
}

fn repaint_all_widgets() {
    WIDGETS_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(host) = g.as_mut() {
                host.render_all();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_core::WidgetSize;

    #[test]
    fn a_new_day_reaches_the_calendar_and_seconds_only_their_clock() {
        let at = |month, day, hour, minute, second| LocalDateTime {
            year: 2026,
            month,
            month_short: "",
            day,
            weekday_idx: 0,
            weekday_short: "",
            hour,
            minute,
            second,
        };
        let widget = |kind| WidgetInstance::new(1, kind, WidgetSize::Small, 0.0, 0.0);
        let calendar = widget(WidgetKind::Calendar);
        let mut clock = widget(WidgetKind::Clock);
        clock.clock_show_seconds = false;
        let mut seconds = clock.clone();
        seconds.clock_show_seconds = true;
        let shown = |a: &LocalDateTime, b: &LocalDateTime| {
            [&calendar, &clock, &seconds].map(|w| shows_time_change(w, a, b))
        };
        let last = at(1, 31, 23, 59, 59);
        assert_eq!(shown(&last, &at(2, 1, 0, 0, 0)), [true, true, true]);
        assert_eq!(
            shown(&at(1, 31, 9, 5, 1), &at(1, 31, 9, 5, 2)),
            [false, false, true]
        );
        assert_eq!(
            shown(&at(1, 31, 9, 5, 1), &at(1, 31, 9, 6, 1)),
            [false, true, true]
        );

        assert_eq!(ms_to_next_day(&last), 1000);
        assert_eq!(ms_to_next_day(&at(1, 31, 13, 0, 0)), 11 * 3_600_000);
        assert_eq!(ms_to_next_day(&at(1, 31, 0, 0, 0)), 12 * 3_600_000);
    }

    #[test]
    fn static_widgets_disarm_slow_15s_timer() {
        for static_kind in [
            WidgetKind::Notes,
            WidgetKind::Calculator,
            WidgetKind::Photos,
            WidgetKind::Calendar,
        ] {
            let inst = WidgetInstance::new(1, static_kind, WidgetSize::Small, 0.0, 0.0);
            assert!(
                !needs_slow_timer_for_widget(&inst),
                "static {static_kind:?} must not arm TIMER_SLOW_TICK_ID"
            );
        }
        let unpinned = WidgetInstance::new(
            2,
            WidgetKind::PinnedWindow,
            WidgetSize::MediumHorizontal,
            0.0,
            0.0,
        );
        assert!(!needs_slow_timer_for_widget(&unpinned));

        let mut pinned = unpinned.clone();
        pinned.pinned_exe_path = r"C:\Windows\System32\notepad.exe".to_string();
        assert!(needs_slow_timer_for_widget(&pinned));

        for dyn_kind in [
            WidgetKind::Clock,
            WidgetKind::Weather,
            WidgetKind::Battery,
            WidgetKind::Media,
            WidgetKind::Notifications,
        ] {
            let inst = WidgetInstance::new(3, dyn_kind, WidgetSize::Small, 0.0, 0.0);
            assert!(
                needs_slow_timer_for_widget(&inst),
                "dynamic {dyn_kind:?} must arm TIMER_SLOW_TICK_ID"
            );
        }
    }
}

#[cfg(test)]
mod weather_retry_tests {
    use super::weather_retry_delay;
    use std::time::Duration;

    #[test]
    fn pause_grows_and_is_capped() {
        assert_eq!(weather_retry_delay(1), Duration::from_secs(30));
        assert_eq!(weather_retry_delay(2), Duration::from_secs(60));
        assert_eq!(weather_retry_delay(6), Duration::from_secs(900));
        assert_eq!(weather_retry_delay(u32::MAX), Duration::from_secs(900));
    }
}
