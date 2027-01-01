//! Standalone Floating **Glass Island** (iOS Dynamic Island style).
//!
//! Runs independently of TopBar (`config.topbar.enabled == false` supported!) whenever
//! `config.topbar.glass_island_enabled && config.topbar.glass_island.mode != GlassIslandMode::TopBarNotch`.
//!
//! Key architecture invariants:
//! - Pre-allocated transparent DComp HWND (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW |
//!   WS_EX_NOACTIVATE | WS_EX_TOPMOST`) sized to max expanded bounds (`444 × 210 DIP` scaled by
//!   `standalone_scale`) with `RoundedBlurBackdrop` on Win11 and `GlassBackdropWindow` fallback on Win10
//!   — zero swapchain resizes during morphing!
//! - **Native click-through**: applies a tight rounded `HRGN` (`CreateRoundRectRgn` +
//!   `SetWindowRgn(hwnd, rgn, false)`, quantized dedup) around the live pill rect so apps,
//!   desktop icons, and the Dock outside the pill stay 100% clickable across all processes
//!   (Win32 `WM_NCHITTEST -> HTTRANSPARENT` alone only passes through same-thread windows).
//! - iOS Dynamic Island spring morph (`IOS_ISLAND_MORPH`): morphs width, height, corner radius
//!   (`18 -> 22 -> 24`), content alpha, and subtle scale (`0.95 -> 1.0`), 100% interruptible.
//! - Strictly 0% idle CPU: no polling loops, one-shot minute-aligned clock tick while visible,
//!   one-shot revert deadline timer, and `36 ms` EQ timer ONLY when playing + `visualizer_in_island`
//!   + visible + `!reduced_motion` + `!suspended` + `!fullscreen_hidden`.
//! - Safe teardown: drops `shelf_icons`, `art_bitmap`, `GfxSurface` & `StandaloneBackdrop`,
//!   calls `RevokeDragDrop`, then `DestroyWindow`, clears `register_glass_island_standalone_hwnd(0)`,
//!   `set_glass_island_standalone_active(false)`, `report_banner_obstacle`, and uninstalls any
//!   active `WH_MOUSE_LL` outside-click hook.

mod events;
mod expanded;
mod home;
mod hover_peek;
mod input;
mod placement;
mod resting;
mod tabs;
mod wndproc;

use crate::island_common::{
    draw_compact_transport, draw_text_solid, fmt_mmss, IslandPaint, LayerMaskGuard, TrackSwap,
};
use crate::island_drop::{IslandDropCallbacks, IslandDropTarget};
use crate::island_mixer::{self, Mixer, MixerStyle};
use crate::island_notice::{Notice, NoticeStrip};
use crate::island_notifications::{self, Inbox, InboxHit, InboxStyle};
use crate::lyrics_card::{LyricsBrowse, LYRICS_CARD_H};
use crate::notch_island::cam_probe_due;
use crate::notch_island::{
    connected_chips, draw_inline_bt_card, draw_inline_level_card, draw_inline_power_card,
    draw_inline_toast, draw_island_header, draw_layout_inline_badge, format_clock_hm,
    format_localized_date, glyph_tip, island_lyrics, source_badge, toast_size, IslandHeader,
    IslandTab, NotchHitAction, WAVE_STAGE_H,
};
use glass_core::config::LogLevel;
use glass_core::logging::{log_msg, log_once};
use glass_core::IslandScreen;
use glass_core::{
    AppConfig, GlassIslandConfig, GlassIslandMode, Spring, SpringConfig, SurfaceRole, R_HERO,
};
use glass_gfx::{
    color_with_alpha, contrast_ratio, contrasting_text_on, draw_beat_reactive_rim_duo_intensity,
    draw_device_chips, draw_device_glyph, draw_inset_row_divider, draw_specular_rim,
    draw_synchronized_soundwave, draw_vec_music_note, draw_vec_progress_ring, draw_vec_timer,
    draw_vec_transfer_arrow, monitor_from_cursor, os_backdrop_tier, pulse_velocity_for_peak,
    relative_luminance, resolve_visualizer_duo_colors, show_glass_popover_themed_rtl, DesignTokens,
    FontWeight, GfxSurface, GlassBackdropWindow, IconBitmap, OsBackdropTier, PopoverAnchor,
    PopoverEntry, RoundedBlurBackdrop, TextAlign, CARD_PULSE_PEAK_DELTA, REDUCED_MOTION_FADE_MS,
};
use glass_gfx::{monitor_from_point, MonitorBounds};
use glass_gfx::{ControlLight, HoverFade};
use glass_powertools::{
    current_glass_island_config, dispatch_glass_island_timer_command, drain_glass_island_events,
    get_glass_island_bt_devices_snapshot, get_glass_island_timer_snapshot,
    get_glass_island_transfer_snapshot, glass_island_clock_24h, glass_island_dock_clearance,
    glass_island_shelf_add_paths, glass_island_shelf_items, glass_island_shelf_remove,
    latest_glass_island_media, register_glass_island_standalone_hwnd, report_banner_obstacle,
    retracted_island_transform, sanitize_layout_tag, set_glass_island_standalone_active,
    BannerObstacleSource, IslandBluetoothCard, IslandEvent, IslandLevelCard, IslandNote,
    IslandNoteQueue, IslandPowerCard, IslandPriorityQueue, IslandShelfItem, IslandTimerCommand,
    IslandTimerSnapshot, IslandToast, IslandTransferSnapshot, TopEdgeDwellState, TOP_EDGE_DWELL_MS,
    TOP_EDGE_ZONE_DIP, WM_APP_ISLAND_EVENT,
};
use glass_win_shell::enumerate_monitors;
use glass_win_shell::{
    audio_viz_frame, audio_viz_is_quiet, audio_viz_set_client, cached_mic_muted,
    control_media_session_async, control_media_session_async_notify, copy_files_to_clipboard_hdrop,
    extract_icon_from_path, focus_media_source_window, get_battery_info,
    is_camera_event_driven_live, is_camera_in_use, is_foreground_window_maximized_on,
    open_windows_notification_center, pick_next_media_source, poke_active_media_session_monitor,
    sample_viz_bars, seek_media_session, start_native_file_drag, toggle_master_mic_mute_returning,
    LocalDateTime, MediaControlCmd, MediaRepeatMode, MediaThumbnail, MediaTrackInfo,
    VIZ_CLIENT_ISLAND,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1RoundedRectangleGeometry, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{RegisterDragDrop, RevokeDragDrop};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, LoadCursorW,
    PostMessageW, RegisterClassExW, SetTimer, SetWindowPos, SetWindowsHookExW, ShowWindow,
    UnhookWindowsHookEx, HHOOK, HMENU, HTCLIENT, HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW,
    MA_NOACTIVATE, MSLLHOOKSTRUCT, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_HIDE, WH_MOUSE_LL, WM_APP, WM_CAPTURECHANGED, WM_DPICHANGED, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCHITTEST, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use wndproc::standalone_wnd_proc;

const CANVAS_W_DIP: f32 = 448.0;
const CANVAS_H_DIP: f32 = crate::notch_island::NOTCH_MAX_EXT_DIP + 4.0;
const REST_H_DIP: f32 = 36.0;
const REST_R_DIP: f32 = 18.0;
const PEEK_R_DIP: f32 = 22.0;
const EXPANDED_R_DIP: f32 = R_HERO;
const WAVE_BARS: usize = 28;
const MICRO_WAVE_BARS: usize = 5;
const MAX_SHELF_ICONS: usize = 16;

const TIMER_DEADLINE_ID: usize = 201;
const TIMER_EQ_ID: usize = 202;
const TIMER_CLOCK_ID: usize = 203;
const TIMER_DWELL_ID: usize = 204;
/// Repeats only while the volume list is open.
const TIMER_MIXER_ID: usize = 205;
/// One shot, at the next lyric line.
const TIMER_LYRIC_ID: usize = 206;
const WM_APP_ISLAND_ART_READY: u32 = WM_APP + 251;
const WM_APP_ISLAND_OUTSIDE_CLICK: u32 = WM_APP + 252;
const WM_APP_ISLAND_SHELF_ICON: u32 = WM_APP + 253;

const MEDIA_GLANCE_TTL: Duration = Duration::from_millis(5_200);
const LAYOUT_FLASH_TTL: Duration = Duration::from_millis(1_350);
const BT_CARD_TTL: Duration = Duration::from_millis(3_800);
const POWER_CARD_TTL: Duration = Duration::from_millis(3_200);
const LEVEL_CARD_TTL: Duration = Duration::from_millis(1_850);
const HUD_TTL: Duration = Duration::from_millis(2_300);
const NOTIF_TTL: Duration = Duration::from_millis(5_500);
const HOVER_LEAVE_GRACE: Duration = Duration::from_millis(210);

const CTX_SETTINGS: usize = 1;
const CTX_TOGGLE_EDGE: usize = 2;
const CTX_ATTACH_TOPBAR: usize = 3;
const CTX_TOGGLE_TOPBAR: usize = 4;
const CTX_SYSTEM_MENU: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub enum StandaloneIslandAction {
    OpenSettings,
    OpenSpotlight,
    OpenControlCenter,
    OpenWidgets,
    OpenSystemMenu,
    OpenCalendar,
    SwitchIslandMode(GlassIslandMode),
    /// A theme picked in a popup while there is no TopBar to report it.
    SetDarkMode(bool),
    ToggleTopBar,
    NotificationClick(u32),
}

#[derive(Debug, Clone, PartialEq)]
enum IslandView {
    Resting,
    HoverPeek,
    Expanded,
    HudToast(IslandToast),
    BluetoothCard(IslandBluetoothCard),
    PowerCard(IslandPowerCard),
    LevelCard(IslandLevelCard),
    Notification {
        id: u32,
        app_name: String,
        title: String,
        body: String,
    },
}

enum IslandHitOutcome {
    None,
    Action(StandaloneIslandAction),
    NotificationClick(u32),
    ToggleMicMute,
    CopyShelf(Vec<String>),
    OpenTransfer,
}

/// The screen the floating Island belongs on; the primary one while the chosen is unplugged.
fn island_monitor(screen: IslandScreen) -> MonitorBounds {
    let number = match screen {
        IslandScreen::All => return monitor_from_cursor(),
        IslandScreen::Main => 0,
        IslandScreen::Screen(n) => n as usize,
    };
    let monitors = enumerate_monitors();
    match monitors.get(number).or_else(|| monitors.first()) {
        Some(m) => monitor_from_point(windows::Win32::Foundation::POINT {
            x: (m.rect.left + m.rect.right) / 2,
            y: (m.rect.top + m.rect.bottom) / 2,
        }),
        None => monitor_from_cursor(),
    }
}

static STANDALONE_HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
static ISLAND_COVER: glass_win_shell::CoverRequest = glass_win_shell::CoverRequest::new();
static CAM_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static CAM_ACTIVE: AtomicBool = AtomicBool::new(false);
static PENDING_ART: Mutex<Option<(String, Option<MediaThumbnail>)>> = Mutex::new(None);
type PendingShelfIcon = (String, Option<(u32, u32, Vec<u8>)>);
static PENDING_SHELF_ICONS: Mutex<Vec<PendingShelfIcon>> = Mutex::new(Vec::new());

struct StandaloneDropCb;
impl IslandDropCallbacks for StandaloneDropCb {
    fn on_drag_enter(&self, _screen_x: i32, _screen_y: i32) -> bool {
        ISLAND_STATE.with(|c| {
            let Ok(mut g) = c.try_borrow_mut() else {
                return false;
            };
            let Some(st) = g.as_mut() else {
                return false;
            };
            if !st.visible || !st.island_cfg.show_shelf {
                return false;
            }
            st.drag_hover = true;
            st.pq.set_drag(true);
            st.retract_s.set_target(1.0);
            if !matches!(st.view, IslandView::Expanded) {
                st.view = IslandView::Expanded;
                st.revert_at = None;
                st.hover_leave_at = None;
            }
            st.select_tab(IslandTab::Shelf);
            st.retarget();
            st.render();
            true
        })
    }

    fn on_drag_over(&self, _screen_x: i32, _screen_y: i32) -> bool {
        ISLAND_STATE.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|st| st.visible && st.island_cfg.show_shelf))
                .unwrap_or(false)
        })
    }

    fn on_drag_leave(&self) {
        ISLAND_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(st) = g.as_mut() {
                    if st.drag_hover {
                        st.drag_hover = false;
                        st.pq.set_drag(false);
                        if st.visible && !st.animating {
                            st.render();
                        }
                    }
                }
            }
        });
    }

    fn on_drop(&self, _screen_x: i32, _screen_y: i32, paths: Vec<String>) -> bool {
        let accepted = ISLAND_STATE.with(|c| {
            let Ok(mut g) = c.try_borrow_mut() else {
                return false;
            };
            let Some(st) = g.as_mut() else {
                return false;
            };
            st.drag_hover = false;
            st.pq.set_drag(false);
            if !st.visible || !st.island_cfg.show_shelf || paths.is_empty() {
                return false;
            }
            let _ = glass_island_shelf_add_paths(&paths);
            st.sync_external_snapshots();
            st.pq.set_expanded(true);
            st.retract_s.set_target(1.0);
            st.view = IslandView::Expanded;
            st.select_tab(IslandTab::Shelf);
            st.retarget();
            st.render();
            true
        });
        accepted
    }
}

