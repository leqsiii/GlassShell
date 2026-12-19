pub mod about;
pub mod draft;
pub mod first_run;
pub mod model;
pub mod search;
pub mod tabs;
pub mod whats_new_modal;

pub use about::{show_about_window, show_about_window_themed};
pub use first_run::show_first_run_setup;
pub use model::{SettingsOutcome, SettingsTab};
pub use whats_new_modal::{show_whats_new_modal, tab_from_id};

use crate::draft::{
    execute_apply_transaction, ApplyBackend, ApplyWorkerResult, SettingsDraftManager,
    SettingsSnapshot, SystemDraft,
};
use crate::model::{
    ControlAction, FocusTarget, HitControl, HoverTarget, PreviewModuleDrag, SettingsState,
    SidebarGroup, SliderKind, SliderTrack, UpdateUiStatus,
};
use crate::tabs::{
    render_tab_content, CONTENT_BOTTOM_PAD, CONTENT_TOP, FOOTER_H, HEADER_H, SIDE_W,
};
use glass_core::backup::{
    active_backups_dir, create_auto_backup, create_backup_zip, list_local_backups, restore_backup,
    BackupCategory,
};
use glass_core::diagnostics::export_diagnostics_zip;
use glass_core::footprint::{
    collect_system_footprint_full, export_manifest_to_path, save_manifest,
};
use glass_core::logging::set_log_level;
use glass_core::meta::{
    build_bug_report_url, APP_NAME, APP_VERSION, GITHUB_CHANGELOG_URL, GITHUB_DISCUSSIONS_URL,
    GITHUB_FEATURE_REQUEST_URL, GITHUB_RELEASES_URL,
};
use glass_core::paths;
use glass_core::updater::{load_update_history, ReleaseInfo, UpdateCheckResult};
use glass_core::{
    AppConfig, ConfigChangeSet, LogLevel, ModuleVisibility, NotificationBannerPosition, Spring,
    SpringConfig, TopBarModuleId, TopBarModulesConfig, TopBarZone, UiLang,
};
use glass_gfx::{
    color_with_alpha, dpi_from_wm_dpichanged, draw_apply_changes_bar_animated, draw_button,
    draw_floating_glass_pill, draw_focus_ring, draw_inset_row_divider, draw_mini_badge,
    draw_search_field, draw_specular_rim, draw_vec_balance, draw_vec_battery_glyph, draw_vec_bolt,
    draw_vec_control_center, draw_vec_display, draw_vec_dock_glyph, draw_vec_gear, draw_vec_lock,
    draw_vec_mirror, draw_vec_mixer_sliders, draw_vec_refresh, draw_vec_sun, draw_vec_theme,
    force_foreground_window, measure_apply_bar_rects, monitor_from_cursor,
    show_glass_popover_themed_rtl, wait_for_vblank_or_fallback, ActiveModalGuard, ApplyBarLabels,
    ApplyBarState, ButtonVariant, ControlState, DesignTokens, FontWeight, GfxSurface,
    GlassBackdropWindow, MotionTokens, PopoverAnchor, PopoverEntry, StatusTone, TextAlign,
};
use glass_win_shell::{
    apply_windows_taskbar_settings, check_for_updates_sync, clear_clipboard_history,
    detect_hardware_capabilities, detect_os_lang, generate_and_open_battery_report,
    get_battery_details, get_system_specs, is_autostart_enabled, is_desktop_context_menu_enabled,
    is_windows_dark_theme_enabled, open_battery_settings, open_folder_in_explorer,
    open_url_in_browser, open_windows_taskbar_settings, perform_safe_cleanup, pick_export_zip_path,
    pick_import_backup_path, read_windows_taskbar_settings, remove_all_registry_entries,
    reveal_file_in_explorer, set_autostart, set_battery_saver_threshold,
    set_desktop_context_menu_enabled, set_power_mode, set_screen_timeout_dc_minutes,
    set_sleep_timeout_dc_minutes, stage_portable_update, CleanupOptions, StagedUpdate,
    WindowsTaskbarSettings,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK,
    VK_CONTROL, VK_DOWN, VK_END, VK_ESCAPE, VK_F, VK_HOME, VK_LEFT, VK_MENU, VK_NEXT, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_S, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP, VK_Z,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowRect,
    LoadCursorW, MessageBoxW, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW,
    SendMessageW, SetWindowPos, ShowWindow, TranslateMessage, HMENU, HTCAPTION, HWND_TOPMOST,
    IDC_ARROW, IDYES, MB_ICONWARNING, MB_YESNO, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_SHOW, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCLBUTTONDOWN, WM_QUIT, WM_WINDOWPOSCHANGED, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_UPD_CHECK_DONE: u32 = WM_APP + 210;
const WM_APP_UPD_PROGRESS: u32 = WM_APP + 211;
const WM_APP_UPD_STAGE_DONE: u32 = WM_APP + 212;
const WM_APP_APPLY_DONE: u32 = WM_APP + 213;
const WM_APP_BATTERY_REPORT_DONE: u32 = WM_APP + 214;

static UPD_CHECK_MAILBOX: Mutex<Option<UpdateCheckResult>> = Mutex::new(None);
static UPD_PROGRESS_MAILBOX: Mutex<Option<(u64, u64)>> = Mutex::new(None);
static UPD_STAGE_MAILBOX: Mutex<Option<Result<StagedUpdate, String>>> = Mutex::new(None);
static APPLY_RESULT_MAILBOX: Mutex<Option<ApplyWorkerResult>> = Mutex::new(None);
static BATTERY_REPORT_MAILBOX: Mutex<Option<Option<std::path::PathBuf>>> = Mutex::new(None);
static DISCOVERED_UPDATE: Mutex<Option<ReleaseInfo>> = Mutex::new(None);

/// Stores a newly discovered release (e.g. from the background startup update check) so opening
/// Settings Center immediately displays it instead of resetting to `Idle`.
pub fn set_discovered_update(release: Option<ReleaseInfo>) {
    if let Ok(mut g) = DISCOVERED_UPDATE.lock() {
        *g = release;
    }
}

/// Returns the cached release discovered by the background update check, if any.
pub fn get_discovered_update() -> Option<ReleaseInfo> {
    DISCOVERED_UPDATE.lock().ok().and_then(|g| g.clone())
}

struct ScopedApplyCb {
    data: *mut (),
    call: unsafe fn(*mut (), &AppConfig, &ConfigChangeSet),
}

impl ScopedApplyCb {
    /// Invokes the callback stored in `slot` while temporarily taking ownership out of `slot`
    /// so any re-entrant invocation on this thread observes `None` and cannot create an
    /// aliasing `&mut F` (preventing mutable aliasing UB).
    fn invoke_guarded(
        slot: &RefCell<Option<ScopedApplyCb>>,
        cfg: &AppConfig,
        diff: &ConfigChangeSet,
    ) -> bool {
        let Some(cb) = slot.try_borrow_mut().ok().and_then(|mut g| g.take()) else {
            return false;
        };
        struct Restore<'a> {
            slot: &'a RefCell<Option<ScopedApplyCb>>,
            cb: Option<ScopedApplyCb>,
        }
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                if let Some(cb) = self.cb.take() {
                    if let Ok(mut g) = self.slot.try_borrow_mut() {
                        *g = Some(cb);
                    }
                }
            }
        }
        let restore = Restore { slot, cb: Some(cb) };
        if let Some(cb_ref) = restore.cb.as_ref() {
            // SAFETY: `cb` has been exclusively removed from `slot` for the duration of this call;
            // no re-entrant caller on this thread can obtain `&mut F` until `restore` drops.
            unsafe { (cb_ref.call)(cb_ref.data, cfg, diff) };
        }
        true
    }
}

unsafe fn call_scoped_apply_cb<F: FnMut(&AppConfig, &ConfigChangeSet)>(
    data: *mut (),
    cfg: &AppConfig,
    diff: &ConfigChangeSet,
) {
    let f = &mut *(data as *mut F);
    f(cfg, diff);
}

thread_local! {
    static SET_ST: RefCell<Option<SettingsState>> = const { RefCell::new(None) };
    static SET_REG: RefCell<bool> = const { RefCell::new(false) };
    static APPLY_CB: RefCell<Option<ScopedApplyCb>> = const { RefCell::new(None) };
}
static SET_OPEN: AtomicBool = AtomicBool::new(false);

fn notify_apply_cb(cfg: &AppConfig, diff: &ConfigChangeSet) {
    if !diff.any() {
        return;
    }
    APPLY_CB.with(|cell| {
        let _ = ScopedApplyCb::invoke_guarded(cell, cfg, diff);
    });
}

enum DeferredAction {
    ExportBackupZip(AppConfig),
    ImportBackupFile(AppConfig, BackupCategory),
    ExportDiagnostics(AppConfig),
    ExportManifest(glass_core::footprint::InstallationManifest),
    ResetDefaults,
    RunFirstRunSetup,
    ShowWhatsNewPopup,
    DeleteSpaceConfirmed(u64),
    ClearClipboardHistoryConfirmed,
    OpenNotifBannerPosPicker,
    CleanUninstall,
    NotifyLive(AppConfig, ConfigChangeSet),
}

fn draw_sidebar_tab_icon(
    surface: &GfxSurface,
    tab: SettingsTab,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
) {
    match tab {
        SettingsTab::General => {
            let _ = draw_vec_gear(surface, cx, cy, size, color);
        }
        SettingsTab::Dock => {
            let _ = draw_vec_dock_glyph(surface, cx, cy, size, color);
        }
        SettingsTab::Previews => {
            let _ = draw_vec_mirror(surface, cx, cy, size, color);
        }
        SettingsTab::TopBar => {
            let _ = draw_vec_control_center(surface, cx, cy, size, color);
        }
        SettingsTab::Spaces => {
            let _ = draw_vec_mirror(surface, cx, cy, size, color);
        }
        SettingsTab::Appearance => {
            let _ = draw_vec_theme(surface, cx, cy, size, color);
        }
        SettingsTab::Animations => {
            let _ = draw_vec_bolt(surface, cx, cy, size, color);
        }
        SettingsTab::Performance => {
            let _ = draw_vec_balance(surface, cx, cy, size, color);
        }
        SettingsTab::Battery => {
            let _ = draw_vec_battery_glyph(surface, cx, cy, size, color);
        }
        SettingsTab::PowerTools => {
            let _ = draw_vec_mixer_sliders(surface, cx, cy, size, color);
        }
        SettingsTab::NotificationsPrivacy => {
            let _ = draw_vec_sun(surface, cx, cy, size, color);
        }
        SettingsTab::BackupRestore => {
            let _ = draw_vec_refresh(surface, cx, cy, size, color, 0.0);
        }
        SettingsTab::FootprintCleanup => {
            let _ = draw_vec_lock(surface, cx, cy, size, color);
        }
        SettingsTab::UpdatesAbout => {
            let _ = draw_vec_display(surface, cx, cy, size, color);
        }
    }
}

