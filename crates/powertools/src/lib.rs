pub mod color_picker;
pub mod display_ddc;
pub mod grab_move;
pub mod screen_ruler;
pub mod toast;
pub mod window_tools;

pub use color_picker::{show_color_picker, show_color_picker_themed};
pub use display_ddc::{
    get_ddc_brightness, get_ddc_brightness_state, invalidate_brightness_cache, set_ddc_brightness,
    BrightnessState,
};
pub use grab_move::set_grab_move_enabled;
pub use screen_ruler::{show_screen_ruler, show_screen_ruler_themed};
pub use toast::{destroy_hud_toast, show_hud_toast, show_hud_toast_themed};
pub use window_tools::{
    cycle_same_app_windows, is_awake_enabled, light_switch_current_dark,
    light_switch_should_be_dark, paste_plain_text, set_awake_enabled, snap_active_window,
    toggle_always_on_top, SnapZone,
};

use glass_core::{PowerToolsConfig, UiLang};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN,
    VK_1, VK_2, VK_3, VK_C, VK_DOWN, VK_LEFT, VK_M, VK_OEM_3, VK_RIGHT, VK_T, VK_UP, VK_V,
};

const HK_ALWAYS_ON_TOP: i32 = 9101;
const HK_COLOR_PICKER: i32 = 9102;
const HK_WINDOW_HOPPER: i32 = 9103;
const HK_PLAIN_PASTE: i32 = 9104;
const HK_SCREEN_RULER: i32 = 9105;
const HK_SNAP_LEFT: i32 = 9110;
const HK_SNAP_RIGHT: i32 = 9111;
const HK_SNAP_UP: i32 = 9112;
const HK_SNAP_DOWN: i32 = 9113;
const HK_SNAP_CENTER: i32 = 9114;
const HK_SNAP_T1: i32 = 9115;
const HK_SNAP_T2: i32 = 9116;
const HK_SNAP_T3: i32 = 9117;

/// Manages all optional PowerTools modules.
/// Only registers hotkeys / hooks for modules explicitly enabled in Settings (0% overhead when OFF).
pub struct PowerToolsManager {
    registered_hotkeys: Vec<i32>,
    config: PowerToolsConfig,
}

impl PowerToolsManager {
    pub fn new(config: PowerToolsConfig) -> Self {
        let mut mgr = Self {
            registered_hotkeys: Vec::new(),
            config: PowerToolsConfig::default(),
        };
        mgr.apply_config(config);
        mgr
    }

    fn reg_hk(&mut self, id: i32, mods: HOT_KEY_MODIFIERS, vk: u32) {
        unsafe {
            if RegisterHotKey(HWND::default(), id, mods, vk).is_ok() {
                self.registered_hotkeys.push(id);
            }
        }
    }

    fn unregister_all(&mut self) {
        unsafe {
            for id in self.registered_hotkeys.drain(..) {
                let _ = UnregisterHotKey(HWND::default(), id);
            }
        }
    }

    pub fn apply_config(&mut self, cfg: PowerToolsConfig) {
        self.unregister_all();

        // 1. Awake (zero-CPU execution state)
        set_awake_enabled(cfg.awake);

        // 2. Grab & Move (low-level mouse hook installed ONLY when enabled)
        set_grab_move_enabled(cfg.grab_and_move);

        // 3. Hotkey-driven utilities (registered ONLY when enabled!)
        if cfg.always_on_top {
            self.reg_hk(HK_ALWAYS_ON_TOP, MOD_WIN | MOD_CONTROL, VK_T.0 as u32);
        }
        if cfg.color_picker {
            self.reg_hk(HK_COLOR_PICKER, MOD_WIN | MOD_SHIFT, VK_C.0 as u32);
        }
        if cfg.window_hopper {
            self.reg_hk(HK_WINDOW_HOPPER, MOD_ALT, VK_OEM_3.0 as u32);
        }
        if cfg.plain_text_paste {
            self.reg_hk(
                HK_PLAIN_PASTE,
                MOD_WIN | MOD_CONTROL | MOD_ALT,
                VK_V.0 as u32,
            );
        }
        if cfg.screen_ruler {
            self.reg_hk(HK_SCREEN_RULER, MOD_WIN | MOD_SHIFT, VK_M.0 as u32);
        }
        if cfg.fancy_zones {
            let m = MOD_WIN | MOD_ALT;
            self.reg_hk(HK_SNAP_LEFT, m, VK_LEFT.0 as u32);
            self.reg_hk(HK_SNAP_RIGHT, m, VK_RIGHT.0 as u32);
            self.reg_hk(HK_SNAP_UP, m, VK_UP.0 as u32);
            self.reg_hk(HK_SNAP_DOWN, m, VK_DOWN.0 as u32);
            self.reg_hk(HK_SNAP_CENTER, m, VK_C.0 as u32);
            self.reg_hk(HK_SNAP_T1, m, VK_1.0 as u32);
            self.reg_hk(HK_SNAP_T2, m, VK_2.0 as u32);
            self.reg_hk(HK_SNAP_T3, m, VK_3.0 as u32);
        }

        self.config = cfg;
    }

