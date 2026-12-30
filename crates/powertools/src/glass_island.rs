//! Zero-HWND event & timer bus connecting `app`, `widgets`, and `layout_indicator`
//! to the **TopBar-Integrated Glass Island (Seamless Notch)** inside `glass_topbar`.

use crate::focus_timer::{
    focus_command, focus_snapshot, join_focus_thread, stop_focus_timer, FocusPhase,
};
use glass_core::{GlassIslandConfig, ThemeConfig};
use glass_win_shell::MediaTrackInfo;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_APP};

/// Async message posted to the TopBar HWND whenever an Island event or timer snapshot arrives.
pub const WM_APP_ISLAND_EVENT: u32 = WM_APP + 247;

#[derive(Debug, Clone, PartialEq)]
pub struct IslandTransferSnapshot {
    pub label: String,
    pub percent: Option<f32>,
    pub detail: String,
    pub is_download: bool,
    pub completed: bool,
}

impl IslandTransferSnapshot {
    /// A finished copy has closed its window, and where the files went is not known.
    pub fn can_open(&self) -> bool {
        self.is_download || !self.completed
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IslandBluetoothCard {
    pub name: String,
    pub battery_pct: Option<u8>,
    pub connected: bool,
    pub is_audio: bool,
    pub pods: Option<glass_core::PodsBattery>,
    pub glyph: glass_core::DeviceGlyph,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IslandPowerCard {
    pub ac_online: bool,
    pub charging: bool,
    pub battery_pct: u8,
    pub energy_saver: bool,
}

/// Live volume or brightness level card rendered with an animated level bar inside Glass Island.
#[derive(Debug, Clone, PartialEq)]
pub struct IslandLevelCard {
    pub is_brightness: bool,
    pub level: f32,
    pub muted: bool,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IslandShelfItem {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub is_dir: bool,
}

pub const ISLAND_SHELF_MAX_ITEMS: usize = 12;
/// Top-edge hover wake dwell for `StandaloneTop` `smart_autohide` (`MOTION.md` §4).
pub const TOP_EDGE_DWELL_MS: u64 = 120;
/// Top-edge sensor band thickness in DIPs for `StandaloneTop` wake detection.
pub const TOP_EDGE_ZONE_DIP: f32 = 4.0;

use crate::toast::StatusEventKind;
use std::time::Duration;

/// An app notification waiting for its turn in the Island.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IslandNote {
    pub id: u32,
    pub app_name: String,
    pub title: String,
    pub body: String,
}

/// How many notifications may wait. Older ones stay in the notification center and are only
/// counted here.
const ISLAND_NOTE_QUEUE_CAP: usize = 8;

/// The Island shows one notification at a time. This holds the rest, in arrival order, while a
/// card, a status flash or the expanded hub occupies it, so nothing is lost silently.
#[derive(Debug, Default)]
pub struct IslandNoteQueue {
    waiting: std::collections::VecDeque<IslandNote>,
    overflowed: usize,
}

impl IslandNoteQueue {
    pub fn push(&mut self, note: IslandNote) {
        if self.waiting.len() == ISLAND_NOTE_QUEUE_CAP {
            self.waiting.pop_front();
            self.overflowed += 1;
        }
        self.waiting.push_back(note);
    }

    /// Puts back a card that a status flash interrupted: it is shown next.
    pub fn resume_later(&mut self, note: IslandNote) {
        if self.waiting.len() == ISLAND_NOTE_QUEUE_CAP {
            self.waiting.pop_back();
            self.overflowed += 1;
        }
        self.waiting.push_front(note);
    }

    pub fn pop(&mut self) -> Option<IslandNote> {
        let note = self.waiting.pop_front();
        if self.waiting.is_empty() {
            self.overflowed = 0;
        }
        note
    }

    pub fn clear(&mut self) {
        self.waiting.clear();
        self.overflowed = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// The card header: the app, plus how many notifications are behind it.
    pub fn header(&self, app_name: &str) -> String {
        match self.waiting.len() + self.overflowed {
            0 => app_name.to_string(),
            more => format!("{app_name}  +{more}"),
        }
    }

    /// A card gets less time while others wait behind it.
    pub fn dwell(&self, full: Duration) -> Duration {
        if self.is_empty() {
            full
        } else {
            full * 2 / 5
        }
    }
}

/// Canonical Glass Island priority tiers (`MOTION.md` §4):
/// `P0 DragMagnet` > `P1 TransientFlash` > `P2 ConcurrentActive` > `P3 ExpandedHub` > `Idle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum IslandPriority {
    #[default]
    Idle = 0,
    /// User-opened 3-tab hub (`Home | Shelf | Devices`). Preempted by P0 DragMagnet.
    ExpandedHub = 1,
    /// Concurrent active compact states (Media + Transfer OR Countdown Timer).
    ConcurrentActive = 2,
    /// Transient flashes (`1.2–2.4s` auto-revert): Layout RU/EN, BT 85%, Power, Mic Mute.
    TransientFlash = 3,
    /// Instant wide expansion into Shelf Drop Zone while dragging files over the Island.
    DragMagnet = 4,
}

/// Pure priority queue state machine enforcing `P0 -> P1 -> P2 -> P3 -> Idle` preemption
/// without losing underlying concurrent media/transfer/timer or expanded-hub intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IslandPriorityQueue {
    pub drag_active: bool,
    pub transient_active: bool,
    pub concurrent_active: bool,
    pub expanded_open: bool,
}

impl IslandPriorityQueue {
    pub const fn new() -> Self {
        Self {
            drag_active: false,
            transient_active: false,
            concurrent_active: false,
            expanded_open: false,
        }
    }

    /// Resolves the single winning display tier.
    /// - `P0 DragMagnet` always wins immediately (even over `ExpandedHub`).
    /// - `P1 TransientFlash` preempts `ConcurrentActive` and `Idle`, and surfaces over `ExpandedHub`
    ///   when expanded is closed (or inline pill flash when `ExpandedHub` is open).
    /// - `P3 ExpandedHub` stays active whenever opened by the user unless preempted by `DragMagnet`.
    pub fn effective(&self) -> IslandPriority {
        if self.drag_active {
            IslandPriority::DragMagnet
        } else if self.expanded_open {
            IslandPriority::ExpandedHub
        } else if self.transient_active {
            IslandPriority::TransientFlash
        } else if self.concurrent_active {
            IslandPriority::ConcurrentActive
        } else {
            IslandPriority::Idle
        }
    }

    /// Resolves whether a `P1` transient flash should take over the compact face right now.
    pub fn should_present_transient(&self) -> bool {
        !self.drag_active && !self.expanded_open
    }

    /// Updates `drag_active` (`P0`); returns the newly active priority tier.
    pub fn set_drag(&mut self, active: bool) -> IslandPriority {
        self.drag_active = active;
        if active {
            self.expanded_open = true;
        }
        self.effective()
    }

    /// Updates `transient_active` (`P1`); returns `true` if transient flash may show now.
    pub fn set_transient(&mut self, active: bool) -> bool {
        self.transient_active = active;
        active && self.should_present_transient()
    }

    /// Updates `concurrent_active` (`P2`: Media + Transfer or Timer).
    pub fn set_concurrent(&mut self, active: bool) -> IslandPriority {
        self.concurrent_active = active;
        self.effective()
    }

    /// Updates `expanded_open` (`P3`: 3-tab hub).
    pub fn set_expanded(&mut self, open: bool) -> IslandPriority {
        self.expanded_open = open;
        self.effective()
    }
}

/// Pure retracted-to-emerged transform for `StandaloneTop` `smart_autohide` (`MOTION.md` §4):
/// `t = 0.0` (dormant over maximized window) -> `dy -16, scaleX 0.70, scaleY 0.45, opacity 0.0`.
/// `t = 1.0` (fully emerged) -> `dy 0, scaleX 1.0, scaleY 1.0, opacity 1.0`.
pub fn retracted_island_transform(progress: f32) -> (f32, f32, f32, f32) {
    let t = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dy = -16.0 * (1.0 - t);
    let sx = 0.70 + 0.30 * t;
    let sy = 0.45 + 0.55 * t;
    let op = t;
    (dy, sx, sy, op)
}

/// Pure dwell-timer tracker preventing accidental wake when clicking browser tabs near the top edge.
#[derive(Debug, Clone, Copy, Default)]
pub struct TopEdgeDwellState {
    entered_at_ms: Option<u64>,
    woken: bool,
}

impl TopEdgeDwellState {
    pub const fn new() -> Self {
        Self {
            entered_at_ms: None,
            woken: false,
        }
    }

    pub fn is_woken(&self) -> bool {
        self.woken
    }

    /// Feeds cursor proximity (`in_top_center_4px`), timestamp (`now_ms`), and instant-wake
    /// overrides (`P0–P2` event or active OLE file drag). Returns `true` if the Island should
    /// be emerged right now.
    pub fn update(&mut self, in_top_center_strip: bool, now_ms: u64, force_wake: bool) -> bool {
        if force_wake {
            self.woken = true;
            self.entered_at_ms = None;
            return true;
        }
        if !in_top_center_strip {
            self.entered_at_ms = None;
            self.woken = false;
            return false;
        }
        if self.woken {
            return true;
        }
        match self.entered_at_ms {
            None => {
                self.entered_at_ms = Some(now_ms);
                false
            }
            Some(t0) => {
                if now_ms.saturating_sub(t0) >= TOP_EDGE_DWELL_MS {
                    self.woken = true;
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Milliseconds remaining before dwell wake triggers (for one-shot timer scheduling).
    pub fn remaining_ms(&self, now_ms: u64) -> Option<u64> {
        if self.woken {
            return None;
        }
        self.entered_at_ms
            .map(|t0| TOP_EDGE_DWELL_MS.saturating_sub(now_ms.saturating_sub(t0)))
    }
}

/// A short status shown by the Island: an icon of its kind, a title and an optional preview line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IslandToast {
    pub kind: StatusEventKind,
    pub title: String,
    pub subtitle: String,
}

#[derive(Debug, Clone)]
pub enum IslandEvent {
    LayoutFlash {
        code: String,
    },
    HudToast(IslandToast),
    Notification {
        id: u32,
        app_name: String,
        title: String,
        body: String,
    },
    MediaUpdate {
        track_changed: bool,
    },
    BluetoothActivity(IslandBluetoothCard),
    /// The device list changed without anything to announce.
    DevicesUpdated,
    /// The volume list read by the open Island changed.
    MixerUpdated,
    PowerActivity(IslandPowerCard),
    LevelActivity(IslandLevelCard),
    TransferUpdated,
    ShelfUpdated,
}

/// Live background timer/stopwatch state pushed from desktop Clock widgets (0% CPU when idle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IslandTimerSnapshot {
    pub is_stopwatch: bool,
    pub running: bool,
    pub finished: bool,
    pub display_secs: u32,
    pub total_secs: u32,
    /// Set for a focus round, `None` for the clock widget.
    pub focus: Option<FocusPhase>,
}

impl IslandTimerSnapshot {
    /// The text key of the timer row.
    pub fn label_key(&self) -> &'static str {
        match self.focus {
            Some(FocusPhase::Work) => "island.focus",
            Some(FocusPhase::Break) => "island.break",
            None if self.is_stopwatch => "widgets.clock_stopwatch",
            None => "widgets.clock_timer",
        }
    }
}

static ISLAND_ENABLED_FLAG: AtomicBool = AtomicBool::new(false);
static ISLAND_STANDALONE_ACTIVE: AtomicBool = AtomicBool::new(false);
static ISLAND_FULLSCREEN_HIDDEN: AtomicBool = AtomicBool::new(false);
static ISLAND_CLOCK_24H: AtomicBool = AtomicBool::new(true);
static ISLAND_TARGET_TOPBAR_HWND: AtomicIsize = AtomicIsize::new(0);
static ISLAND_TARGET_STANDALONE_HWND: AtomicIsize = AtomicIsize::new(0);
static ISLAND_TOP_CLEARANCE_TENTHS: AtomicU32 = AtomicU32::new(0);
static ISLAND_DOCK_CLEARANCE_TENTHS: AtomicU32 = AtomicU32::new(720);

/// Interactive timer/stopwatch control commands dispatched from Glass Island Devices tab
/// back to the active desktop Clock widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandTimerCommand {
    TogglePause,
    Reset,
}

type IslandNotifClickCb = Box<dyn Fn(u32) + Send + Sync>;
type IslandTimerCmdCb = Box<dyn Fn(IslandTimerCommand) + Send + Sync>;

static EVENT_QUEUE: OnceLock<Mutex<VecDeque<IslandEvent>>> = OnceLock::new();
static TIMER_SNAPSHOT: OnceLock<Mutex<Option<IslandTimerSnapshot>>> = OnceLock::new();
static LATEST_MEDIA: OnceLock<Mutex<Option<MediaTrackInfo>>> = OnceLock::new();
static ISLAND_CONFIG: OnceLock<Mutex<GlassIslandConfig>> = OnceLock::new();
static NOTIF_CLICK_CB: OnceLock<Mutex<Option<IslandNotifClickCb>>> = OnceLock::new();
static TIMER_CMD_CB: OnceLock<Mutex<Option<IslandTimerCmdCb>>> = OnceLock::new();
static TRANSFER_SNAPSHOT: OnceLock<Mutex<Option<IslandTransferSnapshot>>> = OnceLock::new();
static BT_DEVICES_SNAPSHOT: OnceLock<Mutex<Vec<IslandBluetoothCard>>> = OnceLock::new();
static SHELF_ITEMS: OnceLock<Mutex<Vec<IslandShelfItem>>> = OnceLock::new();

fn event_queue() -> &'static Mutex<VecDeque<IslandEvent>> {
    EVENT_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn timer_cell() -> &'static Mutex<Option<IslandTimerSnapshot>> {
    TIMER_SNAPSHOT.get_or_init(|| Mutex::new(None))
}

fn latest_media_cell() -> &'static Mutex<Option<MediaTrackInfo>> {
    LATEST_MEDIA.get_or_init(|| Mutex::new(None))
}