thread_local! {
    static ISLAND_CLASS_REG: Cell<bool> = const { Cell::new(false) };
    static ISLAND_STATE: RefCell<Option<StandaloneState>> = const { RefCell::new(None) };
    static ISLAND_CALLBACK: RefCell<Option<Box<dyn FnMut(StandaloneIslandAction)>>> = const { RefCell::new(None) };
}

pub(crate) fn emit_action(action: StandaloneIslandAction) {
    // Invoke callback without holding `ISLAND_STATE` so callers may safely re-enter `apply_config`.
    let cb = ISLAND_CALLBACK.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(mut f) = cb {
        f(action);
        ISLAND_CALLBACK.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if g.is_none() {
                    *g = Some(f);
                }
            }
        });
    }
}

unsafe extern "system" fn island_outside_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if code >= 0 {
            let msg = wparam.0 as u32;
            if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN {
                let raw = STANDALONE_HOOK_HWND.load(Ordering::Acquire);
                if raw != 0 && lparam.0 != 0 {
                    let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                    let _ = PostMessageW(
                        HWND(raw as *mut _),
                        WM_APP_ISLAND_OUTSIDE_CLICK,
                        WPARAM(info.pt.x as usize),
                        LPARAM(info.pt.y as isize),
                    );
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }))
    .unwrap_or_else(|_| CallNextHookEx(None, code, wparam, lparam))
}

struct TransformGuard<'a>(&'a ID2D1DeviceContext);
impl Drop for TransformGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            self.0.SetTransform(&Matrix3x2::identity());
        }
    }
}

enum StandaloneBackdrop {
    Win11(RoundedBlurBackdrop),
    Win10(GlassBackdropWindow),
    None,
}

impl StandaloneBackdrop {
    fn new_for_hwnd(hwnd: HWND, dark: bool, blur_enabled: bool, blur_sigma: f32) -> Self {
        if !blur_enabled {
            return Self::None;
        }
        match os_backdrop_tier() {
            OsBackdropTier::Win11RoundedBlur => {
                if let Ok(rb) = RoundedBlurBackdrop::new(hwnd, blur_sigma) {
                    return Self::Win11(rb);
                }
                if let Some(bw) = GlassBackdropWindow::new_with_blur(dark, true) {
                    return Self::Win10(bw);
                }
                Self::None
            }
            OsBackdropTier::Win10ClippedGlass => {
                if let Some(bw) = GlassBackdropWindow::new_with_blur(dark, true) {
                    return Self::Win10(bw);
                }
                Self::None
            }
            OsBackdropTier::BasicFallback => Self::None,
        }
    }

    fn reconfigure(&mut self, hwnd: HWND, dark: bool, blur_enabled: bool, blur_sigma: f32) {
        if !blur_enabled {
            self.hide();
            *self = Self::None;
            return;
        }
        let tier = os_backdrop_tier();
        match self {
            Self::Win11(_) if tier == OsBackdropTier::Win11RoundedBlur => {}
            Self::Win10(ref bw) if tier == OsBackdropTier::Win10ClippedGlass => {
                bw.set_blur_enabled(true, dark);
            }
            Self::None if tier == OsBackdropTier::BasicFallback => {}
            _ => {
                self.hide();
                *self = Self::new_for_hwnd(hwnd, dark, true, blur_sigma);
            }
        }
    }

