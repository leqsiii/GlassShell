pub mod adaptive_profiles;
pub mod airpods;
pub mod appbar;
pub mod apps_index;
pub mod audio_mixer;
pub mod audio_viz;
pub mod bluetooth;
pub mod clipboard;
pub mod com_guard;
pub mod deferred;
pub mod dongle_mouse;
pub mod drag_out;
pub mod ear_pause;
pub mod file_drop;
pub mod file_search;
pub mod file_transfers;
pub mod gamepad;
pub mod gaming_experience;
pub mod global_menu;
pub mod haptics;
pub mod hardware_events;
pub mod icons;
pub mod keyboard_layout;
mod lyrics;
pub mod media_session;
pub mod microphone;
mod net_guard;
pub mod notification_bridge;
mod notification_listener;
pub mod ocr;
pub mod package;
pub mod providers;
pub mod recent_docs;
pub mod requirements;
pub mod shortcut;
pub mod spaces_win;
pub mod spec_report;
pub mod state_watch;
pub mod system_info;
pub mod system_ops;
pub mod taskbar;
pub mod tray_reader;
pub mod updater_win;
pub mod user_profile;
pub mod wallpaper;
pub mod watchdog;
pub mod weather;
pub mod wic_decode;
pub mod window_capture;
pub mod window_control;
pub mod windows_tracker;
pub mod wpn_sqlite;

