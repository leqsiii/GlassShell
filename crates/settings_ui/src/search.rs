//! Fast, zero-delay indexed search across all 13 Settings Center categories and options.

use crate::model::SettingsTab;
use glass_core::UiLang;
use std::cmp::Reverse;

#[derive(Debug, Clone, Copy)]
pub struct SearchEntry {
    pub id: &'static str,
    pub tab: SettingsTab,
    pub title_key: &'static str,
    pub fallback_title: Option<&'static str>,
    pub desc_key: &'static str,
    pub keywords: &'static str,
}

#[derive(Debug, Clone)]
pub struct SearchMatch {
    pub entry: &'static SearchEntry,
    pub title: String,
    pub desc: String,
    pub tab_label: &'static str,
    pub score: u32,
}

pub const SEARCH_INDEX: &[SearchEntry] = &[
    // General
    SearchEntry {
        id: "general.language",
        tab: SettingsTab::General,
        title_key: "common.language",
        fallback_title: None,
        desc_key: "set.language_desc",
        keywords: "language locale lang localization мова язык 言語 語言 언어 عربي",
    },
    SearchEntry {
        id: "general.portable",
        tab: SettingsTab::General,
        title_key: "set.portable_mode_title",
        fallback_title: None,
        desc_key: "set.storage_mode",
        keywords: "portable data dir folder storage папка даних портативний",
    },
    SearchEntry {
        id: "general.autostart",
        tab: SettingsTab::General,
        title_key: "common.autostart",
        fallback_title: None,
        desc_key: "set.autostart_desc",
        keywords: "autostart startup login boot windows hkcu автозапуск запуск",
    },
    SearchEntry {
        id: "general.watchdog",
        tab: SettingsTab::General,
        title_key: "set.watchdog_title",
        fallback_title: None,
        desc_key: "set.watchdog_desc",
        keywords: "watchdog recovery taskbar restore наглядач відновлення",
    },
    SearchEntry {
        id: "general.spotlight",
        tab: SettingsTab::General,
        title_key: "set.spotlight_title",
        fallback_title: None,
        desc_key: "set.spotlight_desc",
        keywords: "spotlight search alt+space calculator launcher пошук",
    },
    SearchEntry {
        id: "general.launchpad",
        tab: SettingsTab::General,
        title_key: "set.launchpad_title",
        fallback_title: None,
        desc_key: "set.launchpad_desc",
        keywords: "launchpad apps grid drawer програми лаунчпад",
    },
    SearchEntry {
        id: "general.confirm_destructive",
        tab: SettingsTab::General,
        title_key: "set.confirm_destructive",
        fallback_title: None,
        desc_key: "set.confirm_destructive_desc",
        keywords: "confirm dialog warning reset uninstall підтвердження",
    },
    SearchEntry {
        id: "general.widgets_enabled",
        tab: SettingsTab::General,
        title_key: "set.widgets_enable",
        fallback_title: None,
        desc_key: "set.widgets_enable_desc",
        keywords: "widgets desktop clock calendar weather battery notes photos notifications віджети виджеты",
    },
    SearchEntry {
        id: "general.widgets_locked",
        tab: SettingsTab::General,
        title_key: "widgets.lock_positions",
        fallback_title: None,
        desc_key: "set.widgets_lock_desc",
        keywords: "widgets lock pin position drag віджети виджеты",
    },
    SearchEntry {
        id: "general.widgets_hide_fs",
        tab: SettingsTab::General,
        title_key: "widgets.hide_fullscreen",
        fallback_title: None,
        desc_key: "set.widgets_hide_fs_desc",
        keywords: "widgets fullscreen game hide віджети виджеты",
    },
    SearchEntry {
        id: "general.reset_defaults",
        tab: SettingsTab::General,
        title_key: "common.reset_defaults",
        fallback_title: None,
        desc_key: "tab.general_desc",
        keywords: "reset defaults restore factory скинути стандартні",
    },
    // Dock
    SearchEntry {
        id: "dock.icon_size",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.icon_size",
        fallback_title: None,
        desc_key: "dock_cfg.icon_size_desc",
        keywords: "dock icon size px pixels док розмір іконок",
    },
    SearchEntry {
        id: "dock.max_icon_size",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.magnification",
        fallback_title: None,
        desc_key: "dock_cfg.magnification_desc",
        keywords: "dock magnification zoom hover збільшення лупа",
    },
    SearchEntry {
        id: "dock.mag_range",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.mag_radius",
        fallback_title: None,
        desc_key: "dock_cfg.mag_radius_desc",
        keywords: "dock wave radius range хвиля радіус",
    },
    SearchEntry {
        id: "dock.spacing",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.spacing",
        fallback_title: None,
        desc_key: "dock_cfg.spacing_desc",
        keywords: "dock icon spacing gap відступ інтервал",
    },
    SearchEntry {
        id: "dock.slide_speed",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.slide_speed",
        fallback_title: None,
        desc_key: "dock_cfg.slide_speed_desc",
        keywords: "dock slide speed animation швидкість анімація",
    },
    SearchEntry {
        id: "dock.auto_hide_delay",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.hide_delay",
        fallback_title: None,
        desc_key: "dock_cfg.hide_delay_desc",
        keywords: "dock autohide delay ms затримка приховування",
    },
    SearchEntry {
        id: "dock.reveal_delay",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.reveal_delay",
        fallback_title: None,
        desc_key: "dock_cfg.reveal_delay_desc",
        keywords: "dock reveal edge delay поява край екрана",
    },
    SearchEntry {
        id: "dock.enable",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.enable",
        fallback_title: None,
        desc_key: "dock_cfg.enable_desc",
        keywords: "dock enable disable hide turn off remove show док отключить выключить скрыть вимкнути",
    },
    SearchEntry {
        id: "dock.auto_hide",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.auto_hide",
        fallback_title: None,
        desc_key: "dock_cfg.auto_hide_desc",
        keywords: "dock autohide hide auto автоприховування",
    },
    SearchEntry {
        id: "dock.auto_hide_max",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.hide_maximized",
        fallback_title: None,
        desc_key: "dock_cfg.hide_maximized_desc",
        keywords: "dock maximized window overlap розгорнуте вікно",
    },
    SearchEntry {
        id: "dock.always_desktop",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.show_desktop",
        fallback_title: None,
        desc_key: "dock_cfg.show_desktop_desc",
        keywords: "dock desktop wallpaper робочий стіл",
    },
    SearchEntry {
        id: "dock.reserve_work_area",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.reserve_work_area",
        fallback_title: None,
        desc_key: "dock_cfg.reserve_work_area_desc",
        keywords: "dock reserve space work area bottom maximized резервувати місце область",
    },
    SearchEntry {
        id: "dock.hide_taskbar",
        tab: SettingsTab::Dock,
        title_key: "dock.hide_taskbar",
        fallback_title: None,
        desc_key: "dock_cfg.hide_win_taskbar_desc",
        keywords: "windows taskbar shell_traywnd hide панель завдань",
    },
    SearchEntry {
        id: "dock.auto_hide_fs",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.hide_fullscreen",
        fallback_title: None,
        desc_key: "dock_cfg.hide_fullscreen_desc",
        keywords: "fullscreen game video повноекранний",
    },
    SearchEntry {
        id: "dock.start_btn",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.start_btn",
        fallback_title: None,
        desc_key: "dock_cfg.start_btn_desc",
        keywords: "start menu windows button пуск кнопка",
    },
    SearchEntry {
        id: "dock.launchpad_btn",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.launchpad_btn",
        fallback_title: None,
        desc_key: "dock_cfg.launchpad_btn_desc",
        keywords: "launchpad apps drawer button лаунчпад программы програми",
    },
    SearchEntry {
        id: "dock.search_btn",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.search_btn",
        fallback_title: None,
        desc_key: "dock_cfg.search_btn_desc",
        keywords: "dock search spotlight button поиск пошук лупа",
    },
    SearchEntry {
        id: "dock.monitor",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.monitor",
        fallback_title: None,
        desc_key: "dock_cfg.monitor_desc",
        keywords: "dock monitor display screen multi-monitor монитор дисплей экран монітор екран",
    },
    SearchEntry {
        id: "dock.cal_minimized",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.cal_minimized",
        fallback_title: None,
        desc_key: "dock_cfg.cal_minimized_desc",
        keywords: "calendar minimized windows trash згорнуті вікна календар",
    },
    // Previews
    SearchEntry {
        id: "prev.enabled",
        tab: SettingsTab::Previews,
        title_key: "prev.dwm_title",
        fallback_title: None,
        desc_key: "prev.dwm_desc",
        keywords: "preview dwm live thumbnails прев'ю мініатюри",
    },
    SearchEntry {
        id: "prev.compact",
        tab: SettingsTab::Previews,
        title_key: "prev.compact",
        fallback_title: None,
        desc_key: "prev.compact_desc",
        keywords: "preview compact mode компактний",
    },
    SearchEntry {
        id: "prev.media",
        tab: SettingsTab::Previews,
        title_key: "prev.media_controls",
        fallback_title: None,
        desc_key: "prev.media_controls_desc",
        keywords: "preview media playback controls плеєр",
    },
    SearchEntry {
        id: "prev.hover_delay",
        tab: SettingsTab::Previews,
        title_key: "prev.hover_delay",
        fallback_title: None,
        desc_key: "prev.hover_delay_desc",
        keywords: "preview show delay hover затримка",
    },
    SearchEntry {
        id: "prev.card_width",
        tab: SettingsTab::Previews,
        title_key: "prev.card_width",
        fallback_title: None,
        desc_key: "prev.card_width_desc",
        keywords: "preview card width size ширина",
    },
    SearchEntry {
        id: "prev.max_cards",
        tab: SettingsTab::Previews,
        title_key: "prev.max_cards",
        fallback_title: None,
        desc_key: "prev.max_cards_desc",
        keywords: "preview max cards visible кількість",
    },
    SearchEntry {
        id: "prev.hide_delay",
        tab: SettingsTab::Previews,
        title_key: "prev.hide_delay",
        fallback_title: None,
        desc_key: "prev.hide_delay_desc",
        keywords: "preview hide delay ms",
    },
    // TopBar
    SearchEntry {
        id: "topbar.modules",
        tab: SettingsTab::TopBar,
        title_key: "topbar.modules_title",
        fallback_title: None,
        desc_key: "tab.topbar_desc",
        keywords: "topbar modules reorder wifi bluetooth mic tray clock volume модулі панель",
    },
    SearchEntry {
        id: "topbar.enable",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.enable",
        fallback_title: None,
        desc_key: "tb_cfg.enable_desc",
        keywords: "topbar enable disable hide turn off show верхня панель отключить выключить вимкнути",
    },
    SearchEntry {
        id: "topbar.corner_strip",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.corner_strip",
        fallback_title: None,
        desc_key: "tb_cfg.corner_strip_desc",
        keywords: "desktop strip corner показати робочий стіл",
    },
    SearchEntry {
        id: "topbar.adaptive_color",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.adaptive_color",
        fallback_title: None,
        desc_key: "tb_cfg.adaptive_color_desc",
        keywords: "adaptive color bar wallpaper адаптивний колір",
    },
    SearchEntry {
        id: "topbar.adaptive_solid",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.adaptive_solid",
        fallback_title: None,
        desc_key: "tb_cfg.adaptive_solid_desc",
        keywords: "adaptive solid glass скло",
    },
    SearchEntry {
        id: "topbar.reserve_workarea",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.reserve_workarea",
        fallback_title: None,
        desc_key: "tb_cfg.reserve_workarea_desc",
        keywords: "appbar reserve work area maximize резервувати область",
    },
    SearchEntry {
        id: "topbar.clock_centered",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.center_clock",
        fallback_title: None,
        desc_key: "tb_cfg.center_clock_desc",
        keywords: "clock center notch годинник центр",
    },
    SearchEntry {
        id: "topbar.clock_24h",
        tab: SettingsTab::TopBar,
        title_key: "clock.24h",
        fallback_title: None,
        desc_key: "clock.24h_desc",
        keywords: "clock 24h 12h time am pm формат часу",
    },
    SearchEntry {
        id: "topbar.clock_seconds",
        tab: SettingsTab::TopBar,
        title_key: "clock.seconds",
        fallback_title: None,
        desc_key: "clock.seconds_desc",
        keywords: "clock seconds секунди",
    },
    SearchEntry {
        id: "topbar.clock_date",
        tab: SettingsTab::TopBar,
        title_key: "clock.show_date",
        fallback_title: None,
        desc_key: "clock.show_date_desc",
        keywords: "clock date weekday дата день",
    },
    SearchEntry {
        id: "topbar.global_menu",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.global_menu",
        fallback_title: None,
        desc_key: "tb_cfg.global_menu_desc",
        keywords: "global menu file edit view меню",
    },
    SearchEntry {
        id: "topbar.height",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.height",
        fallback_title: None,
        desc_key: "tb_cfg.height_desc",
        keywords: "topbar height px висота",
    },
    SearchEntry {
        id: "topbar.weather_enabled",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.weather_title",
        fallback_title: None,
        desc_key: "tb_cfg.weather_desc_unset",
        keywords: "weather forecast city temperature open-meteo погода город місто температура",
    },
    SearchEntry {
        id: "topbar.monitor",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.monitor",
        fallback_title: None,
        desc_key: "tb_cfg.monitor_desc",
        keywords:
            "topbar monitor display screen all monitors multi-monitor монитор дисплей экран монітор",
    },
    SearchEntry {
        id: "island.enable",
        tab: SettingsTab::TopBar,
        title_key: "island.enable",
        fallback_title: None,
        desc_key: "island.enable_desc",
        keywords: "glass island dynamic island pill notch media уведомления островок айленд",
    },
    SearchEntry {
        id: "spaces.title",
        tab: SettingsTab::Spaces,
        title_key: "spaces.title",
        fallback_title: None,
        desc_key: "spaces.save_current",
        keywords: "spaces grid layout windows workspace сетка окна пространства",
    },
    SearchEntry {
        id: "spaces.drag_snap",
        tab: SettingsTab::Spaces,
        title_key: "spaces.drag_snap",
        fallback_title: None,
        desc_key: "spaces.drag_snap_desc",
        keywords: "spaces grid snap window drag shift zones layout снаппинг перетаскивание",
    },
    // Appearance
    SearchEntry {
        id: "app.theme_mode",
        tab: SettingsTab::Appearance,
        title_key: "app_cfg.theme_mode",
        fallback_title: None,
        desc_key: "tab.appearance_desc",
        keywords: "theme dark light system mode тема темна світла системна",
    },
    SearchEntry {
        id: "app.accent_color",
        tab: SettingsTab::Appearance,
        title_key: "app_cfg.accent_color",
        fallback_title: None,
        desc_key: "tab.appearance_desc",
        keywords: "accent color swatch blue cyan emerald violet rose amber акцент колір",
    },
    SearchEntry {
        id: "app.density",
        tab: SettingsTab::Appearance,
        title_key: "app_cfg.density",
        fallback_title: None,
        desc_key: "tab.appearance_desc",
        keywords: "density compact comfortable spacious щільність",
    },
    SearchEntry {
        id: "app.blur",
        tab: SettingsTab::Appearance,
        title_key: "app_cfg.blur",
        fallback_title: None,
        desc_key: "app_cfg.blur_desc",
        keywords: "acrylic blur glass backdrop розмиття акрил",
    },
    SearchEntry {
        id: "app.opacity",
        tab: SettingsTab::Appearance,
        title_key: "app_cfg.opacity",
        fallback_title: None,
        desc_key: "app_cfg.opacity_desc",
        keywords: "glass opacity transparency прозорість скло",
    },
    SearchEntry {
        id: "app.corner_preset",
        tab: SettingsTab::Appearance,
        title_key: "app_cfg.corner_preset",
        fallback_title: None,
        desc_key: "app_cfg.radius_scale_desc",
        keywords: "corner style preset macos sharp liquid rounded скругления углы стиль",
    },
    SearchEntry {
        id: "app.radius_scale",
        tab: SettingsTab::Appearance,
        title_key: "app_cfg.radius_scale",
        fallback_title: None,
        desc_key: "app_cfg.radius_scale_desc",
        keywords: "roundness ecosystem corner radius scale скругление экосистема радиус",
    },
    SearchEntry {
        id: "app.dock_sync_radius",
        tab: SettingsTab::Appearance,
        title_key: "app_cfg.dock_sync_radius",
        fallback_title: None,
        desc_key: "app_cfg.dock_sync_radius_desc",
        keywords: "sync dock corner radius синхронизация углы док",
    },
    SearchEntry {
        id: "app.corner_radius",
        tab: SettingsTab::Appearance,
        title_key: "app_cfg.corner_radius",
        fallback_title: None,
        desc_key: "app_cfg.corner_radius_desc",
        keywords: "corner radius dock pill радіус кути",
    },
    SearchEntry {
        id: "app.text_scale",
        tab: SettingsTab::Appearance,
        title_key: "app_cfg.text_scale",
        fallback_title: None,
        desc_key: "app_cfg.text_scale_desc",
        keywords: "text scale font size масштаб тексту шрифт",
    },
    // Animations
    SearchEntry {
        id: "anim.enabled",
        tab: SettingsTab::Animations,
        title_key: "anim.enable",
        fallback_title: None,
        desc_key: "anim.enable_desc",
        keywords: "animations spring motion анімації рух",
    },
    SearchEntry {
        id: "anim.reduced_motion",
        tab: SettingsTab::Animations,
        title_key: "anim.reduced_motion",
        fallback_title: None,
        desc_key: "anim.reduced_motion_desc",
        keywords: "reduced motion accessibility зменшений рух",
    },
    SearchEntry {
        id: "anim.respect_os",
        tab: SettingsTab::Animations,
        title_key: "anim.respect_os",
        fallback_title: None,
        desc_key: "anim.respect_os_desc",
        keywords: "os reduced motion windows",
    },
    SearchEntry {
        id: "anim.haptics",
        tab: SettingsTab::Animations,
        title_key: "anim.haptics",
        fallback_title: None,
        desc_key: "anim.haptics_desc",
        keywords: "haptics touchpad vibration tactile detent тачпад вибрация віддача",
    },
    SearchEntry {
        id: "anim.speed",
        tab: SettingsTab::Animations,
        title_key: "anim.speed",
        fallback_title: None,
        desc_key: "anim.speed_desc",
        keywords: "animation speed intensity швидкість",
    },
    // Performance
    SearchEntry {
        id: "perf.profile",
        tab: SettingsTab::Performance,
        title_key: "perf.profile",
        fallback_title: None,
        desc_key: "tab.performance_desc",
        keywords: "performance profile low balanced high ram cpu gpu продуктивність",
    },
    SearchEntry {
        id: "perf.gpu",
        tab: SettingsTab::Performance,
        title_key: "perf.gpu_title",
        fallback_title: None,
        desc_key: "perf.gpu_desc",
        keywords: "gpu hardware acceleration direct3d warp прискорення",
    },
    SearchEntry {
        id: "perf.pause_hidden",
        tab: SettingsTab::Performance,
        title_key: "perf.pause_hidden",
        fallback_title: None,
        desc_key: "perf.pause_hidden_desc",
        keywords: "pause hidden rendering memory економія",
    },
    SearchEntry {
        id: "perf.cache_limit",
        tab: SettingsTab::Performance,
        title_key: "perf.cache_limit",
        fallback_title: None,
        desc_key: "perf.cache_limit_desc",
        keywords: "cache limit mb ram кеш пам'ять",
    },
    // Battery
    SearchEntry {
        id: "bat.power_mode",
        tab: SettingsTab::Battery,
        title_key: "set.sec_power_mode",
        fallback_title: None,
        desc_key: "bat.select_mode_desc",
        keywords: "battery power mode saver balanced performance батарея живлення",
    },
    SearchEntry {
        id: "bat.screen_off",
        tab: SettingsTab::Battery,
        title_key: "bat.screen_off",
        fallback_title: None,
        desc_key: "bat.screen_off_desc",
        keywords: "screen timeout off display dc екран",
    },
    SearchEntry {
        id: "bat.sleep",
        tab: SettingsTab::Battery,
        title_key: "bat.sleep",
        fallback_title: None,
        desc_key: "bat.sleep_desc",
        keywords: "sleep timeout dc сон",
    },
    SearchEntry {
        id: "bat.saver_threshold",
        tab: SettingsTab::Battery,
        title_key: "bat.saver_threshold",
        fallback_title: None,
        desc_key: "bat.saver_threshold_desc",
        keywords: "battery saver threshold економія заряду",
    },
    SearchEntry {
        id: "bat.low_alert",
        tab: SettingsTab::Battery,
        title_key: "bat.low_alert",
        fallback_title: None,
        desc_key: "bat.low_alert_desc",
        keywords: "low battery alert notification низький заряд",
    },
    SearchEntry {
        id: "bat.show_topbar",
        tab: SettingsTab::Battery,
        title_key: "bat.show_topbar",
        fallback_title: None,
        desc_key: "bat.show_topbar_desc",
        keywords: "battery topbar icon",
    },
    SearchEntry {
        id: "bat.display_mode",
        tab: SettingsTab::Battery,
        title_key: "bat.display_mode",
        fallback_title: None,
        desc_key: "bat.display_mode_desc",
        keywords: "battery percentage icon style відсоток иконка",
    },
    SearchEntry {
        id: "bat.colorize",
        tab: SettingsTab::Battery,
        title_key: "bat.colorize",
        fallback_title: None,
        desc_key: "bat.colorize_desc",
        keywords: "battery colorize icon",
    },
    SearchEntry {
        id: "bat.reduce_blur",
        tab: SettingsTab::Battery,
        title_key: "bat.reduce_blur",
        fallback_title: None,
        desc_key: "bat.reduce_blur_desc",
        keywords: "battery saver reduce blur effects",
    },
    // PowerTools
    SearchEntry {
        id: "pt.always_on_top",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.aot_title",
        fallback_title: None,
        desc_key: "pt_cfg.aot_desc",
        keywords: "powertools always on top win+ctrl+t поверх вікон",
    },
    SearchEntry {
        id: "pt.awake",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.awake_title",
        fallback_title: None,
        desc_key: "pt_cfg.awake_desc",
        keywords: "powertools awake keep screen не спати",
    },
    SearchEntry {
        id: "pt.color_picker",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.color_picker_title",
        fallback_title: None,
        desc_key: "pt_cfg.color_picker_desc",
        keywords: "powertools color picker hex піпетка",
    },
    SearchEntry {
        id: "pt.window_hopper",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.hopper_title",
        fallback_title: None,
        desc_key: "pt_cfg.hopper_desc",
        keywords: "powertools window hopper alt+` перемикач",
    },
    SearchEntry {
        id: "pt.plain_paste",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.plain_paste_title",
        fallback_title: None,
        desc_key: "pt_cfg.plain_paste_desc",
        keywords: "powertools plain text paste clipboard буфер",
    },
    SearchEntry {
        id: "pt.light_switch",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.light_switch_title",
        fallback_title: None,
        desc_key: "pt_cfg.light_switch_desc",
        keywords: "powertools light switch schedule auto dark тема",
    },
    SearchEntry {
        id: "pt.screen_ruler",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.ruler_title",
        fallback_title: None,
        desc_key: "pt_cfg.ruler_desc",
        keywords: "powertools screen ruler measure лінійка",
    },
    SearchEntry {
        id: "pt.fancy_zones",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.fancy_zones_title",
        fallback_title: None,
        desc_key: "pt_cfg.fancy_zones_desc",
        keywords: "powertools window snap zones зони",
    },
    SearchEntry {
        id: "pt.power_display",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.ddc_title",
        fallback_title: None,
        desc_key: "pt_cfg.ddc_desc",
        keywords: "powertools ddc brightness monitor яскравість",
    },
    SearchEntry {
        id: "pt.grab_move",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.alt_drag_title",
        fallback_title: None,
        desc_key: "pt_cfg.alt_drag_desc",
        keywords: "powertools grab move alt drag переміщення",
    },
    SearchEntry {
        id: "pt.clipboard_history",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.clipboard_history_title",
        fallback_title: None,
        desc_key: "pt_cfg.clipboard_history_desc",
        keywords: "powertools clipboard history dpapi encrypted cb spotlight буфер обмен історія",
    },
    SearchEntry {
        id: "pt.quick_look",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.quick_look_title",
        fallback_title: None,
        desc_key: "pt_cfg.quick_look_desc",
        keywords: "powertools quick look space preview ocr image text предпросмотр перегляд",
    },
    SearchEntry {
        id: "pt.center_window",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.center_window_title",
        fallback_title: None,
        desc_key: "pt_cfg.center_window_desc",
        keywords: "powertools center window auto center align middle screen центр окна центрувати вікно",
    },
    SearchEntry {
        id: "pt.clear_clipboard",
        tab: SettingsTab::PowerTools,
        title_key: "spot.cmd_clear_clipboard",
        fallback_title: None,
        desc_key: "pt_cfg.clear_clipboard_desc",
        keywords: "clear delete wipe clipboard history data clips очистить удалить буфер очистити",
    },
    // Notifications & Privacy
    SearchEntry {
        id: "notif.enabled",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "notif.enable",
        fallback_title: None,
        desc_key: "notif.enable_desc",
        keywords: "notifications toast alerts сповіщення",
    },
    SearchEntry {
        id: "notif.updates",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "notif.updates",
        fallback_title: None,
        desc_key: "notif.updates_desc",
        keywords: "notifications updates оновлення",
    },
    SearchEntry {
        id: "notif.media",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "notif.media",
        fallback_title: None,
        desc_key: "notif.media_desc",
        keywords: "notifications media track toast трек",
    },
    SearchEntry {
        id: "notif.battery",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "notif.battery",
        fallback_title: None,
        desc_key: "notif.battery_desc",
        keywords: "notifications battery low",
    },
    SearchEntry {
        id: "notif.sounds",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "notif.sounds",
        fallback_title: None,
        desc_key: "notif.sounds_desc",
        keywords: "notifications sounds audio звуки",
    },
    SearchEntry {
        id: "notif.bridge_enable",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "notif.bridge_enable",
        fallback_title: None,
        desc_key: "notif.bridge_desc",
        keywords: "windows notifications bridge intercept toast уведомления перехват",
    },
    SearchEntry {
        id: "notif.bridge_banners",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "notif.bridge_banners",
        fallback_title: None,
        desc_key: "notif.bridge_banners_desc",
        keywords: "glass banner toast notifications баннеры уведомления",
    },
    SearchEntry {
        id: "notif.banner_pos",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "notif.banner_pos",
        fallback_title: None,
        desc_key: "notif.bridge_banners_desc",
        keywords: "banner position top right bottom center позиция банера",
    },
    SearchEntry {
        id: "priv.log_level",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "priv.log_level",
        fallback_title: None,
        desc_key: "tab.notifications_desc",
        keywords: "privacy log level warn info debug off логи приватність",
    },
    SearchEntry {
        id: "priv.diag_mode",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "priv.diag_mode",
        fallback_title: None,
        desc_key: "priv.diag_mode_desc",
        keywords: "diagnostics mode debug діагностика",
    },
    SearchEntry {
        id: "priv.export_diag",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "priv.export_diag",
        fallback_title: None,
        desc_key: "tab.notifications_desc",
        keywords: "export diagnostics zip redacted діагностика",
    },
    SearchEntry {
        id: "layout.flash_enable",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "layout.flash_enable",
        fallback_title: None,
        desc_key: "layout.flash_desc",
        keywords: "keyboard layout indicator en ru uk language switch раскладка клавиатуры мова",
    },
    SearchEntry {
        id: "layout.always_on_top",
        tab: SettingsTab::NotificationsPrivacy,
        title_key: "layout.always_on_top",
        fallback_title: None,
        desc_key: "layout.always_on_top_desc",
        keywords: "keyboard layout fullscreen games launchpad click through поверх игр полноэкранных раскладка",
    },
    SearchEntry {
        id: "general.desktop_context_menu",
        tab: SettingsTab::General,
        title_key: "set.desktop_ctx_title",
        fallback_title: None,
        desc_key: "set.desktop_ctx_desc",
        keywords: "desktop right click context menu shell settings пкм рабочий стол контекстное меню",
    },
    SearchEntry {
        id: "win_tb.auto_hide",
        tab: SettingsTab::Dock,
        title_key: "win_tb.auto_hide",
        fallback_title: None,
        desc_key: "win_tb.auto_hide_desc",
        keywords: "windows taskbar auto hide native автоскрытие панель задач виндовс",
    },
    SearchEntry {
        id: "win_tb.search",
        tab: SettingsTab::Dock,
        title_key: "win_tb.search",
        fallback_title: None,
        desc_key: "win_tb.auto_hide_desc",
        keywords: "windows taskbar search box icon hidden поиск панель задач",
    },
    SearchEntry {
        id: "win_tb.task_view",
        tab: SettingsTab::Dock,
        title_key: "win_tb.task_view",
        fallback_title: None,
        desc_key: "win_tb.task_view_desc",
        keywords: "windows taskbar task view switcher обзор задач",
    },
    SearchEntry {
        id: "win_tb.badges",
        tab: SettingsTab::Dock,
        title_key: "win_tb.badges",
        fallback_title: None,
        desc_key: "win_tb.badges_desc",
        keywords: "windows taskbar badges unread уведомления значки",
    },
    SearchEntry {
        id: "win_tb.alignment",
        tab: SettingsTab::Dock,
        title_key: "win_tb.alignment",
        fallback_title: None,
        desc_key: "win_tb.auto_hide_desc",
        keywords: "windows 11 taskbar alignment left center выравнивание слева центр",
    },
    SearchEntry {
        id: "win_tb.widgets",
        tab: SettingsTab::Dock,
        title_key: "win_tb.widgets",
        fallback_title: None,
        desc_key: "win_tb.widgets_desc",
        keywords: "windows 11 taskbar widgets button виджеты",
    },
    SearchEntry {
        id: "win_tb.small_icons",
        tab: SettingsTab::Dock,
        title_key: "win_tb.small_icons",
        fallback_title: None,
        desc_key: "win_tb.small_icons_desc",
        keywords: "windows 10 taskbar small compact icons мелкие иконки",
    },
    // Backup & Restore
    SearchEntry {
        id: "bak.export_import",
        tab: SettingsTab::BackupRestore,
        title_key: "backup.export_zip",
        fallback_title: None,
        desc_key: "tab.backup_desc",
        keywords: "backup restore export import zip бекап резервна копія",
    },
    SearchEntry {
        id: "bak.auto_update",
        tab: SettingsTab::BackupRestore,
        title_key: "bak.auto_before_update",
        fallback_title: None,
        desc_key: "bak.auto_before_update_desc",
        keywords: "backup automatic before update",
    },
    SearchEntry {
        id: "bak.retention",
        tab: SettingsTab::BackupRestore,
        title_key: "bak.retention",
        fallback_title: None,
        desc_key: "bak.retention_desc",
        keywords: "backup retention max count зберігання",
    },
    SearchEntry {
        id: "bak.create_now",
        tab: SettingsTab::BackupRestore,
        title_key: "bak.create_now",
        fallback_title: None,
        desc_key: "tab.backup_desc",
        keywords: "backup quick create snapshot створити",
    },
    // System Footprint & Cleanup
    SearchEntry {
        id: "fp.cleanup",
        tab: SettingsTab::FootprintCleanup,
        title_key: "fp.safe_cleanup",
        fallback_title: None,
        desc_key: "tab.footprint_desc",
        keywords: "footprint cleanup cache logs updates manifest слід очищення",
    },
    SearchEntry {
        id: "fp.uninstall",
        tab: SettingsTab::FootprintCleanup,
        title_key: "cleanup.uninstall_btn",
        fallback_title: None,
        desc_key: "tab.footprint_desc",
        keywords: "clean uninstall remove registry видалення",
    },
    // Updates & About
    SearchEntry {
        id: "upd.channel",
        tab: SettingsTab::UpdatesAbout,
        title_key: "upd.channel",
        fallback_title: None,
        desc_key: "tab.updates_desc",
        keywords: "updates channel stable beta оновлення канал",
    },
    SearchEntry {
        id: "upd.auto_checks",
        tab: SettingsTab::UpdatesAbout,
        title_key: "upd.auto_checks",
        fallback_title: None,
        desc_key: "upd.auto_checks_desc",
        keywords: "updates auto check github",
    },
    SearchEntry {
        id: "upd.check_now",
        tab: SettingsTab::UpdatesAbout,
        title_key: "updates.check_now",
        fallback_title: None,
        desc_key: "tab.updates_desc",
        keywords: "updates check download install about version changelog release notes версія",
    },
    SearchEntry {
        id: "upd.report_bug",
        tab: SettingsTab::UpdatesAbout,
        title_key: "upd.report_bug",
        fallback_title: None,
        desc_key: "upd.community_desc",
        keywords: "bug report issue github diagnostics zip баг ошибка помилка диагностика",
    },
    SearchEntry {
        id: "upd.feedback",
        tab: SettingsTab::UpdatesAbout,
        title_key: "upd.request_feature",
        fallback_title: None,
        desc_key: "upd.community_desc",
        keywords:
            "feature request discussions github idea feedback фича идея обсуждения пропозиція",
    },
];