    fn hide(&mut self) {
        match self {
            Self::Win11(ref mut rb) => rb.set_visible(false),
            Self::Win10(ref bw) => bw.hide(),
            Self::None => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn update_pill_only(
        &mut self,
        hwnd: HWND,
        win_x: i32,
        win_y: i32,
        pill_x_px: f32,
        pill_y_px: f32,
        pill_w_px: f32,
        pill_h_px: f32,
        radius_px: f32,
        opacity: f32,
        dark: bool,
    ) {
        match self {
            Self::Win11(ref mut rb) => {
                rb.set_dark(dark);
                rb.update_pill_opacity(
                    pill_x_px, pill_y_px, pill_w_px, pill_h_px, radius_px, opacity,
                );
            }
            Self::Win10(ref bw) => {
                if opacity <= 0.35 {
                    bw.hide();
                    return;
                }
                bw.sync_rounded(
                    hwnd,
                    win_x + pill_x_px.round() as i32,
                    win_y + pill_y_px.round() as i32,
                    pill_w_px.round().max(1.0) as i32,
                    pill_h_px.round().max(1.0) as i32,
                    radius_px.round().max(0.0) as i32,
                );
            }
            Self::None => {}
        }
    }
}

struct StandaloneState {
    backdrop_read: bool,
    hwnd: HWND,
    backdrop: StandaloneBackdrop,
    /// Shared with a frame being drawn, so its parts can change the rest of the state.
    surface: Option<Rc<GfxSurface>>,
    config: AppConfig,
    island_cfg: GlassIslandConfig,
    /// The lyrics view takes the whole card.
    lyrics_big: bool,
    browse: LyricsBrowse,
    tokens: DesignTokens,
    mon_dpi: f32,
    eff_dpi: f32,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    visible: bool,
    suspended: bool,
    fullscreen_hidden: bool,
    /// Hard shell suspension (Xbox Full Screen Experience).
    shell_suspended: bool,
    view: IslandView,
    /// The last open view: a card keeps its content while it fades away.
    shown: IslandView,
    hovered: bool,
    tracking_mouse: bool,
    hover_action: Option<NotchHitAction>,
    pressed_action: Option<NotchHitAction>,
    width_s: Spring,
    height_s: Spring,
    radius_s: Spring,
    content_alpha: Spring,
    scale_s: Spring,
    active_tab: IslandTab,
    tab_indicator_s: Spring,
    tab_fade_s: Spring,
    tab_dir: f32,
    layout_flash: Option<(String, Instant)>,
    layout_pill_s: Spring,
    transfer_snap: Option<IslandTransferSnapshot>,
    transfer_progress_s: Spring,
    level_s: Spring,
    shelf_items: Vec<IslandShelfItem>,
    shelf_icons: HashMap<String, IconBitmap>,
    shelf_icons_pending: HashSet<String>,
    bt_devices: Vec<IslandBluetoothCard>,
    drag_hover: bool,
    drag_out_origin: Option<(f32, f32, Vec<String>)>,
    last_applied_rgn: Option<(i32, i32, i32, i32, i32)>,
    media: Option<MediaTrackInfo>,
    mic_active: bool,
    cam_active: bool,
    timer_snap: Option<IslandTimerSnapshot>,
    battery: Option<(u8, bool)>,
    last_cam_probe: Option<Instant>,
    recovering: bool,
    art_key: String,
    art_retry_after: Option<Instant>,
    art_bitmap: Option<IconBitmap>,
    swap: TrackSwap,
    art_accent: Option<D2D1_COLOR_F>,
    /// Springs moved in the last frame, equalizer aside.
    moving: bool,
    eq_bars: [f32; 4],
    micro_bars: [f32; MICRO_WAVE_BARS],
    expanded_bars: [f32; WAVE_BARS],
    eq_phase: f32,
    beat_pulse: f32,
    media_pos_base_secs: f64,
    media_pos_anchor: Instant,
    media_pos_track_sig: String,
    /// Wall time until the lyrics on screen change.
    lyric_wake: Option<u32>,
    hover_fade: HoverFade<NotchHitAction>,
    hover_moving: bool,
    /// The pointer moved over a lit button: paint once on the next frame.
    repaint: bool,
    eq_timer_armed: bool,
    clock_timer_armed: bool,
    dwell_timer_armed: bool,
    mixer_timer_armed: bool,
    pq: IslandPriorityQueue,
    dwell: TopEdgeDwellState,
    retract_s: Spring,
    started_at: Instant,
    mon_rect: RECT,
    revert_at: Option<Instant>,
    notes: IslandNoteQueue,
    notice: NoticeStrip,
    inbox: Inbox,
    mixer: Mixer,
    hover_leave_at: Option<Instant>,
    outside_hook: HHOOK,
    hit_rects: Vec<(D2D_RECT_F, NotchHitAction)>,
    seek_bar_rect: Option<(D2D_RECT_F, u32)>,
    cached_art_clip: Option<(
        (u64, i32, i32, i32, i32, i32),
        ID2D1RoundedRectangleGeometry,
    )>,
    cached_pill_mask: Option<(
        (u64, i32, i32, i32, i32, i32),
        ID2D1RoundedRectangleGeometry,
    )>,
    last_frame: Instant,
    animating: bool,
    last_dock_clear: f32,
}

impl StandaloneState {
    fn is_mode_active(cfg: &AppConfig) -> bool {
        cfg.topbar.glass_island_enabled
            && cfg.topbar.glass_island.mode != GlassIslandMode::TopBarNotch
    }

    fn compute_tokens(cfg: &AppConfig) -> DesignTokens {
        DesignTokens::from_theme(&Self::live_theme(cfg))
    }

    /// The saved theme with the blur as it should be right now.
    fn live_theme(cfg: &AppConfig) -> glass_core::ThemeConfig {
        glass_core::ThemeConfig {
            blur_enabled: cfg.effective_blur(glass_win_shell::is_energy_saver_effective()),
            ..cfg.theme.clone()
        }
    }

    fn select_tab(&mut self, tab: IslandTab) {
        if self.active_tab != tab {
            self.tab_dir = if tab.index() > self.active_tab.index() {
                1.0
            } else {
                -1.0
            };
            self.active_tab = tab;
            if tab == IslandTab::Notifications {
                self.inbox.rewind();
                // The list shows everything that was waiting.
                self.notes.clear();
                self.notice.hide_app();
            } else if tab == IslandTab::Mixer {
                self.mixer.rewind();
                island_mixer::refresh();
            }
            self.tab_indicator_s.set_target(tab.index() as f32);
            self.tab_fade_s.config = glass_gfx::paced_spring(SpringConfig::MACOS_FADE);
            self.tab_fade_s.snap(0.0);
            self.tab_fade_s.set_target(1.0);
            self.retarget();
        }
    }

    fn wants_eq_anim(&self) -> bool {
        let playing = self.island_cfg.show_media
            && self
                .media
                .as_ref()
                .map(|m| m.is_playing && m.has_track())
                .unwrap_or(false);
        self.visible
            && !self.shell_suspended
            && playing
            && (self.config.media.visualizer_in_island || self.config.media.beat_border_in_island)
            && self.tokens.motion.enabled
    }

    /// Equalizer frames worth ticking: parked while quiet unless the expanded card (which shows
    /// the playback position) is open.
    fn eq_needs_frames(&self) -> bool {
        self.wants_eq_anim()
            && (!audio_viz_is_quiet()
                || matches!(self.view, IslandView::Expanded)
                || self.height_s.value > 70.0)
    }

    fn set_hovered(&mut self, inside: bool) -> bool {
        if inside {
            self.hover_leave_at = None;
            if self.hovered {
                return false;
            }
            self.hovered = true;
            if matches!(self.view, IslandView::Resting) {
                if self.island_cfg.click_only_expand {
                    return true;
                }
                self.view = IslandView::HoverPeek;
                self.retarget();
                return true;
            }
            // A new track keeps its time: a pointer that only passes by does not cut it short.
            if self.revert_at.is_some() && !matches!(self.view, IslandView::HoverPeek) {
                self.revert_at = None;
                self.sync_timers();
            }
            return false;
        }
        if !self.hovered && self.hover_leave_at.is_some() {
            return false;
        }
        let was_hov = self.hovered;
        self.hovered = false;
        // A hover rim already on screen needs one repaint to disappear, whatever the view.
        let had_rim = self.hover_action.take().is_some();
        if matches!(self.view, IslandView::Resting) {
            return had_rim || (was_hov && self.island_cfg.click_only_expand);
        }
        // The pointer moves elsewhere: only a card it has left closes sooner.
        if !was_hov {
            return had_rim;
        }
        if matches!(self.view, IslandView::HoverPeek) {
            if self.revert_at.is_some() {
                return true;
            }
            self.hover_leave_at = Some(Instant::now() + HOVER_LEAVE_GRACE);
            self.sync_timers();
            return true;
        }
        if matches!(
            self.view,
            IslandView::HudToast(_)
                | IslandView::BluetoothCard(_)
                | IslandView::PowerCard(_)
                | IslandView::LevelCard(_)
                | IslandView::Notification { .. }
        ) {
            self.revert_at = Some(Instant::now() + Duration::from_millis(900));
            self.sync_timers();
            return true;
        }
        had_rim
    }

    fn step_eq(&mut self, _dt: f32) -> bool {
        let want_wave = self.config.media.visualizer_in_island;
        let want_beat = self.config.media.beat_border_in_island;
        if (!want_wave && !want_beat) || !self.island_cfg.show_media {
            return false;
        }
        let playing = self
            .media
            .as_ref()
            .map(|m| m.is_playing && m.has_track())
            .unwrap_or(false);
        let reduced = !self.tokens.motion.enabled;
        let mut changed = false;
        if playing && !reduced {
            let vf = audio_viz_frame();
            if (vf.beat_pulse - self.beat_pulse).abs() >= 0.012 {
                changed = true;
            }
            self.beat_pulse = vf.beat_pulse;
            if !want_wave {
                return changed;
            }
            self.eq_phase = vf.phase;
            for (bar, &lvl) in self.eq_bars.iter_mut().zip(vf.mini_bars.iter()) {
                let tgt = lvl.clamp(0.0, 1.0);
                if (tgt - *bar).abs() >= 0.012 {
                    changed = true;
                }
                *bar = tgt;
            }
            let m5 = sample_viz_bars::<MICRO_WAVE_BARS>(&vf);
            for (bar, &tgt) in self.micro_bars.iter_mut().zip(m5.iter()) {
                if (tgt - *bar).abs() >= 0.012 {
                    changed = true;
                }
                *bar = tgt;
            }
            if matches!(self.view, IslandView::Expanded) || self.height_s.value > 70.0 {
                let targets = sample_viz_bars::<WAVE_BARS>(&vf);
                for (bar, &tgt) in self.expanded_bars.iter_mut().zip(targets.iter()) {
                    if (tgt - *bar).abs() >= 0.012 {
                        changed = true;
                    }
                    *bar = tgt;
                }
            }
        } else {
            for bar in &mut self.micro_bars {
                if *bar > 0.01 {
                    *bar = 0.0;
                    changed = true;
                }
            }
            self.beat_pulse = 0.0;
        }
        changed
    }

    /// Triggers a subtle `1.0 -> 1.025 -> 1.0` micro-pulse and content crossfade when rapid
    /// status/device updates morph the Island in place without resetting position or velocity.
    fn trigger_status_replace_pulse(&mut self, already_transient: bool) {
        if !self.tokens.motion.enabled {
            self.scale_s.snap(1.0);
            if already_transient {
                self.content_alpha.value = self.content_alpha.value.min(0.35);
            }
            return;
        }
        if already_transient {
            self.scale_s.config = glass_gfx::paced_spring(SpringConfig::CARD_PULSE);
            let v = pulse_velocity_for_peak(self.scale_s.config.stiffness, CARD_PULSE_PEAK_DELTA);
            self.scale_s.set_target(1.0);
            self.scale_s.velocity = (self.scale_s.velocity.clamp(0.0, 0.6) + v).min(v * 1.25);
            self.content_alpha.value = self.content_alpha.value.min(0.35);
        }
    }

    fn step_frame(&mut self) -> bool {
        if !self.visible || self.shell_suspended {
            self.animating = false;
            return false;
        }
        let now = Instant::now();
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;
        let _ = self.check_deadlines();
        let mut active = false;
        self.hover_fade
            .follow(self.hover_action, &self.tokens.motion);
        // One more frame after the fade, so the last one on screen is the final one.
        let fading = self.hover_fade.is_moving();
        let lit = std::mem::take(&mut self.repaint)
            | fading
            | std::mem::replace(&mut self.hover_moving, fading);
        if self.tokens.motion.enabled {
            if matches!(self.view, IslandView::Resting) {
                self.width_s.set_target(self.resting_width_dip());
            }
            active |= self.width_s.step(dt);
            active |= self.height_s.step(dt);
            active |= self.radius_s.step(dt);
            active |= self.content_alpha.step(dt);
            active |= self.scale_s.step(dt);
            active |= self.tab_indicator_s.step(dt);
            active |= self.tab_fade_s.step(dt);
            active |= self.layout_pill_s.step(dt);
            active |= self.transfer_progress_s.step(dt);
            active |= self.level_s.step(dt);
            active |= self.notice.step(dt);
            active |= self.retract_s.step(dt);
            active |= self.inbox.scroll.step(dt);
            active |= self.mixer.scroll.step(dt);
        } else {
            self.width_s.snap(self.width_s.target);
            self.height_s.snap(self.height_s.target);
            self.radius_s.snap(self.radius_s.target);
            self.scale_s.snap(1.0);
            self.tab_indicator_s.snap(self.tab_indicator_s.target);
            self.tab_fade_s.snap(self.tab_fade_s.target);
            self.layout_pill_s.snap(self.layout_pill_s.target);
            self.transfer_progress_s
                .snap(self.transfer_progress_s.target);
            self.level_s.snap(self.level_s.target);
            self.notice.snap();
            self.retract_s.snap(self.retract_s.target);
            self.inbox.scroll.snap(self.inbox.scroll.target);
            self.mixer.scroll.snap(self.mixer.scroll.target);
            let step_a = (dt * 1000.0) / REDUCED_MOTION_FADE_MS.max(1.0);
            let diff = self.content_alpha.target - self.content_alpha.value;
            if diff.abs() <= step_a {
                self.content_alpha.snap(self.content_alpha.target);
            } else {
                self.content_alpha.value =
                    (self.content_alpha.value + diff.signum() * step_a).clamp(0.0, 1.0);
                self.content_alpha.velocity = 0.0;
                active = true;
            }
        }
        active |= self.browse.step(dt, self.tokens.motion.enabled);
        active |= self.swap.step(dt);
        let eq_changed = self.step_eq(dt);
        let eq_active = self.eq_needs_frames();
        self.moving = active || lit;
        self.animating = self.moving || eq_active;
        if active || eq_changed || lit {
            self.render();
            if active {
                self.report_obstacle();
            }
        }
        if !active {
            self.sync_timers();
        }
        self.moving
    }

    /// Paints on the next frame of the shared loop, so a fast mouse costs one frame per refresh.
    fn request_repaint(&mut self) {
        self.repaint = true;
        if !self.animating {
            self.last_frame = Instant::now();
            self.animating = true;
        }
    }

    /// How the button answers the pointer now.
    fn light(&self, act: NotchHitAction) -> ControlLight {
        ControlLight {
            hover: self.hover_fade.level(act),
            pressed: self.pressed_action == Some(act) && self.hover_action == Some(act),
        }
    }

    /// Reads the screen once per opening, below the resting pill so the Island does not read
    /// itself.
    fn read_backdrop(&mut self, width_dip: f32, height_dip: f32) {
        if matches!(self.view, IslandView::Resting) {
            self.tokens = Self::compute_tokens(&self.config);
            self.backdrop_read = false;
            return;
        }
        // One attempt per opening, even if it fails.
        if self.backdrop_read || !self.visible {
            return;
        }
        self.backdrop_read = true;
        let s = self.eff_dpi / 96.0;
        let body = (height_dip - REST_H_DIP).max(24.0);
        let top = if self.is_bottom() {
            CANVAS_H_DIP - REST_H_DIP - body
        } else {
            REST_H_DIP
        };
        self.tokens = DesignTokens::sampled(
            &self.config.theme,
            self.win_x + ((CANVAS_W_DIP - width_dip) * 0.5 * s).round() as i32,
            self.win_y + (top * s).round() as i32,
            (width_dip * s).round() as i32,
            (body * s).round() as i32,
        );
    }

    fn mixer_open(&self) -> bool {
        matches!(self.view, IslandView::Expanded) && self.active_tab == IslandTab::Mixer
    }

    /// Opens or closes the view that shows nothing but the lyrics.
    pub(crate) fn toggle_lyrics_card(&mut self) {
        self.lyrics_big = !self.lyrics_big;
        self.browse = LyricsBrowse::default();
        self.tab_fade_s.config = glass_gfx::paced_spring(SpringConfig::MACOS_FADE);
        self.tab_fade_s.snap(0.0);
        self.tab_fade_s.set_target(1.0);
        self.retarget();
    }

    /// Lyrics take the whole Home tab while a track is there.
    pub(crate) fn lyrics_card(&self) -> bool {
        self.lyrics_big && self.config.media.lyrics_enabled && self.active_tab == IslandTab::Home
    }

    /// The wheel moves whichever list is open.
    fn scroll_list(&mut self, notches: i32) {
        if !matches!(self.view, IslandView::Expanded) {
            return;
        }
        let animate = self.tokens.motion.enabled;
        let moved = match self.active_tab {
            IslandTab::Notifications => self.inbox.scroll_notches(notches, animate),
            IslandTab::Mixer => self.mixer.scroll_notches(notches, animate),
            IslandTab::Home if self.lyrics_card() => self.browse.scroll_notches(notches, animate),
            _ => false,
        };
        if moved {
            self.last_frame = Instant::now();
            self.animating = self.tokens.motion.enabled;
            self.render();
        }
    }

    /// Rebuilds the surface after GPU device loss, drops bitmaps tied to the old device and
    /// repaints once: a resting island gets no other frame.
    /// Returns `true` if the surface was rebuilt (and the island already repainted).
    fn recover_surface(&mut self, error: windows::core::Error) -> bool {
        let Some(surface) = self.surface.as_mut().and_then(Rc::get_mut) else {
            return false;
        };
        match surface.recover_after_error(self.hwnd, error.code().0) {
            Ok(true) => {}
            Ok(false) => return false,
            Err(e) => {
                log_once(
                    LogLevel::Error,
                    "island",
                    &format!("surface recovery failed: {e}"),
                );
                return false;
            }
        }
        log_msg(
            LogLevel::Warn,
            "island",
            &format!("GPU device lost, surface rebuilt: {error}"),
        );
        self.art_bitmap = None;
        self.swap.drop_cover();
        self.art_retry_after = None;
        self.cached_art_clip = None;
        self.cached_pill_mask = None;
        self.shelf_icons.clear();
        self.shelf_icons_pending.clear();
        self.queue_missing_shelf_icons();
        self.maybe_fetch_artwork();
        if !self.recovering {
            self.recovering = true;
            self.render();
            self.recovering = false;
        }
        true
    }

    fn render(&mut self) {
        if !self.visible || self.shell_suspended {
            return;
        }
        self.hover_fade
            .follow(self.hover_action, &self.tokens.motion);
        self.swap.follow(self.media.as_ref());
        if self.swap.is_moving() && !self.animating {
            self.last_frame = Instant::now();
            self.animating = true;
        }
        let pill = self.live_pill_rect_dip();
        let pill_h = (pill.bottom - pill.top).max(16.0);
        let rad = if matches!(self.view, IslandView::Resting) && (pill_h - REST_H_DIP).abs() <= 4.0
        {
            // Resting pill stays a true symmetric capsule across Sharp / Balanced / Soft presets.
            pill_h * 0.5
        } else {
            (self.radius_s.value * self.tokens.radii.scale)
                .clamp(8.0, (R_HERO * 1.35).min((pill_h * 0.5).max(8.0)))
        };
        let (ret_dy, ret_sx, ret_sy, ret_op) = if self.is_bottom() {
            (0.0, 1.0, 1.0, 1.0)
        } else {
            retracted_island_transform(self.retract_s.value)
        };
        let px_scale = self.eff_dpi / 96.0;
        if ret_op <= 0.01 {
            // Hide backdrop & shrink OS region strictly to the wake strip BEFORE clearing the
            // D2D surface so zero empty ghost blur capsule ever hangs over maximized browser tabs.
            self.backdrop.hide();
            self.sync_window_region(pill, rad, 0.0);
            if let Some(ref surface) = self.surface {
                let frame = surface.begin_frame_guard();
                let result = frame.finish_immediate(surface);
                if let Err(e) = result {
                    let _ = self.recover_surface(e);
                }
            }
            return;
        }
        let sc_live = self.scale_s.value.clamp(0.85, 1.15);
        let cx = (pill.left + pill.right) * 0.5;
        let cy = (pill.top + pill.bottom) * 0.5;
        let half_w = (pill.right - pill.left) * 0.5 * ret_sx * sc_live;
        let half_h = (pill.bottom - pill.top) * 0.5 * ret_sy * sc_live;
        let vis_pill = D2D_RECT_F {
            left: cx - half_w,
            top: cy - half_h + ret_dy,
            right: cx + half_w,
            bottom: cy + half_h + ret_dy,
        };
        let vis_rad = (rad * (ret_sy * sc_live).min(ret_sx * sc_live)).clamp(2.0, half_h.max(2.0));
        self.sync_window_region(vis_pill, vis_rad, ret_op);

        let tokens = self.tokens;
        let mask_geo = self.get_or_build_pill_mask_if_ready(pill, rad);
        let Some(surface_rc) = self.surface.clone() else {
            return;
        };
        let surface: &GfxSurface = &surface_rc;
        self.hit_rects.clear();
        self.seek_bar_rect = None;

        let lang = glass_win_shell::detect_os_lang(&self.config.general.language);
        let rtl = lang.is_rtl();
        let clock_24h = glass_island_clock_24h();
        let hc = tokens.effects.high_contrast;
        let ts = tokens.text_scale.clamp(0.85, 1.25);
        // Single-layer neutral `#1A1A1C` / `#F5F6F8` (`SurfaceRole::FloatingPopover`).
        let fill_col = if hc {
            tokens.bg_primary
        } else {
            // Dense sheet glass: the text must not depend on what the wallpaper is.
            tokens.window_glass(SurfaceRole::ModalSheet)
        };
        let fg_primary = if hc {
            tokens.text
        } else {
            contrasting_text_on(fill_col)
        };
        let fg_secondary = if hc {
            tokens.muted
        } else if relative_luminance(fill_col) >= 0.52 {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.74,
            }
        } else {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.74,
            }
        };
        let accent = if hc {
            tokens.accent
        } else {
            self.art_accent
                .and_then(|c| crate::media_banner::restrained_cover_accent(c, fill_col, hc))
                .unwrap_or_else(|| {
                    if contrast_ratio(tokens.accent, fill_col) >= 3.2 {
                        color_with_alpha(tokens.accent, 0.98)
                    } else {
                        fg_primary
                    }
                })
        };
        let (viz_start, viz_end) = resolve_visualizer_duo_colors(
            self.config.media.visualizer_palette,
            self.art_accent,
            None,
            tokens.accent,
            self.config.media.visualizer_duo,
        );
        let glass_idle = if hc {
            tokens.surface_elevated
        } else if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.08,
            }
        } else {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: glass_core::FROST_LIGHT_ALPHA,
            }
        };
        let glass_hover = if hc {
            tokens.surface_hover
        } else if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.14,
            }
        } else {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: glass_core::FROST_LIGHT_HOVER_ALPHA,
            }
        };
        let seek_track = if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.12,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.14,
            }
        };

        let frame = surface.begin_frame_guard();
        unsafe {
            let ctx = &surface.d2d_ctx;
            let sc = self.scale_s.value.clamp(0.92, 1.05);
            let _xf = if (sc - 1.0).abs() > 0.001
                || ret_dy.abs() > 0.05
                || (ret_sx - 1.0).abs() > 0.001
            {
                let cx = (pill.left + pill.right) * 0.5;
                let cy = (pill.top + pill.bottom) * 0.5;
                ctx.SetTransform(
                    &(Matrix3x2::translation(-cx, -cy)
                        * Matrix3x2 {
                            M11: sc * ret_sx,
                            M12: 0.0,
                            M21: 0.0,
                            M22: sc * ret_sy,
                            M31: 0.0,
                            M32: ret_dy,
                        }
                        * Matrix3x2::translation(cx, cy)),
                );
                Some(TransformGuard(ctx))
            } else {
                None
            };
            let _ret_layer = if ret_op < 0.995 {
                let layer_bounds = D2D_RECT_F {
                    left: pill.left - 8.0,
                    top: pill.top.min(pill.top + ret_dy) - 8.0,
                    right: pill.right + 8.0,
                    bottom: pill.bottom.max(pill.bottom + ret_dy) + 8.0,
                };
                Some(surface.push_opacity_layer(ret_op, layer_bounds))
            } else {
                None
            };

            let pill_rr = D2D1_ROUNDED_RECT {
                rect: pill,
                radiusX: rad,
                radiusY: rad,
            };
            if let Ok(fb) = surface.get_or_create_brush(fill_col) {
                ctx.FillRoundedRectangle(&pill_rr, &fb);
            }
            if self.hovered && matches!(self.view, IslandView::Resting) {
                if let Ok(hb) = surface.get_or_create_brush(glass_hover) {
                    let _op = GfxSurface::with_brush_opacity(&hb, 0.55);
                    ctx.FillRoundedRectangle(&pill_rr, &hb);
                }
            }
            draw_specular_rim(surface, pill, rad, &tokens, 0.92);
            let media_rim_scope = matches!(self.view, IslandView::HoverPeek)
                || (matches!(self.view, IslandView::Expanded)
                    && self.active_tab == IslandTab::Home);
            draw_beat_reactive_rim_duo_intensity(
                surface,
                pill,
                rad,
                viz_start,
                viz_end,
                self.beat_pulse,
                media_rim_scope
                    && self.config.media.beat_border_in_island
                    && self.island_cfg.show_media
                    && self.media.as_ref().map(|m| m.is_playing).unwrap_or(false),
                &tokens,
                self.config.media.beat_rim_intensity.multiplier(),
            );

            let _layer = LayerMaskGuard::push(ctx, pill, mask_geo, Matrix3x2::identity(), 1.0);
            let now = LocalDateTime::now();
            let time_str = format_clock_hm(&now, clock_24h);
            let date_str = format_localized_date(&now, lang);
            let media_live = if self.island_cfg.show_media {
                self.media.as_ref().filter(|m| m.has_track()).cloned()
            } else {
                None
            };
            let timer_live = if self.island_cfg.show_timers {
                self.timer_snap.clone()
            } else {
                None
            };
            let show_mic = self.island_cfg.show_camera_mic && self.mic_active;
            let show_cam = self.island_cfg.show_camera_mic && self.cam_active;

            let paint = IslandPaint {
                surface,
                tokens: &tokens,
                lang,
                rtl,
                ts,
                accent,
                fg_primary,
                fg_secondary,
                glass_idle,
                glass_hover,
                viz_start,
                viz_end,
            };
            // A leaving card keeps its layout, is cut by the shrinking pill and makes way for the
            // resting content.
            let ca = self.content_alpha.value.clamp(0.0, 1.0);
            let layers = if self.card_leaving() && ca > 0.02 {
                let (gone, coming) = crate::media_banner::text_swap_alphas(1.0 - ca);
                let (card_w, card_h, ..) = self.dims_of(&self.shown);
                let mid = (pill.left + pill.right) * 0.5;
                let (card_top, card_bottom) = if self.is_bottom() {
                    (pill.bottom - card_h, pill.bottom)
                } else {
                    (pill.top, pill.top + card_h)
                };
                let card = D2D_RECT_F {
                    left: mid - card_w * 0.5,
                    top: card_top,
                    right: mid + card_w * 0.5,
                    bottom: card_bottom,
                };
                vec![
                    (self.shown.clone(), gone, card),
                    (IslandView::Resting, coming, pill),
                ]
            } else {
                vec![(self.view.clone(), 1.0, pill)]
            };
            for (view, opacity, pill) in layers {
                if opacity <= 0.0 {
                    continue;
                }
                let _fade = (opacity < 1.0).then(|| surface.push_opacity_layer(opacity, pill));
                match view {
                    IslandView::Resting => {
                        self.render_resting_view(
                            &paint,
                            show_cam,
                            show_mic,
                            &timer_live,
                            &media_live,
                            &time_str,
                            pill,
                        );
                    }
                    IslandView::BluetoothCard(card) => {
                        draw_inline_bt_card(
                            surface,
                            D2D_RECT_F {
                                left: pill.left + 8.0,
                                top: pill.top + 6.0,
                                right: pill.right - 8.0,
                                bottom: pill.bottom - 6.0,
                            },
                            &card,
                            lang,
                            &tokens,
                            fg_primary,
                            fg_secondary,
                            accent,
                            rtl,
                            ts,
                        );
                    }
                    IslandView::PowerCard(card) => {
                        draw_inline_power_card(
                            surface,
                            D2D_RECT_F {
                                left: pill.left + 10.0,
                                top: pill.top + 6.0,
                                right: pill.right - 10.0,
                                bottom: pill.bottom - 6.0,
                            },
                            &card,
                            lang,
                            &tokens,
                            fg_primary,
                            fg_secondary,
                            accent,
                            rtl,
                            ts,
                        );
                    }
                    IslandView::LevelCard(card) => {
                        draw_inline_level_card(
                            surface,
                            D2D_RECT_F {
                                left: pill.left + 12.0,
                                top: pill.top + 6.0,
                                right: pill.right - 12.0,
                                bottom: pill.bottom - 6.0,
                            },
                            &card,
                            self.level_s.value,
                            &tokens,
                            fg_primary,
                            accent,
                            rtl,
                            ts,
                        );
                    }
                    IslandView::HudToast(toast) => {
                        draw_inline_toast(
                            surface,
                            pill,
                            &toast,
                            fg_primary,
                            fg_secondary,
                            accent,
                            rtl,
                            ts,
                        );
                    }
                    IslandView::Notification {
                        app_name,
                        title,
                        body,
                        ..
                    } => {
                        let c = D2D_RECT_F {
                            left: pill.left + 16.0,
                            top: pill.top + 8.0,
                            right: pill.right - 16.0,
                            bottom: pill.bottom - 8.0,
                        };
                        draw_text_solid(
                            surface,
                            &self.notes.header(&app_name),
                            (glass_core::T_CAPTION * ts).min(13.0),
                            FontWeight::SemiBold,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                bottom: c.top + 16.0,
                                ..c
                            },
                            fg_secondary,
                        );
                        draw_text_solid(
                            surface,
                            &title,
                            (glass_core::T_BODY * ts).min(15.5),
                            FontWeight::SemiBold,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                top: c.top + 18.0,
                                bottom: c.top + 36.0,
                                ..c
                            },
                            fg_primary,
                        );
                        if !body.is_empty() {
                            draw_text_solid(
                                surface,
                                &body,
                                (glass_core::T_SECONDARY * ts).min(13.5),
                                FontWeight::Regular,
                                TextAlign::Leading,
                                rtl,
                                D2D_RECT_F {
                                    top: c.top + 37.0,
                                    ..c
                                },
                                fg_secondary,
                            );
                        }
                        self.hit_rects
                            .push((pill, NotchHitAction::OpenNotificationCenter));
                    }
                    IslandView::HoverPeek => {
                        self.render_hover_peek_view(
                            &paint,
                            &timer_live,
                            &media_live,
                            pill,
                            &time_str,
                            &date_str,
                        );
                    }
                    IslandView::Expanded => {
                        self.render_expanded_view(
                            &paint,
                            &timer_live,
                            &media_live,
                            seek_track,
                            pill,
                        );
                    }
                }
            }
            if matches!(self.view, IslandView::Resting) {
                // The buttons of a leaving card are only a picture now.
                self.hit_rects.clear();
            }
        }
        let presented = frame.finish_immediate(surface);
        // The rebuild needs the only reference to the surface.
        drop(surface_rc);
        if let Err(e) = presented {
            if self.recover_surface(e) {
                return;
            }
        }
        // Update backdrop strictly AFTER D2D Present() so blur never precedes rendered text/fill.
        self.backdrop.update_pill_only(
            self.hwnd,
            self.win_x,
            self.win_y,
            vis_pill.left * px_scale,
            vis_pill.top * px_scale,
            (vis_pill.right - vis_pill.left) * px_scale,
            (vis_pill.bottom - vis_pill.top) * px_scale,
            vis_rad * px_scale,
            ret_op,
            self.tokens.dark,
        );
        if self.browse.is_returning() {
            self.request_repaint();
        }
        if let Some(ms) = self.lyric_wake.take() {
            unsafe {
                // Without the timer the line waits for the next repaint of the island.
                if SetTimer(self.hwnd, TIMER_LYRIC_ID, ms, None) == 0 {
                    log_msg(LogLevel::Warn, "island", "lyrics timer was not armed");
                }
            }
        }
    }

    fn get_or_build_pill_mask_if_ready(
        &mut self,
        pill: D2D_RECT_F,
        rad: f32,
    ) -> Option<ID2D1RoundedRectangleGeometry> {
        let surface = self.surface.as_ref()?;
        let q = |v: f32| (v * 2.0).round() as i32;
        let key = (
            surface.generation(),
            q(pill.left),
            q(pill.top),
            q(pill.right),
            q(pill.bottom),
            q(rad),
        );
        if let Some((k, ref geo)) = self.cached_pill_mask {
            if k == key {
                return Some(geo.clone());
            }
        }
        let rr = D2D1_ROUNDED_RECT {
            rect: pill,
            radiusX: rad,
            radiusY: rad,
        };
        let geo = unsafe {
            surface
                .d2d_factory
                .CreateRoundedRectangleGeometry(&rr)
                .ok()?
        };
        self.cached_pill_mask = Some((key, geo.clone()));
        Some(geo)
    }
}

