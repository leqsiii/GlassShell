pub mod alt_tab;
pub mod color_picker;
mod cursor_blur;
pub mod display_ddc;
mod focus_timer;
pub mod glass_island;
pub mod grab_move;
mod input_hooks;
mod layout_chord;
pub mod layout_indicator;
pub mod notif_banner;
pub mod quick_look;
pub mod screen_ruler;
pub mod spaces_editor;
pub mod spaces_snap;
pub mod toast;
pub mod win_key_hook;
pub mod window_tools;
mod wmi_brightness;

pub use alt_tab::{
    compute_grid_dims, destroy_alt_tab_switcher, reset_alt_tab_pending_open,
    set_alt_tab_fullscreen_suppressed, set_alt_tab_switcher_enabled, show_alt_tab_switcher,
    AltTabAction, AltTabOutcome, AltTabState, SwitcherEntry, WM_APP_ALT_TAB_OPEN,
};
pub use color_picker::{pick_screen_color_rgb_themed, show_color_picker, show_color_picker_themed};
pub use cursor_blur::{stop_cursor_blur, sync_cursor_blur};
pub use display_ddc::{
    get_ddc_brightness, get_ddc_brightness_state, invalidate_brightness_cache,
    list_display_brightness_infos, register_brightness_probe_listener, set_ddc_brightness,
    set_display_brightness_for_monitor, set_power_display_ddc_enabled, BrightnessState,
    DisplayBrightnessInfo,
};
pub use focus_timer::{
    focus_timer_active, set_focus_waker, take_focus_notice, toggle_focus_timer, FocusPhase,
};
pub use glass_core::SemanticBadgeTone;
pub use glass_island::{
    apply_glass_island_config, current_glass_island_config, destroy_glass_island,
    dispatch_glass_island_timer_command, drain_glass_island_events,
    fire_glass_island_notification_click, get_glass_island_bt_devices_snapshot,
    get_glass_island_timer_snapshot, get_glass_island_transfer_snapshot, glass_island_clock_24h,
    glass_island_dock_clearance, glass_island_flash_layout, glass_island_mixer_updated,
    glass_island_notify_bluetooth, glass_island_notify_level, glass_island_notify_power,
    glass_island_set_fullscreen_hidden, glass_island_shelf_add_paths, glass_island_shelf_items,
    glass_island_shelf_remove, glass_island_show_notification, glass_island_show_toast,
    glass_island_top_clearance, glass_island_update_media, glass_island_update_media_info,
    is_glass_island_animating, is_glass_island_enabled, latest_glass_island_media,
    register_glass_island_standalone_hwnd, register_glass_island_topbar_hwnd,
    retracted_island_transform, sanitize_layout_tag, set_glass_island_bt_devices_snapshot,
    set_glass_island_config_snapshot, set_glass_island_dock_clearance,
    set_glass_island_notification_callback, set_glass_island_standalone_active,
    set_glass_island_timer_command_callback, set_glass_island_timer_snapshot,
    set_glass_island_top_clearance, set_glass_island_transfer_snapshot, set_glass_island_wake_hwnd,
    step_glass_island_frame, IslandBluetoothCard, IslandEvent, IslandLevelCard, IslandNote,
    IslandNoteQueue, IslandPowerCard, IslandPriority, IslandPriorityQueue, IslandShelfItem,
    IslandTimerCommand, IslandTimerSnapshot, IslandToast, IslandTransferSnapshot,
    TopEdgeDwellState, ISLAND_SHELF_MAX_ITEMS, TOP_EDGE_DWELL_MS, TOP_EDGE_ZONE_DIP,
    WM_APP_ISLAND_EVENT,
};
pub use grab_move::set_grab_move_enabled;
pub use input_hooks::{reinstall_input_hooks, shutdown_input_hooks};
pub use layout_indicator::{
    apply_layout_indicator_config, destroy_layout_indicator, is_layout_indicator_animating,
    report_banner_obstacle, schedule_layout_check, set_layout_change_callback,
    set_layout_indicator_fullscreen_hidden, step_layout_indicator_frame, BannerObstacleSource,
    LayoutIndicatorConfig, WM_APP_CHECK_LAYOUT, WM_APP_LAYOUT_OBSTACLES,
};
/// The vector icon of a status kind, shared by the banner and both Islands.
pub fn draw_status_icon(
    surface: &glass_gfx::GfxSurface,
    kind: StatusEventKind,
    (cx, cy): (f32, f32),
    size: f32,
    color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
    title: &str,
) {
    notif_banner::draw_status_kind_icon(surface, kind, cx, cy, size, color, title, false);
}

