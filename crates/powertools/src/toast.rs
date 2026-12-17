use glass_core::ThemeConfig;
use glass_gfx::{
    draw_toast_pill, monitor_from_cursor, DesignTokens, FontWeight, GfxSurface, StatusTone,
    TextAlign,
};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, LoadCursorW, RegisterClassExW,
    SetTimer, SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const TIMER_TOAST_HIDE: usize = 515;

struct ToastState {
    hwnd: HWND,
    surface: Option<GfxSurface>,
    dpi: f32,
}

thread_local! {
    static TOAST: RefCell<Option<ToastState>> = const { RefCell::new(None) };
    static TOAST_REG: RefCell<bool> = const { RefCell::new(false) };
}

unsafe extern "system" fn toast_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if msg == WM_TIMER && wparam.0 == TIMER_TOAST_HIDE {
            let _ = KillTimer(hwnd, TIMER_TOAST_HIDE);
            let _ = ShowWindow(hwnd, SW_HIDE);
            TOAST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.surface = None;
                    }
                }
            });
            glass_gfx::trim_gpu_memory();
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// Shows a sleek, non-blocking HUD toast pill themed with [`DesignTokens`] (zero overhead when idle).
pub fn show_hud_toast_themed(message: &str, theme: &ThemeConfig) {
    let tokens = DesignTokens::from_theme(theme);
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        TOAST_REG.with(|r| {
            if !*r.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(toast_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellHudToast"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *r.borrow_mut() = true;
            }
        });

        let h_dip = (tokens.metrics.button_height + 6.0).clamp(34.0, 44.0);

        TOAST.with(|cell| {
            let Ok(mut guard) = cell.try_borrow_mut() else {
                return;
            };
            if guard.is_none() {
                if let Ok(hwnd) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP
                        | WS_EX_TRANSPARENT
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST,
                    w!("GlassShellHudToast"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    200,
                    38,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                ) {
                    let mon = monitor_from_cursor();
                    let dpi = mon.dpi;
                    if let Ok(surface) = GfxSurface::new(hwnd, 200, 38, dpi) {
                        *guard = Some(ToastState {
                            hwnd,
                            surface: Some(surface),
                            dpi,
                        });
                    } else {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }

            let Some(st) = guard.as_mut() else {
                return;
            };
            let mon = monitor_from_cursor();
            st.dpi = mon.dpi;

            if st.surface.is_none() {
                let Ok(s) = GfxSurface::new(st.hwnd, 200, 38, st.dpi) else {
                    return;
                };
                st.surface = Some(s);
            }
            let Some(ref mut surface) = st.surface else {
                return;
            };

            let measured_w = surface
                .create_font_ex(
                    tokens.typography.body,
                    FontWeight::Medium,
                    TextAlign::Center,
                    false,
                )
                .map(|f| surface.measure_text_width(message, &f))
                .unwrap_or_else(|_| message.chars().count() as f32 * 8.0);
            let w_dip = (measured_w + 40.0).clamp(130.0, 420.0);

            let w_px = (w_dip * st.dpi / 96.0).round() as i32;
            let h_px = (h_dip * st.dpi / 96.0).round() as i32;
            let bottom_margin_px = (108.0 * st.dpi / 96.0).round() as i32;
            let x_px = mon.work_rect.left + (mon.work_width() - w_px) / 2;
            let y_px = (mon.work_rect.bottom - h_px - bottom_margin_px).max(mon.work_rect.top + 8);

            let _ = SetWindowPos(
                st.hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = surface.resize(w_px.max(1) as u32, h_px.max(1) as u32, st.dpi);

            let frame = surface.begin_frame_guard();
            draw_toast_pill(
                surface,
                D2D_RECT_F {
                    left: 1.0,
                    top: 1.0,
                    right: w_dip - 1.0,
                    bottom: h_dip - 1.0,
                },
                message,
                StatusTone::Neutral,
                &tokens,
                1.0,
                false,
            );
            let _ = frame.finish(surface);
            let _ = SetTimer(st.hwnd, TIMER_TOAST_HIDE, 1300, None);
        });
    }
}

/// Shows a sleek, non-blocking glass HUD toast pill using default theme accents for `dark_mode`.
pub fn show_hud_toast(message: &str, dark_mode: bool) {
    let theme = ThemeConfig {
        dark_mode,
        ..ThemeConfig::default()
    };
    show_hud_toast_themed(message, &theme);
}

pub fn destroy_hud_toast() {
    let taken = TOAST.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(mut st) = taken {
        let hwnd = st.hwnd;
        // Drop DirectComposition/DXGI surface strictly before destroying the underlying HWND.
        st.surface = None;
        drop(st);
        unsafe {
            let _ = KillTimer(hwnd, TIMER_TOAST_HIDE);
            let _ = DestroyWindow(hwnd);
        }
    }
}
