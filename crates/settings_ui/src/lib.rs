pub mod about;
mod actions;
mod apply;
pub mod draft;
pub mod first_run;
pub mod model;
mod render;
pub mod search;
pub mod sheets;
pub mod tabs;
mod wallpaper;
pub mod whats_new_modal;
mod window_proc;

pub use about::{show_about_window, show_about_window_themed};
pub use first_run::show_first_run_setup;
pub use model::{SettingsOutcome, SettingsTab};
pub use sheets::show_legacy_migration_sheet;
pub use whats_new_modal::{show_whats_new_modal, tab_from_id};
use window_proc::settings_wnd_proc;

use crate::draft::{
    execute_apply_transaction, wallpaper_targets, ApplyBackend, ApplyPayload, ApplyWorkerResult,
    SettingsDraftManager, SettingsSnapshot, SystemDraft, WallpaperChoice,
};
use crate::model::{
    reset_section_to_defaults, ControlAction, FocusTarget, HitControl, HoverTarget, SettingsState,
    SidebarGroup, SliderKind, SliderTrack, UpdateUiStatus,
};
use crate::tabs::{
    render_tab_content, side_w, view_top, CONTENT_BOTTOM_PAD, CONTENT_TOP, HEADER_H,
};
use glass_core::backup::{
    active_backups_dir, create_auto_backup, create_backup_zip, delete_local_backup, inspect_backup,
    list_local_backups, merge_restored_config, restore_backup, BackupCategory,
};
use glass_core::diagnostics::export_diagnostics_zip;
use glass_core::footprint::{
    collect_system_footprint_full, export_manifest_to_path, save_manifest,
};
use glass_core::logging::set_log_level;
use glass_core::meta::{
    build_bug_report_url, APP_VERSION, DONATE_URL, GITHUB_CHANGELOG_URL, GITHUB_DISCUSSIONS_URL,
    GITHUB_FEATURE_REQUEST_URL, GITHUB_RELEASES_URL,
};
use glass_core::paths;
use glass_core::updater::{load_update_history, ReleaseInfo, UpdateCheckResult};
use glass_core::ChromaticEdgeMode;
use glass_core::{
    AppConfig, ConfigChangeSet, LogLevel, ModuleVisibility, Spring, SpringConfig, SurfaceRole,
    ThemeConfig, ThemeMode, TopBarModuleId, TopBarModulesConfig, WallpaperConfig, WallpaperMode,
    R_POPOVER, R_WINDOW,
};
use glass_gfx::{
    color_with_alpha, dpi_from_wm_dpichanged, draw_apply_changes_bar_animated, draw_button,
    draw_floating_glass_pill, draw_focus_ring, draw_inset_row_divider, draw_mini_badge,
    draw_modal_scrim, draw_search_field, draw_specular_rim, draw_tooltip_bubble,
    draw_traffic_lights, draw_vec_battery_glyph, draw_vec_dock_glyph, draw_vec_file_image,
    draw_vec_gear, draw_vec_lock, draw_vec_refresh, draw_vec_reset_ccw, draw_vec_theme,
    force_foreground_window, measure_apply_bar_rects, monitor_from_cursor, perf_trace_enabled,
    perf_trace_record_frame, show_color_editor_popover, show_glass_popover_themed_rtl,
    ActiveModalGuard, ApplyBarLabels, ApplyBarState, ButtonVariant, ColorEditorOptions,
    ControlState, DesignTokens, FontWeight, GfxSurface, MotionTokens, PopoverAnchor, PopoverEntry,
    StatusTone, TextAlign, TrafficLightKind,
};
use glass_gfx::{draw_glass_sheen, draw_hover_glint, fill_glass_cutout};
use glass_win_shell::{
    apply_wallpaper_picture, apply_wallpaper_solid_color, apply_windows_taskbar_settings,
    check_for_updates_sync, clear_clipboard_history, clear_wallpaper_caches,
    decode_wallpaper_hero_preview_bgra, decode_wallpaper_thumbnail_bgra,
    detect_hardware_capabilities, detect_os_lang, enumerate_wallpaper_monitors,
    extract_accent_from_wallpaper_file, generate_and_open_battery_report, get_battery_details,
    get_current_windows_wallpaper, get_system_specs, import_custom_wallpaper, is_autostart_enabled,
    is_desktop_context_menu_enabled, is_desktop_context_menu_ours, is_windows_dark_theme_enabled,
    list_slideshow_candidates, list_wallpaper_catalog, open_battery_settings,
    open_folder_in_explorer, open_url_in_browser, open_windows_taskbar_settings,
    perform_safe_cleanup, pick_export_zip_path, pick_import_backup_path, pick_wallpaper_folder,
    pick_wallpaper_images, prepare_wallpaper_for_apply, read_windows_taskbar_settings,
    reclaim_topmost, remove_all_registry_entries, remove_custom_wallpaper,
    restore_and_focus_window, restore_previous_wallpaper, reveal_file_in_explorer, set_autostart,
    set_battery_saver_threshold, set_desktop_context_menu_enabled, set_power_mode,
    set_screen_timeout_dc_minutes, set_sleep_timeout_dc_minutes, stage_portable_update,
    wallpaper_fx_cache_bytes, yield_topmost_to_foreground, CleanupOptions, SlideshowScheduler,
    StagedUpdate, WallpaperColorAnalysis, WallpaperSource, WindowsTaskbarSettings,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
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
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowRect, LoadCursorW, PostMessageW,
    RegisterClassExW, SendMessageW, SetWindowPos, ShowWindow, HMENU, HTCAPTION, HWND_TOPMOST,
    IDC_ARROW, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_MINIMIZE, SW_SHOW,
    WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_DROPFILES, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCLBUTTONDOWN, WM_RBUTTONDOWN, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOPMOST,
    WS_POPUP,
};