fn island_config_cell() -> &'static Mutex<GlassIslandConfig> {
    ISLAND_CONFIG.get_or_init(|| Mutex::new(GlassIslandConfig::default()))
}

fn notif_click_cb_cell() -> &'static Mutex<Option<IslandNotifClickCb>> {
    NOTIF_CLICK_CB.get_or_init(|| Mutex::new(None))
}

fn timer_cmd_cb_cell() -> &'static Mutex<Option<IslandTimerCmdCb>> {
    TIMER_CMD_CB.get_or_init(|| Mutex::new(None))
}

/// Registers a callback invoked when the user clicks Pause/Resume or Reset on the Island Timer row.
pub fn set_glass_island_timer_command_callback(cb: IslandTimerCmdCb) {
    if let Ok(mut g) = timer_cmd_cb_cell().lock() {
        *g = Some(cb);
    }
}

/// Dispatches an interactive timer/stopwatch command from Glass Island to the active Clock widget.
/// Never invokes the callback while holding the mutex lock.
pub fn dispatch_glass_island_timer_command(cmd: IslandTimerCommand) {
    if focus_command(cmd) {
        return;
    }
    // Store/invoke via a temporary swap pattern so callback never runs under lock.
    let cb = if let Ok(mut g) = timer_cmd_cb_cell().lock() {
        g.take()
    } else {
        None
    };
    if let Some(f) = cb {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(cmd)));
        if let Ok(mut g) = timer_cmd_cb_cell().lock() {
            if g.is_none() {
                *g = Some(f);
            }
        }
    }
}