/// The cover, over the one it replaces while the swap runs.
#[allow(clippy::too_many_arguments)]
unsafe fn draw_cover(
    surface: &GfxSurface,
    swap: &TrackSwap,
    art_bitmap: &Option<IconBitmap>,
    cached_art_clip: &mut Option<(
        (u64, i32, i32, i32, i32, i32),
        ID2D1RoundedRectangleGeometry,
    )>,
    r: D2D_RECT_F,
    rad: f32,
    accent: D2D1_COLOR_F,
) {
    if swap.art_mix < 1.0 {
        draw_art_raw(surface, &swap.prev_art, cached_art_clip, r, rad, accent);
    }
    let _fade = surface.push_opacity_layer(swap.art_mix, r);
    draw_art_raw(surface, art_bitmap, cached_art_clip, r, rad, accent);
}

unsafe fn draw_art_raw(
    surface: &GfxSurface,
    art_bitmap: &Option<IconBitmap>,
    cached_art_clip: &mut Option<(
        (u64, i32, i32, i32, i32, i32),
        ID2D1RoundedRectangleGeometry,
    )>,
    r: D2D_RECT_F,
    rad: f32,
    accent: D2D1_COLOR_F,
) {
    let rr = D2D1_ROUNDED_RECT {
        rect: r,
        radiusX: rad,
        radiusY: rad,
    };
    let clip_geo = if art_bitmap.is_some() {
        let q = |v: f32| (v * 4.0).round() as i32;
        let key = (
            surface.generation(),
            q(r.left),
            q(r.top),
            q(r.right),
            q(r.bottom),
            q(rad),
        );
        if let Some((k, ref geo)) = *cached_art_clip {
            if k == key {
                Some(geo.clone())
            } else {
                let g = surface.d2d_factory.CreateRoundedRectangleGeometry(&rr).ok();
                if let Some(ref gg) = g {
                    *cached_art_clip = Some((key, gg.clone()));
                }
                g
            }
        } else {
            let g = surface.d2d_factory.CreateRoundedRectangleGeometry(&rr).ok();
            if let Some(ref gg) = g {
                *cached_art_clip = Some((key, gg.clone()));
            }
            g
        }
    } else {
        None
    };
    if let (Some(ref bmp), Some(geo)) = (art_bitmap, clip_geo) {
        let _layer =
            LayerMaskGuard::push(&surface.d2d_ctx, r, Some(geo), Matrix3x2::identity(), 1.0);
        let bw = bmp.width as f32;
        let bh = bmp.height as f32;
        let side = bw.min(bh);
        let src = D2D_RECT_F {
            left: (bw - side) * 0.5,
            top: (bh - side) * 0.5,
            right: (bw + side) * 0.5,
            bottom: (bh + side) * 0.5,
        };
        surface.d2d_ctx.DrawBitmap(
            &bmp.bitmap,
            Some(&r),
            1.0,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            Some(&src),
            None,
        );
        return;
    }
    let top = color_with_alpha(accent, 0.86);
    let bot = D2D1_COLOR_F {
        r: accent.r * 0.35,
        g: accent.g * 0.35,
        b: accent.b * 0.45,
        a: 0.92,
    };
    if let Ok(gb) = surface.get_or_create_vertical_gradient(top, bot, r.top, r.bottom) {
        surface.d2d_ctx.FillRoundedRectangle(&rr, &gb);
    }
    let _ = draw_vec_music_note(
        surface,
        (r.left + r.right) * 0.5,
        (r.top + r.bottom) * 0.5,
        (r.bottom - r.top) * 0.46,
        contrasting_text_on(accent),
    );
}

