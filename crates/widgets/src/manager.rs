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
    edit_resize_rect, format_timer_hms, hit_test_widget_ex, media_card_layout, page_side_zones,
    pin_center_pick_rect, query_battery_snapshot, rect_contains, shift_year_month,
    CalcRuntimeState, CalendarGrid, ClockRuntimeState, WidgetHitAction, CALC_KEYS,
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
    query_primary_media_with_artwork, request_clear_all_bridged_notifications,
    request_dismiss_bridged_notification, restore_and_focus_window, sample_viz_bars,
    seek_media_session, should_strip_external_hide, store_cached_weather, BatteryDetails,
    DesktopHostInfo, LocalDateTime, LyricsState, MediaControlCmd, MediaSessionItem, MediaTrackInfo,
    PowerSettingNotifyGuard, WeatherSnapshot, VIZ_CLIENT_WIDGET,
};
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
    cached_media_art_bgra: Option<(u32, u32, Vec<u8>)>,
    cached_media_accent: Option<D2D1_COLOR_F>,
    power_paused: bool,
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
static MEDIA_FETCH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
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
    format!(
        "{}\0{}\0{}",
        track.title.trim(),
        track.artist.trim(),
        track.source_app.trim()
    )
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
    hit_test_widget_ex(inst, lw.w_dip, lw.h_dip, x, y, hovered).or_else(|| {
        // A music card outside a stack turns its pages by the same strips. After the card's own
        // controls, so a strip never takes a click from them.
        if !hovered || inst.page(lyrics).1 < 2 {
            return None;
        }
        page_side_zones(lw.w_dip, lw.h_dip)
            .into_iter()
            .find(|(_, r)| rect_contains(*r, x, y))
            .map(|(action, _)| action)
    })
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
                if self.weather_retry.get(&k).is_some_and(|&(at, _)| now < at) {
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
                results.push((weather_key(lat, lon, use_f), snap));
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

    fn has_media_widget(&self) -> bool {
        self.config.widgets.items.iter().any(|w| {
            w.kind == WidgetKind::Media
                || (w.kind == WidgetKind::Stack && w.stack_items.contains(&WidgetKind::Media))
        })
    }

    fn wants_media_viz(&self) -> bool {
        self.config.widgets.enabled
            && (self.config.media.visualizer_in_widget || self.config.media.beat_border_in_widget)
            && !self.power_paused
            && self.config.animations.enabled
            && !self.tokens.motion.reduced_motion
            && !glass_gfx::global_motion().reduced_motion
            && self
                .cached_media
                .as_ref()
                .is_some_and(|m| m.has_track() && m.is_playing)
            && self.live.values().any(|lw| {
                self.widget_instance(lw.id)
                    .is_some_and(|inst| inst.active_stack_kind() == WidgetKind::Media)
                    && self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost)
            })
    }

    fn drop_media_layers(&mut self) {
        for lw in self.live.values_mut() {
            lw.media_layers = None;
        }
    }

    /// Seconds into the track now, or where the drag `seek` points.
    fn media_position(&self, seek: Option<f32>) -> f32 {
        let Some(m) = self.cached_media.as_ref() else {
            return 0.0;
        };
        let duration = m.duration_secs as f32;
        if let Some(frac) = seek {
            return frac * duration;
        }
        (m.position_ms_now() as f32 / 1000.0).min(duration)
    }

    /// With lyrics off no card stays on a page that is gone.
    fn leave_lyrics_pages(&mut self) {
        if !self.config.media.lyrics_enabled {
            for item in &mut self.config.widgets.items {
                item.media_lyrics = false;
            }
        }
    }

    fn shows_lyrics(&self, inst: &WidgetInstance) -> bool {
        self.config.media.lyrics_enabled
            && inst.media_lyrics
            && inst.active_stack_kind() == WidgetKind::Media
    }

    /// The Music cards on the screen, or only those that show the words (`true`) or the cover with
    /// the progress bar (`false`).
    fn visible_media_cards(&self, lyrics: Option<bool>) -> Vec<isize> {
        self.live
            .iter()
            .filter(|(_, lw)| {
                self.widget_instance(lw.id).is_some_and(|inst| {
                    inst.active_stack_kind() == WidgetKind::Media
                        && lyrics.is_none_or(|page| page == self.shows_lyrics(inst))
                }) && self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost)
            })
            .map(|(&raw, _)| raw)
            .collect()
    }

    /// The words or the time have moved: only the cards that show them are painted anew.
    fn refresh_media_cards(&mut self, lyrics: bool) {
        for raw in self.visible_media_cards(Some(lyrics)) {
            if let Some(lw) = self.live.get_mut(&raw) {
                lw.media_layers = None;
            }
            self.render_widget(raw, true);
        }
    }

    fn stop_lyric_timer(&mut self) {
        if std::mem::take(&mut self.lyric_timer_on) {
            // SAFETY: the coordinator window belongs to this thread.
            if let Err(e) = unsafe { KillTimer(self.coord_hwnd, TIMER_MEDIA_LYRIC_ID) } {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "widgets",
                    &format!("Lyrics timer did not stop: {e}"),
                );
            }
        }
    }

    /// Wakes the cards with words at their next change. Nothing is armed while the music stands or
    /// no card shows the words. After a seek or a new setting call [`Self::stop_lyric_timer`] first.
    fn arm_lyric_timer(&mut self) {
        // Visualizer frames come faster than lines do: arming again would push the wake away.
        if self.lyric_timer_on
            || self.power_paused
            || !self.is_visible()
            || self.visible_media_cards(Some(true)).is_empty()
        {
            return;
        }
        let Some(m) = self.cached_media.as_ref() else {
            return;
        };
        let wait = match lyrics_for(&m.source_app, &m.artist, &m.title, m.duration_secs) {
            LyricsState::Found(lines) if m.is_playing => glass_gfx::lyrics_frame_at(
                &lines,
                (self.media_position(None).max(0.0) * 1000.0) as u32,
                self.tokens.motion.enabled,
                self.config.media.lyrics(),
            )
            .next_change_ms
            // Desktop cards redraw whole, so words fill at 30 frames a second at most.
            .map(|ms| glass_gfx::lyric_wake_ms(ms, m.playback_rate_x100, 33)),
            state => state.look_again_ms(),
        };
        let Some(wait) = wait else {
            return;
        };
        // SAFETY: the coordinator window belongs to this thread.
        unsafe {
            if SetTimer(self.coord_hwnd, TIMER_MEDIA_LYRIC_ID, wait, None) == 0 {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "widgets",
                    "Lyrics timer did not start",
                );
                return;
            }
        }
        self.lyric_timer_on = true;
    }

    /// The one-second timer of the progress bar runs only while a visible card shows the bar of a
    /// playing track. The page with the words has no bar and its own timer.
    fn sync_media_tick(&mut self) {
        let want = self.config.widgets.enabled
            && !self.power_paused
            && self
                .cached_media
                .as_ref()
                .is_some_and(|m| m.is_playing && m.duration_secs > 0 && !m.is_live)
            && !self.visible_media_cards(Some(false)).is_empty();
        if want == self.media_tick_on {
            return;
        }
        // SAFETY: the coordinator window belongs to this thread.
        unsafe {
            if want {
                if SetTimer(self.coord_hwnd, TIMER_MEDIA_TICK_ID, 1000, None) == 0 {
                    glass_core::logging::log_msg(
                        glass_core::LogLevel::Warn,
                        "widgets",
                        "Media progress timer did not start",
                    );
                    return;
                }
            } else if let Err(e) = KillTimer(self.coord_hwnd, TIMER_MEDIA_TICK_ID) {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "widgets",
                    &format!("Media progress timer did not stop: {e}"),
                );
            }
        }
        self.media_tick_on = want;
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

    fn commit_seek(&mut self, frac: f32) {
        let Some(m) = self.cached_media.as_mut() else {
            return;
        };
        let secs = (frac.clamp(0.0, 1.0) * m.duration_secs as f32).round() as u32;
        seek_media_session(&m.source_app, secs);
        // Show the new place at once; the session report follows.
        m.position_secs = secs;
        m.position_sample = Some((secs.saturating_mul(1000), Instant::now()));
        self.stop_lyric_timer();
        self.drop_media_layers();
        self.repaint_visible_active_media_widgets();
        self.schedule_media_refresh();
    }

    fn sync_media_viz(&mut self) {
        self.sync_media_tick();
        let want = self.wants_media_viz();
        if want {
            if !self.media_viz_client_on {
                audio_viz_set_client(VIZ_CLIENT_WIDGET, true);
                self.media_viz_client_on = true;
            }
            // Media widgets animate smoothly at native 60–360 Hz VSync via
            // `is_widgets_animating_global()` / `step_widgets_frame_global()`.
            if self.media_viz_timer_on {
                unsafe {
                    let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_VIZ_ID);
                }
                self.media_viz_timer_on = false;
            }
        } else {
            if self.media_viz_client_on {
                audio_viz_set_client(VIZ_CLIENT_WIDGET, false);
                self.media_viz_client_on = false;
            }
            if self.media_viz_timer_on {
                unsafe {
                    let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_VIZ_ID);
                }
                self.media_viz_timer_on = false;
            }
            let was_moving = self
                .media_viz_bars
                .iter()
                .any(|&v| (v - MEDIA_VIZ_REST_BAR).abs() > 0.01)
                || self.media_viz_pulse > 0.01;
            self.media_viz_bars = [MEDIA_VIZ_REST_BAR; 24];
            self.media_viz_pulse = 0.0;
            self.drop_media_layers();
            if !self.config.media.visualizer_in_widget {
                audio_viz_hibernate_if_unused();
            }
            if was_moving && !self.power_paused && self.is_visible() {
                self.repaint_visible_active_media_widgets();
            }
        }
    }

    fn sync_media_art_bitmaps(&mut self) {
        let art_ref = self.cached_media_art_bgra.as_ref();
        let wanted: Vec<(isize, bool)> = self
            .live
            .iter()
            .map(|(&raw, lw)| {
                let needs = self
                    .config
                    .widgets
                    .items
                    .iter()
                    .find(|w| w.id == lw.id)
                    .map(|w| {
                        w.kind == WidgetKind::Media
                            || (w.kind == WidgetKind::Stack
                                && w.stack_items.contains(&WidgetKind::Media))
                    })
                    .unwrap_or(false);
                (raw, needs)
            })
            .collect();
        for (raw, needs) in wanted {
            if let Some(lw) = self.live.get_mut(&raw) {
                if !needs {
                    lw.media_art_bitmap = None;
                } else if let Some((aw, ah, ref bytes)) = art_ref {
                    lw.media_art_bitmap = lw.surface.create_icon_bitmap(*aw, *ah, bytes).ok();
                } else {
                    lw.media_art_bitmap = None;
                }
            }
        }
    }

    fn repaint_visible_active_media_widgets(&mut self) {
        for raw in self.visible_media_cards(None) {
            self.render_widget(raw, true);
        }
    }

    fn repaint_media_consumers(&mut self) {
        let targets: Vec<isize> = self
            .live
            .iter()
            .filter(|(_, lw)| {
                self.widget_instance(lw.id).is_some_and(|w| {
                    let eff = w.active_stack_kind();
                    eff == WidgetKind::Media
                        || (eff == WidgetKind::Notifications && w.notif_show_media)
                }) && self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost)
            })
            .map(|(&raw, _)| raw)
            .collect();
        for raw in targets {
            self.render_widget_by_hwnd(raw);
        }
    }

    fn apply_media_update(
        &mut self,
        track: Option<MediaTrackInfo>,
        thumbnail: Option<(u32, u32, Vec<u8>)>,
        from_art_fetch: bool,
    ) {
        let prev_track = self.cached_media.clone();
        let next_key = track.as_ref().map(media_art_key).unwrap_or_default();
        let key_changed = next_key != self.cached_media_art_key;
        let track_changed = prev_track != track;
        let mut art_changed = false;

        self.cached_media = track;
        self.stop_lyric_timer();
        if from_art_fetch {
            if key_changed || thumbnail.is_some() != self.cached_media_art_bgra.is_some() {
                self.cached_media_art_key = next_key.clone();
                if let Some((tw, th, bytes)) = thumbnail {
                    let accent = if self.tokens.effects.high_contrast {
                        None
                    } else {
                        extract_media_accent(tw, th, &bytes)
                    };
                    self.cached_media_art_bgra = Some((tw, th, bytes));
                    self.cached_media_accent = accent;
                } else {
                    self.cached_media_art_bgra = None;
                    self.cached_media_accent = None;
                }
                self.sync_media_art_bitmaps();
                art_changed = true;
            }
        } else if key_changed {
            self.cached_media_art_key = next_key.clone();
            self.cached_media_art_bgra = None;
            self.cached_media_accent = None;
            self.sync_media_art_bitmaps();
            art_changed = true;
            if !next_key.is_empty() && self.has_media_widget() {
                self.trigger_media_fetch();
            }
        }

        let prev_playing = prev_track.as_ref().map(|t| t.is_playing).unwrap_or(false);
        let next_playing = self
            .cached_media
            .as_ref()
            .map(|t| t.is_playing)
            .unwrap_or(false);
        if !prev_playing && next_playing {
            // Smart Stack auto-rotation: surface Now Playing when playback starts!
            for inst in &mut self.config.widgets.items {
                if inst.kind == WidgetKind::Stack && inst.stack_smart_rotate {
                    if let Some(pos) = inst
                        .stack_items
                        .iter()
                        .position(|&k| k == WidgetKind::Media)
                    {
                        inst.stack_index = pos;
                    }
                }
            }
        }
        if track_changed || art_changed {
            self.drop_media_layers();
        }
        self.sync_media_viz();
        if (track_changed || art_changed) && !self.power_paused && self.is_visible() {
            self.repaint_media_consumers();
        }
        self.arm_lyric_timer();
    }

    fn refresh_media_viz_tick(&mut self) {
        if !self.wants_media_viz() {
            self.sync_media_viz();
            return;
        }
        self.media_viz_last_tick = Instant::now();
        let vf = audio_viz_frame();
        self.media_viz_phase = vf.phase;
        let targets = sample_viz_bars::<24>(&vf);
        let mut max_delta = 0.0_f32;
        for (i, &tgt) in targets.iter().enumerate() {
            max_delta = max_delta.max((tgt - self.media_viz_bars[i]).abs());
            self.media_viz_bars[i] = tgt;
        }
        max_delta = max_delta.max((vf.beat_pulse - self.media_viz_pulse).abs());
        self.media_viz_pulse = vf.beat_pulse;

        if max_delta >= 0.012 {
            self.repaint_visible_active_media_widgets();
        }
    }

    fn schedule_media_refresh(&self) {
        if self.has_media_widget() {
            unsafe {
                let _ = SetTimer(self.coord_hwnd, TIMER_MEDIA_REFRESH_ID, 220, None);
            }
        }
    }

    /// A click on a side strip: the next card of a stack, or the lyrics of Music.
    fn turn_widget_page(&mut self, hwnd_raw: isize, widget_id: u64, forward: bool) {
        let lyrics = self.config.media.lyrics_enabled;
        let kind = self.widget_instance_mut(widget_id).and_then(|inst| {
            inst.turn_page(forward, lyrics)
                .then(|| inst.active_stack_kind())
        });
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
        if !visible || self.is_locked() {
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
                let mon_dev =
                    monitor_device_name_for_hmonitor(mon_bounds.hmonitor).unwrap_or_default();
                let want_topmost = inst.kind == WidgetKind::PinnedWindow && inst.pinned_topmost;
                let widget_visible =
                    self.is_widget_visible_on(mon_bounds.hmonitor, &mon_dev, want_topmost);

                if let Some(lw) = self.live.get_mut(&raw) {
                    // A settling widget keeps travelling, now towards the current saved place.
                    let (x_px, y_px) = if let Some((ref mut sx, ref mut sy)) = lw.glide {
                        sx.set_target(x_px as f32);
                        sy.set_target(y_px as f32);
                        (lw.x_px, lw.y_px)
                    } else {
                        (x_px, y_px)
                    };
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
                        lw.sync_pinned_thumb(
                            inst,
                            desktop_host.as_ref(),
                            w_rad,
                            widget_opacity,
                            true,
                        );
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
                    lw.sync_pinned_thumb(
                        inst,
                        self.desktop_host.as_ref(),
                        w_rad,
                        widget_opacity,
                        true,
                    );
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

        if visible && !self.power_paused {
            self.now = LocalDateTime::now();
            self.render_all();
            self.trigger_weather_fetch(false);
            self.trigger_media_fetch();
        }
        self.sync_timers();
        self.sync_media_viz();
        // The shift, the word light or the cards themselves may be new.
        self.stop_lyric_timer();
        self.arm_lyric_timer();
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
            let item = query_primary_media_with_artwork();
            if WIDGETS_ALIVE.load(Ordering::Acquire) {
                if let Ok(mut g) = PENDING_WIDGET_MEDIA.lock() {
                    *g = Some(item);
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
                if has_native_blur() {
                    match RoundedBlurBackdrop::new(hwnd, self.tokens.effects.blur_sigma) {
                        Ok(mut rb) => {
                            rb.set_dark(self.tokens.dark);
                            WidgetBackdrop::Win11(rb)
                        }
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

            let backdrop_sigma = if self.tokens.effects.blur_enabled {
                self.tokens.effects.blur_sigma
            } else {
                0.0
            };
            let Ok(surface) = GfxSurface::new(hwnd, w_px as u32, h_px as u32, dpi) else {
                let _hide_guard = WidgetInternalHideGuard::enter();
                drop(backdrop);
                let _ = DestroyWindow(hwnd);
                return None;
            };
            let _ = SetWindowTextW(hwnd, w!("GlassShell Desktop Widget"));

            let needs_media_art = inst.kind == WidgetKind::Media
                || (inst.kind == WidgetKind::Stack
                    && inst.stack_items.contains(&WidgetKind::Media));
            let media_art_bitmap = if needs_media_art {
                self.cached_media_art_bgra
                    .as_ref()
                    .and_then(|(aw, ah, bytes)| surface.create_icon_bitmap(*aw, *ah, bytes).ok())
            } else {
                None
            };

            Some(LiveWidget {
                id: inst.id,
                hwnd,
                photo_bitmap: None,
                media_art_bitmap,
                media_layers: None,
                surface,
                backdrop,
                backdrop_sigma,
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
                seek_drag: None,
                cal_selected: None,
                notif_hidden: Vec::new(),
                notif_open: None,
                dragging: false,
                drag_start_cursor: POINT::default(),
                drag_start_win: POINT::default(),
                drag_moved: false,
                drop_slot: None,
                resizing: None,
                glide: None,
                clock_state: self.saved_clocks.get(&inst.id).map_or_else(
                    || ClockRuntimeState::new(inst.timer_preset_secs),
                    |saved| saved.restore(clock_store::now_unix_ms()),
                ),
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
                last_rgn_key: (0, 0, -1),
            })
        }
    }

    /// Reads the wallpaper again and repaints if it changed.
    fn refresh_wallpaper(&mut self) {
        let next = glass_win_shell::wallpaper::desktop_background_thumbnail();
        if next != self.wallpaper {
            self.wallpaper = next;
            self.render_all();
        }
    }

    /// The theme's tokens, or the opposite ones when the wallpaper under this widget is
    /// uniformly dark or light enough that the theme's ink would fight it.
    fn tokens_for(&self, hwnd_raw: isize) -> DesignTokens {
        let base = self.tokens;
        if !base.effects.blur_enabled || base.effects.high_contrast {
            return base;
        }
        let reading = self.live.get(&hwnd_raw).and_then(|lw| {
            let (w, h, px) = self.wallpaper.as_ref()?;
            let mon = glass_gfx::monitor_from_point(POINT {
                x: lw.x_px + lw.w_px / 2,
                y: lw.y_px + lw.h_px / 2,
            })
            .rect;
            let mw = (mon.right - mon.left).max(1) as f32;
            let mh = (mon.bottom - mon.top).max(1) as f32;
            let region = [
                (lw.x_px - mon.left) as f32 / mw,
                (lw.y_px - mon.top) as f32 / mh,
                (lw.x_px + lw.w_px - mon.left) as f32 / mw,
                (lw.y_px + lw.h_px - mon.top) as f32 / mh,
            ];
            glass_gfx::backdrop_luma::judge_region(px, *w, *h, region)
        });
        if glass_core::adaptive_is_dark(base.dark, reading) == base.dark {
            base
        } else {
            self.flipped_tokens
        }
    }

    fn render_widget_by_hwnd(&mut self, hwnd_raw: isize) {
        self.render_widget(hwnd_raw, false);
    }

    /// `viz_frame`: only the music has moved, so a media card repaints just its moving parts.
    fn render_widget(&mut self, hwnd_raw: isize, viz_frame: bool) {
        if !self.is_visible() || self.power_paused {
            return;
        }
        let Some((wid, hmon, mdev, topmost)) = self
            .live
            .get(&hwnd_raw)
            .map(|lw| (lw.id, lw.hmonitor, lw.monitor_device.clone(), lw.topmost))
        else {
            return;
        };
        if !self.is_widget_visible_on(hmon, &mdev, topmost) {
            return;
        }
        let Some(inst) = self.widget_instance(wid).cloned() else {
            return;
        };

        let (coords_opt, city_name, use_f) = self.resolve_widget_weather_target(&inst);
        let city_owned = city_name.to_string();
        let single_weather = coords_opt.filter(|_| !viz_frame).and_then(|(lat, lon)| {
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

        let reuses_layers = viz_frame && self.wants_media_viz();
        let media_viz_enabled = self.config.media.visualizer_in_widget
            && self.config.animations.enabled
            && !self.tokens.motion.reduced_motion
            && !glass_gfx::global_motion().reduced_motion;
        let media_beat_border = self.config.media.beat_border_in_widget;
        let media_beat_intensity = self.config.media.beat_rim_intensity.multiplier();
        let media_viz_palette = self.config.media.visualizer_palette;
        let media_viz_duo = self.config.media.visualizer_duo;
        let media_accent = if self.tokens.effects.high_contrast {
            None
        } else {
            self.cached_media_accent
        };
        let tokens = self.tokens_for(hwnd_raw);
        if let Some(lw) = self.live.get_mut(&hwnd_raw) {
            if let WidgetBackdrop::Win11(ref mut rb) = lw.backdrop {
                rb.set_dark(tokens.dark);
            }
        }
        // Any other repaint may change the still part, so it drops the kept layers.
        let kept_layers = self
            .live
            .get_mut(&hwnd_raw)
            .and_then(|lw| lw.media_layers.take());
        let drawn = {
            let media_pos =
                self.media_position(self.live.get(&hwnd_raw).and_then(|lw| lw.seek_drag));
            let Some(lw) = self.live.get(&hwnd_raw) else {
                return;
            };
            let rc = WidgetRenderContext {
                instance: &inst,
                width: lw.w_dip,
                height: lw.h_dip,
                opacity: self.config.widgets.opacity,
                cal_month_offset: lw.cal_month_offset,
                cal_selected: lw.cal_selected,
                photo_index: lw.photo_idx,
                hovered: lw.hovered,
                hovered_action: lw.hovered_action,
                pressed_action: lw.pressed_action,
                dragging: lw.dragging,
                locked: self.is_locked(),
                editing: is_edit_toolbar_open(),
                lang: self.lang,
                tokens: &tokens,
                now: &self.now,
                clock_24h: self.config.topbar.clock_24h,
                clock_state: &lw.clock_state,
                battery: &self.battery,
                media: self.cached_media.as_ref(),
                media_position_secs: media_pos,
                media_seeking: lw.seek_drag.is_some(),
                notif_hidden: &lw.notif_hidden,
                notif_open: lw.notif_open,
                lyrics: self.config.media.lyrics(),
                media_viz_enabled,
                media_beat_border,
                media_beat_intensity,
                media_viz_palette,
                media_viz_duo,
                media_viz_bars: &self.media_viz_bars,
                media_viz_pulse: self.media_viz_pulse,
                layer: CardLayer::All,
                media_art: lw.media_art_bitmap.as_ref(),
                media_accent,
                weather: single_weather.as_ref(),
                weather_city: &city_owned,
                multi_city_weather: &multi_city_weather,
                photo_bitmap: lw.photo_bitmap.as_ref(),
                photo_count: lw.photo_files.len(),
                calc_state: &lw.calc_state,
                pin_status: lw.pin_status,
            };
            // Kept pictures pay off only while the visualizer reuses them.
            if reuses_layers && !rc.editing {
                render_media_frame(&lw.surface, &rc, kept_layers).map(Some)
            } else {
                render_widget(&lw.surface, &rc).map(|()| None)
            }
        };
        let err_hr = match drawn {
            Ok(layers) => {
                if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                    lw.media_layers = layers;
                }
                None
            }
            Err(e) => Some(e.code().0),
        };
        if self.shows_lyrics(&inst) {
            self.arm_lyric_timer();
        }
        if let Some(hr) = err_hr {
            let cached_art = self.cached_media_art_bgra.clone();
            let locked = self.is_locked();
            let media_pos =
                self.media_position(self.live.get(&hwnd_raw).and_then(|lw| lw.seek_drag));
            if let Some(lw) = self.live.get_mut(&hwnd_raw) {
                lw.photo_bitmap = None;
                lw.media_art_bitmap = None;
                if lw.surface.recover_after_error(lw.hwnd, hr).is_ok() {
                    clear_widget_font_cache();
                    if !lw.photo_loaded_path.is_empty() {
                        lw.decode_current_photo();
                    }
                    if inst.kind == WidgetKind::Media
                        || (inst.kind == WidgetKind::Stack
                            && inst.stack_items.contains(&WidgetKind::Media))
                    {
                        if let Some((aw, ah, ref bytes)) = cached_art {
                            lw.media_art_bitmap = lw.surface.create_icon_bitmap(aw, ah, bytes).ok();
                        }
                    }
                    let rc = WidgetRenderContext {
                        instance: &inst,
                        width: lw.w_dip,
                        height: lw.h_dip,
                        opacity: self.config.widgets.opacity,
                        cal_month_offset: lw.cal_month_offset,
                        cal_selected: lw.cal_selected,
                        photo_index: lw.photo_idx,
                        hovered: lw.hovered,
                        hovered_action: lw.hovered_action,
                        pressed_action: lw.pressed_action,
                        dragging: lw.dragging,
                        locked,
                        editing: is_edit_toolbar_open(),
                        lang: self.lang,
                        tokens: &tokens,
                        now: &self.now,
                        clock_24h: self.config.topbar.clock_24h,
                        clock_state: &lw.clock_state,
                        battery: &self.battery,
                        media: self.cached_media.as_ref(),
                        media_position_secs: media_pos,
                        media_seeking: lw.seek_drag.is_some(),
                        notif_hidden: &lw.notif_hidden,
                        notif_open: lw.notif_open,
                        lyrics: self.config.media.lyrics(),
                        media_viz_enabled,
                        media_beat_border,
                        media_beat_intensity,
                        media_viz_palette,
                        media_viz_duo,
                        media_viz_bars: &self.media_viz_bars,
                        media_viz_pulse: self.media_viz_pulse,
                        layer: CardLayer::All,
                        media_art: lw.media_art_bitmap.as_ref(),
                        media_accent,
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

    fn destroy_all_windows(&mut self) {
        unsafe {
            if self.fast_timer_ms != 0 {
                let _ = KillTimer(self.coord_hwnd, TIMER_FAST_TICK_ID);
                self.fast_timer_ms = 0;
            }
            if self.clock_sec_timer_active {
                let _ = KillTimer(self.coord_hwnd, TIMER_CLOCK_SEC_ID);
                self.clock_sec_timer_active = false;
            }
            if self.slow_timer_active {
                let _ = KillTimer(self.coord_hwnd, TIMER_SLOW_TICK_ID);
                self.slow_timer_active = false;
            }
            if self.day_timer_on {
                let _ = KillTimer(self.coord_hwnd, TIMER_DAY_ID);
                self.day_timer_on = false;
            }
            if self.media_viz_timer_on {
                let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_VIZ_ID);
                self.media_viz_timer_on = false;
            }
            let _ = KillTimer(self.coord_hwnd, TIMER_CALC_COPIED_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_STACK_SAVE_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_REFRESH_ID);
        }
        if self.media_viz_client_on {
            audio_viz_set_client(VIZ_CLIENT_WIDGET, false);
            self.media_viz_client_on = false;
        }
        self.media_viz_bars = [MEDIA_VIZ_REST_BAR; 24];
        self.media_viz_pulse = 0.0;
        self.last_emitted_timer_snapshot = None;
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
        DeferredModal::FocusMediaApp { source, title } => {
            if !focus_media_source_window(&source, &title) {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "widgets",
                    "No window found for the media player",
                );
            }
        }
        DeferredModal::OpenBatterySettings => {
            open_battery_settings();
        }
        DeferredModal::OpenNotificationCenter => {
            open_windows_notification_center();
        }
        DeferredModal::EnterEditMode => {
            enter_desktop_edit_mode(None);
        }
        DeferredModal::NoteEditor { widget_id } => {
            let snapshot = WIDGETS_HOST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let host = g.as_ref()?;
                    let inst = host.widget_instance(widget_id)?;
                    let mut eff_theme = host.config.theme.clone();
                    eff_theme.blur_enabled = host.tokens.effects.blur_enabled;
                    let (notes, current) = inst.note_book();
                    Some((notes, current, host.lang, eff_theme))
                })
            });
            if let Some((notes, current, lang, theme)) = snapshot {
                if let Some((notes, current)) = show_note_editor(notes, current, lang, &theme) {
                    WIDGETS_HOST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(host) = g.as_mut() {
                                if let Some(inst) = host.widget_instance_mut(widget_id) {
                                    inst.set_note_book(notes, current);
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
                    let mut eff_theme = host.config.theme.clone();
                    eff_theme.blur_enabled = host.tokens.effects.blur_enabled;
                    Some((cur_secs, host.lang, eff_theme))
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
                    let mut eff_theme = host.config.theme.clone();
                    eff_theme.blur_enabled = host.tokens.effects.blur_enabled;
                    Some((
                        inst,
                        host.config.topbar.weather.clone(),
                        host.lang,
                        eff_theme,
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
                                let (x_dip, y_dip) = (slot.x_dip, slot.y_dip);
                                *slot = WidgetInstance {
                                    x_dip,
                                    y_dip,
                                    ..live_inst.clone()
                                };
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
                                host.settle_widget(widget_id);
                                if let Some(raw) = host.find_hwnd_by_id(widget_id) {
                                    host.start_glide(raw);
                                }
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
                        let (x_dip, y_dip) = (slot.x_dip, slot.y_dip);
                        *slot = WidgetInstance {
                            x_dip,
                            y_dip,
                            ..outcome.instance
                        };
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
            let title = WIDGETS_HOST.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|h| h.lang))
                    .unwrap_or(UiLang::En)
                    .t("widgets.photos_pick")
                    .trim_end_matches(['.', '…'])
                    .to_string()
            });
            // Pass HWND::default() instead of the HWND_BOTTOM desktop widget so the native
            // Windows file dialog always opens cleanly in the foreground.
            if let Some(path) = pick_image_path(HWND::default(), &title) {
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
                c.try_borrow().ok().and_then(|g| {
                    let h = g.as_ref()?;
                    let mut eff_theme = h.config.theme.clone();
                    eff_theme.blur_enabled = h.tokens.effects.blur_enabled;
                    Some((h.lang, eff_theme))
                })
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
                    let mut eff_theme = host.config.theme.clone();
                    eff_theme.blur_enabled = host.tokens.effects.blur_enabled;
                    Some((inst, host.lang, eff_theme))
                })
            });
            let Some((inst, lang, theme)) = menu_info else {
                return;
            };
            // Short on purpose: everything else lives on the widget itself or in its settings.
            let item =
                |id: usize, label: String, danger: bool| PopoverEntry::Item { id, label, danger };
            let choice =
                |id: usize, on: bool, text: &str| PopoverEntry::action(id, text, None, on, false);
            let mut entries = vec![item(
                CMD_WIDGET_SETTINGS,
                lang.t("widgets.settings_title").to_string(),
                false,
            )];
            match inst.active_stack_kind() {
                WidgetKind::Photos if !inst.photo_path.trim().is_empty() => {
                    entries.push(item(
                        CMD_PHOTO_NEXT,
                        lang.t("widgets.photos_next").to_string(),
                        false,
                    ));
                }
                WidgetKind::PinnedWindow => {
                    entries.push(item(
                        CMD_PIN_PICK,
                        lang.t("widgets.pick_window").to_string(),
                        false,
                    ));
                    entries.push(choice(
                        CMD_PIN_TOPMOST,
                        inst.pinned_topmost,
                        lang.t("widgets.pin_topmost"),
                    ));
                }
                _ => {}
            }
            let sizes = inst.kind.supported_sizes();
            if sizes.len() > 1 {
                entries.push(PopoverEntry::Separator);
                for (i, &sz) in sizes.iter().enumerate() {
                    entries.push(choice(
                        CMD_SIZE_BASE + i,
                        inst.size == sz,
                        widget_size_label(sz, lang),
                    ));
                }
            }
            entries.push(PopoverEntry::Separator);
            entries.push(item(
                CMD_EDIT_LAYOUT,
                lang.t("widgets.edit_desktop").to_string(),
                false,
            ));
            entries.push(PopoverEntry::Separator);
            entries.push(item(
                CMD_REMOVE_WIDGET,
                lang.t("widgets.remove").to_string(),
                true,
            ));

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
                if (CMD_SIZE_BASE..CMD_SIZE_BASE + 16).contains(&cmd) {
                    let size_idx = cmd - CMD_SIZE_BASE;
                    let size = host
                        .widget_instance(widget_id)
                        .and_then(|w| w.kind.supported_sizes().get(size_idx).copied());
                    if let Some(size) = size {
                        host.set_widget_size(widget_id, size);
                    }
                    return DeferredModal::None;
                }
                match cmd {
                    CMD_WIDGET_SETTINGS => DeferredModal::WidgetSettings { widget_id },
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
                    CMD_EDIT_LAYOUT => DeferredModal::EnterEditMode,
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
    if has_changes {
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
                        let new_id = host.config.widgets.add_widget_on_monitor(
                            kind,
                            size,
                            mon_idx,
                            20.0,
                            20.0,
                            work_w_dip - 20.0,
                            work_h_dip - 20.0,
                        );
                        if let Some(inst) = host.widget_instance_mut(new_id) {
                            inst.calendar_sunday_first =
                                glass_win_shell::region_first_weekday() == 6;
                        }
                        if let Some((dx, dy)) = outcome.drop_pos_px {
                            let (dw, dh) = size.dimensions_dip();
                            let x_dip = ((dx - mon.work_rect.left) as f32 * scale - dw * 0.5)
                                .clamp(0.0, (work_w_dip - dw).max(0.0));
                            let y_dip = ((dy - mon.work_rect.top) as f32 * scale - dh * 0.5)
                                .clamp(0.0, (work_h_dip - dh).max(0.0));
                            if let Some(inst) = host.widget_instance_mut(new_id) {
                                inst.x_dip = x_dip;
                                inst.y_dip = y_dip;
                            }
                            host.settle_widget(new_id);
                        }
                    }
                    host.config.widgets.validate_and_clamp();
                    host.reconcile_windows();
                    host.emit_timer_snapshot();
                    host.emit_config_changed(false);
                }
            }
        });
    }
    if outcome.enter_edit_mode {
        let mon = glass_gfx::monitor_from_cursor();
        let dock_top = query_live_dock_rect_px(mon.rect).map(|r| r.top);
        enter_desktop_edit_mode(dock_top);
    }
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
                            host.tokens = build_widget_tokens(&host.config, next);
                            host.flipped_tokens = build_flipped_tokens(&host.config, next);
                            host.reconcile_windows();
                            host.render_all();
                        }
                    }
                }
            });
            LRESULT(1)
        }
        WM_APP_WIDGET_WEATHER_READY => {
            let batch: Vec<(WeatherKey, Option<WeatherSnapshot>)> = PENDING_WEATHER_BATCH
                .lock()
                .ok()
                .map(|mut g| g.drain(..).collect())
                .unwrap_or_default();
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        host.weather_fetching = false;
                        let mut fresh = false;
                        for (k, result) in batch {
                            match result {
                                Some(snap) => {
                                    host.weather_retry.remove(&k);
                                    host.weather_map.insert(k, snap);
                                    fresh = true;
                                }
                                None => {
                                    let failures =
                                        host.weather_retry.get(&k).map_or(1, |&(_, n)| n + 1);
                                    let at = Instant::now() + weather_retry_delay(failures);
                                    host.weather_retry.insert(k, (at, failures));
                                    host.last_weather_fetch.remove(&k);
                                }
                            }
                        }
                        if fresh {
                            host.render_all();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_WIDGETS_MEDIA => {
            let next_media = PENDING_WIDGET_MEDIA.lock().ok().and_then(|mut g| g.take());
            if let Some(item_opt) = next_media {
                WIDGETS_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(host) = g.as_mut() {
                            let (track, thumb) = match item_opt {
                                Some(item) => (Some(item.info), item.thumbnail),
                                None => (None, None),
                            };
                            host.apply_media_update(track, thumb, true);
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
                        if id == TIMER_MEDIA_LYRIC_ID {
                            host.stop_lyric_timer();
                            host.refresh_media_cards(true);
                            return;
                        }
                        if id == TIMER_MEDIA_TICK_ID {
                            host.refresh_media_cards(false);
                            return;
                        }
                        if id == TIMER_STACK_SAVE_ID {
                            let _ = KillTimer(hwnd, TIMER_STACK_SAVE_ID);
                            host.emit_config_changed(false);
                            return;
                        }
                        if id == TIMER_MEDIA_REFRESH_ID {
                            let _ = KillTimer(hwnd, TIMER_MEDIA_REFRESH_ID);
                            host.trigger_media_fetch();
                            return;
                        }
                        if id == TIMER_MEDIA_VIZ_ID {
                            host.refresh_media_viz_tick();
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
                                host.persist_clocks();
                                host.sync_timers();
                                for msg in finished_toasts {
                                    (host.callback)(WidgetsAction::TimerFinished(msg));
                                }
                            }
                            // The one-shot period set for a dark screen must follow the deadline.
                            if host.power_paused {
                                host.sync_timers();
                            }
                            host.emit_timer_snapshot_ex(false);
                            return;
                        }
                        if !host.is_visible() {
                            host.sync_timers();
                            return;
                        }
                        if id == TIMER_CLOCK_SEC_ID {
                            host.advance_clock();
                        } else if id == TIMER_DAY_ID {
                            let _ = KillTimer(hwnd, TIMER_DAY_ID);
                            host.day_timer_on = false;
                            host.advance_clock();
                            host.sync_timers();
                        } else if id == TIMER_SLOW_TICK_ID {
                            host.advance_clock();

                            let has_battery_consumer = host.config.widgets.items.iter().any(|w| {
                                let eff = w.active_stack_kind();
                                eff == WidgetKind::Battery
                                    || (eff == WidgetKind::Notifications && w.notif_show_battery)
                            });
                            let bat_changed = if has_battery_consumer {
                                let prev_charging = host.battery.is_charging;
                                let next_bat = query_battery_snapshot();
                                let changed = next_bat.percent != host.battery.percent
                                    || next_bat.is_charging != host.battery.is_charging
                                    || next_bat.battery_saver != host.battery.battery_saver;
                                host.battery = next_bat;
                                if !prev_charging && host.battery.is_charging {
                                    // Smart Stack auto-rotation: surface Battery when charger plugs in!
                                    for inst in &mut host.config.widgets.items {
                                        if inst.kind == WidgetKind::Stack && inst.stack_smart_rotate
                                        {
                                            if let Some(pos) = inst
                                                .stack_items
                                                .iter()
                                                .position(|&k| k == WidgetKind::Battery)
                                            {
                                                inst.stack_index = pos;
                                            }
                                        }
                                    }
                                }
                                changed
                            } else {
                                false
                            };

                            // Advance Photos slideshow widgets when their configured interval elapses
                            let mut to_redraw: Vec<isize> = Vec::new();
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
                                    to_redraw.push(raw);
                                }
                            }

                            if bat_changed {
                                for (&raw, lw) in &host.live {
                                    if to_redraw.contains(&raw) {
                                        continue;
                                    }
                                    let needs_repaint = host
                                        .config
                                        .widgets
                                        .items
                                        .iter()
                                        .find(|w| w.id == lw.id)
                                        .map(|w| match w.active_stack_kind() {
                                            WidgetKind::Battery => true,
                                            WidgetKind::Notifications => w.notif_show_battery,
                                            _ => false,
                                        })
                                        .unwrap_or(false);
                                    if needs_repaint {
                                        to_redraw.push(raw);
                                    }
                                }
                            }
                            for raw in to_redraw {
                                host.render_widget_by_hwnd(raw);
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
                                    let dh = host.desktop_host;
                                    let changed = host
                                        .live
                                        .get_mut(&raw)
                                        .map(|lw| {
                                            let prev = lw.pin_status;
                                            lw.sync_pinned_thumb(
                                                &inst,
                                                dh.as_ref(),
                                                rad,
                                                widget_opacity,
                                                true,
                                            );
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
        if glass_gfx::quits_on_close(msg) {
            return LRESULT(0);
        }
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
    if msg == WM_SETTINGCHANGE && wparam.0 == SPI_SETDESKWALLPAPER.0 as usize {
        WIDGETS_HOST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(host) = g.as_mut() {
                    // Every widget window gets the broadcast; re-read once.
                    host.refresh_wallpaper();
                }
            }
        });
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
                let cursor_id = WIDGETS_HOST.with(|c| {
                    let g = c.try_borrow().ok()?;
                    let lw = g.as_ref()?.live.get(&raw)?;
                    if lw.resizing.is_some()
                        || lw.hovered_action == Some(WidgetHitAction::ResizeNext)
                    {
                        Some(IDC_SIZENWSE)
                    } else if lw.dragging {
                        Some(IDC_SIZEALL)
                    } else {
                        None
                    }
                });
                let cursor_id = cursor_id.unwrap_or(IDC_ARROW);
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
                            let dh = host.desktop_host;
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
                                        lw.sync_pinned_thumb(
                                            inst,
                                            dh.as_ref(),
                                            rad,
                                            opacity,
                                            visible,
                                        );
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
                            if lw.seek_drag.is_some() {
                                let x = x_px as f32 * 96.0 / lw.dpi;
                                let (w, h, id) = (lw.w_dip, lw.h_dip, lw.id);
                                let size = host
                                    .config
                                    .widgets
                                    .items
                                    .iter()
                                    .find(|i| i.id == id)
                                    .map(|i| i.size);
                                if let Some(size) = size {
                                    lw.seek_drag = Some(seek_fraction(size, w, h, x));
                                }
                                host.render_widget_by_hwnd(raw);
                                return;
                            }
                            if lw.resizing.is_some() {
                                let mut cur = POINT::default();
                                let (id, hmon_rect) = (lw.id, (lw.x_px, lw.y_px, lw.w_px, lw.h_px));
                                if GetCursorPos(&mut cur).is_ok() {
                                    let dx = cur.x - lw.drag_start_cursor.x;
                                    let dy = cur.y - lw.drag_start_cursor.y;
                                    lw.drag_moved |= dx.abs() > 3 || dy.abs() > 3;
                                    let kind = host
                                        .config
                                        .widgets
                                        .items
                                        .iter()
                                        .find(|w| w.id == id)
                                        .map(|w| w.kind);
                                    if let (true, Some(kind)) = (lw.drag_moved, kind) {
                                        let k = 96.0 / lw.dpi;
                                        let size = kind.nearest_supported_size(
                                            lw.w_dip + dx as f32 * k,
                                            lw.h_dip + dy as f32 * k,
                                        );
                                        lw.resizing = Some(size);
                                        let mon = monitor_from_point(POINT {
                                            x: hmon_rect.0 + hmon_rect.2 / 2,
                                            y: hmon_rect.1 + hmon_rect.3 / 2,
                                        });
                                        let (w, h) = size.dimensions_dip();
                                        if host.guide_overlay.is_none() {
                                            host.guide_overlay = WidgetGuideOverlay::new();
                                        }
                                        if let Some(ref mut ov) = host.guide_overlay {
                                            ov.render_guides(
                                                mon.work_rect,
                                                mon.dpi,
                                                WidgetRectDip::from_xywh(
                                                    (hmon_rect.0 - mon.work_rect.left) as f32 * k,
                                                    (hmon_rect.1 - mon.work_rect.top) as f32 * k,
                                                    w,
                                                    h,
                                                ),
                                                size.corner_radius_for(host.tokens.radii.scale),
                                                &SnapResult::default(),
                                                host.config.widgets.grid_size_dip,
                                                false,
                                                &host.tokens,
                                            );
                                        }
                                    }
                                }
                            } else if lw.dragging {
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
                                        let mon_idx = monitor_index_for_bounds(&mon);
                                        let items = &host.config.widgets.items;
                                        let src = items.iter().find(|w| w.id == my_id).cloned();
                                        let (cx, cy) =
                                            (raw_x_dip + w_dip * 0.5, raw_y_dip + h_dip * 0.5);
                                        // Over the middle of a same-size widget: join it in a stack.
                                        let stack_on = src.as_ref().and_then(|src| {
                                            let moved = WidgetInstance {
                                                monitor_index: mon_idx,
                                                ..src.clone()
                                            };
                                            items.iter().find(|t| {
                                                (cx - (t.x_dip + w_dip * 0.5)).abs() < w_dip * 0.3
                                                    && (cy - (t.y_dip + h_dip * 0.5)).abs()
                                                        < h_dip * 0.3
                                                    && can_merge_into_stack(&moved, t)
                                            })
                                        });
                                        let slot = match stack_on {
                                            Some(t) => DropSlot {
                                                x: t.x_dip,
                                                y: t.y_dip,
                                                merge: Some(t.id),
                                            },
                                            None => DropSlot {
                                                x: snap.x_dip,
                                                y: snap.y_dip,
                                                merge: None,
                                            },
                                        };
                                        let rad = src
                                            .map(|w| {
                                                w.size.corner_radius_for(host.tokens.radii.scale)
                                            })
                                            .unwrap_or(glass_core::R_WIDGET);
                                        // The widget itself follows the pointer; the frame shows
                                        // where it will settle.
                                        let (nx, ny) = (nx_raw, ny_raw);
                                        if let Some(lw_m) = host.live.get_mut(&raw) {
                                            lw_m.glide = None;
                                            lw_m.x_px = nx;
                                            lw_m.y_px = ny;
                                            lw_m.drop_slot = Some(slot);
                                        }
                                        if host.guide_overlay.is_none() {
                                            host.guide_overlay = WidgetGuideOverlay::new();
                                        }
                                        if let Some(ref mut ov) = host.guide_overlay {
                                            ov.render_guides(
                                                mon.work_rect,
                                                mon.dpi,
                                                WidgetRectDip::from_xywh(
                                                    slot.x, slot.y, w_dip, h_dip,
                                                ),
                                                rad,
                                                &if slot.merge.is_some() {
                                                    SnapResult::default()
                                                } else {
                                                    snap
                                                },
                                                host.config.widgets.grid_size_dip,
                                                host.config.widgets.snap_to_grid
                                                    && host.config.widgets.show_grid_overlay
                                                    && slot.merge.is_none(),
                                                &host.tokens,
                                            );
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
                                let next = hit_test_live_widget(
                                    &inst,
                                    lw,
                                    x,
                                    y,
                                    lw.hovered,
                                    host.config.media.lyrics_enabled,
                                );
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
                            if !lw.dragging && lw.pressed_action.take().is_some() {
                                lw.hovered = false;
                                lw.hovered_action = None;
                                host.render_widget_by_hwnd(raw);
                                return;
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
                        let locked = host.is_locked();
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
                            let act = inst.as_ref().and_then(|i| {
                                hit_test_live_widget(
                                    i,
                                    lw,
                                    x,
                                    y,
                                    lw.hovered,
                                    host.config.media.lyrics_enabled,
                                )
                            });
                            // The cover still drags the widget; a click on it is told apart on
                            // release. A bar that cannot seek is part of the card too.
                            let seek = (act == Some(WidgetHitAction::MediaSeek))
                                .then(|| {
                                    let m = host.cached_media.as_ref()?;
                                    let i = inst.as_ref()?;
                                    (m.seek_enabled && m.duration_secs > 0)
                                        .then(|| seek_fraction(i.size, lw.w_dip, lw.h_dip, x))
                                })
                                .flatten();
                            let act = act.filter(|a| {
                                !matches!(
                                    a,
                                    WidgetHitAction::MediaSeek
                                        | WidgetHitAction::MediaOpenApp
                                        | WidgetHitAction::BatteryOpenSettings
                                        | WidgetHitAction::NotificationToggle(_)
                                        | WidgetHitAction::CalendarCell(_)
                                )
                            });
                            if let Some(frac) = seek {
                                lw.seek_drag = Some(frac);
                                lw.pressed_action = None;
                                lw.locked_click_body = false;
                                lw.dragging = false;
                                need_capture = true;
                                host.render_widget_by_hwnd(raw);
                            } else if act == Some(WidgetHitAction::ResizeNext) && !locked {
                                let mut cur = POINT::default();
                                let _ = GetCursorPos(&mut cur);
                                lw.pressed_action = None;
                                lw.locked_click_body = false;
                                lw.resizing = inst.as_ref().map(|i| i.size);
                                lw.drag_moved = false;
                                lw.drag_start_cursor = cur;
                                need_capture = true;
                            } else if act.is_some() {
                                // Do NOT call SetCapture() for button clicks on WS_EX_NOACTIVATE +
                                // HWND_BOTTOM widgets: Windows fires WM_CAPTURECHANGED on non-foreground
                                // windows before WM_LBUTTONUP, which previously swallowed every click.
                                lw.pressed_action = act;
                                lw.locked_click_body = false;
                                lw.dragging = false;
                                need_capture = false;
                                host.render_widget_by_hwnd(raw);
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
                    let x = x_px as f32 * 96.0 / lw.dpi;
                    let y = y_px as f32 * 96.0 / lw.dpi;
                    let on_click = host
                        .config
                        .widgets
                        .items
                        .iter()
                        .find(|w| w.id == widget_id)
                        .and_then(|i| {
                            hit_test_live_widget(
                                i,
                                lw,
                                x,
                                y,
                                true,
                                host.config.media.lyrics_enabled,
                            )
                        })
                        .filter(|a| {
                            matches!(
                                a,
                                WidgetHitAction::MediaOpenApp
                                    | WidgetHitAction::BatteryOpenSettings
                                    | WidgetHitAction::NotificationToggle(_)
                                    | WidgetHitAction::CalendarCell(_)
                            )
                        });
                    if let Some(frac) = lw.seek_drag.take() {
                        was_dragging = true;
                        host.commit_seek(frac);
                        host.render_widget_by_hwnd(raw);
                    } else if let Some(size) = lw.resizing.take() {
                        was_dragging = true;
                        let moved = std::mem::take(&mut lw.drag_moved);
                        if let Some(ref mut ov) = host.guide_overlay {
                            ov.hide_and_release();
                        }
                        let current = host.widget_instance(widget_id).map(|w| w.size);
                        if !moved {
                            // A plain click on the corner steps to the next size.
                            result = host.handle_widget_action(raw, WidgetHitAction::ResizeNext);
                        } else if current != Some(size) {
                            host.set_widget_size(widget_id, size);
                        }
                        host.render_widget_by_hwnd(raw);
                    } else if lw.dragging {
                        was_dragging = true;
                        let moved = lw.drag_moved;
                        lw.dragging = false;
                        lw.drag_moved = false;
                        if moved {
                            host.finish_drag(raw);
                        } else if is_edit_toolbar_open() {
                            // A click while editing only selects nothing: contents are at rest.
                        } else if let Some(click) = on_click {
                            result = host.handle_widget_action(raw, click);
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
                            .and_then(|i| {
                                hit_test_live_widget(
                                    i,
                                    lw,
                                    x,
                                    y,
                                    true,
                                    host.config.media.lyrics_enabled,
                                )
                            });
                        if hit_now == Some(pressed) {
                            result = host.handle_widget_action(raw, pressed);
                        }
                        host.render_widget_by_hwnd(raw);
                    } else if lw.locked_click_body {
                        lw.locked_click_body = false;
                        if let Some(click) = on_click {
                            result = host.handle_widget_action(raw, click);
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
            let raw_delta = (wparam.0 >> 16) as i16;
            let delta = glass_gfx::wheel_page(hwnd.0 as isize, raw_delta);
            if delta == 0 {
                return LRESULT(0);
            }
            WIDGETS_HOST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(host) = g.as_mut() {
                        let wid = host.live.get(&raw).map(|lw| lw.id);
                        if let Some(wid) = wid {
                            let lyrics = host.config.media.lyrics_enabled;
                            let mut new_kind = None;
                            if let Some(inst) = host.widget_instance_mut(wid) {
                                if inst.turn_page(delta < 0, lyrics) {
                                    new_kind = Some(inst.active_stack_kind());
                                }
                            }
                            if let Some(inst) = host.widget_instance_mut(wid) {
                                if inst.kind == WidgetKind::Clock {
                                    let next = inst.clock_mode.next();
                                    inst.clock_mode = if delta < 0 { next } else { next.next() };
                                    let _ =
                                        SetTimer(host.coord_hwnd, TIMER_STACK_SAVE_ID, 600, None);
                                    host.sync_timers();
                                    host.emit_timer_snapshot();
                                    host.render_widget_by_hwnd(raw);
                                }
                            }
                            let kind = host.widget_instance_mut(wid).map(|inst| inst.kind);
                            let step: i32 = if delta < 0 { 1 } else { -1 };
                            match kind {
                                Some(WidgetKind::Calendar) => {
                                    if let Some(lw) = host.live.get_mut(&raw) {
                                        lw.cal_selected = None;
                                        lw.cal_month_offset =
                                            (lw.cal_month_offset + step).clamp(-120, 120);
                                    }
                                    host.render_widget_by_hwnd(raw);
                                }
                                Some(WidgetKind::Photos) => {
                                    let turned = host
                                        .live
                                        .get_mut(&raw)
                                        .is_some_and(|lw| lw.cycle_photo(step as isize));
                                    if turned {
                                        host.render_widget_by_hwnd(raw);
                                    }
                                }
                                Some(WidgetKind::Notes) => {
                                    if let Some(inst) = host
                                        .widget_instance_mut(wid)
                                        .filter(|inst| !inst.note_others.is_empty())
                                    {
                                        inst.show_next_note();
                                        let _ = SetTimer(
                                            host.coord_hwnd,
                                            TIMER_STACK_SAVE_ID,
                                            600,
                                            None,
                                        );
                                        host.render_widget_by_hwnd(raw);
                                    }
                                }
                                _ => {}
                            }
                            if let Some(k) = new_kind {
                                let _ = SetTimer(host.coord_hwnd, TIMER_STACK_SAVE_ID, 600, None);
                                host.on_stack_cycled(raw, k);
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
                        let Some(lw) = host.live.get_mut(&raw) else {
                            return;
                        };
                        if let Some(frac) = lw.seek_drag.take() {
                            host.commit_seek(frac);
                            host.render_widget_by_hwnd(raw);
                            return;
                        }
                        let resized = lw.resizing.take().is_some();
                        let dragged = std::mem::take(&mut lw.dragging);
                        let moved = std::mem::take(&mut lw.drag_moved);
                        if resized {
                            if let Some(ref mut ov) = host.guide_overlay {
                                ov.hide_and_release();
                            }
                        }
                        if dragged && moved {
                            host.finish_drag(raw);
                        }
                        if resized || dragged {
                            host.render_widget_by_hwnd(raw);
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
                cached_media_art_bgra: None,
                cached_media_accent: None,
                power_paused: false,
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
                host.energy_saver_active = if config.battery.reduce_effects_on_battery_saver {
                    is_energy_saver_effective()
                } else {
                    false
                };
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
                    h.live.values().any(|lw| lw.glide.is_some())
                        || (h.wants_media_viz() && !audio_viz_is_quiet())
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
                    .map(|h| h.live.values().any(|lw| lw.glide.is_some()))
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
                        g.as_ref()
                            .map(|h| (h.config.theme.clone(), h.lang, h.config.widgets.items.len()))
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
