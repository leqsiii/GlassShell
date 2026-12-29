use glass_core::{SurfaceRole, ThemeConfig, R_COMPACT, TOOLTIP_ALPHA_DARK, TOOLTIP_ALPHA_LIGHT};
use glass_gfx::{
    clamp_popup_rect_in_work_area, draw_frost_edge, draw_specular_rim, monitor_from_point,
    os_backdrop_tier, tooltip_text_rect, tooltip_width, DesignTokens, FontWeight, GfxSurface,
    GlassBackdropWindow, OsBackdropTier, PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign,
};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, RegisterClassExW, SetWindowPos,
    ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

struct TooltipWindow {
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: Option<GfxSurface>,
    dpi: f32,
    visible: bool,
    last_text: String,
    last_dark: bool,
    last_pos: (i32, i32),
    width_dip: f32,
    height_dip: f32,
    line_h: f32,
    lines: Vec<String>,
    tokens: DesignTokens,
    /// Pixel size the swapchain was created with.
    size_px: (i32, i32),
}

thread_local! {
    static TOOLTIP_REG: RefCell<bool> = const { RefCell::new(false) };
    static TOOLTIP: RefCell<Option<TooltipWindow>> = const { RefCell::new(None) };
}

fn tooltip_radius(tokens: &DesignTokens, height_dip: f32) -> f32 {
    (R_COMPACT * tokens.radii.scale).clamp(6.0, ((height_dip - 1.0) * 0.5).max(6.0))
}

fn render_tooltip_frame(tt: &TooltipWindow) {
    let Some(ref surface) = tt.surface else {
        return;
    };
    let tokens = &tt.tokens;
    // Reuse SHARED_GFX `font_cache` via `surface.create_font_ex` (zero COM allocation on repeat shows).
    let Ok(font) = surface.create_font_ex(
        tokens.typography.secondary.clamp(11.0, 14.5),
        FontWeight::Medium,
        TextAlign::Center,
        false,
    ) else {
        return;
    };
    let radius = tooltip_radius(tokens, tt.height_dip);
    let base_fill = if tokens.effects.high_contrast || !tokens.effects.blur_enabled {
        tokens.popover_bg
    } else {
        let mut c = tokens.popover_glass();
        c.a = if tokens.dark {
            TOOLTIP_ALPHA_DARK
        } else {
            TOOLTIP_ALPHA_LIGHT
        };
        c
    };

    let frame = surface.begin_frame_guard();
    unsafe {
        let ctx = &surface.d2d_ctx;
        if let (Ok(bg_b), Ok(text_b)) = (
            surface.get_or_create_brush(base_fill),
            surface.get_or_create_brush(tokens.text),
        ) {
            let outer_rect = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: tt.width_dip - 0.5,
                bottom: tt.height_dip - 0.5,
            };
            let outer = D2D1_ROUNDED_RECT {
                rect: outer_rect,
                radiusX: radius,
                radiusY: radius,
            };
            ctx.FillRoundedRectangle(&outer, &bg_b);
            if tokens.dark || tokens.effects.high_contrast {
                draw_specular_rim(surface, outer_rect, radius, tokens, 0.85);
            } else {
                draw_frost_edge(surface, outer_rect, radius, tokens, 1.0);
            }

            let top_pad = (tt.height_dip - tt.lines.len().max(1) as f32 * tt.line_h) * 0.5;
            for (i, ln) in tt.lines.iter().enumerate() {
                let top = top_pad + i as f32 * tt.line_h;
                surface.draw_text_single_line_centered_ellipsis(
                    ln,
                    &font,
                    tooltip_text_rect(D2D_RECT_F {
                        left: 0.0,
                        top,
                        right: tt.width_dip,
                        bottom: top + tt.line_h,
                    }),
                    &text_b,
                );
            }
        }
    }
    // No other frame follows: a dropped one would leave the words of the previous control.
    if let Err(e) = frame.finish_always_shown(surface) {
        glass_core::logging::log_once(
            glass_core::config::LogLevel::Warn,
            "topbar",
            &format!("tray tooltip: frame failed: {e}"),
        );
    }
}

