//! Zero-HWND event & timer bus connecting `app`, `widgets`, and `layout_indicator`
//! to the **TopBar-Integrated Glass Island (Seamless Notch)** inside `glass_topbar`.

use glass_core::ThemeConfig;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_APP};

/// Async message posted to the TopBar HWND whenever an Island event or timer snapshot arrives.
pub const WM_APP_ISLAND_EVENT: u32 = WM_APP + 247;

#[derive(Debug, Clone)]
pub enum IslandEvent {
    LayoutFlash {
        code: String,
    },
    HudToast {
        message: String,
    },
    Notification {
        id: u32,
        app_name: String,
        title: String,
        body: String,
    },
    MediaUpdate {
        track_changed: bool,
    },
}

/// Live background timer/stopwatch state pushed from desktop Clock widgets (0% CPU when idle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IslandTimerSnapshot {
    pub is_stopwatch: bool,
    pub running: bool,
    pub finished: bool,
    pub display_secs: u32,
    pub total_secs: u32,
}

static ISLAND_ENABLED_FLAG: AtomicBool = AtomicBool::new(false);
static ISLAND_FULLSCREEN_HIDDEN: AtomicBool = AtomicBool::new(false);
static ISLAND_TARGET_TOPBAR_HWND: AtomicIsize = AtomicIsize::new(0);
static ISLAND_TOP_CLEARANCE_TENTHS: AtomicU32 = AtomicU32::new(0);

static EVENT_QUEUE: OnceLock<Mutex<VecDeque<IslandEvent>>> = OnceLock::new();
static TIMER_SNAPSHOT: OnceLock<Mutex<Option<IslandTimerSnapshot>>> = OnceLock::new();

fn event_queue() -> &'static Mutex<VecDeque<IslandEvent>> {
    EVENT_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn timer_cell() -> &'static Mutex<Option<IslandTimerSnapshot>> {
    TIMER_SNAPSHOT.get_or_init(|| Mutex::new(None))
}

