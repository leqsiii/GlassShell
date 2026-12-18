//! Sleek native Liquid Glass First-Run Setup / Hardware Preset modal.
//!
//! Displays the automatically detected device class (Desktop PC / Laptop / Low-Resource Mode)
//! and pre-configured module toggles (e.g. Battery, Wi-Fi, Bluetooth, Keyboard Layout hidden
//! automatically when absent on a desktop PC). Releases `GfxSurface` & trims GPU memory on exit.

use glass_core::{
    DevicePresetInput, FirstRunPresetSelection, PerformanceProfile, ThemeConfig, UiLang,
};
use glass_gfx::{
    draw_button, draw_glass_surface, draw_inset_group, draw_inset_row_divider, draw_mini_badge,
    draw_segmented_control, draw_toggle, monitor_from_cursor, ActiveModalGuard, ButtonVariant,
    ControlState, DesignTokens, FontWeight, GlassSurfaceLevel, GfxSurface, StatusTone, TextAlign,
};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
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

const MODAL_W_DIP: f32 = 540.0;
const MODAL_H_DIP: f32 = 528.0;
const PAD_DIP: f32 = 24.0;
const ROW_H_DIP: f32 = 38.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitId {
    ToggleDock,
    ToggleTopBar,
    ToggleBattery,
    ToggleWifi,
    ToggleBluetooth,
    ToggleKeyboard,
    ToggleGlassIsland,
    Perf(usize),
    Skip,
    Apply,
}

struct FirstRunState {
    surface: Option<GfxSurface>,
    dpi: f32,
    tokens: DesignTokens,
    lang: UiLang,
    input: DevicePresetInput,
    sel: FirstRunPresetSelection,
    hovered: Option<HitId>,
    hits: Vec<(D2D_RECT_F, HitId)>,
    tracking_mouse: bool,
    closed: bool,
    accepted: bool,
}

thread_local! {
    static FR_STATE: RefCell<Option<FirstRunState>> = const { RefCell::new(None) };
    static FR_REG: RefCell<bool> = const { RefCell::new(false) };
}