const WM_APP_UPD_CHECK_DONE: u32 = WM_APP + 210;
const WM_APP_UPD_PROGRESS: u32 = WM_APP + 211;
const WM_APP_UPD_STAGE_DONE: u32 = WM_APP + 212;
const WM_APP_APPLY_DONE: u32 = WM_APP + 213;
const WM_APP_BATTERY_REPORT_DONE: u32 = WM_APP + 214;
const WM_APP_WP_THUMB_READY: u32 = WM_APP + 215;
const WM_APP_WP_HERO_READY: u32 = WM_APP + 216;
const WM_APP_WP_APPLY_DONE: u32 = WM_APP + 217;
const WM_APP_WP_IMPORT_DONE: u32 = WM_APP + 218;
/// Another window was activated: let it cover Settings.
const WM_APP_YIELD_TOPMOST: u32 = WM_APP + 219;
/// Settings was activated while a dialog blocks it: the focus belongs to the dialog.
const WM_APP_FOCUS_DIALOG: u32 = WM_APP + 220;

struct WpThumbDecoded {
    tab_gen: u64,
    path: String,
    width: u32,
    height: u32,
    bgra: Vec<u8>,
    analysis: WallpaperColorAnalysis,
}

struct WpHeroDecoded {
    tab_gen: u64,
    path: String,
    dim_pct: u8,
    blur_pct: u8,
    width: u32,
    height: u32,
    bgra: Vec<u8>,
    analysis: WallpaperColorAnalysis,
}

/// A wallpaper that was sent to Windows at once (double click, menu, slideshow, restore).
struct WpApplied {
    choice: WallpaperChoice,
    accent: Option<[u8; 3]>,
}

struct WpApplyDone {
    session_gen: u64,
    done_key: &'static str,
    result: Result<WpApplied, String>,
}

struct WpImportDone {
    session_gen: u64,
    imported: usize,
    last_path: Option<std::path::PathBuf>,
    error: Option<String>,
}

static SETTINGS_SESSION_GEN: AtomicU64 = AtomicU64::new(1);
static UPD_CHECK_MAILBOX: Mutex<Option<(u64, UpdateCheckResult)>> = Mutex::new(None);
static UPD_PROGRESS_MAILBOX: Mutex<Option<(u64, (u64, u64))>> = Mutex::new(None);
static UPD_STAGE_MAILBOX: Mutex<Option<(u64, Result<StagedUpdate, String>)>> = Mutex::new(None);
type ApplyDone = (u64, ApplyWorkerResult, Option<[u8; 3]>);
static APPLY_RESULT_MAILBOX: Mutex<Option<ApplyDone>> = Mutex::new(None);
static BATTERY_REPORT_MAILBOX: Mutex<Option<(u64, Option<std::path::PathBuf>)>> = Mutex::new(None);
static WP_THUMB_MAILBOX: Mutex<Vec<WpThumbDecoded>> = Mutex::new(Vec::new());
static WP_HERO_MAILBOX: Mutex<Option<WpHeroDecoded>> = Mutex::new(None);
static WP_APPLY_MAILBOX: Mutex<Option<WpApplyDone>> = Mutex::new(None);
static WP_IMPORT_MAILBOX: Mutex<Option<WpImportDone>> = Mutex::new(None);
static DISCOVERED_UPDATE: Mutex<Option<ReleaseInfo>> = Mutex::new(None);
static CACHED_UPDATE_CHECK: Mutex<Option<UpdateCheckResult>> = Mutex::new(None);
static AUTO_START_UPD_DOWNLOAD: AtomicBool = AtomicBool::new(false);
static TEST_NOTIF_HANDLER: Mutex<
    Option<fn(&glass_win_shell::CapturedNotification, &AppConfig, glass_core::UiLang)>,
> = Mutex::new(None);

/// Registers the live UI handler invoked when the user clicks `Test Notification` inside
/// Settings Center so the Liquid Glass banner renders immediately in portable single-exe mode.
pub fn set_test_notification_handler(
    handler: fn(&glass_win_shell::CapturedNotification, &AppConfig, glass_core::UiLang),
) {
    if let Ok(mut g) = TEST_NOTIF_HANDLER.lock() {
        *g = Some(handler);
    }
}

static STAY_HANDLER: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// Runs when the user answers "stay" to the question about unsaved changes: whatever asked Settings
/// to close and waits for that has to be given up.
pub fn set_stay_handler(handler: fn()) {
    if STAY_HANDLER.set(handler).is_err() {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Debug,
            "settings",
            "the stay handler is already set",
        );
    }
}

/// Stores a newly discovered release (e.g. from the background startup update check) so opening
/// Settings Center immediately displays it instead of resetting to `Idle`.
pub fn set_discovered_update(release: Option<ReleaseInfo>) {
    if let Ok(mut g) = DISCOVERED_UPDATE.lock() {
        *g = release.clone();
    }
    if let Some(rel) = release {
        if let Ok(mut g) = CACHED_UPDATE_CHECK.lock() {
            *g = Some(UpdateCheckResult::UpdateAvailable(rel));
        }
    }
}

/// Caches the latest background/manual update check result so `Updates & About` displays
/// up-to-date, skipped, or offline status silently without needing a popup or extra request.
pub fn set_cached_update_check(result: Option<UpdateCheckResult>) {
    let discovered = match &result {
        Some(UpdateCheckResult::UpdateAvailable(rel)) => Some(rel.clone()),
        _ => None,
    };
    if let Ok(mut g) = DISCOVERED_UPDATE.lock() {
        *g = discovered;
    }
    if let Ok(mut g) = CACHED_UPDATE_CHECK.lock() {
        *g = result;
    }
}

/// Returns the cached update check result, if any.
pub fn get_cached_update_check() -> Option<UpdateCheckResult> {
    CACHED_UPDATE_CHECK.lock().ok().and_then(|g| g.clone())
}

/// Requests that the next Settings open on `Updates & About` immediately start the existing
/// signed `HTTPS + SHA-256 + ECDSA P-256` download/verify/stage flow (used by `[Update Now]`).
pub fn set_auto_start_update_download(enabled: bool) {
    AUTO_START_UPD_DOWNLOAD.store(enabled, Ordering::Release);
}

