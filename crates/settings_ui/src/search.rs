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
        tab: SettingsTab::FootprintCleanup,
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
        id: "general.win_transparency",
        tab: SettingsTab::General,
        title_key: "req.transparency",
        fallback_title: None,
        desc_key: "req.transparency_desc",
        keywords: "transparency glass blur прозрачность стекло размытие",
    },
    SearchEntry {
        id: "general.win_animations",
        tab: SettingsTab::General,
        title_key: "req.animations",
        fallback_title: None,
        desc_key: "req.animations_desc",
        keywords: "animation motion effects анимации движение эффекты",
    },
    SearchEntry {
        id: "general.requirements",
        tab: SettingsTab::General,
        title_key: "req.title",
        fallback_title: None,
        desc_key: "req.search_desc",
        keywords: "requirements monitor display screen search требования монитор экран поиск",
    },
    SearchEntry {
        id: "general.displays",
        tab: SettingsTab::Displays,
        title_key: "disp.title",
        fallback_title: None,
        desc_key: "disp.one",
        keywords: "display monitor screen split topbar dock монитор экран разделить панель",
    },
    SearchEntry {
        id: "general.watchdog",
        tab: SettingsTab::FootprintCleanup,
        title_key: "set.watchdog_title",
        fallback_title: None,
        desc_key: "set.watchdog_desc",
        keywords: "watchdog recovery taskbar restore наглядач відновлення сторож",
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
        id: "general.win_key_menu",
        tab: SettingsTab::General,
        title_key: "start.win_key",
        fallback_title: None,
        desc_key: "start.win_key_desc",
        keywords: "win key start menu launchpad super windows logo пуск клавиша win меню лаунчпад",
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
        id: "general.layout_assist",
        tab: SettingsTab::General,
        title_key: "set.layout_assist",
        fallback_title: None,
        desc_key: "set.layout_assist_desc",
        keywords: "keyboard layout language switch alt shift ctrl hotkey раскладка язык клавиатура переключение розкладка мова перемикання",
    },
    SearchEntry {
        id: "general.widgets_enabled",
        tab: SettingsTab::General,
        title_key: "set.widgets_enable",
        fallback_title: None,
        desc_key: "set.widgets_enable_desc",
        keywords: "widgets desktop clock calendar weather battery notes photos notifications gallery віджети виджеты",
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
        id: "dock.reveal_width",
        tab: SettingsTab::Dock,
        title_key: "dock_cfg.reveal_width",
        fallback_title: None,
        desc_key: "dock_cfg.reveal_width_desc",
        keywords: "dock reveal edge trigger area zone width center monitor область зона срабатывание появление край центр экран монитор ширина поява",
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
        keywords: "dock visibility always show maximized autohide hide auto автоприховування автоскрытие",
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
        id: "start_menu.show_recent",
        tab: SettingsTab::StartMenu,
        title_key: "set.start_menu_show_recent_title",
        fallback_title: None,
        desc_key: "set.start_menu_show_recent_desc",
        keywords: "start menu recent files recommended inicio recientes recomendado archivos",
    },
    SearchEntry {
        id: "start_menu.always_show_dock",
        tab: SettingsTab::StartMenu,
        title_key: "set.start_menu_dock_open_title",
        fallback_title: None,
        desc_key: "set.start_menu_dock_open_desc",
        keywords: "start menu dock always show visible inicio mostrar siempre visible",
    },
    SearchEntry {
        id: "start_menu.size_locked",
        tab: SettingsTab::StartMenu,
        title_key: "set.start_menu_size_lock_title",
        fallback_title: None,
        desc_key: "set.start_menu_size_lock_desc",
        keywords: "start menu lock size resize width height inicio bloquear tamano pestañas",
    },
    SearchEntry {
        id: "start_menu.monitor",
        tab: SettingsTab::Displays,
        title_key: "set.start_menu_monitor_title",
        fallback_title: None,
        desc_key: "set.start_menu_monitor_desc",
        keywords: "start menu monitor display screen multi-monitor inicio monitor pantalla",
    },
    SearchEntry {
        id: "dock.monitor",
        tab: SettingsTab::Displays,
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
        id: "topbar.cursor_light",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.cursor_light",
        fallback_title: None,
        desc_key: "tb_cfg.cursor_light_desc",
        keywords: "cursor light glow highlight glare mouse блик подсветка курсор відблиск підсвітка мышь",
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
        keywords: "top bar style adaptive glass solid seamless color bar wallpaper адаптивний колір скло",
    },
    SearchEntry {
        id: "topbar.adaptive_preserve_bright_dark",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.adaptive_preserve_bright_dark",
        fallback_title: None,
        desc_key: "tb_cfg.adaptive_preserve_bright_dark_desc",
        keywords: "dark mode vivid bright pink chameleon edge graphite top bar темний режим яскравий хамелеон",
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
        id: "topbar.clock_date_style",
        tab: SettingsTab::TopBar,
        title_key: "clock.date_format",
        fallback_title: None,
        desc_key: "clock.date_format",
        keywords: "clock date format дата формат годинник",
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
        id: "media.lyrics",
        tab: SettingsTab::Music,
        title_key: "media.lyrics",
        fallback_title: None,
        desc_key: "media.lyrics_desc",
        keywords: "lyrics song text karaoke words текст песни тексти караоке слова",
    },
    SearchEntry {
        id: "media.lyrics_words",
        tab: SettingsTab::Music,
        title_key: "media.lyrics_words",
        fallback_title: None,
        desc_key: "media.lyrics_desc",
        keywords: "lyrics word karaoke highlight по словам пословно подсветка текст",
    },
    SearchEntry {
        id: "media.lyrics_offset",
        tab: SettingsTab::Music,
        title_key: "media.lyrics_offset",
        fallback_title: None,
        desc_key: "media.lyrics_desc",
        keywords: "lyrics sync delay offset timing синхронизация задержка сдвиг текст",
    },
    SearchEntry {
        id: "media.player_viz",
        tab: SettingsTab::Music,
        title_key: "media.player_viz",
        fallback_title: None,
        desc_key: "media.player_viz_desc",
        keywords: "audio visualizer sound wave spectrum equalizer active player music эквалайзер аудиовизуализатор визуализатор звуковая волна плеер музыка аудіовізуалізатор еквалайзер хвиля плеєр музика",
    },
    SearchEntry {
        id: "media.viz_topbar",
        tab: SettingsTab::Music,
        title_key: "media.viz_topbar",
        fallback_title: None,
        desc_key: "media.player_viz_desc",
        keywords: "audio visualizer sound wave equalizer music визуализатор эквалайзер музыка візуалізатор еквалайзер top bar верхняя панель верхня панель",
    },
    SearchEntry {
        id: "media.viz_island",
        tab: SettingsTab::Music,
        title_key: "media.viz_island",
        fallback_title: None,
        desc_key: "media.player_viz_desc",
        keywords: "audio visualizer sound wave equalizer music визуализатор эквалайзер музыка візуалізатор еквалайзер glass island dynamic остров острів",
    },
    SearchEntry {
        id: "media.viz_widget",
        tab: SettingsTab::Music,
        title_key: "media.viz_widget",
        fallback_title: None,
        desc_key: "media.player_viz_desc",
        keywords: "audio visualizer sound wave equalizer music визуализатор эквалайзер музыка візуалізатор еквалайзер desktop widget виджет віджет",
    },
    SearchEntry {
        id: "media.viz_banner",
        tab: SettingsTab::Music,
        title_key: "media.viz_banner",
        fallback_title: None,
        desc_key: "media.player_viz_desc",
        keywords: "audio visualizer sound wave equalizer music визуализатор эквалайзер музыка візуалізатор еквалайзер banner notification now playing баннер банер",
    },
    SearchEntry {
        id: "media.standalone_viz",
        tab: SettingsTab::TopBar,
        title_key: "media.standalone_viz",
        fallback_title: None,
        desc_key: "media.standalone_viz_desc",
        keywords: "standalone audio visualizer module sound wave equalizer topbar эквалайзер отдельный модуль визуализатор волна верхняя панель окремий модуль візуалізатор еквалайзер",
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
        id: "topbar.usable_width",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.usable_width",
        fallback_title: None,
        desc_key: "tb_cfg.usable_width_desc",
        keywords:
            "topbar eyefinity surround usable width max width ancho útil ширина",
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
        id: "topbar.weather_fahrenheit",
        tab: SettingsTab::TopBar,
        title_key: "tb_cfg.weather_unit",
        fallback_title: None,
        desc_key: "tb_cfg.weather_title",
        keywords: "fahrenheit celsius temperature unit погода температура фаренгейт цельсий",
    },
    SearchEntry {
        id: "topbar.monitor",
        tab: SettingsTab::Displays,
        title_key: "tb_cfg.monitor",
        fallback_title: None,
        desc_key: "tb_cfg.monitor_desc",
        keywords:
            "topbar monitor display screen all monitors multi-monitor монитор дисплей экран монітор",
    },
    SearchEntry {
        id: "island.enable",
        tab: SettingsTab::Island,
        title_key: "island.enable",
        fallback_title: None,
        desc_key: "island.enable_desc",
        keywords: "glass island dynamic island pill notch media уведомления островок айленд",
    },
    SearchEntry {
        id: "island.mode",
        tab: SettingsTab::Island,
        title_key: "island.mode",
        fallback_title: None,
        desc_key: "island.enable_desc",
        keywords: "glass island standalone top bottom notch островок отдельно снизу сверху режим",
    },
    SearchEntry {
        id: "island.screen",
        tab: SettingsTab::Displays,
        title_key: "island.screen",
        fallback_title: None,
        desc_key: "island.enable_desc",
        keywords: "glass island monitor screen display островок монитор экран",
    },
    SearchEntry {
        id: "island.click_only",
        tab: SettingsTab::Island,
        title_key: "island.click_only",
        fallback_title: None,
        desc_key: "island.click_only_desc",
        keywords: "glass island click hover expand клик наведение развернуть островок",
    },
    SearchEntry {
        id: "island.offset_y",
        tab: SettingsTab::Island,
        title_key: "island.offset_y",
        fallback_title: None,
        desc_key: "island.offset_y_desc",
        keywords: "glass island offset margin vertical edge отступ островок край",
    },
    SearchEntry {
        id: "island.scale",
        tab: SettingsTab::Island,
        title_key: "island.scale",
        fallback_title: None,
        desc_key: "island.scale_desc",
        keywords: "glass island scale size zoom размер масштаб островок",
    },
    SearchEntry {
        id: "island.show_media",
        tab: SettingsTab::Island,
        title_key: "island.show_media",
        fallback_title: None,
        desc_key: "island.enable_desc",
        keywords: "glass island media music player visualizer музыка плеер островок",
    },
    SearchEntry {
        id: "island.show_notifs",
        tab: SettingsTab::Island,
        title_key: "island.show_notifs",
        fallback_title: None,
        desc_key: "island.enable_desc",
        keywords: "glass island notifications toast уведомления островок",
    },
    SearchEntry {
        id: "island.show_layout",
        tab: SettingsTab::Island,
        title_key: "island.show_layout",
        fallback_title: None,
        desc_key: "island.show_layout_desc",
        keywords: "glass island keyboard layout flash раскладка язык островок",
    },
    SearchEntry {
        id: "island.show_timers",
        tab: SettingsTab::Island,
        title_key: "island.show_timers",
        fallback_title: None,
        desc_key: "island.enable_desc",
        keywords: "glass island timer stopwatch таймер секундомер островок",
    },
    SearchEntry {
        id: "island.show_privacy",
        tab: SettingsTab::Island,
        title_key: "island.show_privacy",
        fallback_title: None,
        desc_key: "island.enable_desc",
        keywords: "glass island camera microphone privacy камера микрофон приватность островок",
    },
    SearchEntry {
        id: "island.show_transfers",
        tab: SettingsTab::Island,
        title_key: "island.show_transfers",
        fallback_title: None,
        desc_key: "island.enable_desc",
        keywords: "glass island download copy file transfer progress загрузка копирование прогресс файлы островок",
    },
    SearchEntry {
        id: "island.show_devices",
        tab: SettingsTab::Island,
        title_key: "island.show_devices",
        fallback_title: None,
        desc_key: "island.enable_desc",
        keywords: "glass island bluetooth headphones battery charging power наушники заряд батарея блютуз островок",
    },
    SearchEntry {
        id: "island.show_shelf",
        tab: SettingsTab::Island,
        title_key: "island.show_shelf",
        fallback_title: None,
        desc_key: "island.show_shelf_desc",
        keywords: "glass island shelf drag drop buffer files полка буфер перетаскивание файлы островок",
    },
    SearchEntry {
        id: "media.visualizer_beat_border",
        tab: SettingsTab::Music,
        title_key: "media.visualizer_beat_border",
        fallback_title: None,
        desc_key: "media.visualizer_beat_border_desc",
        keywords: "visualizer beat border glow rim pulse music player обводка ободок бит свечение визуализатор плеер",
    },
    SearchEntry {
        id: "media.beat_glow_island",
        tab: SettingsTab::Music,
        title_key: "media.beat_glow_island",
        fallback_title: None,
        desc_key: "media.visualizer_beat_border_desc",
        keywords: "beat border glow rim pulse music glass island обводка ободок бит свечение островок",
    },
    SearchEntry {
        id: "media.beat_glow_widget",
        tab: SettingsTab::Music,
        title_key: "media.beat_glow_widget",
        fallback_title: None,
        desc_key: "media.visualizer_beat_border_desc",
        keywords: "beat border glow rim pulse music media widget обводка ободок бит свечение виджет",
    },
    SearchEntry {
        id: "media.beat_rim_intensity",
        tab: SettingsTab::Music,
        title_key: "media.beat_rim_intensity",
        fallback_title: None,
        desc_key: "media.visualizer_beat_border_desc",
        keywords: "beat rim intensity subtle medium strong glow свечение интенсивность мягкий средний сильный",
    },
    SearchEntry {
        id: "dock.visualizer_beat_border",
        tab: SettingsTab::Music,
        title_key: "media.beat_glow_dock",
        fallback_title: None,
        desc_key: "dock.visualizer_beat_border_desc",
        keywords: "dock beat border visualizer glow music рамка док ритм подсветка",
    },
    SearchEntry {
        id: "app.viz_palette",
        tab: SettingsTab::Music,
        title_key: "app.viz_palette_title",
        fallback_title: None,
        desc_key: "app.sec_music",
        keywords: "visualizer colors palette album accent цвета визуализатор палитра кольори",
    },
    SearchEntry {
        id: "dock.glint",
        tab: SettingsTab::Dock,
        title_key: "dock.glint_title",
        fallback_title: None,
        desc_key: "dock.glint_desc",
        keywords: "dock glint halo fade highlight cursor edge rim shine brillo destello borde cursor brillo del dock",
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
        keywords: "theme dark light system schedule mode auto расписание розклад тема темна світла системна",
    },
    SearchEntry {
        id: "app.accent_color",
        tab: SettingsTab::Appearance,
        title_key: "app_cfg.accent_color",
        fallback_title: None,
        desc_key: "tab.appearance_desc",
        keywords: "accent color swatch rgb hsl hex custom color editor blue cyan emerald violet rose amber акцент колір цвет",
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
        keywords: "acrylic blur glass backdrop clear balanced tinted preset блюр размытие розмиття акрил",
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
        keywords: "text scale dpi font size scaling масштаб тексту шрифт",
    },
    // Wallpaper Studio
    SearchEntry {
        id: "wp.mode",
        tab: SettingsTab::Wallpaper,
        title_key: "wp.mode",
        fallback_title: None,
        desc_key: "tab.wallpaper_desc",
        keywords: "wallpaper background solid color slideshow обои фон шпалери слайдшоу",
    },
    SearchEntry {
        id: "wp.fit",
        tab: SettingsTab::Wallpaper,
        title_key: "wp.fit",
        fallback_title: None,
        desc_key: "tab.wallpaper_desc",
        keywords: "wallpaper fit fill stretch tile center span положение заполнение обои",
    },
    SearchEntry {
        id: "wp.monitor",
        tab: SettingsTab::Wallpaper,
        title_key: "wp.monitor",
        fallback_title: None,
        desc_key: "wp.monitor_desc",
        keywords: "wallpaper monitor display multi-monitor монитор обои дисплей",
    },
    SearchEntry {
        id: "wp.dim_pct",
        tab: SettingsTab::Wallpaper,
        title_key: "wp.dim_pct",
        fallback_title: None,
        desc_key: "wp.dim_pct_desc",
        keywords: "wallpaper dim vignette dark readability затемнение виньетка обои",
    },
    SearchEntry {
        id: "wp.blur_pct",
        tab: SettingsTab::Wallpaper,
        title_key: "wp.blur_pct",
        fallback_title: None,
        desc_key: "wp.blur_pct_desc",
        keywords: "wallpaper blur focus gaussian размытие блюр обои",
    },
    SearchEntry {
        id: "wp.auto_accent",
        tab: SettingsTab::Appearance,
        title_key: "wp.auto_accent",
        fallback_title: None,
        desc_key: "wp.auto_accent_desc",
        keywords: "wallpaper extract accent color match day night акцент цвет обои",
    },
    SearchEntry {
        id: "wp.slideshow_interval",
        tab: SettingsTab::Wallpaper,
        title_key: "wp.slideshow_interval",
        fallback_title: None,
        desc_key: "wp.sec_slideshow",
        keywords: "slideshow interval minutes timer слайдшоу обои таймер",
    },
    SearchEntry {
        id: "wp.slideshow_shuffle",
        tab: SettingsTab::Wallpaper,
        title_key: "wp.slideshow_shuffle",
        fallback_title: None,
        desc_key: "wp.slideshow_shuffle_desc",
        keywords: "slideshow shuffle random слайдшоу перемешать обои",
    },
    SearchEntry {
        id: "wp.slideshow_pause_on_battery",
        tab: SettingsTab::Wallpaper,
        title_key: "wp.slideshow_battery",
        fallback_title: None,
        desc_key: "wp.slideshow_battery_desc",
        keywords: "slideshow battery saver pause слайдшоу батарея",
    },
    SearchEntry {
        id: "wp.clear_fx_cache",
        tab: SettingsTab::Wallpaper,
        title_key: "wp.clear_fx_cache",
        fallback_title: None,
        desc_key: "wp.clear_fx_cache_desc",
        keywords: "wallpaper cache clear fx thumbnails кеш обои очистить",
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
    SearchEntry {
        id: "anim.cursor_blur",
        tab: SettingsTab::Animations,
        title_key: "anim.cursor_blur",
        fallback_title: None,
        desc_key: "anim.cursor_blur_desc",
        keywords: "cursor pointer mouse motion blur trail afterimage курсор миша мышь розмиття размытие шлейф",
    },
    SearchEntry {
        id: "anim.cursor_blur_length",
        tab: SettingsTab::Animations,
        title_key: "anim.cursor_blur_length",
        fallback_title: None,
        desc_key: "anim.cursor_blur_desc",
        keywords: "cursor pointer mouse motion blur trail afterimage курсор миша мышь розмиття размытие шлейф length довжина",
    },
    SearchEntry {
        id: "anim.cursor_blur_strength",
        tab: SettingsTab::Animations,
        title_key: "anim.cursor_blur_strength",
        fallback_title: None,
        desc_key: "anim.cursor_blur_desc",
        keywords: "cursor pointer mouse motion blur trail afterimage курсор миша мышь розмиття размытие шлейф opacity прозорість",
    },
    SearchEntry {
        id: "anim.cursor_blur_min_speed",
        tab: SettingsTab::Animations,
        title_key: "anim.cursor_blur_min_speed",
        fallback_title: None,
        desc_key: "anim.cursor_blur_min_speed_desc",
        keywords: "cursor pointer mouse motion blur trail afterimage курсор миша мышь розмиття размытие шлейф speed швидкість",
    },
    SearchEntry {
        id: "anim.cursor_blur_fullscreen",
        tab: SettingsTab::Animations,
        title_key: "anim.cursor_blur_fullscreen",
        fallback_title: None,
        desc_key: "anim.cursor_blur_fullscreen_desc",
        keywords: "cursor pointer mouse motion blur trail fullscreen game курсор миша мышь розмиття размытие гра игра повний екран",
    },
    // Performance
    SearchEntry {
        id: "perf.gpu",
        tab: SettingsTab::Performance,
        title_key: "perf.gpu_title",
        fallback_title: None,
        desc_key: "perf.gpu_desc",
        keywords: "gpu hardware acceleration direct3d warp прискорення",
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
        tab: SettingsTab::TopBar,
        title_key: "bat.show_topbar",
        fallback_title: None,
        desc_key: "bat.show_topbar_desc",
        keywords: "battery topbar icon",
    },
    SearchEntry {
        id: "bat.display_mode",
        tab: SettingsTab::TopBar,
        title_key: "bat.display_mode",
        fallback_title: None,
        desc_key: "bat.display_mode_desc",
        keywords: "battery percentage icon style відсоток иконка",
    },
    SearchEntry {
        id: "bat.colorize",
        tab: SettingsTab::TopBar,
        title_key: "bat.colorize",
        fallback_title: None,
        desc_key: "bat.colorize_desc",
        keywords: "battery colorize icon",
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
        keywords: "powertools keep awake awake prevent sleep screen не спати не спать",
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
        id: "pt.alt_tab",
        tab: SettingsTab::PowerTools,
        title_key: "pt_cfg.alt_tab_title",
        fallback_title: None,
        desc_key: "pt_cfg.alt_tab_desc",
        keywords: "powertools alt tab switcher desktop live preview grid переключатель окон перемикач вікон",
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
        id: "notif.ear_pause",
        tab: SettingsTab::Music,
        title_key: "notif.ear_pause",
        fallback_title: None,
        desc_key: "notif.ear_pause_desc",
        keywords: "airpods beats earbud pause bluetooth наушник пауза",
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
        tab: SettingsTab::FootprintCleanup,
        title_key: "priv.log_level",
        fallback_title: None,
        desc_key: "tab.notifications_desc",
        keywords: "privacy log level warn info debug off логи приватність",
    },
    SearchEntry {
        id: "priv.diag_mode",
        tab: SettingsTab::FootprintCleanup,
        title_key: "priv.diag_mode",
        fallback_title: None,
        desc_key: "priv.diag_mode_desc",
        keywords: "diagnostics mode debug діагностика",
    },
    SearchEntry {
        id: "priv.export_diag",
        tab: SettingsTab::FootprintCleanup,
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
    SearchEntry {
        id: "upd.support",
        tab: SettingsTab::UpdatesAbout,
        title_key: "upd.support",
        fallback_title: None,
        desc_key: "upd.support_desc",
        keywords: "donate support sponsor monobank jar донат поддержать підтримати банка",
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
    fn search_index_covers_all_tabs_with_unique_ids() {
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

        let ru_viz = search_settings("визуализатор", UiLang::Ru);
        assert!(ru_viz.iter().any(|m| m.entry.id == "media.player_viz"));
        assert!(ru_viz.iter().any(|m| m.entry.id == "media.standalone_viz"));

        let ru_eq_alias = search_settings("эквалайзер", UiLang::Ru);
        assert!(ru_eq_alias.iter().any(|m| m.entry.id == "media.player_viz"));
        assert!(ru_eq_alias
            .iter()
            .any(|m| m.entry.id == "media.standalone_viz"));
    }

    #[test]
    fn ctrl_f_en_ru_hotkey_aliases_resolve_correctly() {
        let rgb = search_settings("rgb", UiLang::En);
        assert!(rgb.iter().any(|m| m.entry.id == "app.accent_color"));

        let dpi = search_settings("dpi", UiLang::En);
        assert!(dpi.iter().any(|m| m.entry.id == "app.text_scale"));

        let ru_blur = search_settings("блюр", UiLang::Ru);
        assert!(ru_blur.iter().any(|m| m.entry.id == "app.blur"));

        let alt_space = search_settings("alt+space", UiLang::En);
        assert!(alt_space.iter().any(|m| m.entry.id == "general.spotlight"));

        let keep_awake = search_settings("keep awake", UiLang::En);
        assert!(keep_awake.iter().any(|m| m.entry.id == "pt.awake"));

        let ru_wp = search_settings("обои", UiLang::Ru);
        assert!(ru_wp.iter().any(|m| m.entry.tab == SettingsTab::Wallpaper));

        let ru_ss = search_settings("слайдшоу", UiLang::Ru);
        assert!(ru_ss.iter().any(|m| m.entry.id == "wp.slideshow_interval"));

        let en_wp = search_settings("wallpaper", UiLang::En);
        assert!(en_wp.iter().any(|m| m.entry.tab == SettingsTab::Wallpaper));

        let dn = search_settings("day night", UiLang::En);
        assert!(dn.iter().any(|m| m.entry.tab == SettingsTab::Wallpaper));
    }

    #[test]
    fn every_search_entry_id_matches_real_control_in_tabs_and_valid_i18n_keys() {
        let tabs_src = concat!(
            include_str!("tabs.rs"),
            include_str!("tabs/appearance_page.rs"),
            include_str!("tabs/backup_page.rs"),
            include_str!("tabs/minis.rs"),
            include_str!("tabs/previews.rs"),
            include_str!("tabs/shell_pages.rs"),
            include_str!("tabs/spaces_page.rs"),
            include_str!("tabs/system_pages.rs"),
            include_str!("tabs/updates_page.rs"),
            include_str!("tabs/wallpaper_page.rs"),
        );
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
