pub mod backdrop;
pub mod components;
pub mod composition_blur;
pub mod confirm_dialog;
pub mod icons_vec;
pub mod monitor;
pub mod motion;
pub mod popover;
pub mod surface;
pub mod theme;

pub use backdrop::{
    apply_acrylic_backdrop, apply_backdrop_ex, apply_rounded_window_region,
    compute_backdrop_inset_for_os, compute_pill_backdrop_inset, defer_window_pos_pair,
    is_windows_11_or_newer, paint_transparent_backdrop, BackdropStyle, GlassBackdropWindow,
};
pub use components::{
    draw_apply_changes_bar, draw_apply_changes_bar_animated, draw_button, draw_device_list_item,
    draw_dropdown, draw_empty_state, draw_floating_glass_pill, draw_focus_ring, draw_glass_surface,
    draw_hold_to_confirm_button, draw_icon_button, draw_inset_group, draw_inset_row_divider,
    draw_loading_state, draw_mini_badge, draw_progress_indicator, draw_search_field,
    draw_section_header, draw_segmented_control, draw_segmented_control_animated,
    draw_settings_card, draw_settings_row, draw_settings_section, draw_slider,
    draw_status_indicator, draw_toast_pill, draw_toggle, draw_tooltip_bubble,
    measure_apply_bar_rects, ApplyBarLabels, ApplyBarRects, ApplyBarState, ButtonVariant,
    ControlState, GlassSurfaceLevel, StatusTone,
};
pub use composition_blur::{shutdown_composition_blur, RoundedBlurBackdrop};
pub use confirm_dialog::{
    compute_confirm_dialog_height, show_macos_confirm_dialog, ConfirmDialogIcon,
    ConfirmDialogOptions,
};
pub use icons_vec::{
    draw_calendar_squircle, draw_calendar_squircle_r, draw_launchpad_squircle,
    draw_launchpad_squircle_r, draw_search_squircle_r, draw_speech_tooltip,
    draw_speech_tooltip_themed, draw_start_squircle, draw_start_squircle_r, draw_vec_accessibility,
    draw_vec_airplane, draw_vec_balance, draw_vec_battery_glyph, draw_vec_battery_status,
    draw_vec_bluetooth, draw_vec_bluetooth_ex, draw_vec_bolt, draw_vec_camera_sparkles,
    draw_vec_check, draw_vec_chevron_left, draw_vec_chevron_right, draw_vec_coffee,
    draw_vec_control_center, draw_vec_desktop, draw_vec_display, draw_vec_dock_glyph,
    draw_vec_ethernet, draw_vec_gear, draw_vec_glass_emblem, draw_vec_hotspot, draw_vec_laptop,
    draw_vec_leaf, draw_vec_lock, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, draw_vec_mic, draw_vec_mirror, draw_vec_mixer_sliders, draw_vec_moon,
    draw_vec_music_note, draw_vec_output_device, draw_vec_plug, draw_vec_power,
    draw_vec_projection_mode, draw_vec_refresh, draw_vec_restart_arrow, draw_vec_search,
    draw_vec_sign_out, draw_vec_speaker, draw_vec_spinner_ring, draw_vec_sun, draw_vec_theme,
    draw_vec_wifi, draw_vec_wifi_strength,
};
pub use monitor::{
    clamp_popup_rect_in_work_area, dpi_from_wm_dpichanged, monitor_from_cursor, monitor_from_point,
    monitor_from_window, MonitorBounds, PopupAlignX, PopupAlignY,
};
pub use motion::{
    bezier_enter, bezier_glide, ease_in_out_cubic, ease_out_cubic, ease_out_quint, global_motion,
    hover_duration_ms, set_global_motion, CubicBezier, HoldToConfirm, MotionTokens,
    HOLD_TO_CONFIRM_DEFAULT_MS, HOLD_TO_CONFIRM_RELEASE_MS, HOVER_IN_MS, HOVER_OUT_MS, LIFT_SCALE,
    RECEDE_SCALE,
};
pub use popover::{
    active_modal_hwnd, dismiss_active_modal, force_foreground_window, show_glass_popover,
    show_glass_popover_themed, show_glass_popover_themed_rtl, was_recently_dismissed_outside,
    ActiveModalGuard, PopoverAnchor, PopoverEntry,
};
pub use surface::{
    is_device_loss_hr, set_d2d_max_texture_memory, set_default_hardware_acceleration,
    shared_gfx_active_ref_count, should_recover_surface, shutdown_shared_gfx, trim_gpu_memory,
    trim_process_working_set, validate_icon_bitmap_buffer, wait_for_vblank_or_fallback,
    BrushOpacityGuard, DwmFramePacer, FontWeight, FrameGuard, GfxSurface, IconBitmap,
    OpacityLayerGuard, TextAlign,
};
pub use theme::{
    adjust_brightness, color_from_rgba, color_with_alpha, contrast_ratio, contrasting_text_on,
    draw_glass_compact_slider, draw_glass_pill_slider, draw_glass_pill_slider_state,
    draw_glass_warmth_slider, draw_liquid_glass_card, draw_specular_rim, global_accessibility,
    pill_slider_palette, relative_luminance, resolve_dark_mode, set_global_accessibility,
    sky_gradient, temperature_color, AccentPreset, DesignTokens, EffectTokens,
    HighContrastPalette, MetricsTokens, RadiiTokens, SkyTone, SpacingTokens,
    SystemAccessibilityPrefs, TypographyTokens, ACCENT_PRESETS, WEATHER_BOLT, WEATHER_RAIN,
    WEATHER_SUN,
};

/// Win32 integer resource identifier (`MAKEINTRESOURCEW(1)`) matching the `RT_GROUP_ICON`
/// emitted by `crates/app/build.rs`. Must remain literal `1` (not `std::ptr::dangling::<u16>()`,
/// which evaluates to `align_of::<u16>() == 2`).
#[allow(clippy::manual_dangling_ptr)]
pub const APP_ICON_RES_ID: windows::core::PCWSTR = windows::core::PCWSTR(1usize as *const u16);