fn take_auto_start_update_download() -> bool {
    AUTO_START_UPD_DOWNLOAD.swap(false, Ordering::AcqRel)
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
    ImportBackupFile,
    RestoreLocalBackupModal(std::path::PathBuf),
    DeleteLocalBackup(std::path::PathBuf),
    ExportDiagnostics(AppConfig),
    ExportManifest(glass_core::footprint::InstallationManifest),
    ResetDefaults,
    ResetSectionConfirm(SettingsTab),
    OpenColorEditor,
    OpenWallpaperSolidColorEditor,
    WallpaperContextMenu {
        path: std::path::PathBuf,
        source: WallpaperSource,
        screen_x: i32,
        screen_y: i32,
    },
    ImportWallpaperImages,
    ChooseSlideshowFolder,
    AddSlideshowFolder,
    ExtractWallpaperAccentNow(std::path::PathBuf),
    SendTestNotification,
    RunFirstRunSetup,
    ShowWhatsNewPopup,
    DeleteSpaceConfirmed(u64),
    ClearClipboardHistoryConfirmed,
    OpenChoices {
        anchor: D2D_RECT_F,
        items: Vec<(String, bool, ControlAction)>,
    },
    CleanUninstall,
    NotifyLive(AppConfig, ConfigChangeSet),
}

/// Edge of a sheet lying over other content: a hairline, or the High Contrast border.
pub(crate) fn draw_sheet_edge(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tokens: &DesignTokens,
) {
    if !tokens.solid {
        draw_specular_rim(surface, rect, radius, tokens, 1.0);
        return;
    }
    if let Ok(line) = surface.get_or_create_brush(tokens.border) {
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            surface.d2d_ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: radius,
                    radiusY: radius,
                },
                &line,
                1.0,
                None,
            );
        }
    }
}

/// Space between groups of the sidebar; the groups carry no headings.
const SIDEBAR_GROUP_GAP: f32 = 13.0;

/// A white glyph on a small coloured tile, one colour per page.
fn draw_sidebar_tab_tile(surface: &GfxSurface, tab: SettingsTab, cx: f32, cy: f32) {
    use glass_core::icon_tile as c;
    const HALF: f32 = 10.0;
    let [r, g, b] = match tab {
        SettingsTab::General | SettingsTab::PowerTools => c::GRAY,
        SettingsTab::Appearance
        | SettingsTab::Dock
        | SettingsTab::StartMenu
        | SettingsTab::Displays
        | SettingsTab::FootprintCleanup => c::BLUE,
        SettingsTab::Wallpaper | SettingsTab::TopBar | SettingsTab::BackupRestore => c::TEAL,
        SettingsTab::Animations | SettingsTab::Performance => c::ORANGE,
        SettingsTab::Previews => c::PURPLE,
        SettingsTab::Island => c::INDIGO,
        SettingsTab::Spaces => c::PINK,
        SettingsTab::NotificationsPrivacy | SettingsTab::Music => c::RED,
        SettingsTab::Battery | SettingsTab::UpdatesAbout => c::GREEN,
    }
    .map(|v| v as f32 / 255.0);
    if let Ok(fill) = surface.get_or_create_brush(D2D1_COLOR_F { r, g, b, a: 1.0 }) {
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx - HALF,
                        top: cy - HALF,
                        right: cx + HALF,
                        bottom: cy + HALF,
                    },
                    radiusX: 5.5,
                    radiusY: 5.5,
                },
                &fill,
            );
        }
    }
    let white = D2D1_COLOR_F {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    draw_sidebar_tab_icon(surface, tab, cx, cy, 13.0, white);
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
        SettingsTab::StartMenu => {
            let _ = glass_gfx::draw_vec_start_menu(surface, cx, cy, size, color);
        }
        SettingsTab::Previews => {
            let _ = glass_gfx::draw_vec_windows(surface, cx, cy, size, color);
        }
        SettingsTab::TopBar => {
            let _ = glass_gfx::draw_vec_top_bar(surface, cx, cy, size, color);
        }
        SettingsTab::Island => {
            let _ = glass_gfx::draw_vec_island(surface, cx, cy, size, color);
        }
        SettingsTab::Displays => {
            let _ = glass_gfx::draw_vec_display(surface, cx, cy, size, color);
        }
        SettingsTab::Spaces => {
            let _ = glass_gfx::draw_vec_widgets_grid(surface, cx, cy, size, color);
        }
        SettingsTab::Appearance => {
            let _ = draw_vec_theme(surface, cx, cy, size, color);
        }
        SettingsTab::Wallpaper => {
            let _ = draw_vec_file_image(surface, cx, cy, size, color);
        }
        SettingsTab::Animations => {
            let _ = glass_gfx::draw_vec_motion(surface, cx, cy, size, color);
        }
        SettingsTab::Music => {
            let _ = glass_gfx::draw_vec_music_note(surface, cx, cy, size, color);
        }
        SettingsTab::Performance => {
            let _ = glass_gfx::draw_vec_gauge(surface, cx, cy, size, color);
        }
        SettingsTab::Battery => {
            let _ = draw_vec_battery_glyph(surface, cx, cy, size, color);
        }
        SettingsTab::PowerTools => {
            let _ = glass_gfx::draw_vec_wand(surface, cx, cy, size, color);
        }
        SettingsTab::NotificationsPrivacy => {
            let _ = glass_gfx::draw_vec_bell(surface, cx, cy, size, color);
        }
        SettingsTab::BackupRestore => {
            let _ = glass_gfx::draw_vec_history(surface, cx, cy, size, color);
        }
        SettingsTab::FootprintCleanup => {
            let _ = draw_vec_lock(surface, cx, cy, size, color);
        }
        SettingsTab::UpdatesAbout => {
            let _ = draw_vec_refresh(surface, cx, cy, size, color, 0.0);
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
    let rect = glass_gfx::whole_line_rect(rect, size);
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
    fn refresh_footprint(&mut self) {
        self.autostart_enabled = is_autostart_enabled();
        self.desktop_context_menu_enabled = is_desktop_context_menu_ours();
        self.manifest = collect_system_footprint_full(
            self.autostart_enabled,
            glass_win_shell::has_app_registry_key(),
            is_desktop_context_menu_enabled(),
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
        self.config.topbar.show_bluetooth = on(TopBarModuleId::Bluetooth);
        self.config.topbar.show_system_tray = on(TopBarModuleId::SystemTray);
        self.config.topbar.show_keyboard_layout = on(TopBarModuleId::KeyboardLayout);
        self.config.topbar.show_battery = on(TopBarModuleId::Battery);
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
        let (min, max) = kind.effective_range(&self.config);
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
}

fn commit_slider_side_effects(st: &mut SettingsState, kind: SliderKind) {
    if matches!(kind, SliderKind::WallpaperDim | SliderKind::WallpaperBlur) {
        st.spawn_wallpaper_hero_decode();
    }
    st.on_draft_mutated();
}

/// Title for a system file dialog: menu wording without the trailing dots.
fn dialog_title(key: &'static str) -> String {
    let lang = SET_ST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| {
                g.as_ref()
                    .map(|s| detect_os_lang(&s.config.general.language))
            })
            .unwrap_or_else(|| detect_os_lang(""))
    });
    lang.t(key).trim_end_matches(['.', '…']).to_string()
}

