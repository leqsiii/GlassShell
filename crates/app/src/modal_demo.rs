//! Debug builds only: `glass_shell --modal-demo all` puts every dialog on screen at once, each in
//! its own process, so their layouts can be compared. Drag by the top strip, or anywhere with the
//! right button. Nothing a dialog returns is applied.

use glass_core::{
    AppConfig, NotificationBannerPosition, WeatherConfig, WidgetInstance, WidgetKind, WidgetSize,
};
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, EnumThreadWindows, GetCursorPos, GetMessageW, GetWindowRect,
    IsWindowVisible, KillTimer, SetTimer, SetWindowPos, SetWindowsHookExW, SystemParametersInfoW,
    TranslateMessage, MSG, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WH_GETMESSAGE, WM_CLOSE, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NULL, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

const NAMES: &[&str] = &[
    "first-run",
    "whats-new",
    "legacy-import",
    "about",
    "restore-backup",
    "reset-all",
    "uninstall",
    "diagnostics",
    "confirm",
    "color-editor",
    "widget-settings",
    "timer",
    "note-editor",
    "update-offer",
    "widget-gallery",
];
const COLUMNS: usize = 5;

thread_local! {
    static SLOT: Cell<usize> = const { Cell::new(0) };
    /// Window being dragged and where the pointer was last.
    static DRAG: RefCell<Option<(isize, POINT)>> = const { RefCell::new(None) };
}

unsafe extern "system" fn drag_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_GETMESSAGE `lparam` points at the message being retrieved.
        let msg = unsafe { &mut *(lparam.0 as *mut MSG) };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drag_message(msg)));
    }
    // SAFETY: forwarding the hook chain unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn drag_message(msg: &mut MSG) {
    let mut cursor = POINT::default();
    // SAFETY: plain queries and moves of this thread's own windows.
    unsafe {
        let _ = GetCursorPos(&mut cursor);
        let dragging = DRAG.with(|d| *d.borrow());
        match msg.message {
            // Popups post this to themselves on a click outside, which here is every click on a
            // neighbour. Their own buttons and Esc still close them.
            WM_CLOSE => msg.message = WM_NULL,
            WM_RBUTTONDOWN | WM_LBUTTONDOWN => {
                let mut r = RECT::default();
                if GetWindowRect(msg.hwnd, &mut r).is_err() {
                    return;
                }
                let scale = GetDpiForWindow(msg.hwnd).max(96) as f32 / 96.0;
                // The strip must not reach the Cancel and Done buttons in the corners.
                let corner = (130.0 * scale) as i32;
                // Where the click landed, not where the pointer is by now.
                let x = i32::from((msg.lParam.0 & 0xFFFF) as i16);
                let y = i32::from(((msg.lParam.0 >> 16) & 0xFFFF) as i16);
                let strip = y >= 0
                    && y < (40.0 * scale) as i32
                    && x > corner
                    && r.right - r.left - x > corner;
                if msg.message == WM_RBUTTONDOWN || strip {
                    DRAG.with(|d| *d.borrow_mut() = Some((msg.hwnd.0 as isize, cursor)));
                    SetCapture(msg.hwnd);
                    msg.message = WM_NULL;
                }
            }
            WM_MOUSEMOVE => {
                if let Some((raw, last)) = dragging {
                    let hwnd = HWND(raw as *mut _);
                    let mut r = RECT::default();
                    if GetWindowRect(hwnd, &mut r).is_ok() {
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            r.left + cursor.x - last.x,
                            r.top + cursor.y - last.y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                    DRAG.with(|d| *d.borrow_mut() = Some((raw, cursor)));
                    msg.message = WM_NULL;
                }
            }
            WM_RBUTTONUP | WM_LBUTTONUP if dragging.is_some() => {
                DRAG.with(|d| *d.borrow_mut() = None);
                let _ = ReleaseCapture();
                msg.message = WM_NULL;
            }
            _ => {}
        }
    }
}