fn notify_topbar() {
    let raw = ISLAND_TARGET_TOPBAR_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: `raw` is registered by `TopBarController` and cleared to `0` on drop;
        // `IsWindow` additionally guards against stale/destroyed HWNDs.
        unsafe {
            let h = HWND(raw as *mut _);
            if IsWindow(h).as_bool() {
                let _ = PostMessageW(h, WM_APP_ISLAND_EVENT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn push_event(ev: IslandEvent) {
    if !is_glass_island_enabled() || ISLAND_FULLSCREEN_HIDDEN.load(Ordering::Acquire) {
        return;
    }
    if let Ok(mut q) = event_queue().lock() {
        if q.len() >= 16 {
            q.pop_front();
        }
        q.push_back(ev);
    }
    notify_topbar();
}

/// Registers (or clears with `0`) the primary TopBar HWND hosting the integrated Glass Island Notch.
pub fn register_glass_island_topbar_hwnd(hwnd: isize) {
    ISLAND_TARGET_TOPBAR_HWND.store(hwnd, Ordering::Release);
}

/// Drains all pending Island events on the TopBar UI thread.
pub fn drain_glass_island_events() -> Vec<IslandEvent> {
    event_queue()
        .lock()
        .map(|mut q| q.drain(..).collect())
        .unwrap_or_default()
}

/// Updates the shared live timer/stopwatch snapshot from desktop Clock widgets.
pub fn set_glass_island_timer_snapshot(snap: Option<IslandTimerSnapshot>) {
    let changed = if let Ok(mut g) = timer_cell().lock() {
        if *g != snap {
            *g = snap;
            true
        } else {
            false
        }
    } else {
        false
    };
    if changed && is_glass_island_enabled() && !ISLAND_FULLSCREEN_HIDDEN.load(Ordering::Acquire) {
        notify_topbar();
    }
}

/// Reads the current live timer/stopwatch snapshot.
pub fn get_glass_island_timer_snapshot() -> Option<IslandTimerSnapshot> {
    timer_cell().lock().ok().and_then(|g| g.clone())
}

/// Legacy compatibility no-op (notch animates inside TopBar's own frame loop).
pub fn set_glass_island_wake_hwnd(_hwnd: isize) {}

/// Sets optional extra top clearance (in DIPs) when TopBar is visible without reserving work area.
pub fn set_glass_island_top_clearance(dip: f32) {
    let tenths = (dip.clamp(0.0, 120.0) * 10.0).round() as u32;
    ISLAND_TOP_CLEARANCE_TENTHS.store(tenths, Ordering::Relaxed);
}

/// Returns the current extra top clearance in DIPs (shared with `notif_banner` & `layout_indicator`).
pub fn glass_island_top_clearance() -> f32 {
    ISLAND_TOP_CLEARANCE_TENTHS.load(Ordering::Relaxed) as f32 / 10.0
}

/// Enables/disables integrated Glass Island routing (pass `topbar.enabled && topbar.glass_island_enabled`).
pub fn apply_glass_island_config(
    enabled: bool,
    _theme: &ThemeConfig,
    _rtl: bool,
    _clock_24h: bool,
) {
    ISLAND_ENABLED_FLAG.store(enabled, Ordering::Release);
    if !enabled {
        if let Ok(mut q) = event_queue().lock() {
            q.clear();
        }
        if let Ok(mut t) = timer_cell().lock() {
            *t = None;
        }
    }
    notify_topbar();
}

/// Returns `true` only when Glass Island is enabled AND hosted by a live TopBar HWND.
pub fn is_glass_island_enabled() -> bool {
    ISLAND_ENABLED_FLAG.load(Ordering::Acquire)
        && ISLAND_TARGET_TOPBAR_HWND.load(Ordering::Acquire) != 0
}

pub fn is_glass_island_animating() -> bool {
    false
}

pub fn step_glass_island_frame() -> bool {
    false
}

pub fn set_glass_island_notification_callback(_cb: Option<Box<dyn Fn(u32) + Send + Sync>>) {}

pub fn glass_island_update_media(
    _title: Option<String>,
    _artist: String,
    _source_app: String,
    _is_playing: bool,
    track_changed: bool,
) {
    push_event(IslandEvent::MediaUpdate { track_changed });
}

pub fn glass_island_flash_layout(code: &str, _theme: &ThemeConfig, _rtl: bool) {
    push_event(IslandEvent::LayoutFlash {
        code: code.to_string(),
    });
}

pub fn glass_island_show_toast(message: &str, _theme: &ThemeConfig, _rtl: bool) {
    push_event(IslandEvent::HudToast {
        message: message.to_string(),
    });
}

pub fn glass_island_show_notification(
    id: u32,
    app_name: &str,
    title: &str,
    body: &str,
    _theme: &ThemeConfig,
    _rtl: bool,
) {
    push_event(IslandEvent::Notification {
        id,
        app_name: app_name.to_string(),
        title: title.to_string(),
        body: body.to_string(),
    });
}

/// Suppresses event queueing & TopBar wakeups while a fullscreen game is active.
pub fn glass_island_set_fullscreen_hidden(hidden: bool) {
    ISLAND_FULLSCREEN_HIDDEN.store(hidden, Ordering::Release);
    if hidden {
        if let Ok(mut q) = event_queue().lock() {
            q.clear();
        }
    }
}

pub fn destroy_glass_island() {
    ISLAND_ENABLED_FLAG.store(false, Ordering::Release);
    ISLAND_FULLSCREEN_HIDDEN.store(false, Ordering::Release);
    ISLAND_TARGET_TOPBAR_HWND.store(0, Ordering::Release);
    if let Ok(mut q) = event_queue().lock() {
        q.clear();
    }
    if let Ok(mut t) = timer_cell().lock() {
        *t = None;
    }
}