/// The modal loop paints outside the WndProc's `catch_unwind`, so a panicking frame
/// would otherwise unwind out of `main`. The panic hook logs the panic itself.
fn render_guarded(st: &mut SettingsState) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.render())).is_err() {
        glass_core::logging::log_once(
            glass_core::config::LogLevel::Error,
            "settings",
            "frame dropped: render panicked in the modal loop",
        );
    }
}

/// Brings the open Settings window (or the sheet above it) to the front.
/// Returns `false` when Settings is not open.
pub fn focus_open_settings() -> bool {
    let hwnd = SET_ST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().filter(|st| !st.closed).map(|st| st.hwnd))
    });
    let Some(hwnd) = hwnd else {
        return false;
    };
    let settings = hwnd.0 as isize;
    restore_and_focus_window(settings);
    let top = glass_gfx::active_modal_hwnd();
    if top != 0 && top != settings {
        reclaim_topmost(top);
        restore_and_focus_window(top);
    }
    true
}

/// Asks the open Settings window to close, with everything above it; unsaved edits get the usual
/// question. Returns `false` when it will not close: not open, or applying.
pub fn close_open_settings() -> bool {
    let hwnd = SET_ST.with(|c| {
        let g = c.try_borrow().ok()?;
        let st = g.as_ref()?;
        if st.closed {
            return Some(None);
        }
        (st.draft_mgr.apply_state != ApplyBarState::Applying).then_some(Some(st.hwnd))
    });
    let hwnd = match hwnd {
        Some(Some(hwnd)) => hwnd,
        // On its way out already.
        Some(None) => return true,
        None => return false,
    };
    // SAFETY: Posts to a window of this thread; a stale handle makes the call fail, nothing more.
    match unsafe { PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)) } {
        Ok(()) => true,
        Err(e) => {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Error,
                "settings",
                &format!("cannot ask Settings to close: {e}"),
            );
            false
        }
    }
}

/// Closes open Settings now, dropping unsaved edits and closing any dialog above it.
/// The modal loop leaves at once, so a queued command (Xbox mode) runs before the shell hides.
/// During an apply the window hides at once and closes once the apply result arrives.
/// Returns `false` when Settings is not open.
pub fn force_close_open_settings() -> bool {
    let state = SET_ST.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else {
            return None;
        };
        let st = g.as_mut()?;
        if st.closed {
            return Some((st.hwnd, true, false));
        }
        let closed_now = st.force_close();
        Some((st.hwnd, closed_now, st.forced_close))
    });
    let (hwnd, closed_now, forced) = match state {
        Some(state) => state,
        None => return false,
    };
    if !forced {
        return false;
    }
    if !closed_now {
        // SAFETY: hides this thread's Settings window while its apply finishes; no borrow held.
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        return true;
    }
    // SAFETY: posts to this thread's Settings window; a stale handle only returns an error.
    match unsafe { PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)) } {
        Ok(()) => true,
        Err(e) => {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Error,
                "settings",
                &format!("cannot close Settings now: {e}"),
            );
            false
        }
    }
}

/// The applied (not the edited) config of the open Settings window.
pub fn open_settings_config() -> Option<AppConfig> {
    SET_ST.with(|c| {
        let g = c.try_borrow().ok()?;
        let st = g.as_ref().filter(|st| !st.closed)?;
        Some(st.draft_mgr.committed.config.clone())
    })
}

type OutsideChange = Box<dyn Fn(&mut AppConfig)>;

thread_local! {
    /// Changes that came while an apply was running: its snapshot would overwrite them.
    static OUTSIDE_CHANGES: RefCell<Vec<OutsideChange>> = const { RefCell::new(Vec::new()) };
}

/// Changes and applies one thing while Settings is open, when the shell has no other way to do it.
/// `change` must set fixed values: it also runs on the draft, whose unsaved edits stay. During an
/// apply it waits for the end of it.
pub fn change_open_settings_config(change: impl Fn(&mut AppConfig) + 'static) -> bool {
    if open_settings_config().is_none() {
        return false;
    }
    let applying = SET_ST.with(|c| {
        c.try_borrow().is_ok_and(|g| {
            g.as_ref()
                .is_some_and(|st| st.draft_mgr.apply_state == ApplyBarState::Applying)
        })
    });
    if applying {
        OUTSIDE_CHANGES.with(|q| q.borrow_mut().push(Box::new(change)));
        return true;
    }
    apply_outside_change(&change)
}

/// Works for a window that is about to close too.
fn apply_outside_change(change: &dyn Fn(&mut AppConfig)) -> bool {
    let prev = SET_ST.with(|c| {
        let g = c.try_borrow().ok()?;
        Some(g.as_ref()?.draft_mgr.committed.config.clone())
    });
    let Some(prev) = prev else {
        return false;
    };
    let mut next = prev.clone();
    change(&mut next);
    if let Err(e) = next.save_transaction() {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Error,
            "settings",
            &format!("Cannot save: {e}"),
        );
        return false;
    }
    // The shell first: it puts the picture of the old theme over the screen.
    notify_apply_cb(&next, &prev.diff(&next));
    SET_ST.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else {
            return;
        };
        if let Some(st) = g.as_mut() {
            st.draft_mgr.committed.config = next;
            change(&mut st.config);
            st.on_draft_mutated();
            render_guarded(st);
        }
    });
    true
}