pub use notif_banner::{
    align_card_x, apply_generation_guard, banner_surface_and_ink, clear_app_notification_banners,
    compute_status_pill_width_dip, destroy_notification_banners, dismiss_action_offer_banner,
    dropped_invalid_banner_count, handle_banner_display_change, handle_banner_session_lock,
    is_notification_banners_animating, is_valid_card_click, resolve_status_semantic_tone,
    set_notification_banner_callbacks, set_notification_banner_click_info_callback,
    set_notification_banner_fullscreen_hidden, show_action_offer_banner, show_notification_banner,
    show_notification_banner_ex, show_status_banner, step_notification_banners_frame,
    update_notification_banner_style, validate_card_payload, ActionOfferRequest, BannerClickInfo,
    BannerPayload, CooldownPoolState, StatusBannerRequest,
};
pub use quick_look::{
    close_quick_look, destroy_quick_look, handle_quick_look_ready, handle_quick_look_space_trigger,
    set_quick_look_enabled, WM_APP_QUICK_LOOK_READY, WM_APP_QUICK_LOOK_SPACE,
};
pub use screen_ruler::{show_screen_ruler, show_screen_ruler_themed};
pub use spaces_editor::{
    add_floating_zone, apply_zone_drag, delete_zone, hit_test_zone_handle, show_spaces_grid_editor,
    snap_norm_05, split_zone_horizontal, split_zone_vertical, DragHandle, SpacesEditorOutcome,
};
pub use spaces_snap::{
    destroy_spaces_snap, find_hovered_zone, should_activate_snap_overlay, spaces_snap_on_drag_end,
    spaces_snap_on_drag_start, sync_spaces_snap_config,
};
pub use toast::{
    current_routing_context, default_status_dwell_ms, destroy_hud_toast, emit_bluetooth_status,
    emit_level_status, emit_power_status, emit_system_status, emit_system_status_with_tone,
    is_hud_toast_animating, resolve_notification_route, set_notification_routing_config,
    set_overlay_wake_hwnd, show_hud_toast, show_hud_toast_themed, show_update_offer_toast_themed,
    show_update_toast_themed, step_hud_toast_frame, wake_overlay_frame_clock, NotificationChannel,
    NotificationRouteTarget, RoutingContext, StatusEventKind, StatusNoticePayload,
};

/// Returns `true` ONLY while any powertools overlay (Glass Banners, Layout Indicator, or
/// bottom-center HUD fallback pill) has an active animation. Disarms completely -> 0% idle CPU.
pub fn is_overlays_animating() -> bool {
    is_notification_banners_animating()
        || is_layout_indicator_animating()
        || is_hud_toast_animating()
        || quick_look::is_quick_look_morphing()
}

/// Steps all active powertools overlays by one display-synced frame.
pub fn step_overlays_frame() -> bool {
    let mut still = false;
    if is_notification_banners_animating() {
        still |= step_notification_banners_frame();
    }
    if is_layout_indicator_animating() {
        still |= step_layout_indicator_frame();
    }
    if is_hud_toast_animating() {
        still |= step_hud_toast_frame();
    }
    still |= quick_look::step_quick_look_frame();
    still
}
pub use win_key_hook::{
    cancel_pending_win_key_tap, destroy_win_key_hook, eval_win_key_event,
    set_win_key_fullscreen_suppressed, set_win_key_menu_enabled, set_win_key_session_locked,
    set_win_n_enabled, set_win_p_enabled, WinKeyAction, WinKeyEventInput, WinKeyState,
    WM_APP_WIN_KEY_MENU, WM_APP_WIN_N, WM_APP_WIN_P,
};
pub use window_tools::{
    center_active_window, cycle_same_app_windows, forget_centered_window, is_awake_enabled,
    is_center_window_enabled, light_switch_current_dark, light_switch_should_be_dark,
    maybe_auto_center_window, paste_plain_text, set_awake_enabled, set_center_window_enabled,
    snap_active_window, toggle_always_on_top, SnapZone,
};