fn draw_line(
    surface: &GfxSurface,
    text: &str,
    size: f32,
    weight: FontWeight,
    align: TextAlign,
    rtl: bool,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    if text.is_empty() {
        return;
    }
    let Ok(font) = surface.create_font_ex(size, weight, align, rtl) else {
        return;
    };
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        surface.d2d_ctx.DrawText(
            &wide,
            &font,
            &rect,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

impl SettingsState {
    fn current_snapshot(&self) -> SettingsSnapshot {
        SettingsSnapshot {
            config: self.config.clone(),
            topbar_modules: self.topbar_modules.clone(),
            system: SystemDraft::from_full_state(
                self.autostart_enabled,
                self.desktop_context_menu_enabled,
                self.win_taskbar,
                &self.battery,
            ),
        }
    }

    fn restore_snapshot(&mut self, snap: &SettingsSnapshot) {
        self.config = snap.config.clone();
        self.topbar_modules = snap.topbar_modules.clone();
        self.autostart_enabled = snap.system.autostart_enabled;
        self.desktop_context_menu_enabled = snap.system.desktop_context_menu_enabled;
        self.win_taskbar = snap.system.win_taskbar;
        snap.system.apply_to_battery(&mut self.battery);
        self.sync_backdrop_preview();
    }

    fn sync_committed_from_current(&mut self) -> (AppConfig, ConfigChangeSet) {
        let prev_cfg = self.draft_mgr.committed.config.clone();
        let prev_mods = self.draft_mgr.committed.topbar_modules.clone();
        let snap = self.current_snapshot();
        let mut diff = prev_cfg.diff(&snap.config);
        if prev_mods != snap.topbar_modules {
            diff.topbar_modules = true;
        }
        self.draft_mgr.commit_external(snap.clone());
        self.sync_backdrop_preview();
        (snap.config, diff)
    }

    fn on_draft_mutated(&mut self) {
        let lang = detect_os_lang(&self.config.general.language);
        let snap = self.current_snapshot();
        self.draft_mgr.sync_dirty_state(&snap, lang);
        self.sync_backdrop_preview();
    }

    fn sync_backdrop_preview(&self) {
        if let Some(ref bd) = self.backdrop {
            bd.set_blur_enabled(self.config.theme.blur_enabled, self.config.theme.dark_mode);
            if self.config.theme.blur_enabled {
                let mut rc = RECT::default();
                if unsafe { GetWindowRect(self.hwnd, &mut rc).is_ok() } {
                    let rad_px = (DesignTokens::from_theme(&self.config.theme).radii.window
                        * self.dpi
                        / 96.0)
                        .round() as i32;
                    bd.sync_rounded(
                        self.hwnd,
                        rc.left,
                        rc.top,
                        rc.right - rc.left,
                        rc.bottom - rc.top,
                        rad_px,
                    );
                }
            } else {
                bd.hide();
            }
        }
    }

    fn request_close(&mut self) {
        if self.draft_mgr.apply_state == ApplyBarState::Applying {
            return;
        }
        let snap = self.current_snapshot();
        if self.draft_mgr.is_dirty(&snap) {
            self.draft_mgr.close_confirm_open = true;
            self.draft_mgr.review_open = false;
        } else {
            self.closed = true;
        }
    }

    fn start_async_apply(&mut self) {
        struct WinApplyBackend;

        impl ApplyBackend for WinApplyBackend {
            fn save_config(&mut self, cfg: &AppConfig) -> Result<(), String> {
                cfg.save()
            }

            fn save_topbar_modules(&mut self, mods: &TopBarModulesConfig) -> Result<(), String> {
                mods.save_atomic()
            }

            fn set_autostart(&mut self, enabled: bool) -> Result<(), String> {
                set_autostart(enabled)?;
                let man = collect_system_footprint_full(
                    enabled,
                    glass_win_shell::has_app_registry_key(),
                    is_desktop_context_menu_enabled(),
                    None,
                );
                let _ = save_manifest(&man);
                Ok(())
            }

            fn set_desktop_context_menu(&mut self, enabled: bool) -> Result<(), String> {
                set_desktop_context_menu_enabled(enabled)?;
                let man = collect_system_footprint_full(
                    is_autostart_enabled(),
                    glass_win_shell::has_app_registry_key(),
                    enabled,
                    None,
                );
                let _ = save_manifest(&man);
                Ok(())
            }

            fn apply_windows_taskbar(
                &mut self,
                prev: &WindowsTaskbarSettings,
                next: &WindowsTaskbarSettings,
            ) -> Result<(), String> {
                apply_windows_taskbar_settings(prev, next)
            }

            fn set_power_mode(&mut self, mode: glass_win_shell::PowerMode) -> Result<(), String> {
                if set_power_mode(mode) {
                    Ok(())
                } else {
                    Err("power mode change failed".into())
                }
            }

            fn set_screen_timeout_dc(&mut self, min: u32) -> Result<(), String> {
                if set_screen_timeout_dc_minutes(min) {
                    Ok(())
                } else {
                    Err("screen timeout change failed".into())
                }
            }

            fn set_sleep_timeout_dc(&mut self, min: u32) -> Result<(), String> {
                if set_sleep_timeout_dc_minutes(min) {
                    Ok(())
                } else {
                    Err("sleep timeout change failed".into())
                }
            }

            fn set_battery_saver_threshold(&mut self, pct: u8) -> Result<(), String> {
                if set_battery_saver_threshold(pct) {
                    Ok(())
                } else {
                    Err("battery saver threshold change failed".into())
                }
            }
        }

        let snap = self.current_snapshot();
        let Some(payload) = self.draft_mgr.begin_apply(&snap) else {
            return;
        };
        self.status_msg.clear();
        self.render();
        let hwnd_raw = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let mut backend = WinApplyBackend;
            let res = execute_apply_transaction(&payload, &mut backend);
            if let Ok(mut g) = APPLY_RESULT_MAILBOX.lock() {
                *g = Some(res);
            }
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_APPLY_DONE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    fn refresh_footprint(&mut self) {
        self.autostart_enabled = is_autostart_enabled();
        self.desktop_context_menu_enabled = is_desktop_context_menu_enabled();
        self.manifest = collect_system_footprint_full(
            self.autostart_enabled,
            glass_win_shell::has_app_registry_key(),
            self.desktop_context_menu_enabled,
            None,
        );
        let _ = save_manifest(&self.manifest);
    }

    fn refresh_backups(&mut self) {
        self.local_backups = list_local_backups(&self.config);
    }

    fn refresh_battery_preserve_draft(&mut self) {
        let fresh = get_battery_details();
        let committed_sys = &mut self.draft_mgr.committed.system;
        self.battery.present = fresh.present;
        self.battery.percent = fresh.percent;
        self.battery.is_charging = fresh.is_charging;
        self.battery.ac_online = fresh.ac_online;
        self.battery.battery_saver = fresh.battery_saver;
        self.battery.remaining_secs = fresh.remaining_secs;
        if self.battery.power_mode == committed_sys.power_mode {
            self.battery.power_mode = fresh.power_mode;
            committed_sys.power_mode = fresh.power_mode;
        }
        if self.battery.screen_timeout_dc_min == committed_sys.screen_timeout_dc_min {
            self.battery.screen_timeout_dc_min = fresh.screen_timeout_dc_min;
            committed_sys.screen_timeout_dc_min = fresh.screen_timeout_dc_min;
        }
        if self.battery.sleep_timeout_dc_min == committed_sys.sleep_timeout_dc_min {
            self.battery.sleep_timeout_dc_min = fresh.sleep_timeout_dc_min;
            committed_sys.sleep_timeout_dc_min = fresh.sleep_timeout_dc_min;
        }
        if self.battery.battery_saver_threshold == committed_sys.battery_saver_threshold {
            self.battery.battery_saver_threshold = fresh.battery_saver_threshold;
            committed_sys.battery_saver_threshold = fresh.battery_saver_threshold;
        }
    }

    fn sync_legacy_topbar_flags_from_modules(&mut self) {
        let on = |id: TopBarModuleId| self.topbar_modules.mode_of(id) != ModuleVisibility::Hidden;
        self.config.topbar.show_clock = on(TopBarModuleId::Clock);
        self.config.topbar.show_display_icon = on(TopBarModuleId::Display);
        self.config.topbar.show_bluetooth = on(TopBarModuleId::Bluetooth);
        self.config.topbar.show_microphone = on(TopBarModuleId::Microphone);
        self.config.topbar.show_system_tray = on(TopBarModuleId::SystemTray);
        self.config.topbar.show_keyboard_layout = on(TopBarModuleId::KeyboardLayout);
        self.config.topbar.show_battery = on(TopBarModuleId::Battery);
        self.config.topbar.show_volume = on(TopBarModuleId::Volume);
        self.config.topbar.show_search_button = on(TopBarModuleId::Search);
        self.config.topbar.show_control_center = on(TopBarModuleId::ControlCenter);
        self.config.topbar.clock_centered = self.topbar_modules.is_clock_centered();
        self.config.topbar.weather.enabled = on(TopBarModuleId::Weather);
        self.config.media.show_in_topbar = on(TopBarModuleId::MediaPlayer);
        self.on_draft_mutated();
    }

    fn update_slider_from_x(&mut self, kind: SliderKind, left: f32, right: f32, x: f32, rtl: bool) {
        let raw_t = ((x - left) / (right - left).max(1.0)).clamp(0.0, 1.0);
        let t = if rtl { 1.0 - raw_t } else { raw_t };
        let (min, max) = kind.range();
        let val = min + (max - min) * t;
        let old_val = kind.read(&self.config, &self.battery);
        kind.write(&mut self.config, &mut self.battery, val);
        let new_val = kind.read(&self.config, &self.battery);
        if (new_val - old_val).abs() > f32::EPSILON {
            self.on_draft_mutated();
            self.render();
        }
    }

    fn hit_test_hover(&self, x: f32, y: f32) -> HoverTarget {
        for &(id, _, r) in self.preview_chip_rects.iter().rev() {
            if x >= r.left && x <= r.right && y >= r.top && y <= r.bottom {
                return HoverTarget::PreviewChip(id);
            }
        }
        hit_test_hover_rects(
            x,
            y,
            self.scrollbar_rect,
            &self.controls,
            &self.sliders,
            &self.module_row_rects,
        )
    }

    fn rebuild_focus_targets(&mut self) {
        self.focus_targets.clear();
        for (i, c) in self.controls.iter().enumerate() {
            if c.focusable {
                self.focus_targets.push(FocusTarget::Control(i));
            }
        }
        for i in 0..self.sliders.len() {
            self.focus_targets.push(FocusTarget::Slider(i));
        }
        if let Some(idx) = self.focus_idx {
            if self.focus_targets.is_empty() {
                self.focus_idx = None;
            } else if idx >= self.focus_targets.len() {
                self.focus_idx = Some(self.focus_targets.len() - 1);
            }
        }
    }

    fn focused_target(&self) -> Option<FocusTarget> {
        if !self.kb_nav {
            return None;
        }
        self.focus_idx
            .and_then(|idx| self.focus_targets.get(idx).copied())
    }

    fn render(&mut self) {
        let jump_scroll = self.render_pass();
        if let Some(target_abs_y) = jump_scroll {
            self.pending_scroll_to_setting = None;
            self.snap_scroll((target_abs_y - 18.0).clamp(0.0, self.max_scroll));
            let _ = self.render_pass();
        } else if self.pending_scroll_to_setting.is_some() {
            self.pending_scroll_to_setting = None;
        }
    }

    fn render_pass(&mut self) -> Option<f32> {
        self.controls.clear();
        self.sliders.clear();
        self.scrollbar_rect = None;

        let tokens = DesignTokens::from_theme(&self.config.theme);
        let lang = detect_os_lang(&self.config.general.language);
        let rtl = lang.is_rtl();
        let focused_target = self.focused_target();

        let (side_x0, side_x1, cx0, cx1) = if rtl {
            let sx0 = self.w - SIDE_W;
            let sx1 = self.w - 2.0;
            (sx0, sx1, 22.0, sx0 - 22.0)
        } else {
            let sx0 = 2.0;
            let sx1 = SIDE_W;
            (sx0, sx1, SIDE_W + 22.0, self.w - 22.0)
        };
        let sep_x = if rtl { side_x0 } else { side_x1 };

        let frame = self.surface.begin_frame_guard();
        let full_bounds = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: self.w,
            bottom: self.h,
        };
        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        let _open_layer = self.surface.push_opacity_layer(open_t, full_bounds);
        let jump_target_y = unsafe {
            let ctx = &self.surface.d2d_ctx;
            let mut root_prev_xform = Matrix3x2::identity();
            let has_open_offset = open_t < 0.999;
            if has_open_offset {
                ctx.GetTransform(&mut root_prev_xform);
                let dy = 8.0 * (1.0 - open_t);
                ctx.SetTransform(&(Matrix3x2::translation(0.0, dy) * root_prev_xform));
            }
            let Ok(bg_b) = self.surface.get_or_create_brush(tokens.bg_primary) else {
                if has_open_offset {
                    ctx.SetTransform(&root_prev_xform);
                }
                return None;
            };
            let Ok(side_b) = self.surface.get_or_create_brush(tokens.sidebar_backdrop) else {
                if has_open_offset {
                    ctx.SetTransform(&root_prev_xform);
                }
                return None;
            };
            let Ok(border_b) = self.surface.get_or_create_brush(tokens.border) else {
                if has_open_offset {
                    ctx.SetTransform(&root_prev_xform);
                }
                return None;
            };
            let Ok(div_b) = self.surface.get_or_create_brush(tokens.divider) else {
                if has_open_offset {
                    ctx.SetTransform(&root_prev_xform);
                }
                return None;
            };
            let Ok(hover_b) = self.surface.get_or_create_brush(tokens.surface_hover) else {
                if has_open_offset {
                    ctx.SetTransform(&root_prev_xform);
                }
                return None;
            };

            let outer = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 2.0,
                    top: 2.0,
                    right: self.w - 2.0,
                    bottom: self.h - 2.0,
                },
                radiusX: tokens.radii.window,
                radiusY: tokens.radii.window,
            };
            // Single-layer non-overlapping backdrop fills (zero alpha stacking between sidebar & content).
            let (side_clip, main_clip) = if rtl {
                (
                    D2D_RECT_F {
                        left: sep_x,
                        top: 0.0,
                        right: self.w,
                        bottom: self.h,
                    },
                    D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: sep_x,
                        bottom: self.h,
                    },
                )
            } else {
                (
                    D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: sep_x,
                        bottom: self.h,
                    },
                    D2D_RECT_F {
                        left: sep_x,
                        top: 0.0,
                        right: self.w,
                        bottom: self.h,
                    },
                )
            };
            ctx.PushAxisAlignedClip(&side_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            ctx.FillRoundedRectangle(&outer, &side_b);
            ctx.PopAxisAlignedClip();
            ctx.PushAxisAlignedClip(&main_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            ctx.FillRoundedRectangle(&outer, &bg_b);
            ctx.PopAxisAlignedClip();
            ctx.DrawLine(
                D2D_POINT_2F { x: sep_x, y: 2.0 },
                D2D_POINT_2F {
                    x: sep_x,
                    y: self.h - 2.0,
                },
                &div_b,
                1.0,
                None,
            );
            ctx.DrawRoundedRectangle(&outer, &border_b, 1.0, None);
            draw_specular_rim(
                &self.surface,
                outer.rect,
                tokens.radii.window,
                &tokens,
                0.72,
            );

            // Sidebar header: macOS close dot (soft × on hover only) + brand + aligned version badge
            let close_cx = if rtl { side_x1 - 20.0 } else { side_x0 + 20.0 };
            let close_cy = 23.0;
            let close_r = D2D_RECT_F {
                left: close_cx - 8.5,
                top: close_cy - 8.5,
                right: close_cx + 8.5,
                bottom: close_cy + 8.5,
            };
            let close_hov = self
                .hover_pos
                .map(|(hx, hy)| {
                    hx >= close_r.left
                        && hx <= close_r.right
                        && hy >= close_r.top
                        && hy <= close_r.bottom
                })
                .unwrap_or(false);
            let dot_fill = if close_hov {
                D2D1_COLOR_F {
                    r: 0.99,
                    g: 0.39,
                    b: 0.36,
                    a: 1.0,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.95,
                    g: 0.35,
                    b: 0.32,
                    a: 0.96,
                }
            };
            let dot_ellipse = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: close_cx,
                    y: close_cy,
                },
                radiusX: 6.2,
                radiusY: 6.2,
            };
            if let Ok(dot_b) = self.surface.get_or_create_brush(dot_fill) {
                ctx.FillEllipse(&dot_ellipse, &dot_b);
            }
            if let Ok(rim_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: if tokens.dark { 0.24 } else { 0.14 },
            }) {
                ctx.DrawEllipse(&dot_ellipse, &rim_b, 0.65, None);
            }
            if close_hov {
                draw_line(
                    &self.surface,
                    "×",
                    10.5,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    false,
                    D2D_RECT_F {
                        left: close_r.left,
                        top: close_r.top - 0.5,
                        right: close_r.right,
                        bottom: close_r.bottom - 0.5,
                    },
                    D2D1_COLOR_F {
                        r: 0.24,
                        g: 0.03,
                        b: 0.03,
                        a: 0.88,
                    },
                );
            }
            self.controls.push(HitControl {
                rect: close_r,
                action: ControlAction::Close,
                focusable: false,
            });

            let ver_text = format!("v{APP_VERSION}");
            let ver_w = 48.0_f32;
            let ver_h = 19.0_f32;
            let ver_r = if rtl {
                D2D_RECT_F {
                    left: side_x0 + 12.0,
                    top: close_cy - ver_h * 0.5,
                    right: side_x0 + 12.0 + ver_w,
                    bottom: close_cy + ver_h * 0.5,
                }
            } else {
                D2D_RECT_F {
                    left: side_x1 - 12.0 - ver_w,
                    top: close_cy - ver_h * 0.5,
                    right: side_x1 - 12.0,
                    bottom: close_cy + ver_h * 0.5,
                }
            };
            let ver_rr = D2D1_ROUNDED_RECT {
                rect: ver_r,
                radiusX: ver_h * 0.5,
                radiusY: ver_h * 0.5,
            };
            if let Ok(vb) = self.surface.get_or_create_brush(tokens.pill_glass_bg) {
                ctx.FillRoundedRectangle(&ver_rr, &vb);
            }
            if let Ok(vbb) = self.surface.get_or_create_brush(tokens.pill_glass_border) {
                ctx.DrawRoundedRectangle(&ver_rr, &vbb, 0.8, None);
            }
            draw_line(
                &self.surface,
                &ver_text,
                tokens.typography.badge,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
                ver_r,
                tokens.text_secondary,
            );

            let title_r = if rtl {
                D2D_RECT_F {
                    left: ver_r.right + 6.0,
                    top: close_cy - 11.0,
                    right: close_r.left - 8.0,
                    bottom: close_cy + 11.0,
                }
            } else {
                D2D_RECT_F {
                    left: close_r.right + 9.0,
                    top: close_cy - 11.0,
                    right: ver_r.left - 6.0,
                    bottom: close_cy + 11.0,
                }
            };
            draw_line(
                &self.surface,
                APP_NAME,
                tokens.typography.section_heading,
                FontWeight::Bold,
                TextAlign::Leading,
                rtl,
                title_r,
                tokens.text,
            );

            // Sidebar search field
            let search_r = D2D_RECT_F {
                left: side_x0 + 12.0,
                top: 44.0,
                right: side_x1 - 12.0,
                bottom: 44.0 + tokens.metrics.input_height.clamp(28.0, 34.0),
            };
            let search_hov = self
                .hover_pos
                .map(|(hx, hy)| {
                    hx >= search_r.left
                        && hx <= search_r.right
                        && hy >= search_r.top
                        && hy <= search_r.bottom
                })
                .unwrap_or(false);
            let search_focused_ring = matches!(
                focused_target,
                Some(FocusTarget::Control(idx)) if idx == self.controls.len()
            );
            let clear_rect_opt = draw_search_field(
                &self.surface,
                search_r,
                &self.search_query,
                lang.t("settings.search_placeholder"),
                self.search_focused,
                true,
                ControlState {
                    hovered: search_hov,
                    focused: search_focused_ring,
                    ..ControlState::normal()
                },
                &tokens,
                1.0,
                rtl,
            );
            if let Some(clr_r) = clear_rect_opt {
                self.controls.push(HitControl {
                    rect: clr_r,
                    action: ControlAction::ClearSearch,
                    focusable: false,
                });
            }
            self.controls.push(HitControl {
                rect: search_r,
                action: ControlAction::FocusSearch,
                focusable: true,
            });

            let side_list_top = search_r.bottom + 10.0;
            let side_list_bottom = self.h - 12.0;
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: side_x0 + 12.0,
                    y: side_list_top - 4.0,
                },
                D2D_POINT_2F {
                    x: side_x1 - 12.0,
                    y: side_list_top - 4.0,
                },
                &div_b,
                0.8,
                None,
            );

            // Scrollable grouped sidebar categories with spring-animated floating glass active pill
            let side_clip = D2D_RECT_F {
                left: side_x0 + 2.0,
                top: side_list_top,
                right: side_x1 - 2.0,
                bottom: side_list_bottom,
            };
            ctx.PushAxisAlignedClip(&side_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let row_h = (31.0 * tokens.density_scale).clamp(28.0, 36.0);
            let searching = !self.search_query.trim().is_empty();
            let motion = self.motion_tokens();

            // Precompute target content-space Y for the active tab so the floating glass pill
            // glides smoothly behind the icons and labels.
            let mut active_rel_y = 0.0_f32;
            {
                let mut rel_y = 0.0_f32;
                for (g_idx, &group) in SidebarGroup::ALL.iter().enumerate() {
                    if g_idx > 0 {
                        rel_y += 7.0;
                    }
                    rel_y += 20.0;
                    for &tab in group.tabs() {
                        if tab == self.tab {
                            active_rel_y = rel_y;
                        }
                        rel_y += row_h + 2.0;
                    }
                }
            }
            if !self.sidebar_pill_initialized || !motion.enabled {
                self.sidebar_pill_y.snap(active_rel_y);
                self.sidebar_pill_initialized = true;
            } else {
                self.sidebar_pill_y.set_target(active_rel_y);
            }

            let side_origin_y = side_list_top - self.sidebar_scroll_y + 2.0;
            if !searching {
                let pill_top = side_origin_y + self.sidebar_pill_y.value;
                let stretch = if motion.enabled {
                    (self.sidebar_pill_y.velocity.abs() * 0.0035).clamp(0.0, 2.4)
                } else {
                    0.0
                };
                let pill_r = D2D_RECT_F {
                    left: side_x0 + 10.0,
                    top: pill_top - stretch * 0.5,
                    right: side_x1 - 10.0,
                    bottom: pill_top + row_h + stretch * 0.5,
                };
                if pill_r.bottom >= side_list_top - 4.0 && pill_r.top <= side_list_bottom + 4.0 {
                    draw_floating_glass_pill(
                        &self.surface,
                        pill_r,
                        tokens.radii.control,
                        &tokens,
                        true,
                        1.0,
                    );
                }
            }

            let mut sy = side_origin_y;
            let side_start_y = sy;
            for (g_idx, &group) in SidebarGroup::ALL.iter().enumerate() {
                if g_idx > 0 {
                    sy += 7.0;
                }
                let hdr_r = D2D_RECT_F {
                    left: side_x0 + 16.0,
                    top: sy,
                    right: side_x1 - 14.0,
                    bottom: sy + 18.0,
                };
                if hdr_r.bottom >= side_list_top && hdr_r.top <= side_list_bottom {
                    draw_line(
                        &self.surface,
                        group.label(lang),
                        tokens.typography.caption,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                        hdr_r,
                        tokens.text_secondary,
                    );
                }
                sy += 20.0;

                for &tab in group.tabs() {
                    let r = D2D_RECT_F {
                        left: side_x0 + 10.0,
                        top: sy,
                        right: side_x1 - 10.0,
                        bottom: sy + row_h,
                    };
                    if r.bottom >= side_list_top && r.top <= side_list_bottom {
                        let active = self.tab == tab && !searching;
                        let hov = !active
                            && self
                                .hover_pos
                                .map(|(hx, hy)| {
                                    hx >= r.left
                                        && hx <= r.right
                                        && hy >= r.top.max(side_list_top)
                                        && hy <= r.bottom.min(side_list_bottom)
                                })
                                .unwrap_or(false);
                        let pressed_row = !active
                            && self
                                .pressed_pos
                                .map(|(px, py)| {
                                    px >= r.left
                                        && px <= r.right
                                        && py >= r.top.max(side_list_top)
                                        && py <= r.bottom.min(side_list_bottom)
                                })
                                .unwrap_or(false);
                        if pressed_row {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: r,
                                radiusX: tokens.radii.control,
                                radiusY: tokens.radii.control,
                            };
                            let press_c = color_with_alpha(
                                tokens.surface_hover,
                                (tokens.surface_hover.a * 1.65).min(0.45),
                            );
                            if let Ok(pb) = self.surface.get_or_create_brush(press_c) {
                                ctx.FillRoundedRectangle(&rr, &pb);
                            }
                        } else if hov {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: r,
                                radiusX: tokens.radii.control,
                                radiusY: tokens.radii.control,
                            };
                            ctx.FillRoundedRectangle(&rr, &hover_b);
                        }

                        // Strict 20x20 DIP optical icon slot centered horizontally at +20 DIP
                        let icon_col = if active {
                            tokens.accent
                        } else {
                            tokens.text_secondary
                        };
                        let icon_cx = if rtl { r.right - 20.0 } else { r.left + 20.0 };
                        let icon_cy = (r.top + r.bottom) * 0.5;
                        draw_sidebar_tab_icon(&self.surface, tab, icon_cx, icon_cy, 13.5, icon_col);

                        let badge_pad = if tab == SettingsTab::Spaces {
                            44.0
                        } else {
                            0.0
                        };
                        let lbl_r = if rtl {
                            D2D_RECT_F {
                                left: r.left + 8.0 + badge_pad,
                                top: r.top,
                                right: r.right - 38.0,
                                bottom: r.bottom,
                            }
                        } else {
                            D2D_RECT_F {
                                left: r.left + 38.0,
                                top: r.top,
                                right: r.right - 8.0 - badge_pad,
                                bottom: r.bottom,
                            }
                        };
                        draw_line(
                            &self.surface,
                            tab.label(lang),
                            tokens.typography.secondary,
                            if active {
                                FontWeight::SemiBold
                            } else {
                                FontWeight::Medium
                            },
                            TextAlign::Leading,
                            rtl,
                            lbl_r,
                            tokens.text,
                        );
                        if tab == SettingsTab::Spaces {
                            let badge_h = 16.0;
                            let badge_y = (r.top + r.bottom - badge_h) * 0.5;
                            let br = if rtl {
                                D2D_RECT_F {
                                    left: r.left + 8.0,
                                    top: badge_y,
                                    right: r.left + 44.0,
                                    bottom: badge_y + badge_h,
                                }
                            } else {
                                D2D_RECT_F {
                                    left: r.right - 44.0,
                                    top: badge_y,
                                    right: r.right - 8.0,
                                    bottom: badge_y + badge_h,
                                }
                            };
                            draw_mini_badge(
                                &self.surface,
                                br,
                                lang.t("common.new"),
                                StatusTone::Accent,
                                &tokens,
                                1.0,
                                rtl,
                            );
                        }

                        let ctrl_idx = self.controls.len();
                        if matches!(focused_target, Some(FocusTarget::Control(fi)) if fi == ctrl_idx)
                        {
                            draw_focus_ring(&self.surface, r, tokens.radii.control, &tokens, 1.0);
                        }

                        if r.bottom > side_list_top && r.top < side_list_bottom {
                            self.controls.push(HitControl {
                                rect: D2D_RECT_F {
                                    top: r.top.max(side_list_top),
                                    bottom: r.bottom.min(side_list_bottom),
                                    ..r
                                },
                                action: ControlAction::SelectTab(tab),
                                focusable: true,
                            });
                        }
                    }
                    sy += row_h + 2.0;
                }
            }
            ctx.PopAxisAlignedClip();
            let side_total_h = (sy - side_start_y + 4.0).max(0.0);
            let side_vis_h = (side_list_bottom - side_list_top).max(1.0);
            self.sidebar_max_scroll = (side_total_h - side_vis_h).max(0.0);
            self.sidebar_scroll_y = self.sidebar_scroll_y.clamp(0.0, self.sidebar_max_scroll);

            // Right content header: minimalist macOS Sequoia page title (no redundant subtitle)
            let page_title = if searching {
                lang.t("settings.search_results")
            } else {
                self.tab.label(lang)
            };
            draw_line(
                &self.surface,
                page_title,
                tokens.typography.page_title,
                FontWeight::Bold,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    left: cx0,
                    top: 12.0,
                    right: cx1,
                    bottom: HEADER_H - 10.0,
                },
                tokens.text,
            );
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx0,
                    y: HEADER_H,
                },
                D2D_POINT_2F {
                    x: cx1,
                    y: HEADER_H,
                },
                &div_b,
                0.8,
                None,
            );

            // Scrollable right content viewport (extends softly under sticky footer fade)
            let clip_left = if rtl { 4.0 } else { SIDE_W + 4.0 };
            let clip_right = if rtl { side_x0 - 4.0 } else { self.w - 4.0 };
            let footer_top = self.h - FOOTER_H;
            let clip_rect = D2D_RECT_F {
                left: clip_left,
                top: CONTENT_TOP,
                right: clip_right,
                bottom: (footer_top - 2.0).max(CONTENT_TOP + 1.0),
            };
            ctx.PushAxisAlignedClip(&clip_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let tab_raw = self.tab_transition_spring.value;
            let tab_alpha = tab_raw.clamp(0.0, 1.0);
            let mut tab_prev_xform = Matrix3x2::identity();
            let has_tab_slide = (1.0 - tab_raw).abs() > 0.001;
            if has_tab_slide {
                ctx.GetTransform(&mut tab_prev_xform);
                let slide_y = 14.0 * self.tab_transition_dir * (1.0 - tab_raw);
                let scale = (0.986 + 0.014 * tab_raw).clamp(0.97, 1.015);
                let pivot_x = (cx0 + cx1) * 0.5;
                let pivot_y = (CONTENT_TOP + footer_top) * 0.5;
                let scale_mat = Matrix3x2 {
                    M11: scale,
                    M12: 0.0,
                    M21: 0.0,
                    M22: scale,
                    M31: 0.0,
                    M32: 0.0,
                };
                let mat = Matrix3x2::translation(-pivot_x, -pivot_y)
                    * scale_mat
                    * Matrix3x2::translation(pivot_x, pivot_y + slide_y)
                    * tab_prev_xform;
                ctx.SetTransform(&mat);
            }
            let tab_layer = self.surface.push_opacity_layer(tab_alpha, clip_rect);

            let mut controls = Vec::new();
            let mut sliders = Vec::new();
            let mut module_row_rects = Vec::new();
            let ctrl_offset = self.controls.len();
            let slider_offset = self.sliders.len();
            let res = render_tab_content(
                self,
                &mut controls,
                &mut sliders,
                &mut module_row_rects,
                &tokens,
                lang,
                cx0,
                cx1,
                ctrl_offset,
                slider_offset,
                focused_target,
            );
            drop(tab_layer);
            if has_tab_slide {
                ctx.SetTransform(&tab_prev_xform);
            }

            self.max_scroll = (res.content_h - res.visible_h).max(0.0);
            self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
            if self.scroll_spring.target > self.max_scroll {
                self.scroll_spring.set_target(self.max_scroll);
            }

            ctx.PopAxisAlignedClip();

            // Soft top scroll dissolve when scrolled down
            if self.scroll_y > 1.0 {
                let top_fade = D2D_RECT_F {
                    left: clip_left,
                    top: CONTENT_TOP,
                    right: clip_right,
                    bottom: CONTENT_TOP + 16.0,
                };
                if let Ok(fg) = self.surface.get_or_create_vertical_gradient(
                    color_with_alpha(tokens.bg_primary, 0.92),
                    color_with_alpha(tokens.bg_primary, 0.0),
                    top_fade.top,
                    top_fade.bottom,
                ) {
                    ctx.FillRectangle(&top_fade, &fg);
                }
            }

            // Light bottom scroll dissolve only when more content lies below the viewport.
            if self.scroll_y < self.max_scroll - 1.0 {
                let bot_fade_top = (footer_top - 22.0).max(CONTENT_TOP);
                let bot_fade = D2D_RECT_F {
                    left: clip_left,
                    top: bot_fade_top,
                    right: clip_right,
                    bottom: (footer_top - 2.0).max(bot_fade_top + 1.0),
                };
                if let Ok(bfg) = self.surface.get_or_create_vertical_gradient(
                    color_with_alpha(tokens.bg_primary, 0.0),
                    color_with_alpha(tokens.bg_primary, 0.65),
                    bot_fade.top,
                    bot_fade.bottom,
                ) {
                    ctx.FillRectangle(&bot_fade, &bfg);
                }
            }

            self.controls.extend(controls);
            self.sliders.extend(sliders);
            self.module_row_rects = module_row_rects;
            self.preview_zone_rects = res.preview_zone_rects;
            self.preview_chip_rects = res.preview_chip_rects;

            // Interactive vertical scrollbar thumb
            if self.max_scroll > 1.0 {
                let bar_h = (res.visible_h * (res.visible_h / res.content_h))
                    .clamp(28.0_f32.min(res.visible_h.max(1.0)), res.visible_h.max(1.0));
                let frac = self.scroll_y / self.max_scroll;
                let bar_top = CONTENT_TOP + (res.visible_h - bar_h) * frac;
                let bar_r = if rtl {
                    D2D_RECT_F {
                        left: 5.0,
                        top: bar_top,
                        right: 10.0,
                        bottom: bar_top + bar_h,
                    }
                } else {
                    D2D_RECT_F {
                        left: self.w - 10.0,
                        top: bar_top,
                        right: self.w - 5.0,
                        bottom: bar_top + bar_h,
                    }
                };
                self.scrollbar_rect = Some(bar_r);
                let sb_hov = self
                    .hover_pos
                    .map(|(hx, hy)| {
                        hx >= bar_r.left - 3.0
                            && hx <= bar_r.right + 3.0
                            && hy >= bar_r.top
                            && hy <= bar_r.bottom
                    })
                    .unwrap_or(false)
                    || self.dragging_scrollbar.is_some();
                let sb_col = if sb_hov { tokens.muted } else { tokens.border };
                if let Ok(sb_b) = self.surface.get_or_create_brush(sb_col) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: bar_r,
                            radiusX: 2.5,
                            radiusY: 2.5,
                        },
                        &sb_b,
                    );
                }
            }

            // Sticky bottom ApplyChangesBar + Review drawer + Unsaved Close modal
            let snap_footer = self.current_snapshot();
            let draft_diff = self.draft_mgr.compute_change_set(&snap_footer);
            let bar_r = D2D_RECT_F {
                left: cx0,
                top: footer_top + 6.0,
                right: cx1,
                bottom: self.h - 8.0,
            };

            let status_text = match self.draft_mgr.apply_state {
                ApplyBarState::UpToDate => {
                    if self.status_msg.is_empty() {
                        lang.t("set.up_to_date").to_string()
                    } else {
                        self.status_msg.clone()
                    }
                }
                ApplyBarState::Dirty { count } => {
                    let count_str = if count == 1 {
                        lang.t("set.unsaved_one").to_string()
                    } else {
                        format!("{count} {}", lang.t("set.unsaved_many"))
                    };
                    if draft_diff.restart_required {
                        format!(
                            "{count_str}  •  {}  •  {}",
                            lang.t("set.review_changes"),
                            lang.t("set.restart_required")
                        )
                    } else {
                        format!("{count_str}  •  {}", lang.t("set.review_changes"))
                    }
                }
                ApplyBarState::Applying => lang.t("set.applying_changes").to_string(),
                ApplyBarState::Applied => lang.t("set.changes_applied").to_string(),
                ApplyBarState::Failed => self
                    .draft_mgr
                    .last_error
                    .clone()
                    .unwrap_or_else(|| lang.t("set.apply_failed").to_string()),
            };

            let can_act = matches!(
                self.draft_mgr.apply_state,
                ApplyBarState::Dirty { .. } | ApplyBarState::Failed
            );
            let show_actions = can_act || self.draft_mgr.apply_state == ApplyBarState::Applying;
            let action_target = if show_actions { 1.0 } else { 0.0 };
            if !motion.enabled {
                self.footer_actions_spring.snap(action_target);
            } else {
                self.footer_actions_spring.set_target(action_target);
            }

            // Compute exact DirectWrite-measured Discard / Apply rects for pixel-accurate hover states
            let discard_lbl = lang.t("set.discard_changes");
            let apply_lbl = lang.t("set.apply_changes");
            let est_rects =
                measure_apply_bar_rects(&self.surface, bar_r, discard_lbl, apply_lbl, &tokens, rtl);
            let (est_discard, est_apply) = (est_rects.discard, est_rects.apply);
            let pt_in = |r: D2D_RECT_F| {
                self.hover_pos
                    .map(|(hx, hy)| hx >= r.left && hx <= r.right && hy >= r.top && hy <= r.bottom)
                    .unwrap_or(false)
            };
            let pt_pressed = |r: D2D_RECT_F| {
                self.pressed_pos
                    .map(|(px, py)| px >= r.left && px <= r.right && py >= r.top && py <= r.bottom)
                    .unwrap_or(false)
            };

            let discard_ctrl_idx = self.controls.len();
            let apply_ctrl_idx = discard_ctrl_idx + 1;
            let bar_rects = draw_apply_changes_bar_animated(
                &self.surface,
                bar_r,
                self.draft_mgr.apply_state,
                ApplyBarLabels {
                    status: &status_text,
                    discard: discard_lbl,
                    apply: apply_lbl,
                },
                ControlState {
                    hovered: can_act && pt_in(est_discard),
                    pressed: can_act && pt_pressed(est_discard),
                    focused: can_act
                        && matches!(focused_target, Some(FocusTarget::Control(fi)) if fi == discard_ctrl_idx),
                    disabled: !can_act,
                },
                ControlState {
                    hovered: can_act && pt_in(est_apply),
                    pressed: can_act && pt_pressed(est_apply),
                    focused: can_act
                        && matches!(focused_target, Some(FocusTarget::Control(fi)) if fi == apply_ctrl_idx),
                    disabled: !can_act,
                },
                self.footer_actions_spring.value,
                &tokens,
                1.0,
                rtl,
            );
            if can_act {
                self.controls.push(HitControl {
                    rect: bar_rects.discard,
                    action: ControlAction::DiscardChanges,
                    focusable: true,
                });
                self.controls.push(HitControl {
                    rect: bar_rects.apply,
                    action: ControlAction::ApplyChanges,
                    focusable: true,
                });
            }

            if can_act {
                let review_hit = if rtl {
                    D2D_RECT_F {
                        left: (bar_rects.discard.right + 10.0).min(bar_r.right - 8.0),
                        top: bar_r.top,
                        right: bar_r.right - 8.0,
                        bottom: bar_r.bottom,
                    }
                } else {
                    D2D_RECT_F {
                        left: bar_r.left + 8.0,
                        top: bar_r.top,
                        right: (bar_rects.discard.left - 10.0).max(bar_r.left + 8.0),
                        bottom: bar_r.bottom,
                    }
                };
                if matches!(
                    focused_target,
                    Some(FocusTarget::Control(fi)) if fi == self.controls.len()
                ) {
                    draw_focus_ring(
                        &self.surface,
                        review_hit,
                        tokens.radii.control,
                        &tokens,
                        1.0,
                    );
                }
                self.controls.push(HitControl {
                    rect: review_hit,
                    action: ControlAction::ToggleReviewChanges,
                    focusable: true,
                });
            }

            // Review Changes drawer anchored above ApplyChangesBar
            let mut overlay_controls: Vec<HitControl> = Vec::new();
            if self.draft_mgr.review_open && self.draft_mgr.is_dirty(&snap_footer) {
                let items = self.draft_mgr.diff_items(&snap_footer, lang);
                let visible_rows = items.len().clamp(1, 5);
                let row_h = 40.0;
                let drawer_h = 44.0 + visible_rows as f32 * row_h + 10.0;
                let drawer_r = D2D_RECT_F {
                    left: cx0,
                    top: (bar_r.top - drawer_h - 8.0).max(CONTENT_TOP),
                    right: cx1,
                    bottom: bar_r.top - 8.0,
                };
                let dr_rr = D2D1_ROUNDED_RECT {
                    rect: drawer_r,
                    radiusX: tokens.radii.card,
                    radiusY: tokens.radii.card,
                };
                if let Ok(pop_b) = self.surface.get_or_create_brush(tokens.popover_bg) {
                    ctx.FillRoundedRectangle(&dr_rr, &pop_b);
                }
                draw_specular_rim(&self.surface, drawer_r, tokens.radii.card, &tokens, 1.0);

                let close_dr_r = if rtl {
                    D2D_RECT_F {
                        left: drawer_r.left + 12.0,
                        top: drawer_r.top + 8.0,
                        right: drawer_r.left + 38.0,
                        bottom: drawer_r.top + 34.0,
                    }
                } else {
                    D2D_RECT_F {
                        left: drawer_r.right - 38.0,
                        top: drawer_r.top + 8.0,
                        right: drawer_r.right - 12.0,
                        bottom: drawer_r.top + 34.0,
                    }
                };
                let title_dr_r = if rtl {
                    D2D_RECT_F {
                        left: close_dr_r.right + 10.0,
                        top: drawer_r.top + 6.0,
                        right: drawer_r.right - 14.0,
                        bottom: drawer_r.top + 36.0,
                    }
                } else {
                    D2D_RECT_F {
                        left: drawer_r.left + 14.0,
                        top: drawer_r.top + 6.0,
                        right: close_dr_r.left - 10.0,
                        bottom: drawer_r.top + 36.0,
                    }
                };
                draw_line(
                    &self.surface,
                    &format!("{} ({})", lang.t("set.review_changes"), items.len()),
                    tokens.typography.section_heading,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                    title_dr_r,
                    tokens.text,
                );
                let close_dr_hov = self
                    .hover_pos
                    .map(|(hx, hy)| {
                        hx >= close_dr_r.left
                            && hx <= close_dr_r.right
                            && hy >= close_dr_r.top
                            && hy <= close_dr_r.bottom
                    })
                    .unwrap_or(false);
                draw_button(
                    &self.surface,
                    close_dr_r,
                    "×",
                    ButtonVariant::Ghost,
                    ControlState {
                        hovered: close_dr_hov,
                        ..ControlState::normal()
                    },
                    &tokens,
                    1.0,
                    rtl,
                );
                overlay_controls.push(HitControl {
                    rect: close_dr_r,
                    action: ControlAction::CloseReviewChanges,
                    focusable: true,
                });

                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: drawer_r.left + 12.0,
                        y: drawer_r.top + 40.0,
                    },
                    D2D_POINT_2F {
                        x: drawer_r.right - 12.0,
                        y: drawer_r.top + 40.0,
                    },
                    &div_b,
                    0.8,
                    None,
                );

                let mut ry = drawer_r.top + 44.0;
                for (row_idx, item) in items.iter().take(5).enumerate() {
                    let row_r = D2D_RECT_F {
                        left: drawer_r.left + 10.0,
                        top: ry,
                        right: drawer_r.right - 10.0,
                        bottom: ry + row_h - 2.0,
                    };
                    if row_r.bottom > drawer_r.bottom - 4.0 {
                        break;
                    }
                    if row_idx > 0 {
                        draw_inset_row_divider(
                            &self.surface,
                            drawer_r.left + 18.0,
                            drawer_r.right - 18.0,
                            ry - 1.0,
                            &tokens,
                            1.0,
                        );
                    }
                    let row_hov = self
                        .hover_pos
                        .map(|(hx, hy)| {
                            hx >= row_r.left
                                && hx <= row_r.right
                                && hy >= row_r.top
                                && hy <= row_r.bottom
                        })
                        .unwrap_or(false);
                    if row_hov {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: row_r,
                                radiusX: tokens.radii.control,
                                radiusY: tokens.radii.control,
                            },
                            &hover_b,
                        );
                    }
                    let left_txt =
                        format!("{}  •  {}", item.tab.label(lang), lang.t(item.label_key));
                    let right_txt = if item.requires_restart {
                        format!(
                            "{} → {}  ({})",
                            item.old_value,
                            item.new_value,
                            lang.t("set.restart_required")
                        )
                    } else {
                        format!("{} → {}", item.old_value, item.new_value)
                    };
                    let mid_x = (row_r.left + row_r.right) * 0.52;
                    let (lr, rr_txt) = if rtl {
                        (
                            D2D_RECT_F {
                                left: mid_x,
                                top: row_r.top,
                                right: row_r.right - 10.0,
                                bottom: row_r.bottom,
                            },
                            D2D_RECT_F {
                                left: row_r.left + 10.0,
                                top: row_r.top,
                                right: mid_x - 8.0,
                                bottom: row_r.bottom,
                            },
                        )
                    } else {
                        (
                            D2D_RECT_F {
                                left: row_r.left + 10.0,
                                top: row_r.top,
                                right: mid_x - 8.0,
                                bottom: row_r.bottom,
                            },
                            D2D_RECT_F {
                                left: mid_x,
                                top: row_r.top,
                                right: row_r.right - 10.0,
                                bottom: row_r.bottom,
                            },
                        )
                    };
                    draw_line(
                        &self.surface,
                        &left_txt,
                        tokens.typography.secondary,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                        lr,
                        tokens.text,
                    );
                    draw_line(
                        &self.surface,
                        &right_txt,
                        tokens.typography.caption,
                        FontWeight::SemiBold,
                        TextAlign::Trailing,
                        rtl,
                        rr_txt,
                        if item.requires_restart {
                            tokens.warning
                        } else {
                            tokens.accent
                        },
                    );
                    overlay_controls.push(HitControl {
                        rect: row_r,
                        action: ControlAction::JumpToSetting(item.tab, item.setting_id),
                        focusable: true,
                    });
                    ry += row_h;
                }
            }

            if !overlay_controls.is_empty() {
                self.controls.splice(0..0, overlay_controls);
            }

            // Modal Unsaved Changes Close Confirmation Overlay
            if self.draft_mgr.close_confirm_open {
                let dim_col = color_with_alpha(tokens.bg_primary, 0.70);
                if let Ok(dim_b) = self.surface.get_or_create_brush(dim_col) {
                    ctx.FillRoundedRectangle(&outer, &dim_b);
                }
                let card_w = 436.0_f32.min(self.w - 48.0);
                let card_h = 176.0_f32;
                let card_r = D2D_RECT_F {
                    left: (self.w - card_w) * 0.5,
                    top: (self.h - card_h) * 0.5,
                    right: (self.w + card_w) * 0.5,
                    bottom: (self.h + card_h) * 0.5,
                };
                let card_rr = D2D1_ROUNDED_RECT {
                    rect: card_r,
                    radiusX: tokens.radii.card,
                    radiusY: tokens.radii.card,
                };
                if let Ok(pop_b) = self.surface.get_or_create_brush(tokens.popover_bg) {
                    ctx.FillRoundedRectangle(&card_rr, &pop_b);
                }
                draw_specular_rim(&self.surface, card_r, tokens.radii.card, &tokens, 1.0);

                draw_line(
                    &self.surface,
                    lang.t("set.unsaved_close_title"),
                    tokens.typography.section_heading,
                    FontWeight::Bold,
                    TextAlign::Leading,
                    rtl,
                    D2D_RECT_F {
                        left: card_r.left + 20.0,
                        top: card_r.top + 16.0,
                        right: card_r.right - 20.0,
                        bottom: card_r.top + 44.0,
                    },
                    tokens.text,
                );
                let pending_n = self.draft_mgr.diff_items(&snap_footer, lang).len();
                let msg_line = format!("{} ({pending_n})", lang.t("set.unsaved_close_msg"));
                draw_line(
                    &self.surface,
                    &msg_line,
                    tokens.typography.secondary,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    rtl,
                    D2D_RECT_F {
                        left: card_r.left + 20.0,
                        top: card_r.top + 48.0,
                        right: card_r.right - 20.0,
                        bottom: card_r.top + 98.0,
                    },
                    tokens.text_secondary,
                );

                let btn_y = card_r.bottom - 50.0;
                let btn_h = 32.0;
                let btn_w = ((card_w - 56.0) / 3.0).max(96.0);
                let mut modal_ctrls = Vec::with_capacity(4);
                let btns = if rtl {
                    [
                        (
                            lang.t("set.apply_and_close"),
                            ControlAction::ApplyAndClose,
                            ButtonVariant::Primary,
                        ),
                        (
                            lang.t("set.discard_and_close"),
                            ControlAction::DiscardAndClose,
                            ButtonVariant::Danger,
                        ),
                        (
                            lang.t("common.cancel"),
                            ControlAction::CancelClose,
                            ButtonVariant::Secondary,
                        ),
                    ]
                } else {
                    [
                        (
                            lang.t("common.cancel"),
                            ControlAction::CancelClose,
                            ButtonVariant::Secondary,
                        ),
                        (
                            lang.t("set.discard_and_close"),
                            ControlAction::DiscardAndClose,
                            ButtonVariant::Danger,
                        ),
                        (
                            lang.t("set.apply_and_close"),
                            ControlAction::ApplyAndClose,
                            ButtonVariant::Primary,
                        ),
                    ]
                };
                self.controls.clear();
                self.sliders.clear();
                for (i, (lbl, act, var)) in btns.into_iter().enumerate() {
                    let bx0 = card_r.left + 20.0 + i as f32 * (btn_w + 8.0);
                    let br = D2D_RECT_F {
                        left: bx0,
                        top: btn_y,
                        right: bx0 + btn_w,
                        bottom: btn_y + btn_h,
                    };
                    let bhov = self
                        .hover_pos
                        .map(|(hx, hy)| {
                            hx >= br.left && hx <= br.right && hy >= br.top && hy <= br.bottom
                        })
                        .unwrap_or(false);
                    let bfoc = matches!(focused_target, Some(FocusTarget::Control(fi)) if fi == i);
                    draw_button(
                        &self.surface,
                        br,
                        lbl,
                        var,
                        ControlState {
                            hovered: bhov,
                            focused: bfoc,
                            ..ControlState::normal()
                        },
                        &tokens,
                        1.0,
                        rtl,
                    );
                    modal_ctrls.push(HitControl {
                        rect: br,
                        action: act,
                        focusable: true,
                    });
                }
                // Swallow clicks outside the modal card safely (closes modal, not window)
                modal_ctrls.push(HitControl {
                    rect: D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: self.w,
                        bottom: self.h,
                    },
                    action: ControlAction::CancelClose,
                    focusable: false,
                });
                self.controls = modal_ctrls;
            }

            if has_open_offset {
                ctx.SetTransform(&root_prev_xform);
            }
            res.scroll_target_y
        };
        drop(_open_layer);

        self.rebuild_focus_targets();
        let _ = frame.finish_immediate(&self.surface);
        jump_target_y
    }

    fn handle_click(&mut self, x: f32, y: f32) -> Option<DeferredAction> {
        let Some(act) = self
            .controls
            .iter()
            .find(|c| {
                x >= c.rect.left && x <= c.rect.right && y >= c.rect.top && y <= c.rect.bottom
            })
            .map(|c| c.action.clone())
        else {
            self.search_focused = false;
            return None;
        };
        if !matches!(act, ControlAction::FocusSearch) {
            self.search_focused = false;
        }
        self.kb_nav = false;
        self.dispatch_action(act)
    }

    fn dispatch_action(&mut self, act: ControlAction) -> Option<DeferredAction> {
        let lang = detect_os_lang(&self.config.general.language);
        self.status_msg.clear();
        let mut live_notify: Option<(AppConfig, ConfigChangeSet)> = None;
        match act {
            ControlAction::FocusSearch => {
                self.search_focused = true;
                self.highlighted_setting = None;
            }
            ControlAction::SelectTab(t) => {
                let prev_tab = self.tab;
                self.tab = t;
                self.snap_scroll(0.0);
                self.search_query.clear();
                self.search_focused = false;
                self.search_selected_idx = 0;
                self.highlighted_setting = None;
                self.pending_scroll_to_setting = None;
                self.lang_dropdown_open = false;
                self.focus_idx = None;
                self.reset_tab_control_springs();
                self.start_tab_transition(prev_tab, t);
                if t == SettingsTab::Battery {
                    self.refresh_battery_preserve_draft();
                } else if t == SettingsTab::FootprintCleanup {
                    self.refresh_footprint();
                } else if t == SettingsTab::BackupRestore {
                    self.refresh_backups();
                } else if t == SettingsTab::UpdatesAbout {
                    self.update_history = load_update_history();
                }
            }
            ControlAction::JumpToSetting(t, setting_id) => {
                let prev_tab = self.tab;
                self.tab = t;
                self.snap_scroll(0.0);
                self.search_query.clear();
                self.search_focused = false;
                self.search_selected_idx = 0;
                self.draft_mgr.review_open = false;
                self.highlighted_setting = Some(setting_id);
                self.pending_scroll_to_setting = Some(setting_id);
                self.lang_dropdown_open = false;
                self.focus_idx = None;
                self.reset_tab_control_springs();
                self.start_tab_transition(prev_tab, t);
                if t == SettingsTab::Battery {
                    self.refresh_battery_preserve_draft();
                } else if t == SettingsTab::FootprintCleanup {
                    self.refresh_footprint();
                } else if t == SettingsTab::BackupRestore {
                    self.refresh_backups();
                } else if t == SettingsTab::UpdatesAbout {
                    self.update_history = load_update_history();
                }
            }
            ControlAction::Close => self.request_close(),
            ControlAction::ApplyChanges => {
                self.start_async_apply();
                return None;
            }
            ControlAction::DiscardChanges => {
                if self.draft_mgr.apply_state != ApplyBarState::Applying {
                    let prev = self.draft_mgr.discard();
                    self.restore_snapshot(&prev);
                    self.status_msg = lang.t("set.changes_discarded").into();
                }
            }
            ControlAction::ToggleReviewChanges => {
                let snap = self.current_snapshot();
                if self.draft_mgr.is_dirty(&snap) {
                    self.draft_mgr.review_open = !self.draft_mgr.review_open;
                } else {
                    self.draft_mgr.review_open = false;
                }
            }
            ControlAction::CloseReviewChanges => {
                self.draft_mgr.review_open = false;
            }
            ControlAction::ApplyAndClose => {
                self.draft_mgr.close_confirm_open = false;
                self.draft_mgr.pending_close_after_apply = true;
                self.start_async_apply();
                return None;
            }
            ControlAction::DiscardAndClose => {
                let prev = self.draft_mgr.discard();
                self.restore_snapshot(&prev);
                self.closed = true;
                return None;
            }
            ControlAction::CancelClose => {
                self.draft_mgr.close_confirm_open = false;
                self.draft_mgr.pending_close_after_apply = false;
            }
            ControlAction::ClearSearch => {
                self.search_query.clear();
                self.search_selected_idx = 0;
                self.scroll_y = 0.0;
            }
            ControlAction::ToggleLangDropdown => {
                self.lang_dropdown_open = !self.lang_dropdown_open;
            }
            ControlAction::SetLanguage(code) => {
                self.config.general.language = code;
                self.lang_dropdown_open = false;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAutostart => {
                let next = !self.autostart_enabled;
                self.autostart_enabled = next;
                self.config.general.autostart = next;
                self.on_draft_mutated();
            }
            ControlAction::ToggleDesktopContextMenu => {
                self.desktop_context_menu_enabled = !self.desktop_context_menu_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWatchdog => {
                self.config.general.enable_watchdog = !self.config.general.enable_watchdog;
                self.on_draft_mutated();
            }
            ControlAction::ToggleSpotlight => {
                self.config.general.spotlight_enabled = !self.config.general.spotlight_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLaunchpad => {
                self.config.general.launchpad_enabled = !self.config.general.launchpad_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleConfirmDestructive => {
                self.config.general.confirm_destructive_actions =
                    !self.config.general.confirm_destructive_actions;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWidgetsEnabled => {
                self.config.widgets.enabled = !self.config.widgets.enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWidgetsLocked => {
                self.config.widgets.locked = !self.config.widgets.locked;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWidgetsHideFullscreen => {
                self.config.widgets.hide_in_fullscreen = !self.config.widgets.hide_in_fullscreen;
                self.on_draft_mutated();
            }
            ControlAction::OpenWidgetGallery => {
                let _ = self.config.save();
                let (cfg, diff) = self.sync_committed_from_current();
                live_notify = Some((cfg, diff));
                self.open_widget_gallery_requested = true;
                self.closed = true;
            }
            ControlAction::OpenDataDir => {
                open_folder_in_explorer(&paths::current_paths().data_dir);
            }
            ControlAction::RunFirstRunSetup => {
                return Some(DeferredAction::RunFirstRunSetup);
            }
            ControlAction::ResetDefaults => {
                return Some(DeferredAction::ResetDefaults);
            }
            // Dock
            ControlAction::ToggleHideTaskbar => {
                self.config.dock.hide_windows_taskbar = !self.config.dock.hide_windows_taskbar;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinTaskbarAutoHide => {
                self.win_taskbar.auto_hide = !self.win_taskbar.auto_hide;
                self.on_draft_mutated();
            }
            ControlAction::SetWinTaskbarAlignment(center) => {
                self.win_taskbar.alignment_center = center;
                self.on_draft_mutated();
            }
            ControlAction::SetWinTaskbarSearchMode(mode) => {
                self.win_taskbar.search_mode = mode.min(2);
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinTaskbarTaskView => {
                self.win_taskbar.show_task_view = !self.win_taskbar.show_task_view;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinTaskbarWidgets => {
                self.win_taskbar.show_widgets = !self.win_taskbar.show_widgets;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinTaskbarSmallIcons => {
                self.win_taskbar.small_icons = !self.win_taskbar.small_icons;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinTaskbarBadges => {
                self.win_taskbar.show_badges = !self.win_taskbar.show_badges;
                self.on_draft_mutated();
            }
            ControlAction::OpenWindowsTaskbarSettings => {
                open_windows_taskbar_settings();
            }
            ControlAction::ToggleDockEnabled => {
                self.config.dock.enabled = !self.config.dock.enabled;
                if !self.config.dock.enabled && !self.config.topbar.enabled {
                    self.config.general.spotlight_enabled = true;
                    self.status_msg = lang.t("set.last_bar_warning").into();
                }
                self.on_draft_mutated();
            }
            ControlAction::ToggleAutoHide => {
                self.config.dock.auto_hide = !self.config.dock.auto_hide;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAutoHideMax => {
                self.config.dock.auto_hide_maximized = !self.config.dock.auto_hide_maximized;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAlwaysOnDesktop => {
                self.config.dock.always_show_on_desktop = !self.config.dock.always_show_on_desktop;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAutoHideFs => {
                self.config.dock.auto_hide_fullscreen = !self.config.dock.auto_hide_fullscreen;
                self.on_draft_mutated();
            }
            ControlAction::ToggleDockReserveWorkArea => {
                self.config.dock.reserve_work_area = !self.config.dock.reserve_work_area;
                self.on_draft_mutated();
            }
            ControlAction::ToggleStartBtn => {
                self.config.dock.show_start_button = !self.config.dock.show_start_button;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLaunchpadBtn => {
                self.config.dock.show_launchpad_button = !self.config.dock.show_launchpad_button;
                self.on_draft_mutated();
            }
            ControlAction::ToggleCalendarAndMin => {
                let next = !self.config.dock.show_minimized_windows;
                self.config.dock.show_minimized_windows = next;
                self.config.dock.show_calendar_tile = next;
                self.config.dock.show_right_section = next;
                self.on_draft_mutated();
            }
            // Previews
            ControlAction::TogglePreviews => {
                self.config.dock.show_window_previews = !self.config.dock.show_window_previews;
                self.on_draft_mutated();
            }
            ControlAction::TogglePreviewCompact => {
                self.config.dock.preview_compact_mode = !self.config.dock.preview_compact_mode;
                self.on_draft_mutated();
            }
            ControlAction::TogglePreviewMedia => {
                self.config.dock.preview_media_controls = !self.config.dock.preview_media_controls;
                self.on_draft_mutated();
            }
            // TopBar
            ControlAction::ToggleTopBar => {
                self.config.topbar.enabled = !self.config.topbar.enabled;
                if !self.config.dock.enabled && !self.config.topbar.enabled {
                    self.config.general.spotlight_enabled = true;
                    self.status_msg = lang.t("set.last_bar_warning").into();
                }
                self.on_draft_mutated();
            }
            ControlAction::ToggleReserveWorkArea => {
                self.config.topbar.reserve_work_area = !self.config.topbar.reserve_work_area;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAdaptiveBar => {
                self.config.topbar.adaptive_color = !self.config.topbar.adaptive_color;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAdaptiveSolid => {
                self.config.topbar.adaptive_disable_glass =
                    !self.config.topbar.adaptive_disable_glass;
                self.on_draft_mutated();
            }
            ControlAction::ToggleDisplayIcon => {
                self.config.topbar.show_display_icon = !self.config.topbar.show_display_icon;
                self.on_draft_mutated();
            }
            ControlAction::ToggleBluetoothIcon => {
                self.config.topbar.show_bluetooth = !self.config.topbar.show_bluetooth;
                self.on_draft_mutated();
            }
            ControlAction::ToggleMicrophoneIcon => {
                self.config.topbar.show_microphone = !self.config.topbar.show_microphone;
                self.on_draft_mutated();
            }
            ControlAction::ToggleDesktopStrip => {
                self.config.topbar.show_desktop_strip = !self.config.topbar.show_desktop_strip;
                self.on_draft_mutated();
            }
            ControlAction::ToggleMediaInTopBar => {
                self.config.media.show_in_topbar = !self.config.media.show_in_topbar;
                self.on_draft_mutated();
            }
            ControlAction::ToggleMediaToast => {
                let next = !self.config.notifications.media_toast;
                self.config.notifications.media_toast = next;
                self.config.media.show_track_toast = next;
                self.on_draft_mutated();
            }
            ControlAction::ToggleGlobalMenu => {
                self.config.topbar.show_global_menu = !self.config.topbar.show_global_menu;
                self.on_draft_mutated();
            }
            ControlAction::ToggleGlassIsland => {
                self.config.topbar.glass_island_enabled = !self.config.topbar.glass_island_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleSystemTray => {
                self.config.topbar.show_system_tray = !self.config.topbar.show_system_tray;
                self.on_draft_mutated();
            }
            ControlAction::ToggleClock => {
                self.config.topbar.show_clock = !self.config.topbar.show_clock;
                self.on_draft_mutated();
            }
            ControlAction::ToggleClockCentered => {
                self.config.topbar.clock_centered = !self.config.topbar.clock_centered;
                self.topbar_modules
                    .sync_clock_centered(self.config.topbar.clock_centered);
                self.on_draft_mutated();
            }
            ControlAction::ToggleClock24h => {
                self.config.topbar.clock_24h = !self.config.topbar.clock_24h;
                self.on_draft_mutated();
            }
            ControlAction::ToggleClockSeconds => {
                self.config.topbar.clock_show_seconds = !self.config.topbar.clock_show_seconds;
                self.on_draft_mutated();
            }
            ControlAction::ToggleClockShowDate => {
                self.config.topbar.clock_show_date = !self.config.topbar.clock_show_date;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWeatherWidget => {
                self.config.topbar.weather.enabled = !self.config.topbar.weather.enabled;
                self.topbar_modules
                    .sync_weather_enabled(self.config.topbar.weather.enabled);
                self.on_draft_mutated();
            }
            ControlAction::ToggleWeatherFahrenheit => {
                self.config.topbar.weather.use_fahrenheit =
                    !self.config.topbar.weather.use_fahrenheit;
                self.on_draft_mutated();
            }
            ControlAction::ToggleDockSearchButton => {
                self.config.dock.show_search_button = !self.config.dock.show_search_button;
                self.on_draft_mutated();
            }
            ControlAction::SetDockMonitor(mode, idx) => {
                self.config.dock.monitor_mode = mode;
                self.config.dock.monitor_index = idx;
                self.on_draft_mutated();
            }
            ControlAction::SetTopBarMonitor(mode, idx) => {
                self.config.topbar.monitor_mode = mode;
                self.config.topbar.monitor_index = idx;
                self.on_draft_mutated();
            }
            ControlAction::ToggleKbLayout => {
                self.config.topbar.show_keyboard_layout = !self.config.topbar.show_keyboard_layout;
                self.on_draft_mutated();
            }
            ControlAction::ToggleShowBattery => {
                self.config.topbar.show_battery = !self.config.topbar.show_battery;
                self.topbar_modules.set_mode(
                    TopBarModuleId::Battery.as_str(),
                    if self.config.topbar.show_battery {
                        ModuleVisibility::Show
                    } else {
                        ModuleVisibility::Hidden
                    },
                );
                self.on_draft_mutated();
            }
            ControlAction::SelectTopBarModule(idx) => {
                self.selected_module_idx = Some(idx);
            }
            ControlAction::SetTopBarModuleMode(idx, mode) => {
                if let Some(m) = self.topbar_modules.modules.get_mut(idx) {
                    m.mode = mode;
                    self.selected_module_idx = Some(idx);
                    self.sync_legacy_topbar_flags_from_modules();
                }
            }
            ControlAction::CycleTopBarModuleZone(idx) => {
                if let Some(m) = self.topbar_modules.modules.get_mut(idx) {
                    m.zone = m.zone.next();
                    self.selected_module_idx = Some(idx);
                    self.sync_legacy_topbar_flags_from_modules();
                }
            }
            ControlAction::MoveTopBarModuleUp(idx) => {
                if idx > 0 {
                    self.topbar_modules.move_module(idx, idx - 1);
                    self.selected_module_idx = Some(idx - 1);
                    self.sync_legacy_topbar_flags_from_modules();
                }
            }
            ControlAction::MoveTopBarModuleDown(idx) => {
                if idx + 1 < self.topbar_modules.modules.len() {
                    self.topbar_modules.move_module(idx, idx + 1);
                    self.selected_module_idx = Some(idx + 1);
                    self.sync_legacy_topbar_flags_from_modules();
                }
            }
            ControlAction::ResetTopBarModulesDefault => {
                self.topbar_modules = TopBarModulesConfig::default_minimal();
                self.selected_module_idx = None;
                self.sync_legacy_topbar_flags_from_modules();
                self.status_msg = lang.t("topbar.restore_default").into();
            }
            ControlAction::EnterTopBarEditMode => {
                let _ = self.topbar_modules.save_atomic();
                self.config.topbar.clock_centered = self.topbar_modules.is_clock_centered();
                let _ = self.config.save();
                let (cfg, diff) = self.sync_committed_from_current();
                live_notify = Some((cfg, diff));
                self.enter_topbar_edit_requested = true;
                self.closed = true;
            }
            // Appearance
            ControlAction::SetThemeMode(mode) => {
                let os_dark = is_windows_dark_theme_enabled();
                self.config.theme.set_mode(mode, os_dark);
                self.on_draft_mutated();
            }
            ControlAction::SetAccentColor(rgba) => {
                self.config.theme.accent_color = rgba;
                self.on_draft_mutated();
            }
            ControlAction::SetUiDensity(d) => {
                self.config.theme.ui_density = d;
                self.on_draft_mutated();
            }
            ControlAction::SetCornerPreset(preset) => {
                self.config.theme.set_corner_preset(preset);
                self.on_draft_mutated();
            }
            ControlAction::ToggleDockSyncRadius => {
                self.config.theme.dock_sync_radius = !self.config.theme.dock_sync_radius;
                self.on_draft_mutated();
            }
            ControlAction::ToggleBlur => {
                self.config.theme.blur_enabled = !self.config.theme.blur_enabled;
                self.on_draft_mutated();
            }
            // Animations
            ControlAction::ToggleAnimations => {
                self.config.animations.enabled = !self.config.animations.enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleReducedMotion => {
                self.config.animations.reduced_motion = !self.config.animations.reduced_motion;
                self.on_draft_mutated();
            }
            ControlAction::ToggleRespectOsMotion => {
                self.config.animations.respect_os_reduced_motion =
                    !self.config.animations.respect_os_reduced_motion;
                self.on_draft_mutated();
            }
            ControlAction::ToggleHaptics => {
                self.config.general.haptics_enabled = !self.config.general.haptics_enabled;
                self.on_draft_mutated();
            }
            // Performance
            ControlAction::SetPerfProfile(prof) => {
                self.config.performance.profile = prof;
                self.on_draft_mutated();
            }
            ControlAction::ToggleHardwareAccel => {
                self.config.performance.hardware_acceleration =
                    !self.config.performance.hardware_acceleration;
                self.on_draft_mutated();
                self.status_msg = lang.t("set.gpu_saved").into();
            }
            ControlAction::TogglePauseHidden => {
                self.config.performance.pause_hidden_rendering =
                    !self.config.performance.pause_hidden_rendering;
                self.on_draft_mutated();
            }
            // Battery
            ControlAction::SetBatDisplayMode(mode) => {
                self.config.battery.set_display_mode(mode);
                self.on_draft_mutated();
            }
            ControlAction::ToggleBatColorize => {
                self.config.battery.colorize_icon = !self.config.battery.colorize_icon;
                self.on_draft_mutated();
            }
            ControlAction::ToggleBatReduceEffects => {
                self.config.battery.reduce_effects_on_battery_saver =
                    !self.config.battery.reduce_effects_on_battery_saver;
                self.on_draft_mutated();
            }
            ControlAction::SetPowerMode(mode) => {
                self.battery.power_mode = mode;
                self.on_draft_mutated();
            }
            ControlAction::GenerateBatteryReport => {
                if !self.battery_report_busy {
                    self.battery_report_busy = true;
                    self.status_msg = lang.t("set.generating_report").into();
                    let hwnd_raw = self.hwnd.0 as isize;
                    std::thread::spawn(move || {
                        let res = generate_and_open_battery_report();
                        if let Ok(mut g) = BATTERY_REPORT_MAILBOX.lock() {
                            *g = Some(res);
                        }
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_APP_BATTERY_REPORT_DONE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    });
                }
            }
            ControlAction::OpenWinPowerSettings => {
                open_battery_settings();
            }
            // PowerTools
            ControlAction::TogglePtAlwaysOnTop => {
                self.config.powertools.always_on_top = !self.config.powertools.always_on_top;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtAwake => {
                self.config.powertools.awake = !self.config.powertools.awake;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtColorPicker => {
                self.config.powertools.color_picker = !self.config.powertools.color_picker;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtWindowHopper => {
                self.config.powertools.window_hopper = !self.config.powertools.window_hopper;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtPlainPaste => {
                self.config.powertools.plain_text_paste = !self.config.powertools.plain_text_paste;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtLightSwitch => {
                self.config.powertools.light_switch = !self.config.powertools.light_switch;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtScreenRuler => {
                self.config.powertools.screen_ruler = !self.config.powertools.screen_ruler;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtFancyZones => {
                self.config.powertools.fancy_zones = !self.config.powertools.fancy_zones;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtPowerDisplay => {
                self.config.powertools.power_display = !self.config.powertools.power_display;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtGrabMove => {
                self.config.powertools.grab_and_move = !self.config.powertools.grab_and_move;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtClipboardHistory => {
                self.config.powertools.clipboard_history =
                    !self.config.powertools.clipboard_history;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtQuickLook => {
                self.config.powertools.quick_look = !self.config.powertools.quick_look;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtCenterWindow => {
                self.config.powertools.center_window = !self.config.powertools.center_window;
                self.on_draft_mutated();
            }
            ControlAction::ClearClipboardHistory => {
                if self.config.general.confirm_destructive_actions {
                    return Some(DeferredAction::ClearClipboardHistoryConfirmed);
                }
                let _ = clear_clipboard_history();
                self.refresh_footprint();
                self.status_msg = lang.t("pt_cfg.clear_clipboard_done").into();
            }
            // Notifications & Privacy
            ControlAction::ToggleNotifications => {
                self.config.notifications.enabled = !self.config.notifications.enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleUpdateNotifs => {
                self.config.notifications.update_notifications =
                    !self.config.notifications.update_notifications;
                self.on_draft_mutated();
            }
            ControlAction::ToggleBatteryAlerts => {
                self.config.notifications.battery_alerts =
                    !self.config.notifications.battery_alerts;
                self.on_draft_mutated();
            }
            ControlAction::ToggleSounds => {
                self.config.notifications.sounds_enabled =
                    !self.config.notifications.sounds_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinNotifBridge => {
                self.config.notifications.windows_bridge_enabled =
                    !self.config.notifications.windows_bridge_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinNotifBanners => {
                self.config.notifications.show_windows_banners =
                    !self.config.notifications.show_windows_banners;
                self.on_draft_mutated();
            }
            ControlAction::OpenNotifBannerPosPicker => {
                return Some(DeferredAction::OpenNotifBannerPosPicker);
            }
            ControlAction::SetNotifBannerPosition(pos) => {
                self.config.notifications.banner_position = pos;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLayoutFlash => {
                self.config.notifications.layout_flash_enabled =
                    !self.config.notifications.layout_flash_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLayoutAlwaysOnTop => {
                self.config.notifications.layout_always_on_top =
                    !self.config.notifications.layout_always_on_top;
                self.on_draft_mutated();
            }
            ControlAction::ToggleSpacesInfo => {
                self.spaces_info_open = !self.spaces_info_open;
            }
            ControlAction::OpenWhatsNewPopup => {
                return Some(DeferredAction::ShowWhatsNewPopup);
            }
            ControlAction::CaptureSpace => {
                let next_id = self.spaces_store.next_id.max(1);
                let profile =
                    glass_win_shell::capture_current_space(next_id, format!("Space {next_id}"));
                if profile.slots.is_empty() {
                    self.status_msg = lang.t("spaces.empty_capture").into();
                } else if self
                    .spaces_store
                    .try_add_space(profile.name, profile.slots)
                    .is_some()
                {
                    let _ = self.spaces_store.save_atomic();
                    self.status_msg = lang.t("spaces.saved_ok").into();
                } else {
                    self.status_msg = lang.t("spaces.limit_reached").into();
                }
            }
            ControlAction::OpenSpacesEditor(tpl_id) => {
                self.open_spaces_editor_requested = Some(tpl_id);
                self.closed = true;
            }
            ControlAction::ToggleSpacesDragSnap => {
                self.spaces_store.drag_snap_enabled = !self.spaces_store.drag_snap_enabled;
                let _ = self.spaces_store.save_atomic();
                self.status_msg = lang.t("spaces.saved_ok").into();
            }
            ControlAction::SelectActiveSnapTemplate(id) => {
                if self.spaces_store.set_active_snap_template(id) {
                    let _ = self.spaces_store.save_atomic();
                    self.status_msg = lang.t("spaces.template_saved").into();
                }
            }
            ControlAction::CreateSpaceFromTemplate(tpl_id) => {
                if let Some(tpl) = self
                    .spaces_store
                    .templates
                    .iter()
                    .find(|t| t.id == tpl_id)
                    .cloned()
                {
                    let next_id = self.spaces_store.next_id.max(1);
                    let mut profile = glass_win_shell::capture_current_space(
                        next_id,
                        format!("Space {next_id} · {}", tpl.name),
                    );
                    if profile.slots.is_empty() {
                        self.status_msg = lang.t("spaces.empty_capture").into();
                    } else {
                        profile.apply_template(&tpl);
                        if self
                            .spaces_store
                            .try_add_space(profile.name, profile.slots)
                            .is_some()
                        {
                            let _ = self.spaces_store.save_atomic();
                            self.status_msg = lang.t("spaces.saved_ok").into();
                        } else {
                            self.status_msg = lang.t("spaces.limit_reached").into();
                        }
                    }
                }
            }
            ControlAction::ApplySpaceTemplate(space_id, tpl_id) => {
                if let Some(tpl) = self
                    .spaces_store
                    .templates
                    .iter()
                    .find(|t| t.id == tpl_id)
                    .cloned()
                {
                    if let Some(space) = self
                        .spaces_store
                        .spaces
                        .iter_mut()
                        .find(|s| s.id == space_id)
                    {
                        space.apply_template(&tpl);
                        let _ = self.spaces_store.save_atomic();
                        self.status_msg = lang.t("spaces.saved_ok").into();
                    }
                }
            }
            ControlAction::DeleteSpaceTemplate(id) => {
                if self.spaces_store.remove_template(id) {
                    let _ = self.spaces_store.save_atomic();
                    self.status_msg = lang.t("spaces.template_saved").into();
                }
            }
            ControlAction::ResetSpaceTemplates => {
                self.spaces_store.reset_default_templates();
                let _ = self.spaces_store.save_atomic();
                self.status_msg = lang.t("spaces.templates_reset").into();
            }
            ControlAction::CreateSpaceFromPreset(preset) => {
                let next_id = self.spaces_store.next_id.max(1);
                let label = match preset {
                    glass_core::SpaceGridPreset::Split5050 => format!("Space {next_id} · 50/50"),
                    glass_core::SpaceGridPreset::ThreeColumns => format!("Space {next_id} · 3×"),
                    glass_core::SpaceGridPreset::MainAndSide => format!("Space {next_id} · 65/35"),
                };
                let mut profile = glass_win_shell::capture_current_space(next_id, label);
                if profile.slots.is_empty() {
                    self.status_msg = lang.t("spaces.empty_capture").into();
                } else {
                    profile.apply_preset(preset);
                    if self
                        .spaces_store
                        .try_add_space(profile.name, profile.slots)
                        .is_some()
                    {
                        let _ = self.spaces_store.save_atomic();
                        self.status_msg = lang.t("spaces.saved_ok").into();
                    } else {
                        self.status_msg = lang.t("spaces.limit_reached").into();
                    }
                }
            }
            ControlAction::RestoreSpace(id) => {
                if let Some(space) = self
                    .spaces_store
                    .spaces
                    .iter()
                    .find(|s| s.id == id)
                    .cloned()
                {
                    glass_win_shell::restore_space_layout_async(space);
                    self.status_msg = lang.t("spaces.restored_ok").into();
                }
            }
            ControlAction::ApplySpacePreset(id, preset) => {
                if let Some(space) = self.spaces_store.spaces.iter_mut().find(|s| s.id == id) {
                    space.apply_preset(preset);
                    let _ = self.spaces_store.save_atomic();
                    self.status_msg = lang.t("spaces.saved_ok").into();
                }
            }
            ControlAction::DeleteSpace(id) => {
                if self.config.general.confirm_destructive_actions {
                    return Some(DeferredAction::DeleteSpaceConfirmed(id));
                }
                if self.spaces_store.remove_space(id) {
                    let _ = self.spaces_store.save_atomic();
                }
            }
            ControlAction::RegisterNotifIdentity => {
                match glass_win_shell::register_sparse_package_identity() {
                    Ok(msg) | Err(msg) => self.status_msg = msg,
                }
                self.refresh_footprint();
            }
            ControlAction::UnregisterNotifIdentity => {
                match glass_win_shell::unregister_sparse_package_identity() {
                    Ok(msg) | Err(msg) => self.status_msg = msg,
                }
                self.refresh_footprint();
            }
            ControlAction::OpenWinNotifSettings => {
                glass_win_shell::open_notifications_settings();
            }
            ControlAction::SetLogLevel(lvl) => {
                self.config.privacy.log_level = lvl;
                self.on_draft_mutated();
            }
            ControlAction::ToggleDiagnosticMode => {
                self.config.privacy.diagnostic_mode = !self.config.privacy.diagnostic_mode;
                self.on_draft_mutated();
            }
            ControlAction::ExportDiagnostics => {
                return Some(DeferredAction::ExportDiagnostics(self.config.clone()));
            }
            // Backup & Restore
            ControlAction::SetRestoreCategory(cat) => {
                self.restore_category = cat;
            }
            ControlAction::CreateQuickBackup => match create_auto_backup(&self.config, "manual") {
                Ok(p) => {
                    self.refresh_backups();
                    self.status_msg = format!(
                        "{}: {}",
                        lang.t("bak.create_now"),
                        p.file_name().unwrap_or_default().to_string_lossy()
                    );
                }
                Err(e) => self.status_msg = e.to_string(),
            },
            ControlAction::ToggleAutoBackupBeforeUpdate => {
                let next = !self.config.backup.auto_backup_before_update;
                self.config.backup.auto_backup_before_update = next;
                self.config.updates.auto_backup_before_update = next;
                self.on_draft_mutated();
            }
            ControlAction::ExportBackupZip => {
                return Some(DeferredAction::ExportBackupZip(self.config.clone()));
            }
            ControlAction::ImportBackupFile => {
                return Some(DeferredAction::ImportBackupFile(
                    self.config.clone(),
                    self.restore_category,
                ));
            }
            ControlAction::OpenBackupsDir => {
                let d = active_backups_dir(&self.config);
                let _ = fs::create_dir_all(&d);
                open_folder_in_explorer(&d);
            }
            ControlAction::RestoreLocalBackup(p) => {
                match restore_backup(&self.config, &p, self.restore_category) {
                    Ok((merged, _)) => {
                        self.config = merged;
                        self.refresh_backups();
                        let (cfg, diff) = self.sync_committed_from_current();
                        self.status_msg = lang.t("set.backup_restored").into();
                        live_notify = Some((cfg, diff));
                    }
                    Err(e) => self.status_msg = e.to_string(),
                }
            }
            ControlAction::DeleteLocalBackup(p) => {
                if fs::remove_file(&p).is_ok() {
                    self.refresh_backups();
                    self.status_msg = lang.t("set.backup_deleted").into();
                }
            }
            // Footprint & Cleanup
            ControlAction::OpenFootprintPath(p) => {
                open_folder_in_explorer(&p);
            }
            ControlAction::ExportManifest => {
                return Some(DeferredAction::ExportManifest(self.manifest.clone()));
            }
            ControlAction::RemoveAutostartIntegration => {
                remove_all_registry_entries();
                self.autostart_enabled = false;
                self.config.general.autostart = false;
                let _ = self.config.save();
                self.refresh_footprint();
                let (cfg, diff) = self.sync_committed_from_current();
                self.status_msg = lang.t("set.registry_removed").into();
                live_notify = Some((cfg, diff));
            }
            ControlAction::ClearCache => {
                let rep = perform_safe_cleanup(
                    &CleanupOptions {
                        clear_cache: true,
                        ..Default::default()
                    },
                    None,
                );
                self.refresh_footprint();
                self.status_msg = format!(
                    "{}: {:.1} KB",
                    lang.t("fp.clear_cache"),
                    rep.bytes_freed as f64 / 1024.0
                );
            }
            ControlAction::ClearLogs => {
                let rep = perform_safe_cleanup(
                    &CleanupOptions {
                        clear_logs: true,
                        ..Default::default()
                    },
                    None,
                );
                self.refresh_footprint();
                self.status_msg = format!(
                    "{}: {:.1} KB",
                    lang.t("fp.clear_logs"),
                    rep.bytes_freed as f64 / 1024.0
                );
            }
            ControlAction::ClearUpdates => {
                let rep = perform_safe_cleanup(
                    &CleanupOptions {
                        clear_updates: true,
                        ..Default::default()
                    },
                    None,
                );
                self.refresh_footprint();
                self.status_msg = format!(
                    "{}: {:.1} KB",
                    lang.t("fp.clear_updates"),
                    rep.bytes_freed as f64 / 1024.0
                );
            }
            ControlAction::CleanUninstall => {
                return Some(DeferredAction::CleanUninstall);
            }
            // Updates & About
            ControlAction::SetUpdateChannel(ch) => {
                self.config.updates.channel = ch;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAutoCheckUpdates => {
                self.config.updates.auto_check = !self.config.updates.auto_check;
                self.on_draft_mutated();
            }
            ControlAction::CheckForUpdates => {
                if !matches!(
                    self.update_status,
                    UpdateUiStatus::Checking | UpdateUiStatus::Downloading { .. }
                ) {
                    self.update_status = UpdateUiStatus::Checking;
                    self.upd_spinner_phase = 0.0;
                    self.last_anim_tick = Some(Instant::now());
                    let upd_cfg = self.config.updates.clone();
                    let hwnd_raw = self.hwnd.0 as isize;
                    std::thread::spawn(move || {
                        let res = check_for_updates_sync(&upd_cfg);
                        if let Ok(mut g) = UPD_CHECK_MAILBOX.lock() {
                            *g = Some(res);
                        }
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_APP_UPD_CHECK_DONE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    });
                }
            }
            ControlAction::DownloadAndStageUpdate => {
                if self.staged_install.is_some() {
                    self.closed = true;
                    return None;
                }
                if let Some(rel) = self.latest_release.clone() {
                    if !matches!(self.update_status, UpdateUiStatus::Downloading { .. }) {
                        self.update_status = UpdateUiStatus::Downloading {
                            downloaded: 0,
                            total: 0,
                        };
                        self.upd_spinner_phase = 0.0;
                        self.upd_progress_spring.snap(0.0);
                        self.last_anim_tick = Some(Instant::now());
                        let cfg_clone = self.config.clone();
                        let hwnd_raw = self.hwnd.0 as isize;
                        std::thread::spawn(move || {
                            let res = stage_portable_update(&rel, &cfg_clone, |dl, tot| {
                                if let Ok(mut g) = UPD_PROGRESS_MAILBOX.lock() {
                                    *g = Some((dl, tot));
                                }
                                unsafe {
                                    let _ = PostMessageW(
                                        HWND(hwnd_raw as *mut _),
                                        WM_APP_UPD_PROGRESS,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            });
                            if let Ok(mut g) = UPD_STAGE_MAILBOX.lock() {
                                *g = Some(res);
                            }
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_APP_UPD_STAGE_DONE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        });
                    }
                }
            }
            ControlAction::SkipLatestVersion => {
                if let Some(ref rel) = self.latest_release {
                    self.config.updates.skipped_version = rel.version.to_string();
                    self.draft_mgr.committed.config.updates.skipped_version =
                        rel.version.to_string();
                    let _ = self.draft_mgr.committed.config.save();
                    set_discovered_update(None);
                    self.status_msg = format!("v{} — {}", rel.version, lang.t("upd.skip_version"));
                }
            }
            ControlAction::OpenGitHubReleases => {
                open_url_in_browser(GITHUB_RELEASES_URL);
            }
            ControlAction::OpenChangelog => {
                let target = self
                    .latest_release
                    .as_ref()
                    .map(|r| r.html_url.as_str())
                    .filter(|u| u.starts_with("https://"))
                    .unwrap_or(GITHUB_CHANGELOG_URL);
                open_url_in_browser(target);
            }
            ControlAction::ReportBug => {
                let storage_mode = paths::current_paths().mode_label().to_string();
                std::thread::spawn(move || {
                    let specs = get_system_specs();
                    let os_summary = format!("{} {}", specs.os_name, specs.os_build);
                    let url = build_bug_report_url(os_summary.trim(), &storage_mode);
                    open_url_in_browser(&url);
                });
            }
            ControlAction::RequestFeature => {
                open_url_in_browser(GITHUB_FEATURE_REQUEST_URL);
            }
            ControlAction::OpenDiscussions => {
                open_url_in_browser(GITHUB_DISCUSSIONS_URL);
            }
        }
        if !self.closed {
            self.render();
        }
        live_notify.map(|(cfg, diff)| DeferredAction::NotifyLive(cfg, diff))
    }
}

fn commit_slider_side_effects(st: &mut SettingsState, _kind: SliderKind) {
    st.on_draft_mutated();
}

fn execute_deferred_action(def: DeferredAction, owner_hwnd: HWND) {
    match def {
        DeferredAction::ExportBackupZip(cfg) => {
            let default_name = format!("GlassShell-v{APP_VERSION}-backup.zip");
            if let Some(dest) = pick_export_zip_path(owner_hwnd, &default_name) {
                let msg = match create_backup_zip(&cfg, &dest, "user-export") {
                    Ok(()) => format!("{}", dest.display()),
                    Err(e) => e.to_string(),
                };
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.status_msg = msg;
                            st.refresh_backups();
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::ImportBackupFile(cfg, category) => {
            if let Some(src) = pick_import_backup_path(owner_hwnd) {
                let res = restore_backup(&cfg, &src, category);
                let mut live: Option<(AppConfig, ConfigChangeSet)> = None;
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let lang = detect_os_lang(&st.config.general.language);
                            match res {
                                Ok((merged, prev)) => {
                                    st.config = merged;
                                    st.refresh_backups();
                                    live = Some(st.sync_committed_from_current());
                                    st.status_msg = format!(
                                        "{} ({} v{})",
                                        lang.t("set.backup_restored"),
                                        src.file_name().unwrap_or_default().to_string_lossy(),
                                        prev.manifest.app_version
                                    );
                                }
                                Err(e) => st.status_msg = e.to_string(),
                            }
                            st.render();
                        }
                    }
                });
                if let Some((applied_cfg, diff)) = live {
                    notify_apply_cb(&applied_cfg, &diff);
                }
            }
        }
        DeferredAction::RunFirstRunSetup => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    g.as_ref()
                        .map(|s| (s.config.theme.clone(), s.config.general.language.clone()))
                })
            });
            if let Some((theme, lang_code)) = snap {
                let input = glass_win_shell::detect_device_preset_input();
                let def = glass_core::FirstRunPresetSelection::from_device(&input);
                let lang = detect_os_lang(&lang_code);
                if let Some(chosen) = show_first_run_setup(&theme, lang, &input, &def) {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                glass_core::apply_first_run_preset(
                                    &mut st.config,
                                    &mut st.topbar_modules,
                                    &chosen,
                                    &input,
                                );
                                st.on_draft_mutated();
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::DeleteSpaceConfirmed(id) => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    g.as_ref().map(|s| {
                        let name = s
                            .spaces_store
                            .spaces
                            .iter()
                            .find(|sp| sp.id == id)
                            .map(|sp| sp.name.clone())
                            .unwrap_or_else(|| format!("Space {id}"));
                        (
                            s.config.theme.clone(),
                            detect_os_lang(&s.config.general.language),
                            name,
                        )
                    })
                })
            });
            if let Some((theme, lang, name)) = snap {
                let opts = glass_gfx::ConfirmDialogOptions {
                    title: lang.t("common.delete"),
                    message: &name,
                    confirm_label: lang.t("common.delete"),
                    cancel_label: lang.t("common.cancel"),
                    danger: true,
                    icon: glass_gfx::ConfirmDialogIcon::AppQuit,
                    rtl: lang.is_rtl(),
                    theme: &theme,
                };
                if glass_gfx::show_macos_confirm_dialog(&opts) {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                if st.spaces_store.remove_space(id) {
                                    let _ = st.spaces_store.save_atomic();
                                    st.render();
                                }
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::OpenNotifBannerPosPicker => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    let rect = s
                        .controls
                        .iter()
                        .find(|hc| matches!(hc.action, ControlAction::OpenNotifBannerPosPicker))
                        .map(|hc| hc.rect)?;
                    Some((
                        rect,
                        s.dpi,
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                        s.config.notifications.banner_position,
                    ))
                })
            });
            if let Some((rect, dpi, theme, lang, cur_pos)) = snap {
                let rtl = lang.is_rtl();
                let scale = (dpi / 96.0).max(1.0);
                let ax_dip = if rtl {
                    rect.left + 120.0
                } else {
                    rect.right - 120.0
                };
                let mut pt = POINT {
                    x: (ax_dip * scale).round() as i32,
                    y: (rect.bottom * scale).round() as i32,
                };
                // SAFETY: Converts valid client-space anchor coordinates of `owner_hwnd` to screen px.
                unsafe {
                    let _ = ClientToScreen(owner_hwnd, &mut pt);
                }
                let entries: Vec<PopoverEntry> = NotificationBannerPosition::ALL
                    .iter()
                    .enumerate()
                    .map(|(i, &pos)| PopoverEntry::Item {
                        id: i,
                        label: if pos == cur_pos {
                            format!("✓  {}", lang.t(pos.i18n_key()))
                        } else {
                            format!("     {}", lang.t(pos.i18n_key()))
                        },
                        danger: false,
                    })
                    .collect();
                if let Some(chosen_idx) = show_glass_popover_themed_rtl(
                    pt.x,
                    pt.y,
                    PopoverAnchor::BelowTopBar,
                    &theme,
                    rtl,
                    entries,
                ) {
                    if let Some(&pos) = NotificationBannerPosition::ALL.get(chosen_idx) {
                        SET_ST.with(|c| {
                            if let Ok(mut guard) = c.try_borrow_mut() {
                                if let Some(st) = guard.as_mut() {
                                    st.config.notifications.banner_position = pos;
                                    st.on_draft_mutated();
                                    st.render();
                                }
                            }
                        });
                    }
                }
            }
        }
        DeferredAction::ClearClipboardHistoryConfirmed => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    g.as_ref().map(|s| {
                        (
                            s.config.theme.clone(),
                            detect_os_lang(&s.config.general.language),
                        )
                    })
                })
            });
            if let Some((theme, lang)) = snap {
                let opts = glass_gfx::ConfirmDialogOptions {
                    title: lang.t("spot.cmd_clear_clipboard"),
                    message: lang.t("pt_cfg.clear_clipboard_desc"),
                    confirm_label: lang.t("common.delete"),
                    cancel_label: lang.t("common.cancel"),
                    danger: true,
                    icon: glass_gfx::ConfirmDialogIcon::AppQuit,
                    rtl: lang.is_rtl(),
                    theme: &theme,
                };
                if glass_gfx::show_macos_confirm_dialog(&opts) {
                    let _ = clear_clipboard_history();
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.refresh_footprint();
                                st.status_msg = lang.t("pt_cfg.clear_clipboard_done").into();
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::ShowWhatsNewPopup => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    g.as_ref()
                        .map(|s| (s.config.theme.clone(), s.config.general.language.clone()))
                })
            });
            if let Some((theme, lang_code)) = snap {
                let lang = detect_os_lang(&lang_code);
                let jump = show_whats_new_modal(&theme, lang);
                if let Some(tab) = jump {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                let prev = st.tab;
                                st.tab = tab;
                                st.snap_scroll(0.0);
                                st.search_query.clear();
                                st.search_focused = false;
                                st.highlighted_setting = None;
                                st.focus_idx = None;
                                st.reset_tab_control_springs();
                                st.start_tab_transition(prev, tab);
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::ExportDiagnostics(cfg) => {
            if let Some(dest) = pick_export_zip_path(owner_hwnd, "GlassShell-diagnostics.zip") {
                let specs = get_system_specs();
                let specs_txt = format!(
                    "OS: {} {}\nCPU: {}\nRAM: {}\nGPU: {}\n",
                    specs.os_name,
                    specs.os_build,
                    specs.processor,
                    specs.memory,
                    specs.graphics.join("; ")
                );
                let res = export_diagnostics_zip(&cfg, &specs_txt, is_autostart_enabled(), &dest);
                if res.is_ok() {
                    reveal_file_in_explorer(&dest);
                }
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.status_msg = match res {
                                Ok(()) => format!("{}", dest.display()),
                                Err(e) => e.to_string(),
                            };
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::ExportManifest(manifest) => {
            if let Some(dest) = pick_export_zip_path(owner_hwnd, "GlassShell-manifest.toml") {
                let toml_dest = dest.with_extension("toml");
                let res = export_manifest_to_path(&manifest, &toml_dest);
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.status_msg = match res {
                                Ok(()) => format!("{}", toml_dest.display()),
                                Err(e) => e.to_string(),
                            };
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::ResetDefaults => {
            let confirm = unsafe {
                let lang = SET_ST
                    .with(|c| {
                        c.try_borrow().ok().and_then(|g| {
                            g.as_ref()
                                .map(|s| detect_os_lang(&s.config.general.language))
                        })
                    })
                    .unwrap_or(UiLang::En);
                let msg_w: Vec<u16> = lang
                    .t("set.reset_confirm_msg")
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                let title_w: Vec<u16> = lang
                    .t("set.reset_confirm_title")
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                MessageBoxW(
                    owner_hwnd,
                    windows::core::PCWSTR(msg_w.as_ptr()),
                    windows::core::PCWSTR(title_w.as_ptr()),
                    MB_YESNO | MB_ICONWARNING,
                )
            };
            if confirm == IDYES {
                let mut live: Option<(AppConfig, ConfigChangeSet)> = None;
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let lang = detect_os_lang(&st.config.general.language);
                            let _ = create_auto_backup(&st.config, "pre-reset");
                            st.config = AppConfig::reset_defaults();
                            let _ = st.config.save();
                            st.refresh_backups();
                            live = Some(st.sync_committed_from_current());
                            st.status_msg = lang.t("set.reset_done").into();
                            st.render();
                        }
                    }
                });
                if let Some((applied_cfg, diff)) = live {
                    notify_apply_cb(&applied_cfg, &diff);
                }
            }
        }
        DeferredAction::CleanUninstall => {
            let confirm = unsafe {
                let lang = SET_ST
                    .with(|c| {
                        c.try_borrow().ok().and_then(|g| {
                            g.as_ref()
                                .map(|s| detect_os_lang(&s.config.general.language))
                        })
                    })
                    .unwrap_or(UiLang::En);
                let msg_w: Vec<u16> = lang
                    .t("set.uninstall_prompt")
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                let title_w: Vec<u16> = lang
                    .t("app.clean_uninstall_title")
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                MessageBoxW(
                    owner_hwnd,
                    windows::core::PCWSTR(msg_w.as_ptr()),
                    windows::core::PCWSTR(title_w.as_ptr()),
                    MB_YESNO | MB_ICONWARNING,
                )
            };
            if confirm == IDYES {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.uninstall_requested = true;
                            st.closed = true;
                        }
                    }
                });
            }
        }
        DeferredAction::NotifyLive(cfg, diff) => {
            notify_apply_cb(&cfg, &diff);
        }
    }
}

fn handle_settings_lbuttonup_safe(x: i32, y: i32) {
    let mut deferred: Option<(DeferredAction, HWND)> = None;

    SET_ST.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                let had_pressed = st.pressed_pos.take().is_some();
                if st.dragging_scrollbar.take().is_some() {
                    st.render();
                    return;
                }
                if let Some((kind, _, _)) = st.dragging_slider.take() {
                    commit_slider_side_effects(st, kind);
                    st.render();
                    return;
                }
                if let Some(drag) = st.dragging_preview_module.take() {
                    if drag.active {
                        st.topbar_modules.move_module_before_or_end(
                            drag.id.as_str(),
                            drag.target_zone,
                            drag.insert_before.map(|m| m.as_str()),
                        );
                        if let Some(idx) = st
                            .topbar_modules
                            .modules
                            .iter()
                            .position(|m| m.id == drag.id.as_str())
                        {
                            self_select_module(st, idx);
                        } else {
                            st.sync_legacy_topbar_flags_from_modules();
                        }
                    } else if let Some(idx) = st
                        .topbar_modules
                        .modules
                        .iter()
                        .position(|m| m.id == drag.id.as_str())
                    {
                        st.selected_module_idx = Some(idx);
                    }
                    st.render();
                    return;
                }
                if let Some((from_idx, cur_y)) = st.dragging_module.take() {
                    if !st.module_row_rects.is_empty() && from_idx < st.topbar_modules.modules.len()
                    {
                        let mut target_idx = st.module_row_rects[0].0;
                        for (row_idx, r) in &st.module_row_rects {
                            if cur_y > (r.top + r.bottom) * 0.5 {
                                target_idx = if from_idx < *row_idx {
                                    *row_idx
                                } else {
                                    (*row_idx + 1)
                                        .min(st.topbar_modules.modules.len().saturating_sub(1))
                                };
                            }
                        }
                        if target_idx != from_idx {
                            st.topbar_modules.move_module(from_idx, target_idx);
                            self_select_module(st, target_idx);
                        }
                    }
                    st.render();
                    return;
                }
                let xd = x as f32 * 96.0 / st.dpi;
                let yd = y as f32 * 96.0 / st.dpi;
                let owner = st.hwnd;
                if let Some(def) = st.handle_click(xd, yd) {
                    deferred = Some((def, owner));
                } else if had_pressed {
                    st.render();
                }
            }
        }
    });

    // Release mouse capture strictly after `SET_ST` has consumed drag/pressed state and dropped
    // its RefCell borrow so synchronous `WM_CAPTURECHANGED` cannot cancel the click or drag.
    unsafe {
        let _ = ReleaseCapture();
    }

    if let Some((def, owner_hwnd)) = deferred {
        execute_deferred_action(def, owner_hwnd);
    }
}

fn self_select_module(st: &mut SettingsState, target_idx: usize) {
    st.selected_module_idx = Some(target_idx);
    st.sync_legacy_topbar_flags_from_modules();
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        settings_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn settings_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut drag_window = false;
            let mut capture_pointer = false;
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let xd = x as f32 * 96.0 / st.dpi;
                        let yd = y as f32 * 96.0 / st.dpi;
                        let rtl = detect_os_lang(&st.config.general.language).is_rtl();
                        let preview_hit = if st.tab == SettingsTab::TopBar
                            && st.search_query.trim().is_empty()
                        {
                            st.preview_chip_rects
                                .iter()
                                .rev()
                                .find(|(_, _, r)| {
                                    xd >= r.left && xd <= r.right && yd >= r.top && yd <= r.bottom
                                })
                                .copied()
                        } else {
                            None
                        };
                        let drag_mod =
                            if st.tab == SettingsTab::TopBar && st.search_query.trim().is_empty() {
                                st.module_row_rects
                                    .iter()
                                    .find(|(_, r)| {
                                        let x_ok = if rtl {
                                            xd > r.left + 284.0 && xd <= r.right
                                        } else {
                                            xd >= r.left && xd < r.right - 284.0
                                        };
                                        x_ok && yd >= r.top && yd <= r.bottom
                                    })
                                    .map(|(idx, _)| *idx)
                            } else {
                                None
                            };

                        if let Some(sb_r) = st.scrollbar_rect {
                            if xd >= sb_r.left - 4.0
                                && xd <= sb_r.right + 4.0
                                && yd >= sb_r.top
                                && yd <= sb_r.bottom
                            {
                                st.dragging_scrollbar = Some((yd, st.scroll_y));
                                capture_pointer = true;
                                return;
                            }
                        }

                        if let Some((mod_id, zone, chip_r)) = preview_hit {
                            st.dragging_preview_module = Some(PreviewModuleDrag {
                                id: mod_id,
                                start_x: xd,
                                start_y: yd,
                                cur_x: xd,
                                cur_y: yd,
                                grab_offset_x: (xd - chip_r.left)
                                    .clamp(6.0, (chip_r.right - chip_r.left).max(16.0)),
                                chip_w: (chip_r.right - chip_r.left).max(24.0),
                                active: false,
                                target_zone: zone,
                                insert_before: None,
                                insert_x: chip_r.left,
                            });
                            capture_pointer = true;
                            st.render();
                        } else if let Some(sl) = st.sliders.iter().find(|s| {
                            xd >= s.hit_rect.left
                                && xd <= s.hit_rect.right
                                && yd >= s.hit_rect.top
                                && yd <= s.hit_rect.bottom
                        }) {
                            let (kind, left, right) = (sl.kind, sl.track_left, sl.track_right);
                            st.dragging_slider = Some((kind, left, right));
                            capture_pointer = true;
                            st.update_slider_from_x(kind, left, right, xd, rtl);
                        } else if let Some(idx) = drag_mod {
                            st.selected_module_idx = Some(idx);
                            st.dragging_module = Some((idx, yd));
                            capture_pointer = true;
                            st.render();
                        } else if yd < 42.0 {
                            let on_close = if rtl { xd >= st.w - 38.0 } else { xd <= 38.0 };
                            if !on_close {
                                drag_window = true;
                            } else {
                                st.pressed_pos = Some((xd, yd));
                                st.render();
                            }
                        } else {
                            let hit_ctrl = st.controls.iter().any(|c| {
                                xd >= c.rect.left
                                    && xd <= c.rect.right
                                    && yd >= c.rect.top
                                    && yd <= c.rect.bottom
                            });
                            if hit_ctrl {
                                st.pressed_pos = Some((xd, yd));
                                st.render();
                            }
                        }
                    }
                }
            });
            if capture_pointer {
                let _ = SetCapture(hwnd);
            } else if drag_window {
                let _ = ReleaseCapture();
                let _ = SendMessageW(
                    hwnd,
                    WM_NCLBUTTONDOWN,
                    WPARAM(HTCAPTION as usize),
                    LPARAM(0),
                );
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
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
                        let xd = x as f32 * 96.0 / st.dpi;
                        let yd = y as f32 * 96.0 / st.dpi;
                        let rtl = detect_os_lang(&st.config.general.language).is_rtl();
                        if let Some((start_y, start_scroll)) = st.dragging_scrollbar {
                            let visible_h = (st.h - CONTENT_BOTTOM_PAD - CONTENT_TOP).max(1.0);
                            let thumb_h =
                                st.scrollbar_rect.map(|r| r.bottom - r.top).unwrap_or(36.0);
                            let track_span = (visible_h - thumb_h).max(1.0);
                            let dy = yd - start_y;
                            let next_scroll = (start_scroll + dy * (st.max_scroll / track_span))
                                .clamp(0.0, st.max_scroll);
                            if (next_scroll - st.scroll_y).abs() > 0.05 {
                                st.snap_scroll(next_scroll);
                                st.render();
                            }
                        } else if let Some((kind, left, right)) = st.dragging_slider {
                            st.update_slider_from_x(kind, left, right, xd, rtl);
                        } else if st.dragging_preview_module.is_some() {
                            st.hover_pos = Some((xd, yd));
                            let mut should_render = false;
                            let zones = st.preview_zone_rects;
                            let chips = st.preview_chip_rects.clone();
                            if let Some(ref mut drag) = st.dragging_preview_module {
                                drag.cur_x = xd;
                                drag.cur_y = yd;
                                if !drag.active {
                                    let dist = (xd - drag.start_x).hypot(yd - drag.start_y);
                                    if dist >= 4.0 {
                                        drag.active = true;
                                    }
                                }
                                if drag.active {
                                    let (tz, before_id, ix) =
                                        resolve_preview_drop(xd, &zones, &chips, drag.id);
                                    drag.target_zone = tz;
                                    drag.insert_before = before_id;
                                    drag.insert_x = ix;
                                    should_render = true;
                                }
                            }
                            if should_render {
                                st.render();
                            }
                        } else if let Some((from_idx, prev_yd)) = st.dragging_module {
                            st.hover_pos = Some((xd, yd));
                            if (yd - prev_yd).abs() >= 1.0 {
                                st.dragging_module = Some((from_idx, yd));
                                st.render();
                            }
                        } else {
                            st.hover_pos = Some((xd, yd));
                            let next_hover = st.hit_test_hover(xd, yd);
                            if next_hover != st.hovered_target {
                                st.hovered_target = next_hover;
                                st.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        st.hover_pos = None;
                        let had_pressed = st.pressed_pos.take().is_some();
                        if st.hovered_target != HoverTarget::None || had_pressed {
                            st.hovered_target = HoverTarget::None;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            handle_settings_lbuttonup_safe(x, y);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.dragging_scrollbar = None;
                        let had_pressed = st.pressed_pos.take().is_some();
                        if let Some((kind, _, _)) = st.dragging_slider.take() {
                            commit_slider_side_effects(st, kind);
                        }
                        if st.dragging_preview_module.take().is_some()
                            || st.dragging_module.take().is_some()
                            || had_pressed
                        {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let rtl = detect_os_lang(&st.config.general.language).is_rtl();
                        let in_sidebar = st
                            .hover_pos
                            .map(|(hx, _)| {
                                if rtl {
                                    hx >= st.w - SIDE_W
                                } else {
                                    hx <= SIDE_W
                                }
                            })
                            .unwrap_or(false);
                        if in_sidebar && st.sidebar_max_scroll > 0.0 {
                            let base = if st.sidebar_scroll_spring.is_settled() {
                                st.sidebar_scroll_y
                            } else {
                                st.sidebar_scroll_spring.target
                            };
                            st.set_sidebar_scroll_target(base - delta as f32 * 0.45);
                            st.render();
                        } else if st.max_scroll > 0.0 {
                            let base = if st.scroll_spring.is_settled() {
                                st.scroll_y
                            } else {
                                st.scroll_spring.target
                            };
                            st.set_scroll_target(base - delta as f32 * 0.55);
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CHAR => {
            let ch = char::from_u32(wparam.0 as u32);
            if let Some(ch) = ch {
                if !ch.is_control() {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                if st.draft_mgr.close_confirm_open {
                                    return;
                                }
                                if ch == ' '
                                    && !st.search_focused
                                    && ((st.kb_nav && st.focus_idx.is_some())
                                        || (st.tab == SettingsTab::TopBar
                                            && st.search_query.is_empty()
                                            && st.selected_module_idx.is_some()))
                                {
                                    return;
                                }
                                if st.search_query.chars().count() < 48 {
                                    st.search_focused = true;
                                    st.search_query.push(ch);
                                    st.search_selected_idx = 0;
                                    st.highlighted_setting = None;
                                    st.scroll_y = 0.0;
                                    st.render();
                                }
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl_held = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            let alt_held = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
            let shift_held = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;

            let mut deferred: Option<(DeferredAction, HWND)> = None;

            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    let Some(st) = guard.as_mut() else { return };
                    let lang = detect_os_lang(&st.config.general.language);

                    if ctrl_held && vk == VK_F.0 && !st.draft_mgr.close_confirm_open {
                        st.search_focused = true;
                        st.kb_nav = false;
                        st.highlighted_setting = None;
                        st.render();
                        return;
                    }

                    if ctrl_held && vk == VK_S.0 {
                        let snap = st.current_snapshot();
                        if st.draft_mgr.is_dirty(&snap)
                            && st.draft_mgr.apply_state != ApplyBarState::Applying
                        {
                            st.start_async_apply();
                        }
                        return;
                    }

                    if ctrl_held
                        && vk == VK_Z.0
                        && !st.search_focused
                        && st.search_query.is_empty()
                        && st.draft_mgr.apply_state != ApplyBarState::Applying
                    {
                        let snap = st.current_snapshot();
                        if st.draft_mgr.is_dirty(&snap) {
                            let prev = st.draft_mgr.discard();
                            st.restore_snapshot(&prev);
                            st.status_msg = lang.t("set.changes_discarded").into();
                            st.render();
                        }
                        return;
                    }

                    if vk == VK_ESCAPE.0 {
                        if st.draft_mgr.close_confirm_open {
                            st.draft_mgr.close_confirm_open = false;
                            st.draft_mgr.pending_close_after_apply = false;
                            st.render();
                        } else if st.draft_mgr.review_open {
                            st.draft_mgr.review_open = false;
                            st.render();
                        } else if !st.search_query.is_empty() {
                            st.search_query.clear();
                            st.search_selected_idx = 0;
                            st.scroll_y = 0.0;
                            st.render();
                        } else if st.lang_dropdown_open {
                            st.lang_dropdown_open = false;
                            st.render();
                        } else if st.search_focused {
                            st.search_focused = false;
                            st.render();
                        } else if st.kb_nav {
                            st.kb_nav = false;
                            st.focus_idx = None;
                            st.render();
                        } else {
                            st.request_close();
                            if !st.closed {
                                st.render();
                            }
                        }
                        return;
                    }

                    if vk == VK_BACK.0 {
                        if !st.search_query.is_empty() {
                            st.search_query.pop();
                            st.search_selected_idx = 0;
                            st.scroll_y = 0.0;
                            st.render();
                        }
                        return;
                    }

                    if vk == VK_TAB.0 {
                        if !st.focus_targets.is_empty() {
                            st.search_focused = false;
                            st.kb_nav = true;
                            let len = st.focus_targets.len();
                            let next = match st.focus_idx {
                                None => {
                                    if shift_held {
                                        len - 1
                                    } else {
                                        0
                                    }
                                }
                                Some(cur) => {
                                    if shift_held {
                                        if cur == 0 {
                                            len - 1
                                        } else {
                                            cur - 1
                                        }
                                    } else {
                                        (cur + 1) % len
                                    }
                                }
                            };
                            st.focus_idx = Some(next);
                            if let Some(target) = st.focus_targets.get(next).copied() {
                                let rect_opt = match target {
                                    FocusTarget::Control(ci) => st.controls.get(ci).map(|c| c.rect),
                                    FocusTarget::Slider(si) => {
                                        st.sliders.get(si).map(|s| s.hit_rect)
                                    }
                                };
                                if let Some(r) = rect_opt {
                                    let view_bottom = st.h - CONTENT_BOTTOM_PAD;
                                    let in_content = if lang.is_rtl() {
                                        r.right < st.w - SIDE_W
                                    } else {
                                        r.left > SIDE_W
                                    };
                                    if in_content && st.max_scroll > 0.0 {
                                        if r.bottom > view_bottom - 12.0 {
                                            st.scroll_y = (st.scroll_y
                                                + (r.bottom - (view_bottom - 24.0)))
                                                .clamp(0.0, st.max_scroll);
                                        } else if r.top < CONTENT_TOP + 12.0 {
                                            st.scroll_y = (st.scroll_y
                                                - ((CONTENT_TOP + 24.0) - r.top))
                                                .clamp(0.0, st.max_scroll);
                                        }
                                    }
                                }
                            }
                            st.render();
                        }
                        return;
                    }

                    if vk == VK_RETURN.0 && !st.search_query.trim().is_empty() {
                        let matches = st.cached_search_matches(lang);
                        if !matches.is_empty() {
                            let idx = st.search_selected_idx.min(matches.len() - 1);
                            let m = &matches[idx];
                            if let Some(def) = st.dispatch_action(ControlAction::JumpToSetting(
                                m.entry.tab,
                                m.entry.id,
                            )) {
                                deferred = Some((def, st.hwnd));
                            }
                        }
                        return;
                    }

                    if (vk == VK_RETURN.0 || vk == VK_SPACE.0) && st.kb_nav {
                        if let Some(FocusTarget::Control(ci)) = st.focused_target() {
                            if let Some(ctrl) = st.controls.get(ci) {
                                let act = ctrl.action.clone();
                                if let Some(def) = st.dispatch_action(act) {
                                    deferred = Some((def, st.hwnd));
                                }
                                return;
                            }
                        }
                    }

                    if (vk == VK_LEFT.0 || vk == VK_RIGHT.0) && st.kb_nav {
                        if let Some(FocusTarget::Slider(si)) = st.focused_target() {
                            if let Some(sl) = st.sliders.get(si).copied() {
                                let (min, max) = sl.kind.range();
                                let cur = sl.kind.read(&st.config, &st.battery);
                                let step = ((max - min) * 0.05).max(0.05);
                                let rtl = lang.is_rtl();
                                let dir = if (vk == VK_RIGHT.0) ^ rtl { 1.0 } else { -1.0 };
                                let next_val = (cur + dir * step).clamp(min, max);
                                sl.kind.write(&mut st.config, &mut st.battery, next_val);
                                commit_slider_side_effects(st, sl.kind);
                                st.render();
                                return;
                            }
                        }
                    }

                    if vk == VK_PRIOR.0 || vk == VK_NEXT.0 || vk == VK_HOME.0 || vk == VK_END.0 {
                        if st.max_scroll > 0.0 {
                            let page = (st.h - CONTENT_BOTTOM_PAD - CONTENT_TOP - 40.0).max(80.0);
                            let base = if st.scroll_spring.is_settled() {
                                st.scroll_y
                            } else {
                                st.scroll_spring.target
                            };
                            let target = match vk {
                                x if x == VK_PRIOR.0 => (base - page).max(0.0),
                                x if x == VK_NEXT.0 => (base + page).min(st.max_scroll),
                                x if x == VK_HOME.0 => 0.0,
                                _ => st.max_scroll,
                            };
                            st.set_scroll_target(target);
                            st.render();
                        }
                        return;
                    }

                    if matches!(vk, x if x == VK_UP.0 || x == VK_DOWN.0 || x == VK_SPACE.0) {
                        if !st.search_query.trim().is_empty() && (vk == VK_UP.0 || vk == VK_DOWN.0)
                        {
                            let matches = st.cached_search_matches(lang);
                            if !matches.is_empty() {
                                if vk == VK_UP.0 {
                                    st.search_selected_idx =
                                        st.search_selected_idx.saturating_sub(1);
                                } else {
                                    st.search_selected_idx =
                                        (st.search_selected_idx + 1).min(matches.len() - 1);
                                }
                                st.render();
                            }
                            return;
                        }

                        if st.tab == SettingsTab::TopBar
                            && st.search_query.trim().is_empty()
                            && st.selected_module_idx.is_some()
                        {
                            let len = st.topbar_modules.modules.len();
                            if len == 0 {
                                return;
                            }
                            if vk == VK_UP.0 {
                                let idx = st.selected_module_idx.unwrap_or(0);
                                if alt_held && idx > 0 {
                                    st.topbar_modules.move_module(idx, idx - 1);
                                    st.selected_module_idx = Some(idx - 1);
                                    st.sync_legacy_topbar_flags_from_modules();
                                } else {
                                    st.selected_module_idx = Some(idx.saturating_sub(1));
                                }
                                st.render();
                                return;
                            } else if vk == VK_DOWN.0 {
                                let idx = st.selected_module_idx.unwrap_or(0);
                                if alt_held && idx + 1 < len {
                                    st.topbar_modules.move_module(idx, idx + 1);
                                    st.selected_module_idx = Some(idx + 1);
                                    st.sync_legacy_topbar_flags_from_modules();
                                } else {
                                    st.selected_module_idx = Some((idx + 1).min(len - 1));
                                }
                                st.render();
                                return;
                            } else if vk == VK_SPACE.0 {
                                if let Some(idx) = st.selected_module_idx {
                                    if let Some(m) = st.topbar_modules.modules.get_mut(idx) {
                                        m.mode = m.mode.cycle();
                                        st.sync_legacy_topbar_flags_from_modules();
                                        st.render();
                                    }
                                }
                                return;
                            }
                        }

                        if alt_held && (vk == VK_UP.0 || vk == VK_DOWN.0) {
                            let cur_i = SettingsTab::ALL
                                .iter()
                                .position(|&t| t == st.tab)
                                .unwrap_or(0);
                            let next_i = if vk == VK_UP.0 {
                                cur_i.saturating_sub(1)
                            } else {
                                (cur_i + 1).min(SettingsTab::ALL.len() - 1)
                            };
                            let next_tab = SettingsTab::ALL[next_i];
                            let _ = st.dispatch_action(ControlAction::SelectTab(next_tab));
                            return;
                        }

                        if (vk == VK_UP.0 || vk == VK_DOWN.0) && st.max_scroll > 0.0 {
                            let step = 48.0;
                            st.scroll_y = if vk == VK_UP.0 {
                                (st.scroll_y - step).max(0.0)
                            } else {
                                (st.scroll_y + step).min(st.max_scroll)
                            };
                            st.render();
                        }
                    }
                }
            });

            if let Some((def, owner_hwnd)) = deferred {
                execute_deferred_action(def, owner_hwnd);
            }
            LRESULT(0)
        }
        WM_APP_UPD_CHECK_DONE => {
            let res = UPD_CHECK_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some(res) = res {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            match &res {
                                UpdateCheckResult::UpdateAvailable(rel) => {
                                    set_discovered_update(Some(rel.clone()));
                                    st.latest_release = Some(rel.clone());
                                    if st.motion_tokens().enabled {
                                        st.upd_card_enter_spring.snap(0.0);
                                        st.upd_card_enter_spring.set_target(1.0);
                                    } else {
                                        st.upd_card_enter_spring.snap(1.0);
                                    }
                                }
                                UpdateCheckResult::Skipped(rel) => {
                                    set_discovered_update(None);
                                    st.latest_release = Some(rel.clone());
                                }
                                UpdateCheckResult::UpToDate { .. }
                                | UpdateCheckResult::Disabled => {
                                    set_discovered_update(None);
                                    st.latest_release = None;
                                }
                                UpdateCheckResult::OfflineOrError(_) => {}
                            }
                            st.update_status = UpdateUiStatus::Result(res);
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_UPD_PROGRESS => {
            let prog = UPD_PROGRESS_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some((downloaded, total)) = prog {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if total > 0 {
                                let frac = (downloaded as f32 / total as f32).clamp(0.0, 1.0);
                                if st.motion_tokens().enabled {
                                    st.upd_progress_spring.set_target(frac);
                                } else {
                                    st.upd_progress_spring.snap(frac);
                                }
                            }
                            st.update_status = UpdateUiStatus::Downloading { downloaded, total };
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_UPD_STAGE_DONE => {
            let res = UPD_STAGE_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some(res) = res {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let lang = detect_os_lang(&st.config.general.language);
                            match res {
                                Ok(staged) => {
                                    st.upd_progress_spring.snap(1.0);
                                    if st.motion_tokens().enabled {
                                        st.upd_card_enter_spring.snap(0.0);
                                        st.upd_card_enter_spring.set_target(1.0);
                                    } else {
                                        st.upd_card_enter_spring.snap(1.0);
                                    }
                                    st.staged_install = Some(staged.clone());
                                    st.update_status = UpdateUiStatus::ReadyToInstall(staged);
                                    st.status_msg = lang.t("upd.ready").into();
                                }
                                Err(e) => {
                                    st.update_status = UpdateUiStatus::Error(e.clone());
                                    st.status_msg = e;
                                }
                            }
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_APPLY_DONE => {
            let res = APPLY_RESULT_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some(res) = res {
                let mut live_notify: Option<(AppConfig, ConfigChangeSet)> = None;
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let lang = detect_os_lang(&st.config.general.language);
                            let snap = st.current_snapshot();
                            let applied_cfg = res.applied_snapshot.config.clone();
                            let applied_diff = res.diff;
                            let autostart_changed = res.autostart_changed;
                            let desktop_ctx_changed = res.desktop_ctx_changed;
                            let ok = st.draft_mgr.finish_apply(&snap, res, lang);
                            if applied_diff.privacy {
                                set_log_level(if applied_cfg.privacy.diagnostic_mode {
                                    LogLevel::Debug
                                } else {
                                    applied_cfg.privacy.log_level
                                });
                            }
                            if autostart_changed || desktop_ctx_changed {
                                st.manifest = collect_system_footprint_full(
                                    st.draft_mgr.committed.system.autostart_enabled,
                                    glass_win_shell::has_app_registry_key(),
                                    st.draft_mgr.committed.system.desktop_context_menu_enabled,
                                    None,
                                );
                            }
                            if applied_diff.any() {
                                live_notify = Some((applied_cfg, applied_diff));
                            }
                            if ok && st.draft_mgr.pending_close_after_apply {
                                st.closed = true;
                            } else {
                                st.render();
                            }
                        }
                    }
                });
                if let Some((cfg, diff)) = live_notify {
                    notify_apply_cb(&cfg, &diff);
                }
            }
            LRESULT(0)
        }
        WM_APP_BATTERY_REPORT_DONE => {
            let res = BATTERY_REPORT_MAILBOX
                .lock()
                .ok()
                .and_then(|mut g| g.take());
            if let Some(report) = res {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.battery_report_busy = false;
                            let lang = detect_os_lang(&st.config.general.language);
                            st.status_msg = match report {
                                Some(p) => format!("{}", p.display()),
                                None => lang.t("set.power_failed").into(),
                            };
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dpi = new_dpi;
                            let w_px = (r.right - r.left).max(1);
                            let h_px = (r.bottom - r.top).max(1);
                            st.w = w_px as f32 * 96.0 / new_dpi;
                            st.h = h_px as f32 * 96.0 / new_dpi;
                            let rad_px = (DesignTokens::from_theme(&st.config.theme).radii.window
                                * new_dpi
                                / 96.0)
                                .round() as i32;
                            if let Some(ref bd) = st.backdrop {
                                bd.sync_pair_rounded(
                                    hwnd,
                                    HWND_TOPMOST,
                                    r.left,
                                    r.top,
                                    w_px,
                                    h_px,
                                    rad_px,
                                    SWP_NOZORDER | SWP_NOACTIVATE,
                                    st.config.theme.blur_enabled,
                                );
                            } else {
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND::default(),
                                    r.left,
                                    r.top,
                                    w_px,
                                    h_px,
                                    SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            }
                            let _ = st.surface.resize(w_px as u32, h_px as u32, new_dpi);
                            st.font_cache.get_mut().1.clear();
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGED => {
            SET_ST.with(|c| {
                if let Ok(guard) = c.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        if st.config.theme.blur_enabled {
                            if let Some(ref bd) = st.backdrop {
                                let mut rc = RECT::default();
                                if GetWindowRect(hwnd, &mut rc).is_ok() {
                                    bd.move_behind(
                                        hwnd,
                                        rc.left,
                                        rc.top,
                                        rc.right - rc.left,
                                        rc.bottom - rc.top,
                                    );
                                }
                            }
                        }
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.request_close();
                        if !st.closed {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn show_settings_window(initial: AppConfig) -> SettingsOutcome {
    show_settings_window_tab(initial, SettingsTab::General)
}

pub fn show_settings_window_tab(initial: AppConfig, initial_tab: SettingsTab) -> SettingsOutcome {
    show_settings_window_with_apply(initial, initial_tab, |_, _| {})
}

pub fn show_settings_window_with_apply<F>(
    initial: AppConfig,
    initial_tab: SettingsTab,
    mut on_apply: F,
) -> SettingsOutcome
where
    F: FnMut(&AppConfig, &ConfigChangeSet),
{
    if SET_OPEN.swap(true, Ordering::SeqCst) {
        return SettingsOutcome::Closed(initial);
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            APPLY_CB.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    *g = None;
                }
            });
            SET_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;
    if let Ok(mut m) = APPLY_RESULT_MAILBOX.lock() {
        *m = None;
    }
    if let Ok(mut m) = BATTERY_REPORT_MAILBOX.lock() {
        *m = None;
    }
    APPLY_CB.with(|cell| {
        *cell.borrow_mut() = Some(ScopedApplyCb {
            data: (&mut on_apply as *mut F).cast(),
            call: call_scoped_apply_cb::<F>,
        });
    });
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return SettingsOutcome::Closed(initial);
        };
        SET_REG.with(|reg| {
            if !*reg.borrow() {
                let app_icon = windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                    hinstance,
                    glass_gfx::APP_ICON_RES_ID,
                )
                .unwrap_or_default();
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(settings_wnd_proc),
                    hInstance: hinstance.into(),
                    hIcon: app_icon,
                    hIconSm: app_icon,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellSettings"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST,
            w!("GlassShellSettings"),
            w!("GlassShell Settings"),
            WS_POPUP,
            0,
            0,
            10,
            10,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return SettingsOutcome::Closed(initial);
        };

        let backdrop =
            GlassBackdropWindow::new_with_blur(initial.theme.dark_mode, initial.theme.blur_enabled);
        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let wa_x = mon.work_rect.left;
        let wa_y = mon.work_rect.top;
        let wa_w_px = (mon.work_rect.right - mon.work_rect.left).max(800);
        let wa_h_px = (mon.work_rect.bottom - mon.work_rect.top).max(600);
        let work_w_dip = wa_w_px as f32 * 96.0 / dpi;
        let work_h_dip = wa_h_px as f32 * 96.0 / dpi;
        let w_dip = 920.0_f32.min((work_w_dip - 48.0).max(740.0));
        let h_dip = 650.0_f32.min((work_h_dip - 48.0).max(520.0));
        let w_px = (w_dip * dpi / 96.0).round() as i32;
        let h_px = (h_dip * dpi / 96.0).round() as i32;
        let x_px = wa_x + (wa_w_px - w_px) / 2;
        let y_px = wa_y + (wa_h_px - h_px) / 2;

        let Ok(surface) = GfxSurface::new_with_options(
            hwnd,
            w_px as u32,
            h_px as u32,
            dpi,
            initial.performance.hardware_acceleration,
        ) else {
            let _ = DestroyWindow(hwnd);
            return SettingsOutcome::Closed(initial);
        };

        if let Some(ref bd) = backdrop {
            let rad_px =
                (DesignTokens::from_theme(&initial.theme).radii.window * dpi / 96.0).round() as i32;
            bd.sync_pair_rounded(
                hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                rad_px,
                SWP_SHOWWINDOW,
                initial.theme.blur_enabled,
            );
        } else {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
        }

        let autostart_enabled = is_autostart_enabled();
        let desktop_context_menu_enabled = is_desktop_context_menu_enabled();
        let win_taskbar = read_windows_taskbar_settings();
        let manifest = collect_system_footprint_full(
            autostart_enabled,
            glass_win_shell::has_app_registry_key(),
            desktop_context_menu_enabled,
            None,
        );
        let local_backups = list_local_backups(&initial);
        let update_history = load_update_history();
        let battery = get_battery_details();
        let mut initial = initial;
        let mut topbar_modules = TopBarModulesConfig::load_or_create();
        initial.topbar.clock_centered = topbar_modules.is_clock_centered();
        if initial.topbar.weather.enabled != topbar_modules.is_weather_enabled() {
            if topbar_modules.is_weather_enabled() {
                initial.topbar.weather.enabled = true;
            } else {
                topbar_modules.sync_weather_enabled(true);
            }
        }
        let committed_snapshot = SettingsSnapshot {
            config: initial.clone(),
            topbar_modules: topbar_modules.clone(),
            system: SystemDraft::from_full_state(
                autostart_enabled,
                desktop_context_menu_enabled,
                win_taskbar,
                &battery,
            ),
        };

        let hardware = detect_hardware_capabilities();
        let initial_motion =
            MotionTokens::from_config(&initial.animations, hardware.os_reduced_motion);
        let mut open_spring = Spring::new(
            if initial_motion.enabled { 0.0 } else { 1.0 },
            initial_motion.open_spring,
        );
        open_spring.set_target(1.0);

        let cached_release = get_discovered_update();
        let (init_upd_status, init_latest_rel, mut upd_card_enter_spring) =
            if let Some(rel) = cached_release {
                let mut sp = Spring::new(
                    if initial_motion.enabled && initial_tab == SettingsTab::UpdatesAbout {
                        0.0
                    } else {
                        1.0
                    },
                    initial_motion.snappy_spring,
                );
                sp.set_target(1.0);
                (
                    UpdateUiStatus::Result(UpdateCheckResult::UpdateAvailable(rel.clone())),
                    Some(rel),
                    sp,
                )
            } else {
                (
                    UpdateUiStatus::Idle,
                    None,
                    Spring::new(1.0, initial_motion.snappy_spring),
                )
            };
        if !initial_motion.enabled {
            upd_card_enter_spring.snap(1.0);
        }

        let mut st = SettingsState {
            hwnd,
            backdrop,
            surface,
            font_cache: RefCell::new((0, HashMap::new())),
            sidebar_pill_y: Spring::new(0.0, SpringConfig::MACOS_PILL_GLIDE),
            sidebar_pill_initialized: false,
            open_spring,
            tab_transition_spring: Spring::new(1.0, SpringConfig::MACOS_TAB_SPRING),
            tab_transition_dir: 1.0,
            scroll_spring: Spring::new(0.0, SpringConfig::MACOS_SLIDE),
            sidebar_scroll_spring: Spring::new(0.0, SpringConfig::MACOS_SLIDE),
            footer_actions_spring: Spring::new(0.0, SpringConfig::NORMALIZED_SNAPPY),
            upd_spinner_phase: 0.0,
            upd_progress_spring: Spring::new(0.0, initial_motion.layout_spring),
            upd_card_enter_spring,
            seg_springs: RefCell::new(HashMap::new()),
            toggle_springs: RefCell::new(HashMap::new()),
            last_anim_tick: None,
            config: initial.clone(),
            autostart_enabled,
            desktop_context_menu_enabled,
            win_taskbar,
            battery,
            draft_mgr: SettingsDraftManager::new(committed_snapshot),
            battery_report_busy: false,
            hardware,
            manifest,
            local_backups,
            update_history,
            restore_category: BackupCategory::All,
            update_status: init_upd_status,
            latest_release: init_latest_rel,
            tab: initial_tab,
            search_query: String::new(),
            search_focused: false,
            search_selected_idx: 0,
            search_cache: RefCell::new(None),
            highlighted_setting: None,
            pending_scroll_to_setting: None,
            lang_dropdown_open: false,
            spaces_info_open: false,
            dpi,
            w: w_dip,
            h: h_dip,
            scroll_y: 0.0,
            max_scroll: 0.0,
            sidebar_scroll_y: 0.0,
            sidebar_max_scroll: 0.0,
            scrollbar_rect: None,
            dragging_scrollbar: None,
            hover_pos: None,
            pressed_pos: None,
            hovered_target: HoverTarget::None,
            tracking_mouse: false,
            controls: Vec::new(),
            sliders: Vec::new(),
            focus_targets: Vec::new(),
            focus_idx: None,
            kb_nav: false,
            dragging_slider: None,
            topbar_modules,
            spaces_store: glass_core::SpacesStore::load(),
            selected_module_idx: None,
            dragging_module: None,
            module_row_rects: Vec::new(),
            preview_zone_rects: [
                (TopBarZone::Left, D2D_RECT_F::default()),
                (TopBarZone::Center, D2D_RECT_F::default()),
                (TopBarZone::Right, D2D_RECT_F::default()),
            ],
            preview_chip_rects: Vec::new(),
            dragging_preview_module: None,
            status_msg: String::new(),
            enter_topbar_edit_requested: false,
            open_widget_gallery_requested: false,
            open_spaces_editor_requested: None,
            uninstall_requested: false,
            staged_install: None,
            closed: false,
        };
        st.render();
        SET_ST.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register(hwnd);

        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

        let mut msg = MSG::default();
        'modal: loop {
            let (closed, animating) = SET_ST.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| (s.closed, s.has_active_animations())))
                    .unwrap_or((true, false))
            });
            if closed {
                break;
            }
            if animating {
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        break 'modal;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let still_open = SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.closed {
                                return false;
                            }
                            let now = Instant::now();
                            let dt = st
                                .last_anim_tick
                                .map(|prev| now.duration_since(prev).as_secs_f32())
                                .unwrap_or(1.0 / 60.0)
                                .clamp(0.0002, 0.05);
                            st.last_anim_tick = Some(now);
                            st.step_animations(dt);
                            st.render();
                            return true;
                        }
                    }
                    false
                });
                if !still_open {
                    break;
                }
                wait_for_vblank_or_fallback();
            } else {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.last_anim_tick = None;
                        }
                    }
                });
                let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
                if ret.0 == 0 {
                    PostQuitMessage(msg.wParam.0 as i32);
                    break;
                }
                if ret.0 < 0 {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let outcome = SET_ST.with(|c| {
            if let Some(st) = c.borrow_mut().take() {
                if let Some(staged) = st.staged_install {
                    SettingsOutcome::InstallStagedUpdate(staged)
                } else if st.uninstall_requested {
                    SettingsOutcome::CleanUninstall { delete_exe: false }
                } else if st.enter_topbar_edit_requested {
                    SettingsOutcome::EnterTopBarEditMode(st.draft_mgr.committed.config)
                } else if st.open_widget_gallery_requested {
                    SettingsOutcome::OpenWidgetGallery(st.draft_mgr.committed.config)
                } else if let Some(template_id) = st.open_spaces_editor_requested {
                    SettingsOutcome::OpenSpacesEditor {
                        config: st.draft_mgr.committed.config,
                        template_id,
                    }
                } else {
                    SettingsOutcome::Closed(st.draft_mgr.committed.config)
                }
            } else {
                SettingsOutcome::Closed(initial)
            }
        });
        let _ = DestroyWindow(hwnd);
        if let Ok(mut g) = UPD_CHECK_MAILBOX.lock() {
            *g = None;
        }
        if let Ok(mut g) = UPD_PROGRESS_MAILBOX.lock() {
            *g = None;
        }
        if let Ok(mut g) = UPD_STAGE_MAILBOX.lock() {
            *g = None;
        }
        if let Ok(mut g) = APPLY_RESULT_MAILBOX.lock() {
            *g = None;
        }
        if let Ok(mut g) = BATTERY_REPORT_MAILBOX.lock() {
            *g = None;
        }
        glass_gfx::trim_gpu_memory();
        outcome
    }
}

pub(crate) fn resolve_preview_drop(
    x_dip: f32,
    zones: &[(TopBarZone, D2D_RECT_F); 3],
    chips: &[(TopBarModuleId, TopBarZone, D2D_RECT_F)],
    dragged_id: TopBarModuleId,
) -> (TopBarZone, Option<TopBarModuleId>, f32) {
    let mut best_zone = zones[0].0;
    let mut best_rect = zones[0].1;
    let mut best_dist = f32::INFINITY;
    for &(z, r) in zones {
        if x_dip >= r.left && x_dip <= r.right {
            best_zone = z;
            best_rect = r;
            break;
        }
        let d = if x_dip < r.left {
            r.left - x_dip
        } else {
            x_dip - r.right
        };
        if d < best_dist {
            best_dist = d;
            best_zone = z;
            best_rect = r;
        }
    }

    let mut zone_chips: Vec<(TopBarModuleId, D2D_RECT_F)> = chips
        .iter()
        .copied()
        .filter(|&(id, z, _)| z == best_zone && id != dragged_id)
        .map(|(id, _, r)| (id, r))
        .collect();
    zone_chips.sort_by(|a, b| {
        a.1.left
            .partial_cmp(&b.1.left)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    if zone_chips.is_empty() {
        let ix = match best_zone {
            TopBarZone::Left => best_rect.left + 6.0,
            TopBarZone::Center => (best_rect.left + best_rect.right) * 0.5,
            TopBarZone::Right => best_rect.right - 6.0,
        };
        return (best_zone, None, ix);
    }

    for &(id, r) in &zone_chips {
        let mid = (r.left + r.right) * 0.5;
        if x_dip < mid {
            return (
                best_zone,
                Some(id),
                (r.left - 2.0).max(best_rect.left + 3.0),
            );
        }
    }
    let last_r = zone_chips.last().map(|(_, r)| *r).unwrap_or(best_rect);
    (
        best_zone,
        None,
        (last_r.right + 2.0).min(best_rect.right - 3.0),
    )
}

pub(crate) fn hit_test_hover_rects(
    x: f32,
    y: f32,
    scrollbar_rect: Option<D2D_RECT_F>,
    controls: &[HitControl],
    sliders: &[SliderTrack],
    module_row_rects: &[(usize, D2D_RECT_F)],
) -> HoverTarget {
    let contains = |r: D2D_RECT_F| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
    if let Some(sr) = scrollbar_rect {
        if contains(sr) {
            return HoverTarget::Scrollbar;
        }
    }
    for (idx, c) in controls.iter().enumerate().rev() {
        if contains(c.rect) {
            return HoverTarget::Control(idx);
        }
    }
    for (idx, s) in sliders.iter().enumerate().rev() {
        if contains(s.hit_rect) {
            return HoverTarget::Slider(idx);
        }
    }
    for &(mod_idx, r) in module_row_rects.iter().rev() {
        if contains(r) {
            return HoverTarget::ModuleRow(mod_idx);
        }
    }
    HoverTarget::None
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_core::footprint::InstallationManifest;
    use glass_win_shell::{BatteryDetails, HardwareProfile};
    use std::sync::{Mutex, OnceLock};

    static TEST_SET_GFX_LOCK: Mutex<()> = Mutex::new(());
    static TEST_SET_CLS: OnceLock<()> = OnceLock::new();

    unsafe extern "system" fn test_settings_host_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    #[test]
    fn settings_ui_renders_all_13_tabs_and_search_across_themes_and_rtl() {
        let _lock = TEST_SET_GFX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let hwnd = unsafe {
            let hinst = GetModuleHandleW(None).unwrap();
            let cls = w!("GlassShellSettingsTestHost");
            TEST_SET_CLS.get_or_init(|| {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(test_settings_host_proc),
                    hInstance: hinst.into(),
                    lpszClassName: cls,
                    ..Default::default()
                };
                RegisterClassExW(&wc);
            });
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW,
                cls,
                w!("Test"),
                WS_POPUP,
                0,
                0,
                920,
                650,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            )
            .unwrap()
        };

        let surf = GfxSurface::new_with_options(hwnd, 920, 650, 96.0, false)
            .expect("WARP GfxSurface should initialize");
        let bat_init = BatteryDetails {
            present: true,
            percent: 82,
            is_charging: false,
            ac_online: false,
            battery_saver: false,
            remaining_secs: Some(7200),
            time_to_full_secs: None,
            power_rate_mw: None,
            remaining_capacity_mwh: None,
            max_capacity_mwh: None,
            power_mode: glass_win_shell::PowerMode::Balanced,
            screen_timeout_dc_min: 5,
            sleep_timeout_dc_min: 15,
            battery_saver_threshold: 20,
        };
        let modules_init = TopBarModulesConfig::default_minimal();
        let snap_init = SettingsSnapshot {
            config: AppConfig::default(),
            topbar_modules: modules_init.clone(),
            system: SystemDraft::from_state(false, &bat_init),
        };
        let mut st = SettingsState {
            hwnd,
            backdrop: None,
            surface: surf,
            font_cache: RefCell::new((0, HashMap::new())),
            sidebar_pill_y: Spring::new(0.0, SpringConfig::MACOS_PILL_GLIDE),
            sidebar_pill_initialized: false,
            open_spring: Spring::new(1.0, SpringConfig::NORMALIZED_SNAPPY),
            tab_transition_spring: Spring::new(1.0, SpringConfig::MACOS_TAB_SPRING),
            tab_transition_dir: 1.0,
            scroll_spring: Spring::new(0.0, SpringConfig::MACOS_SLIDE),
            sidebar_scroll_spring: Spring::new(0.0, SpringConfig::MACOS_SLIDE),
            footer_actions_spring: Spring::new(0.0, SpringConfig::NORMALIZED_SNAPPY),
            upd_spinner_phase: 0.0,
            upd_progress_spring: Spring::new(0.0, SpringConfig::MACOS_SLIDE),
            upd_card_enter_spring: Spring::new(1.0, SpringConfig::NORMALIZED_SNAPPY),
            seg_springs: RefCell::new(HashMap::new()),
            toggle_springs: RefCell::new(HashMap::new()),
            last_anim_tick: None,
            config: AppConfig::default(),
            autostart_enabled: false,
            desktop_context_menu_enabled: false,
            win_taskbar: WindowsTaskbarSettings::default(),
            battery: bat_init,
            draft_mgr: SettingsDraftManager::new(snap_init),
            battery_report_busy: false,
            hardware: HardwareProfile {
                logical_cores: 8,
                total_ram_mb: 16384,
                avail_ram_mb: 8192,
                gpu_name: "WARP".into(),
                gpu_vram_mb: 0,
                is_software_warp_only: true,
                os_reduced_motion: false,
                os_dark_theme: true,
            },
            manifest: InstallationManifest {
                app_name: APP_NAME.into(),
                app_version: APP_VERSION.into(),
                storage_mode: "Portable".into(),
                updated_unix_secs: 0,
                entries: vec![
                    glass_core::footprint::FootprintEntry {
                        name: "Configuration".into(),
                        location: "%GLASSSHELL_DIR%\\Data\\config.toml".into(),
                        kind: glass_core::footprint::FootprintKind::ConfigFile,
                        purpose: "Portable shell configuration".into(),
                        required: true,
                        optional: false,
                        user_enabled: true,
                        removable: false,
                        ownership: glass_core::footprint::OwnershipStatus::ConfirmedOwned,
                        size_bytes: 4096,
                        exists: true,
                    },
                    glass_core::footprint::FootprintEntry {
                        name: "Autostart".into(),
                        location:
                            "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\\GlassShell"
                                .into(),
                        kind: glass_core::footprint::FootprintKind::RegistryValue,
                        purpose: "Optional login integration".into(),
                        required: false,
                        optional: true,
                        user_enabled: false,
                        removable: true,
                        ownership: glass_core::footprint::OwnershipStatus::DetectedLegacy,
                        size_bytes: 0,
                        exists: false,
                    },
                ],
            },
            local_backups: Vec::new(),
            update_history: Vec::new(),
            restore_category: BackupCategory::All,
            update_status: UpdateUiStatus::Idle,
            latest_release: None,
            tab: SettingsTab::General,
            search_query: String::new(),
            search_focused: false,
            search_selected_idx: 0,
            search_cache: RefCell::new(None),
            highlighted_setting: None,
            pending_scroll_to_setting: None,
            lang_dropdown_open: false,
            spaces_info_open: false,
            dpi: 96.0,
            w: 920.0,
            h: 650.0,
            scroll_y: 0.0,
            max_scroll: 0.0,
            sidebar_scroll_y: 0.0,
            sidebar_max_scroll: 0.0,
            scrollbar_rect: None,
            dragging_scrollbar: None,
            hover_pos: None,
            pressed_pos: None,
            hovered_target: HoverTarget::None,
            tracking_mouse: false,
            controls: Vec::new(),
            sliders: Vec::new(),
            focus_targets: Vec::new(),
            focus_idx: None,
            kb_nav: false,
            dragging_slider: None,
            topbar_modules: TopBarModulesConfig::default_minimal(),
            spaces_store: glass_core::SpacesStore::default(),
            selected_module_idx: None,
            dragging_module: None,
            module_row_rects: Vec::new(),
            preview_zone_rects: [
                (TopBarZone::Left, D2D_RECT_F::default()),
                (TopBarZone::Center, D2D_RECT_F::default()),
                (TopBarZone::Right, D2D_RECT_F::default()),
            ],
            preview_chip_rects: Vec::new(),
            dragging_preview_module: None,
            status_msg: String::new(),
            enter_topbar_edit_requested: false,
            open_widget_gallery_requested: false,
            open_spaces_editor_requested: None,
            uninstall_requested: false,
            staged_install: None,
            closed: false,
        };

        for (dark, lang_code) in [(true, "en"), (false, "uk"), (true, "ar")] {
            st.config.theme.dark_mode = dark;
            st.config.general.language = lang_code.into();
            st.search_query.clear();

            for &tab in SettingsTab::ALL {
                st.tab = tab;
                st.scroll_y = 0.0;
                st.render();
                assert!(
                    st.surface.brush_cache_len() <= 64,
                    "brush cache exceeded 64 on {tab:?}"
                );
                assert!(!st.controls.is_empty());
            }

            // Active search results
            st.search_query = "dock".into();
            st.render();
            assert!(!st.controls.is_empty());

            // Empty search state
            st.search_query = "zzzz_missing_setting".into();
            st.render();
        }

        // Verify ApplyChangesBar states, Review Drawer, and Unsaved Close Modal across Dark/Light/RTL
        st.search_query.clear();
        st.tab = SettingsTab::General;
        st.config.dock.icon_size = 64.0;
        st.config.performance.hardware_acceleration = !st.config.performance.hardware_acceleration;
        for (dark, lang_code) in [(true, "en"), (false, "uk"), (true, "ar")] {
            st.config.theme.dark_mode = dark;
            st.config.general.language = lang_code.into();
            let lang = detect_os_lang(&st.config.general.language);
            let snap = st.current_snapshot();
            let count = st.draft_mgr.sync_dirty_state(&snap, lang);
            assert!(count >= 2);

            st.draft_mgr.review_open = true;
            st.draft_mgr.close_confirm_open = false;
            st.render();
            assert!(!st.controls.is_empty());

            st.draft_mgr.review_open = false;
            st.draft_mgr.close_confirm_open = true;
            st.render();
            assert_eq!(st.controls.len(), 4);

            st.draft_mgr.close_confirm_open = false;
            for state in [
                ApplyBarState::UpToDate,
                ApplyBarState::Applying,
                ApplyBarState::Applied,
                ApplyBarState::Failed,
            ] {
                st.draft_mgr.apply_state = state;
                st.render();
            }
        }

        // Verify entrance, tab transition, scroll, sidebar, segmented, toggle, and footer springs converge to idle (0% CPU)
        st.config.animations.enabled = true;
        st.config.animations.reduced_motion = false;
        st.open_spring.snap(0.0);
        st.open_spring.set_target(1.0);
        st.tab = SettingsTab::General;
        st.render();
        st.start_tab_transition(SettingsTab::General, SettingsTab::TopBar);
        st.tab = SettingsTab::TopBar;
        st.render();
        let scroll_goal = st.max_scroll.min(120.0);
        assert!(scroll_goal > 20.0, "TopBar tab should be scrollable");
        st.set_scroll_target(scroll_goal);
        let _ = st.sync_seg_spring("tb.monitor_target", 0);
        let _ = st.sync_seg_spring("tb.monitor_target", 1);
        let _ = st.sync_toggle_spring("tb.clock_24h", false);
        let _ = st.sync_toggle_spring("tb.clock_24h", true);
        st.draft_mgr.apply_state = ApplyBarState::Dirty { count: 1 };
        st.render();
        assert!(st.has_active_animations());
        for _ in 0..240 {
            if !st.step_animations(1.0 / 60.0) {
                break;
            }
        }
        assert!(
            !st.has_active_animations(),
            "settings springs must settle cleanly to preserve 0% idle CPU"
        );
        assert!((st.open_spring.value - 1.0).abs() < 0.02);
        assert!((st.tab_transition_spring.value - 1.0).abs() < 0.02);
        assert!((st.scroll_y - scroll_goal).abs() < 1.0);
        assert!(st.surface.brush_cache_len() <= 64);

        // Verify Reduced Motion snaps immediately in 0 frames
        st.config.animations.reduced_motion = true;
        st.start_tab_transition(SettingsTab::Appearance, SettingsTab::UpdatesAbout);
        st.set_scroll_target(0.0);
        st.tab = SettingsTab::UpdatesAbout;
        st.render();
        assert!(!st.has_active_animations());
        assert!((st.tab_transition_spring.value - 1.0).abs() < 0.001);
        assert!(st.scroll_y.abs() < 0.001);

        drop(st);
        glass_gfx::shutdown_shared_gfx();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn scoped_apply_cb_blocks_reentrant_invocation_without_aliasing() {
        let slot: RefCell<Option<ScopedApplyCb>> = RefCell::new(None);
        let mut call_count = 0usize;
        let mut reentrant_result = Some(true);

        let mut cb = |cfg: &AppConfig, diff: &ConfigChangeSet| {
            call_count += 1;
            if call_count == 1 {
                // Attempt re-entrant invocation on the exact same slot from inside `&mut F`.
                reentrant_result = Some(ScopedApplyCb::invoke_guarded(&slot, cfg, diff));
            }
        };

        fn make_scoped_cb<F: FnMut(&AppConfig, &ConfigChangeSet)>(f: &mut F) -> ScopedApplyCb {
            ScopedApplyCb {
                data: (f as *mut F).cast(),
                call: call_scoped_apply_cb::<F>,
            }
        }
        *slot.borrow_mut() = Some(make_scoped_cb(&mut cb));

        let cfg = AppConfig::default();
        let diff = ConfigChangeSet::default();
        assert!(ScopedApplyCb::invoke_guarded(&slot, &cfg, &diff));
        assert_eq!(reentrant_result, Some(false));
        assert_eq!(call_count, 1);

        // Slot must be cleanly restored after the first call finishes.
        assert!(ScopedApplyCb::invoke_guarded(&slot, &cfg, &diff));
        assert_eq!(call_count, 2);

        *slot.borrow_mut() = None;
    }

    #[test]
    fn hit_test_hover_detects_target_changes_only_when_crossing_controls() {
        let controls = vec![
            HitControl {
                rect: D2D_RECT_F {
                    left: 10.0,
                    top: 10.0,
                    right: 110.0,
                    bottom: 40.0,
                },
                action: ControlAction::ToggleBlur,
                focusable: true,
            },
            HitControl {
                rect: D2D_RECT_F {
                    left: 10.0,
                    top: 50.0,
                    right: 110.0,
                    bottom: 80.0,
                },
                action: ControlAction::ToggleTopBar,
                focusable: true,
            },
        ];
        let sliders = vec![SliderTrack {
            hit_rect: D2D_RECT_F {
                left: 200.0,
                top: 10.0,
                right: 320.0,
                bottom: 36.0,
            },
            track_left: 200.0,
            track_right: 320.0,
            kind: SliderKind::GlassOpacity,
        }];
        let scrollbar = Some(D2D_RECT_F {
            left: 890.0,
            top: 60.0,
            right: 904.0,
            bottom: 200.0,
        });
        let module_rows = vec![(
            0usize,
            D2D_RECT_F {
                left: 10.0,
                top: 100.0,
                right: 200.0,
                bottom: 132.0,
            },
        )];

        assert_eq!(
            hit_test_hover_rects(5.0, 5.0, scrollbar, &controls, &sliders, &module_rows),
            HoverTarget::None
        );
        assert_eq!(
            hit_test_hover_rects(6.0, 5.0, scrollbar, &controls, &sliders, &module_rows),
            HoverTarget::None
        );
        assert_eq!(
            hit_test_hover_rects(20.0, 20.0, scrollbar, &controls, &sliders, &module_rows),
            HoverTarget::Control(0)
        );
        assert_eq!(
            hit_test_hover_rects(80.0, 25.0, scrollbar, &controls, &sliders, &module_rows),
            HoverTarget::Control(0)
        );
        assert_eq!(
            hit_test_hover_rects(30.0, 60.0, scrollbar, &controls, &sliders, &module_rows),
            HoverTarget::Control(1)
        );
        assert_eq!(
            hit_test_hover_rects(250.0, 20.0, scrollbar, &controls, &sliders, &module_rows),
            HoverTarget::Slider(0)
        );
        assert_eq!(
            hit_test_hover_rects(895.0, 100.0, scrollbar, &controls, &sliders, &module_rows),
            HoverTarget::Scrollbar
        );
        assert_eq!(
            hit_test_hover_rects(50.0, 115.0, scrollbar, &controls, &sliders, &module_rows),
            HoverTarget::ModuleRow(0)
        );
    }

    #[test]
    fn preview_drop_resolves_cross_zone_and_slot_order() {
        let zones = [
            (
                TopBarZone::Left,
                D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: 160.0,
                    bottom: 36.0,
                },
            ),
            (
                TopBarZone::Center,
                D2D_RECT_F {
                    left: 166.0,
                    top: 0.0,
                    right: 300.0,
                    bottom: 36.0,
                },
            ),
            (
                TopBarZone::Right,
                D2D_RECT_F {
                    left: 306.0,
                    top: 0.0,
                    right: 560.0,
                    bottom: 36.0,
                },
            ),
        ];
        let chips = vec![
            (
                TopBarModuleId::Logo,
                TopBarZone::Left,
                D2D_RECT_F {
                    left: 8.0,
                    top: 6.0,
                    right: 32.0,
                    bottom: 30.0,
                },
            ),
            (
                TopBarModuleId::Clock,
                TopBarZone::Center,
                D2D_RECT_F {
                    left: 210.0,
                    top: 6.0,
                    right: 252.0,
                    bottom: 30.0,
                },
            ),
            (
                TopBarModuleId::Wifi,
                TopBarZone::Right,
                D2D_RECT_F {
                    left: 420.0,
                    top: 6.0,
                    right: 448.0,
                    bottom: 30.0,
                },
            ),
            (
                TopBarModuleId::Volume,
                TopBarZone::Right,
                D2D_RECT_F {
                    left: 454.0,
                    top: 6.0,
                    right: 482.0,
                    bottom: 30.0,
                },
            ),
        ];

        // Drop Clock before Wifi in Right zone
        let (tz, before, _ix) = resolve_preview_drop(425.0, &zones, &chips, TopBarModuleId::Clock);
        assert_eq!(tz, TopBarZone::Right);
        assert_eq!(before, Some(TopBarModuleId::Wifi));

        // Drop Wifi into Center zone after Clock
        let (tz2, before2, _ix2) =
            resolve_preview_drop(270.0, &zones, &chips, TopBarModuleId::Wifi);
        assert_eq!(tz2, TopBarZone::Center);
        assert_eq!(before2, None);

        // Drop Volume before Logo in Left zone
        let (tz3, before3, _ix3) =
            resolve_preview_drop(10.0, &zones, &chips, TopBarModuleId::Volume);
        assert_eq!(tz3, TopBarZone::Left);
        assert_eq!(before3, Some(TopBarModuleId::Logo));
    }
}
