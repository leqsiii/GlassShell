pub mod bar;
pub mod control_center;
pub mod edit_tray_logic;
mod eq_redraw;
pub mod flyouts;
mod island_common;
pub mod island_drop;
mod island_mixer;
mod island_notice;
mod island_notifications;
mod island_tabs;
mod lyrics_card;
pub mod media_banner;
pub mod notch_island;
pub mod popover_manager;
pub mod power_menu;
pub mod standalone_island;
pub mod tray_tooltip;
pub mod weather_flyout;

pub use bar::{
    apply_dark_mode_live, is_logo_menu_open, is_topbar_animating_global, open_system_logo_menu,
    refresh_topbar_wallpaper_global, step_topbar_frame_global, sync_topbar_fullscreen_global,
    TopBarAction, TopBarController,
};
pub use control_center::clear_control_center_caches;
pub use flyouts::clear_flyout_caches;
pub use media_banner::{
    destroy_media_banner, is_media_banner_animating_global, step_media_banner_frame_global,
};
pub use popover_manager::{PopoverId, PopoverManager, TRIGGER_TOGGLE_GUARD_MS};
pub use power_menu::show_power_menu;
pub use standalone_island::{
    apply_standalone_island_config_global, is_standalone_island_animating_global,
    step_standalone_island_frame_global, StandaloneIslandAction, StandaloneIslandController,
};
pub use tray_tooltip::destroy_tray_tooltip;
pub use weather_flyout::show_weather_flyout;

/// Returns `true` ONLY while TopBar's floating overlays (Media Banner)
/// have an active animation frame. Disarms cleanly to 0% idle CPU when settled.
pub fn is_topbar_overlays_animating_global() -> bool {
    is_media_banner_animating_global()
}

/// Steps TopBar's floating overlays by one display-synced frame.
pub fn step_topbar_overlays_frame_global() -> bool {
    let mut still = false;
    if is_media_banner_animating_global() {
        still |= step_media_banner_frame_global();
    }
    still
}

/// Redraws an Island that is showing notifications or their unread badge. UI thread only.
pub fn refresh_island_notifications() {
    bar::refresh_notch_notifications();
    standalone_island::refresh_notifications();
}