use glass_core::{PowerToolsConfig, ThemeConfig, UiLang};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, SendInput, UnregisterHotKey, HOT_KEY_MODIFIERS, INPUT,
    INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN, VIRTUAL_KEY, VK_1, VK_2, VK_3, VK_C, VK_DOWN, VK_LCONTROL, VK_LEFT,
    VK_LMENU, VK_LSHIFT, VK_LWIN, VK_M, VK_OEM_3, VK_RCONTROL, VK_RIGHT, VK_RMENU, VK_RSHIFT,
    VK_RWIN, VK_T, VK_UP, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, IsWindow, PostMessageW, HHOOK, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, LLKHF_INJECTED,
    WM_APP, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Custom window message posted asynchronously when the fallback keyboard hook matches a
/// PowerTools hotkey chord that Windows/Explorer had already reserved via `RegisterHotKey`.
pub const WM_APP_POWERTOOL_HOTKEY: u32 = WM_APP + 240;

const HK_ALWAYS_ON_TOP: i32 = 9101;
const HK_COLOR_PICKER: i32 = 9102;
const HK_WINDOW_HOPPER: i32 = 9103;
const HK_PLAIN_PASTE: i32 = 9104;
const HK_SCREEN_RULER: i32 = 9105;
const HK_CENTER_WINDOW: i32 = 9106;
const HK_SNAP_LEFT: i32 = 9110;
const HK_SNAP_RIGHT: i32 = 9111;
const HK_SNAP_UP: i32 = 9112;
const HK_SNAP_DOWN: i32 = 9113;
const HK_SNAP_CENTER: i32 = 9114;
const HK_SNAP_T1: i32 = 9115;
const HK_SNAP_T2: i32 = 9116;
const HK_SNAP_T3: i32 = 9117;