pub struct StandaloneIslandController {
    pub hwnd: HWND,
}

impl StandaloneIslandController {
    pub fn create(
        config: AppConfig,
        callback: Box<dyn FnMut(StandaloneIslandAction)>,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            ISLAND_CLASS_REG.with(|reg| {
                if !reg.get() {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(standalone_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellStandaloneIsland"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc);
                    reg.set(true);
                }
            });
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("GlassShellStandaloneIsland"),
                w!(""),
                WS_POPUP,
                0,
                0,
                CANVAS_W_DIP as i32,
                CANVAS_H_DIP as i32,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )?;
            let island_cfg = config.topbar.glass_island.clone();
            let tokens = StandaloneState::compute_tokens(&config);
            let mon = island_monitor(island_cfg.screen);
            let eff_dpi = mon.dpi * island_cfg.standalone_scale.clamp(0.80, 1.35);
            let backdrop = StandaloneBackdrop::new_for_hwnd(
                hwnd,
                tokens.dark,
                tokens.effects.blur_enabled && !tokens.effects.high_contrast,
                SurfaceRole::FloatingPopover.blur_dip(),
            );
            let morph = glass_gfx::morph_spring(true);
            let now = Instant::now();
            let st = StandaloneState {
                backdrop_read: false,
                hwnd,
                backdrop,
                surface: None,
                config,
                island_cfg,
                lyrics_big: false,
                browse: LyricsBrowse::default(),
                tokens,
                mon_dpi: mon.dpi,
                eff_dpi,
                win_x: 0,
                win_y: 0,
                win_w: 0,
                win_h: 0,
                visible: false,
                suspended: false,
                fullscreen_hidden: false,
                shell_suspended: false,
                view: IslandView::Resting,
                shown: IslandView::Resting,
                hovered: false,
                tracking_mouse: false,
                hover_action: None,
                pressed_action: None,
                width_s: Spring::new(148.0, morph),
                height_s: Spring::new(REST_H_DIP, morph),
                radius_s: Spring::new(REST_R_DIP, morph),
                content_alpha: Spring::new(0.0, morph),
                scale_s: Spring::new(1.0, glass_gfx::snappy_spring(true)),
                active_tab: IslandTab::Home,
                tab_indicator_s: Spring::new(0.0, glass_gfx::snappy_spring(true)),
                tab_fade_s: Spring::new(1.0, SpringConfig::MACOS_FADE),
                tab_dir: 1.0,
                layout_flash: None,
                layout_pill_s: Spring::new(0.0, morph),
                transfer_snap: None,
                transfer_progress_s: Spring::new(0.0, glass_gfx::snappy_spring(true)),
                level_s: Spring::new(0.0, glass_gfx::snappy_spring(true)),
                shelf_items: Vec::new(),
                shelf_icons: HashMap::new(),
                shelf_icons_pending: HashSet::new(),
                bt_devices: Vec::new(),
                drag_hover: false,
                drag_out_origin: None,
                last_applied_rgn: None,
                media: None,
                mic_active: false,
                cam_active: false,
                timer_snap: None,
                battery: None,
                last_cam_probe: None,
                recovering: false,
                art_key: String::new(),
                art_retry_after: None,
                art_bitmap: None,
                swap: TrackSwap::default(),
                art_accent: None,
                moving: false,
                eq_bars: [0.22; 4],
                micro_bars: [0.0; MICRO_WAVE_BARS],
                expanded_bars: [0.16; WAVE_BARS],
                eq_phase: 0.0,
                beat_pulse: 0.0,
                media_pos_base_secs: 0.0,
                media_pos_anchor: now,
                media_pos_track_sig: String::new(),
                lyric_wake: None,
                hover_fade: HoverFade::default(),
                hover_moving: false,
                repaint: false,
                eq_timer_armed: false,
                clock_timer_armed: false,
                dwell_timer_armed: false,
                mixer_timer_armed: false,
                pq: IslandPriorityQueue::new(),
                dwell: TopEdgeDwellState::new(),
                retract_s: Spring::new(1.0, morph),
                started_at: now,
                mon_rect: mon.work_rect,
                revert_at: None,
                notes: IslandNoteQueue::default(),
                notice: NoticeStrip::default(),
                inbox: Inbox::default(),
                mixer: Mixer::default(),
                hover_leave_at: None,
                outside_hook: HHOOK::default(),
                hit_rects: Vec::new(),
                seek_bar_rect: None,
                cached_art_clip: None,
                cached_pill_mask: None,
                last_frame: now,
                animating: false,
                last_dock_clear: glass_island_dock_clearance(),
            };
            ISLAND_CALLBACK.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    *g = Some(callback);
                }
            });
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    *g = Some(st);
                }
            });
            let drop_target = IslandDropTarget::new(StandaloneDropCb);
            let _ = RegisterDragDrop(hwnd, &drop_target);
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.sync_visibility();
                    }
                }
            });
            Ok(Self { hwnd })
        }
    }

    pub fn is_animating(&self) -> bool {
        ISLAND_STATE.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|g| {
                    g.as_ref().map(|st| {
                        st.visible && !st.shell_suspended && (st.animating || st.eq_needs_frames())
                    })
                })
                .unwrap_or(false)
        })
    }

    pub fn step_frame(&self) -> bool {
        step_standalone_island_frame_global()
    }

    pub fn apply_config(&self, cfg: AppConfig) {
        apply_standalone_island_config_global(cfg);
    }

    pub fn set_suspended(&self, paused: bool) {
        ISLAND_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(st) = g.as_mut() {
                    if st.suspended != paused {
                        st.suspended = paused;
                        st.sync_visibility();
                    }
                }
            }
        });
    }

    pub fn set_fullscreen_hidden(&self, hidden: bool) {
        ISLAND_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(st) = g.as_mut() {
                    if st.fullscreen_hidden != hidden {
                        st.fullscreen_hidden = hidden;
                        st.sync_visibility();
                    }
                }
            }
        });
    }

    /// Hard shell suspension for Xbox Full Screen Experience: hides the Island and its backdrop,
    /// stops every timer/audio lease and blocks frames/input until resumed.
    pub fn set_shell_suspended(&self, suspended: bool) {
        let st = ISLAND_STATE.with(|c| {
            let Ok(mut g) = c.try_borrow_mut() else {
                log_msg(
                    LogLevel::Warn,
                    "island",
                    "Shell suspension skipped: the Island is busy",
                );
                return None;
            };
            let st = g.as_ref()?;
            if st.shell_suspended == suspended {
                return None;
            }
            g.take()
        });
        let Some(mut st) = st else {
            return;
        };
        if suspended {
            st.suspend_shell();
        } else {
            st.resume_shell();
        }
        ISLAND_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(st);
            }
        });
    }
}

