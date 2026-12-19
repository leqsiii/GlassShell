pub mod appbar;
pub mod apps_index;
pub mod audio_mixer;
pub mod audio_viz;
pub mod bluetooth;
pub mod clipboard;
pub mod com_guard;
pub mod global_menu;
pub mod haptics;
pub mod icons;
pub mod media_session;
pub mod microphone;
mod net_guard;
pub mod notification_bridge;
pub mod ocr;
pub mod providers;
pub mod shortcut;
pub mod spaces_win;
pub mod system_info;
pub mod system_ops;
pub mod taskbar;
pub mod tray_reader;
pub mod updater_win;
pub mod watchdog;
pub mod weather;
pub mod window_capture;
pub mod windows_tracker;

pub use appbar::{
    enumerate_monitors, restore_all_monitor_work_areas, unregister_all_appbars, BottomAppBarGuard,
    MonitorDescriptor, MonitorWorkAreaSnapshot, TopAppBarGuard,
};
pub use apps_index::{
    get_cached_installed_apps, get_cached_installed_apps_with_rev, is_apps_scan_in_progress,
    is_installed_apps_cache_fresh, prewarm_installed_apps_async, request_apps_scan_notify,
    scan_installed_apps, scan_installed_apps_bg, InstalledApp,
};
pub use audio_mixer::{
    find_audio_session_for_media_source, get_pid_audio_output_device,
    is_per_app_audio_routing_supported, list_app_audio_sessions, list_spatial_audio_options,
    pack_audio_policy_device_id, preferred_audio_policy_iids_for_build, pretty_app_audio_name,
    reset_app_audio_output_device, resolve_media_source_audio, resolve_media_source_audio_binding,
    set_app_audio_mute, set_app_audio_output_device, set_app_audio_volume,
    set_default_audio_input_device, set_default_audio_output_device, set_pid_audio_output_device,
    set_spatial_audio_format, unpack_audio_policy_device_id, AppAudioSession, AudioRoutingError,
    MediaAudioBinding, SpatialAudioOption,
};
pub use audio_viz::{
    audio_viz_beat_pulse, audio_viz_levels, audio_viz_set_active, audio_viz_shutdown,
};
pub use bluetooth::{
    classify_bt_cod, format_bt_mac_hex, get_cached_bt_devices, has_connected_bt_device_cached,
    list_bluetooth_devices, request_bluetooth_device_connect, BtConnectionState, BtDeviceInfo,
    BtDeviceType,
};
pub use clipboard::{
    clear_clipboard_history, dpapi_protect, dpapi_unprotect, is_clipboard_history_enabled,
    is_owned_clipboard_file, is_valid_clip_image_id, restore_clipboard_entry,
    search_clipboard_history, set_clipboard_history_enabled, should_skip_clipboard_for_privacy,
    validate_dib_dimensions, validate_image_dimensions, validate_png_dimensions, zeroize_bytes,
    ClipboardEntry, ClipboardEntryKind, ClipboardHistoryStore, ZeroizingBytes,
    CAN_INCLUDE_HISTORY_FORMAT, EXCLUDE_CLIPBOARD_FORMAT, MAX_CLIP_IMAGES, MAX_CLIP_IMAGE_BYTES,
    MAX_CLIP_IMAGE_PIXELS, MAX_CLIP_TEXT_BYTES, MAX_CLIP_TEXT_CHARS, MAX_CLIP_UNPINNED_ENTRIES,
};
pub use com_guard::{classify_coinit_hr, ensure_process_mta_alive, ComApartmentGuard};
pub use global_menu::{GlobalMenuItem, GlobalMenuService};
pub use haptics::{
    crossed_slider_detent, is_haptics_enabled, set_haptics_enabled, should_fire_haptic,
    trigger_haptic, HapticCue, MIN_HAPTIC_INTERVAL,
};
pub use icons::{
    downscale_premul_bgra, extract_icon_for_app, extract_icon_from_hicon, extract_icon_from_hwnd,
    extract_icon_from_path, extract_recycle_bin_icon,
};
pub use media_session::{
    control_media_session, control_media_session_async, find_media_app_by_exe_stem,
    find_media_app_by_source, focus_media_source_window, is_dedicated_media_player_stem,
    is_supported_media_exe_stem, media_memory_limits, query_all_media_sessions_with_artwork,
    query_primary_media_with_artwork, seek_media_session, set_media_memory_limits, MediaAppKind,
    MediaAppProfile, MediaControlCmd, MediaRepeatMode, MediaSessionItem, MediaSessionService,
    MediaThumbnail, MediaTrackInfo, KNOWN_MEDIA_APPS,
};
pub use microphone::{
    is_camera_event_driven_live, is_camera_in_use, ActiveMicApp, CameraActivityService,
    CameraActivitySource, CameraActivityStateMachine, CameraProcessSample, CameraUsageState,
    MicrophoneActivityProvider, MicrophoneActivityService, MicrophoneUsageState,
};
pub use notification_bridge::{
    current_notification_bridge_status, latest_notifications_snapshot,
    register_sparse_package_identity, unregister_sparse_package_identity, CapturedNotification,
    NotificationBridgeService, NotificationBridgeStatus,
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
pub use shortcut::{resolve_dropped_path, ResolvedDropItem};
pub use spaces_win::{
    capture_current_space, classify_window_eligibility, is_hwnd_eligible_for_placement,
    is_shell_system_window_class, place_visible_window_verified, place_window_verified,
    query_visible_window_rect, read_window_filter_facts, restore_space_layout_async,
    PlaceWindowOutcome, WindowFilterDecision, WindowFilterFacts,
};
pub use system_info::{
    activate_keyboard_layout, build_wpa_profile_xml, connect_wifi_network,
    connect_wifi_with_password, decode_cached_network_flags, detect_os_lang,
    disconnect_wifi_network, forget_wifi_network, get_cached_bluetooth_on,
    get_cached_network_state, get_cached_wifi_connected_and_on, get_mobile_hotspot_state,
    get_network_summary_no_location, get_wifi_status, is_light_color, is_wifi_cache_initialized,
    list_audio_input_devices, list_audio_output_devices, list_installed_keyboard_layouts,
    query_airplane_mode_effective, query_bluetooth_radio_state, sample_window_top_color,
    scan_wifi_and_wait, set_airplane_mode_enabled, set_all_radios_enabled,
    set_bluetooth_radio_enabled, set_mobile_hotspot_enabled, set_wifi_radio_enabled,
    trigger_wifi_scan, zeroize_string, AudioOutputDevice, KeyboardLayoutEntry,
    NetworkSummaryNoLocation, WifiConnectError, WifiNetwork, WifiStatus,
};
pub use system_ops::{
    apply_battery_recommendation, clean_uninstall, copy_text_to_clipboard,
    detect_device_preset_input, detect_hardware_capabilities, diagnose_autostart_status,
    empty_recycle_bin, evaluate_battery_recommendations, execute_hibernate, execute_sign_out,
    focus_and_send_shortcut, format_desktop_context_menu_command, format_desktop_context_menu_icon,
    generate_and_open_battery_report, get_active_power_mode, get_battery_details,
    get_battery_hardware_info, get_battery_hardware_info_blocking, get_battery_health_percent,
    get_battery_health_percent_blocking, get_battery_info, get_battery_status_full,
    get_current_display_info, get_display_topology, get_keyboard_layout_code,
    get_master_mic_volume, get_master_volume, get_night_light_strength, get_primary_hdr_state,
    get_system_high_contrast_colors, get_system_specs, get_windows_build_number,
    has_app_registry_key, is_airplane_mode_enabled, is_autostart_enabled, is_awake_enabled,
    is_color_filters_enabled, is_desktop_context_menu_enabled, is_energy_saver_effective,
    is_focus_dnd_active, is_focus_dnd_supported, is_hibernate_supported, is_high_contrast_enabled,
    is_live_captions_running, is_magnifier_running, is_narrator_running, is_night_light_enabled,
    is_night_light_supported, is_os_reduced_motion_enabled, is_osk_running,
    is_owned_autostart_value, is_startup_approved_enabled, is_user_notification_listener_available,
    is_windows_dark_theme_enabled, is_windows_transparency_enabled, launch_app_as_admin,
    launch_magnifier, list_power_plans, list_recent_items, localized_month_name, media_next,
    media_play_pause, media_prev, night_light_kelvin_to_strength, night_light_strength_to_kelvin,
    normalize_refresh_rates, open_accessibility_settings, open_airplane_mode_settings,
    open_battery_saver_settings, open_battery_settings, open_camera_app, open_camera_settings,
    open_captions_settings, open_clipboard_history, open_color_filters_settings,
    open_control_panel_power_options, open_emoji_picker, open_file_location, open_focus_assist,
    open_folder_in_explorer, open_hdr_settings, open_high_contrast_settings, open_hotspot_settings,
    open_keyboard_settings, open_location_privacy_settings, open_narrator_settings,
    open_night_light, open_notifications_settings, open_osk, open_projection, open_recent_item,
    open_snipping_tool, open_url_in_browser, open_user_folder, open_windows_notification_center,
    parse_acdc_power_source_broadcast, parse_autostart_exe_path, parse_display_state_broadcast,
    parse_energy_saver_broadcast, parse_wts_session_change, paths_match_exe, perform_safe_cleanup,
    perform_safe_cleanup_with_paths, pick_executable_path, pick_export_config_path,
    pick_export_zip_path, pick_image_path, pick_import_backup_path, pick_import_config_path,
    pwsh_51_exe, remove_all_registry_entries, reveal_file_in_explorer, send_ctrl_shift_vk,
    send_ctrl_vk, set_active_power_plan, set_autostart, set_awake_enabled,
    set_battery_saver_threshold, set_desktop_context_menu_enabled, set_display_refresh_rate,
    set_display_topology, set_focus_dnd_active, set_master_mic_volume, set_master_volume,
    set_night_light_enabled, set_night_light_strength, set_night_light_strength_live,
    set_power_mode, set_primary_hdr_enabled, set_process_eco_qos, set_screen_timeout_dc_minutes,
    set_sleep_timeout_dc_minutes, set_windows_dark_theme_enabled, should_enable_eco_qos,
    shutdown_audio_thread_locals, snap_window_left, snap_window_right, switch_keyboard_layout,
    sys32_exe, toggle_color_filters, toggle_energy_saver, toggle_high_contrast,
    toggle_live_captions, toggle_magnifier, toggle_master_mic_mute, toggle_master_mute,
    toggle_narrator, toggle_night_light, toggle_osk, AutostartStatus, BatteryDetails,
    BatteryHardwareInfo, BatteryRecommendation, CleanupOptions, CleanupReport, DisplayModeInfo,
    DisplayPowerState, DisplayTopology, HardwareProfile, LocalDateTime, PowerMode, PowerPlanEntry,
    PowerSettingNotifyGuard, PowerSourceState, RecentItem, SessionLockEvent, SessionNotifyGuard,
    SystemHighContrastColors, SystemSpecs, UninstallReport, WinXAction,
    MIN_SUPPORTED_WINDOWS_BUILD,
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
    set_tray_maint_interval_ms, SystemTrayMirror, TrayAppIcon, TrayIconKey, TrayMouseEvent,
};
pub use updater_win::{
    apply_staged_update_cli, apply_staged_update_cli_with_options, check_for_updates_sync,
    extract_zip_to_dir, launch_staged_updater, sha256_bytes, sha256_file, sha256_raw,
    stage_portable_update, verify_ecdsa_p256_signature, verify_release_manifest_signature,
    StagedUpdate,
};
pub use watchdog::{
    cleanup_recovery_state_for_current_process, run_watchdog_loop,
    spawn_watchdog_for_current_process, HiddenWindowRecovery,
};
pub use weather::{
    clear_weather_cache, fetch_weather_forecast, get_cached_weather, localize_city,
    search_weather_locations, store_cached_weather, wmo_code_label, wmo_code_to_icon, WeatherDay,
    WeatherIconKind, WeatherLocation, WeatherSnapshot,
};
pub use window_capture::{capture_window_snapshot, WindowSnapshot};
pub use windows_tracker::{
    activate_or_toggle_window, attach_desktop_child_1x1, attach_desktop_popup_owner_1x1,
    check_desktop_and_dock_overlap, classify_desktop_host, close_all_windows, close_window,
    detach_desktop_popup_owner, discover_desktop_host, enumerate_app_windows,
    evaluate_occlusion_snapshot, evaluate_power_pause, force_toggle_show_desktop,
    get_external_foreground_hwnd, get_foreground_app_name, get_foreground_exe_stem,
    hidden_tray_count, hide_window_to_tray, is_any_window_maximized_or_overlapping_dock,
    is_foreground_fullscreen, is_game_process_cached, is_game_store_launcher_exe,
    is_game_window_class, is_known_game_exe_path, is_monitor_fullscreen, is_on_desktop,
    is_protected_system_process, is_window_minimized, launch_app, list_hidden_tray_windows,
    monitor_device_name_for_hmonitor, open_paths_with_app, restore_all_hidden_tray_windows,
    restore_and_focus_window, restore_window_from_tray, should_strip_external_hide,
    terminate_app_process, ActivityDecision, AutoPauseDebouncer, DesktopAttachMode,
    DesktopHostInfo, HiddenTrayApp, MonitorOcclusionTarget, OcclusionMode, OcclusionProbeSnapshot,
    OcclusionSystemProbe, OcclusionWindowSample, PauseStateMachine, PerMonitorOcclusionEngine,
    PowerPauseSample, WindowInfo, WindowsOcclusionProbe, AUTO_PAUSE_DEBOUNCE,
};

/// Releases transient `glass_win_shell` in-memory caches on shutdown or aggressive memory trim.
pub fn clear_win_shell_caches() {
    system_info::clear_system_info_caches();
    bluetooth::clear_bt_device_cache();
    apps_index::clear_apps_index_waiters();
    weather::clear_weather_cache();
}