/// Moves each visible window of this process into its cell of a grid over the work area.
unsafe extern "system" fn place(hwnd: HWND, _: LPARAM) -> BOOL {
    // SAFETY: called by `EnumThreadWindows` with a live window of this thread.
    unsafe {
        if IsWindowVisible(hwnd).as_bool() {
            let mut work = RECT::default();
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(std::ptr::from_mut(&mut work).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
            let slot = SLOT.get();
            let rows = NAMES.len().div_ceil(COLUMNS) as i32;
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            let x = work.left + (work.right - work.left) / COLUMNS as i32 * (slot % COLUMNS) as i32;
            let y = work.top + (work.bottom - work.top) / rows * (slot / COLUMNS) as i32;
            let _ = SetWindowPos(
                hwnd,
                None,
                x.min(work.right - (r.right - r.left)),
                y.min(work.bottom - (r.bottom - r.top)).max(work.top),
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    true.into()
}

unsafe extern "system" fn place_timer(_: HWND, _: u32, id: usize, _: u32) {
    // SAFETY: a one-shot thread timer, killed on its first tick.
    unsafe {
        let _ = KillTimer(None, id);
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(place), LPARAM(0));
    }
}

/// `all` starts one process per dialog; a dialog name shows just that one.
pub fn run(name: &str) {
    let Some(slot) = NAMES.iter().position(|n| *n == name) else {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let data = std::env::temp_dir().join("gs-modal-demo");
        for n in NAMES {
            if let Err(e) = std::process::Command::new(&exe)
                .args(["--modal-demo", n, "--data-dir"])
                .arg(&data)
                .spawn()
            {
                eprintln!("modal demo {n}: {e}");
            }
        }
        return;
    };
    SLOT.set(slot);
    // SAFETY: hook and timer are bound to this thread and die with the process.
    unsafe {
        if SetWindowsHookExW(WH_GETMESSAGE, Some(drag_hook), None, GetCurrentThreadId()).is_err() {
            eprintln!("modal demo: dragging is unavailable");
        }
        SetTimer(None, 0, 700, Some(place_timer));
    }
    show(name);
}

fn show(name: &str) {
    let mut config = AppConfig::default();
    let _ = config
        .theme
        .sync_system_dark_mode(glass_win_shell::is_windows_dark_theme_enabled());
    let theme = &config.theme;
    let lang = glass_win_shell::detect_os_lang(&config.general.language);
    match name {
        "first-run" => {
            let input = glass_win_shell::detect_device_preset_input();
            let sel = glass_core::FirstRunPresetSelection::from_device(&input);
            let _ = glass_settings_ui::show_first_run_setup(theme, lang, &input, &sel);
        }
        "whats-new" => {
            let _ = glass_settings_ui::show_whats_new_modal(theme, lang);
        }
        "legacy-import" => {
            let _ = glass_settings_ui::show_legacy_migration_sheet(3_400_000, lang, theme);
        }
        "about" => glass_settings_ui::show_about_window_themed(theme, lang),
        "restore-backup" => {
            let _ = glass_settings_ui::sheets::show_restore_backup_sheet(
                theme,
                lang,
                "GlassShell-backup-2026-12-22.zip",
                glass_core::meta::APP_VERSION,
                248_000,
                glass_core::backup::BackupCategory::All,
            );
        }
        "reset-all" => {
            let _ = glass_settings_ui::sheets::show_reset_all_sheet(theme, lang);
        }
        "uninstall" => {
            let _ = glass_settings_ui::sheets::show_clean_uninstall_sheet(theme, lang);
        }
        "diagnostics" => {
            let _ = glass_settings_ui::sheets::show_diagnostics_summary_sheet(
                theme,
                lang,
                r"C:\Users\User\Desktop\GlassShell-diagnostics.zip",
            );
        }
        "confirm" => {
            let _ = glass_gfx::show_macos_confirm_dialog(&glass_gfx::ConfirmDialogOptions {
                title: lang.t("common.delete"),
                message: "Space 2",
                confirm_label: lang.t("common.delete"),
                cancel_label: lang.t("common.cancel"),
                danger: true,
                icon: glass_gfx::ConfirmDialogIcon::AppQuit,
                rtl: lang.is_rtl(),
                theme,
            });
        }
        "color-editor" => {
            let _ = glass_gfx::show_color_editor_popover(glass_gfx::ColorEditorOptions {
                initial_rgb: [10, 132, 255],
                recent: &[[255, 69, 58], [48, 209, 88]],
                theme,
                lang,
                anchor_screen_px: None,
                title: "Accent color",
                cancel_label: lang.t("common.cancel"),
                apply_label: lang.t("common.apply"),
            });
        }
        "widget-settings" => {
            let inst = WidgetInstance::new(
                0,
                WidgetKind::Weather,
                WidgetSize::MediumHorizontal,
                0.0,
                0.0,
            );
            let _ = glass_widgets::settings_modal::show_widget_settings_modal(
                &inst,
                &WeatherConfig {
                    city_name: "Kyiv".into(),
                    latitude: 50.45,
                    longitude: 30.52,
                    has_coords: true,
                    saved_cities: [("Kyiv", 50.45, 30.52), ("Lviv", 49.84, 24.03)]
                        .map(|(name, latitude, longitude)| glass_core::SavedWeatherCity {
                            name: name.into(),
                            latitude,
                            longitude,
                            subtitle: String::new(),
                            name_lang: String::new(),
                        })
                        .into(),
                    ..Default::default()
                },
                lang,
                theme,
            );
        }
        "timer" => {
            let _ = glass_widgets::timer_input::show_custom_timer_dialog(300, lang, theme);
        }
        "widget-gallery" => {
            let _ = glass_widgets::show_widget_gallery(&config.widgets, lang, theme);
        }
        "note-editor" => {
            let _ = glass_widgets::note_editor::show_note_editor(
                [
                    (
                        "Note",
                        "GlassShell 1.1.4\n• Drag to the desktop\n• Dock trigger zone",
                    ),
                    ("Shopping", "- [ ] Milk\n- [ ] Coffee"),
                    ("", "Call the service centre on Friday"),
                ]
                .map(|(title, text)| glass_core::WidgetNote {
                    title: title.into(),
                    text: text.into(),
                })
                .into(),
                0,
                lang,
                theme,
            );
        }
        "update-offer" => update_offer(&config, lang),
        _ => {}
    }
}

/// The toast is not modal, so it needs a message loop of its own.
fn update_offer(config: &AppConfig, lang: glass_core::UiLang) {
    let title = format!("GlassShell v1.2.0 - {}", lang.t("upd.available"));
    glass_powertools::notif_banner::show_action_offer_banner(
        glass_powertools::notif_banner::ActionOfferRequest {
            title: &title,
            subtitle: lang.t("upd.offer_note"),
            action_label: lang.t("upd.update_now"),
            later_label: lang.t("upd.later"),
            timeout_ms: 30 * 60 * 1000,
            position: NotificationBannerPosition::TopRight,
            theme: &config.theme,
            rtl: lang.is_rtl(),
            lang,
            on_action: Box::new(|| {}),
            on_dismiss: None,
        },
    );
    let mut msg = MSG::default();
    // SAFETY: ordinary message loop of this thread; ends with the process.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
