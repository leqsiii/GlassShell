pub mod about;
pub mod draft;
pub mod first_run;
pub mod model;
pub mod search;
pub mod sheets;
pub mod tabs;
pub mod whats_new_modal;

pub use about::{show_about_window, show_about_window_themed};
pub use first_run::show_first_run_setup;
pub use model::{SettingsOutcome, SettingsTab};
pub use sheets::show_legacy_migration_sheet;
pub use whats_new_modal::{show_whats_new_modal, tab_from_id};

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
    active_backups_dir, create_auto_backup, create_backup_zip, inspect_backup, list_local_backups,
    restore_backup, BackupCategory,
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
    IDC_ARROW, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_MINIMIZE, SW_SHOW, WM_ACTIVATE,
    WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCLBUTTONDOWN,
    WM_RBUTTONDOWN, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOPMOST, WS_POPUP,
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
    ImportBackupFile(AppConfig),
    RestoreLocalBackupModal(std::path::PathBuf),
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
        if !self.wp.selected_path.is_empty() {
            self.wp.selected_path = if self.config.wallpaper.active_wallpaper.is_empty() {
                self.wp.current_os.wallpaper_path.clone()
            } else {
                self.config.wallpaper.active_wallpaper.clone()
            };
            self.spawn_wallpaper_hero_decode();
        }
    }

    /// Re-reads the files kept outside `config.toml` after a restore or migration replaced them.
    fn reload_external_stores(&mut self) {
        self.topbar_modules = TopBarModulesConfig::load_or_create();
        self.spaces_store = glass_core::SpacesStore::load();
        self.spaces_reloaded = true;
    }

    fn sync_committed_from_current(&mut self) -> (AppConfig, ConfigChangeSet) {
        let prev_cfg = self.draft_mgr.committed.config.clone();
        let prev_mods = self.draft_mgr.committed.topbar_modules.clone();
        let snap = self.current_snapshot();
        let mut diff = prev_cfg.diff(&snap.config);
        // Spaces live in their own file, which the shell re-reads with PowerTools.
        diff.powertools |= std::mem::take(&mut self.spaces_reloaded);
        if prev_mods != snap.topbar_modules {
            diff.topbar_modules = true;
        }
        self.draft_mgr.commit_external(snap.clone());
        (snap.config, diff)
    }

    fn on_draft_mutated(&mut self) {
        let lang = detect_os_lang(&self.config.general.language);
        let snap = self.current_snapshot();
        self.draft_mgr.sync_dirty_state(&snap, lang);
    }

    fn settings_window_radius_dip(&self) -> f32 {
        DesignTokens::solid_window(&self.config.theme)
            .radii
            .window
            .clamp(6.0, R_WINDOW + 8.0)
    }
    fn commit_usable_width_edit(&mut self) {
        let Some(buf) = self.usable_width_edit.take() else {
            return;
        };
        let Ok(parsed) = buf.trim().parse::<f32>() else {
            return;
        };
        let (min, max) = SliderKind::TopBarUsableWidth.effective_range(&self.config);
        let value = parsed.round().clamp(min, max);
        if (self.config.topbar.usable_width - value).abs() > 0.1 {
            let bat = &mut self.battery;
            SliderKind::TopBarUsableWidth.write(&mut self.config, bat, value);
            self.on_draft_mutated();
        }
    }

    fn request_close(&mut self) {
        self.pending_tab = None;
        if self.draft_mgr.apply_state == ApplyBarState::Applying {
            return;
        }
        self.stay();
        let snap = self.current_snapshot();
        if self.draft_mgr.is_dirty(&snap) {
            self.draft_mgr.close_confirm_open = true;
            self.draft_mgr.review_open = false;
        } else {
            self.closed = true;
        }
    }

    /// Closes the window to show something else. Unsaved edits get the same question as on closing;
    /// where to go is kept until the answer.
    fn request_leave(&mut self, to: impl FnOnce(&mut Self)) {
        self.request_close();
        if self.closed || self.draft_mgr.close_confirm_open {
            to(self);
        }
    }

    /// The window is to be followed by the gallery, the bar editor or the layout editor.
    fn leaving(&self) -> bool {
        self.open_widget_gallery_requested
            || self.enter_topbar_edit_requested
            || self.open_spaces_editor_requested.is_some()
    }

    fn stay(&mut self) {
        self.open_widget_gallery_requested = false;
        self.enter_topbar_edit_requested = false;
        self.open_spaces_editor_requested = None;
    }

    fn start_async_apply(&mut self) {
        struct WinApplyBackend;

        impl ApplyBackend for WinApplyBackend {
            fn save_config(&mut self, cfg: &AppConfig) -> Result<(), String> {
                cfg.save_transaction()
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

            fn apply_wallpaper(
                &mut self,
                prev: &WallpaperConfig,
                next: &WallpaperConfig,
            ) -> Result<(), String> {
                send_wallpaper(prev, next)
            }
        }

        let snap = self.current_snapshot();
        let Some(mut payload) = self.draft_mgr.begin_apply(&snap) else {
            return;
        };
        self.status_msg.clear();
        self.render();
        let hwnd_raw = self.hwnd.0 as isize;
        let alive = Arc::clone(&self.alive);
        let gen = self.session_gen;
        std::thread::spawn(move || {
            let mut backend = WinApplyBackend;
            let accent = take_wallpaper_accent(&mut payload);
            let res = execute_apply_transaction(&payload, &mut backend);
            if !alive.load(Ordering::Acquire) {
                return;
            }
            if let Ok(mut g) = APPLY_RESULT_MAILBOX.lock() {
                *g = Some((gen, res, accent));
            }
            if alive.load(Ordering::Acquire) {
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_APPLY_DONE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        });
    }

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

    fn refresh_wallpaper_tab(&mut self) {
        self.wp.catalog = list_wallpaper_catalog();
        self.wp.monitors = enumerate_wallpaper_monitors();
        self.wp.current_os = get_current_windows_wallpaper();
        self.wp.fx_cache_bytes = wallpaper_fx_cache_bytes();

        if self
            .config
            .wallpaper
            .previous_windows_wallpaper
            .trim()
            .is_empty()
            && self.config.wallpaper.previous_windows_solid_color.is_none()
        {
            if !self.wp.current_os.wallpaper_path.trim().is_empty() {
                let prev = self.wp.current_os.wallpaper_path.clone();
                self.config.wallpaper.previous_windows_wallpaper = prev.clone();
                self.draft_mgr
                    .committed
                    .config
                    .wallpaper
                    .previous_windows_wallpaper = prev;
            } else {
                let prev_col = Some(self.wp.current_os.solid_color);
                self.config.wallpaper.previous_windows_solid_color = prev_col;
                self.draft_mgr
                    .committed
                    .config
                    .wallpaper
                    .previous_windows_solid_color = prev_col;
            }
        }
        if self.wp.selected_path.is_empty() {
            if !self.config.wallpaper.active_wallpaper.is_empty()
                && std::path::Path::new(&self.config.wallpaper.active_wallpaper).is_file()
            {
                self.wp.selected_path = self.config.wallpaper.active_wallpaper.clone();
            } else if !self.wp.current_os.wallpaper_path.is_empty()
                && std::path::Path::new(&self.wp.current_os.wallpaper_path).is_file()
            {
                self.wp.selected_path = self.wp.current_os.wallpaper_path.clone();
            } else if let Some(first) = self.wp.catalog.first() {
                self.wp.selected_path = first.path.to_string_lossy().to_string();
            }
        }
        if self.wp.selected_monitor_idx > self.wp.monitors.len() {
            self.wp.selected_monitor_idx = 0;
        }
        self.spawn_wallpaper_decode_worker();
    }

    fn spawn_wallpaper_decode_worker(&mut self) {
        let tab_gen = self.wp.tab_gen;
        let hwnd_raw = self.hwnd.0 as isize;
        let alive = Arc::clone(&self.alive);
        let hero_path = self.wp.selected_path.clone();
        let dim = self.config.wallpaper.dim_pct;
        let blur = self.config.wallpaper.blur_pct;
        let mut to_decode: Vec<std::path::PathBuf> = Vec::new();
        for item in &self.wp.catalog {
            let k = item.path.to_string_lossy().to_string();
            if !self.wp.thumbs.contains_key(&k) && !self.wp.pending_thumbs.contains(&k) {
                self.wp.pending_thumbs.insert(k);
                to_decode.push(item.path.clone());
            }
        }
        let need_hero = !hero_path.is_empty()
            && !self.wp.hero_bitmap.as_ref().is_some_and(|(p, d, b, _)| {
                p.eq_ignore_ascii_case(&hero_path) && *d == dim && *b == blur
            });
        if to_decode.is_empty() && !need_hero {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("glass-wp-thumbs".into())
            .spawn(move || {
                if need_hero && alive.load(Ordering::Acquire) {
                    if let Some((w, h, bgra, analysis)) = decode_wallpaper_hero_preview_bgra(
                        std::path::Path::new(&hero_path),
                        dim,
                        blur,
                    ) {
                        if let Ok(mut g) = WP_HERO_MAILBOX.lock() {
                            *g = Some(WpHeroDecoded {
                                tab_gen,
                                path: hero_path,
                                dim_pct: dim,
                                blur_pct: blur,
                                width: w,
                                height: h,
                                bgra,
                                analysis,
                            });
                        }
                        if hwnd_raw != 0 {
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_APP_WP_HERO_READY,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                }
                for path in to_decode {
                    if !alive.load(Ordering::Acquire) {
                        break;
                    }
                    if let Some((w, h, bgra)) = decode_wallpaper_thumbnail_bgra(&path) {
                        let analysis = glass_win_shell::analyze_wallpaper_pixels(&bgra, w, h);
                        let path_str = path.to_string_lossy().to_string();
                        if let Ok(mut q) = WP_THUMB_MAILBOX.lock() {
                            let was_empty = q.is_empty();
                            q.push(WpThumbDecoded {
                                tab_gen,
                                path: path_str,
                                width: w,
                                height: h,
                                bgra,
                                analysis,
                            });
                            if was_empty && hwnd_raw != 0 {
                                unsafe {
                                    let _ = PostMessageW(
                                        HWND(hwnd_raw as *mut _),
                                        WM_APP_WP_THUMB_READY,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        }
                    }
                }
            });
    }

    fn spawn_wallpaper_hero_decode(&mut self) {
        let hero_path = self.wp.selected_path.clone();
        if hero_path.is_empty() {
            return;
        }
        let dim = self.config.wallpaper.dim_pct;
        let blur = self.config.wallpaper.blur_pct;
        if self.wp.hero_bitmap.as_ref().is_some_and(|(p, d, b, _)| {
            p.eq_ignore_ascii_case(&hero_path) && *d == dim && *b == blur
        }) {
            return;
        }
        let tab_gen = self.wp.tab_gen;
        let hwnd_raw = self.hwnd.0 as isize;
        let alive = Arc::clone(&self.alive);
        let _ = std::thread::Builder::new()
            .name("glass-wp-hero".into())
            .spawn(move || {
                if !alive.load(Ordering::Acquire) {
                    return;
                }
                if let Some((w, h, bgra, analysis)) =
                    decode_wallpaper_hero_preview_bgra(std::path::Path::new(&hero_path), dim, blur)
                {
                    if let Ok(mut g) = WP_HERO_MAILBOX.lock() {
                        *g = Some(WpHeroDecoded {
                            tab_gen,
                            path: hero_path,
                            dim_pct: dim,
                            blur_pct: blur,
                            width: w,
                            height: h,
                            bgra,
                            analysis,
                        });
                    }
                    if hwnd_raw != 0 {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_APP_WP_HERO_READY,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            });
    }

    fn selected_wallpaper_monitor(&self) -> Option<String> {
        self.wp
            .selected_monitor_idx
            .checked_sub(1)
            .and_then(|i| self.wp.monitors.get(i))
            .map(|m| m.device_id.clone())
    }

    /// Puts a picture into the draft. Apply Changes sends it to Windows.
    fn choose_wallpaper(&mut self, path: &std::path::Path) {
        self.wp.selected_path = path.to_string_lossy().to_string();
        let choice = WallpaperChoice {
            picture: Some(self.wp.selected_path.clone()),
            monitor: self.selected_wallpaper_monitor(),
            ..WallpaperChoice::default()
        };
        choice.record(&mut self.config.wallpaper);
        self.spawn_wallpaper_hero_decode();
        self.on_draft_mutated();
    }

    fn spawn_wallpaper_apply(&mut self, src: std::path::PathBuf, monitor_id: Option<String>) {
        let wp = self.config.wallpaper.clone();
        self.spawn_wallpaper_job("wp.applied", move || {
            let ready = prepare_wallpaper_for_apply(&src, wp.dim_pct, wp.blur_pct)?;
            apply_wallpaper_picture(&ready, monitor_id.as_deref(), wp.fit)?;
            let accent = wp
                .auto_accent_from_wallpaper
                .then(|| extract_accent_from_wallpaper_file(&src))
                .flatten()
                .map(|(rgb, _)| rgb);
            Ok(WpApplied {
                choice: WallpaperChoice {
                    picture: Some(src.to_string_lossy().to_string()),
                    monitor: monitor_id,
                    look: Some((wp.fit, wp.dim_pct, wp.blur_pct)),
                    solid: None,
                },
                accent,
            })
        });
    }

    fn spawn_wallpaper_restore(&mut self) {
        let wp = self.config.wallpaper.clone();
        self.spawn_wallpaper_job("wp.restored_prev", move || {
            restore_previous_wallpaper(&wp)?;
            let prev = wp.previous_windows_wallpaper.trim();
            let picture = std::path::Path::new(prev)
                .is_file()
                .then(|| prev.to_string());
            Ok(WpApplied {
                choice: WallpaperChoice {
                    solid: wp
                        .previous_windows_solid_color
                        .filter(|_| picture.is_none()),
                    picture,
                    ..WallpaperChoice::default()
                },
                accent: None,
            })
        });
    }

    fn spawn_wallpaper_job(
        &mut self,
        done_key: &'static str,
        job: impl FnOnce() -> Result<WpApplied, String> + Send + 'static,
    ) {
        if self.wp.busy {
            return;
        }
        let session_gen = self.session_gen;
        let hwnd_raw = self.hwnd.0 as isize;
        self.wp.busy = true;
        let spawned = std::thread::Builder::new()
            .name("glass-wp-apply".into())
            .spawn(move || {
                let result = job();
                if let Ok(mut g) = WP_APPLY_MAILBOX.lock() {
                    *g = Some(WpApplyDone {
                        session_gen,
                        done_key,
                        result,
                    });
                }
                if hwnd_raw != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_WP_APPLY_DONE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
        if let Err(e) = spawned {
            self.wp.busy = false;
            self.status_msg = e.to_string();
        }
    }

    fn spawn_wallpaper_import(&mut self, files: Vec<std::path::PathBuf>) {
        if files.is_empty() || self.wp.busy {
            return;
        }
        let session_gen = self.session_gen;
        let hwnd_raw = self.hwnd.0 as isize;
        self.wp.busy = true;
        let _ = std::thread::Builder::new()
            .name("glass-wp-import".into())
            .spawn(move || {
                let mut imported = 0usize;
                let mut last_path = None;
                let mut first_err = None;
                for f in files {
                    match import_custom_wallpaper(&f) {
                        Ok(dest) => {
                            imported += 1;
                            last_path = Some(dest);
                        }
                        Err(e) => {
                            if first_err.is_none() {
                                first_err = Some(e);
                            }
                        }
                    }
                }
                if let Ok(mut g) = WP_IMPORT_MAILBOX.lock() {
                    *g = Some(WpImportDone {
                        session_gen,
                        imported,
                        last_path,
                        error: first_err,
                    });
                }
                if hwnd_raw != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_WP_IMPORT_DONE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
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

        let tokens = DesignTokens::solid_window(&self.config.theme);
        let lang = detect_os_lang(&self.config.general.language);
        let rtl = lang.is_rtl();
        let focused_target = self.focused_target();

        let side_width = side_w(self.config.theme.text_scale);
        let (side_x0, side_x1, cx0, cx1) = if rtl {
            let sx0 = self.w - side_width;
            let sx1 = self.w - 2.0;
            (sx0, sx1, 22.0, sx0 - 22.0)
        } else {
            let sx0 = 2.0;
            let sx1 = side_width;
            (sx0, sx1, side_width + 22.0, self.w - 22.0)
        };
        let sep_x = if rtl { side_x0 } else { side_x1 };

        self.surface
            .set_pointer(self.hover_pos.filter(|_| tokens.motion.enabled));
        let frame = self.surface.begin_frame_guard();
        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        let jump_target_y = unsafe {
            let ctx = &self.surface.d2d_ctx;
            let mut root_prev_xform = Matrix3x2::identity();
            let has_open_offset = open_t < 0.999;
            if has_open_offset {
                ctx.GetTransform(&mut root_prev_xform);
                let dy = 8.0 * (1.0 - open_t);
                ctx.SetTransform(&(Matrix3x2::translation(0.0, dy) * root_prev_xform));
            }
            let Ok(bg_b) = self
                .surface
                .get_or_create_brush(tokens.window_glass(SurfaceRole::ReadingPane))
            else {
                if has_open_offset {
                    ctx.SetTransform(&root_prev_xform);
                }
                return None;
            };
            let Ok(side_b) = self
                .surface
                .get_or_create_brush(tokens.window_glass(SurfaceRole::WindowSidebar))
            else {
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

            let win_r = self.settings_window_radius_dip();
            let outer = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 1.0,
                    top: 1.0,
                    right: self.w - 1.0,
                    bottom: self.h - 1.0,
                },
                radiusX: win_r,
                radiusY: win_r,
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
            ctx.DrawRoundedRectangle(&outer, &div_b, 1.0, None);

            // Authentic 3-dot macOS traffic lights (Resizable: × − ⤢ on group hover, dimmed unfocused)
            let tl_y = 16.0_f32;
            let tl_origin = if rtl {
                D2D_POINT_2F {
                    x: side_x1 - 16.0 - 52.0,
                    y: tl_y,
                }
            } else {
                D2D_POINT_2F {
                    x: side_x0 + 16.0,
                    y: tl_y,
                }
            };
            self.tl_group_rect = D2D_RECT_F {
                left: tl_origin.x - 4.0,
                top: tl_origin.y - 4.0,
                right: tl_origin.x + 56.0,
                bottom: tl_origin.y + 16.0,
            };
            let mk_dot_r = |i: f32| {
                let cx = tl_origin.x + 6.0 + i * 20.0;
                let cy = tl_origin.y + 6.0;
                D2D_RECT_F {
                    left: cx - 8.0,
                    top: cy - 8.0,
                    right: cx + 8.0,
                    bottom: cy + 8.0,
                }
            };
            self.tl_close_rect = mk_dot_r(0.0);
            self.tl_min_rect = mk_dot_r(1.0);
            self.tl_max_rect = mk_dot_r(2.0);
            let tl_hovered = self
                .hover_pos
                .map(|(hx, hy)| {
                    hx >= self.tl_group_rect.left
                        && hx <= self.tl_group_rect.right
                        && hy >= self.tl_group_rect.top
                        && hy <= self.tl_group_rect.bottom
                })
                .unwrap_or(false);
            draw_traffic_lights(
                &self.surface,
                tl_origin,
                TrafficLightKind::Resizable,
                self.window_focused,
                tl_hovered,
                tokens.dark,
            );
            self.controls.push(HitControl {
                rect: self.tl_close_rect,
                action: ControlAction::Close,
                focusable: false,
            });
            self.controls.push(HitControl {
                rect: self.tl_min_rect,
                action: ControlAction::Minimize,
                focusable: false,
            });
            self.controls.push(HitControl {
                rect: self.tl_max_rect,
                action: ControlAction::ToggleMaximize,
                focusable: false,
            });

            // Sidebar search field (`Ctrl+F`)
            let search_r = D2D_RECT_F {
                left: side_x0 + 12.0,
                top: 42.0,
                right: side_x1 - 12.0,
                bottom: 42.0 + tokens.metrics.input_height.clamp(28.0, 32.0),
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
            let side_list_bottom = self.h - 36.0;
            // Scrollable grouped sidebar categories with spring-animated floating glass active pill
            let side_clip = D2D_RECT_F {
                left: side_x0 + 2.0,
                top: side_list_top,
                right: side_x1 - 2.0,
                bottom: side_list_bottom,
            };
            ctx.PushAxisAlignedClip(&side_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let row_h = (29.0 * tokens.density_scale).clamp(27.0, 34.0);
            let searching = !self.search_query.trim().is_empty();
            let motion = self.motion_tokens();

            // Precompute target content-space Y for the active tab so the floating glass pill
            // glides smoothly behind the icons and labels.
            let mut active_rel_y = 0.0_f32;
            {
                let mut rel_y = 0.0_f32;
                for (g_idx, &group) in SidebarGroup::ALL.iter().enumerate() {
                    if g_idx > 0 {
                        rel_y += SIDEBAR_GROUP_GAP;
                    }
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
            let pill_top = side_origin_y + self.sidebar_pill_y.value;
            let pill_mid = pill_top + row_h * 0.5;
            if !searching {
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
                    sy += SIDEBAR_GROUP_GAP;
                }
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
                            let press_c = color_with_alpha(tokens.surface_hover, 1.65);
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
                            draw_hover_glint(&self.surface, r, tokens.radii.control, &tokens, 1.0);
                        }

                        // Strict 20x20 DIP optical icon slot centered horizontally at +20 DIP
                        let icon_cx = if rtl { r.right - 20.0 } else { r.left + 20.0 };
                        let icon_cy = (r.top + r.bottom) * 0.5;
                        draw_sidebar_tab_tile(&self.surface, tab, icon_cx, icon_cy);

                        // "New" is shown only next to a name that stays whole.
                        let badge_w = if tab == SettingsTab::Music && !active {
                            let measure = |text: &str, size: f32, weight: FontWeight| {
                                self.cached_font(size, weight, TextAlign::Leading, rtl)
                                    .map_or(0.0, |f| self.surface.measure_text_width(text, &f))
                            };
                            let badge = lang.t("common.new");
                            let size = tokens.typography.badge;
                            let w = (measure(badge, size, FontWeight::Bold) + 12.0).max(36.0);
                            let name = measure(
                                tab.label(lang),
                                tokens.typography.body,
                                FontWeight::Medium,
                            );
                            (46.0 + name + 8.0 + w + 8.0 <= r.right - r.left).then_some(w)
                        } else {
                            None
                        };
                        let badge_pad = badge_w.map_or(0.0, |w| w + 8.0);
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
                            tokens.typography.body,
                            FontWeight::Medium,
                            TextAlign::Leading,
                            rtl,
                            lbl_r,
                            // The label turns white as the selection slides under it.
                            if !searching && (pill_mid - icon_cy).abs() < row_h * 0.5 {
                                tokens.accent_text
                            } else {
                                tokens.text
                            },
                        );
                        if let Some(badge_w) = badge_w {
                            let badge_h = 16.0;
                            let badge_y = (r.top + r.bottom - badge_h) * 0.5;
                            let br = if rtl {
                                D2D_RECT_F {
                                    left: r.left + 8.0,
                                    top: badge_y,
                                    right: r.left + 8.0 + badge_w,
                                    bottom: badge_y + badge_h,
                                }
                            } else {
                                D2D_RECT_F {
                                    left: r.right - 8.0 - badge_w,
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
                        } else if tab == SettingsTab::UpdatesAbout
                            && (self.latest_release.is_some() || self.staged_install.is_some())
                        {
                            // Subtle indicator dot when an update is available/ready even if dismissed.
                            let dot_x = if rtl { r.left + 14.0 } else { r.right - 14.0 };
                            let dot_y = (r.top + r.bottom) * 0.5;
                            if let Ok(acc_b) = self.surface.get_or_create_brush(tokens.accent) {
                                self.surface.d2d_ctx.FillEllipse(
                                    &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                                        point:
                                            windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F {
                                                x: dot_x,
                                                y: dot_y,
                                            },
                                        radiusX: 3.5,
                                        radiusY: 3.5,
                                    },
                                    &acc_b,
                                );
                            }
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

            // Borderless status line at very bottom of LEFT sidebar (Card 5A: ● All settings active)
            let snap_footer = self.current_snapshot();
            let draft_diff = self.draft_mgr.compute_change_set(&snap_footer);
            let can_act = matches!(
                self.draft_mgr.apply_state,
                ApplyBarState::Dirty { .. } | ApplyBarState::Failed
            );
            let show_actions = can_act || self.draft_mgr.apply_state == ApplyBarState::Applying;
            let status_dot_col = match self.draft_mgr.apply_state {
                ApplyBarState::Dirty { .. } => tokens.warning,
                ApplyBarState::Failed => tokens.danger,
                ApplyBarState::Applying => tokens.accent,
                _ => tokens.success,
            };
            let sidebar_status_txt = match self.draft_mgr.apply_state {
                ApplyBarState::Dirty { count } => {
                    lang.t("set.unsaved_n").replace("{n}", &count.to_string())
                }
                ApplyBarState::Applying => lang.t("set.applying_changes").to_string(),
                ApplyBarState::Failed => lang.t("set.apply_failed").to_string(),
                _ => {
                    if self.status_msg.is_empty() {
                        lang.t("set.all_active").to_string()
                    } else {
                        self.status_msg.clone()
                    }
                }
            };
            let st_cy = self.h - 19.0;
            let dot_cx = if rtl { side_x1 - 18.0 } else { side_x0 + 18.0 };
            if let Ok(db) = self.surface.get_or_create_brush(status_dot_col) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: dot_cx,
                            y: st_cy,
                        },
                        radiusX: 3.2,
                        radiusY: 3.2,
                    },
                    &db,
                );
            }
            let st_r = if rtl {
                D2D_RECT_F {
                    left: side_x0 + 12.0,
                    top: st_cy - 10.0,
                    right: dot_cx - 8.0,
                    bottom: st_cy + 10.0,
                }
            } else {
                D2D_RECT_F {
                    left: dot_cx + 8.0,
                    top: st_cy - 10.0,
                    right: side_x1 - 12.0,
                    bottom: st_cy + 10.0,
                }
            };
            draw_line(
                &self.surface,
                &sidebar_status_txt,
                tokens.typography.caption,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
                st_r,
                tokens.text_secondary,
            );

            // Right content header: page title + circular 28×28 DIP Reset Section (↺) button
            let page_title = if searching {
                lang.t("settings.search_results")
            } else {
                self.tab.label(lang)
            };
            let show_reset_btn = !searching && !matches!(self.tab, SettingsTab::Spaces);
            let rst_sz = 28.0_f32;
            let rst_r = if rtl {
                D2D_RECT_F {
                    left: cx0,
                    top: 11.0,
                    right: cx0 + rst_sz,
                    bottom: 11.0 + rst_sz,
                }
            } else {
                D2D_RECT_F {
                    left: cx1 - rst_sz,
                    top: 11.0,
                    right: cx1,
                    bottom: 11.0 + rst_sz,
                }
            };
            let title_right_edge = if show_reset_btn && !rtl {
                rst_r.left - 10.0
            } else {
                cx1
            };
            let title_left_edge = if show_reset_btn && rtl {
                rst_r.right + 10.0
            } else {
                cx0
            };
            draw_line(
                &self.surface,
                page_title,
                tokens.typography.page_title,
                FontWeight::Bold,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    left: title_left_edge,
                    top: 12.0,
                    right: title_right_edge,
                    bottom: HEADER_H - 10.0,
                },
                tokens.text,
            );
            if show_reset_btn {
                let rst_hov = self
                    .hover_pos
                    .map(|(hx, hy)| {
                        hx >= rst_r.left
                            && hx <= rst_r.right
                            && hy >= rst_r.top
                            && hy <= rst_r.bottom
                    })
                    .unwrap_or(false);
                let rcx = (rst_r.left + rst_r.right) * 0.5;
                let rcy = (rst_r.top + rst_r.bottom) * 0.5;
                let el = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: rcx, y: rcy },
                    radiusX: rst_sz * 0.5,
                    radiusY: rst_sz * 0.5,
                };
                let fill = tokens.frosted(
                    if rst_hov {
                        tokens.surface_hover
                    } else {
                        tokens.pill_glass_bg
                    },
                    rst_hov,
                    1.0,
                );
                if let Ok(fb) = self.surface.get_or_create_brush(fill) {
                    ctx.FillEllipse(&el, &fb);
                }
                if let Ok(bb) = self.surface.get_or_create_brush(tokens.pill_glass_border) {
                    ctx.DrawEllipse(&el, &bb, 0.9, None);
                }
                draw_glass_sheen(&self.surface, rst_r, rst_sz * 0.5, &tokens, false, 1.0);
                draw_specular_rim(&self.surface, rst_r, rst_sz * 0.5, &tokens, 0.72);
                if rst_hov {
                    draw_hover_glint(&self.surface, rst_r, rst_sz * 0.5, &tokens, 1.0);
                }
                let _ = draw_vec_reset_ccw(
                    &self.surface,
                    rcx,
                    rcy,
                    13.0,
                    if rst_hov {
                        tokens.text
                    } else {
                        tokens.text_secondary
                    },
                );
                if rst_hov {
                    draw_tooltip_bubble(
                        &self.surface,
                        (rst_r.left + rst_r.right) * 0.5,
                        rst_r.bottom + 6.0,
                        lang.t("settings.reset_section"),
                        false,
                        &tokens,
                        1.0,
                        rtl,
                    );
                }
                self.controls.push(HitControl {
                    rect: rst_r,
                    action: ControlAction::ResetSection(self.tab),
                    focusable: true,
                });
            }
            // The header line shows only while content is scrolled under it.
            if self.scroll_y > 0.5 {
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
            }

            // Scrollable right content viewport (+64 DIP extra space when clean — zero overlapping footer!)
            let active_footer_h = if show_actions { 58.0_f32 } else { 0.0_f32 };
            let clip_left = if rtl { 4.0 } else { side_width + 4.0 };
            let clip_right = if rtl { side_x0 - 4.0 } else { self.w - 4.0 };
            let footer_top = self.h - active_footer_h - 10.0;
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

            let page_top = view_top(self);
            // Soft top scroll dissolve when scrolled down
            if self.scroll_y > 1.0 {
                let top_fade = D2D_RECT_F {
                    left: clip_left,
                    top: page_top,
                    right: clip_right,
                    bottom: page_top + 16.0,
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
                let bot_fade_top = (footer_top - 22.0).max(page_top);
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

            // Interactive vertical scrollbar thumb
            if self.max_scroll > 1.0 {
                let bar_h = (res.visible_h * (res.visible_h / res.content_h))
                    .clamp(28.0_f32.min(res.visible_h.max(1.0)), res.visible_h.max(1.0));
                let frac = self.scroll_y / self.max_scroll;
                let bar_top = page_top + (res.visible_h - bar_h) * frac;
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

            // Dirty/Apply action bar visible ONLY when there are unapplied changes!
            let bar_r = D2D_RECT_F {
                left: cx0,
                top: footer_top + 6.0,
                right: cx1,
                bottom: self.h - 8.0,
            };
            let action_target = if show_actions { 1.0 } else { 0.0 };
            if !motion.enabled {
                self.footer_actions_spring.snap(action_target);
            } else {
                self.footer_actions_spring.set_target(action_target);
            }
            if show_actions {
                let status_text = match self.draft_mgr.apply_state {
                    ApplyBarState::Dirty { count } => {
                        let count_str = if count == 1 {
                            lang.t("set.unsaved_one").to_string()
                        } else {
                            format!("{count} {}", lang.t("set.unsaved_many"))
                        };
                        if draft_diff.restart_required {
                            format!("{count_str} · {}", lang.t("set.restart_required"))
                        } else {
                            count_str
                        }
                    }
                    ApplyBarState::Applying => lang.t("set.applying_changes").to_string(),
                    ApplyBarState::Failed => self
                        .draft_mgr
                        .last_error
                        .clone()
                        .unwrap_or_else(|| lang.t("set.apply_failed").to_string()),
                    _ => String::new(),
                };
                let discard_lbl = lang.t("set.discard_changes");
                let apply_lbl = lang.t("set.apply_changes");
                let changes = self.draft_mgr.diff_items(&snap_footer, lang).len();
                let review_lbl = if can_act && changes > 0 {
                    format!("{} ({changes})", lang.t("set.review"))
                } else {
                    String::new()
                };
                let labels = ApplyBarLabels {
                    status: &status_text,
                    review: &review_lbl,
                    discard: discard_lbl,
                    apply: apply_lbl,
                };
                let est_rects = measure_apply_bar_rects(&self.surface, bar_r, labels, &tokens, rtl);
                let pt_in = |r: D2D_RECT_F| {
                    self.hover_pos
                        .map(|(hx, hy)| {
                            hx >= r.left && hx <= r.right && hy >= r.top && hy <= r.bottom
                        })
                        .unwrap_or(false)
                };
                let pt_pressed = |r: D2D_RECT_F| {
                    self.pressed_pos
                        .map(|(px, py)| {
                            px >= r.left && px <= r.right && py >= r.top && py <= r.bottom
                        })
                        .unwrap_or(false)
                };
                // Tab goes through the buttons in the order they stand.
                let has_review = usize::from(!review_lbl.is_empty());
                let first = self.controls.len();
                let button = |i: usize, r: D2D_RECT_F| ControlState {
                    hovered: can_act && pt_in(r),
                    pressed: can_act && pt_pressed(r),
                    focused: can_act
                        && matches!(focused_target, Some(FocusTarget::Control(fi)) if fi == first + i),
                    disabled: !can_act,
                };
                let bar_rects = draw_apply_changes_bar_animated(
                    &self.surface,
                    bar_r,
                    self.draft_mgr.apply_state,
                    labels,
                    button(0, est_rects.review),
                    button(has_review, est_rects.discard),
                    button(has_review + 1, est_rects.apply),
                    self.footer_actions_spring.value,
                    &tokens,
                    1.0,
                    rtl,
                );

                if can_act {
                    for (rect, action) in [
                        (bar_rects.review, ControlAction::ToggleReviewChanges),
                        (bar_rects.discard, ControlAction::DiscardChanges),
                        (bar_rects.apply, ControlAction::ApplyChanges),
                    ]
                    .into_iter()
                    .skip(1 - has_review)
                    {
                        self.controls.push(HitControl {
                            rect,
                            action,
                            focusable: true,
                        });
                    }
                }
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
                fill_glass_cutout(
                    &self.surface,
                    &dr_rr,
                    tokens.window_glass(SurfaceRole::ModalSheet),
                );
                draw_sheet_edge(&self.surface, drawer_r, tokens.radii.card, &tokens);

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
                // What the drawer covers takes no clicks. The entries stay, so that the focus index
                // of the others does not move.
                for r in self
                    .controls
                    .iter_mut()
                    .map(|c| &mut c.rect)
                    .chain(self.sliders.iter_mut().map(|s| &mut s.hit_rect))
                    .chain(self.module_row_rects.iter_mut().map(|(_, r)| r))
                {
                    cut_below(r, drawer_r);
                }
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
                    let left_txt = format!("{} · {}", item.tab.label(lang), lang.t(item.label_key));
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
                            tokens.text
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

            // Modal Unsaved Changes Close Confirmation Overlay (Card 5C: 45% black scrim + R_POPOVER=24 + ModalSheet 84%)
            if self.draft_mgr.close_confirm_open {
                draw_modal_scrim(&self.surface, outer.rect, tokens.dark);
                let (discard_key, apply_key) = if self.leaving() {
                    ("set.discard_changes", "set.apply_and_go")
                } else {
                    ("set.discard_and_close", "set.apply_and_close")
                };
                // Buttons take the width of their label: translations are much longer than English.
                let btn_font = self.surface.create_font_ex(
                    tokens.typography.body,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    rtl,
                );
                let btn_width = |label: &str, min: f32| {
                    btn_font.as_ref().map_or(min, |f| {
                        (self.surface.measure_text_width(label, f) + 32.0)
                            .ceil()
                            .max(min)
                    })
                };
                let (discard_w, cancel_w, apply_w) = (
                    btn_width(lang.t(discard_key), 112.0),
                    btn_width(lang.t("common.cancel"), 88.0),
                    btn_width(lang.t(apply_key), 124.0),
                );
                let card_w = (discard_w + cancel_w + apply_w + 40.0 + 8.0 + 24.0)
                    .max(408.0)
                    .min(self.w - 48.0);
                let card_h = 168.0_f32;
                let card_r = D2D_RECT_F {
                    left: (self.w - card_w) * 0.5,
                    top: (self.h - card_h) * 0.5,
                    right: (self.w + card_w) * 0.5,
                    bottom: (self.h + card_h) * 0.5,
                };
                let pop_r = (R_POPOVER * tokens.radii.scale).clamp(6.0, R_POPOVER + 8.0);
                let card_rr = D2D1_ROUNDED_RECT {
                    rect: card_r,
                    radiusX: pop_r,
                    radiusY: pop_r,
                };
                fill_glass_cutout(
                    &self.surface,
                    &card_rr,
                    tokens.window_glass(SurfaceRole::ModalSheet),
                );
                draw_sheet_edge(&self.surface, card_r, pop_r, &tokens);

                draw_line(
                    &self.surface,
                    lang.t("set.unsaved_close_title"),
                    tokens.typography.section_heading,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                    D2D_RECT_F {
                        left: card_r.left + 20.0,
                        top: card_r.top + 18.0,
                        right: card_r.right - 20.0,
                        bottom: card_r.top + 44.0,
                    },
                    tokens.text,
                );
                if let (Ok(font), Ok(ink)) = (
                    self.surface.create_font_ex(
                        tokens.typography.secondary,
                        FontWeight::Regular,
                        TextAlign::Leading,
                        rtl,
                    ),
                    self.surface.get_or_create_brush(tokens.text_secondary),
                ) {
                    self.surface.draw_text_wrapped_ellipsis(
                        lang.t("set.unsaved_close_msg"),
                        &font,
                        D2D_RECT_F {
                            left: card_r.left + 20.0,
                            top: card_r.top + 52.0,
                            right: card_r.right - 20.0,
                            bottom: card_r.top + 92.0,
                        },
                        &ink,
                    );
                }

                // Card 5C layout: Discard (left, crimson) · Cancel · Apply & Close (right, Primary)
                let btn_y = card_r.bottom - 50.0;
                let btn_h = 32.0;
                let (r_discard, r_cancel, r_apply) = if rtl {
                    (
                        D2D_RECT_F {
                            left: card_r.right - 20.0 - discard_w,
                            top: btn_y,
                            right: card_r.right - 20.0,
                            bottom: btn_y + btn_h,
                        },
                        D2D_RECT_F {
                            left: card_r.left + 20.0 + apply_w + 8.0,
                            top: btn_y,
                            right: card_r.left + 20.0 + apply_w + 8.0 + cancel_w,
                            bottom: btn_y + btn_h,
                        },
                        D2D_RECT_F {
                            left: card_r.left + 20.0,
                            top: btn_y,
                            right: card_r.left + 20.0 + apply_w,
                            bottom: btn_y + btn_h,
                        },
                    )
                } else {
                    (
                        D2D_RECT_F {
                            left: card_r.left + 20.0,
                            top: btn_y,
                            right: card_r.left + 20.0 + discard_w,
                            bottom: btn_y + btn_h,
                        },
                        D2D_RECT_F {
                            left: card_r.right - 20.0 - apply_w - 8.0 - cancel_w,
                            top: btn_y,
                            right: card_r.right - 20.0 - apply_w - 8.0,
                            bottom: btn_y + btn_h,
                        },
                        D2D_RECT_F {
                            left: card_r.right - 20.0 - apply_w,
                            top: btn_y,
                            right: card_r.right - 20.0,
                            bottom: btn_y + btn_h,
                        },
                    )
                };
                let btns = [
                    (
                        r_discard,
                        lang.t(discard_key),
                        ControlAction::DiscardAndClose,
                        ButtonVariant::Danger,
                    ),
                    (
                        r_cancel,
                        lang.t("common.cancel"),
                        ControlAction::CancelClose,
                        ButtonVariant::Secondary,
                    ),
                    (
                        r_apply,
                        lang.t(apply_key),
                        ControlAction::ApplyAndClose,
                        ButtonVariant::Primary,
                    ),
                ];
                let mut modal_ctrls = Vec::with_capacity(4);
                self.controls.clear();
                self.sliders.clear();
                self.module_row_rects.clear();
                self.scrollbar_rect = None;
                for (i, (br, lbl, act, var)) in btns.into_iter().enumerate() {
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
            self.commit_usable_width_edit();
            self.search_focused = false;
            return None;
        };
        if !matches!(act, ControlAction::FocusTopBarUsableWidth) {
            self.commit_usable_width_edit();
        }
        if !matches!(
            act,
            ControlAction::FocusSearch | ControlAction::FocusTopBarUsableWidth
        ) {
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
                self.usable_width_edit = None;
                self.search_selected_idx = 0;
                self.highlighted_setting = None;
                self.pending_scroll_to_setting = None;
                self.lang_dropdown_open = false;
                self.focus_idx = None;
                self.reset_tab_control_springs();
                self.start_tab_transition(prev_tab, t);
                if prev_tab == SettingsTab::Wallpaper && t != SettingsTab::Wallpaper {
                    self.evict_wallpaper_bitmaps();
                }
                if t == SettingsTab::Battery {
                    self.refresh_battery_preserve_draft();
                } else if t == SettingsTab::Performance {
                    self.hardware = detect_hardware_capabilities();
                    self.last_perf_poll = Some(Instant::now());
                } else if t == SettingsTab::Wallpaper {
                    self.refresh_wallpaper_tab();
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
                self.usable_width_edit = None;
                self.search_selected_idx = 0;
                self.draft_mgr.review_open = false;
                self.highlighted_setting = Some(setting_id);
                self.pending_scroll_to_setting = Some(setting_id);
                if tabs::is_advanced_appearance(setting_id) {
                    self.advanced_geometry_open = true;
                }
                self.lang_dropdown_open = false;
                self.focus_idx = None;
                self.reset_tab_control_springs();
                self.start_tab_transition(prev_tab, t);
                if prev_tab == SettingsTab::Wallpaper && t != SettingsTab::Wallpaper {
                    self.evict_wallpaper_bitmaps();
                }
                if t == SettingsTab::Battery {
                    self.refresh_battery_preserve_draft();
                } else if t == SettingsTab::Performance {
                    self.hardware = detect_hardware_capabilities();
                    self.last_perf_poll = Some(Instant::now());
                } else if t == SettingsTab::Wallpaper {
                    self.refresh_wallpaper_tab();
                } else if t == SettingsTab::FootprintCleanup {
                    self.refresh_footprint();
                } else if t == SettingsTab::BackupRestore {
                    self.refresh_backups();
                } else if t == SettingsTab::UpdatesAbout {
                    self.update_history = load_update_history();
                }
            }
            ControlAction::Nothing => {}
            ControlAction::ToggleFootprintList => {
                self.footprint_open = !self.footprint_open;
            }
            ControlAction::Close => self.request_close(),
            ControlAction::Minimize => {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                }
                return None;
            }
            ControlAction::ToggleMaximize => {
                let mon = monitor_from_cursor();
                if self.maximized {
                    if let Some((x, y, w_px, h_px)) = self.restore_rect_px.take() {
                        unsafe {
                            let _ = SetWindowPos(
                                self.hwnd,
                                HWND_TOPMOST,
                                x,
                                y,
                                w_px,
                                h_px,
                                SWP_NOZORDER,
                            );
                        }
                        self.w = (w_px as f32 * 96.0 / self.dpi).max(640.0);
                        self.h = (h_px as f32 * 96.0 / self.dpi).max(480.0);
                        let _ =
                            self.surface
                                .resize(w_px.max(1) as u32, h_px.max(1) as u32, self.dpi);
                    }
                    self.maximized = false;
                } else {
                    let mut rc = RECT::default();
                    if unsafe { GetWindowRect(self.hwnd, &mut rc).is_ok() } {
                        self.restore_rect_px =
                            Some((rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top));
                    }
                    let wx = mon.work_rect.left;
                    let wy = mon.work_rect.top;
                    let ww = (mon.work_rect.right - mon.work_rect.left).max(800);
                    let wh = (mon.work_rect.bottom - mon.work_rect.top).max(600);
                    unsafe {
                        let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, wx, wy, ww, wh, SWP_NOZORDER);
                    }
                    self.w = (ww as f32 * 96.0 / self.dpi).max(640.0);
                    self.h = (wh as f32 * 96.0 / self.dpi).max(480.0);
                    let _ = self
                        .surface
                        .resize(ww.max(1) as u32, wh.max(1) as u32, self.dpi);
                    self.maximized = true;
                }
            }
            ControlAction::ResetSection(tab) => {
                if self.config.general.confirm_destructive_actions {
                    return Some(DeferredAction::ResetSectionConfirm(tab));
                }
                reset_section_to_defaults(&mut self.config, &mut self.topbar_modules, tab);
                self.on_draft_mutated();
                self.status_msg = detect_os_lang(&self.config.general.language)
                    .t("settings.section_reset")
                    .into();
            }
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
                self.stay();
                if let Some(tab) = self.pending_tab.take() {
                    return self.dispatch_action(ControlAction::SelectTab(tab));
                }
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
            ControlAction::SetSplitLeft(screen) => {
                self.config.topbar.split_left = screen;
                self.on_draft_mutated();
            }
            ControlAction::SetSplitRight(screen) => {
                self.config.topbar.split_right = screen;
                self.on_draft_mutated();
            }
            ControlAction::SetSplitCenter(place) => {
                self.config.topbar.split_center = place;
                self.on_draft_mutated();
            }
            ControlAction::ToggleSystemTransparency => tabs::toggle_system_setting(true),
            ControlAction::ToggleSystemAnimations => tabs::toggle_system_setting(false),
            ControlAction::OpenSystemPage(target) => glass_win_shell::launch_app(target, ""),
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
            ControlAction::SetWinKeyTarget(target) => {
                self.config.general.win_key_opens_menu = target.is_some();
                if let Some(target) = target {
                    self.config.general.win_key_target = target;
                }
                self.on_draft_mutated();
            }
            ControlAction::ToggleLayoutSwitchAssist => {
                self.config.general.layout_switch_assist =
                    !self.config.general.layout_switch_assist;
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
                self.request_leave(|st| st.open_widget_gallery_requested = true);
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
            ControlAction::SetDockVisibility(vis) => {
                vis.apply_to_config(&mut self.config.dock);
                self.on_draft_mutated();
            }
            ControlAction::SetDockGlint(style) => {
                self.config.dock.cursor_glint = style;
                self.on_draft_mutated();
            }
            ControlAction::SetTopBarStyle(style) => {
                style.apply_to_config(&mut self.config.topbar);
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
            ControlAction::ToggleStartMenuSizeLock => {
                self.config.start_menu.size_locked = !self.config.start_menu.size_locked;
                self.on_draft_mutated();
            }
            ControlAction::ToggleStartMenuRecent => {
                self.config.start_menu.show_recent = !self.config.start_menu.show_recent;
                self.on_draft_mutated();
            }
            ControlAction::ToggleStartMenuDock => {
                self.config.start_menu.always_show_dock = !self.config.start_menu.always_show_dock;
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
            ControlAction::ToggleTopBarUsableWidth => {
                let next = !self.config.topbar.usable_width_enabled;
                self.config.topbar.usable_width_enabled = next;
                if !next {
                    self.usable_width_edit = None;
                }
                self.on_draft_mutated();
            }
            ControlAction::FocusTopBarUsableWidth => {
                if self.usable_width_edit.is_none() {
                    let (min, max) = SliderKind::TopBarUsableWidth.effective_range(&self.config);
                    let cur = self.config.topbar.usable_width.clamp(min, max);
                    self.usable_width_edit = Some(format!("{:.0}", cur));
                    self.search_focused = false;
                    self.kb_nav = false;
                }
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
            ControlAction::ToggleCursorLight => {
                self.config.topbar.cursor_light = !self.config.topbar.cursor_light;
                self.on_draft_mutated();
            }
            ControlAction::ToggleDesktopStrip => {
                self.config.topbar.show_desktop_strip = !self.config.topbar.show_desktop_strip;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAdaptivePreserveBrightDark => {
                self.config.topbar.adaptive_preserve_bright_dark =
                    !self.config.topbar.adaptive_preserve_bright_dark;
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
            ControlAction::TogglePlayerVisualizer => {
                self.config.media.visualizer_in_player = !self.config.media.visualizer_in_player;
                self.on_draft_mutated();
            }
            ControlAction::ToggleTopbarVisualizer => {
                self.config.media.visualizer_in_topbar = !self.config.media.visualizer_in_topbar;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandVisualizer => {
                self.config.media.visualizer_in_island = !self.config.media.visualizer_in_island;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWidgetVisualizer => {
                self.config.media.visualizer_in_widget = !self.config.media.visualizer_in_widget;
                self.on_draft_mutated();
            }
            ControlAction::ToggleBannerVisualizer => {
                self.config.media.visualizer_in_banner = !self.config.media.visualizer_in_banner;
                self.on_draft_mutated();
            }
            ControlAction::ToggleVisualizerBeatBorder => {
                self.config.media.visualizer_beat_border =
                    !self.config.media.visualizer_beat_border;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandBeatGlow => {
                self.config.media.beat_border_in_island = !self.config.media.beat_border_in_island;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWidgetBeatGlow => {
                self.config.media.beat_border_in_widget = !self.config.media.beat_border_in_widget;
                self.on_draft_mutated();
            }
            ControlAction::SetBeatRimIntensity(level) => {
                self.config.media.beat_rim_intensity = level;
                self.on_draft_mutated();
            }
            ControlAction::ReplayAnimationPreview => {
                let target = if self.anim_preview_dir >= 0.0 {
                    0.0
                } else {
                    1.0
                };
                self.anim_preview_dir = if target > 0.5 { 1.0 } else { -1.0 };
                // Turned round from where it is, with its speed: a second click never jumps.
                let motion = self.motion_tokens();
                let open = target > 0.5;
                let presets = [
                    motion.snappy_preset(open),
                    motion.popover_preset(open),
                    motion.morph_preset(open),
                ];
                for (spring, config) in self.anim_preview_springs.iter_mut().zip(presets) {
                    spring.config = config;
                    if motion.enabled {
                        spring.set_target(target);
                    } else {
                        spring.snap(target);
                    }
                }
            }
            ControlAction::ToggleDockBeatBorder => {
                self.config.dock.visualizer_beat_border = !self.config.dock.visualizer_beat_border;
                self.on_draft_mutated();
            }
            ControlAction::ToggleStandaloneVisualizer => {
                let cur = self.topbar_modules.mode_of(TopBarModuleId::AudioEqualizer);
                let next = if cur == ModuleVisibility::Hidden {
                    ModuleVisibility::Contextual
                } else {
                    ModuleVisibility::Hidden
                };
                self.topbar_modules
                    .set_mode(TopBarModuleId::AudioEqualizer.as_str(), next);
                self.sync_legacy_topbar_flags_from_modules();
            }
            ControlAction::ToggleGlobalMenu => {
                self.config.topbar.show_global_menu = !self.config.topbar.show_global_menu;
                self.on_draft_mutated();
            }
            ControlAction::ToggleGlassIsland => {
                self.config.topbar.glass_island_enabled = !self.config.topbar.glass_island_enabled;
                self.on_draft_mutated();
            }
            ControlAction::SetGlassIslandMode(mode) => {
                self.config.topbar.glass_island.mode = mode;
                self.on_draft_mutated();
            }
            ControlAction::SetIslandScreen(screen) => {
                self.config.topbar.glass_island.screen = screen;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandClickOnlyExpand => {
                self.config.topbar.glass_island.click_only_expand =
                    !self.config.topbar.glass_island.click_only_expand;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowMedia => {
                self.config.topbar.glass_island.show_media =
                    !self.config.topbar.glass_island.show_media;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowNotifications => {
                self.config.topbar.glass_island.show_notifications =
                    !self.config.topbar.glass_island.show_notifications;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowLayoutFlash => {
                self.config.topbar.glass_island.show_layout_flash =
                    !self.config.topbar.glass_island.show_layout_flash;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLyrics => {
                self.config.media.lyrics_enabled = !self.config.media.lyrics_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLyricsWords => {
                self.config.media.lyrics_words = !self.config.media.lyrics_words;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowTimers => {
                self.config.topbar.glass_island.show_timers =
                    !self.config.topbar.glass_island.show_timers;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowCameraMic => {
                self.config.topbar.glass_island.show_camera_mic =
                    !self.config.topbar.glass_island.show_camera_mic;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowTransfers => {
                self.config.topbar.glass_island.show_transfers =
                    !self.config.topbar.glass_island.show_transfers;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowDevices => {
                self.config.topbar.glass_island.show_devices =
                    !self.config.topbar.glass_island.show_devices;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowShelf => {
                self.config.topbar.glass_island.show_shelf =
                    !self.config.topbar.glass_island.show_shelf;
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
            ControlAction::SetStartMenuMonitor(mode, idx) => {
                self.config.start_menu.monitor_mode = mode;
                self.config.start_menu.monitor_index = idx;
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
                self.request_leave(|st| st.enter_topbar_edit_requested = true);
            }
            // Appearance
            ControlAction::SetThemeMode(mode) => {
                let os_dark = is_windows_dark_theme_enabled();
                self.config.theme.set_mode(mode, os_dark);
                self.config.powertools.light_switch = mode == ThemeMode::Schedule;
                self.on_draft_mutated();
            }
            ControlAction::AdjustScheduleDayHour(delta) => {
                let cur = self.config.powertools.light_switch_day_hour as i8;
                self.config.powertools.light_switch_day_hour = (cur + delta).rem_euclid(24) as u8;
                self.on_draft_mutated();
            }
            ControlAction::AdjustScheduleNightHour(delta) => {
                let cur = self.config.powertools.light_switch_night_hour as i8;
                self.config.powertools.light_switch_night_hour = (cur + delta).rem_euclid(24) as u8;
                self.on_draft_mutated();
            }
            ControlAction::SetAccentColor(rgba) => {
                self.config.theme.accent_color = rgba;
                self.on_draft_mutated();
            }
            ControlAction::OpenColorEditor => {
                return Some(DeferredAction::OpenColorEditor);
            }
            ControlAction::SetGlassPreset(preset) => {
                self.config.theme.set_glass_preset(preset);
                self.on_draft_mutated();
            }
            ControlAction::SetChromaticEdge(edge) => {
                self.config.theme.chromatic_edge = edge;
                self.on_draft_mutated();
            }
            ControlAction::SetVisualizerPalette(pal) => {
                self.config.media.visualizer_palette = pal;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAdvancedGeometry => {
                self.advanced_geometry_open = !self.advanced_geometry_open;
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
            // Wallpaper Studio
            ControlAction::SetWallpaperMode(mode) => {
                self.config.wallpaper.mode = mode;
                // A picture mode shows the selected picture, so that is the one to apply.
                if mode != WallpaperMode::SolidColor
                    && self.config.wallpaper.active_wallpaper.is_empty()
                {
                    self.config.wallpaper.active_wallpaper = self.wp.selected_path.clone();
                }
                self.on_draft_mutated();
            }
            ControlAction::SetWallpaperFit(fit) => {
                self.config.wallpaper.fit = fit;
                self.on_draft_mutated();
            }
            ControlAction::SetWallpaperMonitor(idx) => {
                self.wp.selected_monitor_idx = idx.min(self.wp.monitors.len());
            }
            ControlAction::SetWallpaperFilter(filter) => {
                self.wp.filter = filter;
            }
            ControlAction::SelectWallpaperThumb(path) => {
                let is_double = self
                    .wp
                    .last_click_thumb
                    .as_ref()
                    .is_some_and(|(prev, ts)| prev == &path && ts.elapsed().as_millis() <= 450);
                self.wp.last_click_thumb = Some((path.clone(), Instant::now()));
                self.choose_wallpaper(&path);
                if is_double {
                    let monitor = self.selected_wallpaper_monitor();
                    self.spawn_wallpaper_apply(path, monitor);
                }
            }
            ControlAction::ExtractWallpaperAccent => {
                if !self.wp.selected_path.is_empty() {
                    return Some(DeferredAction::ExtractWallpaperAccentNow(
                        std::path::PathBuf::from(&self.wp.selected_path),
                    ));
                }
            }
            ControlAction::RestorePreviousWallpaper => self.spawn_wallpaper_restore(),
            ControlAction::OpenWallpaperSolidColorEditor => {
                return Some(DeferredAction::OpenWallpaperSolidColorEditor);
            }
            ControlAction::ImportWallpaperImages => {
                return Some(DeferredAction::ImportWallpaperImages);
            }
            ControlAction::ChooseSlideshowFolder => {
                return Some(DeferredAction::ChooseSlideshowFolder);
            }
            ControlAction::AddSlideshowFolder => {
                return Some(DeferredAction::AddSlideshowFolder);
            }
            ControlAction::SetSlideshowInterval(mins) => {
                self.config.wallpaper.slideshow_interval_mins = mins.clamp(1, 1440);
                self.on_draft_mutated();
            }
            ControlAction::ToggleSlideshowShuffle => {
                self.config.wallpaper.slideshow_shuffle = !self.config.wallpaper.slideshow_shuffle;
                self.on_draft_mutated();
            }
            ControlAction::ToggleSlideshowPauseBattery => {
                self.config.wallpaper.slideshow_pause_on_battery =
                    !self.config.wallpaper.slideshow_pause_on_battery;
                self.on_draft_mutated();
            }
            ControlAction::SlideshowPrevWallpaper => {
                let cands = list_slideshow_candidates(&self.config.wallpaper);
                if let Some(prev) = SlideshowScheduler::pick_prev(&cands, &self.wp.selected_path) {
                    self.wp.selected_path = prev.to_string_lossy().to_string();
                    self.spawn_wallpaper_hero_decode();
                    self.spawn_wallpaper_apply(prev, None);
                }
            }
            ControlAction::SlideshowNextWallpaper => {
                let cands = list_slideshow_candidates(&self.config.wallpaper);
                self.wp.shuffle_seed = self.wp.shuffle_seed.wrapping_add(1);
                if let Some(next) = SlideshowScheduler::pick_next(
                    &cands,
                    &self.wp.selected_path,
                    self.config.wallpaper.slideshow_shuffle,
                    self.wp.shuffle_seed,
                ) {
                    self.wp.selected_path = next.to_string_lossy().to_string();
                    self.spawn_wallpaper_hero_decode();
                    self.spawn_wallpaper_apply(next, None);
                }
            }
            ControlAction::ToggleWallpaperAutoAccent => {
                self.config.wallpaper.auto_accent_from_wallpaper =
                    !self.config.wallpaper.auto_accent_from_wallpaper;
                self.on_draft_mutated();
            }
            ControlAction::ClearDayWallpaper => {
                self.config.wallpaper.day_wallpaper.clear();
                self.on_draft_mutated();
            }
            ControlAction::ClearNightWallpaper => {
                self.config.wallpaper.night_wallpaper.clear();
                self.on_draft_mutated();
            }
            ControlAction::ClearWallpaperFxCache => {
                let freed = clear_wallpaper_caches();
                self.wp.fx_cache_bytes = wallpaper_fx_cache_bytes();
                self.wp.evict_bitmaps();
                self.spawn_wallpaper_decode_worker();
                self.status_msg = format!(
                    "{}: {:.1} KB",
                    lang.t("wp.clear_fx_cache"),
                    freed as f64 / 1024.0
                );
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
                    let alive = Arc::clone(&self.alive);
                    let gen = self.session_gen;
                    std::thread::spawn(move || {
                        let res = generate_and_open_battery_report();
                        if !alive.load(Ordering::Acquire) {
                            return;
                        }
                        if let Ok(mut g) = BATTERY_REPORT_MAILBOX.lock() {
                            *g = Some((gen, res));
                        }
                        if alive.load(Ordering::Acquire) {
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_APP_BATTERY_REPORT_DONE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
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
                let next = !self.config.powertools.light_switch;
                self.config.powertools.light_switch = next;
                if next {
                    self.config.theme.mode = Some(ThemeMode::Schedule);
                } else if self.config.theme.resolved_mode() == ThemeMode::Schedule {
                    self.config.theme.mode = Some(if self.config.theme.dark_mode {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    });
                }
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
            ControlAction::TogglePtAltTab => {
                self.config.powertools.alt_tab_switcher = !self.config.powertools.alt_tab_switcher;
                self.on_draft_mutated();
            }
            ControlAction::TogglePauseClipboard5m => {
                let now_unix = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                if glass_win_shell::is_clipboard_paused() {
                    glass_win_shell::set_clipboard_paused_until_unix(None);
                    self.status_msg = detect_os_lang(&self.config.general.language)
                        .t("set.clip_resumed")
                        .into();
                } else {
                    glass_win_shell::set_clipboard_paused_until_unix(Some(
                        now_unix.saturating_add(300),
                    ));
                    self.status_msg = detect_os_lang(&self.config.general.language)
                        .t("set.clip_paused")
                        .into();
                }
            }
            ControlAction::OpenThemeScheduleLink => {
                let prev = self.tab;
                self.tab = SettingsTab::Appearance;
                self.config.theme.set_mode(
                    glass_core::ThemeMode::Schedule,
                    is_windows_dark_theme_enabled(),
                );
                self.config.powertools.light_switch = true;
                self.snap_scroll(0.0);
                self.start_tab_transition(prev, SettingsTab::Appearance);
                self.on_draft_mutated();
            }
            ControlAction::ToggleDevDiagnostics => {
                self.dev_diag_open = !self.dev_diag_open;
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
            ControlAction::ToggleEarPause => {
                self.config.notifications.pause_on_ear_removal =
                    !self.config.notifications.pause_on_ear_removal;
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
            ControlAction::OpenChoices { anchor, items } => {
                return Some(DeferredAction::OpenChoices { anchor, items });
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
                self.request_leave(|st| st.open_spaces_editor_requested = Some(tpl_id));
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
            ControlAction::OpenWinNotifSettings => {
                // Without access the general page would not help: the switch is on another one.
                if glass_win_shell::current_notification_bridge_status()
                    == glass_win_shell::NotificationBridgeStatus::NeedsAccess
                {
                    glass_win_shell::open_notification_access_settings();
                } else {
                    glass_win_shell::open_notifications_settings();
                }
            }
            ControlAction::SendTestNotification => {
                return Some(DeferredAction::SendTestNotification);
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
                return Some(DeferredAction::ImportBackupFile(self.config.clone()));
            }
            ControlAction::OpenBackupsDir => {
                let d = active_backups_dir(&self.config);
                let _ = fs::create_dir_all(&d);
                open_folder_in_explorer(&d);
            }
            ControlAction::RestoreLocalBackup(p) => {
                return Some(DeferredAction::RestoreLocalBackupModal(p));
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
                // Only this: the other edits stay a draft.
                let committed = &mut self.draft_mgr.committed;
                let before = committed.config.clone();
                committed.config.general.autostart = false;
                committed.system.autostart_enabled = false;
                let saved = committed.config.save();
                let next = committed.config.clone();
                self.refresh_footprint();
                self.on_draft_mutated();
                self.status_msg = lang
                    .t(match saved {
                        Ok(()) => "set.registry_removed",
                        Err(_) => "set.save_failed",
                    })
                    .into();
                live_notify = Some((next.clone(), before.diff(&next)));
            }
            ControlAction::MigrateLegacyAppData => {
                let p = paths::current_paths();
                if let Some((legacy_dir, legacy_bytes)) =
                    paths::has_migratable_legacy_appdata(&p.data_dir)
                {
                    if sheets::show_legacy_migration_sheet(legacy_bytes, lang, &self.config.theme) {
                        match paths::migrate_and_cleanup_legacy_appdata(&legacy_dir, &p.data_dir) {
                            Ok(rep) => {
                                if rep.imported_config {
                                    self.config = AppConfig::load_or_create();
                                }
                                self.config.rebase_paths(&legacy_dir, &p.data_dir);
                                self.config.general.legacy_appdata_prompt_dismissed = true;
                                let saved = self.config.save();
                                self.reload_external_stores();
                                self.refresh_footprint();
                                let (cfg, diff) = self.sync_committed_from_current();
                                self.status_msg = match saved {
                                    Ok(()) => format!(
                                        "{} ({} files)",
                                        lang.t("sheet.legacy_migrate_btn"),
                                        rep.copied_files
                                    ),
                                    Err(e) => e,
                                };
                                live_notify = Some((cfg, diff));
                            }
                            Err(e) => {
                                self.status_msg = e;
                            }
                        }
                    }
                }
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
                    let alive = Arc::clone(&self.alive);
                    let gen = self.session_gen;
                    std::thread::spawn(move || {
                        let res = check_for_updates_sync(&upd_cfg);
                        if !alive.load(Ordering::Acquire) {
                            return;
                        }
                        if let Ok(mut g) = UPD_CHECK_MAILBOX.lock() {
                            *g = Some((gen, res));
                        }
                        if alive.load(Ordering::Acquire) {
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_APP_UPD_CHECK_DONE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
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
                        let alive = Arc::clone(&self.alive);
                        let gen = self.session_gen;
                        std::thread::spawn(move || {
                            let res = stage_portable_update(&rel, &cfg_clone, |dl, tot| {
                                if !alive.load(Ordering::Acquire) {
                                    return;
                                }
                                if let Ok(mut g) = UPD_PROGRESS_MAILBOX.lock() {
                                    *g = Some((gen, (dl, tot)));
                                }
                                if alive.load(Ordering::Acquire) {
                                    unsafe {
                                        let _ = PostMessageW(
                                            HWND(hwnd_raw as *mut _),
                                            WM_APP_UPD_PROGRESS,
                                            WPARAM(0),
                                            LPARAM(0),
                                        );
                                    }
                                }
                            });
                            if !alive.load(Ordering::Acquire) {
                                return;
                            }
                            if let Ok(mut g) = UPD_STAGE_MAILBOX.lock() {
                                *g = Some((gen, res));
                            }
                            if alive.load(Ordering::Acquire) {
                                unsafe {
                                    let _ = PostMessageW(
                                        HWND(hwnd_raw as *mut _),
                                        WM_APP_UPD_STAGE_DONE,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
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
            ControlAction::OpenStoreUpdates => {
                glass_win_shell::package::open_store_updates();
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
            ControlAction::OpenDonate => {
                open_url_in_browser(DONATE_URL);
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

fn execute_deferred_action(def: DeferredAction, owner_hwnd: HWND) {
    match def {
        DeferredAction::ExportBackupZip(cfg) => {
            let default_name = format!("GlassShell-v{APP_VERSION}-backup.zip");
            if let Some(dest) = pick_export_zip_path(
                owner_hwnd,
                &default_name,
                &dialog_title("backup.export_zip"),
            ) {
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
        DeferredAction::ImportBackupFile(cfg) => {
            if let Some(src) =
                pick_import_backup_path(owner_hwnd, &dialog_title("backup.import_zip"))
            {
                let snap = SET_ST.with(|c| {
                    c.try_borrow().ok().and_then(|g| {
                        let s = g.as_ref()?;
                        Some((
                            s.config.theme.clone(),
                            detect_os_lang(&s.config.general.language),
                            s.restore_category,
                        ))
                    })
                });
                let Some((theme, lang, default_scope)) = snap else {
                    return;
                };
                let (ver, size_b) = inspect_backup(&src, Some(&cfg))
                    .map(|p| {
                        (
                            p.manifest.app_version,
                            std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0),
                        )
                    })
                    .unwrap_or_else(|_| {
                        (
                            "?".into(),
                            std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0),
                        )
                    });
                let fname = src
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                let Some(chosen_scope) = sheets::show_restore_backup_sheet(
                    &theme,
                    lang,
                    &fname,
                    &ver,
                    size_b,
                    default_scope,
                ) else {
                    return;
                };
                let res = restore_backup(&cfg, &src, chosen_scope);
                let mut live: Option<(AppConfig, ConfigChangeSet)> = None;
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.restore_category = chosen_scope;
                            let lang = detect_os_lang(&st.config.general.language);
                            match res {
                                Ok((merged, prev)) => {
                                    st.config = merged;
                                    st.reload_external_stores();
                                    st.refresh_backups();
                                    live = Some(st.sync_committed_from_current());
                                    st.status_msg = format!(
                                        "{} ({} v{})",
                                        lang.t("set.backup_restored"),
                                        fname,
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
        DeferredAction::RestoreLocalBackupModal(src) => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.clone(),
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                        s.restore_category,
                    ))
                })
            });
            let Some((cfg, theme, lang, default_scope)) = snap else {
                return;
            };
            let (ver, size_b) = inspect_backup(&src, Some(&cfg))
                .map(|p| {
                    (
                        p.manifest.app_version,
                        std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0),
                    )
                })
                .unwrap_or_else(|_| {
                    (
                        "?".into(),
                        std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0),
                    )
                });
            let fname = src
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let Some(chosen_scope) = sheets::show_restore_backup_sheet(
                &theme,
                lang,
                &fname,
                &ver,
                size_b,
                default_scope,
            ) else {
                return;
            };
            let res = restore_backup(&cfg, &src, chosen_scope);
            let mut live: Option<(AppConfig, ConfigChangeSet)> = None;
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.restore_category = chosen_scope;
                        let lang = detect_os_lang(&st.config.general.language);
                        match res {
                            Ok((merged, _)) => {
                                st.config = merged;
                                st.reload_external_stores();
                                st.refresh_backups();
                                live = Some(st.sync_committed_from_current());
                                st.status_msg = lang.t("set.backup_restored").into();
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
        DeferredAction::OpenColorEditor => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    let ac = s.config.theme.accent_color;
                    Some((
                        [
                            (ac[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                            (ac[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                            (ac[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                        ],
                        s.config.theme.custom_recent_accents.clone(),
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                    ))
                })
            });
            if let Some((initial_rgb, recent, theme, lang)) = snap {
                let res = show_color_editor_popover(ColorEditorOptions {
                    initial_rgb,
                    recent: &recent,
                    theme: &theme,
                    lang,
                    anchor_screen_px: None,
                    title: lang.t("wp.open_color_editor"),
                    cancel_label: lang.t("common.cancel"),
                    apply_label: lang.t("common.apply"),
                });
                if let Some(picked) = res {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.theme.accent_color = [
                                    picked.rgb[0] as f32 / 255.0,
                                    picked.rgb[1] as f32 / 255.0,
                                    picked.rgb[2] as f32 / 255.0,
                                    1.0,
                                ];
                                st.config.theme.custom_recent_accents = picked.recent;
                                st.on_draft_mutated();
                                st.status_msg =
                                    format!("{}: {}", lang.t("app_cfg.accent_color"), picked.hex);
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::OpenWallpaperSolidColorEditor => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.wallpaper.solid_color,
                        s.config.theme.custom_recent_accents.clone(),
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                    ))
                })
            });
            if let Some((initial_rgb, recent, theme, lang)) = snap {
                let res = show_color_editor_popover(ColorEditorOptions {
                    initial_rgb,
                    recent: &recent,
                    theme: &theme,
                    lang,
                    anchor_screen_px: None,
                    title: lang.t("wp.solid_color"),
                    cancel_label: lang.t("common.cancel"),
                    apply_label: lang.t("common.done"),
                });
                if let Some(picked) = res {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.wallpaper.solid_color = picked.rgb;
                                st.config.wallpaper.mode = WallpaperMode::SolidColor;
                                st.config.theme.custom_recent_accents = picked.recent;
                                st.on_draft_mutated();
                                st.status_msg =
                                    format!("{} {}", lang.t("wp.solid_color"), picked.hex);
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::ExtractWallpaperAccentNow(path) => {
            if let Some((rgb, analysis)) = extract_accent_from_wallpaper_file(&path) {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.config.theme.accent_color = [
                                rgb[0] as f32 / 255.0,
                                rgb[1] as f32 / 255.0,
                                rgb[2] as f32 / 255.0,
                                1.0,
                            ];
                            st.config.theme.push_recent_accent(rgb);
                            st.wp
                                .thumb_analysis
                                .insert(path.to_string_lossy().to_string(), analysis);
                            st.on_draft_mutated();
                            st.status_msg =
                                format!("Accent #{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::ImportWallpaperImages => {
            let picked = pick_wallpaper_images(owner_hwnd, &dialog_title("wp.import_images"));
            if !picked.is_empty() {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.spawn_wallpaper_import(picked);
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::ChooseSlideshowFolder => {
            if let Some(folder) =
                pick_wallpaper_folder(owner_hwnd, &dialog_title("wp.choose_folder"))
            {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.config.wallpaper.slideshow_folder =
                                folder.to_string_lossy().to_string();
                            st.on_draft_mutated();
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::AddSlideshowFolder => {
            if let Some(folder) =
                pick_wallpaper_folder(owner_hwnd, &dialog_title("wp.choose_folder"))
            {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let s = folder.to_string_lossy().to_string();
                            if !st
                                .config
                                .wallpaper
                                .slideshow_extra_folders
                                .iter()
                                .any(|f| f.eq_ignore_ascii_case(&s))
                            {
                                st.config.wallpaper.slideshow_extra_folders.push(s);
                                st.config.wallpaper.validate_and_clamp();
                                st.on_draft_mutated();
                            }
                            st.render();
                        }
                    }
                });
            }
        }
        DeferredAction::WallpaperContextMenu {
            path,
            source,
            screen_x,
            screen_y,
        } => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                        s.wp.monitors.clone(),
                        s.config.general.confirm_destructive_actions,
                    ))
                })
            });
            let Some((theme, lang, monitors, confirm_rm)) = snap else {
                return;
            };
            enum MenuAct {
                SetAll,
                SetMon(String),
                SetDay,
                SetNight,
                ExtractAccent,
                ShowFolder,
                Remove,
            }
            let mut entries: Vec<PopoverEntry> = Vec::new();
            let mut actions: Vec<MenuAct> = Vec::new();
            let push_act = |entries: &mut Vec<PopoverEntry>,
                            actions: &mut Vec<MenuAct>,
                            label: String,
                            danger: bool,
                            act: MenuAct| {
                let id = actions.len();
                entries.push(PopoverEntry::action(id, label, None, false, danger));
                actions.push(act);
            };
            push_act(
                &mut entries,
                &mut actions,
                lang.t("wp.ctx_set_all").to_string(),
                false,
                MenuAct::SetAll,
            );
            if monitors.len() > 1 {
                for m in &monitors {
                    push_act(
                        &mut entries,
                        &mut actions,
                        format!(
                            "{} {}",
                            lang.t("wp.ctx_set_monitor"),
                            tabs::wallpaper_monitor_name(m, lang)
                        ),
                        false,
                        MenuAct::SetMon(m.device_id.clone()),
                    );
                }
            }
            entries.push(PopoverEntry::Separator);
            push_act(
                &mut entries,
                &mut actions,
                lang.t("wp.ctx_set_day").to_string(),
                false,
                MenuAct::SetDay,
            );
            push_act(
                &mut entries,
                &mut actions,
                lang.t("wp.ctx_set_night").to_string(),
                false,
                MenuAct::SetNight,
            );
            entries.push(PopoverEntry::Separator);
            push_act(
                &mut entries,
                &mut actions,
                lang.t("wp.ctx_extract_accent").to_string(),
                false,
                MenuAct::ExtractAccent,
            );
            push_act(
                &mut entries,
                &mut actions,
                lang.t("wp.ctx_show_folder").to_string(),
                false,
                MenuAct::ShowFolder,
            );
            if source == WallpaperSource::CustomImport {
                entries.push(PopoverEntry::Separator);
                push_act(
                    &mut entries,
                    &mut actions,
                    lang.t("wp.ctx_remove").to_string(),
                    true,
                    MenuAct::Remove,
                );
            }
            if let Some(chosen) = show_glass_popover_themed_rtl(
                screen_x,
                screen_y,
                PopoverAnchor::AboveDock,
                &theme,
                lang.is_rtl(),
                entries,
            ) {
                if let Some(act) = actions.into_iter().nth(chosen) {
                    match act {
                        MenuAct::SetAll => {
                            SET_ST.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(st) = g.as_mut() {
                                        st.wp.selected_path = path.to_string_lossy().to_string();
                                        st.spawn_wallpaper_apply(path, None);
                                        st.render();
                                    }
                                }
                            });
                        }
                        MenuAct::SetMon(mon_id) => {
                            SET_ST.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(st) = g.as_mut() {
                                        st.wp.selected_path = path.to_string_lossy().to_string();
                                        st.spawn_wallpaper_apply(path, Some(mon_id));
                                        st.render();
                                    }
                                }
                            });
                        }
                        MenuAct::SetDay => {
                            SET_ST.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(st) = g.as_mut() {
                                        st.config.wallpaper.day_wallpaper =
                                            path.to_string_lossy().to_string();
                                        st.on_draft_mutated();
                                        st.render();
                                    }
                                }
                            });
                        }
                        MenuAct::SetNight => {
                            SET_ST.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(st) = g.as_mut() {
                                        st.config.wallpaper.night_wallpaper =
                                            path.to_string_lossy().to_string();
                                        st.on_draft_mutated();
                                        st.render();
                                    }
                                }
                            });
                        }
                        MenuAct::ExtractAccent => {
                            execute_deferred_action(
                                DeferredAction::ExtractWallpaperAccentNow(path),
                                owner_hwnd,
                            );
                        }
                        MenuAct::ShowFolder => {
                            reveal_file_in_explorer(&path);
                        }
                        MenuAct::Remove => {
                            let proceed = if confirm_rm {
                                glass_gfx::show_macos_confirm_dialog(
                                    &glass_gfx::ConfirmDialogOptions {
                                        title: lang.t("wp.ctx_remove"),
                                        message: &path.display().to_string(),
                                        confirm_label: lang.t("wp.ctx_remove"),
                                        cancel_label: lang.t("common.cancel"),
                                        danger: true,
                                        icon: glass_gfx::ConfirmDialogIcon::AppRestart,
                                        rtl: lang.is_rtl(),
                                        theme: &theme,
                                    },
                                )
                            } else {
                                true
                            };
                            if proceed {
                                let res = remove_custom_wallpaper(&path);
                                SET_ST.with(|c| {
                                    if let Ok(mut g) = c.try_borrow_mut() {
                                        if let Some(st) = g.as_mut() {
                                            match res {
                                                Ok(()) => st.refresh_wallpaper_tab(),
                                                Err(e) => st.status_msg = e,
                                            }
                                            st.render();
                                        }
                                    }
                                });
                            }
                        }
                    }
                }
            }
        }
        DeferredAction::ResetSectionConfirm(tab) => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                    ))
                })
            });
            if let Some((theme, lang)) = snap {
                let opts = glass_gfx::ConfirmDialogOptions {
                    title: lang.t("settings.reset_section_confirm"),
                    message: tab.label(lang),
                    confirm_label: lang.t("common.reset_defaults"),
                    cancel_label: lang.t("common.cancel"),
                    danger: true,
                    icon: glass_gfx::ConfirmDialogIcon::AppRestart,
                    rtl: lang.is_rtl(),
                    theme: &theme,
                };
                if glass_gfx::show_macos_confirm_dialog(&opts) {
                    SET_ST.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                reset_section_to_defaults(
                                    &mut st.config,
                                    &mut st.topbar_modules,
                                    tab,
                                );
                                st.on_draft_mutated();
                                st.status_msg = lang.t("settings.section_reset").into();
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        DeferredAction::SendTestNotification => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((s.config.clone(), detect_os_lang(&s.config.general.language)))
                })
            });
            if let Some((cfg, lang)) = snap {
                let item = glass_win_shell::trigger_portable_test_notification(
                    lang.t("notif.test_title"),
                    lang.t("notif.test_body"),
                );
                let handler = TEST_NOTIF_HANDLER.lock().ok().and_then(|g| *g);
                if let Some(cb) = handler {
                    cb(&item, &cfg, lang);
                }
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.status_msg = lang.t("notif.test_btn").to_string();
                            st.render();
                        }
                    }
                });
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
                let def = glass_core::FirstRunPresetSelection {
                    autostart: is_autostart_enabled(),
                    ..glass_core::FirstRunPresetSelection::from_device(&input)
                };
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
                                st.autostart_enabled = chosen.autostart;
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
        DeferredAction::OpenChoices { anchor, items } => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    let lang = detect_os_lang(&s.config.general.language);
                    Some((s.dpi, s.config.theme.clone(), lang.is_rtl()))
                })
            });
            let Some((dpi, theme, rtl)) = snap else {
                return;
            };
            let scale = (dpi / 96.0).max(1.0);
            let mut pt = POINT {
                x: ((anchor.left + anchor.right) * 0.5 * scale).round() as i32,
                y: (anchor.bottom * scale).round() as i32,
            };
            // SAFETY: `pt` is a valid point in the client area of the live settings window.
            if !unsafe { ClientToScreen(owner_hwnd, &mut pt) }.as_bool() {
                glass_core::logging::log_msg(
                    LogLevel::Warn,
                    "settings",
                    "The list has no place on screen",
                );
                return;
            }
            let entries = items
                .iter()
                .enumerate()
                .map(|(id, (label, on, _))| PopoverEntry::Item {
                    id,
                    label: format!("{}  {label}", if *on { "\u{2713}" } else { "   " }),
                    danger: false,
                })
                .collect();
            let picked = show_glass_popover_themed_rtl(
                pt.x,
                pt.y,
                PopoverAnchor::BelowTopBar,
                &theme,
                rtl,
                entries,
            );
            let Some((_, _, action)) = picked.and_then(|i| items.into_iter().nth(i)) else {
                return;
            };
            let next = SET_ST.with(|c| {
                let mut guard = c.try_borrow_mut().ok()?;
                let st = guard.as_mut()?;
                let next = st.dispatch_action(action);
                st.render();
                next
            });
            if let Some(next) = next {
                execute_deferred_action(next, owner_hwnd);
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
            if let Some(dest) = pick_export_zip_path(
                owner_hwnd,
                "GlassShell-diagnostics.zip",
                &dialog_title("priv.export_diag"),
            ) {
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
                let theme_lang = SET_ST.with(|c| {
                    c.try_borrow().ok().and_then(|g| {
                        let s = g.as_ref()?;
                        Some((
                            s.config.theme.clone(),
                            detect_os_lang(&s.config.general.language),
                        ))
                    })
                });
                if res.is_ok() {
                    let path_str = dest.display().to_string();
                    if let Some((theme, lang)) = theme_lang {
                        if sheets::show_diagnostics_summary_sheet(&theme, lang, &path_str) {
                            reveal_file_in_explorer(&dest);
                        }
                    } else {
                        reveal_file_in_explorer(&dest);
                    }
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
            if let Some(dest) = pick_export_zip_path(
                owner_hwnd,
                "GlassShell-manifest.toml",
                &dialog_title("fp.export_manifest"),
            ) {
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
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                    ))
                })
            });
            let Some((theme, lang)) = snap else {
                return;
            };
            if let Some(create_bak) = sheets::show_reset_all_sheet(&theme, lang) {
                let mut live: Option<(AppConfig, ConfigChangeSet)> = None;
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let lang = detect_os_lang(&st.config.general.language);
                            let next = AppConfig::reset_defaults();
                            // Without the copy the user asked for, nothing is reset.
                            let copied = if create_bak {
                                create_auto_backup(&st.config, "pre-reset").map(|_| ())
                            } else {
                                Ok(())
                            };
                            match copied.and_then(|()| next.save_transaction()) {
                                Ok(()) => {
                                    // The edits of Windows settings were never applied.
                                    let prev = st.draft_mgr.discard();
                                    st.restore_snapshot(&prev);
                                    st.config = next;
                                    live = Some(st.sync_committed_from_current());
                                    st.status_msg = lang.t("set.reset_done").into();
                                }
                                Err(e) => {
                                    st.status_msg = format!("{}: {e}", lang.t("set.apply_failed"));
                                }
                            }
                            st.refresh_backups();
                            st.render();
                        }
                    }
                });
                if let Some((applied_cfg, diff)) = live {
                    notify_apply_cb(&applied_cfg, &diff);
                }
            }
        }
        // Windows removes the package. The shell asks before it closes and opens the list of apps.
        DeferredAction::CleanUninstall if glass_win_shell::package::is_packaged() => {
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.uninstall_requested = true;
                        st.closed = true;
                    }
                }
            });
        }
        DeferredAction::CleanUninstall => {
            let snap = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let s = g.as_ref()?;
                    Some((
                        s.config.theme.clone(),
                        detect_os_lang(&s.config.general.language),
                    ))
                })
            });
            let Some((theme, lang)) = snap else {
                return;
            };
            if sheets::show_clean_uninstall_sheet(&theme, lang).is_some() {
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
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "settings") {
                            st.wp.evict_bitmaps();
                            if st.tab == SettingsTab::Wallpaper {
                                st.spawn_wallpaper_decode_worker();
                            }
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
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

                        if let Some(sl) = st.sliders.iter().find(|s| {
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
                            let on_tl = xd >= st.tl_group_rect.left
                                && xd <= st.tl_group_rect.right
                                && yd >= st.tl_group_rect.top
                                && yd <= st.tl_group_rect.bottom;
                            let hit_hdr_ctrl = st.controls.iter().any(|c| {
                                xd >= c.rect.left
                                    && xd <= c.rect.right
                                    && yd >= c.rect.top
                                    && yd <= c.rect.bottom
                            });
                            if !on_tl && !hit_hdr_ctrl {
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
                            let visible_h = (st.h - 12.0 - view_top(st)).max(1.0);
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
                        } else if let Some((from_idx, prev_yd)) = st.dragging_module {
                            st.hover_pos = Some((xd, yd));
                            if (yd - prev_yd).abs() >= 1.0 {
                                st.dragging_module = Some((from_idx, yd));
                                st.render();
                            }
                        } else {
                            st.hover_pos = Some((xd, yd));
                            let next_hover = st.hit_test_hover(xd, yd);
                            // Over a control the glint follows the pointer, so its moves redraw too.
                            let glint_moved = matches!(next_hover, HoverTarget::Control(_))
                                && st.config.theme.chromatic_edge != ChromaticEdgeMode::Off
                                && st.motion_tokens().enabled
                                && st
                                    .surface
                                    .pointer()
                                    .is_none_or(|p| (p.x - xd).abs().max((p.y - yd).abs()) >= 2.0);
                            // The Dock preview magnifies under the pointer; leaving it settles once.
                            let over_dock_preview = |x: f32, y: f32| {
                                st.tab == SettingsTab::Dock
                                    && st.search_query.is_empty()
                                    && x > side_w(st.config.theme.text_scale)
                                    && y > tabs::CONTENT_TOP
                                    && y < view_top(st)
                            };
                            let preview_moved = over_dock_preview(xd, yd)
                                || st
                                    .surface
                                    .pointer()
                                    .is_some_and(|p| over_dock_preview(p.x, p.y));
                            if next_hover != st.hovered_target || glint_moved || preview_moved {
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
                        let had_pointer = st.hover_pos.take().is_some();
                        let had_pressed = st.pressed_pos.take().is_some();
                        if had_pointer && st.tab == SettingsTab::Dock
                            || st.hovered_target != HoverTarget::None
                            || had_pressed
                        {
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
                        if st.dragging_module.take().is_some() || had_pressed {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let ctx_def = SET_ST.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let st = g.as_ref()?;
                    if st.tab != SettingsTab::Wallpaper || !st.search_query.trim().is_empty() {
                        return None;
                    }
                    let xd = x as f32 * 96.0 / st.dpi;
                    let yd = y as f32 * 96.0 / st.dpi;
                    let hits = st.wp.thumb_hit_rects.try_borrow().ok()?;
                    let (_, path, source) = hits.iter().find(|(r, _, _)| {
                        xd >= r.left && xd <= r.right && yd >= r.top && yd <= r.bottom
                    })?;
                    let mut pt = POINT { x, y };
                    let _ = ClientToScreen(hwnd, &mut pt);
                    Some(DeferredAction::WallpaperContextMenu {
                        path: path.clone(),
                        source: *source,
                        screen_x: pt.x,
                        screen_y: pt.y,
                    })
                })
            });
            if let Some(def) = ctx_def {
                execute_deferred_action(def, hwnd);
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let mut files: Vec<std::path::PathBuf> = Vec::new();
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; (len + 1) as usize];
                let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                if copied > 0 {
                    files.push(std::path::PathBuf::from(String::from_utf16_lossy(
                        &buf[..copied as usize],
                    )));
                }
            }
            DragFinish(hdrop);
            if !files.is_empty() {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.tab == SettingsTab::Wallpaper {
                                st.spawn_wallpaper_import(files);
                                st.render();
                            }
                        }
                    }
                });
            }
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
                                let side = side_w(st.config.theme.text_scale);
                                if rtl {
                                    hx >= st.w - side
                                } else {
                                    hx <= side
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
                                if st.usable_width_edit.is_some() {
                                    if ch.is_ascii_digit() {
                                        if let Some(buf) = st.usable_width_edit.as_mut() {
                                            if buf.len() < 5 && !(buf.is_empty() && ch == '0') {
                                                buf.push(ch);
                                            }
                                        }
                                        st.render();
                                    }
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
                    if st.usable_width_edit.is_some() {
                        if vk == VK_RETURN.0 {
                            st.commit_usable_width_edit();
                            st.render();
                        } else if vk == VK_ESCAPE.0 {
                            st.usable_width_edit = None;
                            st.render();
                        } else if vk == VK_BACK.0 {
                            if let Some(buf) = st.usable_width_edit.as_mut() {
                                buf.pop();
                            }
                            st.render();
                        }
                        return;
                    }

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
                            let _ = st.dispatch_action(ControlAction::CancelClose);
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
                                    let snap = st.current_snapshot();
                                    let bottom_pad = if st.draft_mgr.is_dirty(&snap)
                                        || st.draft_mgr.apply_state != ApplyBarState::UpToDate
                                    {
                                        CONTENT_BOTTOM_PAD
                                    } else {
                                        18.0
                                    };
                                    let view_bottom = st.h - bottom_pad;
                                    let side = side_w(st.config.theme.text_scale);
                                    let in_content = if lang.is_rtl() {
                                        r.right < st.w - side
                                    } else {
                                        r.left > side
                                    };
                                    if in_content && st.max_scroll > 0.0 {
                                        if r.bottom > view_bottom - 12.0 {
                                            st.scroll_y = (st.scroll_y
                                                + (r.bottom - (view_bottom - 24.0)))
                                                .clamp(0.0, st.max_scroll);
                                        } else if r.top < view_top(st) + 12.0 {
                                            st.scroll_y = (st.scroll_y
                                                - ((view_top(st) + 24.0) - r.top))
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
                                let (min, max) = sl.kind.effective_range(&st.config);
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
                            let snap = st.current_snapshot();
                            let bottom_pad = if st.draft_mgr.is_dirty(&snap)
                                || st.draft_mgr.apply_state != ApplyBarState::UpToDate
                            {
                                CONTENT_BOTTOM_PAD
                            } else {
                                18.0
                            };
                            let page = (st.h - bottom_pad - view_top(st) - 40.0).max(80.0);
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
            let entry = UPD_CHECK_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some((msg_gen, res)) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if msg_gen != st.session_gen {
                                return;
                            }
                            set_cached_update_check(Some(res.clone()));
                            match &res {
                                UpdateCheckResult::UpdateAvailable(rel) => {
                                    st.latest_release = Some(rel.clone());
                                    if st.motion_tokens().enabled {
                                        st.upd_card_enter_spring.snap(0.0);
                                        st.upd_card_enter_spring.set_target(1.0);
                                    } else {
                                        st.upd_card_enter_spring.snap(1.0);
                                    }
                                }
                                UpdateCheckResult::Skipped(rel) => {
                                    st.latest_release = Some(rel.clone());
                                }
                                UpdateCheckResult::UpToDate { .. }
                                | UpdateCheckResult::Disabled => {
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
            let entry = UPD_PROGRESS_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some((msg_gen, (downloaded, total))) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if msg_gen != st.session_gen {
                                return;
                            }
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
            let entry = UPD_STAGE_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some((msg_gen, res)) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if msg_gen != st.session_gen {
                                return;
                            }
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
            let entry = APPLY_RESULT_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some((msg_gen, res, accent)) = entry {
                let mut live_notify: Option<(AppConfig, ConfigChangeSet)> = None;
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if msg_gen != st.session_gen {
                                return;
                            }
                            let lang = detect_os_lang(&st.config.general.language);
                            if let (Some(rgb), None) = (accent, &res.error) {
                                set_accent(&mut st.config.theme, rgb);
                            }
                            if res.diff.wallpaper {
                                st.wp.fx_cache_bytes = wallpaper_fx_cache_bytes();
                                st.wp.current_os = get_current_windows_wallpaper();
                            }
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
                            if ok && st.draft_mgr.take_close_after_apply() {
                                st.closed = true;
                            } else {
                                st.stay();
                                st.render();
                            }
                        }
                    }
                });
                if let Some((cfg, diff)) = live_notify {
                    notify_apply_cb(&cfg, &diff);
                }
                for change in OUTSIDE_CHANGES.with(|q| q.take()) {
                    apply_outside_change(&*change);
                }
            }
            LRESULT(0)
        }
        WM_APP_BATTERY_REPORT_DONE => {
            let entry = BATTERY_REPORT_MAILBOX
                .lock()
                .ok()
                .and_then(|mut g| g.take());
            if let Some((msg_gen, report)) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if msg_gen != st.session_gen {
                                return;
                            }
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
        WM_APP_WP_THUMB_READY => {
            let batch: Vec<WpThumbDecoded> = WP_THUMB_MAILBOX
                .lock()
                .ok()
                .map(|mut q| std::mem::take(&mut *q))
                .unwrap_or_default();
            if !batch.is_empty() {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.tab != SettingsTab::Wallpaper {
                                return;
                            }
                            let mut dirty = false;
                            for item in batch {
                                st.wp.pending_thumbs.remove(&item.path);
                                if item.tab_gen != st.wp.tab_gen {
                                    continue;
                                }
                                if let Ok(bmp) = st.surface.create_icon_bitmap(
                                    item.width,
                                    item.height,
                                    &item.bgra,
                                ) {
                                    st.wp
                                        .thumb_analysis
                                        .insert(item.path.clone(), item.analysis);
                                    st.wp.thumbs.insert(item.path, bmp);
                                    dirty = true;
                                }
                            }
                            if dirty {
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_WP_HERO_READY => {
            let entry = WP_HERO_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some(item) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.tab != SettingsTab::Wallpaper || item.tab_gen != st.wp.tab_gen {
                                return;
                            }
                            if let Ok(bmp) =
                                st.surface
                                    .create_icon_bitmap(item.width, item.height, &item.bgra)
                            {
                                st.wp
                                    .thumb_analysis
                                    .insert(item.path.clone(), item.analysis);
                                st.wp.hero_bitmap =
                                    Some((item.path, item.dim_pct, item.blur_pct, bmp));
                                st.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_WP_APPLY_DONE => {
            let entry = WP_APPLY_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some(done) = entry {
                let mut live_notify = None;
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if done.session_gen != st.session_gen {
                                return;
                            }
                            st.wp.busy = false;
                            let lang = detect_os_lang(&st.config.general.language);
                            match done.result {
                                Ok(applied) => {
                                    let before = st.draft_mgr.committed.config.clone();
                                    let mut next = before.clone();
                                    applied.choice.record(&mut next.wallpaper);
                                    applied.choice.record(&mut st.config.wallpaper);
                                    if let Some(rgb) = applied.accent {
                                        set_accent(&mut next.theme, rgb);
                                        set_accent(&mut st.config.theme, rgb);
                                    }
                                    st.wp.fx_cache_bytes = wallpaper_fx_cache_bytes();
                                    st.wp.current_os = get_current_windows_wallpaper();
                                    st.status_msg = match next.save() {
                                        Ok(()) => lang.t(done.done_key).into(),
                                        Err(e) => e,
                                    };
                                    let mut diff = before.diff(&next);
                                    diff.wallpaper = true;
                                    st.draft_mgr.committed.config = next.clone();
                                    st.on_draft_mutated();
                                    live_notify = Some((next, diff));
                                }
                                Err(e) => {
                                    st.status_msg = e;
                                }
                            }
                            st.render();
                        }
                    }
                });
                if let Some((cfg, diff)) = live_notify {
                    notify_apply_cb(&cfg, &diff);
                }
            }
            LRESULT(0)
        }
        WM_APP_WP_IMPORT_DONE => {
            let entry = WP_IMPORT_MAILBOX.lock().ok().and_then(|mut g| g.take());
            if let Some(done) = entry {
                SET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if done.session_gen != st.session_gen {
                                return;
                            }
                            st.wp.busy = false;
                            if let Some(last) = done.last_path {
                                st.choose_wallpaper(&last);
                            }
                            if done.imported > 0 {
                                st.refresh_wallpaper_tab();
                                st.status_msg = detect_os_lang(&st.config.general.language)
                                    .t("set.imported_n")
                                    .replace("{n}", &done.imported.to_string());
                            } else if let Some(err) = done.error {
                                st.status_msg = err;
                            }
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
                            let _ = SetWindowPos(
                                hwnd,
                                HWND::default(),
                                r.left,
                                r.top,
                                w_px,
                                h_px,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                            let _ = st.surface.resize(w_px as u32, h_px as u32, new_dpi);
                            st.font_cache.get_mut().1.clear();
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active = (wparam.0 & 0xFFFF) != 0;
            SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.window_focused != active {
                            st.window_focused = active;
                            st.render();
                        }
                    }
                }
            });
            if !active {
                // Posted: the new foreground window is known only after this message.
                if let Err(e) = PostMessageW(hwnd, WM_APP_YIELD_TOPMOST, WPARAM(0), LPARAM(0)) {
                    glass_core::logging::log_msg(
                        glass_core::config::LogLevel::Warn,
                        "settings",
                        &format!("Failed to queue the z-order change: {e}"),
                    );
                }
            } else if glass_gfx::active_modal_hwnd() == hwnd.0 as isize {
                reclaim_topmost(hwnd.0 as isize);
            }
            // Minimizing comes here too.
            glass_win_shell::notify_window_list_changed();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_APP_YIELD_TOPMOST => {
            yield_topmost_to_foreground(hwnd.0 as isize);
            LRESULT(0)
        }
        WM_CLOSE => {
            let asks = SET_ST.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.request_close();
                        if !st.closed {
                            st.render();
                        }
                        return st.draft_mgr.close_confirm_open;
                    }
                }
                false
            });
            // Closed from the Dock while minimized or behind other windows: show the question.
            if asks {
                restore_and_focus_window(hwnd.0 as isize);
            }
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
            glass_win_shell::notify_window_list_changed();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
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
        let wa_w_px = (mon.work_rect.right - mon.work_rect.left).max(800);
        let wa_h_px = (mon.work_rect.bottom - mon.work_rect.top).max(600);
        let work_w_dip = wa_w_px as f32 * 96.0 / dpi;
        let work_h_dip = wa_h_px as f32 * 96.0 / dpi;
        // The wider sidebar of larger text does not take room from the pages.
        let w_full = 680.0 + side_w(initial.theme.text_scale);
        let w_dip = w_full.min((work_w_dip - 48.0).max(740.0));
        let h_dip = 700.0_f32.min((work_h_dip - 48.0).max(520.0));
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

fn set_accent(theme: &mut ThemeConfig, rgb: [u8; 3]) {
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
        || wp.active_wallpaper.is_empty()
    {
        return None;
    }
    let (rgb, _) = extract_accent_from_wallpaper_file(std::path::Path::new(&wp.active_wallpaper))?;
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
