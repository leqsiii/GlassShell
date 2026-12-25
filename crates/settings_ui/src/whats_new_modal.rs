//! Reusable post-update **What's New** Liquid Glass popup.
//!
//! Reads directly from `glass_core::CURRENT_HIGHLIGHTS` so future releases only need to
//! update one table + i18n strings. Click any feature row to jump straight to its Settings tab.

use crate::model::SettingsTab;
use glass_core::{
    meta::APP_VERSION, SemanticBadgeTone, SurfaceRole, ThemeConfig, UiLang, CURRENT_HIGHLIGHTS,
};
use glass_gfx::{
    clamp_popup_rect_in_work_area, dpi_from_wm_dpichanged, draw_button, draw_dialog_frame,
    draw_focus_ring, draw_semantic_badge, draw_vec_check, draw_vec_file_doc, draw_vec_gamepad,
    draw_vec_music_note, draw_vec_speaker, draw_vec_timer, draw_vec_widgets_grid,
    is_device_loss_hr, monitor_from_cursor, os_backdrop_tier, ActiveModalGuard, ButtonVariant,
    ControlState, DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, OsBackdropTier,
    PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign,
};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ROUNDED_RECT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN,
    VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, IsWindow,
    LoadCursorW, PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetWindowPos, ShowWindow,
    TranslateMessage, HMENU, HWND_TOPMOST, IDC_ARROW, MSG, SWP_NOACTIVATE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_SHOW, WM_CAPTURECHANGED, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_EXITSIZEMOVE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const MODAL_W: f32 = 520.0;
const PAD: f32 = 32.0;
/// Where the highlights start, and the room kept under them for the button and the link.
const LIST_TOP: f32 = 96.0;
const FOOTER_H: f32 = 92.0;
const ROW_H: f32 = 64.0;

fn desired_modal_height() -> f32 {
    (LIST_TOP + FOOTER_H + CURRENT_HIGHLIGHTS.len() as f32 * ROW_H).clamp(260.0, 640.0)
}

