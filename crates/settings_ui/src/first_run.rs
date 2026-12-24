//! Sleek native Liquid Glass First-Run Setup / Hardware Preset modal.
//!
//! Displays the automatically detected device class (Desktop PC / Laptop / Low-Resource Mode)
//! and pre-configured module toggles (e.g. Battery, Wi-Fi, Bluetooth, Keyboard Layout hidden
//! automatically when absent on a desktop PC). Releases `GfxSurface` & trims GPU memory on exit.

use glass_core::{
    DevicePresetInput, FirstRunPresetSelection, PerformanceProfile, SemanticBadgeTone, SurfaceRole,
    ThemeConfig, UiLang,
};
use glass_gfx::{
    clamp_popup_rect_in_work_area, dpi_from_wm_dpichanged, draw_button, draw_dialog_frame,
    draw_focus_ring, draw_inset_row_divider, draw_segmented_control_animated, draw_semantic_badge,
    draw_toggle, is_device_loss_hr, monitor_from_cursor, os_backdrop_tier, ActiveModalGuard,
    ButtonVariant, ControlAnims, ControlState, DesignTokens, FontWeight, GfxSurface,
    GlassBackdropWindow, OsBackdropTier, PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign,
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
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindow, LoadCursorW, RegisterClassExW,
    SetForegroundWindow, SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOW, WM_CAPTURECHANGED, WM_CLOSE, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_EXITSIZEMOVE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const MODAL_W_DIP: f32 = 548.0;
const MODAL_H_DIP: f32 = 552.0;
const PAD_DIP: f32 = 24.0;
const ROW_H_DIP: f32 = 38.0;
/// Spring key of the profile selector, past every `HitId` discriminant.
const PERF_ANIM: u32 = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitId {
    ToggleDock,
    ToggleTopBar,
    ToggleBattery,
    ToggleWifi,
    ToggleBluetooth,
    ToggleKeyboard,
    ToggleGlassIsland,
    ToggleAutostart,
    Perf(usize),
    Skip,
    Apply,
}

const FOCUS_ORDER: &[HitId] = &[
    HitId::ToggleDock,
    HitId::ToggleTopBar,
    HitId::ToggleBattery,
    HitId::ToggleWifi,
    HitId::ToggleBluetooth,
    HitId::ToggleKeyboard,
    HitId::ToggleGlassIsland,
    HitId::ToggleAutostart,
    HitId::Perf(0),
    HitId::Perf(1),
    HitId::Perf(2),
    HitId::Skip,
    HitId::Apply,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Cancelled,
    UseRecommended,
    ApplyCustom,
}

struct FirstRunState {
    hwnd: HWND,
    surface: Option<GfxSurface>,
    win11_blur: Option<RoundedBlurBackdrop>,
    win10_backdrop: Option<GlassBackdropWindow>,
    blur_enabled: bool,
    dpi: f32,
    width_dip: f32,
    height_dip: f32,
    tokens: DesignTokens,
    lang: UiLang,
    input: DevicePresetInput,
    sel: FirstRunPresetSelection,
    hovered: Option<HitId>,
    pressed: Option<HitId>,
    focused: Option<HitId>,
    kb_nav: bool,
    hits: Vec<(D2D_RECT_F, HitId)>,
    tracking_mouse: bool,
    closed: bool,
    outcome: Outcome,
    anims: ControlAnims,
}

thread_local! {
    static FR_STATE: RefCell<Option<FirstRunState>> = const { RefCell::new(None) };
    static FR_REG: RefCell<bool> = const { RefCell::new(false) };
}

fn pt_in(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn apply_hit_action(st: &mut FirstRunState, hit: HitId) {
    match hit {
        HitId::ToggleDock => st.sel.dock_enabled = !st.sel.dock_enabled,
        HitId::ToggleTopBar => st.sel.topbar_enabled = !st.sel.topbar_enabled,
        HitId::ToggleBattery => st.sel.show_battery = !st.sel.show_battery,
        HitId::ToggleWifi => st.sel.show_wifi = !st.sel.show_wifi,
        HitId::ToggleBluetooth => st.sel.show_bluetooth = !st.sel.show_bluetooth,
        HitId::ToggleKeyboard => st.sel.show_keyboard_layout = !st.sel.show_keyboard_layout,
        HitId::ToggleGlassIsland => st.sel.glass_island_enabled = !st.sel.glass_island_enabled,
        HitId::ToggleAutostart => st.sel.autostart = !st.sel.autostart,
        HitId::Perf(i) => {
            st.sel.perf_profile = match i {
                0 => PerformanceProfile::LowResource,
                2 => PerformanceProfile::HighQuality,
                _ => PerformanceProfile::Balanced,
            };
        }
        HitId::Skip => {
            st.outcome = Outcome::UseRecommended;
            st.closed = true;
        }
        HitId::Apply => {
            st.outcome = Outcome::ApplyCustom;
            st.closed = true;
        }
    }
}

fn draw_first_run_frame(st: &mut FirstRunState) -> windows::core::Result<()> {
    let Some(ref surface) = st.surface else {
        return Ok(());
    };
    st.hits.clear();
    let t = &st.tokens;
    let rtl = st.lang.is_rtl();
    let w = st.width_dip;
    let h = st.height_dip;
    let frame = surface.begin_frame_guard();

    // SAFETY: Direct2D draw calls strictly scoped within `frame` (`BeginDraw`..`finish_immediate`).
    unsafe {
        let ctx = &surface.d2d_ctx;
        ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        draw_dialog_frame(surface, w, h, t, 1.0);
        if let (Ok(tf), Ok(tb)) = (
            surface.create_font_ex(
                glass_core::T_DISPLAY,
                FontWeight::Bold,
                TextAlign::Center,
                rtl,
            ),
            surface.get_or_create_brush(t.text),
        ) {
            surface.draw_text_single_line_centered_ellipsis(
                st.lang.t("setup.title"),
                &tf,
                D2D_RECT_F {
                    left: PAD_DIP,
                    top: 22.0,
                    right: w - PAD_DIP,
                    bottom: 52.0,
                },
                &tb,
            );
        }

        // Wrapped subtitle + live OS backend/specs caption
        if let (Ok(sf), Ok(sb)) = (
            surface.create_font_ex(
                t.typography.caption,
                FontWeight::Regular,
                TextAlign::Center,
                rtl,
            ),
            surface.get_or_create_brush(t.text_secondary),
        ) {
            let sub_r = D2D_RECT_F {
                left: PAD_DIP,
                top: 52.0,
                right: w - PAD_DIP,
                bottom: 82.0,
            };
            // The Store asks for consent before an app changes the desktop.
            let subtitle = if glass_win_shell::package::is_packaged() {
                "setup.store_consent"
            } else {
                "setup.subtitle"
            };
            surface.draw_text_wrapped_ellipsis(st.lang.t(subtitle), &sf, sub_r, &sb);
        }

        // Borderless hairline toggles (zero nested box!), hiding absent hardware rows
        let mut rows: Vec<(&str, bool, HitId, bool)> = vec![
            (
                st.lang.t("dock_cfg.enable"),
                st.sel.dock_enabled,
                HitId::ToggleDock,
                false,
            ),
            (
                st.lang.t("tb_cfg.enable"),
                st.sel.topbar_enabled,
                HitId::ToggleTopBar,
                false,
            ),
        ];
        if st.input.has_battery {
            rows.push((
                st.lang.t("setup.mod_battery"),
                st.sel.show_battery,
                HitId::ToggleBattery,
                false,
            ));
        }
        if st.input.has_wifi || st.input.has_ethernet {
            rows.push((
                st.lang.t("setup.mod_wifi"),
                st.sel.show_wifi,
                HitId::ToggleWifi,
                false,
            ));
        }
        if st.input.has_bluetooth {
            rows.push((
                st.lang.t("setup.mod_bluetooth"),
                st.sel.show_bluetooth,
                HitId::ToggleBluetooth,
                false,
            ));
        }
        rows.push((
            st.lang.t("setup.mod_keyboard"),
            st.sel.show_keyboard_layout,
            HitId::ToggleKeyboard,
            false,
        ));
        rows.push((
            st.lang.t("island.enable"),
            st.sel.glass_island_enabled,
            HitId::ToggleGlassIsland,
            true,
        ));
        rows.push((
            st.lang.t("common.autostart"),
            st.sel.autostart,
            HitId::ToggleAutostart,
            false,
        ));

        let group_top = 92.0;
        // Short screens clamp the window: the rows give way, the footer stays clear.
        let rows_room = h - PAD_DIP - 36.0 - 12.0 - 32.0 - 18.0 - group_top;
        let row_h = (rows_room / rows.len() as f32).clamp(26.0, ROW_H_DIP);
        let group_r = D2D_RECT_F {
            left: PAD_DIP,
            top: group_top,
            right: w - PAD_DIP,
            bottom: group_top + row_h * rows.len() as f32,
        };

        for (i, (label, on, hit, is_beta)) in rows.iter().enumerate() {
            let ry = group_top + i as f32 * row_h;
            let row_rect = D2D_RECT_F {
                left: group_r.left,
                top: ry,
                right: group_r.right,
                bottom: ry + row_h,
            };
            if i > 0 {
                draw_inset_row_divider(surface, group_r.left, group_r.right, ry, t, 1.0);
            }
            let is_hov = st.hovered == Some(*hit);
            let is_press = st.pressed == Some(*hit);
            let is_foc = st.kb_nav && st.focused == Some(*hit);
            if is_hov || is_press {
                let col = if is_press {
                    t.control_pressed
                } else {
                    t.surface_hover
                };
                if let Ok(hb) = surface.get_or_create_brush(col) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: row_rect.left,
                                top: row_rect.top + 2.0,
                                right: row_rect.right,
                                bottom: row_rect.bottom - 2.0,
                            },
                            radiusX: t.radii.sm,
                            radiusY: t.radii.sm,
                        },
                        &hb,
                    );
                }
            }
            let txt_pad_right = if *is_beta { 108.0 } else { 62.0 };
            let txt_r = if rtl {
                D2D_RECT_F {
                    left: group_r.left + txt_pad_right,
                    top: ry,
                    right: group_r.right - 4.0,
                    bottom: ry + row_h,
                }
            } else {
                D2D_RECT_F {
                    left: group_r.left + 4.0,
                    top: ry,
                    right: group_r.right - txt_pad_right,
                    bottom: ry + row_h,
                }
            };
            if let (Ok(rf), Ok(rb)) = (
                surface.create_font_ex(
                    t.typography.body,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    rtl,
                ),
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
            if *is_beta {
                let beta_r = if rtl {
                    D2D_RECT_F {
                        left: group_r.left + 58.0,
                        top: ry + (row_h - 16.0) * 0.5,
                        right: group_r.left + 98.0,
                        bottom: ry + (row_h + 16.0) * 0.5,
                    }
                } else {
                    D2D_RECT_F {
                        left: group_r.right - 98.0,
                        top: ry + (row_h - 16.0) * 0.5,
                        right: group_r.right - 58.0,
                        bottom: ry + (row_h + 16.0) * 0.5,
                    }
                };
                draw_semantic_badge(surface, beta_r, "BETA", SemanticBadgeTone::Amber, t);
            }
            let tog_r = if rtl {
                D2D_RECT_F {
                    left: group_r.left + 4.0,
                    top: ry + (row_h - 20.0) * 0.5,
                    right: group_r.left + 40.0,
                    bottom: ry + (row_h + 20.0) * 0.5,
                }
            } else {
                D2D_RECT_F {
                    left: group_r.right - 40.0,
                    top: ry + (row_h - 20.0) * 0.5,
                    right: group_r.right - 4.0,
                    bottom: ry + (row_h + 20.0) * 0.5,
                }
            };
            draw_toggle(
                surface,
                tog_r,
                st.anims.value(
                    FOCUS_ORDER.iter().position(|h| h == hit).unwrap_or(0) as u32,
                    if *on { 1.0 } else { 0.0 },
                    t.motion.toggle_spring,
                ),
                ControlState {
                    hovered: is_hov,
                    pressed: is_press,
                    focused: is_foc,
                    ..ControlState::normal()
                },
                t,
                1.0,
            );
            if is_foc {
                draw_focus_ring(
                    surface,
                    D2D_RECT_F {
                        left: row_rect.left,
                        top: row_rect.top + 3.0,
                        right: row_rect.right,
                        bottom: row_rect.bottom - 3.0,
                    },
                    t.radii.sm,
                    t,
                    1.0,
                );
            }
            st.hits.push((row_rect, *hit));
        }

        // Performance Profile selector
        let seg_top = group_r.bottom + 18.0;
        let seg_r = D2D_RECT_F {
            left: PAD_DIP,
            top: seg_top,
            right: w - PAD_DIP,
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
        let perf_pos = st
            .anims
            .value(PERF_ANIM, sel_idx as f32, t.motion.snappy_spring);
        let seg_rects = draw_segmented_control_animated(
            surface,
            seg_r,
            &perf_labels,
            sel_idx,
            Some(perf_pos),
            hov_idx,
            false,
            t,
            1.0,
            rtl,
        );
        for (i, r) in seg_rects.into_iter().enumerate() {
            if st.kb_nav && st.focused == Some(HitId::Perf(i)) {
                draw_focus_ring(surface, r, t.radii.sm, t, 1.0);
            }
            st.hits.push((r, HitId::Perf(i)));
        }

        // One primary action; the alternative is a quiet link under it.
        let apply_r = D2D_RECT_F {
            left: PAD_DIP,
            top: h - 82.0,
            right: w - PAD_DIP,
            bottom: h - 46.0,
        };
        let skip_r = D2D_RECT_F {
            left: w * 0.5 - 110.0,
            top: h - 40.0,
            right: w * 0.5 + 110.0,
            bottom: h - 12.0,
        };
        draw_button(
            surface,
            skip_r,
            st.lang.t("setup.skip"),
            ButtonVariant::Ghost,
            ControlState {
                hovered: st.hovered == Some(HitId::Skip),
                pressed: st.pressed == Some(HitId::Skip),
                focused: st.kb_nav && st.focused == Some(HitId::Skip),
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
                pressed: st.pressed == Some(HitId::Apply),
                focused: st.kb_nav && st.focused == Some(HitId::Apply),
                ..ControlState::normal()
            },
            t,
            1.0,
            rtl,
        );
        st.hits.push((skip_r, HitId::Skip));
        st.hits.push((apply_r, HitId::Apply));
    }
    frame.finish_immediate(surface)
}