unsafe extern "system" fn tooltip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if msg == glass_gfx::WM_APP_GFX_DEVICE_LOST {
            TOOLTIP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let Some(ref mut surface) = st.surface {
                            if surface.recover_from_device_loss(hwnd, "topbar") {
                                render_tooltip_frame(st);
                            }
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

fn ensure_tooltip_window(blur_enabled: bool, dark_mode: bool) -> bool {
    TOOLTIP.with(|cell| {
        if cell.borrow().is_some() {
            return true;
        }
        unsafe {
            let Ok(hinstance) = GetModuleHandleW(None) else {
                return false;
            };
            TOOLTIP_REG.with(|reg| {
                if !*reg.borrow() {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(tooltip_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellTrayTooltip"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc);
                    *reg.borrow_mut() = true;
                }
            });

            let Ok(hwnd) = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST,
                w!("GlassShellTrayTooltip"),
                w!(""),
                WS_POPUP,
                0,
                0,
                160,
                32,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return false;
            };
            let (comp_blur, backdrop) = match os_backdrop_tier() {
                OsBackdropTier::Win11RoundedBlur if blur_enabled => {
                    match RoundedBlurBackdrop::new(hwnd, SurfaceRole::FloatingPopover.blur_dip()) {
                        Ok(cb) => (Some(cb), None),
                        Err(_) => (
                            None,
                            GlassBackdropWindow::new_with_blur(dark_mode, blur_enabled),
                        ),
                    }
                }
                OsBackdropTier::Win10ClippedGlass if blur_enabled => {
                    (None, GlassBackdropWindow::new_with_blur(dark_mode, true))
                }
                _ => (None, None),
            };
            *cell.borrow_mut() = Some(TooltipWindow {
                hwnd,
                comp_blur,
                backdrop,
                surface: None,
                dpi: 96.0,
                visible: false,
                last_text: String::new(),
                last_dark: dark_mode,
                last_pos: (0, 0),
                width_dip: 160.0,
                height_dip: 32.0,
                line_h: 17.5,
                lines: Vec::new(),
                tokens: DesignTokens::from_theme(&ThemeConfig {
                    dark_mode,
                    ..ThemeConfig::default()
                }),
                size_px: (160, 32),
            });
            true
        }
    })
}

/// Shows a crisp non-activating floating Windows-style tooltip for a hovered system tray icon.
pub fn show_tray_tooltip(anchor_x_px: i32, top_y_px: i32, text: &str, dark_mode: bool) {
    let theme = ThemeConfig {
        dark_mode,
        ..ThemeConfig::default()
    };
    show_tray_tooltip_themed(anchor_x_px, top_y_px, text, &theme);
}

/// Strips trailing numeric technical IDs or counters in parentheses/brackets
/// (e.g. `"Telegram Desktop (19982)"` -> `"Telegram Desktop"`) while preserving
/// human-readable parentheticals such as `"App (64-bit)"` or `"Wi-Fi (5 GHz)"`.
pub fn sanitize_tray_tooltip(raw: &str) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    for line in raw.lines().take(5) {
        let mut s = line.trim();
        loop {
            let trimmed = strip_trailing_numeric_group(s);
            if trimmed.len() == s.len() {
                break;
            }
            s = trimmed;
        }
        if !s.is_empty() {
            out_lines.push(s.to_string());
        }
    }
    out_lines.join("\n")
}

fn strip_trailing_numeric_group(s: &str) -> &str {
    let (open, close) = if s.ends_with(')') {
        ('(', ')')
    } else if s.ends_with(']') {
        ('[', ']')
    } else {
        return s;
    };
    let Some(open_idx) = s.rfind(open) else {
        return s;
    };
    let prefix = s[..open_idx].trim_end();
    if prefix.is_empty() {
        return s;
    }
    let inside = s[open_idx + 1..s.len() - close.len_utf8()].trim();
    if !inside.is_empty()
        && inside
            .chars()
            .all(|c| c.is_ascii_digit() || c == '+' || c == ',' || c == ' ')
        && inside.chars().any(|c| c.is_ascii_digit())
    {
        prefix
    } else {
        s
    }
}

/// Theme-aware variant of `show_tray_tooltip` using centralized `DesignTokens`.
pub fn show_tray_tooltip_themed(anchor_x_px: i32, top_y_px: i32, text: &str, theme: &ThemeConfig) {
    show_tray_tooltip_inner(anchor_x_px, top_y_px, text, theme, false);
}

/// Shows a tooltip anchored to a control *inside* an active modal flyout (e.g. Sound route pill
/// or System Tray overflow cell) without being suppressed by the flyout's own modal guard.
pub fn show_flyout_tooltip_themed(
    anchor_x_px: i32,
    top_y_px: i32,
    text: &str,
    theme: &ThemeConfig,
) {
    show_tray_tooltip_inner(anchor_x_px, top_y_px, text, theme, true);
}

fn show_tray_tooltip_inner(
    anchor_x_px: i32,
    top_y_px: i32,
    text: &str,
    theme: &ThemeConfig,
    allow_over_modal: bool,
) {
    // Never float a TopBar tray tooltip on top of an active menu, flyout, or popover.
    if !allow_over_modal && glass_gfx::active_modal_hwnd() != 0 {
        hide_tray_tooltip();
        return;
    }
    let dark_mode = theme.dark_mode;
    let tokens = DesignTokens::from_theme(theme);
    let clean_owned = sanitize_tray_tooltip(text);
    let clean = clean_owned.as_str();
    if clean.is_empty() {
        hide_tray_tooltip();
        return;
    }
    if !ensure_tooltip_window(tokens.effects.blur_enabled, dark_mode) {
        return;
    }

    TOOLTIP.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return;
        };
        let Some(tt) = guard.as_mut() else {
            return;
        };
        if tt.visible
            && tt.last_text == clean
            && tt.last_dark == dark_mode
            && (tt.last_pos.0 - anchor_x_px).abs() <= 4
            && (tt.last_pos.1 - top_y_px).abs() <= 4
        {
            return;
        }

        let lines: Vec<String> = clean.lines().take(5).map(|s| s.to_string()).collect();
        let mon = monitor_from_point(POINT {
            x: anchor_x_px,
            y: top_y_px,
        });
        let dpi = mon.dpi;
        tt.dpi = dpi;
        if tt.surface.is_none() {
            let Ok(surface) = GfxSurface::new(tt.hwnd, 160, 32, dpi) else {
                return;
            };
            tt.surface = Some(surface);
            tt.size_px = (160, 32);
        }
        let Some(ref mut surface) = tt.surface else {
            return;
        };
        // Reuse SHARED_GFX `font_cache` via `surface.create_font_ex`.
        let Ok(font) = surface.create_font_ex(
            tokens.typography.secondary.clamp(11.0, 14.5),
            FontWeight::Medium,
            TextAlign::Center,
            false,
        ) else {
            return;
        };

        let mut max_line_w = 0.0_f32;
        for ln in &lines {
            let w = surface.measure_text_width(ln, &font);
            if w > max_line_w {
                max_line_w = w;
            }
        }
        if lines.is_empty() {
            if let Some(ref mut cb) = tt.comp_blur {
                cb.set_opacity(0.0);
                cb.set_visible(false);
            }
            if let Some(ref bd) = tt.backdrop {
                bd.hide();
            }
            unsafe {
                let _ = ShowWindow(tt.hwnd, SW_HIDE);
            }
            tt.visible = false;
            return;
        }
        let line_h = 17.5_f32;
        let height_dip = (lines.len().max(1) as f32 * line_h + 12.0).clamp(28.0, 112.0);
        let radius_dip = tooltip_radius(&tokens, height_dip);

        let w_px = (tooltip_width(max_line_w, height_dip) * dpi / 96.0).ceil() as i32;
        let width_dip = w_px as f32 * 96.0 / dpi;
        let h_px = (height_dip * dpi / 96.0).round() as i32;
        let margin_px = (8.0 * dpi / 96.0).round() as i32;
        let (x_px, y_px, _, _) = clamp_popup_rect_in_work_area(
            anchor_x_px,
            top_y_px,
            w_px,
            h_px,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );

        // A swapchain per pixel size, never `ResizeBuffers`: a resized one showed the
        // text squeezed into the new window.
        if tt.size_px != (w_px, h_px) {
            tt.surface = None;
        }
        if tt.surface.is_none() {
            let Ok(surface) = GfxSurface::new(tt.hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi)
            else {
                glass_core::logging::log_once(
                    glass_core::config::LogLevel::Warn,
                    "topbar",
                    "tray tooltip: surface creation failed",
                );
                return;
            };
            tt.surface = Some(surface);
            tt.size_px = (w_px, h_px);
        }

        // Shown at once (DESIGN.md §2): Present() D2D content before showing the blur HWND.
        tt.width_dip = width_dip;
        tt.height_dip = height_dip;
        tt.line_h = line_h;
        tt.lines = lines;
        // A shown tooltip would read itself, so it keeps the reading it was opened with.
        tt.tokens = if tt.visible {
            DesignTokens::over_backdrop(theme, tt.tokens.backdrop)
        } else {
            DesignTokens::sampled(theme, x_px, y_px, w_px, h_px)
        };
        render_tooltip_frame(tt);

        let want_blur = tt.tokens.effects.blur_enabled && !tt.tokens.effects.high_contrast;
        match os_backdrop_tier() {
            OsBackdropTier::Win11RoundedBlur if want_blur => {
                tt.backdrop = None;
                if tt.comp_blur.is_none() {
                    tt.comp_blur =
                        RoundedBlurBackdrop::new(tt.hwnd, SurfaceRole::FloatingPopover.blur_dip())
                            .ok();
                }
                if let Some(ref mut cb) = tt.comp_blur {
                    let scale_dpi = (dpi / 96.0).max(1.0);
                    cb.set_dark(tt.tokens.dark);
                    cb.update_pill_opacity(
                        0.5 * scale_dpi,
                        0.5 * scale_dpi,
                        ((width_dip - 1.0) * scale_dpi).max(1.0),
                        ((height_dip - 1.0) * scale_dpi).max(1.0),
                        (radius_dip * scale_dpi).max(1.0),
                        1.0,
                    );
                } else if tt.backdrop.is_none() {
                    tt.backdrop = GlassBackdropWindow::new_with_blur(tt.tokens.dark, true);
                }
            }
            OsBackdropTier::Win10ClippedGlass if want_blur => {
                tt.comp_blur = None;
                if tt
                    .backdrop
                    .as_ref()
                    .map(|bd| !bd.is_blur_enabled())
                    .unwrap_or(true)
                {
                    tt.backdrop = GlassBackdropWindow::new_with_blur(tt.tokens.dark, true);
                } else if let Some(ref bd) = tt.backdrop {
                    bd.set_dark_mode(tt.tokens.dark);
                }
            }
            _ => {
                if let Some(ref mut cb) = tt.comp_blur {
                    cb.set_opacity(0.0);
                    cb.set_visible(false);
                }
                if let Some(ref bd) = tt.backdrop {
                    bd.hide();
                }
                tt.backdrop = None;
            }
        }

        if let Some(ref bd) = tt.backdrop {
            bd.sync_pair_rounded(
                tt.hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                (radius_dip * dpi / 96.0).round() as i32,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                true,
            );
        } else {
            unsafe {
                let _ = SetWindowPos(
                    tt.hwnd,
                    HWND_TOPMOST,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        tt.visible = true;
        tt.last_text = clean.to_string();
        tt.last_dark = dark_mode;
        tt.last_pos = (anchor_x_px, top_y_px);
    });
}

/// Hides the floating tray tooltip if visible.
pub fn hide_tray_tooltip() {
    TOOLTIP.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(tt) = guard.as_mut() {
                if tt.visible {
                    // Hide backdrop blur synchronously BEFORE hiding the tooltip HWND so zero ghost pill lingers.
                    if let Some(ref mut cb) = tt.comp_blur {
                        cb.set_opacity(0.0);
                        cb.set_visible(false);
                    }
                    if let Some(ref bd) = tt.backdrop {
                        bd.hide();
                    }
                    unsafe {
                        let _ = ShowWindow(tt.hwnd, SW_HIDE);
                    }
                    tt.visible = false;
                    tt.lines.clear();
                }
            }
        }
    });
}