pub fn tab_from_id(id: &str) -> SettingsTab {
    match id {
        "general" => SettingsTab::General,
        "dock" => SettingsTab::Dock,
        "start_menu" => SettingsTab::StartMenu,
        "previews" => SettingsTab::Previews,
        "topbar" => SettingsTab::TopBar,
        "island" => SettingsTab::Island,
        "displays" => SettingsTab::Displays,
        "spaces" => SettingsTab::Spaces,
        "appearance" => SettingsTab::Appearance,
        "wallpaper" => SettingsTab::Wallpaper,
        "animations" => SettingsTab::Animations,
        "music" => SettingsTab::Music,
        "performance" => SettingsTab::Performance,
        "battery" => SettingsTab::Battery,
        "powertools" => SettingsTab::PowerTools,
        "notifications" => SettingsTab::NotificationsPrivacy,
        "backup" => SettingsTab::BackupRestore,
        "footprint" => SettingsTab::FootprintCleanup,
        "updates" => SettingsTab::UpdatesAbout,
        _ => SettingsTab::General,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WnHit {
    Feature(usize),
    Changelog,
    Close,
}

struct WnState {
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
    hovered: Option<WnHit>,
    pressed: Option<WnHit>,
    focused: Option<WnHit>,
    kb_nav: bool,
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

fn apply_wn_hit(st: &mut WnState, hit: WnHit) {
    match hit {
        WnHit::Feature(i) => {
            if let Some(it) = CURRENT_HIGHLIGHTS.get(i) {
                st.jump_tab = Some(tab_from_id(it.target_tab_id));
            }
            st.closed = true;
        }
        WnHit::Changelog => {
            glass_win_shell::open_url_in_browser(glass_core::meta::GITHUB_CHANGELOG_URL);
        }
        WnHit::Close => {
            st.closed = true;
        }
    }
}

fn move_wn_focus(st: &mut WnState, delta: isize) {
    let total = CURRENT_HIGHLIGHTS.len() + 2;
    let cur = match st.focused {
        Some(WnHit::Feature(i)) if i < CURRENT_HIGHLIGHTS.len() => Some(i as isize),
        Some(WnHit::Changelog) => Some(CURRENT_HIGHLIGHTS.len() as isize),
        Some(WnHit::Close) => Some((CURRENT_HIGHLIGHTS.len() + 1) as isize),
        _ => None,
    };
    let next = match cur {
        Some(i) => (i + delta).rem_euclid(total as isize) as usize,
        None => {
            if delta >= 0 {
                0
            } else {
                total - 1
            }
        }
    };
    st.focused = if next < CURRENT_HIGHLIGHTS.len() {
        Some(WnHit::Feature(next))
    } else if next == CURRENT_HIGHLIGHTS.len() {
        Some(WnHit::Changelog)
    } else {
        Some(WnHit::Close)
    };
}

fn draw_wn_frame(st: &mut WnState) -> windows::core::Result<()> {
    let Some(ref surface) = st.surface else {
        return Ok(());
    };
    st.hits.clear();
    let t = &st.tokens;
    let rtl = st.lang.is_rtl();
    let w = st.width_dip;
    let h = st.height_dip;
    let frame = surface.begin_frame_guard();

    // SAFETY: Direct2D draw calls strictly scoped within `frame`.
    unsafe {
        let ctx = &surface.d2d_ctx;
        ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        draw_dialog_frame(surface, w, h, t, 1.0);
        let ver_text = format!("v{APP_VERSION}");
        for (text, size, weight, color, top, bottom) in [
            (
                st.lang.t("wn.title"),
                glass_core::T_DISPLAY,
                FontWeight::Bold,
                t.text,
                28.0,
                58.0,
            ),
            (
                ver_text.as_str(),
                t.typography.caption,
                FontWeight::Regular,
                t.text_secondary,
                60.0,
                78.0,
            ),
        ] {
            if let (Ok(f), Ok(b)) = (
                surface.create_font_ex(size, weight, TextAlign::Center, rtl),
                surface.get_or_create_brush(color),
            ) {
                surface.draw_text_single_line_centered_ellipsis(
                    text,
                    &f,
                    D2D_RECT_F {
                        left: PAD,
                        top,
                        right: w - PAD,
                        bottom,
                    },
                    &b,
                );
            }
        }
        let badge_font = surface
            .create_font_ex(
                t.typography.badge.max(9.0),
                FontWeight::SemiBold,
                TextAlign::Center,
                rtl,
            )
            .ok();

        // Borderless hairline highlights list (zero nested box, no redundant NEW badges)
        let g_top = LIST_TOP;
        let max_g_bottom = (h - FOOTER_H).max(g_top + ROW_H);
        let row_h = if !CURRENT_HIGHLIGHTS.is_empty() {
            ((max_g_bottom - g_top) / CURRENT_HIGHLIGHTS.len() as f32).min(ROW_H)
        } else {
            ROW_H
        };
        let g_rect = D2D_RECT_F {
            left: PAD,
            top: g_top,
            right: w - PAD,
            bottom: g_top + CURRENT_HIGHLIGHTS.len() as f32 * row_h,
        };

        for (i, item) in CURRENT_HIGHLIGHTS.iter().enumerate() {
            let ry = g_top + i as f32 * row_h;
            let row_r = D2D_RECT_F {
                left: g_rect.left,
                top: ry,
                right: g_rect.right,
                bottom: ry + row_h,
            };
            let is_hov = st.hovered == Some(WnHit::Feature(i));
            let is_press = st.pressed == Some(WnHit::Feature(i));
            let is_foc = st.kb_nav && st.focused == Some(WnHit::Feature(i));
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
                                left: row_r.left,
                                top: row_r.top + 3.0,
                                right: row_r.right,
                                bottom: row_r.bottom - 3.0,
                            },
                            radiusX: t.radii.sm,
                            radiusY: t.radii.sm,
                        },
                        &hb,
                    );
                }
            }
            if is_foc {
                draw_focus_ring(
                    surface,
                    D2D_RECT_F {
                        left: row_r.left,
                        top: row_r.top + 3.0,
                        right: row_r.right,
                        bottom: row_r.bottom - 3.0,
                    },
                    t.radii.sm,
                    t,
                    1.0,
                );
            }
            // Leading icon: one per highlight, in the accent colour.
            let icon_cx = if rtl {
                g_rect.right - 18.0
            } else {
                g_rect.left + 18.0
            };
            let icon_cy = ry + row_h * 0.5;
            let icon_c = t.accent;
            let _ = match item.id {
                "lyrics" => draw_vec_music_note(surface, icon_cx, icon_cy, 24.0, icon_c),
                "app_volume" => draw_vec_speaker(surface, icon_cx, icon_cy, 24.0, icon_c, false),
                "focus_timer" => draw_vec_timer(surface, icon_cx, icon_cy, 24.0, icon_c),
                "start_menu" => {
                    glass_gfx::draw_vec_start_menu(surface, icon_cx, icon_cy, 24.0, icon_c)
                }
                "recent_files" => draw_vec_file_doc(surface, icon_cx, icon_cy, 24.0, icon_c, false),
                "devices" => draw_vec_gamepad(surface, icon_cx, icon_cy, 24.0, icon_c),
                "since_1_1" => draw_vec_widgets_grid(surface, icon_cx, icon_cy, 24.0, icon_c),
                _ => draw_vec_check(surface, icon_cx, icon_cy, 24.0, icon_c),
            };

            let tl = if rtl { g_rect.left } else { g_rect.left + 52.0 };
            let tr = if rtl {
                g_rect.right - 52.0
            } else {
                g_rect.right
            };
            let show_beta = item.id == "lyrics";
            let beta_txt = st.lang.t("common.beta");
            let beta_w = if show_beta {
                badge_font
                    .as_ref()
                    .map(|bf| (surface.measure_text_width(beta_txt, bf) + 14.0).clamp(38.0, 74.0))
                    .unwrap_or(44.0)
            } else {
                0.0
            };
            let (title_l, title_r, beta_r) = if show_beta {
                let gap = 8.0;
                if rtl {
                    (
                        tl + beta_w + gap,
                        tr,
                        Some(D2D_RECT_F {
                            left: tl,
                            top: ry + 8.0,
                            right: tl + beta_w,
                            bottom: ry + 26.0,
                        }),
                    )
                } else {
                    (
                        tl,
                        tr - beta_w - gap,
                        Some(D2D_RECT_F {
                            left: tr - beta_w,
                            top: ry + 8.0,
                            right: tr,
                            bottom: ry + 26.0,
                        }),
                    )
                }
            } else {
                (tl, tr, None)
            };
            if let (Ok(tf), Ok(tb)) = (
                surface.create_font_ex(
                    t.typography.body,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                ),
                surface.get_or_create_brush(t.text),
            ) {
                surface.draw_text_wrapped_ellipsis(
                    st.lang.t(item.title_key),
                    &tf,
                    D2D_RECT_F {
                        left: title_l,
                        top: ry + 7.0,
                        right: title_r,
                        bottom: ry + 27.0,
                    },
                    &tb,
                );
            }
            // A quiet credit for the fix; a name and a heart need no translation.
            if item.id == "smoother" {
                let align = if rtl {
                    TextAlign::Leading
                } else {
                    TextAlign::Trailing
                };
                if let (Ok(f), Ok(b)) = (
                    surface.create_font_ex(t.typography.caption, FontWeight::Regular, align, rtl),
                    surface.get_or_create_brush(t.text_secondary),
                ) {
                    surface.draw_text_wrapped_ellipsis(
                        "♥ xCDZ4",
                        &f,
                        D2D_RECT_F {
                            left: tl,
                            top: ry + 8.0,
                            right: tr,
                            bottom: ry + 27.0,
                        },
                        &b,
                    );
                }
            }
            if let Some(br) = beta_r {
                draw_semantic_badge(surface, br, beta_txt, SemanticBadgeTone::Amber, t);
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
                surface.draw_text_wrapped_ellipsis(
                    st.lang.t(item.desc_key),
                    &df,
                    D2D_RECT_F {
                        left: tl,
                        top: ry + 27.0,
                        right: tr,
                        bottom: ry + row_h - 5.0,
                    },
                    &sb,
                );
            }
            st.hits.push((row_r, WnHit::Feature(i)));
        }

        let got_r = D2D_RECT_F {
            left: PAD,
            top: h - FOOTER_H + 12.0,
            right: w - PAD,
            bottom: h - FOOTER_H + 48.0,
        };
        let ch_r = D2D_RECT_F {
            left: w * 0.5 - 90.0,
            top: got_r.bottom + 6.0,
            right: w * 0.5 + 90.0,
            bottom: got_r.bottom + 34.0,
        };
        let ch_lbl = format!("{} ↗", st.lang.t("upd.changelog"));
        draw_button(
            surface,
            ch_r,
            &ch_lbl,
            ButtonVariant::Ghost,
            ControlState {
                hovered: st.hovered == Some(WnHit::Changelog),
                pressed: st.pressed == Some(WnHit::Changelog),
                focused: st.kb_nav && st.focused == Some(WnHit::Changelog),
                ..ControlState::normal()
            },
            t,
            1.0,
            rtl,
        );
        draw_button(
            surface,
            got_r,
            st.lang.t("wn.got_it"),
            ButtonVariant::Primary,
            ControlState {
                hovered: st.hovered == Some(WnHit::Close),
                pressed: st.pressed == Some(WnHit::Close),
                focused: st.focused == Some(WnHit::Close),
                ..ControlState::normal()
            },
            t,
            1.0,
            rtl,
        );
        st.hits.push((ch_r, WnHit::Changelog));
        st.hits.push((got_r, WnHit::Close));
    }
    frame.finish_immediate(surface)
}