/// Physical scan code of the key directly below Esc (`~ / ` on US, `Ё` on RU, `^` on DE, etc.).
const SCANCODE_GRAVE_KEY: u32 = 0x29;
/// Safety expiry for held-key anti-repeat debounce so a missed `WM_KEYUP` (e.g. elevated window
/// or modal overlay taking focus) can never permanently wedge a hotkey.
const HELD_KEY_EXPIRY_MS: u128 = 380;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FallbackHotkey {
    id: i32,
    need_win: bool,
    need_ctrl: bool,
    need_alt: bool,
    need_shift: bool,
    vk: u32,
    /// Optional physical scan code match (used for layout-independent `Alt + \`` Window Hopper).
    scan_code: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ModifierSnapshot {
    win: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

fn match_fallback_hotkey(
    list: &[FallbackHotkey],
    vk: u32,
    scan_code: u32,
    mods: ModifierSnapshot,
) -> Option<FallbackHotkey> {
    list.iter().copied().find(|hk| {
        let key_ok = hk.vk == vk || hk.scan_code.map(|want| want == scan_code).unwrap_or(false);
        key_ok
            && hk.need_win == mods.win
            && hk.need_ctrl == mods.ctrl
            && hk.need_alt == mods.alt
            && hk.need_shift == mods.shift
    })
}

fn is_held_key_active(held: Option<(u32, Instant)>, vk: u32, now: Instant) -> bool {
    match held {
        Some((held_vk, since)) if held_vk == vk => {
            now.saturating_duration_since(since).as_millis() < HELD_KEY_EXPIRY_MS
        }
        _ => false,
    }
}

/// Emits an unassigned virtual key (`0xE8`) down+up so releasing `Win` never pops the Windows
/// Start Menu and releasing `Alt` never focuses the foreground app's menu bar after our hook
/// swallows a chord. Marked `LLKHF_INJECTED` by Windows so `pt_kb_ll_proc` ignores it.
pub(crate) unsafe fn send_modifier_menu_mask() {
    let mask_vk = VIRTUAL_KEY(0xE8);
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: mask_vk,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: mask_vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
}

#[inline]
unsafe fn vk_is_down(vk: VIRTUAL_KEY) -> bool {
    (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0
}

// Written by the UI thread, read by the hook thread (`try_lock` there: never block input).
static PT_FALLBACK_KEYS: Mutex<Vec<FallbackHotkey>> = Mutex::new(Vec::new());
static PT_HELD_KEY: Mutex<Option<(u32, Instant)>> = Mutex::new(None);
static PT_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn pt_kb_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if code >= 0 && lparam.0 != 0 {
            let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            if (info.flags.0 & LLKHF_INJECTED.0) == 0 {
                let msg = wparam.0 as u32;
                let vk = info.vkCode;
                let sc = info.scanCode;
                if msg == WM_KEYUP || msg == WM_SYSKEYUP {
                    if let Ok(mut g) = PT_HELD_KEY.try_lock() {
                        if g.map(|(held_vk, _)| held_vk == vk).unwrap_or(false) {
                            *g = None;
                        }
                    }
                } else if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                    let now = Instant::now();
                    let already_held = PT_HELD_KEY
                        .try_lock()
                        .map(|g| is_held_key_active(*g, vk, now))
                        .unwrap_or(false);
                    if !already_held {
                        let win = vk_is_down(VK_LWIN) || vk_is_down(VK_RWIN);
                        let lctrl = vk_is_down(VK_LCONTROL);
                        let rctrl = vk_is_down(VK_RCONTROL);
                        let lalt = vk_is_down(VK_LMENU);
                        let ralt = vk_is_down(VK_RMENU);
                        let alt = lalt || ralt || ((info.flags.0 & LLKHF_ALTDOWN.0) != 0);
                        // On European/Ukrainian/Russian layouts, Right Alt (AltGr) synthesizes
                        // LCtrl+RAlt; avoid treating AltGr as Ctrl unless RCtrl is also pressed.
                        let is_altgr = ralt && lctrl && !rctrl;
                        let ctrl = if is_altgr { false } else { lctrl || rctrl };
                        let shift = vk_is_down(VK_LSHIFT) || vk_is_down(VK_RSHIFT);

                        let mods = ModifierSnapshot {
                            win,
                            ctrl,
                            alt,
                            shift,
                        };
                        let matched = PT_FALLBACK_KEYS
                            .try_lock()
                            .ok()
                            .and_then(|list| match_fallback_hotkey(&list, vk, sc, mods));

                        if let Some(hk) = matched {
                            win_key_hook::cancel_pending_win_key_tap();
                            if let Ok(mut g) = PT_HELD_KEY.try_lock() {
                                *g = Some((vk, now));
                            }
                            if hk.need_win || hk.need_alt {
                                send_modifier_menu_mask();
                            }
                            let raw_hwnd = PT_TARGET_HWND.load(Ordering::Acquire);
                            if raw_hwnd != 0 {
                                let target = HWND(raw_hwnd as *mut _);
                                if IsWindow(target).as_bool() {
                                    let _ = PostMessageW(
                                        target,
                                        WM_APP_POWERTOOL_HOTKEY,
                                        WPARAM(hk.id as usize),
                                        LPARAM(0),
                                    );
                                }
                            }
                            return LRESULT(1);
                        }
                    }
                }
            }
        }
        CallNextHookEx(HHOOK::default(), code, wparam, lparam)
    }))
    .unwrap_or_else(|_| CallNextHookEx(HHOOK::default(), code, wparam, lparam))
}

fn sync_fallback_keyboard_hook(target_hwnd: HWND, entries: Vec<FallbackHotkey>) {
    PT_TARGET_HWND.store(target_hwnd.0 as isize, Ordering::Release);
    let need_hook = !entries.is_empty() && !target_hwnd.0.is_null();
    *PT_FALLBACK_KEYS
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = entries;
    *PT_HELD_KEY.lock().unwrap_or_else(PoisonError::into_inner) = None;
    input_hooks::set(
        input_hooks::Slot::Fallback,
        need_hook.then_some(pt_kb_ll_proc as input_hooks::HookProc),
    );
}

/// Manages all optional PowerTools modules.
/// Only registers hotkeys / hooks for modules explicitly enabled in Settings (0% overhead when OFF).
pub struct PowerToolsManager {
    target_hwnd: HWND,
    registered_hotkeys: Vec<i32>,
    fallback_hotkeys: Vec<FallbackHotkey>,
    config: PowerToolsConfig,
}

