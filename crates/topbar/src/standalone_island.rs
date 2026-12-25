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

use crate::island_drop::{IslandDropCallbacks, IslandDropTarget};
use crate::island_mixer::{self, Mixer, MixerHit, MixerStyle};
use crate::island_notifications::{self, Inbox, InboxHit, InboxStyle};
use crate::notch_island::cam_probe_due;
use crate::notch_island::{
    connected_chips, draw_dashed_drop_zone, draw_flat_transfer_strip, draw_inline_bt_card,
    draw_inline_level_card, draw_inline_power_card, draw_island_compact_header,
    draw_layout_inline_badge, format_clock_hm, format_localized_date, island_lyrics,
    island_page_dots_rect, live_media_position_ms, media_artist_display, media_position_anchor,
    mic_action_button_label_key, source_badge, HeaderBell, HeaderFocus, IslandTab, LYRICS_EXTRA_H,
    LYRICS_STAGE_H, WAVE_STAGE_H,
};
use glass_core::config::LogLevel;
use glass_core::logging::{log_msg, log_once};
use glass_core::IslandScreen;
use glass_core::{
    AppConfig, GlassIslandConfig, GlassIslandMode, Spring, SpringConfig, SurfaceRole, R_HERO,
};
use glass_gfx::{
    color_with_alpha, contrast_ratio, contrasting_text_on, draw_beat_reactive_rim_duo_intensity,
    draw_device_chips, draw_device_glyph, draw_inset_row_divider, draw_lyrics, draw_specular_rim,
    draw_synchronized_soundwave, draw_vec_battery_glyph, draw_vec_close_x, draw_vec_control_center,
    draw_vec_gear, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, draw_vec_mic, draw_vec_mic_off, draw_vec_music_note,
    draw_vec_progress_ring, draw_vec_repeat, draw_vec_reset_ccw, draw_vec_search, draw_vec_shuffle,
    draw_vec_timer, draw_vec_transfer_arrow, draw_vec_widgets_grid, lyric_wake_ms,
    monitor_from_cursor, os_backdrop_tier, pulse_velocity_for_peak, relative_luminance,
    resolve_visualizer_duo_colors, show_glass_popover_themed_rtl, DesignTokens, FontWeight,
    GfxSurface, GlassBackdropWindow, IconBitmap, LyricsStyle, OsBackdropTier, PopoverAnchor,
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
    IslandTimerSnapshot, IslandTransferSnapshot, TopEdgeDwellState, TOP_EDGE_DWELL_MS,
    TOP_EDGE_ZONE_DIP, WM_APP_ISLAND_EVENT,
};
use glass_win_shell::enumerate_monitors;
use glass_win_shell::{
    audio_viz_frame, audio_viz_is_quiet, audio_viz_set_client, cached_mic_muted,
    control_media_session_async, control_media_session_async_notify, copy_files_to_clipboard_hdrop,
    extract_icon_from_path, focus_media_source_window, format_media_duration,
    format_transfer_bytes, get_battery_info, is_camera_event_driven_live, is_camera_in_use,
    is_foreground_window_maximized_on, open_windows_notification_center, pick_next_media_source,
    poke_active_media_session_monitor, query_primary_media_with_artwork, sample_viz_bars,
    seek_media_session, start_native_file_drag, toggle_master_mic_mute_returning, LocalDateTime,
    LyricsState, MediaControlCmd, MediaRepeatMode, MediaThumbnail, MediaTrackInfo,
    VIZ_CLIENT_ISLAND,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1RoundedRectangleGeometry, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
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

const CANVAS_W_DIP: f32 = 448.0;
const CANVAS_H_DIP: f32 = 356.0;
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
    ToggleTopBar,
    NotificationClick(u32),
}

#[derive(Debug, Clone, PartialEq)]
enum IslandView {
    Resting,
    HoverPeek,
    Expanded,
    HudToast {
        message: String,
    },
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitAction {
    ToggleExpand,
    SelectTab(usize),
    ToggleMicMute,
    ToggleShuffle,
    Prev,
    PlayPause,
    Next,
    CycleRepeat,
    SeekAt(u32),
    FocusMediaApp,
    OpenSpotlight,
    OpenControlCenter,
    OpenWidgets,
    OpenSettings,
    OpenNotificationCenter,
    Inbox(InboxHit),
    ShelfItem(usize),
    ShelfCopyItem(usize),
    ShelfRemove(usize),
    TimerTogglePause,
    TimerReset,
    /// Shows and controls the next media player.
    CycleSource,
    TurnPage,
    ToggleFocus,
    Mixer(MixerHit),
}

enum IslandHitOutcome {
    None,
    Action(StandaloneIslandAction),
    NotificationClick(u32),
    ToggleMicMute,
    CopyShelf(Vec<String>),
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
static ART_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static CAM_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static CAM_ACTIVE: AtomicBool = AtomicBool::new(false);
static PENDING_ART: Mutex<Option<(String, MediaThumbnail)>> = Mutex::new(None);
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

fn emit_action(action: StandaloneIslandAction) {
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

struct LayerMaskGuard<'a> {
    ctx: &'a ID2D1DeviceContext,
    params: D2D1_LAYER_PARAMETERS1,
    active: bool,
}
impl<'a> LayerMaskGuard<'a> {
    unsafe fn push(
        ctx: &'a ID2D1DeviceContext,
        content_bounds: D2D_RECT_F,
        mask: Option<ID2D1RoundedRectangleGeometry>,
        opacity: f32,
    ) -> Self {
        let mut guard = Self {
            ctx,
            params: D2D1_LAYER_PARAMETERS1 {
                contentBounds: content_bounds,
                geometricMask: ManuallyDrop::new(mask.map(Into::into)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: opacity.clamp(0.0, 1.0),
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            },
            active: true,
        };
        guard.ctx.PushLayer(&guard.params, None);
        guard.active = true;
        guard
    }
}
impl Drop for LayerMaskGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            if self.active {
                self.ctx.PopLayer();
            }
            ManuallyDrop::drop(&mut self.params.geometricMask);
            ManuallyDrop::drop(&mut self.params.opacityBrush);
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
    surface: Option<GfxSurface>,
    config: AppConfig,
    island_cfg: GlassIslandConfig,
    /// The island's own choice of page while lyrics are on.
    wave_page: bool,
    /// Where a wheel notch turns the page, as last drawn.
    pages_zone: D2D_RECT_F,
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
    view: IslandView,
    hovered: bool,
    tracking_mouse: bool,
    hover_action: Option<HitAction>,
    pressed_action: Option<HitAction>,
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
    battery_pct: Option<u8>,
    last_cam_probe: Option<Instant>,
    recovering: bool,
    art_key: String,
    art_retry_after: Option<Instant>,
    art_bitmap: Option<IconBitmap>,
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
    hover_fade: HoverFade<HitAction>,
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
    inbox: Inbox,
    mixer: Mixer,
    hover_leave_at: Option<Instant>,
    outside_hook: HHOOK,
    hit_rects: Vec<(D2D_RECT_F, HitAction)>,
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

    fn should_be_visible(&self) -> bool {
        Self::is_mode_active(&self.config) && !self.suspended && !self.fullscreen_hidden
    }

    fn is_bottom(&self) -> bool {
        self.island_cfg.mode == GlassIslandMode::StandaloneBottom
    }

    fn compute_tokens(cfg: &AppConfig) -> DesignTokens {
        DesignTokens::from_theme(&cfg.theme)
    }

    fn update_window_geometry(&mut self) {
        let mon = island_monitor(self.island_cfg.screen);
        self.mon_rect = mon.work_rect;
        let scale = self.island_cfg.standalone_scale.clamp(0.80, 1.35);
        self.mon_dpi = mon.dpi;
        self.eff_dpi = mon.dpi * scale;
        let px_scale = self.eff_dpi / 96.0;
        let w_px = (CANVAS_W_DIP * px_scale).round().max(1.0) as i32;
        let h_px = (CANVAS_H_DIP * px_scale).round().max(1.0) as i32;
        let offset_px =
            (self.island_cfg.standalone_offset_y.clamp(0.0, 120.0) * mon.dpi / 96.0).round() as i32;
        let dock_clear_dip = glass_island_dock_clearance();
        self.last_dock_clear = dock_clear_dip;
        let dock_clear_px = (dock_clear_dip * mon.dpi / 96.0).round() as i32;

        let x = mon.work_rect.left + (mon.work_rect.right - mon.work_rect.left - w_px) / 2;
        let y = if self.is_bottom() {
            (mon.work_rect.bottom - offset_px - dock_clear_px - h_px).max(mon.work_rect.top)
        } else {
            (mon.work_rect.top + offset_px).min(mon.work_rect.bottom - h_px)
        };
        let size_changed = w_px != self.win_w || h_px != self.win_h;
        self.win_x = x;
        self.win_y = y;
        self.win_w = w_px;
        self.win_h = h_px;

        if size_changed {
            if let Some(ref mut surf) = self.surface {
                let _ = surf.resize(w_px as u32, h_px as u32, self.eff_dpi);
            }
            self.cached_pill_mask = None;
            self.cached_art_clip = None;
            self.last_applied_rgn = None;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.win_x,
                self.win_y,
                self.win_w,
                self.win_h,
                SWP_NOACTIVATE
                    | if self.visible {
                        SWP_SHOWWINDOW
                    } else {
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER
                    },
            );
        }
    }

    fn now_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    fn has_concurrent_activity(&self) -> bool {
        let has_media = self.island_cfg.show_media
            && self.media.as_ref().map(|m| m.has_track()).unwrap_or(false);
        let has_timer = self.island_cfg.show_timers && self.timer_snap.is_some();
        let has_transfer = self.island_cfg.show_transfers && self.transfer_snap.is_some();
        let has_privacy = self.island_cfg.show_camera_mic && (self.mic_active || self.cam_active);
        has_media || has_timer || has_transfer || has_privacy
    }

    fn update_retraction(&mut self, in_top_center_4px: bool) {
        self.pq.set_concurrent(self.has_concurrent_activity());
        self.pq
            .set_expanded(matches!(self.view, IslandView::Expanded));
        let transient = matches!(
            self.view,
            IslandView::HoverPeek
                | IslandView::HudToast { .. }
                | IslandView::BluetoothCard(_)
                | IslandView::PowerCard(_)
                | IslandView::LevelCard(_)
                | IslandView::Notification { .. }
        ) || self.layout_flash.is_some();
        self.pq.set_transient(transient);

        let should_consider_hide = !self.is_bottom()
            && self.pq.effective() == glass_powertools::IslandPriority::Idle
            && !self.hovered
            && is_foreground_window_maximized_on(self.mon_rect);
        let now_ms = self.now_ms();
        if !should_consider_hide {
            let _ = self.dwell.update(false, now_ms, true);
            if (self.retract_s.target - 1.0).abs() > 0.01 {
                self.retract_s.set_target(1.0);
                self.animating = true;
            }
        } else {
            let wake = self.dwell.update(in_top_center_4px, now_ms, false);
            let target = if wake { 1.0 } else { 0.0 };
            if (self.retract_s.target - target).abs() > 0.01 {
                self.retract_s.set_target(target);
                self.animating = true;
            }
        }
    }

    fn resting_width_dip(&self) -> f32 {
        let mut w = 78.0_f32;
        let show_m = self.island_cfg.show_media
            && self.media.as_ref().map(|m| m.has_track()).unwrap_or(false);
        if show_m {
            w = 192.0;
            if self.config.media.visualizer_in_island {
                w += 18.0;
            }
        }
        if self.island_cfg.show_camera_mic && self.mic_active {
            w += 11.0;
        }
        if self.island_cfg.show_camera_mic && self.cam_active {
            w += 11.0;
        }
        if self.island_cfg.show_timers && self.timer_snap.is_some() {
            w += 56.0;
        }
        if self.island_cfg.show_transfers && self.transfer_snap.is_some() {
            w += 42.0;
        }
        w += 40.0 * self.layout_pill_s.value.clamp(0.0, 1.0);
        w.clamp(112.0, CANVAS_W_DIP - 8.0)
    }

    fn target_dims(&self) -> (f32, f32, f32, f32, f32) {
        let has_media = self.island_cfg.show_media
            && self.media.as_ref().map(|m| m.has_track()).unwrap_or(false);
        match self.view {
            IslandView::Resting => (self.resting_width_dip(), REST_H_DIP, REST_R_DIP, 0.0, 1.0),
            IslandView::HoverPeek => (356.0, 60.0, PEEK_R_DIP, 1.0, 1.0),
            IslandView::Expanded => match self.active_tab {
                IslandTab::Home => {
                    if has_media {
                        let h = if self.lyrics_page() {
                            292.0 + LYRICS_EXTRA_H
                        } else if self.config.media.visualizer_in_island {
                            292.0
                        } else {
                            252.0
                        };
                        (404.0, h, EXPANDED_R_DIP, 1.0, 1.0)
                    } else if self.island_cfg.show_transfers && self.transfer_snap.is_some() {
                        (404.0, 192.0, EXPANDED_R_DIP, 1.0, 1.0)
                    } else {
                        (404.0, 152.0, EXPANDED_R_DIP, 1.0, 1.0)
                    }
                }
                IslandTab::Shelf => {
                    let has_tr = self.island_cfg.show_transfers && self.transfer_snap.is_some();
                    let rows = self.shelf_items.len().clamp(0, 3) as f32;
                    let list_h = if rows > 0.0 { rows * 44.0 + 4.0 } else { 0.0 };
                    let h = 58.0 + list_h + 40.0 + if has_tr { 52.0 } else { 10.0 };
                    (404.0, h.clamp(160.0, 304.0), EXPANDED_R_DIP, 1.0, 1.0)
                }
                IslandTab::Devices => {
                    let has_tr = self.island_cfg.show_transfers && self.transfer_snap.is_some();
                    (
                        404.0,
                        if has_tr { 254.0 } else { 202.0 },
                        EXPANDED_R_DIP,
                        1.0,
                        1.0,
                    )
                }
                IslandTab::Notifications => {
                    let h = island_notifications::expanded_height();
                    (404.0, h, EXPANDED_R_DIP, 1.0, 1.0)
                }
                IslandTab::Mixer => {
                    let h = island_mixer::expanded_height();
                    (404.0, h, EXPANDED_R_DIP, 1.0, 1.0)
                }
            },
            IslandView::HudToast { .. } => (272.0, 40.0, 20.0, 1.0, 1.0),
            IslandView::BluetoothCard(_) => (320.0, 56.0, PEEK_R_DIP, 1.0, 1.0),
            IslandView::PowerCard(_) => (284.0, 52.0, PEEK_R_DIP, 1.0, 1.0),
            IslandView::LevelCard(_) => (256.0, 44.0, PEEK_R_DIP, 1.0, 1.0),
            IslandView::Notification { .. } => (376.0, 78.0, PEEK_R_DIP, 1.0, 1.0),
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
            } else if tab == IslandTab::Mixer {
                self.mixer.rewind();
                island_mixer::refresh();
            } else {
                self.tab_indicator_s.set_target(tab.index() as f32);
            }
            self.tab_fade_s.config = glass_gfx::paced_spring(SpringConfig::MACOS_FADE);
            self.tab_fade_s.snap(0.0);
            self.tab_fade_s.set_target(1.0);
            self.retarget();
        }
    }

    fn sync_external_snapshots(&mut self) {
        self.transfer_snap = if self.island_cfg.show_transfers {
            get_glass_island_transfer_snapshot()
        } else {
            None
        };
        let tgt = self
            .transfer_snap
            .as_ref()
            .and_then(|t| t.percent)
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        self.transfer_progress_s.set_target(tgt);
        self.shelf_items = if self.island_cfg.show_shelf {
            glass_island_shelf_items()
        } else {
            Vec::new()
        };
        self.bt_devices = if self.island_cfg.show_devices {
            get_glass_island_bt_devices_snapshot()
        } else {
            Vec::new()
        };
        if self.visible {
            self.queue_missing_shelf_icons();
        }
    }