fn render_wn(st: &mut WnState) {
    let res = draw_wn_frame(st);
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
                let _ = draw_wn_frame(st);
            }
        }
    }
}

/// Brings the dialog in, or takes it away, blur and content together.
fn fade(hwnd: HWND, opening: bool) {
    glass_gfx::fade_dialog(hwnd, opening, |frame| {
        WN_STATE.with(|c| {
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
    let size = WN_STATE.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| (MODAL_W, desired_modal_height(), s.dpi)))
    });
    if let Some((w, h, dpi)) = size {
        glass_gfx::refit_dialog(hwnd, w, h, dpi);
    }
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
            WM_DISPLAYCHANGE | WM_EXITSIZEMOVE => {
                refit(hwnd);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                    WN_STATE.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                let (new_dpi, r) = glass_gfx::fit_dpi_change(
                                    new_dpi,
                                    r,
                                    MODAL_W,
                                    desired_modal_height(),
                                );
                                st.dpi = new_dpi;
                                let scale = new_dpi / 96.0;
                                let x = r.left;
                                let y = r.top;
                                let w_px = (r.right - r.left).max(1);
                                let h_px = (r.bottom - r.top).max(1);
                                st.width_dip = (w_px as f32 / scale).max(320.0);
                                st.height_dip = (h_px as f32 / scale).max(240.0);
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
                                render_wn(st);
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                WN_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if vk == VK_ESCAPE.0 {
                                st.closed = true;
                            } else if vk == VK_TAB.0 {
                                let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                                st.kb_nav = true;
                                move_wn_focus(st, if shift { -1 } else { 1 });
                                render_wn(st);
                            } else if vk == VK_DOWN.0 {
                                st.kb_nav = true;
                                move_wn_focus(st, 1);
                                render_wn(st);
                            } else if vk == VK_UP.0 {
                                st.kb_nav = true;
                                move_wn_focus(st, -1);
                                render_wn(st);
                            } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                                if let Some(f) = st.focused {
                                    apply_wn_hit(st, f);
                                } else {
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
                            let glint = st
                                .surface
                                .as_ref()
                                .is_some_and(|s| s.move_pointer(Some((x, y))));
                            if next != st.hovered || glint {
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
                            let changed =
                                st.hovered.take().is_some() || st.pressed.take().is_some();
                            let glint = st.surface.as_ref().is_some_and(|s| s.move_pointer(None));
                            if changed || glint {
                                render_wn(st);
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                WN_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.pressed.take().is_some() {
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
                let mut capture = false;
                WN_STATE.with(|c| {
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
                                capture = true;
                            }
                            render_wn(st);
                        }
                    }
                });
                if capture {
                    let _ = SetCapture(hwnd);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut was_pressed = false;
                WN_STATE.with(|c| {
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
                                    apply_wn_hit(st, h);
                                }
                            }
                            if !st.closed {
                                render_wn(st);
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

/// Shows the reusable **What's New** popup. Returns `Some(tab)` if the user clicked a feature row.
pub fn show_whats_new_modal(theme: &ThemeConfig, lang: UiLang) -> Option<SettingsTab> {
    let already_open = WN_STATE.with(|c| c.try_borrow().map(|g| g.is_some()).unwrap_or(true));
    if already_open {
        return None;
    }

    // SAFETY: Win32 window registration/creation, backdrop attachment, and modal loop on UI thread.
    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return None;
        };
        WN_REG.with(|r| {
            if let Ok(mut reg) = r.try_borrow_mut() {
                if !*reg {
                    let app_icon = windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                        hinst,
                        glass_gfx::APP_ICON_RES_ID,
                    )
                    .unwrap_or_default();
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(wn_wnd_proc),
                        hInstance: hinst.into(),
                        hIcon: app_icon,
                        hIconSm: app_icon,
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellWhatsNew"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        *reg = true;
                    }
                }
            }
        });

        let mon = monitor_from_cursor();
        let dpi = glass_gfx::fit_dpi(
            mon.dpi.max(96.0),
            MODAL_W,
            desired_modal_height(),
            mon.work_rect,
        );
        let scale = dpi / 96.0;
        let want_w = (MODAL_W * scale).round() as i32;
        let want_h = (desired_modal_height() * scale).round() as i32;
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
        let height_dip = (h_px as f32 / scale).max(240.0);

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

        glass_gfx::cloak_dialog(hwnd, true);
        let Ok(surface) = GfxSurface::new(hwnd, w_px as u32, h_px as u32, dpi) else {
            let _ = DestroyWindow(hwnd);
            return None;
        };

        let tokens = DesignTokens::from_theme(theme);
        let blur_on = tokens.effects.blur_enabled;
        let rad_px = glass_gfx::dialog_radius(&tokens) * scale;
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

        let mut st = WnState {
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
            hovered: None,
            pressed: None,
            focused: None,
            kb_nav: false,
            hits: Vec::new(),
            tracking: false,
            closed: false,
            jump_tab: None,
        };
        render_wn(&mut st);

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

        let stored = WN_STATE.with(|c| {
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

        fade(hwnd, false);
        let jump = WN_STATE.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
                .and_then(|mut s| {
                    s.win11_blur = None;
                    s.win10_backdrop = None;
                    s.surface = None;
                    s.jump_tab
                })
        });
        if IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();
        jump
    }
}