impl StandaloneIslandController {
    /// `false` while only the equalizer needs frames; see the TopBar method of the same name.
    pub fn needs_every_frame(&self) -> bool {
        ISLAND_STATE.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|g| {
                    g.as_ref().map(|st| {
                        st.visible
                            && !st.shell_suspended
                            && (st.moving || (st.animating && !st.eq_needs_frames()))
                    })
                })
                .unwrap_or(false)
        })
    }

    pub fn is_animating_global() -> bool {
        is_standalone_island_animating_global()
    }
}

/// The bridge's list changed: an open list resizes to it, a closed one only needs its badge.
pub(crate) fn refresh_notifications() {
    ISLAND_STATE.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                if st.visible && matches!(st.view, IslandView::Expanded) {
                    st.retarget();
                    st.render();
                }
            }
        }
    });
}

/// [`StandaloneIslandController::apply_config`] for code that runs while a popup holds the main loop.
pub fn apply_standalone_island_config_global(cfg: AppConfig) {
    ISLAND_STATE.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.island_cfg = cfg.topbar.glass_island.clone();
                let held = st.tokens.backdrop;
                st.tokens = DesignTokens::over_backdrop(&StandaloneState::live_theme(&cfg), held);
                st.config = cfg;
                let was_visible = st.visible;
                st.sync_visibility();
                if was_visible && st.visible {
                    st.update_window_geometry();
                    st.backdrop.reconfigure(
                        st.hwnd,
                        st.tokens.dark,
                        st.tokens.effects.blur_enabled && !st.tokens.effects.high_contrast,
                        SurfaceRole::FloatingPopover.blur_dip(),
                    );
                    st.retarget();
                    st.render();
                    st.report_obstacle();
                }
            }
        }
    });
}

