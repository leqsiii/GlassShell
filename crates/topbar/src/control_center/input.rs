//! Hit testing, sliders under the cursor and clicks.

use super::*;

impl ControlCenterState {
    pub(super) fn hit_test(&self, x: f32, y: f32) -> Option<CcHitTarget> {
        let layout = self.compute_layout();
        if let Some(r) = layout.media_pill_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaSourcePill);
            }
        }
        if let Some(r) = layout.media_prev_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaPrev);
            }
        }
        if let Some(r) = layout.media_play_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaPlayPause);
            }
        }
        if let Some(r) = layout.media_next_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaNext);
            }
        }
        if let Some(r) = layout.media_open_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaOpen);
            }
        }
        if let Some(r) = layout.media_info_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaFocus);
            }
        }
        if let Some(r) = layout.media_art_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaFocus);
            }
        }

        for &(primary, secondary, r, _) in &layout.tiles {
            if rect_contains(r, x, y) {
                if let Some(sec) = secondary {
                    if x >= r.left + (r.right - r.left) * 0.62 {
                        return Some(sec);
                    }
                }
                return Some(primary);
            }
        }
        for &(p_idx, r) in &layout.pager_dots {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::PageDot(p_idx));
            }
        }
        if let Some(r) = layout.subpage_back_rect {
            if rect_contains(r, x, y) {
                return Some(match self.view {
                    CcView::StudioEffects => CcHitTarget::StudioBack,
                    CcView::NightLight => CcHitTarget::NlBack,
                    CcView::Customize => CcHitTarget::CustomizeBack,
                    _ => CcHitTarget::A11yBack,
                });
            }
        }
        if let Some((ht, r)) = layout.subpage_gear_rect {
            if rect_contains(r, x, y) {
                return Some(ht);
            }
        }
        if let Some(r) = layout.customize_reset_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::CustomizeReset);
            }
        }
        for row in &layout.customize_rows {
            match row.kind {
                CcCustomizeRowKind::Tile {
                    idx,
                    grip_rect,
                    toggle_rect,
                    ..
                } => {
                    if rect_contains(grip_rect, x, y) {
                        return Some(CcHitTarget::CustomizeGrip(idx));
                    }
                    if rect_contains(toggle_rect, x, y) || rect_contains(row.row_rect, x, y) {
                        return Some(CcHitTarget::CustomizeToggleTile(idx));
                    }
                }
                CcCustomizeRowKind::AddApp => {
                    if rect_contains(row.row_rect, x, y) {
                        return Some(CcHitTarget::AddCustomApp);
                    }
                }
                CcCustomizeRowKind::CustomApp {
                    app_idx,
                    remove_rect,
                } => {
                    if rect_contains(remove_rect, x, y) {
                        return Some(CcHitTarget::CustomizeRemoveApp(app_idx));
                    }
                }
            }
        }
        for &(t, r) in &layout.subpage_rows {
            if rect_contains(r, x, y) {
                return Some(t);
            }
        }

        if layout.sliders_visible {
            if rect_contains(layout.bright_slider_rect, x, y) {
                return Some(CcHitTarget::BrightSlider);
            }
            if rect_contains(layout.display_drill_rect, x, y) {
                return Some(CcHitTarget::DisplayOpen);
            }
            if rect_contains(layout.mute_btn_rect, x, y) {
                return Some(CcHitTarget::MuteToggle);
            }
            if rect_contains(layout.vol_slider_rect, x, y) {
                return Some(CcHitTarget::VolumeSlider);
            }
            if rect_contains(layout.vol_mixer_rect, x, y) {
                return Some(CcHitTarget::VolumeMixer);
            }
        }
        for &(idx, btn_r, lbl_r) in &layout.custom_app_rects {
            if rect_contains(btn_r, x, y) || rect_contains(lbl_r, x, y) {
                return Some(CcHitTarget::CustomApp(idx));
            }
        }
        if let Some(r) = layout.add_app_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::AddCustomApp);
            }
        }
        if let Some(r) = layout.battery_pill_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::BatteryPill);
            }
        }
        if rect_contains(layout.edit_controls_rect, x, y) {
            return Some(CcHitTarget::EditControlsBtn);
        }
        if rect_contains(layout.power_btn_rect, x, y) {
            return Some(CcHitTarget::PowerBtn);
        }
        if rect_contains(layout.settings_btn_rect, x, y) {
            return Some(CcHitTarget::SettingsGear);
        }
        None
    }

    pub(super) fn focusable_rects(&self) -> Vec<(CcHitTarget, D2D_RECT_F)> {
        let layout = self.compute_layout();
        let mut v = Vec::new();
        if let Some(r) = layout.media_pill_rect {
            v.push((CcHitTarget::MediaSourcePill, r));
        }
        if let Some(r) = layout.media_prev_rect {
            v.push((CcHitTarget::MediaPrev, r));
        }
        if let Some(r) = layout.media_play_rect {
            v.push((CcHitTarget::MediaPlayPause, r));
        }
        if let Some(r) = layout.media_next_rect {
            v.push((CcHitTarget::MediaNext, r));
        }
        if let Some(r) = layout.media_open_rect {
            v.push((CcHitTarget::MediaOpen, r));
        }
        for &(primary, secondary, r, _) in &layout.tiles {
            if let Some(sec) = secondary {
                let split_x = r.left + (r.right - r.left) * 0.62;
                v.push((
                    primary,
                    D2D_RECT_F {
                        right: split_x,
                        ..r
                    },
                ));
                v.push((sec, D2D_RECT_F { left: split_x, ..r }));
            } else {
                v.push((primary, r));
            }
        }
        if let Some(r) = layout.subpage_back_rect {
            v.push((
                match self.view {
                    CcView::StudioEffects => CcHitTarget::StudioBack,
                    CcView::NightLight => CcHitTarget::NlBack,
                    CcView::Customize => CcHitTarget::CustomizeBack,
                    _ => CcHitTarget::A11yBack,
                },
                r,
            ));
        }
        if let Some((ht, r)) = layout.subpage_gear_rect {
            v.push((ht, r));
        }
        if let Some(r) = layout.customize_reset_rect {
            v.push((CcHitTarget::CustomizeReset, r));
        }
        for row in &layout.customize_rows {
            match row.kind {
                CcCustomizeRowKind::Tile {
                    idx, toggle_rect, ..
                } => v.push((CcHitTarget::CustomizeToggleTile(idx), toggle_rect)),
                CcCustomizeRowKind::AddApp => v.push((CcHitTarget::AddCustomApp, row.row_rect)),
                CcCustomizeRowKind::CustomApp {
                    app_idx,
                    remove_rect,
                } => v.push((CcHitTarget::CustomizeRemoveApp(app_idx), remove_rect)),
            }
        }
        for &(t, r) in &layout.subpage_rows {
            v.push((t, r));
        }
        if layout.sliders_visible {
            v.push((CcHitTarget::DisplayOpen, layout.display_drill_rect));
            v.push((CcHitTarget::MuteToggle, layout.mute_btn_rect));
            v.push((CcHitTarget::VolumeMixer, layout.vol_mixer_rect));
        }
        for &(idx, btn_r, _) in &layout.custom_app_rects {
            v.push((CcHitTarget::CustomApp(idx), btn_r));
        }
        if let Some(r) = layout.add_app_rect {
            v.push((CcHitTarget::AddCustomApp, r));
        }
        if let Some(r) = layout.battery_pill_rect {
            v.push((CcHitTarget::BatteryPill, r));
        }
        v.push((CcHitTarget::EditControlsBtn, layout.edit_controls_rect));
        v.push((CcHitTarget::PowerBtn, layout.power_btn_rect));
        v.push((CcHitTarget::SettingsGear, layout.settings_btn_rect));
        v
    }

    pub(super) fn set_brightness_from_x(&mut self, x: f32) {
        let BrightnessState::Supported(prev) = self.snap.brightness_state else {
            return;
        };
        let r = self.compute_layout().bright_slider_rect;
        let v = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
        if crossed_slider_detent(prev, v) {
            trigger_haptic(HapticCue::SliderDetent);
        }
        self.snap.brightness_state = BrightnessState::Supported(v);
        self.bright_disp = v;
        set_ddc_brightness(v);
        self.render();
    }

    pub(super) fn set_volume_from_x(&mut self, x: f32) {
        let prev = self.snap.volume;
        let r = self.compute_layout().vol_slider_rect;
        let v = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
        if crossed_slider_detent(prev, v) {
            trigger_haptic(HapticCue::SliderDetent);
        }
        self.snap.volume = v;
        self.vol_disp = v;
        if v > 0.005 && self.snap.muted {
            self.snap.muted = false;
            toggle_master_mute();
        }
        set_master_volume(v);
        self.render();
    }

    pub(super) fn set_night_light_strength_from_x(&mut self, x: f32, force_write: bool) {
        let layout = self.compute_layout();
        let Some(&(_, r)) = layout
            .subpage_rows
            .iter()
            .find(|(t, _)| *t == CcHitTarget::NlStrengthSlider)
        else {
            return;
        };
        let v = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
        self.apply_night_light_strength(v, force_write);
    }

    pub(super) fn wrote_night_light_recently(&self) -> bool {
        self.last_nl_write
            .is_some_and(|at| at.elapsed() < NIGHT_LIGHT_KEEP)
    }

    /// Follows Night light that was switched in Windows Settings or by its own schedule.
    pub(super) fn sync_night_light(&mut self) {
        if self.closed || self.closing || self.wrote_night_light_recently() {
            return;
        }
        let Some(on) = is_night_light_enabled() else {
            return;
        };
        if on != self.snap.night_light_enabled {
            self.snap.night_light_enabled = on;
            self.mark_animating();
        }
    }

    pub(super) fn apply_night_light_strength(&mut self, v: f32, _force_write: bool) {
        let clamped = v.clamp(0.0, 1.0);
        let auto_enable = clamped > 0.01;
        if auto_enable && !self.snap.night_light_enabled {
            self.snap.night_light_enabled = true;
        }
        self.snap.night_light_strength = clamped;
        self.snap.night_light_kelvin = night_light_strength_to_kelvin(clamped);
        self.nl_strength_disp = clamped;
        self.last_nl_write = Some(Instant::now());
        submit_night_light_strength(clamped, auto_enable);
        self.mark_animating();
        self.render();
    }

    pub(super) fn toggle_theme_inline(&mut self) {
        let next_dark = !self.theme_cfg.dark_mode;
        // One picture over the whole screen dissolves; the panel must not fade a second time.
        let covered = glass_gfx::theme_fade::cover_for_popup();
        self.prev_tokens = self.effective_tokens();
        self.theme_cfg.dark_mode = next_dark;
        self.theme_cfg.mode = Some(if next_dark {
            glass_core::ThemeMode::Dark
        } else {
            glass_core::ThemeMode::Light
        });
        let backdrop = self.tokens.backdrop;
        self.tokens = DesignTokens::over_backdrop(&self.theme_cfg, backdrop);
        self.theme_morph = if self.tokens.motion.enabled && !covered {
            0.0
        } else {
            1.0
        };
        self.theme_icon_spin = if self.tokens.motion.enabled { 1.0 } else { 0.0 };
        if let Some(ref bd) = self.backdrop {
            bd.set_dark_mode(self.tokens.dark);
        }
        // Defer external theme callback until after CC_STATE RefCell borrow is released.
        self.pending_theme_live = Some(next_dark);
        self.mark_animating();
        self.render();
    }

    pub(super) fn effective_tokens(&self) -> DesignTokens {
        let raw = self.theme_morph.clamp(0.0, 1.0);
        if raw >= 0.999 {
            return self.tokens;
        }
        // Smooth ease-out cubic morph between previous and target theme tokens
        let f = 1.0 - (1.0 - raw).powi(3);
        let lc = |a: D2D1_COLOR_F, b: D2D1_COLOR_F| D2D1_COLOR_F {
            r: a.r + (b.r - a.r) * f,
            g: a.g + (b.g - a.g) * f,
            b: a.b + (b.b - a.b) * f,
            a: a.a + (b.a - a.a) * f,
        };
        let p = &self.prev_tokens;
        let t = &self.tokens;
        let mut out = *t;
        out.surface_elevated = lc(p.surface_elevated, t.surface_elevated);
        out.surface_glass = lc(p.surface_glass, t.surface_glass);
        out.surface_idle = lc(p.surface_idle, t.surface_idle);
        out.surface_hover = lc(p.surface_hover, t.surface_hover);
        out.control_pressed = lc(p.control_pressed, t.control_pressed);
        out.card = lc(p.card, t.card);
        out.card_top = lc(p.card_top, t.card_top);
        out.card_hover = lc(p.card_hover, t.card_hover);
        out.bg = lc(p.bg, t.bg);
        out.border = lc(p.border, t.border);
        out.rim = lc(p.rim, t.rim);
        out.specular_top = lc(p.specular_top, t.specular_top);
        out.specular_bottom = lc(p.specular_bottom, t.specular_bottom);
        out.pill_glass_bg = lc(p.pill_glass_bg, t.pill_glass_bg);
        out.pill_glass_border = lc(p.pill_glass_border, t.pill_glass_border);
        out.separator = lc(p.separator, t.separator);
        out.divider = lc(p.divider, t.divider);
        out.text = lc(p.text, t.text);
        out.text_secondary = lc(p.text_secondary, t.text_secondary);
        out.text_inverse = lc(p.text_inverse, t.text_inverse);
        out.muted = lc(p.muted, t.muted);
        out.accent = lc(p.accent, t.accent);
        out.accent_soft = lc(p.accent_soft, t.accent_soft);
        out
    }

    pub(super) fn handle_click(&mut self, x: f32, y: f32, right_click: bool) {
        let Some(target) = self.hit_test(x, y) else {
            return;
        };
        let hwnd_raw = self.hwnd.0 as isize;
        match target {
            CcHitTarget::MediaSourcePill => {
                if self.snap.media_sessions.len() > 1 {
                    self.media_idx = (self.media_idx + 1) % self.snap.media_sessions.len();
                    self.render();
                } else if let Some(s) = self.snap.media_sessions.get(self.media_idx) {
                    let src = s.info.source_app.clone();
                    let title = s.info.title.clone();
                    focus_media_source_window(&src, &title);
                }
            }
            CcHitTarget::MediaFocus | CcHitTarget::MediaOpen => {
                if let Some(s) = self.snap.media_sessions.get(self.media_idx) {
                    let src = s.info.source_app.clone();
                    let title = s.info.title.clone();
                    focus_media_source_window(&src, &title);
                }
            }
            CcHitTarget::MediaPrev | CcHitTarget::MediaPlayPause | CcHitTarget::MediaNext => {
                let Some(s) = self.snap.media_sessions.get_mut(self.media_idx) else {
                    return;
                };
                let allowed = match target {
                    CcHitTarget::MediaPrev => s.info.prev_enabled,
                    CcHitTarget::MediaPlayPause => s.info.play_pause_enabled,
                    _ => s.info.next_enabled,
                };
                if !allowed {
                    return;
                }
                let src = s.info.source_app.clone();
                let cmd = match target {
                    CcHitTarget::MediaPrev => MediaControlCmd::Previous,
                    CcHitTarget::MediaPlayPause => {
                        s.info.is_playing = !s.info.is_playing;
                        MediaControlCmd::TogglePlayPause
                    }
                    _ => MediaControlCmd::Next,
                };
                self.render();
                control_media_session_async(&src, cmd);
                submit_cc_op(CcOpKey::MediaRefresh, CcOp::MediaRefresh(hwnd_raw));
            }
            CcHitTarget::WifiToggle => {
                if right_click || !self.snap.wifi_has_adapter {
                    self.close_with_action(ControlCenterAction::OpenWifi);
                    return;
                }
                let next = !self.snap.wifi_on;
                self.snap.wifi_on = next;
                trigger_haptic(HapticCue::Toggle);
                if !next {
                    self.snap.wifi_connected = false;
                } else {
                    self.snap.airplane_mode = false;
                }
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::WifiRadio, CcOp::WifiRadio(hwnd_raw, next));
            }
            CcHitTarget::WifiOpen => self.close_with_action(ControlCenterAction::OpenWifi),
            CcHitTarget::BtToggle => {
                if right_click || !self.snap.bt_available {
                    self.close_with_action(ControlCenterAction::OpenBluetooth);
                    return;
                }
                let next = !self.snap.bt_on;
                self.snap.bt_on = next;
                trigger_haptic(HapticCue::Toggle);
                if !next {
                    self.snap.bt_connected_name = None;
                } else {
                    self.snap.airplane_mode = false;
                }
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::BtRadio, CcOp::BtRadio(hwnd_raw, next));
            }
            CcHitTarget::BtOpen => self.close_with_action(ControlCenterAction::OpenBluetooth),
            CcHitTarget::StudioEffects => {
                if right_click {
                    open_camera_settings();
                    return;
                }
                self.view = CcView::StudioEffects;
                self.last_subview = CcView::StudioEffects;
                self.hovered_target = None;
                self.view_spring.config = glass_gfx::morph_spring(true);
                self.view_spring.set_target(1.0);
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::Airplane => {
                if right_click {
                    open_airplane_mode_settings();
                    return;
                }
                let enable_airplane = !self.snap.airplane_mode;
                self.snap.airplane_mode = enable_airplane;
                trigger_haptic(HapticCue::Toggle);
                if enable_airplane {
                    self.snap.wifi_on = false;
                    self.snap.wifi_connected = false;
                    self.snap.bt_on = false;
                    self.snap.bt_connected_name = None;
                } else if self.snap.wifi_has_adapter {
                    self.snap.wifi_on = true;
                }
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::Airplane, CcOp::Airplane(hwnd_raw, enable_airplane));
            }
            CcHitTarget::Accessibility => {
                if right_click {
                    open_accessibility_settings();
                    return;
                }
                self.view = CcView::Accessibility;
                self.last_subview = CcView::Accessibility;
                self.hovered_target = None;
                self.view_spring.config = glass_gfx::morph_spring(true);
                self.view_spring.set_target(1.0);
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::EnergySaver => {
                if right_click {
                    open_battery_saver_settings();
                    return;
                }
                let next = !self.snap.energy_saver;
                self.snap.energy_saver = next;
                trigger_haptic(HapticCue::Toggle);
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::EnergySaver, CcOp::EnergySaver(hwnd_raw, next));
            }
            // The Store package cannot switch Night light, so both halves of the tile lead to Windows.
            CcHitTarget::NightLight | CcHitTarget::NightLightOpen
                if glass_win_shell::package::is_packaged() =>
            {
                open_night_light();
            }
            CcHitTarget::NightLight => {
                if right_click {
                    self.view = CcView::NightLight;
                    self.last_subview = CcView::NightLight;
                    self.hovered_target = None;
                    self.view_spring.config = glass_gfx::morph_spring(true);
                    self.view_spring.set_target(1.0);
                    self.sync_layout_size();
                    self.mark_animating();
                    self.render();
                    return;
                }
                let next = !self.snap.night_light_enabled;
                self.snap.night_light_enabled = next;
                self.last_nl_write = Some(Instant::now());
                trigger_haptic(HapticCue::Toggle);
                self.snap.night_light_supported = true;
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::NightLight, CcOp::NightLight(hwnd_raw, next));
            }
            CcHitTarget::NightLightOpen => {
                self.view = CcView::NightLight;
                self.last_subview = CcView::NightLight;
                self.hovered_target = None;
                self.view_spring.config = glass_gfx::morph_spring(true);
                self.view_spring.set_target(1.0);
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            // Windows offers no way to switch or read it, so the tile leads there.
            CcHitTarget::FocusDnd => open_focus_assist(),
            CcHitTarget::Hotspot => {
                if right_click || !self.snap.hotspot_supported {
                    open_hotspot_settings();
                    return;
                }
                let next = !self.snap.hotspot_enabled;
                self.snap.hotspot_enabled = next;
                trigger_haptic(HapticCue::Toggle);
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::Hotspot, CcOp::Hotspot(hwnd_raw, next));
            }
            CcHitTarget::Projection | CcHitTarget::ProjectionOpen => {
                self.close_with_action(ControlCenterAction::OpenProjection)
            }
            CcHitTarget::ThemeToggle => {
                trigger_haptic(HapticCue::Toggle);
                self.toggle_theme_inline();
            }
            CcHitTarget::Awake => {
                let next = !self.snap.awake;
                self.snap.awake = next;
                trigger_haptic(HapticCue::Toggle);
                set_awake_enabled(next);
                self.mark_animating();
                self.render();
            }
            CcHitTarget::PageDot(idx) => {
                let p_count = page_count_for_hw(&self.cc_cfg, self.hw_flags());
                if idx < p_count && self.page != idx {
                    self.page = idx;
                    self.page_spring.config = glass_gfx::morph_spring(true);
                    self.page_spring.set_target(idx as f32);
                    self.mark_animating();
                    self.render();
                }
            }
            CcHitTarget::BrightSlider | CcHitTarget::VolumeSlider => {}
            CcHitTarget::DisplayOpen => self.close_with_action(ControlCenterAction::OpenDisplay),
            CcHitTarget::MuteToggle => {
                self.snap.muted = !self.snap.muted;
                trigger_haptic(HapticCue::Toggle);
                toggle_master_mute();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::VolumeMixer => self.close_with_action(ControlCenterAction::OpenSound),
            CcHitTarget::BatteryPill => self.close_with_action(ControlCenterAction::OpenBattery),
            CcHitTarget::EditControlsBtn => {
                if self.view == CcView::Customize {
                    self.view = CcView::Main;
                    self.view_spring.config = glass_gfx::morph_spring(false);
                    self.view_spring.set_target(0.0);
                } else {
                    self.view = CcView::Customize;
                    self.last_subview = CcView::Customize;
                    self.customize_scroll = 0;
                    self.view_spring.config = glass_gfx::morph_spring(true);
                    self.view_spring.set_target(1.0);
                }
                self.hovered_target = None;
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::CustomizeGrip(_) => {}
            CcHitTarget::CustomApp(idx) => {
                if right_click {
                    if idx < self.cc_cfg.custom_apps.len() {
                        self.cc_cfg.custom_apps.remove(idx);
                        self.rebuild_custom_app_icons();
                        self.sync_layout_size();
                        self.mark_animating();
                        self.render();
                    }
                } else if let Some(app) = self.cc_cfg.custom_apps.get(idx) {
                    let p = app.path.clone();
                    let a = app.args.clone();
                    launch_app(&p, &a);
                    self.request_close();
                }
            }
            CcHitTarget::AddCustomApp => {
                // Handled outside the CC_STATE RefCell borrow right after WndProc exits borrow.
                self.in_file_dialog = true;
                self.pending_pick_app = true;
            }
            CcHitTarget::CustomizeReset => {
                let saved_apps = self.cc_cfg.custom_apps.clone();
                self.cc_cfg = ControlCenterConfig::default();
                self.cc_cfg.custom_apps = saved_apps;
                self.page = 0;
                self.page_spring.set_target(0.0);
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::CustomizeToggleTile(idx) => {
                let order = self.cc_cfg.normalized_tile_order();
                if let Some(id) = order.get(idx) {
                    self.cc_cfg.toggle_tile_visibility(id);
                    let max_p = page_count_for_hw(&self.cc_cfg, self.hw_flags()).saturating_sub(1);
                    if self.page > max_p {
                        self.page = max_p;
                        self.page_spring.set_target(self.page as f32);
                    }
                    self.sync_layout_size();
                    self.mark_animating();
                    self.render();
                }
            }
            CcHitTarget::CustomizeMoveTileUp(idx) => {
                let order = self.cc_cfg.normalized_tile_order();
                if let Some(id) = order.get(idx) {
                    self.cc_cfg.move_tile(id, -1);
                    self.render();
                }
            }
            CcHitTarget::CustomizeMoveTileDown(idx) => {
                let order = self.cc_cfg.normalized_tile_order();
                if let Some(id) = order.get(idx) {
                    self.cc_cfg.move_tile(id, 1);
                    self.render();
                }
            }
            CcHitTarget::CustomizeRemoveApp(idx) => {
                if idx < self.cc_cfg.custom_apps.len() {
                    self.cc_cfg.custom_apps.remove(idx);
                    self.rebuild_custom_app_icons();
                    self.sync_layout_size();
                    self.mark_animating();
                    self.render();
                }
            }
            CcHitTarget::PowerBtn => self.close_with_action(ControlCenterAction::OpenPowerMenu),
            CcHitTarget::SettingsGear => self.close_with_action(ControlCenterAction::OpenSettings),
            CcHitTarget::A11yBack
            | CcHitTarget::StudioBack
            | CcHitTarget::NlBack
            | CcHitTarget::CustomizeBack => {
                self.view = CcView::Main;
                self.hovered_target = None;
                self.view_spring.config = glass_gfx::morph_spring(false);
                self.view_spring.set_target(0.0);
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::NlToggle => {
                let next = !self.snap.night_light_enabled;
                self.snap.night_light_enabled = next;
                self.last_nl_write = Some(Instant::now());
                trigger_haptic(HapticCue::Toggle);
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::NightLight, CcOp::NightLight(hwnd_raw, next));
            }
            CcHitTarget::NlStrengthSlider => {}
            CcHitTarget::NlPresetSubtle => {
                self.apply_night_light_strength(0.30, true);
            }
            CcHitTarget::NlPresetBalanced => {
                self.apply_night_light_strength(0.55, true);
            }
            CcHitTarget::NlPresetWarm => {
                self.apply_night_light_strength(0.85, true);
            }
            CcHitTarget::NlOpenWindowsSettings => {
                open_night_light();
            }
            CcHitTarget::A11yMagnifier => {
                self.snap.a11y_magnifier = !self.snap.a11y_magnifier;
                self.render();
                submit_cc_op(
                    CcOpKey::A11yMagnifier,
                    CcOp::Toggle(hwnd_raw, CcOpKey::A11yMagnifier),
                );
            }
            CcHitTarget::A11yColorFilters => {
                if right_click || !color_filters_switchable() {
                    open_color_filters_settings();
                    return;
                }
                self.snap.color_filters_enabled = !self.snap.color_filters_enabled;
                self.render();
                submit_cc_op(
                    CcOpKey::A11yColorFilters,
                    CcOp::Toggle(hwnd_raw, CcOpKey::A11yColorFilters),
                );
            }
            CcHitTarget::A11yCaptions => {
                if right_click {
                    open_captions_settings();
                    return;
                }
                self.snap.a11y_captions = !self.snap.a11y_captions;
                self.render();
                submit_cc_op(
                    CcOpKey::A11yCaptions,
                    CcOp::Toggle(hwnd_raw, CcOpKey::A11yCaptions),
                );
            }
            CcHitTarget::A11yHighContrast => {
                if right_click {
                    open_high_contrast_settings();
                    return;
                }
                self.snap.a11y_high_contrast = !self.snap.a11y_high_contrast;
                self.render();
                submit_cc_op(
                    CcOpKey::A11yHighContrast,
                    CcOp::Toggle(hwnd_raw, CcOpKey::A11yHighContrast),
                );
            }
            CcHitTarget::A11yNarrator => {
                if right_click {
                    open_narrator_settings();
                    return;
                }
                self.snap.a11y_narrator = !self.snap.a11y_narrator;
                self.render();
                submit_cc_op(
                    CcOpKey::A11yNarrator,
                    CcOp::Toggle(hwnd_raw, CcOpKey::A11yNarrator),
                );
            }
            CcHitTarget::A11yOsk => {
                self.snap.a11y_osk = !self.snap.a11y_osk;
                self.render();
                submit_cc_op(CcOpKey::A11yOsk, CcOp::Toggle(hwnd_raw, CcOpKey::A11yOsk));
            }
            CcHitTarget::A11yAllSettings => open_accessibility_settings(),
            CcHitTarget::StudioMicMute => {
                self.snap.mic_muted = !self.snap.mic_muted;
                self.render();
                submit_cc_op(
                    CcOpKey::StudioMicMute,
                    CcOp::Toggle(hwnd_raw, CcOpKey::StudioMicMute),
                );
            }
            CcHitTarget::StudioOpenCamera => open_camera_app(),
            CcHitTarget::StudioCameraSettings => open_camera_settings(),
        }
    }
}
