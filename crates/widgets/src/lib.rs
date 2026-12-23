mod battery_card;
mod clock_card;
mod clock_store;
pub mod gallery;
pub mod grid_overlay;
pub mod manager;
mod media_card;
pub mod note_editor;
mod notif_card;
pub mod pinned_thumb;
mod preview;
pub mod renderer;
pub mod settings_modal;
pub mod state;
pub mod timer_input;

pub use gallery::{show_widget_gallery, WidgetGalleryOutcome};
pub use manager::{
    apply_widgets_config_global, control_active_widget_timer, enter_desktop_edit_mode,
    is_widgets_animating_global, refresh_widgets_wallpaper_global, shutdown_widgets_caches,
    step_widgets_frame_global, widgets_need_every_frame_global, WidgetTimerSnapshot, WidgetsAction,
    WidgetsController,
};