impl PowerToolsManager {
    pub fn new(config: PowerToolsConfig) -> Self {
        Self::new_with_hwnd(HWND::default(), config)
    }

    pub fn new_with_hwnd(target_hwnd: HWND, config: PowerToolsConfig) -> Self {
        let mut mgr = Self {
            target_hwnd,
            registered_hotkeys: Vec::new(),
            fallback_hotkeys: Vec::new(),
            config: PowerToolsConfig::default(),
        };
        mgr.apply_config(config);
        mgr
    }

    fn reg_hk(&mut self, id: i32, mods: HOT_KEY_MODIFIERS, vk: u32, scan_code: Option<u32>) {
        // For layout-independent scan-code hotkeys (like Alt+` / Alt+Ё), register via the
        // lightweight fallback hook directly when a target HWND is present so it works on all
        // keyboard layouts without depending on VK_OEM_3.
        let need_win = (mods.0 & MOD_WIN.0) != 0;
        let need_ctrl = (mods.0 & MOD_CONTROL.0) != 0;
        let need_alt = (mods.0 & MOD_ALT.0) != 0;
        let need_shift = (mods.0 & MOD_SHIFT.0) != 0;

        if scan_code.is_some() && !self.target_hwnd.0.is_null() {
            self.fallback_hotkeys.push(FallbackHotkey {
                id,
                need_win,
                need_ctrl,
                need_alt,
                need_shift,
                vk,
                scan_code,
            });
            return;
        }

        unsafe {
            if RegisterHotKey(self.target_hwnd, id, mods | MOD_NOREPEAT, vk).is_ok() {
                self.registered_hotkeys.push(id);
            } else if !self.target_hwnd.0.is_null() {
                // Windows Explorer / another app already reserved this chord (common on Win 11
                // for Win+Shift+M, Win+Alt+Up/Down/1-3, Win+Shift+C). Fall back to WH_KEYBOARD_LL.
                self.fallback_hotkeys.push(FallbackHotkey {
                    id,
                    need_win,
                    need_ctrl,
                    need_alt,
                    need_shift,
                    vk,
                    scan_code,
                });
            }
        }
    }

    fn unregister_all(&mut self) {
        unsafe {
            for id in self.registered_hotkeys.drain(..) {
                let _ = UnregisterHotKey(self.target_hwnd, id);
            }
        }
        self.fallback_hotkeys.clear();
        sync_fallback_keyboard_hook(self.target_hwnd, Vec::new());
    }

