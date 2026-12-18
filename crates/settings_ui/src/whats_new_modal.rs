//! Reusable post-update **What's New** Liquid Glass popup.
//!
//! Reads directly from `glass_core::CURRENT_HIGHLIGHTS` so future releases only need to
//! update one table + i18n strings. Click any feature row to jump straight to its Settings tab.

use crate::model::SettingsTab;
use glass_core::{meta::APP_VERSION, ThemeConfig, UiLang, CURRENT_HIGHLIGHTS};
use glass_gfx::{
    draw_button, draw_glass_surface, draw_inset_group, draw_inset_row_divider, draw_mini_badge,
    monitor_from_cursor, ActiveModalGuard, ButtonVariant, ControlState, DesignTokens, FontWeight,
    GlassSurfaceLevel, GfxSurface, StatusTone, TextAlign,
};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, LoadCursorW,
    PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetWindowPos, ShowWindow,
    TranslateMessage, HMENU, HWND_TOPMOST, IDC_ARROW, MSG, SWP_SHOWWINDOW, SW_SHOW, WM_CLOSE,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_QUIT, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const MODAL_W: f32 = 520.0;
const MODAL_H: f32 = 446.0;
const PAD: f32 = 24.0;
const ROW_H: f32 = 54.0;

pub fn tab_from_id(id: &str) -> SettingsTab {
    match id {
        "topbar" => SettingsTab::TopBar,
        "spaces" => SettingsTab::Spaces,
        "notifications" => SettingsTab::NotificationsPrivacy,
        "animations" => SettingsTab::Animations,
        _ => SettingsTab::General,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WnHit {
    Feature(usize),
    Close,
}

struct WnState {
    surface: Option<GfxSurface>,
    dpi: f32,
    tokens: DesignTokens,
    lang: UiLang,
    hovered: Option<WnHit>,
    hits: Vec<(D2D_RECT_F, WnHit)>,
    tracking: bool,
    closed: bool,
    jump_tab: Option<SettingsTab>,
}

thread_local! {
    static WN_STATE: RefCell<Option<WnState>> = const { RefCell::new(None) };
    static WN_REG: RefCell<bool> = const { RefCell::new(false) };
}

fn pt_in(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn render_wn(st: &mut WnState) {
    let Some(ref surface) = st.surface else {
        return;
    };
    st.hits.clear();
    let t = &st.tokens;
    let rtl = st.lang.is_rtl();
    let frame = surface.begin_frame_guard();

    unsafe {
        let ctx = &surface.d2d_ctx;
        ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        let full = D2D_RECT_F {
            left: 0.5,
            top: 0.5,
            right: MODAL_W - 0.5,
            bottom: MODAL_H - 0.5,
        };
        draw_glass_surface(surface, full, t.radii.window, GlassSurfaceLevel::Floating, t, 1.0);

        // Header + version pill
        let title_r = if rtl {
            D2D_RECT_F {
                left: PAD + 86.0,
                top: 22.0,
                right: MODAL_W - PAD,
                bottom: 50.0,
            }
        } else {
            D2D_RECT_F {
                left: PAD,
                top: 22.0,
                right: MODAL_W - PAD - 86.0,
                bottom: 50.0,
            }
        };
        if let (Ok(tf), Ok(tb)) = (
            surface.create_font_ex(20.0, FontWeight::Bold, TextAlign::Leading, rtl),
            surface.get_or_create_brush(t.text),
        ) {
            let tw: Vec<u16> = st.lang.t("wn.title").encode_utf16().collect();
            ctx.DrawText(
                &tw,
                &tf,
                &title_r,
                &tb,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        let ver_r = if rtl {
            D2D_RECT_F {
                left: PAD,
                top: 24.0,
                right: PAD + 70.0,
                bottom: 44.0,
            }
        } else {
            D2D_RECT_F {
                left: MODAL_W - PAD - 70.0,
                top: 24.0,
                right: MODAL_W - PAD,
                bottom: 44.0,
            }
        };
        draw_mini_badge(
            surface,
            ver_r,
            &format!("v{APP_VERSION}"),
            StatusTone::Accent,
            t,
            1.0,
            rtl,
        );

        if let (Ok(sf), Ok(sb)) = (
            surface.create_font_ex(
                t.typography.caption,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
            ),
            surface.get_or_create_brush(t.text_secondary),
        ) {
            let sw: Vec<u16> = st.lang.t("wn.subtitle").encode_utf16().collect();
            ctx.DrawText(
                &sw,
                &sf,
                &D2D_RECT_F {
                    left: PAD,
                    top: 50.0,
                    right: MODAL_W - PAD,
                    bottom: 72.0,
                },
                &sb,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }

        // Grouped highlights list
        let g_top = 82.0;
        let g_rect = D2D_RECT_F {
            left: PAD,
            top: g_top,
            right: MODAL_W - PAD,
            bottom: g_top + CURRENT_HIGHLIGHTS.len() as f32 * ROW_H,
        };
        draw_inset_group(surface, g_rect, t, 1.0);

        for (i, item) in CURRENT_HIGHLIGHTS.iter().enumerate() {
            let ry = g_top + i as f32 * ROW_H;
            let row_r = D2D_RECT_F {
                left: g_rect.left,
                top: ry,
                right: g_rect.right,
                bottom: ry + ROW_H,
            };
            if i > 0 {
                draw_inset_row_divider(surface, g_rect.left + 14.0, g_rect.right - 14.0, ry, t, 1.0);
            }
            if st.hovered == Some(WnHit::Feature(i)) {
                if let Ok(hb) = surface.get_or_create_brush(t.surface_hover) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: row_r.left + 4.0,
                                top: row_r.top + 3.0,
                                right: row_r.right - 4.0,
                                bottom: row_r.bottom - 3.0,
                            },
                            radiusX: t.radii.sm,
                            radiusY: t.radii.sm,
                        },
                        &hb,
                    );
                }
            }
            let new_r = if rtl {
                D2D_RECT_F {
                    left: g_rect.left + 14.0,
                    top: ry + 11.0,
                    right: g_rect.left + 58.0,
                    bottom: ry + 27.0,
                }
            } else {
                D2D_RECT_F {
                    left: g_rect.right - 58.0,
                    top: ry + 11.0,
                    right: g_rect.right - 14.0,
                    bottom: ry + 27.0,
                }
            };
            if item.is_new {
                draw_mini_badge(
                    surface,
                    new_r,
                    st.lang.t("common.new"),
                    StatusTone::Accent,
                    t,
                    1.0,
                    rtl,
                );
            }
            let tl = if rtl { g_rect.left + 66.0 } else { g_rect.left + 14.0 };
            let tr = if rtl { g_rect.right - 14.0 } else { g_rect.right - 66.0 };
            if let (Ok(tf), Ok(tb)) = (
                surface.create_font_ex(
                    t.typography.body,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                ),
                surface.get_or_create_brush(t.text),
            ) {
                let lw: Vec<u16> = st.lang.t(item.title_key).encode_utf16().collect();
                ctx.DrawText(
                    &lw,
                    &tf,
                    &D2D_RECT_F {
                        left: tl,
                        top: ry + 8.0,
                        right: tr,
                        bottom: ry + 28.0,
                    },
                    &tb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            if let (Ok(df), Ok(sb)) = (
                surface.create_font_ex(
                    t.typography.caption,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    rtl,
                ),
                surface.get_or_create_brush(t.text_secondary),
            ) {
                let dw: Vec<u16> = st.lang.t(item.desc_key).encode_utf16().collect();
                ctx.DrawText(
                    &dw,
                    &df,
                    &D2D_RECT_F {
                        left: g_rect.left + 14.0,
                        top: ry + 28.0,
                        right: g_rect.right - 14.0,
                        bottom: ry + ROW_H - 6.0,
                    },
                    &sb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            st.hits.push((row_r, WnHit::Feature(i)));
        }

        let btn_r = D2D_RECT_F {
            left: PAD,
            top: MODAL_H - PAD - 36.0,
            right: MODAL_W - PAD,
            bottom: MODAL_H - PAD,
        };
        draw_button(
            surface,
            btn_r,
            st.lang.t("wn.got_it"),
            ButtonVariant::Primary,
            ControlState {
                hovered: st.hovered == Some(WnHit::Close),
                ..ControlState::normal()
            },
            t,
            1.0,
            rtl,
        );
        st.hits.push((btn_r, WnHit::Close));
    }
    let _ = frame.finish_immediate(surface);
}

unsafe extern "system" fn wn_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_CLOSE => {
                WN_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.closed = true;
                        }
                    }
                });
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                if vk == VK_ESCAPE.0 || vk == VK_RETURN.0 {
                    WN_STATE.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                st.closed = true;
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                WN_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if !st.tracking {
                                let mut tme = TRACKMOUSEEVENT {
                                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    dwHoverTime: 0,
                                };
                                let _ = TrackMouseEvent(&mut tme);
                                st.tracking = true;
                            }
                            let x = x_px as f32 * 96.0 / st.dpi;
                            let y = y_px as f32 * 96.0 / st.dpi;
                            let next = st
                                .hits
                                .iter()
                                .rev()
                                .find(|(r, _)| pt_in(*r, x, y))
                                .map(|(_, id)| *id);
                            if next != st.hovered {
                                st.hovered = next;
                                render_wn(st);
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                WN_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.tracking = false;
                            if st.hovered.take().is_some() {
                                render_wn(st);
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                WN_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let x = x_px as f32 * 96.0 / st.dpi;
                            let y = y_px as f32 * 96.0 / st.dpi;
                            if let Some((_, hit)) =
                                st.hits.iter().rev().find(|(r, _)| pt_in(*r, x, y)).copied()
                            {
                                match hit {
                                    WnHit::Feature(i) => {
                                        if let Some(it) = CURRENT_HIGHLIGHTS.get(i) {
                                            st.jump_tab = Some(tab_from_id(it.target_tab_id));
                                        }
                                        st.closed = true;
                                    }
                                    WnHit::Close => {
                                        st.closed = true;
                                    }
                                }
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// Shows the reusable **What's New** popup. Returns `Some(tab)` if the user clicked a feature row.
pub fn show_whats_new_modal(theme: &ThemeConfig, lang: UiLang) -> Option<SettingsTab> {
    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return None;
        };
        WN_REG.with(|r| {
            if !*r.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(wn_wnd_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellWhatsNew"),
                    ..Default::default()
                };
                if RegisterClassExW(&wc) != 0 {
                    *r.borrow_mut() = true;
                }
            }
        });

        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let scale = dpi / 96.0;
        let w_px = (MODAL_W * scale).round() as i32;
        let h_px = (MODAL_H * scale).round() as i32;
        let x_px = mon.work_rect.left + ((mon.work_rect.right - mon.work_rect.left) - w_px) / 2;
        let y_px = mon.work_rect.top + ((mon.work_rect.bottom - mon.work_rect.top) - h_px) / 2;

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellWhatsNew"),
            w!("What's New in GlassShell"),
            WS_POPUP,
            x_px,
            y_px,
            w_px,
            h_px,
            HWND::default(),
            HMENU::default(),
            hinst,
            None,
        ) else {
            return None;
        };

        let surface = GfxSurface::new(hwnd, w_px as u32, h_px as u32, dpi).ok();
        let mut st = WnState {
            surface,
            dpi,
            tokens: DesignTokens::from_theme(theme),
            lang,
            hovered: None,
            hits: Vec::new(),
            tracking: false,
            closed: false,
            jump_tab: None,
        };
        render_wn(&mut st);
        WN_STATE.with(|c| *c.borrow_mut() = Some(st));
        let _modal = ActiveModalGuard::register(hwnd);
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);

        let mut msg = MSG::default();
        loop {
            let done = WN_STATE.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.closed))
                    .unwrap_or(true)
            });
            if done {
                break;
            }
            let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
            if ret.0 <= 0 {
                if msg.message == WM_QUIT {
                    PostQuitMessage(msg.wParam.0 as i32);
                }
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let jump = WN_STATE.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
                .and_then(|mut s| {
                    s.surface = None;
                    s.jump_tab
                })
        });
        let _ = DestroyWindow(hwnd);
        glass_gfx::trim_gpu_memory();
        jump
    }
}