/// Shows `tab` in the Settings window that is already open and brings it to the front.
pub fn show_tab_in_open_settings(tab: SettingsTab) -> bool {
    let shown = SET_ST.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else {
            return false;
        };
        let Some(st) = g.as_mut().filter(|st| !st.closed) else {
            return false;
        };
        if st.draft_mgr.close_confirm_open {
            // The question first. The tab waits for the answer to be "stay".
            st.pending_tab = Some(tab);
        } else if st.tab != tab {
            let _ = st.dispatch_action(ControlAction::SelectTab(tab));
            render_guarded(st);
        }
        true
    });
    shown && focus_open_settings()
}

pub fn show_settings_window(initial: AppConfig) -> SettingsOutcome {
    show_settings_window_tab(initial, SettingsTab::General)
}

pub fn show_settings_window_tab(initial: AppConfig, initial_tab: SettingsTab) -> SettingsOutcome {
    show_settings_window_with_apply(initial, initial_tab, |_, _| {})
}

/// Width or height of the window: `full`, or less to leave a margin, but `min` before the margin.
/// Never more than the work area, where the title or the buttons would be off the screen.
fn window_len_px(full: f32, min: f32, work_px: i32, dpi: f32) -> i32 {
    let work = work_px as f32 * 96.0 / dpi;
    let len = full.min((work - 48.0).max(min));
    ((len * dpi / 96.0).round() as i32).min(work_px).max(1)
}

/// Moves and shrinks `r` as little as it takes to be inside `work`.
fn fit_rect(r: RECT, work: RECT) -> RECT {
    let w = (r.right - r.left).min(work.right - work.left);
    let h = (r.bottom - r.top).min(work.bottom - work.top);
    let left = r.left.min(work.right - w).max(work.left);
    let top = r.top.min(work.bottom - h).max(work.top);
    RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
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
                    lpszClassName: glass_win_shell::SETTINGS_WINDOW_CLASS,
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let title = windows::core::HSTRING::from(
            detect_os_lang(&initial.general.language).t("settings.title"),
        );
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST,
            glass_win_shell::SETTINGS_WINDOW_CLASS,
            &title,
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

        let session_gen = SETTINGS_SESSION_GEN.fetch_add(1, Ordering::Relaxed);
        let alive = Arc::new(AtomicBool::new(true));
        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let wa_x = mon.work_rect.left;
        let wa_y = mon.work_rect.top;
        let wa_w_px = mon.work_rect.right - mon.work_rect.left;
        let wa_h_px = mon.work_rect.bottom - mon.work_rect.top;
        // The wider sidebar of larger text does not take room from the pages.
        let w_full = 680.0 + side_w(initial.theme.text_scale);
        let w_px = window_len_px(w_full, 740.0, wa_w_px, dpi);
        let h_px = window_len_px(700.0, 520.0, wa_h_px, dpi);
        let w_dip = w_px as f32 * 96.0 / dpi;
        let h_dip = h_px as f32 * 96.0 / dpi;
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

        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
        glass_win_shell::notify_window_list_changed();

        let autostart_enabled = is_autostart_enabled();
        let desktop_context_menu_enabled = is_desktop_context_menu_ours();
        let win_taskbar = read_windows_taskbar_settings();
        let manifest = collect_system_footprint_full(
            autostart_enabled,
            glass_win_shell::has_app_registry_key(),
            is_desktop_context_menu_enabled(),
            None,
        );
        // Every archive is opened for this list, so other tabs do not wait for it.
        let local_backups = if initial_tab == SettingsTab::BackupRestore {
            list_local_backups(&initial)
        } else {
            Vec::new()
        };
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

        let cached_check = get_cached_update_check();
        let (init_upd_status, init_latest_rel, mut upd_card_enter_spring) = match cached_check {
            Some(UpdateCheckResult::UpdateAvailable(rel)) => {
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
            }
            Some(UpdateCheckResult::Skipped(rel)) => (
                UpdateUiStatus::Result(UpdateCheckResult::Skipped(rel.clone())),
                Some(rel),
                Spring::new(1.0, initial_motion.snappy_spring),
            ),
            Some(other) => (
                UpdateUiStatus::Result(other),
                None,
                Spring::new(1.0, initial_motion.snappy_spring),
            ),
            None => (
                UpdateUiStatus::Idle,
                None,
                Spring::new(1.0, initial_motion.snappy_spring),
            ),
        };
        if !initial_motion.enabled {
            upd_card_enter_spring.snap(1.0);
        }

        let mut st = SettingsState {
            hwnd,
            surface,
            window_focused: true,
            maximized: false,
            restore_rect_px: None,
            advanced_geometry_open: false,
            dev_diag_open: false,
            footprint_open: false,
            last_perf_poll: (initial_tab == SettingsTab::Performance).then(Instant::now),
            tl_group_rect: D2D_RECT_F::default(),
            tl_close_rect: D2D_RECT_F::default(),
            tl_min_rect: D2D_RECT_F::default(),
            tl_max_rect: D2D_RECT_F::default(),
            font_cache: RefCell::new((0, HashMap::new())),
            sidebar_pill_y: Spring::new(0.0, SpringConfig::SPRING_MORPH),
            sidebar_pill_initialized: false,
            open_spring,
            tab_transition_spring: Spring::new(1.0, SpringConfig::SPRING_MORPH),
            tab_transition_dir: 1.0,
            scroll_spring: Spring::new(0.0, SpringConfig::SPRING_SPACE),
            sidebar_scroll_spring: Spring::new(0.0, SpringConfig::SPRING_SPACE),
            footer_actions_spring: Spring::new(0.0, SpringConfig::SPRING_SNAPPY),
            upd_spinner_phase: 0.0,
            upd_progress_spring: Spring::new(0.0, initial_motion.layout_spring),
            upd_card_enter_spring,
            seg_springs: RefCell::new(HashMap::new()),
            toggle_springs: RefCell::new(HashMap::new()),
            anim_preview_springs: [
                Spring::new(1.0, SpringConfig::SPRING_SNAPPY),
                Spring::new(1.0, SpringConfig::SPRING_POPOVER),
                Spring::new(1.0, SpringConfig::SPRING_MORPH),
            ],
            anim_preview_dir: 1.0,
            last_anim_tick: None,
            config: initial.clone(),
            autostart_enabled,
            store_package: glass_win_shell::package::is_packaged(),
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
            usable_width_edit: None,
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
            spaces_reloaded: false,
            selected_module_idx: None,
            dragging_module: None,
            module_row_rects: Vec::new(),
            status_msg: String::new(),
            enter_topbar_edit_requested: false,
            pending_tab: None,
            open_widget_gallery_requested: false,
            open_spaces_editor_requested: None,
            uninstall_requested: false,
            staged_install: None,
            forced_close: false,
            wp: crate::model::WallpaperUiState::default(),
            alive: Arc::clone(&alive),
            session_gen,
            closed: false,
        };
        DragAcceptFiles(hwnd, true);
        if initial_tab == SettingsTab::Wallpaper {
            st.refresh_wallpaper_tab();
        }
        if initial_tab == SettingsTab::UpdatesAbout
            && take_auto_start_update_download()
            && st.latest_release.is_some()
            && st.staged_install.is_none()
        {
            let _ = st.dispatch_action(ControlAction::DownloadAndStageUpdate);
        } else {
            // Consume any stale flag if Settings opened on another tab.
            let _ = take_auto_start_update_download();
        }
        render_guarded(&mut st);
        SET_ST.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register(hwnd);

        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

        // The shared modal loop also steps the Dock, Top Bar, Island and toasts behind Settings.
        let mut last_trace_at: Option<Instant> = None;
        glass_gfx::run_modal_frame_loop(
            || {
                SET_ST.with(|c| {
                    let Ok(mut guard) = c.try_borrow_mut() else {
                        return (true, false);
                    };
                    let Some(st) = guard.as_mut() else {
                        return (true, false);
                    };
                    let animating = st.has_active_animations();
                    if !animating {
                        st.last_anim_tick = None;
                    }
                    (st.closed, animating)
                })
            },
            || {
                let frame_start = Instant::now();
                let stepped = SET_ST.with(|c| {
                    let Ok(mut guard) = c.try_borrow_mut() else {
                        return false;
                    };
                    let Some(st) = guard.as_mut().filter(|st| !st.closed) else {
                        return false;
                    };
                    let now = Instant::now();
                    let dt = st
                        .last_anim_tick
                        .map(|prev| now.duration_since(prev).as_secs_f32())
                        .unwrap_or(1.0 / 60.0)
                        .clamp(0.0002, 0.05);
                    st.last_anim_tick = Some(now);
                    st.step_animations(dt);
                    render_guarded(st);
                    true
                });
                if stepped && perf_trace_enabled() {
                    let work_us = frame_start.elapsed().as_micros() as u64;
                    let interval_us = last_trace_at
                        .map(|prev| frame_start.duration_since(prev).as_micros() as u64)
                        .unwrap_or(0);
                    last_trace_at = Some(frame_start);
                    perf_trace_record_frame("settings_ui", work_us, interval_us);
                }
                stepped
            },
        );

        alive.store(false, Ordering::Release);
        let outcome = SET_ST.with(|c| {
            if let Some(mut st) = c.try_borrow_mut().ok().and_then(|mut g| g.take()) {
                st.evict_wallpaper_bitmaps();
                forced_outcome(
                    st.forced_close,
                    st.staged_install,
                    st.uninstall_requested,
                    st.enter_topbar_edit_requested,
                    st.open_widget_gallery_requested,
                    st.open_spaces_editor_requested,
                    &st.draft_mgr.committed.config,
                )
            } else {
                SettingsOutcome::Closed(initial)
            }
        });
        DragAcceptFiles(hwnd, false);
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
        if let Ok(mut g) = WP_THUMB_MAILBOX.lock() {
            g.clear();
        }
        if let Ok(mut g) = WP_HERO_MAILBOX.lock() {
            *g = None;
        }
        if let Ok(mut g) = WP_APPLY_MAILBOX.lock() {
            *g = None;
        }
        if let Ok(mut g) = WP_IMPORT_MAILBOX.lock() {
            *g = None;
        }
        glass_gfx::trim_gpu_memory();
        glass_gfx::trim_process_working_set();
        outcome
    }
}

