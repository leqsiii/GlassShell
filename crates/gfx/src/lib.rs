pub mod backdrop;
pub mod backdrop_luma;
pub mod color_editor;
pub mod components;
pub mod composition_blur;
pub mod confirm_dialog;
pub mod control_anim;
pub mod device_loss;
pub mod icons_vec;
pub mod lyrics_view;
pub mod monitor;
pub mod motion;
pub mod perf_trace;
pub mod pods_view;
pub mod popover;
pub mod surface;
pub mod theme;
pub mod theme_fade;
pub mod wallpaper_follow;
mod weather_icon;
pub mod wheel;

pub use backdrop::{
    apply_acrylic_backdrop, apply_backdrop_ex, apply_rounded_window_region,
    classify_os_backdrop_tier, compute_aa_window_rgn_rect, compute_backdrop_inset_for_os,
    compute_flush_window_aa_rgn_diam, compute_pill_backdrop_inset, defer_window_pos_pair,
    has_native_blur, is_windows_11_or_newer, os_backdrop_tier, paint_transparent_backdrop,
    windows_build_number, BackdropStyle, GlassBackdropWindow, OsBackdropTier,
};
pub use color_editor::{
    build_sv_bgra, has_eyedropper_fn, hsl_to_rgb, hsv_to_rgb, parse_hex_rgb, push_recent_rgb,
    register_eyedropper_fn, rgb_to_hex, rgb_to_hsl, rgb_to_hsv, show_color_editor_popover,
    wcag_pill_summary, ColorEditorMode, ColorEditorOptions, ColorEditorResult, EyedropperFn,
    MAX_RECENT_COLORS, SV_BITMAP_H, SV_BITMAP_W,
};
pub use components::{
    compact_slider_thumb_x, compact_slider_value_at, compute_beat_rim_alpha,
    compute_beat_rim_geometry, compute_soundwave_bar_height_alpha, compute_soundwave_layout,
    dialog_nav_rects, dialog_radius, draw_apply_changes_bar, draw_apply_changes_bar_animated,
    draw_beat_reactive_rim, draw_beat_reactive_rim_duo, draw_beat_reactive_rim_duo_intensity,
    draw_button, draw_compact_precision_slider, draw_device_list_item, draw_dialog_frame,
    draw_dialog_nav, draw_dropdown, draw_empty_state, draw_floating_glass_pill, draw_focus_ring,
    draw_glass_surface, draw_hold_to_confirm_button, draw_icon_button, draw_inset_group,
    draw_inset_row_divider, draw_keycap_badge, draw_level_bubble, draw_loading_state,
    draw_mini_badge, draw_page_dots, draw_progress_indicator, draw_search_field,
    draw_search_field_editing, draw_section_header, draw_segmented_control,
    draw_segmented_control_animated, draw_segmented_control_edges, draw_semantic_badge,
    draw_settings_card, draw_settings_row, draw_settings_section, draw_slider, draw_state_mark,
    draw_status_indicator, draw_synchronized_soundwave, draw_tile_plate, draw_toast_pill,
    draw_toggle, draw_tooltip_bubble, draw_traffic_lights, fitted_segment_edges,
    measure_apply_bar_rects, resolve_visualizer_duo_colors, search_field_text_rect,
    text_pair_rects, toggle_knob_color, tooltip_text_rect, tooltip_width, whole_line_rect,
    ApplyBarLabels, ApplyBarRects, ApplyBarState, BeatRimGeometry, ButtonVariant, ControlState,
    GlassSurfaceLevel, SoundwaveLayout, StateMark, StatusTone, TrafficLightKind, DIALOG_HEADER_H,
    DIALOG_NAV_W, DIALOG_PAD, TOGGLE_KNOB_WHITE, VIZ_FALLBACK_END, VIZ_FALLBACK_START,
};
pub use components::{draw_hover_glint, draw_hover_glint_at, ControlLight};
pub use composition_blur::{shutdown_composition_blur, CompositionCardLayer, RoundedBlurBackdrop};
pub use confirm_dialog::{
    compute_confirm_dialog_height, show_macos_confirm_dialog, ConfirmDialogIcon,
    ConfirmDialogOptions,
};
pub use control_anim::{ControlAnims, HoverFade};
pub use device_loss::WM_APP_GFX_DEVICE_LOST;
pub use icons_vec::{
    brush_ink, draw_calendar_squircle_r, draw_launchpad_squircle_r, draw_search_squircle_r,
    draw_speech_tooltip_themed, draw_start_squircle_r, draw_symbol_text, draw_vec_accessibility,
    draw_vec_airplane, draw_vec_balance, draw_vec_battery_glyph, draw_vec_battery_status,
    draw_vec_bell, draw_vec_bluetooth, draw_vec_bluetooth_ex, draw_vec_bolt,
    draw_vec_camera_sparkles, draw_vec_check, draw_vec_chevron_left, draw_vec_chevron_right,
    draw_vec_chevron_vertical, draw_vec_clock_face, draw_vec_close_x, draw_vec_coffee,
    draw_vec_control_center, draw_vec_copy, draw_vec_desktop, draw_vec_display,
    draw_vec_dock_glyph, draw_vec_drag_grip, draw_vec_earbud, draw_vec_earbuds, draw_vec_ethernet,
    draw_vec_file_doc, draw_vec_file_image, draw_vec_gamepad, draw_vec_gauge, draw_vec_gear,
    draw_vec_glass_emblem, draw_vec_headphones, draw_vec_history, draw_vec_home, draw_vec_hotspot,
    draw_vec_hourglass, draw_vec_island, draw_vec_keyboard, draw_vec_laptop, draw_vec_leaf,
    draw_vec_lock, draw_vec_lyrics, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, draw_vec_mic, draw_vec_mic_off, draw_vec_minus, draw_vec_mirror,
    draw_vec_mixer_sliders, draw_vec_moon, draw_vec_motion, draw_vec_mouse, draw_vec_music_note,
    draw_vec_output_device, draw_vec_pencil, draw_vec_phone, draw_vec_plug, draw_vec_plus,
    draw_vec_pods_case, draw_vec_power, draw_vec_progress_ring, draw_vec_projection_mode,
    draw_vec_pulse, draw_vec_refresh, draw_vec_repeat, draw_vec_reset_ccw, draw_vec_restart_arrow,
    draw_vec_search, draw_vec_shelf_tray, draw_vec_shuffle, draw_vec_sign_out, draw_vec_speaker,
    draw_vec_spinner_ring, draw_vec_start_menu, draw_vec_sun, draw_vec_swap, draw_vec_theme,
    draw_vec_timer, draw_vec_top_bar, draw_vec_transfer_arrow, draw_vec_wand,
    draw_vec_widgets_grid, draw_vec_wifi, draw_vec_wifi_strength, draw_vec_windows, icon_stroke,
};
pub use lyrics_view::{draw_lyrics, lyric_wake_ms, lyrics_frame_at, LyricsStyle};
pub use monitor::{
    clamp_popup_rect_in_work_area, dpi_from_wm_dpichanged, fit_dpi, fit_dpi_change,
    hide_before_teardown, monitor_from_cursor, monitor_from_point, monitor_from_window,
    refit_dialog, MonitorBounds, PopupAlignX, PopupAlignY, PopupBoundsGuard,
};
pub use motion::{
    bezier_enter, bezier_glide, dock_hide_spring, ease_in_out_cubic, ease_out_cubic,
    ease_out_quint, global_motion, hover_duration_ms, morph_spring, paced_spring, popover_spring,
    pulse_velocity_for_peak, set_global_motion, snap_dip_to_physical_px, snappy_spring,
    space_spring, AnchorSlideAxis, CardLifecycleState, CardMotion, CubicBezier, FrameClock,
    HoldToConfirm, MotionTokens, SwipeVelocityTracker, CARD_ENTER_SCALE, CARD_ENTER_SLIDE_DIP,
    CARD_PRESS_SCALE, CARD_PULSE_MAX_DELTA, CARD_PULSE_PEAK_DELTA, FRAME_CLOCK_MAX_DT_SECS,
    FRAME_CLOCK_MIN_DT_SECS, FRAME_CLOCK_WATCHDOG_SECS, HOLD_TO_CONFIRM_DEFAULT_MS,
    HOLD_TO_CONFIRM_RELEASE_MS, HOVER_IN_MS, HOVER_OUT_MS, LIFT_SCALE, LYRIC_SWAP_MS,
    POPOVER_ENTER_SLIDE_DIP, RECEDE_SCALE, REDUCED_MOTION_FADE_MS, WALLPAPER_FOLLOW_MS,
    WINDOW_ENTER_SCALE,
};
pub use perf_trace::{
    compute_frame_stats, perf_trace_enabled, perf_trace_flush_now, perf_trace_record_frame,
    FrameTraceStats,
};
pub use pods_view::{
    draw_battery_grid, draw_device_chips, draw_device_glyph, draw_pods_gauges, pods_gauges_width,
    pods_parts,
};
pub use popover::{
    active_modal_hwnd, clear_bg_shell_tick, cloak_dialog, coalesce_mouse_move_batch,
    defer_until_modal_closed, defer_until_popups_dismissed, dismiss_active_modal, fade_dialog,
    force_foreground_window, forget_deferred_message, ignore_input_while_closing,
    is_bg_shell_animating, is_bg_shell_ticks_paused, is_key_down, is_quiet_popup, is_user_input,
    persistent_modal_open, popup_keys_are_forwarded, present_popup, pump_messages_coalescing_mouse,
    quiet_popup_char, quits_on_close, register_bg_shell_tick, register_shell_close,
    replace_open_submenu, request_text_focus, run_modal_frame_loop, run_os_modal,
    set_bg_shell_ticks_paused, set_start_menu_keep_dock_hwnd, set_start_menu_keep_dock_visible,
    should_tick_background_in_modal, show_glass_popover, show_glass_popover_themed,
    show_glass_popover_themed_rtl, start_menu_keep_dock_visible, step_bg_shell_frame,
    take_text_focus, top_modal_stays_open, was_recently_dismissed_outside, ActiveModalGuard,
    DialogLayers, HookThread, PopoverAnchor, PopoverEntry, QuietPopup, WM_APP_POPUP_TEXT_FOCUS,
};
pub use surface::{
    check_shared_device, is_device_loss_hr, runs_on_battery, set_d2d_max_texture_memory,
    set_default_hardware_acceleration, shared_gfx_active_ref_count, should_recover_surface,
    shutdown_shared_gfx, trim_gpu_memory, trim_process_working_set, validate_icon_bitmap_buffer,
    wait_for_vblank_or_fallback, BrushOpacityGuard, DwmFramePacer, FontWeight, FrameGuard,
    FrameSnapshot, GfxSurface, IconBitmap, OpacityLayerGuard, TextAlign,
};
pub use theme::{
    adjust_brightness, color_from_rgba, color_with_alpha, contrast_ratio, contrasting_text_on,
    draw_cursor_light, draw_cursor_prism_rim, draw_dock_cursor_glint_rim, draw_frost_edge,
    draw_glass_compact_slider, draw_glass_pill_slider, draw_glass_pill_slider_state,
    draw_glass_sheen, draw_glass_warmth_slider, draw_liquid_glass_card, draw_modal_scrim,
    draw_specular_rim, fill_glass_cutout, floating_card_palette, global_accessibility,
    pill_slider_palette, relative_luminance, resolve_dark_mode, semantic_icon_badge_colors,
    set_global_accessibility, sky_gradient, temperature_color, theme_with_appearance, AccentPreset,
    DesignTokens, EffectTokens, FloatingCardPalette, HighContrastPalette, MetricsTokens,
    RadiiTokens, SkyTone, SpacingTokens, SystemAccessibilityPrefs, TypographyTokens,
    ACCENT_PRESETS, HAIRLINE_DARK, HAIRLINE_LIGHT, SPLIT_DARK, SPLIT_LIGHT, WEATHER_BOLT,
    WEATHER_CLOUD, WEATHER_RAIN, WEATHER_SUN,
};
pub use weather_icon::draw_weather_icon;

/// Win32 integer resource identifier (`MAKEINTRESOURCEW(1)`) matching the `RT_GROUP_ICON`
/// emitted by `crates/app/build.rs`. Must remain literal `1` (not `std::ptr::dangling::<u16>()`,
/// which evaluates to `align_of::<u16>() == 2`).
#[allow(clippy::manual_dangling_ptr)]
pub const APP_ICON_RES_ID: windows::core::PCWSTR = windows::core::PCWSTR(1usize as *const u16);
pub use wheel::{wheel_notches, wheel_page, wheel_page_ready, wheel_slider_notches};