fn render_first_run(st: &mut FirstRunState) {
    let res = draw_first_run_frame(st);
    let lost = res
        .as_ref()
        .err()
        .map(|e| is_device_loss_hr(e.code().0))
        .unwrap_or(false)
        || st
            .surface
            .as_ref()
            .map(|s| s.is_device_lost())
            .unwrap_or(false);
    if lost {
        let hwnd = st.hwnd;
        if let Some(ref mut surface) = st.surface {
            if surface.recover_if_device_lost(hwnd).unwrap_or(false) {
                let _ = draw_first_run_frame(st);
            }
        }
    }
}

fn focus_id_visible(id: HitId, input: &DevicePresetInput) -> bool {
    match id {
        HitId::ToggleBattery => input.has_battery,
        HitId::ToggleWifi => input.has_wifi || input.has_ethernet,
        HitId::ToggleBluetooth => input.has_bluetooth,
        _ => true,
    }
}

fn move_focus(st: &mut FirstRunState, delta: isize) {
    let visible: Vec<HitId> = FOCUS_ORDER
        .iter()
        .copied()
        .filter(|&id| focus_id_visible(id, &st.input))
        .collect();
    if visible.is_empty() {
        return;
    }
    let len = visible.len() as isize;
    let cur = st
        .focused
        .and_then(|f| visible.iter().position(|&x| x == f))
        .map(|i| i as isize);
    let next_idx = match cur {
        Some(i) => (i + delta).rem_euclid(len) as usize,
        None => {
            if delta >= 0 {
                0
            } else {
                (len - 1) as usize
            }
        }
    };
    st.focused = Some(visible[next_idx]);
}