    /// Handles a `WM_HOTKEY` ID if it belongs to PowerTools. Returns `true` if handled.
    pub fn handle_hotkey(&self, id: i32, dark_mode: bool, lang: UiLang) -> bool {
        let theme = glass_core::ThemeConfig {
            dark_mode,
            ..glass_core::ThemeConfig::default()
        };
        self.handle_hotkey_themed(id, &theme, lang)
    }

    /// Handles a `WM_HOTKEY` ID using the full [`glass_core::ThemeConfig`] design tokens.
    pub fn handle_hotkey_themed(
        &self,
        id: i32,
        theme: &glass_core::ThemeConfig,
        lang: UiLang,
    ) -> bool {
        let dark_mode = theme.dark_mode;
        match id {
            HK_ALWAYS_ON_TOP if self.config.always_on_top => {
                toggle_always_on_top(dark_mode, lang);
                true
            }
            HK_COLOR_PICKER if self.config.color_picker => {
                show_color_picker_themed(theme, lang);
                true
            }
            HK_WINDOW_HOPPER if self.config.window_hopper => {
                cycle_same_app_windows(dark_mode);
                true
            }
            HK_PLAIN_PASTE if self.config.plain_text_paste => {
                paste_plain_text(dark_mode);
                true
            }
            HK_SCREEN_RULER if self.config.screen_ruler => {
                show_screen_ruler_themed(theme, lang);
                true
            }
            HK_SNAP_LEFT if self.config.fancy_zones => {
                snap_active_window(SnapZone::LeftHalf, dark_mode, lang);
                true
            }
            HK_SNAP_RIGHT if self.config.fancy_zones => {
                snap_active_window(SnapZone::RightHalf, dark_mode, lang);
                true
            }
            HK_SNAP_UP if self.config.fancy_zones => {
                snap_active_window(SnapZone::TopHalf, dark_mode, lang);
                true
            }
            HK_SNAP_DOWN if self.config.fancy_zones => {
                snap_active_window(SnapZone::BottomHalf, dark_mode, lang);
                true
            }
            HK_SNAP_CENTER if self.config.fancy_zones => {
                snap_active_window(SnapZone::CenterFocus, dark_mode, lang);
                true
            }
            HK_SNAP_T1 if self.config.fancy_zones => {
                snap_active_window(SnapZone::LeftThird, dark_mode, lang);
                true
            }
            HK_SNAP_T2 if self.config.fancy_zones => {
                snap_active_window(SnapZone::CenterThird, dark_mode, lang);
                true
            }
            HK_SNAP_T3 if self.config.fancy_zones => {
                snap_active_window(SnapZone::RightThird, dark_mode, lang);
                true
            }
            _ => false,
        }
    }

    /// Evaluates Light Switch schedule; returns `Some(desired_dark_mode)` if a theme switch is needed.
    pub fn check_light_switch(&self, current_dark_mode: bool) -> Option<bool> {
        if !self.config.light_switch {
            return None;
        }
        let desired = light_switch_current_dark(
            self.config.light_switch_day_hour,
            self.config.light_switch_night_hour,
        );
        if desired != current_dark_mode {
            Some(desired)
        } else {
            None
        }
    }
}

impl Drop for PowerToolsManager {
    fn drop(&mut self) {
        self.unregister_all();
        set_awake_enabled(false);
        set_grab_move_enabled(false);
        destroy_hud_toast();
    }
}