/// Performs fast multi-token indexed search across localized titles, descriptions, category names, and keywords.
pub fn search_settings(query: &str, lang: UiLang) -> Vec<SearchMatch> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let tokens: Vec<String> = trimmed
        .split_whitespace()
        .map(|s| s.to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }

    let mut results: Vec<(usize, SearchMatch)> = Vec::new();
    for (idx, entry) in SEARCH_INDEX.iter().enumerate() {
        let title = entry
            .fallback_title
            .unwrap_or_else(|| lang.t(entry.title_key))
            .to_string();
        let desc = lang.t(entry.desc_key).to_string();
        let tab_label = entry.tab.label(lang);

        let title_l = title.to_lowercase();
        let desc_l = desc.to_lowercase();
        let tab_l = tab_label.to_lowercase();
        let kw_l = entry.keywords.to_lowercase();

        let mut total_score = 0u32;
        let mut all_matched = true;
        for tok in &tokens {
            let mut tok_score = 0u32;
            if title_l == *tok {
                tok_score += 120;
            } else if title_l.starts_with(tok) {
                tok_score += 90;
            } else if title_l.contains(tok) {
                tok_score += 65;
            }
            if tab_l.contains(tok) {
                tok_score += 35;
            }
            if desc_l.contains(tok) {
                tok_score += 25;
            }
            if kw_l.contains(tok) {
                tok_score += 20;
            }
            if tok_score == 0 {
                all_matched = false;
                break;
            }
            total_score += tok_score;
        }

        if all_matched {
            results.push((
                idx,
                SearchMatch {
                    entry,
                    title,
                    desc,
                    tab_label,
                    score: total_score,
                },
            ));
        }
    }

    results.sort_by_key(|(idx, m)| (Reverse(m.score), *idx));
    results.into_iter().map(|(_, m)| m).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn search_index_covers_all_13_tabs_with_unique_ids() {
        let mut tabs_seen = Vec::new();
        let mut ids_seen = HashSet::new();
        for entry in SEARCH_INDEX {
            assert!(
                ids_seen.insert(entry.id),
                "duplicate search id: {}",
                entry.id
            );
            if !tabs_seen.contains(&entry.tab) {
                tabs_seen.push(entry.tab);
            }
        }
        for &tab in SettingsTab::ALL {
            assert!(
                tabs_seen.contains(&tab),
                "tab missing from search index: {tab:?}"
            );
        }
    }

    #[test]
    fn search_ranks_title_matches_first_and_works_multilingually() {
        assert!(search_settings("", UiLang::En).is_empty());
        assert!(search_settings("   ", UiLang::En).is_empty());
        assert!(search_settings("zzzz_nonexistent_xyz", UiLang::En).is_empty());

        let en = search_settings("accent", UiLang::En);
        assert!(!en.is_empty());
        assert_eq!(en[0].entry.id, "app.accent_color");

        let uk = search_settings("батаре", UiLang::Uk);
        assert!(uk.iter().any(|m| m.entry.tab == SettingsTab::Battery));

        let de = search_settings("Akzent", UiLang::De);
        assert!(de.iter().any(|m| m.entry.id == "app.accent_color"));

        let ja = search_settings("アニメーション", UiLang::Ja);
        assert!(ja.iter().any(|m| m.entry.tab == SettingsTab::Animations));

        let ar = search_settings("البطارية", UiLang::Ar);
        assert!(ar.iter().any(|m| m.entry.tab == SettingsTab::Battery));
    }

    #[test]
    fn every_search_entry_id_matches_real_control_in_tabs_and_valid_i18n_keys() {
        let tabs_src = include_str!("tabs.rs");
        let search_src = include_str!("search.rs");
        let broken_key = concat!("wifi.", "open_network");
        assert!(
            !tabs_src.contains(broken_key),
            "tabs.rs must not reference {broken_key}"
        );
        assert!(
            !search_src.contains(broken_key),
            "search.rs must not reference {broken_key}"
        );

        for entry in SEARCH_INDEX {
            let quoted_id = format!("\"{}\"", entry.id);
            assert!(
                tabs_src.contains(&quoted_id),
                "SearchEntry id {} has no matching control in tabs.rs",
                entry.id
            );
            assert!(
                entry.fallback_title.is_none(),
                "SearchEntry {} should use a localized title_key without hardcoded fallback_title",
                entry.id
            );
            assert_ne!(
                UiLang::En.t(entry.title_key),
                entry.title_key,
                "SearchEntry {} has missing title_key {}",
                entry.id,
                entry.title_key
            );
            assert_ne!(
                UiLang::En.t(entry.desc_key),
                entry.desc_key,
                "SearchEntry {} has missing desc_key {}",
                entry.id,
                entry.desc_key
            );
        }
    }
}