/// Destroys the tooltip window cleanly on shutdown.
pub fn destroy_tray_tooltip() {
    TOOLTIP.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(mut tt) = guard.take() {
                tt.comp_blur = None;
                tt.backdrop = None;
                tt.surface = None;
                unsafe {
                    if !tt.hwnd.0.is_null() {
                        let _ = DestroyWindow(tt.hwnd);
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::sanitize_tray_tooltip;

    #[test]
    fn tray_tooltip_strips_trailing_numeric_ids_and_preserves_labels() {
        assert_eq!(
            sanitize_tray_tooltip("Telegram Desktop (19982)"),
            "Telegram Desktop"
        );
        assert_eq!(sanitize_tray_tooltip("Discord (3)"), "Discord");
        assert_eq!(sanitize_tray_tooltip("Steam [1204]"), "Steam");
        assert_eq!(sanitize_tray_tooltip("App (64-bit) (99)"), "App (64-bit)");
        assert_eq!(sanitize_tray_tooltip("Wi-Fi (5 GHz)"), "Wi-Fi (5 GHz)");
        assert_eq!(
            sanitize_tray_tooltip("Telegram Desktop (19982)\n2 unread"),
            "Telegram Desktop\n2 unread"
        );
        assert_eq!(sanitize_tray_tooltip("(19982)"), "(19982)");
    }
}