/// Brings the dialog in, or takes it away, blur and content together.
fn fade(hwnd: HWND, opening: bool) {
    glass_gfx::fade_dialog(hwnd, opening, |frame| {
        FR_STATE.with(|c| {
            // Let go before the next message is pumped.
            if let Some(s) = c.try_borrow_mut().ok().as_mut().and_then(|g| g.as_mut()) {
                frame(glass_gfx::DialogLayers {
                    surface: s.surface.as_mut(),
                    blur: s.win11_blur.as_mut(),
                    win10: s.win10_backdrop.as_ref(),
                    animate: s.tokens.motion.enabled,
                });
            }
        });
    });
}

/// Fits the dialog again for the monitor it is on now.
///
/// # Safety
/// `hwnd` is this dialog's window and its state must not be borrowed.
unsafe fn refit(hwnd: HWND) {
    let size = FR_STATE.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| (MODAL_W_DIP, MODAL_H_DIP, s.dpi)))
    });
    if let Some((w, h, dpi)) = size {
        glass_gfx::refit_dialog(hwnd, w, h, dpi);
    }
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
                            st.outcome = Outcome::Cancelled;
                            st.closed = true;
                        }
                    }
                });
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_EXITSIZEMOVE => {
                refit(hwnd);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                    FR_STATE.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                let (new_dpi, r) =
                                    glass_gfx::fit_dpi_change(new_dpi, r, MODAL_W_DIP, MODAL_H_DIP);
                                st.dpi = new_dpi;
                                let scale = new_dpi / 96.0;
                                let x = r.left;
                                let y = r.top;
                                let w_px = (r.right - r.left).max(1);
                                let h_px = (r.bottom - r.top).max(1);
                                st.width_dip = (w_px as f32 / scale).max(320.0);
                                st.height_dip = (h_px as f32 / scale).max(320.0);
                                let rad_px = glass_gfx::dialog_radius(&st.tokens) * scale;
                                if let Some(ref bd) = st.win10_backdrop {
                                    bd.sync_pair_rounded(
                                        hwnd,
                                        HWND_TOPMOST,
                                        x,
                                        y,
                                        w_px,
                                        h_px,
                                        rad_px.round() as i32,
                                        SWP_NOACTIVATE | SWP_NOZORDER,
                                        st.blur_enabled,
                                    );
                                } else {
                                    let _ = SetWindowPos(
                                        hwnd,
                                        None,
                                        x,
                                        y,
                                        w_px,
                                        h_px,
                                        SWP_NOACTIVATE | SWP_NOZORDER,
                                    );
                                }
                                if let Some(ref mut surf) = st.surface {
                                    let _ = surf.resize(w_px as u32, h_px as u32, new_dpi);
                                }
                                if let Some(ref mut blur) = st.win11_blur {
                                    blur.set_window_dark(st.tokens.dark);
                                    blur.update_pill(0.0, 0.0, w_px as f32, h_px as f32, rad_px);
                                }
                                render_first_run(st);
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                FR_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if vk == VK_ESCAPE.0 {
                                st.outcome = Outcome::Cancelled;
                                st.closed = true;
                            } else if vk == VK_TAB.0 {
                                let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                                st.kb_nav = true;
                                move_focus(st, if shift { -1 } else { 1 });
                                render_first_run(st);
                            } else if vk == VK_DOWN.0 || vk == VK_RIGHT.0 {
                                st.kb_nav = true;
                                move_focus(st, 1);
                                render_first_run(st);
                            } else if vk == VK_UP.0 || vk == VK_LEFT.0 {
                                st.kb_nav = true;
                                move_focus(st, -1);
                                render_first_run(st);
                            } else if vk == VK_SPACE.0 {
                                if let Some(f) = st.focused {
                                    apply_hit_action(st, f);
                                    if !st.closed {
                                        render_first_run(st);
                                    }
                                }
                            } else if vk == VK_RETURN.0 {
                                if let Some(f) = st.focused {
                                    apply_hit_action(st, f);
                                    if !st.closed {
                                        render_first_run(st);
                                    }
                                } else {
                                    st.outcome = Outcome::ApplyCustom;
                                    st.closed = true;
                                }
                            }
                        }
                    }
                });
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
                            let glint = st
                                .surface
                                .as_ref()
                                .is_some_and(|s| s.move_pointer(Some((x, y))));
                            if next != st.hovered || glint {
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
                            let changed =
                                st.hovered.take().is_some() || st.pressed.take().is_some();
                            let glint = st.surface.as_ref().is_some_and(|s| s.move_pointer(None));
                            if changed || glint {
                                render_first_run(st);
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                FR_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.pressed.take().is_some() {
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
                let mut should_capture = false;
                FR_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let x = x_px as f32 * 96.0 / st.dpi;
                            let y = y_px as f32 * 96.0 / st.dpi;
                            let hit = st
                                .hits
                                .iter()
                                .rev()
                                .find(|(r, _)| pt_in(*r, x, y))
                                .map(|(_, id)| *id);
                            st.pressed = hit;
                            st.kb_nav = false;
                            st.focused = None;
                            if hit.is_some() {
                                should_capture = true;
                            }
                            render_first_run(st);
                        }
                    }
                });
                if should_capture {
                    let _ = SetCapture(hwnd);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut was_pressed = false;
                FR_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let pressed = st.pressed.take();
                            was_pressed = pressed.is_some();
                            let x = x_px as f32 * 96.0 / st.dpi;
                            let y = y_px as f32 * 96.0 / st.dpi;
                            let hit = st
                                .hits
                                .iter()
                                .rev()
                                .find(|(r, _)| pt_in(*r, x, y))
                                .map(|(_, id)| *id);
                            if let (Some(p), Some(h)) = (pressed, hit) {
                                if p == h {
                                    apply_hit_action(st, h);
                                }
                            }
                            if !st.closed {
                                render_first_run(st);
                            }
                        }
                    }
                });
                // Release capture only after consuming `st.pressed` outside the borrow so
                // synchronous `WM_CAPTURECHANGED` does not cancel mouse clicks.
                if was_pressed {
                    let _ = ReleaseCapture();
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// Shows the hardware-aware First-Run Setup modal.
/// Returns `Some(selection)` if confirmed ("Get Started" or "Use Recommended"),
/// or `None` if dismissed via `Esc` / window close (so re-running from Settings never clobbers config).
pub fn show_first_run_setup(
    theme: &ThemeConfig,
    lang: UiLang,
    input: &DevicePresetInput,
    default_sel: &FirstRunPresetSelection,
) -> Option<FirstRunPresetSelection> {
    let already_open = FR_STATE.with(|c| c.try_borrow().map(|g| g.is_some()).unwrap_or(true));
    if already_open {
        return None;
    }

    // SAFETY: Win32 window registration/creation, backdrop attachment, and modal message loop
    // confined strictly to the STA UI thread with RAII cleanup before `DestroyWindow`.
    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return None;
        };
        FR_REG.with(|r| {
            if let Ok(mut reg) = r.try_borrow_mut() {
                if !*reg {
                    let app_icon = windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                        hinst,
                        glass_gfx::APP_ICON_RES_ID,
                    )
                    .unwrap_or_default();
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(fr_wnd_proc),
                        hInstance: hinst.into(),
                        hIcon: app_icon,
                        hIconSm: app_icon,
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellFirstRun"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        *reg = true;
                    }
                }
            }
        });

        let mon = monitor_from_cursor();
        let dpi = glass_gfx::fit_dpi(mon.dpi.max(96.0), MODAL_W_DIP, MODAL_H_DIP, mon.work_rect);
        let scale = dpi / 96.0;
        let want_w = (MODAL_W_DIP * scale).round() as i32;
        let want_h = (MODAL_H_DIP * scale).round() as i32;
        let margin_px = (12.0 * scale).round() as i32;
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            0,
            0,
            want_w,
            want_h,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterInWorkArea,
            PopupAlignY::CenterInWorkArea,
        );
        let width_dip = (w_px as f32 / scale).max(320.0);
        let height_dip = (h_px as f32 / scale).max(320.0);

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
            return None;
        };

        glass_gfx::cloak_dialog(hwnd, true);
        let Ok(surface) = GfxSurface::new(hwnd, w_px as u32, h_px as u32, dpi) else {
            let _ = DestroyWindow(hwnd);
            return None;
        };

        let tokens = DesignTokens::from_theme(theme);
        let blur_on = tokens.effects.blur_enabled;
        let pop_r = glass_gfx::dialog_radius(&tokens);
        let rad_px = pop_r * scale;
        let mut win11_blur = None;
        let mut win10_backdrop = None;
        if blur_on {
            match os_backdrop_tier() {
                OsBackdropTier::Win11RoundedBlur => {
                    if let Ok(mut b) =
                        RoundedBlurBackdrop::new(hwnd, SurfaceRole::ModalSheet.blur_dip())
                    {
                        b.set_window_dark(tokens.dark);
                        b.update_pill(0.0, 0.0, w_px as f32, h_px as f32, rad_px);
                        win11_blur = Some(b);
                    }
                }
                OsBackdropTier::Win10ClippedGlass => {
                    win10_backdrop = GlassBackdropWindow::new_with_blur(theme.dark_mode, true);
                }
                OsBackdropTier::BasicFallback => {}
            }
        }

        let mut st = FirstRunState {
            hwnd,
            surface: Some(surface),
            win11_blur,
            win10_backdrop,
            blur_enabled: blur_on,
            dpi,
            width_dip,
            height_dip,
            tokens,
            lang,
            input: input.clone(),
            sel: *default_sel,
            hovered: None,
            pressed: None,
            focused: None,
            kb_nav: false,
            hits: Vec::new(),
            tracking_mouse: false,
            closed: false,
            anims: ControlAnims::default(),
            outcome: Outcome::Cancelled,
        };
        render_first_run(&mut st);

        let has_win10_bd = st.win10_backdrop.is_some();
        if let Some(ref bd) = st.win10_backdrop {
            bd.sync_pair_rounded(
                hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                rad_px.round() as i32,
                SWP_SHOWWINDOW,
                blur_on,
            );
        }

        let stored = FR_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(st);
                true
            } else {
                false
            }
        });
        if !stored {
            let _ = DestroyWindow(hwnd);
            return None;
        }

        let _modal = ActiveModalGuard::register(hwnd);
        if !has_win10_bd {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        fade(hwnd, true);
        let _ = SetForegroundWindow(hwnd);

        glass_gfx::run_modal_frame_loop(
            || {
                FR_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| (s.closed, s.anims.is_moving())))
                        .unwrap_or((true, false))
                })
            },
            || {
                FR_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let moving = st.anims.step(&st.tokens.motion);
                            render_first_run(st);
                            return moving;
                        }
                    }
                    false
                })
            },
        );

        fade(hwnd, false);
        let result = FR_STATE.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
                .and_then(|mut s| {
                    let _ = s.hwnd;
                    s.win11_blur = None;
                    s.win10_backdrop = None;
                    s.surface = None;
                    match s.outcome {
                        Outcome::ApplyCustom => Some(s.sel),
                        Outcome::UseRecommended => Some(*default_sel),
                        Outcome::Cancelled => None,
                    }
                })
        });
        if IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_actions_toggle_switch_perf_and_commit() {
        let input = DevicePresetInput {
            has_battery: true,
            has_wifi: true,
            has_ethernet: false,
            has_bluetooth: true,
            keyboard_layout_count: 2,
            monitor_count: 1,
            logical_cores: 16,
            total_ram_mb: 16384,
            is_software_warp_only: false,
            os_dark_theme: true,
            os_reduced_motion: false,
            gpu_name: "Test GPU".into(),
        };
        let mut st = FirstRunState {
            hwnd: HWND::default(),
            surface: None,
            win11_blur: None,
            win10_backdrop: None,
            blur_enabled: true,
            dpi: 96.0,
            width_dip: MODAL_W_DIP,
            height_dip: MODAL_H_DIP,
            tokens: DesignTokens::from_theme(&ThemeConfig::default()),
            lang: UiLang::En,
            input: input.clone(),
            sel: FirstRunPresetSelection::from_device(&input),
            hovered: None,
            pressed: None,
            focused: None,
            kb_nav: false,
            hits: Vec::new(),
            tracking_mouse: false,
            closed: false,
            anims: ControlAnims::default(),
            outcome: Outcome::Cancelled,
        };

        let init_dock = st.sel.dock_enabled;
        apply_hit_action(&mut st, HitId::ToggleDock);
        assert_eq!(st.sel.dock_enabled, !init_dock);

        apply_hit_action(&mut st, HitId::Perf(0));
        assert_eq!(st.sel.perf_profile, PerformanceProfile::LowResource);
        apply_hit_action(&mut st, HitId::Perf(2));
        assert_eq!(st.sel.perf_profile, PerformanceProfile::HighQuality);
        apply_hit_action(&mut st, HitId::Perf(1));
        assert_eq!(st.sel.perf_profile, PerformanceProfile::Balanced);

        apply_hit_action(&mut st, HitId::Skip);
        assert!(st.closed);
        assert!(matches!(st.outcome, Outcome::UseRecommended));

        st.closed = false;
        apply_hit_action(&mut st, HitId::Apply);
        assert!(st.closed);
        assert!(matches!(st.outcome, Outcome::ApplyCustom));
    }
}