    pub fn apply_config(&mut self, cfg: PowerToolsConfig) {
        self.unregister_all();

        // 1. Awake (zero-CPU execution state)
        set_awake_enabled(cfg.awake);

        // 2. Grab & Move (low-level mouse hook installed ONLY when enabled)
        set_grab_move_enabled(cfg.grab_and_move);

        // 3. Power Display DDC/CI external monitor probing
        set_power_display_ddc_enabled(cfg.power_display);

        // 3.5 Optional DPAPI Clipboard History listener (0 threads/hooks when OFF)
        glass_win_shell::set_clipboard_history_enabled(cfg.clipboard_history);

        // 3.6 Optional Quick Look Space preview hook (0 threads/hooks when OFF)
        set_quick_look_enabled(cfg.quick_look, self.target_hwnd);

        // 3.7 Optional Center Window auto-centering tracker (0 overhead when OFF)
        set_center_window_enabled(cfg.center_window);

        // 3.8 Opt-in custom Alt+Tab live DWM window switcher (default OFF -> zero hooks!)
        set_alt_tab_switcher_enabled(cfg.alt_tab_switcher, self.target_hwnd);

        // 4. Hotkey-driven utilities (registered ONLY when enabled!)
        if cfg.always_on_top {
            self.reg_hk(HK_ALWAYS_ON_TOP, MOD_WIN | MOD_CONTROL, VK_T.0 as u32, None);
        }
        if cfg.color_picker {
            self.reg_hk(HK_COLOR_PICKER, MOD_WIN | MOD_SHIFT, VK_C.0 as u32, None);
        }
        if cfg.window_hopper {
            self.reg_hk(
                HK_WINDOW_HOPPER,
                MOD_ALT,
                VK_OEM_3.0 as u32,
                Some(SCANCODE_GRAVE_KEY),
            );
        }
        if cfg.plain_text_paste {
            self.reg_hk(
                HK_PLAIN_PASTE,
                MOD_WIN | MOD_CONTROL | MOD_ALT,
                VK_V.0 as u32,
                None,
            );
        }
        if cfg.screen_ruler {
            self.reg_hk(HK_SCREEN_RULER, MOD_WIN | MOD_SHIFT, VK_M.0 as u32, None);
        }
        if cfg.center_window {
            self.reg_hk(
                HK_CENTER_WINDOW,
                MOD_WIN | MOD_CONTROL | MOD_ALT,
                VK_C.0 as u32,
                None,
            );
        }
        if cfg.fancy_zones {
            let m = MOD_WIN | MOD_ALT;
            self.reg_hk(HK_SNAP_LEFT, m, VK_LEFT.0 as u32, None);
            self.reg_hk(HK_SNAP_RIGHT, m, VK_RIGHT.0 as u32, None);
            self.reg_hk(HK_SNAP_UP, m, VK_UP.0 as u32, None);
            self.reg_hk(HK_SNAP_DOWN, m, VK_DOWN.0 as u32, None);
            self.reg_hk(HK_SNAP_CENTER, m, VK_C.0 as u32, None);
            self.reg_hk(HK_SNAP_T1, m, VK_1.0 as u32, None);
            self.reg_hk(HK_SNAP_T2, m, VK_2.0 as u32, None);
            self.reg_hk(HK_SNAP_T3, m, VK_3.0 as u32, None);
        }

        // Only install WH_KEYBOARD_LL if at least one enabled hotkey needed fallback (0 hooks when OFF)
        sync_fallback_keyboard_hook(self.target_hwnd, self.fallback_hotkeys.clone());

        self.config = cfg;
    }

    /// Handles a `WM_HOTKEY` ID if it belongs to PowerTools. Returns `true` if handled.
    pub fn handle_hotkey(&self, id: i32, dark_mode: bool, lang: UiLang) -> bool {
        let theme = glass_core::ThemeConfig {
            dark_mode,
            ..glass_core::ThemeConfig::default()
        };
        self.handle_hotkey_themed(id, &theme, lang)
    }

    /// Handles a `WM_HOTKEY` ID using the full [`glass_core::ThemeConfig`] design tokens.
    pub fn handle_hotkey_themed(&self, id: i32, theme: &ThemeConfig, lang: UiLang) -> bool {
        dispatch_hotkey_with_config(id, &self.config, theme, lang)
    }

    /// Evaluates Light Switch schedule; returns `Some(desired_dark_mode)` if a theme switch is needed.
    pub fn check_light_switch(&self, current_dark_mode: bool) -> Option<bool> {
        if !self.config.light_switch {
            return None;
        }
        let desired = light_switch_current_dark(
            self.config.light_switch_day_hour,
            self.config.light_switch_night_hour,
        );
        if desired != current_dark_mode {
            Some(desired)
        } else {
            None
        }
    }
}