fn pt_in(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn render_first_run(st: &mut FirstRunState) {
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
            right: MODAL_W_DIP - 0.5,
            bottom: MODAL_H_DIP - 0.5,
        };
        draw_glass_surface(surface, full, t.radii.window, GlassSurfaceLevel::Floating, t, 1.0);

        // Title + device class pill
        let title_r = D2D_RECT_F {
            left: PAD_DIP,
            top: 22.0,
            right: MODAL_W_DIP - PAD_DIP,
            bottom: 52.0,
        };
        if let (Ok(tf), Ok(tb)) = (
            surface.create_font_ex(20.0, FontWeight::Bold, TextAlign::Leading, rtl),
            surface.get_or_create_brush(t.text),
        ) {
            let tw: Vec<u16> = st.lang.t("setup.title").encode_utf16().collect();
            ctx.DrawText(
                &tw,
                &tf,
                &title_r,
                &tb,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }

        let badge_lbl = st.lang.t(st.input.kind_i18n_key());
        let badge_w = 132.0;
        let badge_r = if rtl {
            D2D_RECT_F {
                left: PAD_DIP,
                top: 24.0,
                right: PAD_DIP + badge_w,
                bottom: 46.0,
            }
        } else {
            D2D_RECT_F {
                left: MODAL_W_DIP - PAD_DIP - badge_w,
                top: 24.0,
                right: MODAL_W_DIP - PAD_DIP,
                bottom: 46.0,
            }
        };
        let tone = match st.input.kind() {
            glass_core::DeviceKind::LowResource => StatusTone::Warning,
            _ => StatusTone::Accent,
        };
        draw_mini_badge(surface, badge_r, badge_lbl, tone, t, 1.0, rtl);

        // Subtitle + hardware summary
        let sub_r = D2D_RECT_F {
            left: PAD_DIP,
            top: 52.0,
            right: MODAL_W_DIP - PAD_DIP,
            bottom: 84.0,
        };
        let specs = format!(
            "{}  •  {} GB RAM  •  {}× mon  •  {}",
            st.lang.t("setup.subtitle"),
            (st.input.total_ram_mb as f32 / 1024.0).round().max(1.0) as u32,
            st.input.monitor_count,
            st.input.gpu_name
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
            let sw: Vec<u16> = specs.encode_utf16().collect();
            ctx.DrawText(
                &sw,
                &sf,
                &sub_r,
                &sb,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }

        // Inset grouped module toggles
        let rows: [(&str, bool, HitId); 7] = [
            (st.lang.t("dock_cfg.enable"), st.sel.dock_enabled, HitId::ToggleDock),
            (st.lang.t("tb_cfg.enable"), st.sel.topbar_enabled, HitId::ToggleTopBar),
            (st.lang.t("setup.mod_battery"), st.sel.show_battery, HitId::ToggleBattery),
            (st.lang.t("setup.mod_wifi"), st.sel.show_wifi, HitId::ToggleWifi),
            (st.lang.t("setup.mod_bluetooth"), st.sel.show_bluetooth, HitId::ToggleBluetooth),
            (st.lang.t("setup.mod_keyboard"), st.sel.show_keyboard_layout, HitId::ToggleKeyboard),
            (st.lang.t("island.enable"), st.sel.glass_island_enabled, HitId::ToggleGlassIsland),
        ];

        let group_top = 96.0;
        let group_r = D2D_RECT_F {
            left: PAD_DIP,
            top: group_top,
            right: MODAL_W_DIP - PAD_DIP,
            bottom: group_top + ROW_H_DIP * rows.len() as f32,
        };
        draw_inset_group(surface, group_r, t, 1.0);

        for (i, (label, on, hit)) in rows.iter().enumerate() {
            let ry = group_top + i as f32 * ROW_H_DIP;
            let row_rect = D2D_RECT_F {
                left: group_r.left,
                top: ry,
                right: group_r.right,
                bottom: ry + ROW_H_DIP,
            };
            if i > 0 {
                draw_inset_row_divider(surface, group_r.left + 14.0, group_r.right - 14.0, ry, t, 1.0);
            }
            let txt_r = if rtl {
                D2D_RECT_F {
                    left: group_r.left + 62.0,
                    top: ry,
                    right: group_r.right - 14.0,
                    bottom: ry + ROW_H_DIP,
                }
            } else {
                D2D_RECT_F {
                    left: group_r.left + 14.0,
                    top: ry,
                    right: group_r.right - 62.0,
                    bottom: ry + ROW_H_DIP,
                }
            };
            if let (Ok(rf), Ok(rb)) = (
                surface.create_font_ex(t.typography.body, FontWeight::Medium, TextAlign::Leading, rtl),
                surface.get_or_create_brush(t.text),
            ) {
                let lw: Vec<u16> = label.encode_utf16().collect();
                ctx.DrawText(
                    &lw,
                    &rf,
                    &txt_r,
                    &rb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            let tog_r = if rtl {
                D2D_RECT_F {
                    left: group_r.left + 14.0,
                    top: ry + 9.0,
                    right: group_r.left + 50.0,
                    bottom: ry + ROW_H_DIP - 9.0,
                }
            } else {
                D2D_RECT_F {
                    left: group_r.right - 50.0,
                    top: ry + 9.0,
                    right: group_r.right - 14.0,
                    bottom: ry + ROW_H_DIP - 9.0,
                }
            };
            draw_toggle(
                surface,
                tog_r,
                if *on { 1.0 } else { 0.0 },
                ControlState {
                    hovered: st.hovered == Some(*hit),
                    ..ControlState::normal()
                },
                t,
                1.0,
            );
            st.hits.push((row_rect, *hit));
        }

        // Performance Profile selector
        let seg_top = group_r.bottom + 18.0;
        let seg_r = D2D_RECT_F {
            left: PAD_DIP,
            top: seg_top,
            right: MODAL_W_DIP - PAD_DIP,
            bottom: seg_top + 32.0,
        };
        let perf_labels = [
            st.lang.t("perf.low"),
            st.lang.t("perf.balanced"),
            st.lang.t("perf.high"),
        ];
        let sel_idx = match st.sel.perf_profile {
            PerformanceProfile::LowResource => 0,
            PerformanceProfile::Balanced => 1,
            PerformanceProfile::HighQuality => 2,
        };
        let hov_idx = match st.hovered {
            Some(HitId::Perf(i)) => Some(i),
            _ => None,
        };
        let seg_rects = draw_segmented_control(
            surface,
            seg_r,
            &perf_labels,
            sel_idx,
            hov_idx,
            false,
            t,
            1.0,
            rtl,
        );
        for (i, r) in seg_rects.into_iter().enumerate() {
            st.hits.push((r, HitId::Perf(i)));
        }

        // Footer action buttons: Skip (Use Recommended) & Apply (Get Started)
        let btn_y = MODAL_H_DIP - PAD_DIP - 36.0;
        let btn_w = (MODAL_W_DIP - PAD_DIP * 2.0 - 12.0) * 0.5;
        let (skip_r, apply_r) = if rtl {
            (
                D2D_RECT_F {
                    left: PAD_DIP + btn_w + 12.0,
                    top: btn_y,
                    right: MODAL_W_DIP - PAD_DIP,
                    bottom: btn_y + 36.0,
                },
                D2D_RECT_F {
                    left: PAD_DIP,
                    top: btn_y,
                    right: PAD_DIP + btn_w,
                    bottom: btn_y + 36.0,
                },
            )
        } else {
            (
                D2D_RECT_F {
                    left: PAD_DIP,
                    top: btn_y,
                    right: PAD_DIP + btn_w,
                    bottom: btn_y + 36.0,
                },
                D2D_RECT_F {
                    left: PAD_DIP + btn_w + 12.0,
                    top: btn_y,
                    right: MODAL_W_DIP - PAD_DIP,
                    bottom: btn_y + 36.0,
                },
            )
        };
        draw_button(
            surface,
            skip_r,
            st.lang.t("setup.skip"),
            ButtonVariant::Secondary,
            ControlState {
                hovered: st.hovered == Some(HitId::Skip),
                ..ControlState::normal()
            },
            t,
            1.0,
            rtl,
        );
        draw_button(
            surface,
            apply_r,
            st.lang.t("setup.apply"),
            ButtonVariant::Primary,
            ControlState {
                hovered: st.hovered == Some(HitId::Apply),
                ..ControlState::normal()
            },
            t,
            1.0,
            rtl,
        );
        st.hits.push((skip_r, HitId::Skip));
        st.hits.push((apply_r, HitId::Apply));
    }
    let _ = frame.finish_immediate(surface);
}

unsafe extern "system" fn fr_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_CLOSE => {
                FR_STATE.with(|c| {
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
                    FR_STATE.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                st.accepted = vk == VK_RETURN.0;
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
                FR_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if !st.tracking_mouse {
                                let mut tme = TRACKMOUSEEVENT {
                                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    dwHoverTime: 0,
                                };
                                let _ = TrackMouseEvent(&mut tme);
                                st.tracking_mouse = true;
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
                                render_first_run(st);
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                FR_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.tracking_mouse = false;
                            if st.hovered.take().is_some() {
                                render_first_run(st);
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                FR_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let x = x_px as f32 * 96.0 / st.dpi;
                            let y = y_px as f32 * 96.0 / st.dpi;
                            if let Some((_, hit)) = st.hits.iter().rev().find(|(r, _)| pt_in(*r, x, y)).copied() {
                                match hit {
                                    HitId::ToggleDock => st.sel.dock_enabled = !st.sel.dock_enabled,
                                    HitId::ToggleTopBar => st.sel.topbar_enabled = !st.sel.topbar_enabled,
                                    HitId::ToggleBattery => st.sel.show_battery = !st.sel.show_battery,
                                    HitId::ToggleWifi => st.sel.show_wifi = !st.sel.show_wifi,
                                    HitId::ToggleBluetooth => st.sel.show_bluetooth = !st.sel.show_bluetooth,
                                    HitId::ToggleKeyboard => {
                                        st.sel.show_keyboard_layout = !st.sel.show_keyboard_layout
                                    }
                                    HitId::ToggleGlassIsland => {
                                        st.sel.glass_island_enabled = !st.sel.glass_island_enabled
                                    }
                                    HitId::Perf(i) => {
                                        st.sel.perf_profile = match i {
                                            0 => PerformanceProfile::LowResource,
                                            2 => PerformanceProfile::HighQuality,
                                            _ => PerformanceProfile::Balanced,
                                        };
                                    }
                                    HitId::Skip => {
                                        st.accepted = false;
                                        st.closed = true;
                                    }
                                    HitId::Apply => {
                                        st.accepted = true;
                                        st.closed = true;
                                    }
                                }
                                if !st.closed {
                                    render_first_run(st);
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

/// Shows the hardware-aware First-Run Setup modal and returns the confirmed selection
/// (or the recommended `default_sel` if dismissed/skipped).
pub fn show_first_run_setup(
    theme: &ThemeConfig,
    lang: UiLang,
    input: &DevicePresetInput,
    default_sel: &FirstRunPresetSelection,
) -> FirstRunPresetSelection {
    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return *default_sel;
        };
        FR_REG.with(|r| {
            if !*r.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(fr_wnd_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellFirstRun"),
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
        let w_px = (MODAL_W_DIP * scale).round() as i32;
        let h_px = (MODAL_H_DIP * scale).round() as i32;
        let x_px = mon.work_rect.left + ((mon.work_rect.right - mon.work_rect.left) - w_px) / 2;
        let y_px = mon.work_rect.top + ((mon.work_rect.bottom - mon.work_rect.top) - h_px) / 2;

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellFirstRun"),
            w!("GlassShell Setup"),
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
            return *default_sel;
        };

        let surface = GfxSurface::new(hwnd, w_px as u32, h_px as u32, dpi).ok();
        let mut st = FirstRunState {
            surface,
            dpi,
            tokens: DesignTokens::from_theme(theme),
            lang,
            input: input.clone(),
            sel: *default_sel,
            hovered: None,
            hits: Vec::new(),
            tracking_mouse: false,
            closed: false,
            accepted: false,
        };
        render_first_run(&mut st);
        FR_STATE.with(|c| *c.borrow_mut() = Some(st));
        let _modal = ActiveModalGuard::register(hwnd);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x_px,
            y_px,
            w_px,
            h_px,
            SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);

        let mut msg = MSG::default();
        loop {
            let done = FR_STATE.with(|c| {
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

        let result = FR_STATE.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
                .map(|mut s| {
                    s.surface = None;
                    if s.accepted {
                        s.sel
                    } else {
                        *default_sel
                    }
                })
                .unwrap_or(*default_sel)
        });
        let _ = DestroyWindow(hwnd);
        glass_gfx::trim_gpu_memory();
        result
    }
}
