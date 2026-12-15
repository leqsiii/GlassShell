use glass_core::ThemeConfig;
use glass_gfx::{
    clamp_popup_rect_in_work_area, monitor_from_point, DesignTokens, FontWeight, GfxSurface,
    GlassBackdropWindow, PopupAlignX, PopupAlignY, TextAlign,
};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, RegisterClassExW, SetWindowPos,
    ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

struct TooltipWindow {
    hwnd: HWND,
    backdrop: Option<GlassBackdropWindow>,
    surface: Option<GfxSurface>,
    dpi: f32,
    visible: bool,
    last_text: String,
    last_dark: bool,
    last_pos: (i32, i32),
}

thread_local! {
    static TOOLTIP_REG: RefCell<bool> = const { RefCell::new(false) };
    static TOOLTIP: RefCell<Option<TooltipWindow>> = const { RefCell::new(None) };
}

unsafe extern "system" fn tooltip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

fn ensure_tooltip_window() -> bool {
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
            let dpi = 96.0_f32;
            let backdrop = GlassBackdropWindow::new_with_blur(true, true);
            *cell.borrow_mut() = Some(TooltipWindow {
                hwnd,
                backdrop,
                surface: None,
                dpi,
                visible: false,
                last_text: String::new(),
                last_dark: true,
                last_pos: (0, 0),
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

/// Theme-aware variant of `show_tray_tooltip` using centralized `DesignTokens`.
pub fn show_tray_tooltip_themed(
    anchor_x_px: i32,
    top_y_px: i32,
    text: &str,
    theme: &ThemeConfig,
) {
    let dark_mode = theme.dark_mode;
    let tokens = DesignTokens::from_theme(theme);
    let clean = text.trim();
    if clean.is_empty() {
        hide_tray_tooltip();
        return;
    }
    if !ensure_tooltip_window() {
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

        let lines: Vec<&str> = clean.lines().take(5).collect();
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
        }
        let Some(ref mut surface) = tt.surface else {
            return;
        };
        let Ok(font) = surface.create_font_ex(
            tokens.typography.secondary.clamp(11.0, 14.5),
            FontWeight::Medium,
            TextAlign::Leading,
            false,
        ) else {
            return;
        };

        let mut max_line_w = 48.0_f32;
        for ln in &lines {
            let w = surface.measure_text_width(ln, &font);
            if w > max_line_w {
                max_line_w = w;
            }
        }
        let width_dip = (max_line_w + 22.0).clamp(64.0, 320.0);
        let line_h = 17.5_f32;
        let height_dip = (lines.len().max(1) as f32 * line_h + 12.0).clamp(28.0, 112.0);

        let w_px = (width_dip * dpi / 96.0).round() as i32;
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

        let _ = surface.resize(w_px.max(1) as u32, h_px.max(1) as u32, dpi);
        if tt
            .backdrop
            .as_ref()
            .map(|bd| bd.is_blur_enabled() != tokens.effects.blur_enabled)
            .unwrap_or(true)
        {
            tt.backdrop = GlassBackdropWindow::new_with_blur(dark_mode, tokens.effects.blur_enabled);
        } else if let Some(ref bd) = tt.backdrop {
            bd.set_dark_mode(dark_mode);
        }

        let frame = surface.begin_frame_guard();
        unsafe {
            let ctx = &surface.d2d_ctx;
            let bg_c = tokens.popover_bg;
            let border_c = tokens.border;
            let text_c = tokens.text;
            if let (Ok(bg_b), Ok(border_b), Ok(text_b)) = (
                surface.get_or_create_brush(bg_c),
                surface.get_or_create_brush(border_c),
                surface.get_or_create_brush(text_c),
            ) {
                let outer = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 0.5,
                        top: 0.5,
                        right: width_dip - 0.5,
                        bottom: height_dip - 0.5,
                    },
                    radiusX: tokens.radii.control,
                    radiusY: tokens.radii.control,
                };
                ctx.FillRoundedRectangle(&outer, &bg_b);
                ctx.DrawRoundedRectangle(&outer, &border_b, 1.0, None);

                for (i, ln) in lines.iter().enumerate() {
                    let tw: Vec<u16> = ln.encode_utf16().collect();
                    let top_l = 5.0 + i as f32 * line_h;
                    ctx.DrawText(
                        &tw,
                        &font,
                        &D2D_RECT_F {
                            left: 10.0,
                            top: top_l,
                            right: width_dip - 10.0,
                            bottom: top_l + line_h,
                        },
                        &text_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
        }
        let _ = frame.finish_immediate(surface);

        if let Some(ref bd) = tt.backdrop {
            bd.sync_pair_rounded(
                tt.hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                (tokens.radii.control * dpi / 96.0).round() as i32,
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
                    unsafe {
                        let _ = ShowWindow(tt.hwnd, SW_HIDE);
                    }
                    if let Some(ref bd) = tt.backdrop {
                        bd.hide();
                    }
                    tt.visible = false;
                }
                if tt.surface.is_some() {
                    tt.surface = None;
                    glass_gfx::trim_gpu_memory();
                }
            }
        }
    });
}

/// Destroys the tooltip window cleanly on shutdown.
pub fn destroy_tray_tooltip() {
    TOOLTIP.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(tt) = guard.take() {
                unsafe {
                    if !tt.hwnd.0.is_null() {
                        let _ = DestroyWindow(tt.hwnd);
                    }
                }
            }
        }
    });
}