pub fn is_standalone_island_animating_global() -> bool {
    ISLAND_STATE.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| {
                g.as_ref().map(|st| {
                    st.visible && !st.shell_suspended && (st.animating || st.eq_needs_frames())
                })
            })
            .unwrap_or(false)
    })
}

pub fn step_standalone_island_frame_global() -> bool {
    ISLAND_STATE.with(|c| {
        c.try_borrow_mut()
            .ok()
            .and_then(|mut g| g.as_mut().map(|st| st.step_frame()))
            .unwrap_or(false)
    })
}

impl Drop for StandaloneIslandController {
    fn drop(&mut self) {
        register_glass_island_standalone_hwnd(0);
        set_glass_island_standalone_active(false);
        report_banner_obstacle(BannerObstacleSource::GlassIsland, None);
        ISLAND_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(mut st) = g.take() {
                    if StandaloneState::is_mode_active(&st.config) {
                        audio_viz_set_client(VIZ_CLIENT_ISLAND, false);
                    }
                    st.visible = false;
                    st.sync_outside_hook();
                    unsafe {
                        let _ = KillTimer(st.hwnd, TIMER_DEADLINE_ID);
                        let _ = KillTimer(st.hwnd, TIMER_EQ_ID);
                        let _ = KillTimer(st.hwnd, TIMER_CLOCK_ID);
                        let _ = KillTimer(st.hwnd, TIMER_DWELL_ID);
                    }
                    st.art_bitmap = None;
                    st.swap.drop_cover();
                    st.shelf_icons.clear();
                    st.shelf_icons_pending.clear();
                    st.cached_art_clip = None;
                    st.cached_pill_mask = None;
                    st.last_applied_rgn = None;
                    st.surface = None;
                    st.backdrop = StandaloneBackdrop::None;
                }
            }
        });
        ISLAND_CALLBACK.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = None;
            }
        });
        unsafe {
            if !self.hwnd.0.is_null() {
                let _ = RevokeDragDrop(self.hwnd);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retracted_standalone_island_hides_backdrop_and_shrinks_wake_rgn() {
        let pill = D2D_RECT_F {
            left: 140.0,
            top: 2.0,
            right: 308.0,
            bottom: 38.0,
        };
        let (x0, y0, x1, y1, _) =
            StandaloneState::compute_window_region_rect(pill, 18.0, 1.5, false, 0.0, 0.0);
        assert_eq!(y0, 0);
        assert!(y1 <= (TOP_EDGE_ZONE_DIP * 1.5).ceil() as i32 + 1);
        assert!(x1 > x0);

        // Bottom-edge mode collapses cleanly to empty region when retracted.
        let (bx0, by0, bx1, by1, _) =
            StandaloneState::compute_window_region_rect(pill, 18.0, 1.0, true, 0.0, 0.0);
        assert_eq!((bx0, by0, bx1, by1), (0, 0, 0, 0));

        // Mid-transition visible pill expands region to full pill bounds.
        let (_, vy0, _, vy1, _) =
            StandaloneState::compute_window_region_rect(pill, 18.0, 1.0, false, 1.0, 1.0);
        assert!(vy1 > vy0 + 30);
    }

    #[test]
    fn rapid_layout_switch_flashes_sanitize_and_bound_standalone_region() {
        let tags = [
            "",
            "   ",
            "\r\n\t",
            "EN",
            "RU",
            "UK",
            "日本語レイアウト長い",
            "🌐🔥LONG_TAG_12345",
        ];
        let zero_pill = D2D_RECT_F {
            left: 100.0,
            top: 2.0,
            right: 100.0,
            bottom: 2.0,
        };
        for i in 0..128 {
            let clean = sanitize_layout_tag(tags[i % tags.len()]);
            if let Some(ref c) = clean {
                assert!(!c.trim().is_empty());
                assert!(c.chars().count() <= 6);
            }
            for step in 0..=10 {
                let t = step as f32 / 10.0;
                let _ = crate::notch_island::safe_layout_badge_width(1.0, t, 3.0);
                let _ =
                    StandaloneState::compute_window_region_rect(zero_pill, 18.0, 1.0, false, t, t);
                let _ =
                    StandaloneState::compute_window_region_rect(zero_pill, 18.0, 1.0, true, t, t);
            }
        }
    }
}