    fn queue_missing_shelf_icons(&mut self) {
        let mut to_fetch = Vec::new();
        for item in self.shelf_items.iter().take(MAX_SHELF_ICONS) {
            if !self.shelf_icons.contains_key(&item.path)
                && self.shelf_icons_pending.insert(item.path.clone())
            {
                to_fetch.push(item.path.clone());
            }
        }
        if to_fetch.is_empty() {
            return;
        }
        let target_hwnd = self.hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("glass-island-icons".into())
            .spawn(move || {
                for path in to_fetch {
                    let item = extract_icon_from_path(&path, 32);
                    if let Ok(mut q) = PENDING_SHELF_ICONS.lock() {
                        if q.len() >= MAX_SHELF_ICONS {
                            q.remove(0);
                        }
                        q.push((path, item));
                    }
                    // SAFETY: `IsWindow` guards against recycled or destroyed HWND.
                    unsafe {
                        let h = HWND(target_hwnd as *mut _);
                        if windows::Win32::UI::WindowsAndMessaging::IsWindow(h).as_bool() {
                            let _ = PostMessageW(h, WM_APP_ISLAND_SHELF_ICON, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            });
    }

    /// Computes the `(x0, y0, x1, y1, ellipse)` OS `HRGN` for the Standalone Island.
    /// When retracted (`retract_val <= 0.04` or `ret_op <= 0.02`), top-edge mode shrinks strictly
    /// to a thin wake strip (`<= TOP_EDGE_ZONE_DIP`), and bottom-edge mode collapses to empty `0×0`
    /// so browser tabs/apps underneath are never blocked or covered by a ghost capsule.
    fn compute_window_region_rect(
        pill: D2D_RECT_F,
        rad: f32,
        scale: f32,
        is_bottom: bool,
        retract_val: f32,
        ret_op: f32,
    ) -> (i32, i32, i32, i32, i32) {
        if retract_val <= 0.04 || ret_op <= 0.02 {
            if is_bottom {
                return (0, 0, 0, 0, 0);
            }
            let x0 = (pill.left * scale).floor() as i32;
            let x1 = (pill.right * scale).ceil() as i32;
            let y1 = (TOP_EDGE_ZONE_DIP * scale).ceil().max(4.0) as i32;
            return (x0, 0, x1, y1, 2);
        }
        let x0_raw = (pill.left * scale).floor() as i32;
        let y0_raw = (pill.top * scale).floor() as i32;
        let x1_raw = (pill.right * scale).ceil() as i32;
        let y1_raw = (pill.bottom * scale).ceil() as i32;
        let r_px = (rad * scale).round().max(1.0) as i32;
        let (x0, y0, x1, y1, el) =
            glass_gfx::compute_aa_window_rgn_rect(x0_raw, y0_raw, x1_raw, y1_raw, r_px, 3);
        (x0, y0, x1, y1, el)
    }

    fn sync_window_region(&mut self, pill: D2D_RECT_F, rad: f32, ret_op: f32) {
        let s = self.eff_dpi / 96.0;
        let (x0, y0, x1, y1, el) = Self::compute_window_region_rect(
            pill,
            rad,
            s,
            self.is_bottom(),
            self.retract_s.value,
            ret_op,
        );
        let key = (x0, y0, x1, y1, el);
        if self.last_applied_rgn == Some(key) {
            return;
        }
        // SAFETY: `SetWindowRgn` assumes ownership of `rgn` when it returns non-zero;
        // on zero return we immediately free `rgn` via `DeleteObject`.
        unsafe {
            let rw = (x1 - x0).max(0);
            let rh = (y1 - y0).max(0);
            let rgn = CreateRoundRectRgn(x0, y0, x1, y1, el.max(0).min(rw), el.max(0).min(rh));
            if rgn.is_invalid() {
                return;
            }
            if SetWindowRgn(self.hwnd, rgn, false) == 0 {
                let _ = DeleteObject(rgn);
            } else {
                self.last_applied_rgn = Some(key);
            }
        }
    }

    fn retarget(&mut self) {
        self.update_retraction(false);
        if matches!(self.view, IslandView::Resting) {
            self.inbox.rewind();
            self.mixer.rewind();
        }
        let (tw, th, tr, ta, ts) = self.target_dims();
        self.read_backdrop(tw, th);
        let cfg = if matches!(self.view, IslandView::Resting) {
            glass_gfx::morph_spring(false)
        } else {
            glass_gfx::morph_spring(true)
        };
        self.width_s.config = cfg;
        self.height_s.config = cfg;
        self.radius_s.config = cfg;
        self.retract_s.config = glass_gfx::morph_spring(true);
        self.scale_s.config = glass_gfx::snappy_spring(true);
        self.content_alpha.config =
            glass_gfx::paced_spring(if matches!(self.view, IslandView::Resting) {
                SpringConfig::ISLAND_CONTENT_EXIT
            } else {
                SpringConfig::ISLAND_CONTENT_ENTER
            });
        if !self.tokens.motion.enabled {
            self.width_s.snap(tw);
            self.height_s.snap(th);
            self.radius_s.snap(tr);
            self.scale_s.snap(1.0);
            self.tab_indicator_s.snap(self.tab_indicator_s.target);
            self.tab_fade_s.snap(self.tab_fade_s.target);
            self.layout_pill_s.snap(self.layout_pill_s.target);
            self.transfer_progress_s
                .snap(self.transfer_progress_s.target);
            self.level_s.snap(self.level_s.target);
            self.retract_s.snap(self.retract_s.target);
            // Under Reduced Motion, keep a short clean ~105 ms opacity fade with zero slides/scales.
            self.content_alpha.set_target(ta);
            if (self.content_alpha.target - self.content_alpha.value).abs() > 0.005 {
                self.last_frame = Instant::now();
                self.animating = true;
            } else {
                self.content_alpha.snap(ta);
                self.animating = false;
            }
        } else {
            self.width_s.set_target(tw);
            self.height_s.set_target(th);
            self.radius_s.set_target(tr);
            self.content_alpha.set_target(ta);
            self.scale_s.set_target(ts);
            self.last_frame = Instant::now();
            self.animating = true;
        }
        self.sync_outside_hook();
        self.sync_timers();
    }

    fn live_pill_rect_dip(&self) -> D2D_RECT_F {
        let w = self.width_s.value.clamp(72.0, CANVAS_W_DIP - 4.0);
        let h = self.height_s.value.clamp(28.0, CANVAS_H_DIP - 4.0);
        let left = (CANVAS_W_DIP - w) * 0.5;
        let top = if self.is_bottom() {
            CANVAS_H_DIP - h - 2.0
        } else {
            2.0
        };
        D2D_RECT_F {
            left,
            top,
            right: left + w,
            bottom: top + h,
        }
    }

    fn report_obstacle(&self) {
        if !self.visible {
            report_banner_obstacle(BannerObstacleSource::GlassIsland, None);
            return;
        }
        let r = self.live_pill_rect_dip();
        let s = self.eff_dpi / 96.0;
        let screen_r = RECT {
            left: self.win_x + (r.left * s).floor() as i32,
            top: self.win_y + (r.top * s).floor() as i32,
            right: self.win_x + (r.right * s).ceil() as i32,
            bottom: self.win_y + (r.bottom * s).ceil() as i32,
        };
        report_banner_obstacle(BannerObstacleSource::GlassIsland, Some(screen_r));
    }

    fn sync_outside_hook(&mut self) {
        let want = self.visible && matches!(self.view, IslandView::Expanded);
        if want && self.outside_hook.0.is_null() {
            STANDALONE_HOOK_HWND.store(self.hwnd.0 as isize, Ordering::Release);
            unsafe {
                if let Ok(hmod) = GetModuleHandleW(None) {
                    if let Ok(h) =
                        SetWindowsHookExW(WH_MOUSE_LL, Some(island_outside_mouse_proc), hmod, 0)
                    {
                        self.outside_hook = h;
                    }
                }
            }
        } else if !want && !self.outside_hook.0.is_null() {
            STANDALONE_HOOK_HWND.store(0, Ordering::Release);
            unsafe {
                let _ = UnhookWindowsHookEx(self.outside_hook);
            }
            self.outside_hook = HHOOK::default();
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

    fn sync_timers(&mut self) {
        let want_eq = self.wants_eq_anim();
        audio_viz_set_client(VIZ_CLIENT_ISLAND, want_eq);
        // EQ & beat rim are now stepped smoothly at native 60–360 Hz VSync via `is_animating()` /
        // `step_frame()`, so keep `TIMER_EQ_ID` disarmed for zero redundant timer churn.
        if self.eq_timer_armed {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_EQ_ID);
            }
            self.eq_timer_armed = false;
        }

        if self.visible && !self.clock_timer_armed {
            let now = LocalDateTime::now();
            let ms = ((60u32.saturating_sub(now.second as u32)) * 1000 + 80).clamp(500, 61_000);
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_CLOCK_ID, ms, None);
            }
            self.clock_timer_armed = true;
        } else if !self.visible && self.clock_timer_armed {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_CLOCK_ID);
            }
            self.clock_timer_armed = false;
        }

        let want_mixer = self.visible && self.mixer_open();
        if want_mixer != self.mixer_timer_armed {
            unsafe {
                if want_mixer {
                    let _ = SetTimer(self.hwnd, TIMER_MIXER_ID, island_mixer::REFRESH_MS, None);
                } else {
                    let _ = KillTimer(self.hwnd, TIMER_MIXER_ID);
                }
            }
            self.mixer_timer_armed = want_mixer;
        }

        let layout_at = self.layout_flash.as_ref().map(|(_, t)| *t);
        let waiting_note =
            (matches!(self.view, IslandView::Resting) && !self.notes.is_empty()).then(Instant::now);
        // The open player's clock advances even when the visualizer is off or quiet.
        let seek_tick = (matches!(self.view, IslandView::Expanded)
            && self
                .media
                .as_ref()
                .is_some_and(|m| m.is_playing && m.has_track()))
        .then(|| Instant::now() + Duration::from_secs(1));
        let next_dl = [
            self.revert_at,
            self.hover_leave_at,
            layout_at,
            waiting_note,
            seek_tick,
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(deadline) = next_dl.filter(|_| self.visible) {
            let rem = deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as u32;
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_DEADLINE_ID, rem.clamp(20, 35_000), None);
            }
        } else {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_DEADLINE_ID);
            }
        }
        if let Some(rem_ms) = self
            .dwell
            .remaining_ms(self.now_ms())
            .filter(|_| self.visible)
        {
            unsafe {
                let _ = SetTimer(
                    self.hwnd,
                    TIMER_DWELL_ID,
                    rem_ms.clamp(16, TOP_EDGE_DWELL_MS) as u32,
                    None,
                );
            }
            self.dwell_timer_armed = true;
        } else if self.dwell_timer_armed {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_DWELL_ID);
            }
            self.dwell_timer_armed = false;
        }
    }

    fn show(&mut self) {
        if self.visible {
            return;
        }
        let held = self.tokens.backdrop;
        self.tokens = DesignTokens::over_backdrop(&self.config.theme, held);
        self.battery_pct = get_battery_info().map(|(pct, _)| pct);
        // Position off-screen/hidden first so Frame 0 D2D Present completes before SWP_SHOWWINDOW.
        self.update_window_geometry();
        self.visible = true;
        if self.surface.is_none() {
            if let Ok(surf) = GfxSurface::new(
                self.hwnd,
                self.win_w.max(1) as u32,
                self.win_h.max(1) as u32,
                self.eff_dpi,
            ) {
                self.surface = Some(surf);
            }
        }
        self.backdrop.reconfigure(
            self.hwnd,
            self.tokens.dark,
            self.tokens.effects.blur_enabled && !self.tokens.effects.high_contrast,
            SurfaceRole::FloatingPopover.blur_dip(),
        );
        self.media = latest_glass_island_media();
        self.timer_snap = get_glass_island_timer_snapshot();
        self.sync_external_snapshots();
        self.retarget();
        // Render & Present Frame 0 BEFORE revealing the HWND or backdrop visual (zero blank pill flash).
        self.render();
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.win_x,
                self.win_y,
                self.win_w,
                self.win_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.sync_timers();
        self.report_obstacle();
    }

    fn hide(&mut self) {
        if !self.visible {
            report_banner_obstacle(BannerObstacleSource::GlassIsland, None);
            return;
        }
        self.visible = false;
        self.animating = false;
        self.hovered = false;
        self.tracking_mouse = false;
        self.hover_action = None;
        self.pressed_action = None;
        self.view = IslandView::Resting;
        self.revert_at = None;
        self.hover_leave_at = None;
        self.sync_outside_hook();
        self.sync_timers();
        self.backdrop.hide();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.cached_art_clip = None;
        self.cached_pill_mask = None;
        self.last_applied_rgn = None;
        self.drag_hover = false;
        self.drag_out_origin = None;
        self.shelf_icons.clear();
        self.shelf_icons_pending.clear();
        self.art_bitmap = None;
        self.surface = None;
        report_banner_obstacle(BannerObstacleSource::GlassIsland, None);
        glass_gfx::trim_gpu_memory();
    }

    fn sync_visibility(&mut self) {
        if self.should_be_visible() {
            set_glass_island_standalone_active(true);
            register_glass_island_standalone_hwnd(self.hwnd.0 as isize);
            self.show();
        } else {
            set_glass_island_standalone_active(false);
            self.hide();
        }
    }

    fn refresh_camera_async(&mut self) {
        if !self.island_cfg.show_camera_mic {
            self.cam_active = false;
            return;
        }
        if is_camera_event_driven_live() {
            let live = is_camera_in_use();
            CAM_ACTIVE.store(live, Ordering::Relaxed);
            self.cam_active = live;
            return;
        }
        self.cam_active = CAM_ACTIVE.load(Ordering::Relaxed);
        if !cam_probe_due(self.last_cam_probe) || CAM_IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        self.last_cam_probe = Some(Instant::now());
        let _ = std::thread::Builder::new()
            .name("glass-island-cam".into())
            .spawn(|| {
                struct Guard;
                impl Drop for Guard {
                    fn drop(&mut self) {
                        CAM_IN_FLIGHT.store(false, Ordering::Release);
                    }
                }
                let _g = Guard;
                CAM_ACTIVE.store(is_camera_in_use(), Ordering::Relaxed);
            });
    }

    fn maybe_fetch_artwork(&mut self) {
        let Some(ref m) = self.media else {
            self.art_key.clear();
            self.art_bitmap = None;
            self.art_accent = None;
            return;
        };
        if !m.has_track() {
            self.art_key.clear();
            self.art_bitmap = None;
            self.art_accent = None;
            return;
        }
        let key = format!("{}|{}|{}", m.source_app, m.title, m.artist);
        if self.art_key == key
            && (self.art_bitmap.is_some()
                || self
                    .art_retry_after
                    .map(|t| Instant::now() < t)
                    .unwrap_or(false))
        {
            return;
        }
        if ART_IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        let target_hwnd = self.hwnd.0 as isize;
        let expected_source = m.source_app.clone();
        let expected_title = m.title.clone();
        self.art_key = key.clone();
        self.art_retry_after = Some(Instant::now() + Duration::from_secs(3));
        std::thread::spawn(move || {
            struct Guard;
            impl Drop for Guard {
                fn drop(&mut self) {
                    ART_IN_FLIGHT.store(false, Ordering::Release);
                }
            }
            let _g = Guard;
            if let Some(item) = query_primary_media_with_artwork() {
                if item.info.source_app == expected_source && item.info.title == expected_title {
                    if let Some(thumb) = item.thumbnail {
                        if let Ok(mut slot) = PENDING_ART.lock() {
                            *slot = Some((key, thumb));
                        }
                        unsafe {
                            let h = HWND(target_hwnd as *mut _);
                            if windows::Win32::UI::WindowsAndMessaging::IsWindow(h).as_bool() {
                                let _ =
                                    PostMessageW(h, WM_APP_ISLAND_ART_READY, WPARAM(0), LPARAM(0));
                            }
                        }
                    }
                }
            }
        });
    }

    fn drain_events(&mut self) {
        self.island_cfg = current_glass_island_config();
        self.media = latest_glass_island_media();
        let timer_snap = get_glass_island_timer_snapshot();
        let timer_changed = timer_snap != self.timer_snap;
        self.timer_snap = timer_snap;
        let transfer_snap = self.transfer_snap.clone();
        self.sync_external_snapshots();
        let transfer_changed = transfer_snap != self.transfer_snap;
        self.mic_active = self.island_cfg.show_camera_mic && crate::bar::shared_mic_active();
        self.refresh_camera_async();
        let events = drain_glass_island_events();
        let mut changed = !events.is_empty() || timer_changed || transfer_changed;
        // Following the cursor: an idle pill moves over before it shows something new.
        if changed
            && self.visible
            && self.island_cfg.screen == IslandScreen::All
            && matches!(self.view, IslandView::Resting)
            && monitor_from_cursor().work_rect != self.mon_rect
        {
            self.update_window_geometry();
        }
        for ev in events {
            match ev {
                IslandEvent::LayoutFlash { code } => {
                    // Smooth inline language switch inside Resting pill or Expanded header.
                    if let Some(clean) = sanitize_layout_tag(&code) {
                        self.layout_flash = Some((clean, Instant::now() + LAYOUT_FLASH_TTL));
                        self.layout_pill_s.set_target(1.0);
                    }
                }
                IslandEvent::HudToast { message } => {
                    if !matches!(self.view, IslandView::Expanded) {
                        let replaced = matches!(
                            self.view,
                            IslandView::HudToast { .. }
                                | IslandView::BluetoothCard(_)
                                | IslandView::PowerCard(_)
                                | IslandView::LevelCard(_)
                        );
                        self.keep_note_for_later();
                        self.view = IslandView::HudToast { message };
                        self.revert_at = Some(Instant::now() + HUD_TTL);
                        self.trigger_status_replace_pulse(replaced);
                    }
                }
                IslandEvent::DevicesUpdated => {
                    self.sync_external_snapshots();
                }
                // Fits the card to the new row count.
                IslandEvent::MixerUpdated => {
                    if self.mixer_open() {
                        self.retarget();
                    }
                }
                IslandEvent::BluetoothActivity(card) => {
                    self.bt_devices = get_glass_island_bt_devices_snapshot();
                    if self.island_cfg.show_devices && !matches!(self.view, IslandView::Expanded) {
                        let replaced = matches!(
                            self.view,
                            IslandView::HudToast { .. }
                                | IslandView::BluetoothCard(_)
                                | IslandView::PowerCard(_)
                                | IslandView::LevelCard(_)
                        );
                        self.keep_note_for_later();
                        self.view = IslandView::BluetoothCard(card);
                        self.revert_at = Some(Instant::now() + BT_CARD_TTL);
                        self.trigger_status_replace_pulse(replaced);
                    }
                }
                IslandEvent::PowerActivity(card) => {
                    if self.island_cfg.show_devices && !matches!(self.view, IslandView::Expanded) {
                        let replaced = matches!(
                            self.view,
                            IslandView::HudToast { .. }
                                | IslandView::BluetoothCard(_)
                                | IslandView::PowerCard(_)
                                | IslandView::LevelCard(_)
                        );
                        self.keep_note_for_later();
                        self.view = IslandView::PowerCard(card);
                        self.revert_at = Some(Instant::now() + POWER_CARD_TTL);
                        self.trigger_status_replace_pulse(replaced);
                    }
                }
                IslandEvent::LevelActivity(card) => {
                    if !matches!(self.view, IslandView::Expanded) {
                        let same_kind = matches!(
                            &self.view,
                            IslandView::LevelCard(prev) if prev.is_brightness == card.is_brightness
                        );
                        let replaced = !same_kind
                            && matches!(
                                self.view,
                                IslandView::HudToast { .. }
                                    | IslandView::BluetoothCard(_)
                                    | IslandView::PowerCard(_)
                                    | IslandView::LevelCard(_)
                            );
                        let target_lvl = if card.muted {
                            0.0
                        } else {
                            card.level.clamp(0.0, 1.0)
                        };
                        if !same_kind {
                            self.level_s.snap(target_lvl);
                        } else {
                            self.level_s.set_target(target_lvl);
                        }
                        self.keep_note_for_later();
                        self.view = IslandView::LevelCard(card);
                        self.revert_at = Some(Instant::now() + LEVEL_CARD_TTL);
                        if replaced {
                            self.trigger_status_replace_pulse(true);
                        }
                    }
                }
                IslandEvent::TransferUpdated | IslandEvent::ShelfUpdated => {
                    self.sync_external_snapshots();
                }
                IslandEvent::Notification {
                    id,
                    app_name,
                    title,
                    body,
                } => {
                    let note = IslandNote {
                        id,
                        app_name,
                        title,
                        body,
                    };
                    // An open list already shows it: queueing a card for later would repeat it.
                    let listed = matches!(self.view, IslandView::Expanded)
                        && self.active_tab == IslandTab::Notifications;
                    if matches!(self.view, IslandView::Resting | IslandView::HoverPeek)
                        && self.notes.is_empty()
                    {
                        self.present_note(note);
                    } else if !listed {
                        self.notes.push(note);
                        // The card on screen makes way sooner, unless the pointer is holding it.
                        if matches!(self.view, IslandView::Notification { .. }) {
                            let soon = Instant::now() + self.notes.dwell(NOTIF_TTL);
                            self.revert_at = self.revert_at.map(|at| at.min(soon));
                        }
                    }
                }
                IslandEvent::MediaUpdate { track_changed } => {
                    self.maybe_fetch_artwork();
                    if self.island_cfg.show_media
                        && track_changed
                        && self
                            .media
                            .as_ref()
                            .map(|m| m.is_playing && m.has_track())
                            .unwrap_or(false)
                        && matches!(self.view, IslandView::Resting | IslandView::HoverPeek)
                    {
                        self.view = IslandView::HoverPeek;
                        self.revert_at = Some(Instant::now() + MEDIA_GLANCE_TTL);
                    }
                }
            }
        }
        if (glass_island_dock_clearance() - self.last_dock_clear).abs() > 0.5 && self.visible {
            self.update_window_geometry();
            changed = true;
        }
        if changed && self.visible {
            self.retarget();
            if !self.animating {
                self.render();
            }
            self.report_obstacle();
        } else if self.visible {
            self.sync_timers();
        }
    }

    fn check_deadlines(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = false;
        if let Some((_, exp)) = self.layout_flash {
            if now >= exp {
                self.layout_flash = None;
                self.layout_pill_s.set_target(0.0);
                changed = true;
            }
        }
        if let Some(leave) = self.hover_leave_at {
            if now >= leave {
                self.hover_leave_at = None;
                if !self.hovered && matches!(self.view, IslandView::HoverPeek) {
                    self.view = IslandView::Resting;
                    changed = true;
                }
            }
        }
        if let Some(at) = self.revert_at {
            if now >= at {
                self.revert_at = None;
                if !self.hovered && !matches!(self.view, IslandView::Resting) {
                    self.view = IslandView::Resting;
                    changed = true;
                }
            }
        }
        if matches!(self.view, IslandView::Resting) {
            if let Some(note) = self.notes.pop() {
                self.present_note(note);
                changed = true;
            }
        }
        if changed {
            self.retarget();
        }
        changed
    }

    fn present_note(&mut self, note: IslandNote) {
        self.view = IslandView::Notification {
            id: note.id,
            app_name: note.app_name,
            title: note.title,
            body: note.body,
        };
        self.revert_at = Some(Instant::now() + self.notes.dwell(NOTIF_TTL));
    }

    fn keep_note_for_later(&mut self) {
        if let IslandView::Notification {
            id,
            app_name,
            title,
            body,
        } = &self.view
        {
            self.notes.resume_later(IslandNote {
                id: *id,
                app_name: app_name.clone(),
                title: title.clone(),
                body: body.clone(),
            });
        }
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
            if self.revert_at.is_some() {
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
        if matches!(self.view, IslandView::HoverPeek) {
            self.hover_leave_at = Some(Instant::now() + HOVER_LEAVE_GRACE);
            self.sync_timers();
            return true;
        }
        if matches!(
            self.view,
            IslandView::HudToast { .. }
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
            let v =
                pulse_velocity_for_peak(SpringConfig::CARD_PULSE.stiffness, CARD_PULSE_PEAK_DELTA);
            self.scale_s.config = SpringConfig::CARD_PULSE;
            self.scale_s.set_target(1.0);
            self.scale_s.velocity = (self.scale_s.velocity.clamp(0.0, 0.6) + v).min(v * 1.25);
            self.content_alpha.value = self.content_alpha.value.min(0.35);
        }
    }

    fn step_frame(&mut self) -> bool {
        if !self.visible {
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
    fn light(&self, act: HitAction) -> ControlLight {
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

    /// The wheel moves whichever list is open.
    fn lyrics_page(&self) -> bool {
        self.config.media.lyrics_enabled && !self.wave_page
    }

    fn turn_page(&mut self) {
        self.wave_page = !self.wave_page;
        self.retarget();
        self.last_frame = Instant::now();
        self.animating = self.tokens.motion.enabled;
        self.render();
    }

    /// Whether a wheel notch at this client point turns the player's page.
    fn turns_page_at(&self, lparam: LPARAM) -> bool {
        let zone = self.pages_zone;
        if !matches!(self.view, IslandView::Expanded)
            || self.active_tab != IslandTab::Home
            || zone.right <= zone.left
        {
            return false;
        }
        let mut pt = windows::Win32::Foundation::POINT {
            x: i32::from(lparam.0 as u16 as i16),
            y: i32::from((lparam.0 >> 16) as u16 as i16),
        };
        // SAFETY: the island window belongs to this thread; `pt` is a local.
        if !unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut pt) }.as_bool() {
            return false;
        }
        let x = pt.x as f32 * 96.0 / self.eff_dpi;
        let y = pt.y as f32 * 96.0 / self.eff_dpi;
        x >= zone.left && x <= zone.right && y >= zone.top && y <= zone.bottom
    }

    fn scroll_list(&mut self, notches: i32) {
        if !matches!(self.view, IslandView::Expanded) {
            return;
        }
        let animate = self.tokens.motion.enabled;
        let moved = match self.active_tab {
            IslandTab::Notifications => self.inbox.scroll_notches(notches, animate),
            IslandTab::Mixer => self.mixer.scroll_notches(notches, animate),
            _ => false,
        };
        if moved {
            self.last_frame = Instant::now();
            self.animating = self.tokens.motion.enabled;
            self.render();
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<HitAction> {
        if let Some((sr, dur)) = self.seek_bar_rect {
            if dur > 0 && x >= sr.left && x <= sr.right && y >= sr.top - 7.0 && y <= sr.bottom + 7.0
            {
                let frac = ((x - sr.left) / (sr.right - sr.left).max(1.0)).clamp(0.0, 1.0);
                return Some(HitAction::SeekAt((frac * dur as f32).round() as u32));
            }
        }
        for &(r, act) in self.hit_rects.iter().rev() {
            if x >= r.left && x <= r.right && y >= r.top && y <= r.bottom {
                return Some(act);
            }
        }
        let pill = self.live_pill_rect_dip();
        if x >= pill.left && x <= pill.right && y >= pill.top && y <= pill.bottom {
            return match self.view {
                IslandView::Notification { .. } => Some(HitAction::OpenNotificationCenter),
                _ => Some(HitAction::ToggleExpand),
            };
        }
        None
    }

    fn execute_hit(&mut self, act: HitAction) -> IslandHitOutcome {
        match act {
            HitAction::ToggleExpand => {
                self.revert_at = None;
                self.hover_leave_at = None;
                self.view = match self.view {
                    IslandView::Expanded => IslandView::Resting,
                    _ => {
                        self.battery_pct = get_battery_info().map(|(pct, _)| pct);
                        self.sync_external_snapshots();
                        IslandView::Expanded
                    }
                };
                self.scale_s.impulse(-0.65);
                self.retarget();
                IslandHitOutcome::None
            }
            HitAction::SelectTab(i) => {
                let tab = IslandTab::from_index(i);
                // The bell and the speaker are toggles: pressing again goes back.
                if tab.index() >= 3 && self.active_tab == tab {
                    self.select_tab(IslandTab::Home);
                } else {
                    self.select_tab(tab);
                }
                IslandHitOutcome::None
            }
            HitAction::ToggleMicMute => IslandHitOutcome::ToggleMicMute,
            HitAction::ToggleFocus => {
                // A new round opens its row, with pause and reset.
                if glass_powertools::toggle_focus_timer() {
                    self.select_tab(IslandTab::Devices);
                }
                self.timer_snap = get_glass_island_timer_snapshot();
                self.render();
                IslandHitOutcome::None
            }
            HitAction::Mixer(hit) => {
                self.mixer.click(hit);
                IslandHitOutcome::None
            }
            HitAction::TurnPage => {
                self.turn_page();
                IslandHitOutcome::None
            }
            HitAction::CycleSource => {
                if let Some(ref m) = self.media {
                    pick_next_media_source(&m.source_app);
                }
                IslandHitOutcome::None
            }
            HitAction::Inbox(InboxHit::Open(id)) => {
                self.view = IslandView::Resting;
                self.retarget();
                IslandHitOutcome::NotificationClick(id)
            }
            HitAction::Inbox(InboxHit::Dismiss(id)) => {
                glass_win_shell::request_dismiss_bridged_notification(id);
                self.retarget();
                IslandHitOutcome::None
            }
            HitAction::Inbox(InboxHit::ClearAll) => {
                glass_win_shell::request_clear_all_bridged_notifications();
                self.retarget();
                IslandHitOutcome::None
            }
            HitAction::ShelfItem(_) => IslandHitOutcome::None,
            HitAction::ShelfCopyItem(idx) => {
                if let Some(it) = self.shelf_items.get(idx) {
                    IslandHitOutcome::CopyShelf(vec![it.path.clone()])
                } else {
                    IslandHitOutcome::None
                }
            }
            HitAction::ShelfRemove(idx) => {
                if let Some(it) = self.shelf_items.get(idx).cloned() {
                    let _ = glass_island_shelf_remove(&it.path);
                    self.shelf_icons.remove(&it.path);
                    self.sync_external_snapshots();
                    self.retarget();
                }
                IslandHitOutcome::None
            }
            HitAction::OpenSpotlight => {
                self.view = IslandView::Resting;
                self.retarget();
                IslandHitOutcome::Action(StandaloneIslandAction::OpenSpotlight)
            }
            HitAction::OpenControlCenter => {
                self.view = IslandView::Resting;
                self.retarget();
                IslandHitOutcome::Action(StandaloneIslandAction::OpenControlCenter)
            }
            HitAction::OpenWidgets => {
                self.view = IslandView::Resting;
                self.retarget();
                IslandHitOutcome::Action(StandaloneIslandAction::OpenWidgets)
            }
            HitAction::OpenSettings => {
                self.view = IslandView::Resting;
                self.retarget();
                IslandHitOutcome::Action(StandaloneIslandAction::OpenSettings)
            }
            HitAction::OpenNotificationCenter => {
                // The center lists everything that was waiting.
                self.notes.clear();
                let id = match self.view {
                    IslandView::Notification { id, .. } => Some(id),
                    _ => None,
                };
                self.view = IslandView::Resting;
                self.retarget();
                if let Some(nid) = id {
                    IslandHitOutcome::NotificationClick(nid)
                } else {
                    open_windows_notification_center();
                    IslandHitOutcome::None
                }
            }
            HitAction::FocusMediaApp => {
                if let Some(ref m) = self.media {
                    focus_media_source_window(&m.source_app, &m.title);
                }
                IslandHitOutcome::None
            }
            HitAction::ToggleShuffle => {
                if let Some(ref mut m) = self.media.as_mut().filter(|m| m.shuffle_supported) {
                    let target = !m.is_shuffle;
                    m.is_shuffle = target;
                    let src = m.source_app.clone();
                    let synced = m.clone();
                    glass_powertools::glass_island_update_media_info(Some(synced), false);
                    control_media_session_async_notify(
                        &src,
                        MediaControlCmd::SetShuffle(target),
                        Some(Box::new(|_ok| {
                            poke_active_media_session_monitor();
                        })),
                    );
                }
                IslandHitOutcome::None
            }
            HitAction::CycleRepeat => {
                if let Some(ref mut m) = self.media.as_mut().filter(|m| m.repeat_supported) {
                    let next_mode = match m.repeat_mode {
                        MediaRepeatMode::None => MediaRepeatMode::List,
                        MediaRepeatMode::List => MediaRepeatMode::Track,
                        MediaRepeatMode::Track => MediaRepeatMode::None,
                    };
                    m.repeat_mode = next_mode;
                    let src = m.source_app.clone();
                    let synced = m.clone();
                    glass_powertools::glass_island_update_media_info(Some(synced), false);
                    control_media_session_async_notify(
                        &src,
                        MediaControlCmd::SetRepeat(next_mode),
                        Some(Box::new(|_ok| {
                            poke_active_media_session_monitor();
                        })),
                    );
                }
                IslandHitOutcome::None
            }
            HitAction::Prev => {
                if let Some(m) = self.media.as_ref().filter(|m| m.prev_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::Previous);
                }
                IslandHitOutcome::None
            }
            HitAction::PlayPause => {
                if let Some(m) = self.media.as_ref().filter(|m| m.play_pause_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::TogglePlayPause);
                }
                IslandHitOutcome::None
            }
            HitAction::TimerTogglePause => {
                dispatch_glass_island_timer_command(IslandTimerCommand::TogglePause);
                self.timer_snap = get_glass_island_timer_snapshot();
                self.render();
                IslandHitOutcome::None
            }
            HitAction::TimerReset => {
                dispatch_glass_island_timer_command(IslandTimerCommand::Reset);
                self.timer_snap = get_glass_island_timer_snapshot();
                self.render();
                IslandHitOutcome::None
            }
            HitAction::Next => {
                if let Some(m) = self.media.as_ref().filter(|m| m.next_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::Next);
                }
                IslandHitOutcome::None
            }
            HitAction::SeekAt(sec) => {
                if let Some(m) = self
                    .media
                    .as_ref()
                    .filter(|m| !m.is_live && m.seek_enabled && m.duration_secs > 0)
                {
                    let clamped = sec.min(m.duration_secs);
                    self.media_pos_base_secs = clamped as f64;
                    self.media_pos_anchor = Instant::now();
                    seek_media_session(&m.source_app, clamped);
                }
                IslandHitOutcome::None
            }
        }
    }

    fn shelf_paths_at(&self, act: HitAction) -> Option<Vec<String>> {
        match act {
            HitAction::ShelfItem(idx) => self.shelf_items.get(idx).map(|it| vec![it.path.clone()]),
            _ => None,
        }
    }

    /// Rebuilds the surface after GPU device loss, drops bitmaps tied to the old device and
    /// repaints once: a resting island gets no other frame.
    /// Returns `true` if the surface was rebuilt (and the island already repainted).
    fn recover_surface(&mut self, error: windows::core::Error) -> bool {
        let Some(surface) = self.surface.as_mut() else {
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
        if !self.visible {
            return;
        }
        self.hover_fade
            .follow(self.hover_action, &self.tokens.motion);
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
        let Some(ref surface) = self.surface else {
            return;
        };
        self.hit_rects.clear();
        self.seek_bar_rect = None;
        self.pages_zone = D2D_RECT_F::default();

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

            let _layer = LayerMaskGuard::push(ctx, pill, mask_geo, 1.0);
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

            let view_clone = self.view.clone();
            match view_clone {
                IslandView::Resting => {
                    let cy = (pill.top + pill.bottom) * 0.5;
                    let pad_x = 11.0_f32;
                    let mut x = pill.left + pad_x;
                    let max_x = pill.right - pad_x;
                    let layout_t = self.layout_pill_s.value.clamp(0.0, 1.0);
                    let badge_w = if self.layout_flash.is_some() && layout_t > 0.04 {
                        30.0 * layout_t
                    } else {
                        0.0
                    };
                    let badge_reserve = if badge_w > 0.5 { badge_w + 6.0 } else { 0.0 };
                    let right_limit = (max_x - badge_reserve).max(x + 24.0);
                    let show_tr = self.island_cfg.show_transfers && self.transfer_snap.is_some();

                    // Card 6B compact pill variants:
                    if let Some(ref m) = media_live {
                        // Circular 24 DIP art + concise title + 5-bar micro-viz (dots when paused!)
                        let art_r = D2D_RECT_F {
                            left: x,
                            top: cy - 12.0,
                            right: x + 24.0,
                            bottom: cy + 12.0,
                        };
                        draw_art_raw(
                            surface,
                            &self.art_bitmap,
                            &mut self.cached_art_clip,
                            art_r,
                            12.0,
                            viz_start,
                        );
                        x += 30.0;
                        let viz_w = if self.config.media.visualizer_in_island {
                            26.0
                        } else {
                            0.0
                        };
                        let tr_w = if show_tr { 32.0 } else { 0.0 };
                        let title_r = (right_limit - viz_w - tr_w - 6.0).max(x + 24.0);
                        draw_txt(
                            surface,
                            &m.title,
                            (glass_core::T_SECONDARY * ts).min(13.8),
                            FontWeight::SemiBold,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                left: x,
                                top: pill.top,
                                right: title_r,
                                bottom: pill.bottom,
                            },
                            fg_primary,
                        );
                        let mut rx = title_r + 6.0;
                        if show_tr && rx + 26.0 <= right_limit {
                            if let Some(ref tr) = self.transfer_snap {
                                let frac = if tr.completed {
                                    1.0
                                } else {
                                    tr.percent
                                        .unwrap_or(self.transfer_progress_s.value)
                                        .clamp(0.0, 1.0)
                                };
                                let track_c = if tokens.dark {
                                    D2D1_COLOR_F {
                                        r: 1.0,
                                        g: 1.0,
                                        b: 1.0,
                                        a: 0.14,
                                    }
                                } else {
                                    D2D1_COLOR_F {
                                        r: 12.0 / 255.0,
                                        g: 14.0 / 255.0,
                                        b: 18.0 / 255.0,
                                        a: 0.14,
                                    }
                                };
                                let _ = draw_vec_progress_ring(
                                    surface,
                                    rx + 12.0,
                                    cy,
                                    10.0,
                                    frac,
                                    2.2,
                                    track_c,
                                    if tr.completed { tokens.success } else { accent },
                                );
                                surface.draw_tabular_line(
                                    &format!("{}%", (frac * 100.0).round() as u32),
                                    7.2,
                                    FontWeight::SemiBold,
                                    TextAlign::Center,
                                    false,
                                    D2D_RECT_F {
                                        left: rx,
                                        top: cy - 6.0,
                                        right: rx + 24.0,
                                        bottom: cy + 6.0,
                                    },
                                    fg_primary,
                                );
                                rx += 28.0;
                            }
                        }
                        if self.config.media.visualizer_in_island && rx + 20.0 <= right_limit {
                            let wave_r = D2D_RECT_F {
                                left: rx,
                                top: cy - 7.0,
                                right: (rx + 22.5).min(right_limit),
                                bottom: cy + 7.0,
                            };
                            draw_synchronized_soundwave(
                                surface,
                                wave_r,
                                &self.micro_bars,
                                1.0,
                                m.is_playing,
                                viz_start,
                                viz_end,
                                fg_primary,
                                1.0,
                            );
                        }
                    } else if let Some(ref t) = timer_live {
                        // Amber timer circle + tabular `04:12`
                        let tint = if t.finished {
                            color_with_alpha(tokens.danger, 0.25)
                        } else {
                            color_with_alpha(tokens.warning, 0.25)
                        };
                        let ic_c = if t.finished {
                            tokens.danger
                        } else {
                            tokens.warning
                        };
                        if let Ok(tb) = surface.get_or_create_brush(tint) {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: x + 11.0, y: cy },
                                    radiusX: 11.0,
                                    radiusY: 11.0,
                                },
                                &tb,
                            );
                        }
                        let _ = draw_vec_timer(surface, x + 11.0, cy, 12.0, ic_c);
                        x += 28.0;
                        surface.draw_tabular_line(
                            &fmt_mmss(t.display_secs),
                            (glass_core::T_SECONDARY * ts).min(13.8),
                            FontWeight::SemiBold,
                            TextAlign::Leading,
                            false,
                            D2D_RECT_F {
                                left: x,
                                top: pill.top,
                                right: right_limit,
                                bottom: pill.bottom,
                            },
                            fg_primary,
                        );
                    } else if let Some(tr) = self.transfer_snap.as_ref().filter(|_| show_tr) {
                        let _ = draw_vec_transfer_arrow(surface, x + 8.0, cy, 12.0, accent);
                        x += 20.0;
                        let frac = if tr.completed {
                            1.0
                        } else {
                            tr.percent
                                .unwrap_or(self.transfer_progress_s.value)
                                .clamp(0.0, 1.0)
                        };
                        draw_txt(
                            surface,
                            &tr.label,
                            (glass_core::T_SECONDARY * ts).min(13.5),
                            FontWeight::Medium,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                left: x,
                                top: pill.top,
                                right: (right_limit - 30.0).max(x + 20.0),
                                bottom: pill.bottom,
                            },
                            fg_primary,
                        );
                        let rcx = right_limit - 12.0;
                        let track_c = if tokens.dark {
                            D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 0.14,
                            }
                        } else {
                            D2D1_COLOR_F {
                                r: 12.0 / 255.0,
                                g: 14.0 / 255.0,
                                b: 18.0 / 255.0,
                                a: 0.14,
                            }
                        };
                        let _ = draw_vec_progress_ring(
                            surface,
                            rcx,
                            cy,
                            10.0,
                            frac,
                            2.2,
                            track_c,
                            if tr.completed { tokens.success } else { accent },
                        );
                        surface.draw_tabular_line(
                            &format!("{}%", (frac * 100.0).round() as u32),
                            7.2,
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            false,
                            D2D_RECT_F {
                                left: rcx - 12.0,
                                top: cy - 6.0,
                                right: rcx + 12.0,
                                bottom: cy + 6.0,
                            },
                            fg_primary,
                        );
                    } else {
                        if show_mic && x + 8.0 <= right_limit {
                            if let Ok(b) = surface.get_or_create_brush(tokens.warning) {
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: x + 3.0, y: cy },
                                        radiusX: 2.8,
                                        radiusY: 2.8,
                                    },
                                    &b,
                                );
                            }
                            x += 10.0;
                        }
                        if show_cam && x + 8.0 <= right_limit {
                            if let Ok(b) = surface.get_or_create_brush(tokens.success) {
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: x + 3.0, y: cy },
                                        radiusX: 2.8,
                                        radiusY: 2.8,
                                    },
                                    &b,
                                );
                            }
                            x += 10.0;
                        }
                        let text_r = if rtl {
                            max_x
                                - if show_mic { 10.0 } else { 0.0 }
                                - if show_cam { 10.0 } else { 0.0 }
                        } else {
                            right_limit
                        };
                        surface.draw_tabular_line(
                            &time_str,
                            (glass_core::T_SECONDARY * ts).min(13.8),
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            rtl,
                            D2D_RECT_F {
                                left: if rtl { x + badge_reserve } else { x },
                                top: pill.top,
                                right: if rtl { text_r } else { right_limit },
                                bottom: pill.bottom,
                            },
                            fg_primary,
                        );
                    }
                    if let Some((ref code, _)) = self.layout_flash {
                        if let Some(bw) = crate::notch_island::safe_layout_badge_width(
                            1.0,
                            layout_t,
                            max_x - pill.left - pad_x,
                        ) {
                            let br = if rtl {
                                D2D_RECT_F {
                                    left: pill.left + pad_x,
                                    top: cy - 8.5,
                                    right: pill.left + pad_x + bw,
                                    bottom: cy + 8.5,
                                }
                            } else {
                                D2D_RECT_F {
                                    left: max_x - bw,
                                    top: cy - 8.5,
                                    right: max_x,
                                    bottom: cy + 8.5,
                                }
                            };
                            draw_layout_inline_badge(surface, br, code, layout_t, accent, ts);
                        }
                    }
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
                IslandView::HudToast { message } => {
                    draw_txt(
                        surface,
                        &message,
                        (glass_core::T_BODY * ts).min(15.0),
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                        D2D_RECT_F {
                            left: pill.left + 12.0,
                            top: pill.top,
                            right: pill.right - 12.0,
                            bottom: pill.bottom,
                        },
                        fg_primary,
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
                    draw_txt(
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
                    draw_txt(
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
                        draw_txt(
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
                        .push((pill, HitAction::OpenNotificationCenter));
                }
                IslandView::HoverPeek => {
                    let c = D2D_RECT_F {
                        left: pill.left + 14.0,
                        top: pill.top + 8.0,
                        right: pill.right - 14.0,
                        bottom: pill.bottom - 8.0,
                    };
                    if let Some(ref m) = media_live {
                        let art_r = D2D_RECT_F {
                            left: if rtl { c.right - 38.0 } else { c.left },
                            top: c.top + (c.bottom - c.top - 38.0) * 0.5,
                            right: if rtl { c.right } else { c.left + 38.0 },
                            bottom: c.top + (c.bottom - c.top + 38.0) * 0.5,
                        };
                        draw_art_raw(
                            surface,
                            &self.art_bitmap,
                            &mut self.cached_art_clip,
                            art_r,
                            8.0,
                            accent,
                        );
                        self.hit_rects.push((art_r, HitAction::FocusMediaApp));
                        let (tl, tr, cx0) = if rtl {
                            (c.left + 92.0, art_r.left - 10.0, c.left)
                        } else {
                            (art_r.right + 10.0, c.right - 92.0, c.right - 84.0)
                        };
                        draw_txt(
                            surface,
                            &m.title,
                            (glass_core::T_BODY * ts).min(14.5),
                            FontWeight::SemiBold,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                left: tl,
                                top: art_r.top + 2.0,
                                right: tr,
                                bottom: art_r.top + 20.0,
                            },
                            fg_primary,
                        );
                        draw_txt(
                            surface,
                            &media_artist_display(m),
                            (glass_core::T_CAPTION * ts).min(13.0),
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                left: tl,
                                top: art_r.top + 20.0,
                                right: tr,
                                bottom: art_r.bottom,
                            },
                            fg_secondary,
                        );
                        let mid_y = (art_r.top + art_r.bottom) * 0.5;
                        let lights = [HitAction::Prev, HitAction::PlayPause, HitAction::Next]
                            .map(|act| self.light(act));
                        draw_compact_transport(
                            surface,
                            &mut self.hit_rects,
                            lights,
                            cx0,
                            mid_y,
                            m.is_playing,
                            m.prev_enabled,
                            m.play_pause_enabled,
                            m.next_enabled,
                            fg_primary,
                            glass_hover,
                            &tokens,
                        );
                    } else if let Some(ref t) = timer_live {
                        let lbl = lang.t(t.label_key());
                        draw_txt(
                            surface,
                            &format!("{lbl} · {}", fmt_mmss(t.display_secs)),
                            (glass_core::T_BODY * ts).min(16.0),
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            rtl,
                            c,
                            if t.finished { tokens.danger } else { accent },
                        );
                    } else {
                        draw_txt(
                            surface,
                            &format!("{time_str} · {date_str}"),
                            (glass_core::T_BODY * ts).min(15.0),
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            rtl,
                            c,
                            fg_primary,
                        );
                    }
                }
                IslandView::Expanded => {
                    let ca = self.content_alpha.value.clamp(0.0, 1.0);
                    let _op_layer = surface.push_opacity_layer(ca, pill);
                    let c = D2D_RECT_F {
                        left: pill.left + 16.0,
                        top: pill.top + 12.0,
                        right: pill.right - 16.0,
                        bottom: pill.bottom - 12.0,
                    };
                    let mic_muted = cached_mic_muted().unwrap_or(false);
                    let has_dev_dot = self.bt_devices.iter().any(|d| d.connected)
                        || timer_live.is_some()
                        || (self.island_cfg.show_transfers && self.transfer_snap.is_some());
                    let tab_light =
                        [0, 1, 2].map(|i| self.hover_fade.level(HitAction::SelectTab(i)));
                    let bell_light =
                        self.light(HitAction::SelectTab(IslandTab::Notifications.index()));
                    let hdr_r = D2D_RECT_F {
                        bottom: (c.top + 28.0).min(c.bottom),
                        ..c
                    };
                    let mixer_tab = HitAction::SelectTab(IslandTab::Mixer.index());
                    let (tab_rects, mic_btn_r, mixer_r, focus_r, bell_r) =
                        draw_island_compact_header(
                            surface,
                            hdr_r,
                            self.active_tab,
                            self.tab_indicator_s.value,
                            tab_light,
                            self.shelf_items.len(),
                            has_dev_dot,
                            mic_muted,
                            self.light(HitAction::ToggleMicMute),
                            self.light(mixer_tab),
                            self.island_cfg.show_timers.then(|| HeaderFocus {
                                active: glass_powertools::focus_timer_active(),
                                light: self.light(HitAction::ToggleFocus),
                            }),
                            self.island_cfg.show_notifications.then(|| HeaderBell {
                                unread: island_notifications::unread_count(),
                                light: bell_light,
                            }),
                            lang,
                            &tokens,
                            fg_primary,
                            fg_secondary,
                            rtl,
                            ts,
                        );
                    for (i, r) in tab_rects.into_iter().enumerate() {
                        let act = HitAction::SelectTab(i);
                        self.light(act).draw_glint(surface, r, 11.0, &tokens, 1.0);
                        self.hit_rects.push((r, act));
                    }
                    self.hit_rects.push((mic_btn_r, HitAction::ToggleMicMute));
                    self.hit_rects.push((mixer_r, mixer_tab));
                    if let Some(r) = focus_r {
                        self.hit_rects.push((r, HitAction::ToggleFocus));
                    }
                    if let Some(r) = bell_r {
                        let bell = IslandTab::Notifications.index();
                        self.hit_rects.push((r, HitAction::SelectTab(bell)));
                    }
                    let _ = (time_str, date_str);

                    let body_top = hdr_r.bottom + 12.0;
                    let body_r = D2D_RECT_F {
                        left: c.left,
                        top: body_top,
                        right: c.right,
                        bottom: c.bottom.max(body_top + 10.0),
                    };
                    let fade = self.tab_fade_s.value.clamp(0.0, 1.0);
                    let slide_x = (1.0 - fade) * 9.0 * self.tab_dir * if rtl { -1.0 } else { 1.0 };
                    {
                        let _tab_op = surface.push_opacity_layer(fade, body_r);
                        let _tab_xf = if slide_x.abs() > 0.05 {
                            ctx.SetTransform(&Matrix3x2::translation(slide_x, 0.0));
                            Some(TransformGuard(ctx))
                        } else {
                            None
                        };
                        match self.active_tab {
                            IslandTab::Home => {
                                let mut y = body_r.top;
                                if let Some(ref m) = media_live {
                                    // Card 6D: 56×56 concentric 14 DIP art + Source ↗ + bold title + muted artist
                                    let art_sz = 56.0;
                                    let pulse_grow = if m.is_playing {
                                        self.beat_pulse * 1.2
                                    } else {
                                        0.0
                                    };
                                    let art_l = if rtl {
                                        body_r.right - art_sz
                                    } else {
                                        body_r.left
                                    };
                                    let art_r = D2D_RECT_F {
                                        left: art_l - pulse_grow * 0.5,
                                        top: y - pulse_grow * 0.5,
                                        right: art_l + art_sz + pulse_grow * 0.5,
                                        bottom: y + art_sz + pulse_grow * 0.5,
                                    };
                                    draw_art_raw(
                                        surface,
                                        &self.art_bitmap,
                                        &mut self.cached_art_clip,
                                        art_r,
                                        14.0,
                                        viz_start,
                                    );
                                    self.hit_rects.push((art_r, HitAction::FocusMediaApp));
                                    let (tl, tr) = if rtl {
                                        (body_r.left + 4.0, body_r.right - art_sz - 14.0)
                                    } else {
                                        (body_r.left + art_sz + 14.0, body_r.right - 4.0)
                                    };
                                    // The page dots take the far end of this row.
                                    let dots = self
                                        .config
                                        .media
                                        .lyrics_enabled
                                        .then(|| island_page_dots_rect(body_r, y, art_sz, rtl));
                                    let tl = if rtl && dots.is_some() { tl + 12.0 } else { tl };
                                    let tr = if !rtl && dots.is_some() {
                                        tr - 12.0
                                    } else {
                                        tr
                                    };
                                    let badge = source_badge(surface, ts, m, tl, tr, y, rtl);
                                    self.light(HitAction::CycleSource).draw_fill(
                                        surface,
                                        badge.rect,
                                        tokens.radii.control,
                                        glass_idle,
                                        glass_hover,
                                        &tokens,
                                        1.0,
                                    );
                                    glass_gfx::draw_frost_edge(
                                        surface, badge.rect, 8.5, &tokens, 1.0,
                                    );
                                    draw_txt(
                                        surface,
                                        &badge.label,
                                        (glass_core::T_CAPTION * ts).min(12.5),
                                        FontWeight::Medium,
                                        TextAlign::Center,
                                        false,
                                        badge.rect,
                                        color_with_alpha(fg_primary, 0.85),
                                    );
                                    draw_txt(
                                        surface,
                                        &m.title,
                                        (glass_core::T_TITLE * ts).min(17.0),
                                        FontWeight::SemiBold,
                                        TextAlign::Leading,
                                        rtl,
                                        D2D_RECT_F {
                                            left: tl,
                                            top: y + 20.0,
                                            right: tr,
                                            bottom: y + 39.0,
                                        },
                                        fg_primary,
                                    );
                                    draw_txt(
                                        surface,
                                        &media_artist_display(m),
                                        (glass_core::T_SECONDARY * ts).min(13.5),
                                        FontWeight::Regular,
                                        TextAlign::Leading,
                                        rtl,
                                        D2D_RECT_F {
                                            left: tl,
                                            top: y + 39.0,
                                            right: tr,
                                            bottom: y + 56.0,
                                        },
                                        fg_secondary,
                                    );
                                    self.hit_rects.push((
                                        D2D_RECT_F {
                                            left: tl,
                                            top: y,
                                            right: tr,
                                            bottom: y + art_sz,
                                        },
                                        HitAction::FocusMediaApp,
                                    ));
                                    // Pushed last: it lies on top of the title area.
                                    if let Some(area) = badge.switch_area {
                                        self.hit_rects.push((area, HitAction::CycleSource));
                                    }

                                    let page = self.config.media.lyrics_enabled && !self.wave_page;
                                    let lyrics = island_lyrics(page, m);
                                    let stage_h = if page { LYRICS_STAGE_H } else { WAVE_STAGE_H };
                                    let stage_r = D2D_RECT_F {
                                        left: body_r.left,
                                        top: y + art_sz + 4.0,
                                        right: body_r.right,
                                        bottom: y + art_sz + 4.0 + stage_h,
                                    };
                                    if let Some(r) = dots {
                                        glass_gfx::draw_page_dots(
                                            surface,
                                            (r.left + r.right) * 0.5,
                                            (r.top + r.bottom) * 0.5,
                                            usize::from(page),
                                            2,
                                            self.hover_action == Some(HitAction::TurnPage),
                                            &tokens,
                                            1.0,
                                        );
                                        self.hit_rects.push((r, HitAction::TurnPage));
                                        self.pages_zone = D2D_RECT_F {
                                            top: y,
                                            bottom: stage_r.bottom,
                                            ..body_r
                                        };
                                    }
                                    // The wave keeps its height, centred in a taller stage.
                                    let wave_top = stage_r.top + (stage_h - WAVE_STAGE_H) * 0.5;
                                    let wave_r = D2D_RECT_F {
                                        top: wave_top,
                                        bottom: wave_top + WAVE_STAGE_H,
                                        ..stage_r
                                    };
                                    let viz = self.config.media.visualizer_in_island;
                                    let viz_off = if viz || page {
                                        // Lyrics of the track take the wave's place.
                                        if viz && lyrics.is_none() {
                                            draw_synchronized_soundwave(
                                                surface,
                                                wave_r,
                                                &self.expanded_bars,
                                                1.0,
                                                m.is_playing,
                                                viz_start,
                                                viz_end,
                                                fg_primary,
                                                1.0,
                                            );
                                        }
                                        stage_h + 4.0
                                    } else {
                                        0.0
                                    };
                                    let bar_y = y + art_sz + 6.0 + viz_off;
                                    let track_r = D2D_RECT_F {
                                        left: body_r.left,
                                        top: bar_y - 2.0,
                                        right: body_r.right,
                                        bottom: bar_y + 2.0,
                                    };
                                    if let Ok(trb) = surface.get_or_create_brush(seek_track) {
                                        ctx.FillRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: track_r,
                                                radiusX: 2.0,
                                                radiusY: 2.0,
                                            },
                                            &trb,
                                        );
                                    }
                                    let track_sig = format!(
                                        "{}|{}|{:?}|{}|{}|{}",
                                        m.source_app,
                                        m.title,
                                        m.position_sample,
                                        m.duration_secs,
                                        m.is_live as u8,
                                        m.playback_rate_x100
                                    );
                                    if self.media_pos_track_sig != track_sig {
                                        self.media_pos_track_sig = track_sig;
                                        (self.media_pos_base_secs, self.media_pos_anchor) =
                                            media_position_anchor(m);
                                    }
                                    let is_live = m.is_live;
                                    let can_seek =
                                        !is_live && m.seek_enabled && m.duration_secs > 0;
                                    let disp_ms = if is_live {
                                        m.position_secs.saturating_mul(1000)
                                    } else {
                                        live_media_position_ms(
                                            self.media_pos_base_secs,
                                            self.media_pos_anchor.elapsed().as_secs_f64()
                                                * (m.playback_rate_x100 as f64 / 100.0)
                                                    .clamp(0.25, 4.0),
                                            m.duration_secs,
                                            m.is_playing,
                                        )
                                    };
                                    let disp_pos = disp_ms / 1000;
                                    if let Some(key) =
                                        lyrics.as_ref().and_then(LyricsState::message_key)
                                    {
                                        self.lyric_wake =
                                            lyrics.as_ref().and_then(LyricsState::look_again_ms);
                                        draw_txt(
                                            surface,
                                            lang.t(key),
                                            (glass_core::T_SECONDARY * ts).min(13.5),
                                            FontWeight::Regular,
                                            TextAlign::Center,
                                            rtl,
                                            stage_r,
                                            fg_secondary,
                                        );
                                    }
                                    if let Some(LyricsState::Found(lines)) = &lyrics {
                                        let change_in = draw_lyrics(
                                            surface,
                                            stage_r,
                                            lines,
                                            disp_ms,
                                            LyricsStyle {
                                                current: fg_primary,
                                                dim: fg_secondary,
                                                text_scale: ts,
                                                motion: self.tokens.motion.enabled,
                                                prefs: self.config.media.lyrics(),
                                            },
                                        );
                                        if m.is_playing {
                                            self.lyric_wake = change_in.map(|ms| {
                                                lyric_wake_ms(ms, m.playback_rate_x100, 10)
                                            });
                                        }
                                    }
                                    if is_live {
                                        if m.is_playing {
                                            if let Ok(lb) = surface.get_or_create_brush(
                                                color_with_alpha(tokens.danger, 0.85),
                                            ) {
                                                ctx.FillRoundedRectangle(
                                                    &D2D1_ROUNDED_RECT {
                                                        rect: track_r,
                                                        radiusX: 2.0,
                                                        radiusY: 2.0,
                                                    },
                                                    &lb,
                                                );
                                            }
                                        }
                                        self.seek_bar_rect = None;
                                        let live_r = D2D_RECT_F {
                                            left: body_r.left,
                                            top: bar_y + 6.0,
                                            right: body_r.right,
                                            bottom: bar_y + 20.0,
                                        };
                                        let dot_x = if rtl {
                                            live_r.right - 3.5
                                        } else {
                                            live_r.left + 3.5
                                        };
                                        let dot_c = if m.is_playing {
                                            tokens.danger
                                        } else {
                                            fg_secondary
                                        };
                                        if let Ok(db) = surface.get_or_create_brush(dot_c) {
                                            ctx.FillEllipse(
                                                &D2D1_ELLIPSE {
                                                    point: D2D_POINT_2F {
                                                        x: dot_x,
                                                        y: (live_r.top + live_r.bottom) * 0.5,
                                                    },
                                                    radiusX: 3.0,
                                                    radiusY: 3.0,
                                                },
                                                &db,
                                            );
                                        }
                                        draw_txt(
                                            surface,
                                            lang.t("media.live"),
                                            (glass_core::T_CAPTION * ts).min(12.5),
                                            FontWeight::SemiBold,
                                            TextAlign::Leading,
                                            rtl,
                                            D2D_RECT_F {
                                                left: if rtl {
                                                    live_r.left
                                                } else {
                                                    live_r.left + 10.0
                                                },
                                                right: if rtl {
                                                    live_r.right - 10.0
                                                } else {
                                                    live_r.right
                                                },
                                                ..live_r
                                            },
                                            dot_c,
                                        );
                                    } else {
                                        if m.duration_secs > 0 {
                                            let prog = (disp_pos as f32 / m.duration_secs as f32)
                                                .clamp(0.0, 1.0);
                                            if prog > 0.005 {
                                                if let Ok(gb) = surface
                                                    .get_or_create_horizontal_gradient(
                                                        viz_start,
                                                        viz_end,
                                                        track_r.left,
                                                        track_r.right.max(track_r.left + 1.0),
                                                    )
                                                {
                                                    ctx.FillRoundedRectangle(
                                                        &D2D1_ROUNDED_RECT {
                                                            rect: D2D_RECT_F {
                                                                right: (track_r.left
                                                                    + (track_r.right
                                                                        - track_r.left)
                                                                        * prog)
                                                                    .max(track_r.left + 4.0),
                                                                ..track_r
                                                            },
                                                            radiusX: 2.0,
                                                            radiusY: 2.0,
                                                        },
                                                        &gb,
                                                    );
                                                }
                                            }
                                        }
                                        self.seek_bar_rect = if can_seek {
                                            Some((track_r, m.duration_secs))
                                        } else {
                                            None
                                        };
                                        surface.draw_tabular_line(
                                            &format_media_duration(disp_pos),
                                            (glass_core::T_CAPTION * ts).min(12.5),
                                            FontWeight::Medium,
                                            TextAlign::Leading,
                                            false,
                                            D2D_RECT_F {
                                                left: body_r.left,
                                                top: bar_y + 6.0,
                                                right: body_r.left + 64.0,
                                                bottom: bar_y + 20.0,
                                            },
                                            fg_secondary,
                                        );
                                        if m.duration_secs > 0 {
                                            surface.draw_tabular_line(
                                                &format_media_duration(m.duration_secs),
                                                (glass_core::T_CAPTION * ts).min(12.5),
                                                FontWeight::Medium,
                                                TextAlign::Trailing,
                                                false,
                                                D2D_RECT_F {
                                                    left: body_r.right - 64.0,
                                                    top: bar_y + 6.0,
                                                    right: body_r.right,
                                                    bottom: bar_y + 20.0,
                                                },
                                                fg_secondary,
                                            );
                                        }
                                    }
                                    let btn_cy = bar_y + 42.0;
                                    let mid = (body_r.left + body_r.right) * 0.5;
                                    let specs: [(f32, f32, f32, HitAction, bool); 5] = [
                                        (
                                            mid - 98.0,
                                            28.0,
                                            14.0,
                                            HitAction::ToggleShuffle,
                                            m.shuffle_supported,
                                        ),
                                        (mid - 50.0, 32.0, 16.0, HitAction::Prev, m.prev_enabled),
                                        (
                                            mid,
                                            36.0,
                                            18.0,
                                            HitAction::PlayPause,
                                            m.play_pause_enabled,
                                        ),
                                        (mid + 50.0, 32.0, 16.0, HitAction::Next, m.next_enabled),
                                        (
                                            mid + 98.0,
                                            28.0,
                                            14.0,
                                            HitAction::CycleRepeat,
                                            m.repeat_supported,
                                        ),
                                    ];
                                    for &(bx, bw, br_h, act, enabled) in specs.iter() {
                                        let is_play = act == HitAction::PlayPause;
                                        let hov = enabled && self.hover_action == Some(act);
                                        let (light, balpha) = if enabled {
                                            (self.light(act), 1.0)
                                        } else {
                                            (ControlLight::default(), 0.34)
                                        };
                                        let (idle, lit) = if !is_play {
                                            (color_with_alpha(glass_hover, 0.0), glass_hover)
                                        } else if tokens.dark {
                                            let idle = D2D1_COLOR_F {
                                                r: 1.0,
                                                g: 1.0,
                                                b: 1.0,
                                                a: 0.16,
                                            };
                                            (idle, color_with_alpha(idle, 1.5))
                                        } else {
                                            let idle = D2D1_COLOR_F {
                                                r: 12.0 / 255.0,
                                                g: 14.0 / 255.0,
                                                b: 18.0 / 255.0,
                                                a: 0.10,
                                            };
                                            (idle, glass_hover)
                                        };
                                        let raw = D2D_RECT_F {
                                            left: bx - br_h,
                                            top: btn_cy - br_h,
                                            right: bx + br_h,
                                            bottom: btn_cy + br_h,
                                        };
                                        let br = light.draw_fill(
                                            surface, raw, br_h, idle, lit, &tokens, balpha,
                                        );
                                        if is_play {
                                            draw_specular_rim(
                                                surface,
                                                br,
                                                (br.bottom - br.top) * 0.5,
                                                &tokens,
                                                0.45 * balpha,
                                            );
                                        }
                                        light.draw_glint(surface, br, br_h, &tokens, balpha);
                                        let is_shuf_on = enabled
                                            && act == HitAction::ToggleShuffle
                                            && m.is_shuffle;
                                        let is_rep_on = enabled
                                            && act == HitAction::CycleRepeat
                                            && m.repeat_mode
                                                != glass_win_shell::MediaRepeatMode::None;
                                        let fg = if is_shuf_on || is_rep_on {
                                            accent
                                        } else if matches!(
                                            act,
                                            HitAction::ToggleShuffle | HitAction::CycleRepeat
                                        ) && !hov
                                        {
                                            fg_secondary
                                        } else {
                                            fg_primary
                                        };
                                        let fga = color_with_alpha(fg, balpha);
                                        match act {
                                            HitAction::ToggleShuffle => {
                                                let _ = draw_vec_shuffle(
                                                    surface, bx, btn_cy, 13.0, fga,
                                                );
                                            }
                                            HitAction::Prev => {
                                                let _ = draw_vec_media_prev(
                                                    surface, bx, btn_cy, 13.0, fga,
                                                );
                                            }
                                            HitAction::PlayPause => {
                                                if m.is_playing {
                                                    let _ = draw_vec_media_pause(
                                                        surface, bx, btn_cy, 13.5, fga,
                                                    );
                                                } else {
                                                    let _ = draw_vec_media_play(
                                                        surface,
                                                        bx + 0.8,
                                                        btn_cy,
                                                        13.5,
                                                        fga,
                                                    );
                                                }
                                            }
                                            HitAction::Next => {
                                                let _ = draw_vec_media_next(
                                                    surface, bx, btn_cy, 13.0, fga,
                                                );
                                            }
                                            HitAction::CycleRepeat => {
                                                let _ =
                                                    draw_vec_repeat(surface, bx, btn_cy, 13.0, fga);
                                                if m.repeat_mode == MediaRepeatMode::Track {
                                                    surface.draw_tabular_line(
                                                        "1",
                                                        7.5,
                                                        FontWeight::Bold,
                                                        TextAlign::Center,
                                                        false,
                                                        D2D_RECT_F {
                                                            left: bx + 3.0,
                                                            top: btn_cy - 10.0,
                                                            right: bx + 12.0,
                                                            bottom: btn_cy - 1.0,
                                                        },
                                                        fga,
                                                    );
                                                }
                                            }
                                            _ => {}
                                        }
                                        if enabled {
                                            self.hit_rects.push((
                                                D2D_RECT_F {
                                                    left: bx - bw * 0.5,
                                                    top: btn_cy - br_h,
                                                    right: bx + bw * 0.5,
                                                    bottom: btn_cy + br_h,
                                                },
                                                act,
                                            ));
                                        }
                                    }
                                    y = btn_cy + 28.0;
                                    draw_inset_row_divider(
                                        surface,
                                        body_r.left,
                                        body_r.right,
                                        y,
                                        &tokens,
                                        1.0,
                                    );
                                    y += 10.0;
                                } else {
                                    if self.island_cfg.show_transfers {
                                        if let Some(ref tr) = self.transfer_snap {
                                            let tr_r = D2D_RECT_F {
                                                left: body_r.left,
                                                top: y,
                                                right: body_r.right,
                                                bottom: (y + 38.0).min(body_r.bottom),
                                            };
                                            draw_flat_transfer_strip(
                                                surface,
                                                tr_r,
                                                tr,
                                                self.transfer_progress_s.value,
                                                lang,
                                                &tokens,
                                                fg_primary,
                                                fg_secondary,
                                                accent,
                                                rtl,
                                                ts,
                                            );
                                            y = tr_r.bottom + 8.0;
                                        }
                                    }
                                    if let Some(ref t) = timer_live {
                                        let lbl = lang.t(t.label_key());
                                        let tr = D2D_RECT_F {
                                            left: body_r.left,
                                            top: y,
                                            right: body_r.right,
                                            bottom: (y + 22.0).min(body_r.bottom),
                                        };
                                        surface.draw_tabular_line(
                                            &format!("{lbl} · {}", fmt_mmss(t.display_secs)),
                                            (glass_core::T_BODY * ts).min(15.0),
                                            FontWeight::SemiBold,
                                            TextAlign::Center,
                                            rtl,
                                            tr,
                                            if t.finished { tokens.danger } else { accent },
                                        );
                                        y = tr.bottom + 6.0;
                                    } else if let Some(bt) =
                                        self.bt_devices.iter().find(|d| d.connected)
                                    {
                                        let bt_r = D2D_RECT_F {
                                            left: body_r.left,
                                            top: y,
                                            right: body_r.right,
                                            bottom: (y + 20.0).min(body_r.bottom),
                                        };
                                        let many = connected_chips(&self.bt_devices);
                                        if many.len() > 1 {
                                            draw_device_chips(
                                                surface,
                                                bt_r,
                                                &many,
                                                &tokens,
                                                fg_secondary,
                                                ts,
                                                rtl,
                                            );
                                        } else {
                                            let gx = if rtl {
                                                bt_r.right - 10.0
                                            } else {
                                                bt_r.left + 10.0
                                            };
                                            let _ = draw_device_glyph(
                                                surface,
                                                gx,
                                                (bt_r.top + bt_r.bottom) * 0.5,
                                                13.0,
                                                accent,
                                                bt.glyph,
                                            );
                                            let summary = match bt.battery_pct {
                                                Some(p) => format!("{} · {p}%", bt.name),
                                                None => bt.name.clone(),
                                            };
                                            surface.draw_tabular_line(
                                                &summary,
                                                (glass_core::T_CAPTION * ts).min(12.5),
                                                FontWeight::Medium,
                                                TextAlign::Leading,
                                                rtl,
                                                D2D_RECT_F {
                                                    left: if rtl {
                                                        bt_r.left
                                                    } else {
                                                        bt_r.left + 22.0
                                                    },
                                                    right: if rtl {
                                                        bt_r.right - 22.0
                                                    } else {
                                                        bt_r.right
                                                    },
                                                    ..bt_r
                                                },
                                                fg_secondary,
                                            );
                                        }
                                        y = bt_r.bottom + 6.0;
                                    }
                                }

                                let p_top = y.max((body_r.bottom - 46.0).max(body_r.top));
                                let p_bot = (p_top + 44.0).min(body_r.bottom);
                                if p_bot > p_top + 22.0 {
                                    let gap = 8.0;
                                    let pw =
                                        ((body_r.right - body_r.left) - gap * 3.0).max(40.0) / 4.0;
                                    let mut actions = [
                                        (lang.t("common.search"), HitAction::OpenSpotlight),
                                        (
                                            lang.t("mod.control_center"),
                                            HitAction::OpenControlCenter,
                                        ),
                                        (lang.t("island.quick_widgets"), HitAction::OpenWidgets),
                                        (lang.t("common.settings"), HitAction::OpenSettings),
                                    ];
                                    if rtl {
                                        actions.reverse();
                                    }
                                    let pr = 14.0_f32;
                                    for (i, (label, act)) in actions.iter().enumerate() {
                                        let hov = self.hover_action == Some(*act);
                                        let light = self.light(*act);
                                        let base_l = body_r.left + i as f32 * (pw + gap);
                                        let hit_r = D2D_RECT_F {
                                            left: base_l,
                                            top: p_top,
                                            right: base_l + pw,
                                            bottom: p_bot,
                                        };
                                        let cx_b = (hit_r.left + hit_r.right) * 0.5;
                                        let cy_b = (hit_r.top + hit_r.bottom) * 0.5;
                                        let br = light.draw_fill(
                                            surface,
                                            hit_r,
                                            pr,
                                            glass_idle,
                                            glass_hover,
                                            &tokens,
                                            1.0,
                                        );
                                        glass_gfx::draw_frost_edge(surface, br, pr, &tokens, 1.0);
                                        light.draw_glint(surface, br, pr, &tokens, 1.0);
                                        let ic_c = if hov {
                                            fg_primary
                                        } else {
                                            color_with_alpha(fg_primary, 0.85)
                                        };
                                        draw_quick_glyph_standalone(
                                            surface,
                                            *act,
                                            cx_b,
                                            cy_b - 7.0,
                                            13.5,
                                            ic_c,
                                        );
                                        draw_txt(
                                            surface,
                                            label,
                                            (glass_core::T_CAPTION * ts).min(12.5),
                                            if hov {
                                                FontWeight::Medium
                                            } else {
                                                FontWeight::Regular
                                            },
                                            TextAlign::Center,
                                            rtl,
                                            D2D_RECT_F {
                                                left: br.left + 3.0,
                                                top: cy_b + 2.5,
                                                right: br.right - 3.0,
                                                bottom: br.bottom - 2.0,
                                            },
                                            color_with_alpha(fg_primary, 0.84),
                                        );
                                        self.hit_rects.push((hit_r, *act));
                                    }
                                }
                            }
                            IslandTab::Shelf => {
                                let has_tr =
                                    self.island_cfg.show_transfers && self.transfer_snap.is_some();
                                let tr_reserve = if has_tr { 48.0 } else { 0.0 };
                                let drop_h = 36.0;
                                let work_bot =
                                    (body_r.bottom - tr_reserve).max(body_r.top + drop_h);
                                let mut y = body_r.top;
                                let row_h = 38.0;
                                let gap = 6.0;
                                let avail_rows = (work_bot - drop_h - gap - y).max(0.0);
                                let max_rows = if self.shelf_items.is_empty() {
                                    0
                                } else {
                                    (((avail_rows + gap) / (row_h + gap)).floor() as usize)
                                        .clamp(1, 3)
                                };
                                for (idx, item) in
                                    self.shelf_items.iter().take(max_rows).enumerate()
                                {
                                    let ry = y + idx as f32 * (row_h + gap);
                                    let rr_box = D2D_RECT_F {
                                        left: body_r.left,
                                        top: ry,
                                        right: body_r.right,
                                        bottom: ry + row_h,
                                    };
                                    let item_act = HitAction::ShelfItem(idx);
                                    let copy_act = HitAction::ShelfCopyItem(idx);
                                    let rm_act = HitAction::ShelfRemove(idx);
                                    let row_light = self.light(item_act);
                                    let row_r = row_light.draw_fill(
                                        surface,
                                        rr_box,
                                        12.0,
                                        glass_idle,
                                        glass_hover,
                                        &tokens,
                                        1.0,
                                    );
                                    let rr = D2D1_ROUNDED_RECT {
                                        rect: row_r,
                                        radiusX: 12.0,
                                        radiusY: 12.0,
                                    };
                                    let bcol = if tokens.dark {
                                        D2D1_COLOR_F {
                                            r: 1.0,
                                            g: 1.0,
                                            b: 1.0,
                                            a: 0.10,
                                        }
                                    } else {
                                        D2D1_COLOR_F {
                                            r: 12.0 / 255.0,
                                            g: 14.0 / 255.0,
                                            b: 18.0 / 255.0,
                                            a: 0.10,
                                        }
                                    };
                                    if let Ok(rb) = surface.get_or_create_brush(bcol) {
                                        ctx.DrawRoundedRectangle(&rr, &rb, 1.0, None);
                                    }
                                    row_light.draw_glint(surface, rr.rect, 12.0, &tokens, 1.0);
                                    let cy_row = ry + row_h * 0.5;
                                    let badge_r = if rtl {
                                        D2D_RECT_F {
                                            left: rr_box.right - 34.0,
                                            top: cy_row - 12.0,
                                            right: rr_box.right - 10.0,
                                            bottom: cy_row + 12.0,
                                        }
                                    } else {
                                        D2D_RECT_F {
                                            left: rr_box.left + 10.0,
                                            top: cy_row - 12.0,
                                            right: rr_box.left + 34.0,
                                            bottom: cy_row + 12.0,
                                        }
                                    };
                                    if let Some(bmp) = self.shelf_icons.get(&item.path) {
                                        let ic_r = D2D_RECT_F {
                                            left: badge_r.left + 3.0,
                                            top: badge_r.top + 3.0,
                                            right: badge_r.right - 3.0,
                                            bottom: badge_r.bottom - 3.0,
                                        };
                                        ctx.DrawBitmap(
                                            &bmp.bitmap,
                                            Some(&ic_r),
                                            1.0,
                                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                            None,
                                            None,
                                        );
                                        glass_gfx::draw_frost_edge(
                                            surface, rr.rect, rr.radiusX, &tokens, 1.0,
                                        );
                                    } else {
                                        crate::notch_island::draw_shelf_file_badge(
                                            surface,
                                            badge_r,
                                            &item.name,
                                            item.is_dir,
                                            &tokens,
                                            fg_primary,
                                        );
                                    }
                                    let rm_r = if rtl {
                                        D2D_RECT_F {
                                            left: rr_box.left + 8.0,
                                            top: cy_row - 10.0,
                                            right: rr_box.left + 28.0,
                                            bottom: cy_row + 10.0,
                                        }
                                    } else {
                                        D2D_RECT_F {
                                            left: rr_box.right - 28.0,
                                            top: cy_row - 10.0,
                                            right: rr_box.right - 8.0,
                                            bottom: cy_row + 10.0,
                                        }
                                    };
                                    let copy_lbl = lang.t("island.shelf_copy");
                                    let copy_w = surface
                                        .create_font_ex(
                                            (glass_core::T_CAPTION * ts).min(11.2),
                                            FontWeight::Medium,
                                            TextAlign::Center,
                                            false,
                                        )
                                        .ok()
                                        .map(|f| {
                                            (surface.measure_text_width(copy_lbl, &f) + 16.0)
                                                .clamp(40.0, 68.0)
                                        })
                                        .unwrap_or(44.0);
                                    let copy_r = if rtl {
                                        D2D_RECT_F {
                                            left: rm_r.right + 6.0,
                                            top: cy_row - 10.0,
                                            right: rm_r.right + 6.0 + copy_w,
                                            bottom: cy_row + 10.0,
                                        }
                                    } else {
                                        D2D_RECT_F {
                                            left: rm_r.left - 6.0 - copy_w,
                                            top: cy_row - 10.0,
                                            right: rm_r.left - 6.0,
                                            bottom: cy_row + 10.0,
                                        }
                                    };
                                    let (tx_l, tx_r) = if rtl {
                                        (copy_r.right + 8.0, badge_r.left - 8.0)
                                    } else {
                                        (badge_r.right + 8.0, copy_r.left - 8.0)
                                    };
                                    let sz_str = if !item.is_dir && item.size_bytes > 0 {
                                        format!(" · {}", format_transfer_bytes(item.size_bytes))
                                    } else {
                                        String::new()
                                    };
                                    if !sz_str.is_empty() && tx_r - tx_l > 96.0 {
                                        let sz_w = surface
                                            .create_font_ex(
                                                (glass_core::T_CAPTION * ts).min(11.8),
                                                FontWeight::Regular,
                                                TextAlign::Trailing,
                                                false,
                                            )
                                            .ok()
                                            .map(|f| {
                                                (surface.measure_text_width(&sz_str, &f) + 6.0)
                                                    .clamp(44.0, 82.0)
                                            })
                                            .unwrap_or(56.0);
                                        let (nl, nr, sl, sr) = if rtl {
                                            (tx_l + sz_w, tx_r, tx_l, tx_l + sz_w)
                                        } else {
                                            (tx_l, tx_r - sz_w, tx_r - sz_w, tx_r)
                                        };
                                        draw_txt(
                                            surface,
                                            &item.name,
                                            (glass_core::T_SECONDARY * ts).min(13.5),
                                            FontWeight::Medium,
                                            TextAlign::Leading,
                                            rtl,
                                            D2D_RECT_F {
                                                left: nl,
                                                top: ry,
                                                right: nr.max(nl + 20.0),
                                                bottom: ry + row_h,
                                            },
                                            fg_primary,
                                        );
                                        surface.draw_tabular_line(
                                            &sz_str,
                                            (glass_core::T_CAPTION * ts).min(12.5),
                                            FontWeight::Regular,
                                            if rtl {
                                                TextAlign::Leading
                                            } else {
                                                TextAlign::Trailing
                                            },
                                            false,
                                            D2D_RECT_F {
                                                left: sl,
                                                top: ry,
                                                right: sr,
                                                bottom: ry + row_h,
                                            },
                                            fg_secondary,
                                        );
                                    } else {
                                        draw_txt(
                                            surface,
                                            &item.name,
                                            (glass_core::T_SECONDARY * ts).min(13.5),
                                            FontWeight::Medium,
                                            TextAlign::Leading,
                                            rtl,
                                            D2D_RECT_F {
                                                left: tx_l,
                                                top: ry,
                                                right: tx_r.max(tx_l + 20.0),
                                                bottom: ry + row_h,
                                            },
                                            fg_primary,
                                        );
                                    }
                                    let copy_light = self.light(copy_act);
                                    let cbg = if tokens.dark {
                                        D2D1_COLOR_F {
                                            r: 1.0,
                                            g: 1.0,
                                            b: 1.0,
                                            a: 0.10,
                                        }
                                    } else {
                                        D2D1_COLOR_F {
                                            r: 12.0 / 255.0,
                                            g: 14.0 / 255.0,
                                            b: 18.0 / 255.0,
                                            a: 0.08,
                                        }
                                    };
                                    let drawn = copy_light.draw_fill(
                                        surface,
                                        copy_r,
                                        tokens.radii.control,
                                        cbg,
                                        glass_hover,
                                        &tokens,
                                        1.0,
                                    );
                                    copy_light.draw_glint(
                                        surface,
                                        drawn,
                                        tokens.radii.control,
                                        &tokens,
                                        1.0,
                                    );
                                    draw_txt(
                                        surface,
                                        copy_lbl,
                                        (glass_core::T_CAPTION * ts).min(12.5),
                                        FontWeight::Medium,
                                        TextAlign::Center,
                                        rtl,
                                        copy_r,
                                        fg_primary,
                                    );
                                    let rm_light = self.light(rm_act);
                                    let rbg = if tokens.dark {
                                        D2D1_COLOR_F {
                                            r: 1.0,
                                            g: 1.0,
                                            b: 1.0,
                                            a: 0.08,
                                        }
                                    } else {
                                        D2D1_COLOR_F {
                                            r: 12.0 / 255.0,
                                            g: 14.0 / 255.0,
                                            b: 18.0 / 255.0,
                                            a: 0.07,
                                        }
                                    };
                                    let drawn = rm_light.draw_fill(
                                        surface,
                                        rm_r,
                                        (rm_r.bottom - rm_r.top) * 0.5,
                                        rbg,
                                        color_with_alpha(tokens.danger, 0.22),
                                        &tokens,
                                        1.0,
                                    );
                                    rm_light.draw_glint(
                                        surface,
                                        drawn,
                                        (rm_r.bottom - rm_r.top) * 0.5,
                                        &tokens,
                                        1.0,
                                    );
                                    let _ = draw_vec_close_x(
                                        surface,
                                        (rm_r.left + rm_r.right) * 0.5,
                                        cy_row,
                                        9.5,
                                        if self.hover_action == Some(rm_act) {
                                            tokens.danger
                                        } else {
                                            fg_secondary
                                        },
                                    );
                                    self.hit_rects.push((rr_box, item_act));
                                    self.hit_rects.push((copy_r, copy_act));
                                    self.hit_rects.push((rm_r, rm_act));
                                }
                                if max_rows > 0 {
                                    y += max_rows as f32 * (row_h + gap);
                                }
                                let drop_r = D2D_RECT_F {
                                    left: body_r.left,
                                    top: y,
                                    right: body_r.right,
                                    bottom: (if max_rows == 0 {
                                        (work_bot - 6.0).max(y + drop_h)
                                    } else {
                                        y + drop_h
                                    })
                                    .min(work_bot),
                                };
                                if drop_r.bottom > drop_r.top + 18.0 {
                                    draw_dashed_drop_zone(
                                        surface,
                                        drop_r,
                                        lang.t("island.shelf_drop_hint"),
                                        self.drag_hover,
                                        &tokens,
                                        fg_secondary,
                                        accent,
                                        rtl,
                                        ts,
                                    );
                                }
                                if has_tr {
                                    if let Some(ref tr) = self.transfer_snap {
                                        let div_y = work_bot + 4.0;
                                        draw_inset_row_divider(
                                            surface,
                                            body_r.left,
                                            body_r.right,
                                            div_y,
                                            &tokens,
                                            1.0,
                                        );
                                        draw_flat_transfer_strip(
                                            surface,
                                            D2D_RECT_F {
                                                left: body_r.left,
                                                top: div_y + 4.0,
                                                right: body_r.right,
                                                bottom: body_r.bottom,
                                            },
                                            tr,
                                            self.transfer_progress_s.value,
                                            lang,
                                            &tokens,
                                            fg_primary,
                                            fg_secondary,
                                            accent,
                                            rtl,
                                            ts,
                                        );
                                    }
                                }
                            }
                            IslandTab::Notifications => {
                                let (fade, pressed, hovered) =
                                    (&self.hover_fade, self.pressed_action, self.hover_action);
                                let light = |hit| {
                                    let act = HitAction::Inbox(hit);
                                    ControlLight {
                                        hover: fade.level(act),
                                        pressed: pressed == Some(act) && hovered == Some(act),
                                    }
                                };
                                let style = InboxStyle {
                                    tokens: &tokens,
                                    lang,
                                    fg: fg_primary,
                                    fg_secondary,
                                    card: glass_idle,
                                    card_hover: glass_hover,
                                    light: &light,
                                };
                                for (r, hit) in self.inbox.draw(surface, body_r, &style) {
                                    self.hit_rects.push((r, HitAction::Inbox(hit)));
                                }
                            }
                            IslandTab::Mixer => {
                                let (fade, pressed, hovered) =
                                    (&self.hover_fade, self.pressed_action, self.hover_action);
                                let light = |hit| {
                                    let act = HitAction::Mixer(hit);
                                    ControlLight {
                                        hover: fade.level(act),
                                        pressed: pressed == Some(act) && hovered == Some(act),
                                    }
                                };
                                let style = MixerStyle {
                                    tokens: &tokens,
                                    lang,
                                    fg: fg_primary,
                                    fg_secondary,
                                    card: glass_idle,
                                    card_hover: glass_hover,
                                    light: &light,
                                };
                                for (r, hit) in self.mixer.draw(surface, body_r, &style) {
                                    self.hit_rects.push((r, HitAction::Mixer(hit)));
                                }
                            }
                            IslandTab::Devices => {
                                let row_h = 44.0;
                                let draw_row_badge =
                                    |cx_b: f32, cy_b: f32, tint_fill: Option<D2D1_COLOR_F>| {
                                        let bg = tint_fill.unwrap_or(if tokens.dark {
                                            D2D1_COLOR_F {
                                                r: 1.0,
                                                g: 1.0,
                                                b: 1.0,
                                                a: 0.08,
                                            }
                                        } else {
                                            D2D1_COLOR_F {
                                                r: 12.0 / 255.0,
                                                g: 14.0 / 255.0,
                                                b: 18.0 / 255.0,
                                                a: 0.07,
                                            }
                                        });
                                        let rim = if tokens.dark {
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
                                                a: 0.11,
                                            }
                                        };
                                        if let Ok(bb) = surface.get_or_create_brush(bg) {
                                            ctx.FillEllipse(
                                                &D2D1_ELLIPSE {
                                                    point: D2D_POINT_2F { x: cx_b, y: cy_b },
                                                    radiusX: 12.0,
                                                    radiusY: 12.0,
                                                },
                                                &bb,
                                            );
                                        }
                                        if let Ok(rb) = surface.get_or_create_brush(rim) {
                                            ctx.DrawEllipse(
                                                &D2D1_ELLIPSE {
                                                    point: D2D_POINT_2F { x: cx_b, y: cy_b },
                                                    radiusX: 12.0,
                                                    radiusY: 12.0,
                                                },
                                                &rb,
                                                1.0,
                                                None,
                                            );
                                        }
                                    };
                                let mut y = body_r.top;
                                let ix = if rtl {
                                    body_r.right - 12.0
                                } else {
                                    body_r.left + 12.0
                                };
                                let (tl, tr) = if rtl {
                                    (body_r.left + 64.0, body_r.right - 34.0)
                                } else {
                                    (body_r.left + 34.0, body_r.right - 64.0)
                                };
                                draw_inset_row_divider(
                                    surface,
                                    body_r.left,
                                    body_r.right,
                                    y,
                                    &tokens,
                                    1.0,
                                );
                                let r1 = D2D_RECT_F {
                                    left: body_r.left,
                                    top: y,
                                    right: body_r.right,
                                    bottom: (y + row_h).min(body_r.bottom),
                                };
                                let cy1 = (r1.top + r1.bottom) * 0.5;
                                let bt_opt = self.bt_devices.iter().find(|d| d.connected);
                                draw_row_badge(ix, cy1, None);
                                let _ = draw_device_glyph(
                                    surface,
                                    ix,
                                    cy1,
                                    12.5,
                                    if bt_opt.map(|b| b.connected).unwrap_or(false) {
                                        fg_primary
                                    } else {
                                        fg_secondary
                                    },
                                    glass_core::DeviceGlyph::Other,
                                );
                                let (bt_txt, bt_pct, bt_col) = if let Some(bt) = bt_opt {
                                    let status = if bt.connected {
                                        lang.t("island.bt_connected")
                                    } else {
                                        lang.t("island.bt_disconnected")
                                    };
                                    let c_p = if bt.battery_pct.unwrap_or(100) <= 20 {
                                        tokens.danger
                                    } else if bt.connected {
                                        tokens.success
                                    } else {
                                        fg_secondary
                                    };
                                    match bt.pods.filter(|_| bt.connected) {
                                        Some(p) => (
                                            format!(
                                                "{} · {}",
                                                bt.name,
                                                p.summary(lang.t("bt.case"))
                                            ),
                                            None,
                                            c_p,
                                        ),
                                        None => {
                                            (format!("{} · {status}", bt.name), bt.battery_pct, c_p)
                                        }
                                    }
                                } else {
                                    (lang.t("island.bt_none").to_string(), None, fg_secondary)
                                };
                                let many = connected_chips(&self.bt_devices);
                                if many.len() > 1 {
                                    let chips = D2D_RECT_F {
                                        left: if rtl { r1.left } else { tl },
                                        right: if rtl { tr } else { r1.right },
                                        ..r1
                                    };
                                    draw_device_chips(
                                        surface, chips, &many, &tokens, fg_primary, ts, rtl,
                                    );
                                } else {
                                    draw_txt(
                                        surface,
                                        &bt_txt,
                                        (glass_core::T_SECONDARY * ts).min(13.5),
                                        FontWeight::Medium,
                                        TextAlign::Leading,
                                        rtl,
                                        D2D_RECT_F {
                                            left: tl,
                                            right: tr,
                                            ..r1
                                        },
                                        fg_primary,
                                    );
                                    if let Some(p) = bt_pct {
                                        surface.draw_tabular_line(
                                            &format!("{p}%"),
                                            (glass_core::T_SECONDARY * ts).min(13.5),
                                            FontWeight::SemiBold,
                                            if rtl {
                                                TextAlign::Leading
                                            } else {
                                                TextAlign::Trailing
                                            },
                                            false,
                                            D2D_RECT_F {
                                                left: if rtl { r1.left } else { tr + 4.0 },
                                                right: if rtl { tl - 4.0 } else { r1.right },
                                                ..r1
                                            },
                                            bt_col,
                                        );
                                    }
                                }
                                y = r1.bottom;
                                draw_inset_row_divider(
                                    surface,
                                    body_r.left,
                                    body_r.right,
                                    y,
                                    &tokens,
                                    1.0,
                                );
                                let r2 = D2D_RECT_F {
                                    left: body_r.left,
                                    top: y,
                                    right: body_r.right,
                                    bottom: (y + row_h).min(body_r.bottom),
                                };
                                let cy2 = (r2.top + r2.bottom) * 0.5;
                                if let Some(ref t) = timer_live {
                                    let tint = if t.finished {
                                        Some(color_with_alpha(tokens.danger, 0.22))
                                    } else {
                                        Some(color_with_alpha(tokens.warning, 0.18))
                                    };
                                    draw_row_badge(ix, cy2, tint);
                                    let _ = draw_vec_timer(
                                        surface,
                                        ix,
                                        cy2,
                                        12.5,
                                        if t.finished {
                                            tokens.danger
                                        } else {
                                            tokens.warning
                                        },
                                    );
                                    let lbl = lang.t(t.label_key());
                                    surface.draw_tabular_line(
                                        &format!("{lbl} · {}", fmt_mmss(t.display_secs)),
                                        (glass_core::T_SECONDARY * ts).min(13.5),
                                        FontWeight::Medium,
                                        TextAlign::Leading,
                                        rtl,
                                        D2D_RECT_F {
                                            left: if rtl { r2.left + 64.0 } else { tl },
                                            right: if rtl {
                                                tr
                                            } else {
                                                (r2.right - 64.0).max(tl + 20.0)
                                            },
                                            ..r2
                                        },
                                        fg_primary,
                                    );
                                    let btn_sz = 24.0;
                                    let btn_gap = 6.0;
                                    let by = cy2 - btn_sz * 0.5;
                                    let (toggle_r, reset_r) = if rtl {
                                        (
                                            D2D_RECT_F {
                                                left: r2.left + btn_sz + btn_gap,
                                                top: by,
                                                right: r2.left + btn_sz * 2.0 + btn_gap,
                                                bottom: by + btn_sz,
                                            },
                                            D2D_RECT_F {
                                                left: r2.left,
                                                top: by,
                                                right: r2.left + btn_sz,
                                                bottom: by + btn_sz,
                                            },
                                        )
                                    } else {
                                        (
                                            D2D_RECT_F {
                                                left: r2.right - btn_sz * 2.0 - btn_gap,
                                                top: by,
                                                right: r2.right - btn_sz - btn_gap,
                                                bottom: by + btn_sz,
                                            },
                                            D2D_RECT_F {
                                                left: r2.right - btn_sz,
                                                top: by,
                                                right: r2.right,
                                                bottom: by + btn_sz,
                                            },
                                        )
                                    };
                                    for (br, act) in [
                                        (toggle_r, HitAction::TimerTogglePause),
                                        (reset_r, HitAction::TimerReset),
                                    ] {
                                        let light = self.light(act);
                                        let drawn = light.draw_fill(
                                            surface,
                                            br,
                                            btn_sz * 0.5,
                                            glass_idle,
                                            glass_hover,
                                            &tokens,
                                            1.0,
                                        );
                                        glass_gfx::draw_frost_edge(
                                            surface,
                                            drawn,
                                            (drawn.bottom - drawn.top) * 0.5,
                                            &tokens,
                                            1.0,
                                        );
                                        light.draw_glint(
                                            surface,
                                            drawn,
                                            btn_sz * 0.5,
                                            &tokens,
                                            1.0,
                                        );
                                        let ic = if self.hover_action == Some(act) {
                                            fg_primary
                                        } else {
                                            fg_secondary
                                        };
                                        let cx_b = (br.left + br.right) * 0.5;
                                        if act == HitAction::TimerTogglePause {
                                            if t.running {
                                                let _ = draw_vec_media_pause(
                                                    surface, cx_b, cy2, 9.5, ic,
                                                );
                                            } else {
                                                let _ = draw_vec_media_play(
                                                    surface,
                                                    cx_b + 0.6,
                                                    cy2,
                                                    9.5,
                                                    ic,
                                                );
                                            }
                                        } else {
                                            let _ =
                                                draw_vec_reset_ccw(surface, cx_b, cy2, 10.5, ic);
                                        }
                                        self.hit_rects.push((br, act));
                                    }
                                } else {
                                    let pct = self.battery_pct.unwrap_or(100);
                                    let col = if pct <= 20 {
                                        tokens.danger
                                    } else {
                                        tokens.success
                                    };
                                    draw_row_badge(ix, cy2, None);
                                    let _ = draw_vec_battery_glyph(surface, ix, cy2, 12.5, col);
                                    draw_txt(
                                        surface,
                                        lang.t("island.on_battery"),
                                        (glass_core::T_SECONDARY * ts).min(13.5),
                                        FontWeight::Medium,
                                        TextAlign::Leading,
                                        rtl,
                                        D2D_RECT_F {
                                            left: tl,
                                            right: tr,
                                            ..r2
                                        },
                                        fg_primary,
                                    );
                                    surface.draw_tabular_line(
                                        &format!("{pct}%"),
                                        (glass_core::T_SECONDARY * ts).min(13.5),
                                        FontWeight::SemiBold,
                                        if rtl {
                                            TextAlign::Leading
                                        } else {
                                            TextAlign::Trailing
                                        },
                                        false,
                                        D2D_RECT_F {
                                            left: if rtl { r2.left } else { tr + 4.0 },
                                            right: if rtl { tl - 4.0 } else { r2.right },
                                            ..r2
                                        },
                                        col,
                                    );
                                }
                                y = r2.bottom;
                                draw_inset_row_divider(
                                    surface,
                                    body_r.left,
                                    body_r.right,
                                    y,
                                    &tokens,
                                    1.0,
                                );
                                let r3 = D2D_RECT_F {
                                    left: body_r.left,
                                    top: y,
                                    right: body_r.right,
                                    bottom: (y + row_h).min(body_r.bottom),
                                };
                                let cy3 = (r3.top + r3.bottom) * 0.5;
                                draw_row_badge(
                                    ix,
                                    cy3,
                                    if mic_muted {
                                        Some(color_with_alpha(tokens.danger, 0.22))
                                    } else {
                                        None
                                    },
                                );
                                if mic_muted {
                                    let _ = draw_vec_mic_off(surface, ix, cy3, 12.5, tokens.danger);
                                } else {
                                    let _ = draw_vec_mic(surface, ix, cy3, 12.5, fg_primary, false);
                                }
                                let mic_lbl = format!(
                                    "{} · {}",
                                    lang.t("tb.microphone_label"),
                                    if mic_muted {
                                        lang.t("island.mic_muted")
                                    } else {
                                        lang.t("island.mic_live")
                                    }
                                );
                                let pill_lbl = lang.t(mic_action_button_label_key(mic_muted));
                                let pill_w = surface
                                    .create_font_ex(
                                        (glass_core::T_CAPTION * ts).min(11.4),
                                        FontWeight::Medium,
                                        TextAlign::Center,
                                        false,
                                    )
                                    .ok()
                                    .map(|f| {
                                        (surface.measure_text_width(pill_lbl, &f) + 20.0)
                                            .clamp(52.0, 92.0)
                                    })
                                    .unwrap_or(62.0);
                                let mic_pill_r = if rtl {
                                    D2D_RECT_F {
                                        left: r3.left,
                                        top: cy3 - 11.0,
                                        right: r3.left + pill_w,
                                        bottom: cy3 + 11.0,
                                    }
                                } else {
                                    D2D_RECT_F {
                                        left: r3.right - pill_w,
                                        top: cy3 - 11.0,
                                        right: r3.right,
                                        bottom: cy3 + 11.0,
                                    }
                                };
                                let (mtl, mtr) = if rtl {
                                    (mic_pill_r.right + 8.0, r3.right - 34.0)
                                } else {
                                    (r3.left + 34.0, mic_pill_r.left - 8.0)
                                };
                                draw_txt(
                                    surface,
                                    &mic_lbl,
                                    (glass_core::T_SECONDARY * ts).min(13.5),
                                    FontWeight::Medium,
                                    TextAlign::Leading,
                                    rtl,
                                    D2D_RECT_F {
                                        left: mtl,
                                        right: mtr,
                                        ..r3
                                    },
                                    if mic_muted { tokens.danger } else { fg_primary },
                                );
                                let mic_light = self.light(HitAction::ToggleMicMute);
                                let (mic_idle, mic_lit) = if mic_muted {
                                    let danger = color_with_alpha(tokens.danger, 0.25);
                                    (danger, danger)
                                } else {
                                    (glass_idle, glass_hover)
                                };
                                let mic_drawn = mic_light.draw_fill(
                                    surface, mic_pill_r, 11.0, mic_idle, mic_lit, &tokens, 1.0,
                                );
                                let mb = if mic_muted {
                                    color_with_alpha(tokens.danger, 0.45)
                                } else if tokens.dark {
                                    D2D1_COLOR_F {
                                        r: 1.0,
                                        g: 1.0,
                                        b: 1.0,
                                        a: 0.14,
                                    }
                                } else {
                                    D2D1_COLOR_F {
                                        r: 12.0 / 255.0,
                                        g: 14.0 / 255.0,
                                        b: 18.0 / 255.0,
                                        a: 0.12,
                                    }
                                };
                                if let Ok(rb) = surface.get_or_create_brush(mb) {
                                    let shape = D2D1_ROUNDED_RECT {
                                        rect: mic_drawn,
                                        radiusX: 11.0,
                                        radiusY: 11.0,
                                    };
                                    ctx.DrawRoundedRectangle(&shape, &rb, 1.0, None);
                                }
                                mic_light.draw_glint(surface, mic_drawn, 11.0, &tokens, 1.0);
                                draw_txt(
                                    surface,
                                    pill_lbl,
                                    (glass_core::T_CAPTION * ts).min(12.5),
                                    FontWeight::Medium,
                                    TextAlign::Center,
                                    rtl,
                                    mic_pill_r,
                                    if mic_muted { tokens.danger } else { fg_primary },
                                );
                                self.hit_rects.push((mic_pill_r, HitAction::ToggleMicMute));
                                y = r3.bottom;
                                if self.island_cfg.show_transfers {
                                    if let Some(ref tr) = self.transfer_snap {
                                        if body_r.bottom > y + 26.0 {
                                            draw_inset_row_divider(
                                                surface,
                                                body_r.left,
                                                body_r.right,
                                                y,
                                                &tokens,
                                                1.0,
                                            );
                                            draw_flat_transfer_strip(
                                                surface,
                                                D2D_RECT_F {
                                                    left: body_r.left,
                                                    top: y + 4.0,
                                                    right: body_r.right,
                                                    bottom: body_r.bottom,
                                                },
                                                tr,
                                                self.transfer_progress_s.value,
                                                lang,
                                                &tokens,
                                                fg_primary,
                                                fg_secondary,
                                                accent,
                                                rtl,
                                                ts,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Err(e) = frame.finish_immediate(surface) {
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
        let _layer = LayerMaskGuard::push(&surface.d2d_ctx, r, Some(geo), 1.0);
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

#[allow(clippy::too_many_arguments)]
unsafe fn draw_compact_transport(
    surface: &GfxSurface,
    hit_rects: &mut Vec<(D2D_RECT_F, HitAction)>,
    lights: [ControlLight; 3],
    start_x: f32,
    cy: f32,
    is_playing: bool,
    prev_enabled: bool,
    play_pause_enabled: bool,
    next_enabled: bool,
    fg_primary: D2D1_COLOR_F,
    glass_hover: D2D1_COLOR_F,
    tokens: &DesignTokens,
) {
    let items = [
        (HitAction::Prev, start_x + 12.0, prev_enabled),
        (HitAction::PlayPause, start_x + 40.0, play_pause_enabled),
        (HitAction::Next, start_x + 68.0, next_enabled),
    ];
    for ((act, cx, enabled), light) in items.into_iter().zip(lights) {
        let br = D2D_RECT_F {
            left: cx - 12.0,
            top: cy - 12.0,
            right: cx + 12.0,
            bottom: cy + 12.0,
        };
        if enabled {
            let idle = color_with_alpha(glass_hover, 0.0);
            let drawn = light.draw_fill(surface, br, 12.0, idle, glass_hover, tokens, 1.0);
            light.draw_glint(surface, drawn, 12.0, tokens, 1.0);
        }
        let fg = if enabled {
            fg_primary
        } else {
            color_with_alpha(fg_primary, 0.34)
        };
        match act {
            HitAction::Prev => {
                let _ = draw_vec_media_prev(surface, cx, cy, 10.5, fg);
            }
            HitAction::PlayPause => {
                if is_playing {
                    let _ = draw_vec_media_pause(surface, cx, cy, 10.5, fg);
                } else {
                    let _ = draw_vec_media_play(surface, cx, cy, 10.5, fg);
                }
            }
            HitAction::Next => {
                let _ = draw_vec_media_next(surface, cx, cy, 10.5, fg);
            }
            _ => {}
        }
        if enabled {
            hit_rects.push((br, act));
        }
    }
}

fn fmt_mmss(secs: u32) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}

unsafe fn draw_quick_glyph_standalone(
    surface: &GfxSurface,
    act: HitAction,
    cx: f32,
    cy: f32,
    sz: f32,
    color: D2D1_COLOR_F,
) {
    match act {
        HitAction::OpenSpotlight => {
            let _ = draw_vec_search(surface, cx, cy, sz, color);
        }
        HitAction::OpenControlCenter => {
            let _ = draw_vec_control_center(surface, cx, cy, sz, color);
        }
        HitAction::OpenWidgets => {
            let _ = draw_vec_widgets_grid(surface, cx, cy, sz, color);
        }
        HitAction::OpenSettings => {
            let _ = draw_vec_gear(surface, cx, cy, sz, color);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_txt(
    surface: &GfxSurface,
    text: &str,
    size: f32,
    weight: FontWeight,
    align: TextAlign,
    rtl: bool,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    if let (Ok(fmt), Ok(b)) = (
        surface.create_font_ex(size, weight, align, rtl),
        surface.get_or_create_brush(color),
    ) {
        let w: Vec<u16> = text.encode_utf16().collect();
        surface.d2d_ctx.DrawText(
            &w,
            &fmt,
            &rect,
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

fn open_context_menu(anchor_x: i32, anchor_y: i32) {
    let menu_meta = ISLAND_STATE.with(|c| {
        let g = c.try_borrow().ok()?;
        let st = g.as_ref()?;
        Some((
            st.config.theme.clone(),
            glass_win_shell::detect_os_lang(&st.config.general.language),
            st.island_cfg.mode,
            st.config.topbar.enabled,
            st.is_bottom(),
        ))
    });
    let Some((theme, lang, mode, topbar_enabled, is_bottom)) = menu_meta else {
        return;
    };
    let move_lbl = if mode == GlassIslandMode::StandaloneBottom {
        lang.t("island.mode_standalone_top").to_string()
    } else {
        lang.t("island.mode_standalone_bottom").to_string()
    };
    let toggle_tb_lbl = if topbar_enabled {
        lang.t("tb_cfg.disable_topbar").to_string()
    } else {
        lang.t("tb_cfg.enable_topbar").to_string()
    };
    let entries = vec![
        PopoverEntry::Item {
            id: CTX_SETTINGS,
            label: lang.t("island.sec_title").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: CTX_TOGGLE_EDGE,
            label: move_lbl,
            danger: false,
        },
        PopoverEntry::Item {
            id: CTX_ATTACH_TOPBAR,
            label: lang.t("island.mode_notch").into(),
            danger: false,
        },
        PopoverEntry::Separator,
        PopoverEntry::Item {
            id: CTX_TOGGLE_TOPBAR,
            label: toggle_tb_lbl,
            danger: false,
        },
        PopoverEntry::Item {
            id: CTX_SYSTEM_MENU,
            label: "GlassShell".into(),
            danger: false,
        },
    ];
    let anchor = if is_bottom {
        PopoverAnchor::AboveDock
    } else {
        PopoverAnchor::BelowTopBar
    };
    let picked =
        show_glass_popover_themed_rtl(anchor_x, anchor_y, anchor, &theme, lang.is_rtl(), entries);
    match picked {
        Some(CTX_SETTINGS) => emit_action(StandaloneIslandAction::OpenSettings),
        Some(CTX_TOGGLE_EDGE) => {
            let next = if mode == GlassIslandMode::StandaloneBottom {
                GlassIslandMode::StandaloneTop
            } else {
                GlassIslandMode::StandaloneBottom
            };
            emit_action(StandaloneIslandAction::SwitchIslandMode(next));
        }
        Some(CTX_ATTACH_TOPBAR) => {
            emit_action(StandaloneIslandAction::SwitchIslandMode(
                GlassIslandMode::TopBarNotch,
            ));
        }
        Some(CTX_TOGGLE_TOPBAR) => emit_action(StandaloneIslandAction::ToggleTopBar),
        Some(CTX_SYSTEM_MENU) => emit_action(StandaloneIslandAction::OpenSystemMenu),
        _ => {}
    }
}

unsafe extern "system" fn standalone_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if glass_gfx::quits_on_close(msg) {
            return LRESULT(0);
        }
        standalone_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn standalone_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let inside = ISLAND_STATE.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| {
                        let st = g.as_ref()?;
                        if !st.visible {
                            return Some(false);
                        }
                        let lx = (sx - st.win_x) as f32 * 96.0 / st.eff_dpi;
                        let ly = (sy - st.win_y) as f32 * 96.0 / st.eff_dpi;
                        let p = st.live_pill_rect_dip();
                        let top_hit = if !st.is_bottom() && st.retract_s.value <= 0.04 {
                            (0.0..=TOP_EDGE_ZONE_DIP).contains(&ly)
                        } else {
                            ly >= p.top && ly <= p.bottom
                        };
                        Some(lx >= p.left && lx <= p.right && top_hit)
                    })
                    .unwrap_or(false)
            });
            LRESULT(if inside {
                HTCLIENT as isize
            } else {
                HTTRANSPARENT as isize
            })
        }
        WM_APP_ISLAND_EVENT => {
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.drain_events();
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let raw_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let notches = glass_gfx::wheel_notches(hwnd.0 as isize, raw_delta);
            if notches != 0 {
                ISLAND_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.turns_page_at(lparam) {
                                if glass_gfx::wheel_page_ready() {
                                    st.turn_page();
                                }
                            } else {
                                st.scroll_list(notches);
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_ISLAND_ART_READY => {
            if let Some((key, (aw, ah, pixels))) =
                PENDING_ART.lock().ok().and_then(|mut g| g.take())
            {
                ISLAND_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.visible && st.art_key == key {
                                st.art_accent =
                                    crate::media_banner::extract_cover_accent_bgra(aw, ah, &pixels);
                                st.art_bitmap = st
                                    .surface
                                    .as_ref()
                                    .and_then(|s| s.create_icon_bitmap(aw, ah, &pixels).ok());
                                st.art_retry_after = None;
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_ISLAND_SHELF_ICON => {
            let batch: Vec<PendingShelfIcon> = PENDING_SHELF_ICONS
                .lock()
                .ok()
                .map(|mut q| q.drain(..).collect())
                .unwrap_or_default();
            if !batch.is_empty() {
                ISLAND_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let mut any = false;
                            for (path, icon_opt) in batch {
                                st.shelf_icons_pending.remove(&path);
                                if let Some((w, h, pixels)) = icon_opt {
                                    if st.visible
                                        && st.shelf_items.iter().any(|i| i.path == path)
                                        && st.shelf_icons.len() < MAX_SHELF_ICONS
                                    {
                                        if let Some(bmp) = st
                                            .surface
                                            .as_ref()
                                            .and_then(|s| s.create_icon_bitmap(w, h, &pixels).ok())
                                        {
                                            st.shelf_icons.insert(path, bmp);
                                            any = true;
                                        }
                                    }
                                }
                            }
                            if any && !st.animating {
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_ISLAND_OUTSIDE_CLICK => {
            let sx = wparam.0 as i32;
            let sy = lparam.0 as i32;
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if matches!(st.view, IslandView::Expanded) {
                            let lx = (sx - st.win_x) as f32 * 96.0 / st.eff_dpi;
                            let ly = (sy - st.win_y) as f32 * 96.0 / st.eff_dpi;
                            let p = st.live_pill_rect_dip();
                            if !(lx >= p.left && lx <= p.right && ly >= p.top && ly <= p.bottom) {
                                st.view = IslandView::Resting;
                                st.retarget();
                                st.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                ISLAND_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if matches!(st.view, IslandView::Expanded) {
                                st.view = IslandView::Resting;
                                st.retarget();
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_TIMER => {
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        match wparam.0 {
                            TIMER_DEADLINE_ID => {
                                st.check_deadlines();
                                if st.visible {
                                    st.render();
                                }
                                st.sync_timers();
                            }
                            TIMER_EQ_ID => {
                                if st.step_eq(0.036) {
                                    st.render();
                                }
                            }
                            TIMER_LYRIC_ID => {
                                let _ = KillTimer(st.hwnd, TIMER_LYRIC_ID);
                                if st.visible {
                                    st.render();
                                }
                            }
                            TIMER_MIXER_ID => {
                                if st.mixer_open() {
                                    island_mixer::refresh();
                                }
                                // Disarms itself once the list is gone.
                                st.sync_timers();
                            }
                            TIMER_CLOCK_ID => {
                                st.clock_timer_armed = false;
                                st.battery_pct = get_battery_info().map(|(pct, _)| pct);
                                st.update_retraction(false);
                                if st.visible {
                                    st.render();
                                }
                                st.sync_timers();
                            }
                            TIMER_DWELL_ID => {
                                st.dwell_timer_armed = false;
                                let _ = KillTimer(st.hwnd, TIMER_DWELL_ID);
                                if st.tracking_mouse {
                                    st.update_retraction(true);
                                    if st.visible {
                                        st.render();
                                    }
                                }
                                st.sync_timers();
                            }
                            _ => {}
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let start_drag_paths = ISLAND_STATE.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else {
                    return None;
                };
                let st = g.as_mut()?;
                if !st.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    st.tracking_mouse = true;
                }
                let x = x_px as f32 * 96.0 / st.eff_dpi;
                let y = y_px as f32 * 96.0 / st.eff_dpi;
                if st.mixer.dragging() {
                    if st.mixer.drag_to(x) {
                        st.request_repaint();
                    }
                    return None;
                }
                if let Some((ox, oy, _)) = st.drag_out_origin {
                    if (x - ox).hypot(y - oy) >= 6.0 {
                        let paths = st.drag_out_origin.take().map(|t| t.2);
                        st.pressed_action = None;
                        st.scale_s.set_target(1.0);
                        return paths;
                    }
                }
                let p = st.live_pill_rect_dip();
                let in_wake_strip = !st.is_bottom()
                    && st.retract_s.value <= 0.15
                    && x >= p.left
                    && x <= p.right
                    && (0.0..=TOP_EDGE_ZONE_DIP + 2.0).contains(&y);
                if in_wake_strip {
                    st.update_retraction(true);
                    st.sync_timers();
                    return None;
                }
                let inside = x >= p.left && x <= p.right && y >= p.top && y <= p.bottom;
                let hov_changed = st.set_hovered(inside);
                let next_act = if inside { st.hit_test(x, y) } else { None };
                let act_changed = next_act != st.hover_action;
                st.hover_action = next_act;
                let glint_moved = st
                    .surface
                    .as_ref()
                    .is_some_and(|s| s.move_pointer(inside.then_some((x, y))));
                if hov_changed || act_changed || glint_moved {
                    st.request_repaint();
                }
                None
            });
            // Execute modal OLE DoDragDrop strictly OUTSIDE `ISLAND_STATE` RefCell borrow!
            if let Some(paths) = start_drag_paths {
                let _ = start_native_file_drag(&paths);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.tracking_mouse = false;
                        let glint_moved = st.surface.as_ref().is_some_and(|s| s.move_pointer(None));
                        if st.set_hovered(false) || glint_moved {
                            st.request_repaint();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut slider_pressed = false;
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let x = x_px as f32 * 96.0 / st.eff_dpi;
                        let y = y_px as f32 * 96.0 / st.eff_dpi;
                        let act = st.hit_test(x, y);
                        if let Some(HitAction::Mixer(hit)) = act {
                            if st.mixer.press(hit, x) {
                                slider_pressed = true;
                                st.render();
                                return;
                            }
                        }
                        st.drag_out_origin = act
                            .and_then(|a| st.shelf_paths_at(a))
                            .map(|paths| (x, y, paths));
                        if act != st.pressed_action {
                            st.pressed_action = act;
                            st.scale_s.set_target(0.97);
                            if !st.animating {
                                st.render();
                            }
                        }
                    }
                }
            });
            // Outside the borrow: capture changes send messages back to this window.
            if slider_pressed {
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.mixer.release();
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            // The end of a slider drag is not a click on whatever lies under the pointer.
            let released = ISLAND_STATE.with(|c| {
                c.try_borrow_mut()
                    .ok()
                    .and_then(|mut g| g.as_mut().map(|st| st.mixer.release()))
                    .unwrap_or(false)
            });
            if released {
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            let outcome = ISLAND_STATE.with(|c| {
                let Ok(mut g) = c.try_borrow_mut() else {
                    return IslandHitOutcome::None;
                };
                let Some(st) = g.as_mut() else {
                    return IslandHitOutcome::None;
                };
                st.drag_out_origin = None;
                st.pressed_action = None;
                st.scale_s.set_target(1.0);
                let x = x_px as f32 * 96.0 / st.eff_dpi;
                let y = y_px as f32 * 96.0 / st.eff_dpi;
                let Some(act) = st.hit_test(x, y) else {
                    return IslandHitOutcome::None;
                };
                let out = st.execute_hit(act);
                if !st.animating {
                    st.render();
                }
                out
            });
            // Execute side effects strictly outside `ISLAND_STATE` RefCell borrow!
            match outcome {
                IslandHitOutcome::Action(act) => emit_action(act),
                IslandHitOutcome::NotificationClick(nid) => {
                    emit_action(StandaloneIslandAction::NotificationClick(nid));
                }
                IslandHitOutcome::ToggleMicMute => {
                    let _ = toggle_master_mic_mute_returning();
                    ISLAND_STATE.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                if st.visible && !st.animating {
                                    st.render();
                                }
                            }
                        }
                    });
                }
                IslandHitOutcome::CopyShelf(paths) => {
                    let _ = copy_files_to_clipboard_hdrop(&paths);
                }
                IslandHitOutcome::None => {}
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            ISLAND_STATE.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.visible {
                            st.update_window_geometry();
                            st.render();
                            st.report_obstacle();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let pt = ISLAND_STATE.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|st| (st.win_x + x_px, st.win_y + y_px)))
            });
            if let Some((ax, ay)) = pt {
                open_context_menu(ax, ay);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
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
                wave_page: false,
                pages_zone: D2D_RECT_F::default(),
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
                view: IslandView::Resting,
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
                battery_pct: None,
                last_cam_probe: None,
                recovering: false,
                art_key: String::new(),
                art_retry_after: None,
                art_bitmap: None,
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
                    g.as_ref()
                        .map(|st| st.visible && (st.animating || st.eq_needs_frames()))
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
}

impl StandaloneIslandController {
    /// `false` while only the equalizer needs frames; see the TopBar method of the same name.
    pub fn needs_every_frame(&self) -> bool {
        ISLAND_STATE.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|g| {
                    g.as_ref().map(|st| {
                        st.visible && (st.moving || (st.animating && !st.eq_needs_frames()))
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
                st.tokens = DesignTokens::over_backdrop(&cfg.theme, held);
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
                g.as_ref()
                    .map(|st| st.visible && (st.animating || st.eq_needs_frames()))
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