/// Whether a forced `WM_CLOSE` may close Settings now. While an apply runs the close waits for
/// `WM_APP_APPLY_DONE`, so its result reaches the live config.
fn forced_wm_close_closes_now(applying: bool) -> bool {
    !applying
}

/// Whether `WM_APP_APPLY_DONE` closes Settings now: a forced close wins even when the apply failed.
fn apply_done_closes_now(forced_close: bool, apply_ok: bool, close_after_apply: bool) -> bool {
    forced_close || (apply_ok && close_after_apply)
}

/// Picks what the modal loop returns after the loop ends. A forced close always returns a plain
/// close with the committed config, so no staged update, uninstall or nav runs during Xbox mode.
fn forced_outcome(
    forced_close: bool,
    staged_install: Option<StagedUpdate>,
    uninstall_requested: bool,
    enter_topbar_edit_requested: bool,
    open_widget_gallery_requested: bool,
    open_spaces_editor_requested: Option<Option<u64>>,
    committed: &AppConfig,
) -> SettingsOutcome {
    if forced_close {
        SettingsOutcome::Closed(committed.clone())
    } else if let Some(staged) = staged_install {
        SettingsOutcome::InstallStagedUpdate(staged)
    } else if uninstall_requested {
        SettingsOutcome::CleanUninstall { delete_exe: false }
    } else if enter_topbar_edit_requested {
        SettingsOutcome::EnterTopBarEditMode(committed.clone())
    } else if open_widget_gallery_requested {
        SettingsOutcome::OpenWidgetGallery(committed.clone())
    } else if let Some(template_id) = open_spaces_editor_requested {
        SettingsOutcome::OpenSpacesEditor {
            config: committed.clone(),
            template_id,
        }
    } else {
        SettingsOutcome::Closed(committed.clone())
    }
}