pub use adaptive_profiles::{
    app_chrome_profile_count, lookup_app_chrome_profile, lookup_profile_by_aumid_or_name,
    AppChromeProfile, AppProfileCategory, ChromeSamplingStrategy, APP_CHROME_PROFILES,
    DEFAULT_APP_CHROME_PROFILE,
};
pub use airpods::{
    fresh_pods_battery, is_proximity_model, pods_battery, pods_worn, set_pods_wanted,
    stop_pods_watch, watch_pods,
};
pub use appbar::{
    capture_all_original_monitor_work_areas, compute_expected_monitor_work_area,
    enumerate_monitors, is_applying_managed_work_area, main_topbar_monitor,
    restore_all_monitor_work_areas, sync_managed_monitor_work_areas, topbar_split_monitors,
    unregister_all_appbars, BottomAppBarGuard, MonitorDescriptor, MonitorWorkAreaSnapshot,
    TopAppBarGuard,
};
pub use apps_index::{
    fuzzy_app_score, get_cached_installed_apps, get_cached_installed_apps_with_rev,
    is_apps_scan_in_progress, is_installed_apps_cache_fresh, lookup_cached_exe_display_name,
    lookup_shortcut_by_aumid, lookup_shortcut_by_exe, lookup_shortcut_by_squirrel_exe,
    prewarm_installed_apps_async, request_apps_scan_notify, resolve_app_aumid_for_exe,
    scan_installed_apps, scan_installed_apps_bg, InstalledApp, ShortcutIdentity,
};
pub use audio_mixer::{
    find_audio_session_for_media_source, get_pid_audio_output_device,
    is_per_app_audio_routing_supported, list_app_audio_sessions, list_spatial_audio_options,
    pack_audio_policy_device_id, preferred_audio_policy_iids_for_build, pretty_app_audio_name,
    reset_app_audio_output_device, resolve_media_source_audio, resolve_media_source_audio_binding,
    set_app_audio_mute, set_app_audio_output_device, set_app_audio_volume,
    set_default_audio_input_device, set_default_audio_output_device, set_pid_audio_output_device,
    set_spatial_audio_format, step_app_audio_volume, unpack_audio_policy_device_id,
    AppAudioSession, AudioRoutingError, MediaAudioBinding, SpatialAudioOption,
};
pub use audio_viz::{
    audio_viz_beat_pulse, audio_viz_frame, audio_viz_frame_due, audio_viz_hibernate_if_unused,
    audio_viz_is_quiet, audio_viz_levels, audio_viz_set_active, audio_viz_set_client,
    audio_viz_set_game_silence, audio_viz_shutdown, audio_viz_snapshot_id, audio_viz_spectrum,
    expand_spectrum_bars, global_viz_phase, sample_viz_bars, AudioVizFrame, MASTER_VIZ_BARS,
    VIZ_CLIENT_BANNER, VIZ_CLIENT_DOCK, VIZ_CLIENT_FLYOUT, VIZ_CLIENT_ISLAND, VIZ_CLIENT_TOPBAR,
    VIZ_CLIENT_WIDGET,
};
pub use bluetooth::{
    classify_bt_cod, classify_bt_device_name, connected_pods_product_ids, format_bt_mac_hex,
    get_cached_bt_devices, has_connected_bt_device_cached, list_bluetooth_devices,
    list_bluetooth_devices_cancelable, refresh_cached_pods, request_bluetooth_device_connect,
    BtConnectionState, BtDeviceInfo, BtDeviceType,
};
pub use clipboard::{
    clear_clipboard_history, decode_dib_thumbnail_bgra, dpapi_protect, dpapi_unprotect,
    is_clipboard_history_enabled, is_clipboard_paused, is_owned_clipboard_file,
    is_valid_clip_image_id, load_clipboard_image_thumbnail_bgra, restore_clipboard_entry,
    search_clipboard_history, set_clipboard_history_enabled, set_clipboard_paused_until_unix,
    should_skip_clipboard_for_privacy, validate_dib_dimensions, validate_image_dimensions,
    validate_png_dimensions, zeroize_bytes, ClipboardEntry, ClipboardEntryKind,
    ClipboardHistoryStore, ZeroizingBytes, CAN_INCLUDE_HISTORY_FORMAT, EXCLUDE_CLIPBOARD_FORMAT,
    MAX_CLIP_IMAGES, MAX_CLIP_IMAGE_BYTES, MAX_CLIP_IMAGE_PIXELS, MAX_CLIP_PINNED_ENTRIES,
    MAX_CLIP_PINNED_IMAGE_BYTES, MAX_CLIP_TEXT_BYTES, MAX_CLIP_TEXT_CHARS,
    MAX_CLIP_UNPINNED_ENTRIES,
};
pub use com_guard::{classify_coinit_hr, ensure_process_mta_alive, ComApartmentGuard};
pub use dongle_mouse::{dongle_mice, refresh_dongle_mice, DongleMouse};
pub use drag_out::{build_dropfiles_buffer, copy_files_to_clipboard_hdrop, start_native_file_drag};
pub use ear_pause::{on_worn_change, shutdown_ear_pause, stop_ear_pause};
pub use file_transfers::{
    classify_partial_download_name, current_native_transfer, format_transfer_bytes,
    format_transfer_speed, open_native_transfer, parse_explorer_progress_percent,
    FileTransferMonitor, NativeTransferInfo, NativeTransferKind, TransferCallback,
};
pub use gamepad::{gamepads, refresh_gamepads, without_listed, Gamepad, PadLevel};
pub use gaming_experience::{
    gaming_fse_active, gaming_fse_supported, register_gaming_fse_watcher, GamingFseWatcher,
};
pub use global_menu::{GlobalMenuItem, GlobalMenuService};
pub use haptics::{
    crossed_slider_detent, has_haptic_touchpad, is_haptics_enabled, set_haptics_enabled,
    should_fire_haptic, trigger_haptic, HapticCue, MIN_HAPTIC_INTERVAL,
};
pub use hardware_events::{
    note_local_brightness_change, note_local_volume_change, should_suppress_local_brightness,
    take_latest_hardware_volume, AudioRebindTracker, HardwareAudioMonitor,
    GLASSSHELL_AUDIO_EVENT_CTX,
};
pub use icons::{
    downscale_premul_bgra, extract_icon_for_app, extract_icon_from_hicon, extract_icon_from_hwnd,
    extract_icon_from_path, extract_recycle_bin_icon,
};
pub use lyrics::{lyrics_for, LyricsState};
pub use media_session::{
    classify_live_stream_and_duration, control_media_session, control_media_session_async,
    control_media_session_async_notify, control_media_session_with_result,
    find_media_app_by_exe_stem, find_media_app_by_source, focus_media_source_window,
    format_media_duration, is_dedicated_media_player_stem, is_supported_media_exe_stem,
    media_memory_limits, media_source_count, pick_next_media_source,
    poke_active_media_session_monitor, query_all_media_sessions_with_artwork,
    query_primary_media_with_artwork, seek_media_session, set_media_memory_limits, shorten_line,
    should_fallback_to_global_media_key, validate_thumbnail_dimensions, CoverRequest, MediaAppKind,
    MediaAppProfile, MediaControlCmd, MediaRepeatMode, MediaSessionItem, MediaSessionService,
    MediaThumbnail, MediaTrackInfo, KNOWN_MEDIA_APPS,
};
pub use microphone::{
    is_camera_event_driven_live, is_camera_in_use, set_mic_monitor_suspended, ActiveMicApp,
    CameraActivityService, CameraActivitySource, CameraActivityStateMachine, CameraProcessSample,
    CameraUsageState, MicrophoneActivityProvider, MicrophoneActivityService, MicrophoneUsageState,
};
pub use notification_bridge::{
    category_dwell_ms, classify_notification_category, clear_notification_aumid_cache,
    current_notification_bridge_status, find_newest_screenshot_in_dir, focus_notification_app,
    is_safe_launchable_aumid, is_snipping_tool_notification, latest_notifications_snapshot,
    normalize_notification_app_name, open_notification_target,
    request_clear_all_bridged_notifications, request_dismiss_bridged_notification,
    resolve_notification_app_label, resolve_screenshots_folder, trigger_portable_test_notification,
    validate_safe_toast_launch_uri, with_notifications_snapshot, CapturedNotification,
    NotificationBridgeService, NotificationBridgeStatus, NotificationCategory,
    NotificationOpenOutcome, WpnNotificationTracker, SAFE_TOAST_LAUNCH_SCHEMES,
};
pub use ocr::{
    decode_image_file_bgra_bounded, is_safe_local_preview_path, is_supported_image_extension,
    is_windows_ocr_available, recognize_text_from_bgra, recognize_text_from_image_file,
    validate_ocr_bgra_input, OcrError, OcrTextResult, MAX_OCR_IMAGE_PIXELS, MAX_OCR_LONG_EDGE,
    SUPPORTED_IMAGE_EXTENSIONS,
};
pub use providers::{
    AudioProvider, BatteryProvider, BluetoothProvider, MediaProvider, MicrophoneProvider,
    NotificationProvider, PowerProvider, WifiProvider, Win32AudioProvider, Win32BatteryProvider,
    Win32BluetoothProvider, Win32MediaProvider, Win32MicrophoneProvider, Win32NotificationProvider,
    Win32PowerProvider, Win32WifiProvider,
};
pub use recent_docs::{
    open_recent_document, prepare_recent_documents, recent_documents, RecentDoc,
};
pub use shortcut::{
    expand_cmd_env_vars, extract_process_start_exe, has_browser_scoping_args,
    has_scoping_launch_args, has_store_game_launch_args, is_generic_launcher_exe_name,
    parse_command_line_exe_and_args, read_shortcut_aumid, resolve_dropped_path, split_cmd_tokens,
    ResolvedDropItem,
};
pub use spaces_win::{
    capture_current_space, classify_window_eligibility, is_hwnd_eligible_for_placement,
    is_shell_system_window_class, place_visible_window_verified, place_window_verified,
    query_visible_window_rect, read_window_filter_facts, restore_space_layout_async,
    PlaceWindowOutcome, WindowFilterDecision, WindowFilterFacts,
};
pub use spec_report::get_detailed_spec_report;
pub use state_watch::{SystemToggleWatcher, ToggleChange};
pub use system_info::{
    activate_keyboard_layout, build_wpa_profile_xml, clear_top_color_cache, connect_wifi_network,
    connect_wifi_with_password, decode_cached_network_flags, detect_os_lang,
    disconnect_wifi_network, forget_wifi_network, get_cached_bluetooth_on,
    get_cached_network_state, get_cached_wifi_connected_and_on, get_connected_wifi_ssid,
    get_mobile_hotspot_state, get_network_summary_no_location, get_wifi_status, is_light_color,
    is_wifi_cache_initialized, list_audio_input_devices, list_audio_output_devices,
    list_installed_keyboard_layouts, query_airplane_mode_effective, query_bluetooth_radio_state,
    sample_window_top_color, scan_wifi_and_wait, scan_wifi_on_demand, set_airplane_mode_enabled,
    set_all_radios_enabled, set_bluetooth_radio_enabled, set_mobile_hotspot_enabled,
    set_wifi_radio_enabled, should_emit_wifi_connect_notice, trigger_wifi_scan, zeroize_string,
    AudioOutputDevice, KeyboardLayoutEntry, NetworkStatusNotifyGuard, NetworkSummaryNoLocation,
    TopColorSample, WifiConnectError, WifiNetwork, WifiScanOutcome, WifiStatus,
};
pub use system_ops::{
    apply_battery_recommendation, apply_live_night_light_warmth, cached_mic_muted, clean_uninstall,
    color_filters_switchable, compose_gamma_ramp, copy_text_to_clipboard,
    desktop_context_menu_other_copy, detect_device_preset_input, detect_hardware_capabilities,
    diagnose_autostart_status, empty_recycle_bin, evaluate_battery_recommendations,
    execute_hibernate, execute_sign_out, find_windows_terminal_exe, focus_and_send_shortcut,
    format_desktop_context_menu_command, format_desktop_context_menu_icon,
    generate_and_open_battery_report, get_active_power_mode, get_battery_details,
    get_battery_hardware_info, get_battery_hardware_info_blocking, get_battery_health_percent,
    get_battery_health_percent_blocking, get_battery_info, get_battery_status_full,
    get_current_display_info, get_display_topology, get_keyboard_layout_code,
    get_master_mic_volume, get_master_volume, get_night_light_strength, get_primary_hdr_state,
    get_system_high_contrast_colors, get_system_specs, get_windows_build_number,
    has_app_registry_key, is_airplane_mode_enabled, is_autostart_enabled, is_awake_enabled,
    is_color_filters_enabled, is_desktop_context_menu_enabled, is_desktop_context_menu_ours,
    is_energy_saver_effective, is_focus_dnd_active, is_hibernate_supported,
    is_high_contrast_enabled, is_live_captions_running, is_magnifier_running, is_narrator_running,
    is_night_light_enabled, is_night_light_supported, is_os_reduced_motion_enabled, is_osk_running,
    is_owned_autostart_value, is_self_triggered_power_toast, is_self_triggered_power_toast_active,
    is_startup_approved_enabled, is_window_topmost, is_windows_dark_theme_enabled,
    is_windows_transparency_enabled, kelvin_to_rgb_gain, launch_app_as_admin, launch_magnifier,
    list_power_plans, list_recent_items, localized_month_name, localized_short_weekdays,
    localized_weekday_date, media_next, media_play_pause, media_prev,
    night_light_kelvin_to_strength, night_light_strength_to_kelvin, open_accessibility_settings,
    open_airplane_mode_settings, open_battery_saver_settings, open_battery_settings,
    open_camera_app, open_camera_settings, open_captions_settings, open_clipboard_history,
    open_color_filters_settings, open_control_panel_power_options, open_emoji_picker,
    open_file_location, open_focus_assist, open_folder_in_explorer, open_hdr_settings,
    open_high_contrast_settings, open_hotspot_settings, open_keyboard_settings,
    open_location_privacy_settings, open_narrator_settings, open_night_light,
    open_notification_access_settings, open_notifications_settings, open_osk, open_projection,
    open_recent_item, open_snipping_tool, open_url_in_browser, open_user_folder,
    open_windows_notification_center, parse_acdc_power_source_broadcast, parse_autostart_exe_path,
    parse_display_state_broadcast, parse_energy_saver_broadcast,
    parse_monitor_brightness_broadcast, parse_wts_session_change, paths_match_exe,
    perform_safe_cleanup, perform_safe_cleanup_with_paths, pick_executable_path,
    pick_export_config_path, pick_export_zip_path, pick_image_path, pick_import_backup_path,
    pick_import_config_path, play_windows_notification_sound, press_volume_key, pwsh_51_exe,
    read_text_from_clipboard, region_first_weekday, region_uses_24h, remove_all_registry_entries,
    repair_dead_startup_entries, restore_all_display_gamma_ramps, reveal_file_in_explorer,
    send_ctrl_shift_vk, send_ctrl_vk, set_active_power_plan, set_autostart, set_awake_enabled,
    set_battery_saver_threshold, set_desktop_context_menu_enabled, set_display_topology,
    set_master_mic_mute, set_master_mic_volume, set_master_volume, set_night_light_enabled,
    set_night_light_strength, set_night_light_strength_live, set_power_mode,
    set_primary_hdr_enabled, set_process_eco_qos, set_screen_timeout_dc_minutes,
    set_sleep_timeout_dc_minutes, set_windows_dark_theme_enabled, should_enable_eco_qos,
    shutdown_audio_thread_locals, snap_window_left, snap_window_right,
    suppress_self_triggered_power_toasts, switch_keyboard_layout, sys32_exe, toggle_color_filters,
    toggle_energy_saver, toggle_energy_saver_detailed, toggle_high_contrast, toggle_live_captions,
    toggle_magnifier, toggle_master_mic_mute, toggle_master_mic_mute_returning, toggle_master_mute,
    toggle_narrator, toggle_night_light, toggle_osk, toggle_window_topmost, windows_text_scale,
    AutostartStatus, BatteryDetails, BatteryHardwareInfo, BatteryRecommendation, CleanupOptions,
    CleanupReport, DisplayModeInfo, DisplayPowerState, DisplayTopology, EnergySaverToggleOutcome,
    HardwareProfile, LocalDateTime, PowerMode, PowerPlanEntry, PowerSettingNotifyGuard,
    PowerSourceState, RecentItem, SessionLockEvent, SessionNotifyGuard, SystemHighContrastColors,
    SystemSpecs, VolumeKey, WinXAction, MIN_SUPPORTED_WINDOWS_BUILD,
};
pub use taskbar::{
    apply_windows_taskbar_settings, classify_end_session_message, emergency_restore_shell,
    enforce_taskbar_hidden, enforce_taskbar_hidden_for_hwnd, find_real_explorer_tray_hwnd,
    force_restore_taskbar, handle_end_session_window_msg, hide_taskbar,
    is_real_explorer_taskbar_hwnd, is_taskbar_hidden, is_valid_monitor_work_area, open_recycle_bin,
    open_start_menu, open_windows_taskbar_settings, read_windows_taskbar_settings,
    reset_primary_work_area, restore_taskbar, restore_taskbar_autohide,
    wait_for_explorer_shell_ready, EndSessionAction, TaskbarGuard, WindowsTaskbarCapabilities,
    WindowsTaskbarSettings,
};
pub use tray_reader::{
    set_tray_maint_interval_ms, set_tray_reader_bar_enabled, set_tray_reader_suspended,
    SystemTrayMirror, TrayAppIcon, TrayIconKey, TrayMouseEvent,
};
pub use updater_win::{
    apply_staged_update_cli_with_options, check_for_updates_startup_sync, check_for_updates_sync,
    extract_zip_to_dir, launch_staged_updater, sha256_bytes, sha256_file, sha256_raw,
    spawn_relaunch, stage_portable_update, verify_ecdsa_p256_signature,
    verify_release_manifest_signature, StagedUpdate, UPDATE_FROM_ARG, UPDATE_HASH_ARG,
};
pub use wallpaper::{
    analyze_wallpaper_pixels, apply_wallpaper_fx_in_place, apply_wallpaper_picture,
    apply_wallpaper_solid_color, clear_wallpaper_caches, decode_wallpaper_hero_preview_bgra,
    decode_wallpaper_thumbnail_bgra, dwpos_to_fit, enumerate_wallpaper_monitors,
    evaluate_readability, extract_accent_from_wallpaper_file, fit_to_dwpos,
    get_current_windows_wallpaper, import_custom_wallpaper, is_supported_wallpaper_path,
    list_slideshow_candidates, list_wallpaper_catalog, pick_wallpaper_folder,
    pick_wallpaper_images, prepare_wallpaper_for_apply, remove_custom_wallpaper,
    restore_previous_wallpaper, sanitize_import_filename, validate_wallpaper_magic_bytes,
    wallpaper_fx_cache_bytes, CurrentWallpaperState, SlideshowScheduler, WallpaperCatalogItem,
    WallpaperColorAnalysis, WallpaperMonitorInfo, WallpaperReadability, WallpaperSource,
    MAX_WALLPAPER_IMPORT_BYTES, WALLPAPER_HERO_H, WALLPAPER_HERO_W, WALLPAPER_THUMB_H,
    WALLPAPER_THUMB_W,
};
pub use watchdog::{
    cleanup_recovery_state_for_current_process, recover_stale_sessions, run_watchdog_loop,
    signal_clean_exit_event, spawn_watchdog_for_current_process, HiddenWindowRecovery,
};
pub use weather::{
    clear_weather_cache, fetch_weather_forecast, get_cached_weather, localize_city,
    search_weather_locations, store_cached_weather, wmo_code_label, wmo_code_to_icon, WeatherDay,
    WeatherIconKind, WeatherLocation, WeatherSnapshot,
};
pub use window_capture::{
    capture_window_snapshot, is_snapshot_blank_or_solid_black, WindowSnapshot,
};
pub use windows_tracker::{
    activate_or_toggle_window, attach_desktop_child_1x1, attach_desktop_popup_owner_1x1,
    check_desktop_and_dock_overlap_on_monitor, classify_desktop_host, close_all_windows,
    close_window, detach_desktop_popup_owner, discover_desktop_host, enumerate_app_windows,
    enumerate_app_windows_including_fg, enumerate_dock_windows, enumerate_switchable_windows,
    enumerate_windows_on_all_desktops, evaluate_monitor_game_silence, evaluate_occlusion_snapshot,
    evaluate_power_pause, find_windows_on_all_desktops, force_toggle_show_desktop,
    game_store_launcher_family, get_external_foreground_hwnd, get_foreground_app_name,
    get_foreground_exe_stem, hidden_tray_count, hide_window_to_tray, is_any_foreground_fullscreen,
    is_chromeless_work_area_borderless_game, is_exclusive_d3d_fullscreen, is_foreground_fullscreen,
    is_foreground_window_maximized_on, is_game_process_cached, is_game_store_launcher_exe,
    is_game_window_class, is_known_game_exe_path, is_monitor_fullscreen,
    is_monitor_in_fullscreen_game, is_own_window, is_protected_system_process, is_window_minimized,
    launch_app, list_hidden_tray_windows, monitor_device_name_for_hmonitor,
    notify_window_list_changed, open_paths_with_app, open_settings_window, reclaim_topmost,
    restore_all_hidden_tray_windows, restore_and_focus_window, restore_window_from_tray,
    set_window_list_listener, should_demote_previous_topmost_window,
    should_force_min_include_window, should_strip_external_hide, show_desktop_during_drag,
    show_desktop_from_hwnd, show_desktop_native, switch_window_from_alt_tab,
    take_window_list_change, terminate_app_process, window_rect_covers_target,
    yield_topmost_to_foreground, ActivityDecision, AutoPauseDebouncer, DesktopAttachMode,
    DesktopHostInfo, HiddenTrayApp, MonitorOcclusionTarget, OcclusionMode, OcclusionProbeSnapshot,
    OcclusionSystemProbe, OcclusionWindowSample, PauseStateMachine, PerMonitorOcclusionEngine,
    PowerPauseSample, WindowInfo, WindowsOcclusionProbe, AUTO_PAUSE_DEBOUNCE,
    DRAG_HOVER_ACTIVATE_MS, SETTINGS_WINDOW_CLASS,
};

pub use wpn_sqlite::{
    decode_xml_entities, extract_site_domain_from_attribution, parse_toast_xml,
    parse_wpn_sqlite_bytes, read_wpn_notifications_from_dir, wal_checksum, ParsedToastXml,
    WpnRawNotification,
};

/// Releases transient `glass_win_shell` in-memory caches on shutdown or aggressive memory trim.
pub fn clear_win_shell_caches() {
    system_info::clear_system_info_caches();
    bluetooth::clear_bt_device_cache();
    apps_index::clear_apps_index_waiters();
    apps_index::clear_exe_display_name_cache();
    windows_tracker::clear_window_identity_cache();
    weather::clear_weather_cache();
    notification_bridge::clear_notification_aumid_cache();
}