fn transfer_cell() -> &'static Mutex<Option<IslandTransferSnapshot>> {
    TRANSFER_SNAPSHOT.get_or_init(|| Mutex::new(None))
}

fn bt_devices_cell() -> &'static Mutex<Vec<IslandBluetoothCard>> {
    BT_DEVICES_SNAPSHOT.get_or_init(|| Mutex::new(Vec::new()))
}

fn shelf_cell() -> &'static Mutex<Vec<IslandShelfItem>> {
    SHELF_ITEMS.get_or_init(|| Mutex::new(Vec::new()))
}

fn active_host_hwnd() -> isize {
    if ISLAND_STANDALONE_ACTIVE.load(Ordering::Acquire) {
        let s = ISLAND_TARGET_STANDALONE_HWND.load(Ordering::Acquire);
        if s != 0 {
            return s;
        }
    }
    ISLAND_TARGET_TOPBAR_HWND.load(Ordering::Acquire)
}

fn notify_active_host() {
    let raw = active_host_hwnd();
    if raw != 0 {
        // SAFETY: `raw` is registered by `TopBarController` or `StandaloneIslandController`
        // and cleared to `0` on drop; `IsWindow` additionally guards against stale HWNDs.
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
    notify_active_host();
}

/// Registers (or clears with `0`) the primary TopBar HWND hosting the integrated Glass Island Notch.
pub fn register_glass_island_topbar_hwnd(hwnd: isize) {
    ISLAND_TARGET_TOPBAR_HWND.store(hwnd, Ordering::Release);
}

/// Registers (or clears with `0`) the Standalone Floating Glass Island HWND.
pub fn register_glass_island_standalone_hwnd(hwnd: isize) {
    ISLAND_TARGET_STANDALONE_HWND.store(hwnd, Ordering::Release);
}

/// Selects whether Island events route to the Standalone Floating host (`true`) or TopBar Notch (`false`).
pub fn set_glass_island_standalone_active(standalone: bool) {
    ISLAND_STANDALONE_ACTIVE.store(standalone, Ordering::Release);
}

/// Drains all pending Island events on the active host UI thread.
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
        notify_active_host();
    }
}