/// Leaves of `r` what is above `lid`, or nothing when `lid` covers it.
fn cut_below(r: &mut D2D_RECT_F, lid: D2D_RECT_F) {
    if r.left < lid.right && r.right > lid.left && r.top < lid.bottom && r.bottom > lid.top {
        r.bottom = lid.top;
        if r.bottom <= r.top {
            *r = D2D_RECT_F::default();
        }
    }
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

pub fn set_accent(theme: &mut ThemeConfig, rgb: [u8; 3]) {
    theme.accent_color = [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        1.0,
    ];
    theme.push_recent_accent(rgb);
}

/// "Accent from wallpaper" for an Apply Changes: written into the target before it is saved.
fn take_wallpaper_accent(payload: &mut ApplyPayload) -> Option<[u8; 3]> {
    let wp = &payload.target.config.wallpaper;
    let turned_on = !payload
        .committed
        .config
        .wallpaper
        .auto_accent_from_wallpaper;
    if !(payload.wallpaper_changed || turned_on)
        || !wp.auto_accent_from_wallpaper
        || wp.mode == WallpaperMode::SolidColor
    {
        return None;
    }
    let mut path = wp.active_wallpaper.clone();
    // Nothing was ever chosen here: take the picture Windows shows.
    if path.is_empty() {
        path = get_current_windows_wallpaper().wallpaper_path;
    }
    let (rgb, _) = extract_accent_from_wallpaper_file(std::path::Path::new(&path))?;
    set_accent(&mut payload.target.config.theme, rgb);
    Some(rgb)
}

/// Sends the wallpaper of `next` to Windows.
fn send_wallpaper(prev: &WallpaperConfig, next: &WallpaperConfig) -> Result<(), String> {
    if next.mode == WallpaperMode::SolidColor {
        return apply_wallpaper_solid_color(next.solid_color);
    }
    let connected = enumerate_wallpaper_monitors();
    for (mut path, monitor) in wallpaper_targets(prev, next) {
        // A screen that is not plugged in now keeps its picture in the config for later.
        if monitor
            .as_ref()
            .is_some_and(|id| !connected.iter().any(|m| &m.device_id == id))
        {
            continue;
        }
        // Nothing was ever chosen here: restyle the picture Windows shows.
        if path.is_empty() {
            path = get_current_windows_wallpaper().wallpaper_path;
        }
        if path.is_empty() {
            continue;
        }
        let ready =
            prepare_wallpaper_for_apply(std::path::Path::new(&path), next.dim_pct, next.blur_pct)?;
        apply_wallpaper_picture(&ready, monitor.as_deref(), next.fit)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_win_tap_does_not_wait_for_settings_that_are_not_open() {
        // `true` would keep the tap in the queue and open a menu much later.
        assert!(!close_open_settings());
        assert!(!force_close_open_settings());
    }
    use glass_core::footprint::InstallationManifest;
    use glass_win_shell::{BatteryDetails, HardwareProfile};
    use std::sync::{Mutex, OnceLock};
    use windows::core::w;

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
    fn the_window_is_never_larger_than_the_work_area() {
        for (work, dpi, height) in [
            (1040, 96.0, 700),
            (720, 96.0, 672),
            (720, 144.0, 720),
            (720, 192.0, 720),
            (2112, 192.0, 1400),
        ] {
            assert_eq!(window_len_px(700.0, 520.0, work, dpi), height);
        }
    }

    #[test]
    fn a_window_moved_to_a_smaller_monitor_fits_it() {
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let work = rect(1920, 0, 3286, 720);
        assert_eq!(
            fit_rect(rect(3000, -40, 4300, 1010), work),
            rect(1986, 0, 3286, 720)
        );
        let inside = rect(2000, 10, 2900, 600);
        assert_eq!(fit_rect(inside, work), inside);
    }

    #[test]
    fn forced_close_decisions_wait_for_apply_and_win_over_failure() {
        assert!(!forced_wm_close_closes_now(true), "apply still running");
        assert!(forced_wm_close_closes_now(false));
        assert!(
            apply_done_closes_now(true, false, false),
            "forced close wins over a failed apply"
        );
        assert!(apply_done_closes_now(true, true, false));
        assert!(
            !apply_done_closes_now(false, false, true),
            "a failed apply keeps Settings open"
        );
        assert!(apply_done_closes_now(false, true, true));
        assert!(!apply_done_closes_now(false, true, false));
    }

    #[test]
    fn forced_close_outcome_ignores_staged_update_and_uninstall() {
        // The outcome must be a plain close even when an update was staged or uninstall requested.
        let staged = glass_win_shell::StagedUpdate {
            version: "9.9.9".into(),
            zip_path: std::path::PathBuf::new(),
            staged_dir: std::path::PathBuf::new(),
            rollback_dir: std::path::PathBuf::new(),
            sha256_verified: false,
            manifest_signature_verified: false,
            exe_sha256: String::new(),
        };
        let cfg = AppConfig::default();
        assert!(matches!(
            forced_outcome(
                true,
                Some(staged.clone()),
                true,
                true,
                true,
                Some(Some(7)),
                &cfg
            ),
            SettingsOutcome::Closed(_)
        ));
        assert!(matches!(
            forced_outcome(false, Some(staged), false, false, false, None, &cfg),
            SettingsOutcome::InstallStagedUpdate(_)
        ));
        assert!(matches!(
            forced_outcome(false, None, true, false, false, None, &cfg),
            SettingsOutcome::CleanUninstall { .. }
        ));
        assert!(matches!(
            forced_outcome(false, None, false, false, true, None, &cfg),
            SettingsOutcome::OpenWidgetGallery(_)
        ));
        assert!(matches!(
            forced_outcome(false, None, false, false, false, Some(Some(7)), &cfg),
            SettingsOutcome::OpenSpacesEditor { .. }
        ));
    }

    #[test]
    fn settings_ui_renders_every_tab_and_search_across_themes_and_rtl() {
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
            surface: surf,
            window_focused: true,
            maximized: false,
            restore_rect_px: None,
            advanced_geometry_open: false,
            dev_diag_open: false,
            footprint_open: false,
            last_perf_poll: None,
            tl_group_rect: D2D_RECT_F::default(),
            tl_close_rect: D2D_RECT_F::default(),
            tl_min_rect: D2D_RECT_F::default(),
            tl_max_rect: D2D_RECT_F::default(),
            font_cache: RefCell::new((0, HashMap::new())),
            sidebar_pill_y: Spring::new(0.0, SpringConfig::SPRING_MORPH),
            sidebar_pill_initialized: false,
            open_spring: Spring::new(1.0, SpringConfig::SPRING_SNAPPY),
            tab_transition_spring: Spring::new(1.0, SpringConfig::SPRING_MORPH),
            tab_transition_dir: 1.0,
            scroll_spring: Spring::new(0.0, SpringConfig::SPRING_SPACE),
            sidebar_scroll_spring: Spring::new(0.0, SpringConfig::SPRING_SPACE),
            footer_actions_spring: Spring::new(0.0, SpringConfig::SPRING_SNAPPY),
            upd_spinner_phase: 0.0,
            upd_progress_spring: Spring::new(0.0, SpringConfig::SPRING_SPACE),
            upd_card_enter_spring: Spring::new(1.0, SpringConfig::SPRING_SNAPPY),
            seg_springs: RefCell::new(HashMap::new()),
            toggle_springs: RefCell::new(HashMap::new()),
            anim_preview_springs: [
                Spring::new(1.0, SpringConfig::SPRING_SNAPPY),
                Spring::new(1.0, SpringConfig::SPRING_POPOVER),
                Spring::new(1.0, SpringConfig::SPRING_MORPH),
            ],
            anim_preview_dir: 1.0,
            last_anim_tick: None,
            config: AppConfig::default(),
            autostart_enabled: false,
            store_package: false,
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
                app_name: glass_core::meta::APP_NAME.into(),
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
            usable_width_edit: None,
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
            spaces_reloaded: false,
            selected_module_idx: None,
            dragging_module: None,
            module_row_rects: Vec::new(),
            status_msg: String::new(),
            enter_topbar_edit_requested: false,
            pending_tab: None,
            open_widget_gallery_requested: false,
            open_spaces_editor_requested: None,
            uninstall_requested: false,
            staged_install: None,
            forced_close: false,
            wp: crate::model::WallpaperUiState::default(),
            alive: Arc::new(AtomicBool::new(true)),
            session_gen: 1,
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

            // The smallest screen: 1024 × 768 at 150% with the taskbar shown.
            let full = (st.w, st.h);
            (st.w, st.h) = (682.0, 480.0);
            for &tab in SettingsTab::ALL {
                st.tab = tab;
                st.render();
                let out = st
                    .controls
                    .iter()
                    .find(|c| c.rect.left < 0.0 || c.rect.right > st.w || c.rect.bottom > st.h);
                assert!(
                    out.is_none(),
                    "outside a small window on {tab:?}: {:?}",
                    out.map(|c| &c.action)
                );
            }
            (st.w, st.h) = full;

            // A search result must have a row to jump to on its page.
            // The Store package hides some rows, and search must still lead somewhere.
            let mut lost = Vec::new();
            for store_package in [true, false] {
                st.store_package = store_package;
                for entry in crate::search::SEARCH_INDEX {
                    st.tab = entry.tab;
                    st.scroll_y = 0.0;
                    st.pending_scroll_to_setting = Some(entry.id);
                    st.advanced_geometry_open = tabs::is_advanced_appearance(entry.id);
                    if st.render_pass().is_none() {
                        lost.push((store_package, entry.tab, entry.id));
                    }
                    st.pending_scroll_to_setting = None;
                }
            }
            assert!(lost.is_empty(), "no row for {lost:?}");

            // Active search results
            st.search_query = "dock".into();
            st.render();
            assert!(!st.controls.is_empty());

            // Empty search state
            st.search_query = "zzzz_missing_setting".into();
            st.render();
        }

        // Exercise conditional InsetGroup branches (Glass Island standalone)
        st.search_query.clear();
        st.config.topbar.glass_island_enabled = true;
        st.config.topbar.glass_island.mode = glass_core::GlassIslandMode::StandaloneBottom;
        st.tab = SettingsTab::TopBar;
        st.scroll_y = 0.0;
        st.render();
        st.config.topbar.glass_island.mode = glass_core::GlassIslandMode::TopBarNotch;
        st.tab = SettingsTab::TopBar;
        st.render();
        st.config = AppConfig::default();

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

        // Every switch must raise the Apply bar.
        st.draft_mgr.apply_state = ApplyBarState::UpToDate;
        let _ = st.dispatch_action(ControlAction::ToggleEarPause);
        assert!(matches!(
            st.draft_mgr.apply_state,
            ApplyBarState::Dirty { .. }
        ));
        let _ = st.dispatch_action(ControlAction::ToggleEarPause);

        // The modules of the Top Bar are caught before the buttons, so nothing of them may be left
        // under the question or the drawer.
        st.tab = SettingsTab::TopBar;
        st.draft_mgr.apply_state = ApplyBarState::Dirty { count: 2 };
        st.render();
        st.scroll_y = st.max_scroll;
        st.scroll_spring.snap(st.max_scroll);
        st.render();
        assert!(!st.module_row_rects.is_empty());
        st.draft_mgr.review_open = true;
        st.render();
        let lid = st.controls[0].rect;
        assert!(matches!(
            st.controls[0].action,
            ControlAction::CloseReviewChanges
        ));
        let under = |r: &D2D_RECT_F| {
            r.top < lid.bottom && r.bottom > lid.top && r.left < lid.right && r.right > lid.left
        };
        assert!(!st.module_row_rects.iter().any(|(_, r)| under(r)));
        assert!(!st.sliders.iter().any(|s| under(&s.hit_rect)));
        assert!(!st.controls[1..].iter().any(|c| under(&c.rect)));
        st.draft_mgr.review_open = false;
        st.draft_mgr.close_confirm_open = true;
        st.render();
        assert!(st.module_row_rects.is_empty() && st.scrollbar_rect.is_none());
        st.draft_mgr.close_confirm_open = false;
        st.scroll_y = 0.0;
        st.draft_mgr.apply_state = ApplyBarState::Failed;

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
}