/// Dispatches a PowerTools hotkey ID directly against a read-only [`PowerToolsConfig`] snapshot.
/// Allows live hotkey execution even while non-blocking modal dialogs (such as Settings) are open.
pub fn dispatch_hotkey_with_config(
    id: i32,
    cfg: &PowerToolsConfig,
    theme: &ThemeConfig,
    lang: UiLang,
) -> bool {
    match id {
        HK_ALWAYS_ON_TOP if cfg.always_on_top => {
            toggle_always_on_top(theme.dark_mode, lang);
            true
        }
        HK_COLOR_PICKER if cfg.color_picker => {
            show_color_picker_themed(theme, lang);
            true
        }
        HK_WINDOW_HOPPER if cfg.window_hopper => {
            cycle_same_app_windows(theme.dark_mode, lang);
            true
        }
        HK_PLAIN_PASTE if cfg.plain_text_paste => {
            paste_plain_text(theme.dark_mode, lang);
            true
        }
        HK_SCREEN_RULER if cfg.screen_ruler => {
            show_screen_ruler_themed(theme, lang);
            true
        }
        HK_CENTER_WINDOW if cfg.center_window => {
            center_active_window(theme.dark_mode, lang);
            true
        }
        HK_SNAP_LEFT if cfg.fancy_zones => {
            snap_active_window(SnapZone::LeftHalf, theme.dark_mode, lang);
            true
        }
        HK_SNAP_RIGHT if cfg.fancy_zones => {
            snap_active_window(SnapZone::RightHalf, theme.dark_mode, lang);
            true
        }
        HK_SNAP_UP if cfg.fancy_zones => {
            snap_active_window(SnapZone::TopHalf, theme.dark_mode, lang);
            true
        }
        HK_SNAP_DOWN if cfg.fancy_zones => {
            snap_active_window(SnapZone::BottomHalf, theme.dark_mode, lang);
            true
        }
        HK_SNAP_CENTER if cfg.fancy_zones => {
            snap_active_window(SnapZone::CenterFocus, theme.dark_mode, lang);
            true
        }
        HK_SNAP_T1 if cfg.fancy_zones => {
            snap_active_window(SnapZone::LeftThird, theme.dark_mode, lang);
            true
        }
        HK_SNAP_T2 if cfg.fancy_zones => {
            snap_active_window(SnapZone::CenterThird, theme.dark_mode, lang);
            true
        }
        HK_SNAP_T3 if cfg.fancy_zones => {
            snap_active_window(SnapZone::RightThird, theme.dark_mode, lang);
            true
        }
        _ => false,
    }
}

impl Drop for PowerToolsManager {
    fn drop(&mut self) {
        self.unregister_all();
        set_awake_enabled(false);
        set_grab_move_enabled(false);
        stop_cursor_blur();
        set_center_window_enabled(false);
        destroy_alt_tab_switcher();
        glass_win_shell::set_clipboard_history_enabled(false);
        destroy_quick_look();
        destroy_hud_toast();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn fallback_hotkey_matches_scan_code_across_layouts_and_checks_modifiers() {
        let entries = vec![
            FallbackHotkey {
                id: HK_WINDOW_HOPPER,
                need_win: false,
                need_ctrl: false,
                need_alt: true,
                need_shift: false,
                vk: VK_OEM_3.0 as u32,
                scan_code: Some(SCANCODE_GRAVE_KEY),
            },
            FallbackHotkey {
                id: HK_SCREEN_RULER,
                need_win: true,
                need_ctrl: false,
                need_alt: false,
                need_shift: true,
                vk: VK_M.0 as u32,
                scan_code: None,
            },
        ];

        // Non-US layout produces a different VK for the grave key, but same physical scan code 0x29.
        let m_alt = ModifierSnapshot {
            win: false,
            ctrl: false,
            alt: true,
            shift: false,
        };
        assert_eq!(
            match_fallback_hotkey(&entries, 0xDC, SCANCODE_GRAVE_KEY, m_alt).map(|h| h.id),
            Some(HK_WINDOW_HOPPER)
        );
        assert_eq!(
            match_fallback_hotkey(
                &entries,
                0xDC,
                SCANCODE_GRAVE_KEY,
                ModifierSnapshot {
                    ctrl: true,
                    ..m_alt
                }
            ),
            None
        );

        let m_win_shift = ModifierSnapshot {
            win: true,
            ctrl: false,
            alt: false,
            shift: true,
        };
        let matched = match_fallback_hotkey(&entries, VK_M.0 as u32, 0x32, m_win_shift);
        assert_eq!(matched.map(|h| h.id), Some(HK_SCREEN_RULER));
        assert!(matched.unwrap().need_win);
    }

    #[test]
    fn held_key_guard_expires_automatically_so_hotkeys_never_wedge() {
        let t0 = Instant::now();
        let held = Some((VK_M.0 as u32, t0));
        assert!(is_held_key_active(
            held,
            VK_M.0 as u32,
            t0 + Duration::from_millis(100)
        ));
        assert!(!is_held_key_active(
            held,
            VK_C.0 as u32,
            t0 + Duration::from_millis(100)
        ));
        assert!(!is_held_key_active(
            held,
            VK_M.0 as u32,
            t0 + Duration::from_millis(HELD_KEY_EXPIRY_MS as u64 + 10)
        ));
    }
}