/// Reads the current live timer/stopwatch snapshot.
pub fn get_glass_island_timer_snapshot() -> Option<IslandTimerSnapshot> {
    // A focus round was started from the Island itself, so it goes before the clock widget.
    focus_snapshot().or_else(|| timer_cell().lock().ok().and_then(|g| g.clone()))
}

/// Repaints the Island after the focus round changed.
pub(crate) fn refresh_glass_island_timer() {
    if is_glass_island_enabled() && !ISLAND_FULLSCREEN_HIDDEN.load(Ordering::Acquire) {
        notify_active_host();
    }
}

/// Updates the active native file copy / download snapshot and wakes the Island host on change.
pub fn set_glass_island_transfer_snapshot(snap: Option<IslandTransferSnapshot>) {
    let changed = if let Ok(mut g) = transfer_cell().lock() {
        if *g != snap {
            *g = snap;
            true
        } else {
            false
        }
    } else {
        false
    };
    if changed && current_glass_island_config().show_transfers {
        push_event(IslandEvent::TransferUpdated);
    }
}

/// Reads the current active file copy / download snapshot.
pub fn get_glass_island_transfer_snapshot() -> Option<IslandTransferSnapshot> {
    transfer_cell().lock().ok().and_then(|g| g.clone())
}

/// Stores the latest snapshot of paired/connected Bluetooth devices for the Island Devices tab.
pub fn set_glass_island_bt_devices_snapshot(devices: Vec<IslandBluetoothCard>) {
    let changed = bt_devices_cell().lock().is_ok_and(|mut g| {
        let changed = *g != devices;
        *g = devices;
        changed
    });
    if changed {
        push_event(IslandEvent::DevicesUpdated);
    }
}

/// Wakes the Island host after its volume list changed.
pub fn glass_island_mixer_updated() {
    push_event(IslandEvent::MixerUpdated);
}

/// Returns the cached Bluetooth devices snapshot for the Island Devices tab.
pub fn get_glass_island_bt_devices_snapshot() -> Vec<IslandBluetoothCard> {
    bt_devices_cell()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

fn normalize_shelf_key(path: &str) -> String {
    path.trim()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

fn shelf_item_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

fn add_paths_to_shelf_vec(
    items: &mut Vec<IslandShelfItem>,
    paths: &[String],
    max_items: usize,
) -> usize {
    let mut added = 0usize;
    for raw in paths {
        if items.len() >= max_items {
            break;
        }
        let cleaned = raw.trim();
        if cleaned.is_empty() {
            continue;
        }
        let key = normalize_shelf_key(cleaned);
        if key.is_empty() || items.iter().any(|it| normalize_shelf_key(&it.path) == key) {
            continue;
        }
        let meta = std::fs::metadata(cleaned).ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size_bytes = if is_dir {
            0
        } else {
            meta.as_ref().map(|m| m.len()).unwrap_or(0)
        };
        items.push(IslandShelfItem {
            path: cleaned.to_string(),
            name: shelf_item_name(cleaned),
            size_bytes,
            is_dir,
        });
        added += 1;
    }
    added
}

fn remove_path_from_shelf_vec(items: &mut Vec<IslandShelfItem>, path: &str) -> bool {
    let key = normalize_shelf_key(path);
    let before = items.len();
    items.retain(|it| normalize_shelf_key(&it.path) != key);
    items.len() != before
}

/// Returns the current list of files staged on the Glass Island shelf.
pub fn glass_island_shelf_items() -> Vec<IslandShelfItem> {
    shelf_cell().lock().map(|g| g.clone()).unwrap_or_default()
}

/// Adds paths to the Glass Island shelf (deduplicated, capped at [`ISLAND_SHELF_MAX_ITEMS`]).
pub fn glass_island_shelf_add_paths(paths: &[String]) -> usize {
    let added = shelf_cell()
        .lock()
        .map(|mut g| add_paths_to_shelf_vec(&mut g, paths, ISLAND_SHELF_MAX_ITEMS))
        .unwrap_or(0);
    if added > 0 {
        push_event(IslandEvent::ShelfUpdated);
    }
    added
}

/// Removes one path from the Glass Island shelf.
pub fn glass_island_shelf_remove(path: &str) -> bool {
    let removed = shelf_cell()
        .lock()
        .map(|mut g| remove_path_from_shelf_vec(&mut g, path))
        .unwrap_or(false);
    if removed {
        push_event(IslandEvent::ShelfUpdated);
    }
    removed
}

/// Posts a transient Bluetooth device connection/battery card (gated by `show_devices`).
pub fn glass_island_notify_bluetooth(card: IslandBluetoothCard) {
    if !should_emit_device_card(&current_glass_island_config()) {
        return;
    }
    push_event(IslandEvent::BluetoothActivity(card));
}

/// Posts a transient power/charging status card (gated by `show_devices`).
pub fn glass_island_notify_power(card: IslandPowerCard) {
    if !should_emit_device_card(&current_glass_island_config()) {
        return;
    }
    push_event(IslandEvent::PowerActivity(card));
}

fn should_emit_device_card(cfg: &GlassIslandConfig) -> bool {
    cfg.show_devices
}

/// Reads the latest full `MediaTrackInfo` snapshot delivered via `glass_island_update_media_info`
/// (allows Standalone Glass Island to stay in sync even when TopBar is hidden/disabled).
pub fn latest_glass_island_media() -> Option<MediaTrackInfo> {
    latest_media_cell().lock().ok().and_then(|g| g.clone())
}

/// Publishes the full `MediaTrackInfo` snapshot and wakes the active Glass Island host.
pub fn glass_island_update_media_info(track: Option<MediaTrackInfo>, track_changed: bool) {
    let cfg = current_glass_island_config();
    if let Ok(mut g) = latest_media_cell().lock() {
        *g = track;
    }
    if cfg.show_media {
        push_event(IslandEvent::MediaUpdate { track_changed });
    }
}

/// Pushes a live volume or brightness level card to the active Glass Island host.
pub fn glass_island_notify_level(card: IslandLevelCard) {
    if !is_glass_island_enabled() {
        return;
    }
    push_event(IslandEvent::LevelActivity(card));
}

/// Stores the latest `GlassIslandConfig` snapshot shared between TopBar Notch and Standalone Island.
pub fn set_glass_island_config_snapshot(cfg: GlassIslandConfig) {
    // With the timers hidden nothing would show the round or stop it.
    if !cfg.show_timers {
        stop_focus_timer();
    }
    if let Ok(mut g) = island_config_cell().lock() {
        *g = cfg;
    }
}

/// Returns the current `GlassIslandConfig` snapshot.
pub fn current_glass_island_config() -> GlassIslandConfig {
    island_config_cell()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// Returns whether 24-hour clock format is active for Glass Island.
pub fn glass_island_clock_24h() -> bool {
    ISLAND_CLOCK_24H.load(Ordering::Acquire)
}

/// Legacy compatibility no-op (hosts animate inside the main frame loop).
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

/// Sets live bottom Dock clearance (in DIPs) so `StandaloneBottom` Island, `notif_banner`, and
/// `layout_indicator` sit cleanly above the Dock without hardcoded constants.
pub fn set_glass_island_dock_clearance(dip: f32) {
    let tenths = (dip.clamp(0.0, 180.0) * 10.0).round() as u32;
    ISLAND_DOCK_CLEARANCE_TENTHS.store(tenths, Ordering::Relaxed);
}

/// Returns the current bottom Dock clearance in DIPs.
pub fn glass_island_dock_clearance() -> f32 {
    ISLAND_DOCK_CLEARANCE_TENTHS.load(Ordering::Relaxed) as f32 / 10.0
}

/// Enables/disables Glass Island routing (pass `true` when either TopBar Notch OR Standalone Island is active).
pub fn apply_glass_island_config(enabled: bool, _theme: &ThemeConfig, _rtl: bool, clock_24h: bool) {
    ISLAND_CLOCK_24H.store(clock_24h, Ordering::Release);
    ISLAND_ENABLED_FLAG.store(enabled, Ordering::Release);
    if !enabled {
        // Before the media is cleared: the round looks there for the player it has paused.
        stop_focus_timer();
        if let Ok(mut q) = event_queue().lock() {
            q.clear();
        }
        if let Ok(mut t) = timer_cell().lock() {
            *t = None;
        }
        if let Ok(mut m) = latest_media_cell().lock() {
            *m = None;
        }
        if let Ok(mut tr) = transfer_cell().lock() {
            *tr = None;
        }
        if let Ok(mut bt) = bt_devices_cell().lock() {
            bt.clear();
        }
    }
    notify_active_host();
}

/// Returns `true` only when Glass Island is enabled AND hosted by a live TopBar or Standalone HWND.
pub fn is_glass_island_enabled() -> bool {
    ISLAND_ENABLED_FLAG.load(Ordering::Acquire) && active_host_hwnd() != 0
}

pub fn is_glass_island_animating() -> bool {
    false
}

pub fn step_glass_island_frame() -> bool {
    false
}

pub fn set_glass_island_notification_callback(cb: Option<Box<dyn Fn(u32) + Send + Sync>>) {
    if let Ok(mut slot) = notif_click_cb_cell().lock() {
        *slot = cb;
    }
}

/// Invokes the registered notification-click callback (if any) without holding the mutex across the call.
/// Returns `true` when a registered callback was invoked.
pub fn fire_glass_island_notification_click(id: u32) -> bool {
    let cb = notif_click_cb_cell().lock().ok().and_then(|mut g| g.take());
    let Some(f) = cb else {
        return false;
    };
    f(id);
    if let Ok(mut g) = notif_click_cb_cell().lock() {
        if g.is_none() {
            *g = Some(f);
        }
    }
    true
}

pub fn glass_island_update_media(
    title: Option<String>,
    artist: String,
    source_app: String,
    is_playing: bool,
    track_changed: bool,
) {
    if let Some(t) = title {
        let mut info = latest_glass_island_media().unwrap_or_default();
        if !t.is_empty() {
            info.title = t;
        }
        if !artist.is_empty() {
            info.artist = artist;
        }
        if !source_app.is_empty() {
            info.source_app = source_app;
        }
        info.is_playing = is_playing;
        if let Ok(mut g) = latest_media_cell().lock() {
            *g = Some(info);
        }
    } else if let Ok(mut g) = latest_media_cell().lock() {
        *g = None;
    }
    if current_glass_island_config().show_media {
        push_event(IslandEvent::MediaUpdate { track_changed });
    }
}

/// Sanitizes a keyboard layout tag for safe display inside Glass Island pills:
/// trims whitespace, strips control characters, rejects empty tags, and caps to
/// 6 Unicode scalar values without byte-slicing UTF-8.
pub fn sanitize_layout_tag(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(6)
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

pub fn glass_island_flash_layout(code: &str, _theme: &ThemeConfig, _rtl: bool) {
    if !current_glass_island_config().show_layout_flash {
        return;
    }
    let Some(sanitized) = sanitize_layout_tag(code) else {
        return;
    };
    push_event(IslandEvent::LayoutFlash { code: sanitized });
}

pub fn glass_island_show_toast(kind: StatusEventKind, title: &str, subtitle: &str) {
    push_event(IslandEvent::HudToast(IslandToast {
        kind,
        title: title.to_string(),
        subtitle: subtitle.to_string(),
    }));
}

pub fn glass_island_show_notification(
    id: u32,
    app_name: &str,
    title: &str,
    body: &str,
    _theme: &ThemeConfig,
    _rtl: bool,
) {
    if !current_glass_island_config().show_notifications {
        return;
    }
    push_event(IslandEvent::Notification {
        id,
        app_name: app_name.to_string(),
        title: title.to_string(),
        body: body.to_string(),
    });
}

/// Suppresses event queueing & host wakeups while a fullscreen game is active.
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
    ISLAND_STANDALONE_ACTIVE.store(false, Ordering::Release);
    ISLAND_FULLSCREEN_HIDDEN.store(false, Ordering::Release);
    ISLAND_TARGET_TOPBAR_HWND.store(0, Ordering::Release);
    ISLAND_TARGET_STANDALONE_HWND.store(0, Ordering::Release);
    // Before the media is cleared, as in `apply_glass_island_config`.
    stop_focus_timer();
    join_focus_thread();
    if let Ok(mut q) = event_queue().lock() {
        q.clear();
    }
    if let Ok(mut t) = timer_cell().lock() {
        *t = None;
    }
    if let Ok(mut m) = latest_media_cell().lock() {
        *m = None;
    }
    if let Ok(mut cb) = notif_click_cb_cell().lock() {
        *cb = None;
    }
    if let Ok(mut tcb) = timer_cmd_cb_cell().lock() {
        *tcb = None;
    }
    if let Ok(mut tr) = transfer_cell().lock() {
        *tr = None;
    }
    if let Ok(mut bt) = bt_devices_cell().lock() {
        bt.clear();
    }
    if let Ok(mut sh) = shelf_cell().lock() {
        sh.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_dedups_caps_removes_and_clears() {
        let mut items = Vec::new();
        let mut paths = vec![
            r"C:\Temp\Song.mp3".to_string(),
            r"c:\temp\song.mp3".to_string(),
            "   ".to_string(),
        ];
        for i in 0..20 {
            paths.push(format!(r"C:\Temp\File_{i}.txt"));
        }
        let added = add_paths_to_shelf_vec(&mut items, &paths, ISLAND_SHELF_MAX_ITEMS);
        assert_eq!(added, ISLAND_SHELF_MAX_ITEMS);
        assert_eq!(items.len(), ISLAND_SHELF_MAX_ITEMS);
        assert_eq!(items[0].name, "Song.mp3");

        assert!(remove_path_from_shelf_vec(&mut items, r"C:\TEMP\SONG.MP3"));
        assert!(!remove_path_from_shelf_vec(&mut items, r"C:\Temp\Nope.txt"));
        assert_eq!(items.len(), ISLAND_SHELF_MAX_ITEMS - 1);

        items.clear();
        assert!(items.is_empty());
    }

    #[test]
    fn device_card_respects_show_devices_config() {
        let mut cfg = GlassIslandConfig::default();
        assert!(should_emit_device_card(&cfg));
        cfg.show_devices = false;
        assert!(!should_emit_device_card(&cfg));
    }

    #[test]
    fn island_priority_queue_enforces_p0_to_p3_preemption_order() {
        let mut q = IslandPriorityQueue::new();
        assert_eq!(q.effective(), IslandPriority::Idle);

        // P2 concurrent active wakes from Idle.
        assert_eq!(q.set_concurrent(true), IslandPriority::ConcurrentActive);

        // P1 transient flash preempts P2.
        assert!(q.set_transient(true));
        assert_eq!(q.effective(), IslandPriority::TransientFlash);

        // P1 auto-revert falls back cleanly to P2 (never drops concurrent state!).
        assert!(!q.set_transient(false));
        assert_eq!(q.effective(), IslandPriority::ConcurrentActive);

        // P3 user-expanded hub keeps focus and suppresses compact transient takeover.
        assert_eq!(q.set_expanded(true), IslandPriority::ExpandedHub);
        assert!(!q.set_transient(true));
        assert_eq!(q.effective(), IslandPriority::ExpandedHub);

        // P0 DragMagnet preempts everything immediately.
        assert_eq!(q.set_drag(true), IslandPriority::DragMagnet);
        assert_eq!(q.effective(), IslandPriority::DragMagnet);

        // Dropping finishes P0 and returns to Expanded Shelf tab.
        assert_eq!(q.set_drag(false), IslandPriority::ExpandedHub);
        q.set_transient(false);
        assert_eq!(q.set_expanded(false), IslandPriority::ConcurrentActive);
        assert_eq!(q.set_concurrent(false), IslandPriority::Idle);
    }

    #[test]
    fn top_edge_dwell_requires_120ms_unless_forced_and_transform_matches_spec() {
        let (dy0, sx0, sy0, op0) = retracted_island_transform(0.0);
        assert!((dy0 + 16.0).abs() < 1e-4);
        assert!((sx0 - 0.70).abs() < 1e-4);
        assert!((sy0 - 0.45).abs() < 1e-4);
        assert!((op0 - 0.0).abs() < 1e-4);

        let (dy1, sx1, sy1, op1) = retracted_island_transform(1.0);
        assert!((dy1 - 0.0).abs() < 1e-4);
        assert!((sx1 - 1.0).abs() < 1e-4);
        assert!((sy1 - 1.0).abs() < 1e-4);
        assert!((op1 - 1.0).abs() < 1e-4);

        let mut d = TopEdgeDwellState::new();
        assert!(!d.update(true, 1000, false));
        assert_eq!(d.remaining_ms(1050), Some(70));
        assert!(!d.update(true, 1119, false));
        assert!(d.update(true, 1120, false));
        assert!(d.is_woken());

        // Leaving before 120ms cancels wake cleanly.
        assert!(!d.update(false, 1200, false));
        assert!(!d.update(true, 1300, false));
        assert!(!d.update(false, 1360, false));
        assert_eq!(d.remaining_ms(1360), None);

        // P0-P2 events force instant wake at 0ms.
        assert!(d.update(false, 1400, true));
    }
}

#[cfg(test)]
mod note_queue_tests {
    use super::*;

    fn note(id: u32) -> IslandNote {
        IslandNote {
            id,
            app_name: "App".into(),
            title: String::new(),
            body: String::new(),
        }
    }

    #[test]
    fn a_burst_is_shown_in_order_and_overflow_is_still_counted() {
        let mut q = IslandNoteQueue::default();
        let full = Duration::from_millis(5_000);
        assert_eq!(q.dwell(full), full);
        for id in 0..10 {
            q.push(note(id));
        }
        assert_eq!(q.header("App"), "App  +10");
        assert_eq!(q.dwell(full), Duration::from_millis(2_000));
        assert_eq!(q.pop().map(|n| n.id), Some(2));
        q.resume_later(note(2));
        assert_eq!(q.pop().map(|n| n.id), Some(2));
        while q.pop().is_some() {}
        assert_eq!(q.header("App"), "App");
    }
}
