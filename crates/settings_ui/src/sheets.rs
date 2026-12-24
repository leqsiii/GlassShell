//! Unified GlassShell Modal Sheet family (`R_POPOVER = 24 DIP`, `SurfaceRole::ModalSheet 84%`
//! + parent-scrimmed presentation, single Primary CTA, `Esc` dismissal, zero raw `MessageBoxW`).

use glass_core::backup::BackupCategory;
use glass_core::{ThemeConfig, UiLang};
use glass_gfx::{
    clamp_popup_rect_in_work_area, draw_button, draw_dialog_frame, draw_segmented_control_animated,
    draw_toggle, force_foreground_window, monitor_from_cursor, ActiveModalGuard, ButtonVariant,
    ControlAnims, ControlState, DesignTokens, FontWeight, GfxSurface, PopupAlignX, PopupAlignY,
    TextAlign, DIALOG_PAD,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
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
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, RegisterClassExW, SetWindowPos,
    ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW, SWP_SHOWWINDOW, SW_SHOW, WM_CAPTURECHANGED,
    WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_EXITSIZEMOVE, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const SHEET_W: f32 = 448.0;
const BUTTON_H: f32 = 32.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SheetKind {
    RestoreBackup,
    CleanUninstall,
    ResetAll,
    DiagnosticsSummary,
    LegacyMigration,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SheetHit {
    Scope(usize),
    ToggleKeepBackups,
    Cancel,
    Primary,
}

struct SheetState {
    surface: Option<GfxSurface>,
    tokens: DesignTokens,
    lang: UiLang,
    kind: SheetKind,
    w: f32,
    h: f32,
    dpi: f32,
    title: String,
    subtitle: String,
    bullets: Vec<String>,
    anims: ControlAnims,
    mono_path: Option<String>,
    cancel_lbl: String,
    primary_lbl: String,
    primary_danger: bool,
    scope: BackupCategory,
    keep_backups: bool,
    hovered: Option<SheetHit>,
    pressed: Option<SheetHit>,
    hits: Vec<(D2D_RECT_F, SheetHit)>,
    tracking: bool,
    accepted: bool,
    closed: bool,
    /// Height the last frame needed; the window is sized to it.
    content_h: f32,
}

thread_local! {
    static SHEET_ST: RefCell<Option<SheetState>> = const { RefCell::new(None) };
    static SHEET_REG: RefCell<bool> = const { RefCell::new(false) };
}
static SHEET_OPEN: AtomicBool = AtomicBool::new(false);

fn pt_in(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn scope_to_idx(cat: BackupCategory) -> usize {
    match cat {
        BackupCategory::All => 0,
        BackupCategory::Appearance => 1,
        BackupCategory::DockAndTopBar => 2,
        BackupCategory::PerformanceAndPowerTools => 3,
        BackupCategory::GeneralAndSystem => 0,
    }
}

fn idx_to_scope(idx: usize) -> BackupCategory {
    match idx {
        1 => BackupCategory::Appearance,
        2 => BackupCategory::DockAndTopBar,
        3 => BackupCategory::PerformanceAndPowerTools,
        _ => BackupCategory::All,
    }
}

impl SheetState {
    fn render(&mut self) {
        let Some(ref surface) = self.surface else {
            return;
        };
        let t = self.tokens;
        let rtl = self.lang.is_rtl();
        self.hits.clear();
        let frame = surface.begin_frame_guard();
        unsafe {
            let ctx = &surface.d2d_ctx;
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            draw_dialog_frame(surface, self.w, self.h, &t, 1.0);
            let inner = self.w - DIALOG_PAD * 2.0;
            let mut cy = DIALOG_PAD;
            if let (Ok(tf), Ok(tb)) = (
                surface.create_font_ex(
                    glass_core::T_TITLE,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    rtl,
                ),
                surface.get_or_create_brush(t.text),
            ) {
                let h = surface.measure_wrapped_height(&self.title, &tf, inner);
                surface.draw_text_wrapped_ellipsis(
                    &self.title,
                    &tf,
                    D2D_RECT_F {
                        left: DIALOG_PAD,
                        top: cy,
                        right: self.w - DIALOG_PAD,
                        bottom: cy + h,
                    },
                    &tb,
                );
                cy += h + 8.0;
            }
            if let (Ok(sf), Ok(sb)) = (
                surface.create_font_ex(
                    glass_core::T_SECONDARY,
                    FontWeight::Regular,
                    TextAlign::Center,
                    rtl,
                ),
                surface.get_or_create_brush(t.text_secondary),
            ) {
                let h = surface.measure_wrapped_height(&self.subtitle, &sf, inner);
                surface.draw_text_wrapped_ellipsis(
                    &self.subtitle,
                    &sf,
                    D2D_RECT_F {
                        left: DIALOG_PAD,
                        top: cy,
                        right: self.w - DIALOG_PAD,
                        bottom: cy + h,
                    },
                    &sb,
                );
                cy += h + 14.0;
            }

            if let (Ok(bf), Ok(bb)) = (
                surface.create_font_ex(
                    glass_core::T_SECONDARY,
                    FontWeight::Regular,
                    TextAlign::Center,
                    rtl,
                ),
                surface.get_or_create_brush(t.text_secondary),
            ) {
                for line in &self.bullets {
                    let line = line.trim_start_matches(['▪', '•', ' ']);
                    let h = surface.measure_wrapped_height(line, &bf, inner);
                    surface.draw_text_wrapped_ellipsis(
                        line,
                        &bf,
                        D2D_RECT_F {
                            left: DIALOG_PAD,
                            top: cy,
                            right: self.w - DIALOG_PAD,
                            bottom: cy + h,
                        },
                        &bb,
                    );
                    cy += h + 8.0;
                }
            }

            if let Some(ref mp) = self.mono_path {
                cy += 6.0;
                if let (Ok(mf), Ok(mb)) = (
                    surface.create_mono_font(
                        glass_core::T_CAPTION,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        false,
                    ),
                    surface.get_or_create_brush(t.text_secondary),
                ) {
                    let h = surface.measure_wrapped_height(mp, &mf, inner - 20.0);
                    let path_r = D2D_RECT_F {
                        left: DIALOG_PAD,
                        top: cy,
                        right: self.w - DIALOG_PAD,
                        bottom: cy + h + 16.0,
                    };
                    if let Ok(pb) = surface.get_or_create_brush(t.seg_track_bg) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: path_r,
                                radiusX: t.radii.control,
                                radiusY: t.radii.control,
                            },
                            &pb,
                        );
                    }
                    surface.draw_text_wrapped_ellipsis(
                        mp,
                        &mf,
                        D2D_RECT_F {
                            left: path_r.left + 10.0,
                            top: path_r.top + 8.0,
                            right: path_r.right - 10.0,
                            bottom: path_r.bottom - 8.0,
                        },
                        &mb,
                    );
                    cy = path_r.bottom;
                }
            }

            if self.kind == SheetKind::RestoreBackup {
                cy += 10.0;
                let labels = [
                    self.lang.t("common.all"),
                    self.lang.t("tab.appearance"),
                    self.lang.t("set.dock_and_bar"),
                    self.lang.t("bak.perf_tools"),
                ];
                let seg_r = D2D_RECT_F {
                    left: DIALOG_PAD,
                    top: cy,
                    right: self.w - DIALOG_PAD,
                    bottom: cy + 30.0,
                };
                let hov_i = match self.hovered {
                    Some(SheetHit::Scope(i)) => Some(i),
                    _ => None,
                };
                let pos =
                    self.anims
                        .value(0, scope_to_idx(self.scope) as f32, t.motion.snappy_spring);
                let rects = draw_segmented_control_animated(
                    surface,
                    seg_r,
                    &labels,
                    scope_to_idx(self.scope),
                    Some(pos),
                    hov_i,
                    false,
                    &t,
                    1.0,
                    rtl,
                );
                for (i, r) in rects.into_iter().enumerate() {
                    self.hits.push((r, SheetHit::Scope(i)));
                }
                cy = seg_r.bottom;
            } else if matches!(self.kind, SheetKind::CleanUninstall | SheetKind::ResetAll) {
                cy += 10.0;
                let row_r = D2D_RECT_F {
                    left: DIALOG_PAD,
                    top: cy,
                    right: self.w - DIALOG_PAD,
                    bottom: cy + 34.0,
                };
                let lbl = if self.kind == SheetKind::CleanUninstall {
                    self.lang.t("sheet.keep_backups_toggle")
                } else {
                    self.lang.t("sheet.backup_before_reset")
                };
                if let (Ok(rf), Ok(rb)) = (
                    surface.create_font_ex(
                        glass_core::T_SECONDARY,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                    ),
                    surface.get_or_create_brush(t.text),
                ) {
                    let text_r = D2D_RECT_F {
                        left: if rtl { row_r.left + 52.0 } else { row_r.left },
                        top: row_r.top,
                        right: if rtl { row_r.right } else { row_r.right - 52.0 },
                        bottom: row_r.bottom,
                    };
                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                    ctx.DrawText(
                        &lw,
                        &rf,
                        &text_r,
                        &rb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                let tog_left = if rtl { row_r.left } else { row_r.right - 38.0 };
                let tog_r = D2D_RECT_F {
                    left: tog_left,
                    top: row_r.top + 7.0,
                    right: tog_left + 38.0,
                    bottom: row_r.bottom - 7.0,
                };
                draw_toggle(
                    surface,
                    tog_r,
                    self.anims.value(
                        1,
                        if self.keep_backups { 1.0 } else { 0.0 },
                        t.motion.toggle_spring,
                    ),
                    ControlState {
                        hovered: self.hovered == Some(SheetHit::ToggleKeepBackups),
                        pressed: self.pressed == Some(SheetHit::ToggleKeepBackups),
                        ..ControlState::normal()
                    },
                    &t,
                    1.0,
                );
                self.hits.push((row_r, SheetHit::ToggleKeepBackups));
                cy = row_r.bottom;
            }

            // Footer: two equal buttons, stacked when a translation would not fit half.
            cy += 18.0;
            let half = (inner - 10.0) * 0.5;
            let stacked = surface
                .create_font_ex(
                    glass_core::T_BODY,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    rtl,
                )
                .map(|f| {
                    [&self.cancel_lbl, &self.primary_lbl]
                        .iter()
                        .any(|l| surface.measure_text_width(l, &f) + 24.0 > half)
                })
                .unwrap_or(false);
            let btn = |left: f32, top: f32, width: f32| D2D_RECT_F {
                left,
                top,
                right: left + width,
                bottom: top + BUTTON_H,
            };
            let (can_r, pri_r) = if stacked {
                (
                    btn(DIALOG_PAD, cy + BUTTON_H + 8.0, inner),
                    btn(DIALOG_PAD, cy, inner),
                )
            } else {
                let first = btn(DIALOG_PAD, cy, half);
                let second = btn(DIALOG_PAD + half + 10.0, cy, half);
                if rtl {
                    (second, first)
                } else {
                    (first, second)
                }
            };
            self.content_h = can_r.bottom.max(pri_r.bottom) + DIALOG_PAD;
            draw_button(
                surface,
                can_r,
                &self.cancel_lbl,
                ButtonVariant::Secondary,
                ControlState {
                    hovered: self.hovered == Some(SheetHit::Cancel),
                    pressed: self.pressed == Some(SheetHit::Cancel),
                    ..ControlState::normal()
                },
                &t,
                1.0,
                rtl,
            );
            draw_button(
                surface,
                pri_r,
                &self.primary_lbl,
                if self.primary_danger {
                    ButtonVariant::Danger
                } else {
                    ButtonVariant::Primary
                },
                ControlState {
                    hovered: self.hovered == Some(SheetHit::Primary),
                    pressed: self.pressed == Some(SheetHit::Primary),
                    ..ControlState::normal()
                },
                &t,
                1.0,
                rtl,
            );
            self.hits.push((can_r, SheetHit::Cancel));
            self.hits.push((pri_r, SheetHit::Primary));
        }
        let _ = frame.finish_immediate(surface);
    }
}

/// Brings the dialog in, or takes it away, blur and content together.
fn fade(hwnd: HWND, opening: bool) {
    glass_gfx::fade_dialog(hwnd, opening, |frame| {
        SHEET_ST.with(|c| {
            // Let go before the next message is pumped.
            if let Some(s) = c.try_borrow_mut().ok().as_mut().and_then(|g| g.as_mut()) {
                frame(glass_gfx::DialogLayers {
                    surface: s.surface.as_mut(),
                    blur: None,
                    win10: None,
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
    let size = SHEET_ST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| (SHEET_W, s.content_h, s.dpi)))
    });
    if let Some((w, h, dpi)) = size {
        glass_gfx::refit_dialog(hwnd, w, h, dpi);
    }
}

unsafe extern "system" fn sheet_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            glass_gfx::WM_APP_GFX_DEVICE_LOST => {
                SHEET_ST.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if let Some(ref mut surface) = st.surface {
                                if surface.recover_from_device_loss(hwnd, "settings") {
                                    st.render();
                                }
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_CLOSE | WM_DESTROY => {
                SHEET_ST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.closed = true;
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                SHEET_ST.with(|c| {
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
                                st.render();
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                SHEET_ST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.tracking = false;
                            let glint = st.surface.as_ref().is_some_and(|s| s.move_pointer(None));
                            if st.hovered.take().is_some() || glint {
                                st.render();
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                SHEET_ST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.pressed = None;
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut capture = false;
                SHEET_ST.with(|c| {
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
                            capture = hit.is_some();
                            st.render();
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
                let mut had_capture = false;
                SHEET_ST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let pressed = st.pressed.take();
                            had_capture = pressed.is_some();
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
                                    match h {
                                        SheetHit::Scope(i) => {
                                            st.scope = idx_to_scope(i);
                                        }
                                        SheetHit::ToggleKeepBackups => {
                                            st.keep_backups = !st.keep_backups;
                                        }
                                        SheetHit::Cancel => {
                                            st.accepted = false;
                                            st.closed = true;
                                        }
                                        SheetHit::Primary => {
                                            st.accepted = true;
                                            st.closed = true;
                                        }
                                    }
                                }
                            }
                            if !st.closed {
                                st.render();
                            }
                        }
                    }
                });
                if had_capture {
                    let _ = ReleaseCapture();
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_EXITSIZEMOVE => {
                refit(hwnd);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if let Some((new_dpi, r)) = glass_gfx::dpi_from_wm_dpichanged(wparam, lparam) {
                    SHEET_ST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                let (dpi, r) =
                                    glass_gfx::fit_dpi_change(new_dpi, r, SHEET_W, st.content_h);
                                st.dpi = dpi;
                                let (w, h) = (r.right - r.left, r.bottom - r.top);
                                if let Err(e) = SetWindowPos(
                                    hwnd,
                                    HWND_TOPMOST,
                                    r.left,
                                    r.top,
                                    w,
                                    h,
                                    SWP_SHOWWINDOW,
                                ) {
                                    glass_core::logging::log_msg(
                                        glass_core::LogLevel::Warn,
                                        "sheet",
                                        &format!("move failed: {e}"),
                                    );
                                }
                                if let Some(ref mut surface) = st.surface {
                                    if let Err(e) = surface.resize(w as u32, h as u32, dpi) {
                                        glass_core::logging::log_msg(
                                            glass_core::LogLevel::Warn,
                                            "sheet",
                                            &format!("resize failed: {e}"),
                                        );
                                    }
                                }
                                st.render();
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                SHEET_ST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if vk == VK_ESCAPE.0 {
                                st.accepted = false;
                                st.closed = true;
                            } else if vk == VK_RETURN.0 && !st.primary_danger {
                                st.accepted = true;
                                st.closed = true;
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

#[allow(clippy::too_many_arguments)]
fn run_sheet(
    theme: &ThemeConfig,
    lang: UiLang,
    kind: SheetKind,
    title: String,
    subtitle: String,
    bullets: Vec<String>,
    mono_path: Option<String>,
    cancel_lbl: String,
    primary_lbl: String,
    primary_danger: bool,
    initial_scope: BackupCategory,
    initial_keep_backups: bool,
) -> Option<(BackupCategory, bool)> {
    if SHEET_OPEN.swap(true, Ordering::SeqCst) {
        return None;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            SHEET_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    // A first guess; the first frame measures the text and the window follows.
    let h_dip = 260.0_f32;

    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return None;
        };
        SHEET_REG.with(|reg| {
            if let Ok(mut ok) = reg.try_borrow_mut() {
                if !*ok {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(sheet_wnd_proc),
                        hInstance: hinst.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellModalSheet"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        *ok = true;
                    }
                }
            }
        });

        let mon = monitor_from_cursor();
        let dpi = glass_gfx::fit_dpi(mon.dpi.max(96.0), SHEET_W, h_dip, mon.work_rect);
        let scale = dpi / 96.0;
        let want_w = (SHEET_W * scale).round() as i32;
        let want_h = (h_dip * scale).round() as i32;
        let margin_px = (12.0 * scale).round() as i32;
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            0,
            0,
            want_w,
            want_h,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterInWorkArea,
            PopupAlignY::UpperFraction(0.40),
        );

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellModalSheet"),
            w!("GlassShell"),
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
        let tokens = DesignTokens::solid_window(theme);
        let mut st = SheetState {
            surface: Some(surface),
            tokens,
            lang,
            kind,
            w: w_px as f32 / scale,
            h: h_px as f32 / scale,
            dpi,
            title,
            subtitle,
            bullets,
            anims: ControlAnims::default(),
            mono_path,
            cancel_lbl,
            primary_lbl,
            primary_danger,
            scope: initial_scope,
            keep_backups: initial_keep_backups,
            hovered: None,
            pressed: None,
            hits: Vec::new(),
            tracking: false,
            accepted: false,
            closed: false,
            content_h: 0.0,
        };
        st.render();
        // The content height is known now: fit again, in case it is taller than the screen.
        let dpi = glass_gfx::fit_dpi(mon.dpi.max(96.0), SHEET_W, st.content_h, mon.work_rect);
        let scale = dpi / 96.0;
        st.dpi = dpi;
        let w_px = (SHEET_W * scale).round() as i32;
        let want_h = (st.content_h * scale).round() as i32;
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            0,
            0,
            w_px,
            want_h,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterInWorkArea,
            PopupAlignY::UpperFraction(0.40),
        );
        st.h = h_px as f32 / scale;
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
        if let Some(ref mut surface) = st.surface {
            if let Err(e) = surface.resize(w_px as u32, h_px as u32, dpi) {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "sheet",
                    &format!("resize failed: {e}"),
                );
            }
        }
        st.render();
        SHEET_ST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(st);
            }
        });
        let _modal = ActiveModalGuard::register(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);
        fade(hwnd, true);

        glass_gfx::run_modal_frame_loop(
            || {
                SHEET_ST.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| (s.closed, s.anims.is_moving())))
                        .unwrap_or((true, false))
                })
            },
            || {
                SHEET_ST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let moving = st.anims.step(&st.tokens.motion);
                            st.render();
                            return moving;
                        }
                    }
                    false
                })
            },
        );

        fade(hwnd, false);
        let res = SHEET_ST.with(|c| {
            c.try_borrow_mut().ok().and_then(|mut g| {
                let s = g.take()?;
                s.accepted.then_some((s.scope, s.keep_backups))
            })
        });
        drop(_modal);
        let _ = DestroyWindow(hwnd);
        glass_gfx::trim_gpu_memory();
        res
    }
}

/// Modal Sheet for restoring a backup `.zip`: displays metadata + `Restore Scope` segmented bar.
pub fn show_restore_backup_sheet(
    theme: &ThemeConfig,
    lang: UiLang,
    file_name: &str,
    version: &str,
    size_bytes: u64,
    default_scope: BackupCategory,
) -> Option<BackupCategory> {
    let kb = (size_bytes as f64 / 1024.0).max(0.1);
    run_sheet(
        theme,
        lang,
        SheetKind::RestoreBackup,
        lang.t("backup.import_zip").to_string(),
        format!("{file_name} · v{version} · {kb:.1} KB"),
        vec![lang.t("sheet.auto_backup_note").into()],
        None,
        lang.t("common.cancel").to_string(),
        lang.t("backup.import_zip").to_string(),
        false,
        default_scope,
        true,
    )
    .map(|(scope, _)| scope)
}

/// Modal Sheet for `Reset All` defaults, replacing raw Win32 `MessageBoxW`.
pub fn show_reset_all_sheet(theme: &ThemeConfig, lang: UiLang) -> Option<bool> {
    run_sheet(
        theme,
        lang,
        SheetKind::ResetAll,
        lang.t("set.reset_confirm_title").to_string(),
        lang.t("set.reset_confirm_msg").to_string(),
        vec![
            lang.t("sheet.reset_scope").into(),
            lang.t("sheet.reset_keeps").into(),
        ],
        None,
        lang.t("common.cancel").to_string(),
        lang.t("common.reset_defaults").to_string(),
        true,
        BackupCategory::All,
        true,
    )
    .map(|(_, keep_backups)| keep_backups)
}

/// Modal Sheet for `Clean Uninstall`, replacing raw Win32 `MessageBoxW`.
pub fn show_clean_uninstall_sheet(theme: &ThemeConfig, lang: UiLang) -> Option<bool> {
    run_sheet(
        theme,
        lang,
        SheetKind::CleanUninstall,
        lang.t("app.clean_uninstall_title").to_string(),
        // The buttons ask the question; the lines below say what happens.
        lang.t("set.uninstall_prompt")
            .split("\n\n")
            .next()
            .unwrap_or_default()
            .to_string(),
        vec![
            lang.t("sheet.uninstall_restores").into(),
            lang.t("sheet.uninstall_removes").into(),
        ],
        None,
        lang.t("common.cancel").to_string(),
        lang.t("cleanup.uninstall_btn").to_string(),
        true,
        BackupCategory::All,
        true,
    )
    .map(|(_, keep_backups)| keep_backups)
}

/// Modal Sheet confirming redacted Diagnostics `.zip` export with `Open Folder` & `Done`.
pub fn show_diagnostics_summary_sheet(theme: &ThemeConfig, lang: UiLang, zip_path: &str) -> bool {
    run_sheet(
        theme,
        lang,
        SheetKind::DiagnosticsSummary,
        lang.t("sheet.diag_title").to_string(),
        lang.t("sheet.diag_desc").into(),
        vec![],
        Some(zip_path.to_string()),
        lang.t("common.done").to_string(),
        lang.t("bak.open_folder").to_string(),
        false,
        BackupCategory::All,
        true,
    )
    .is_some()
}

/// One-time Modal Sheet offering atomic copy + byte-size verification + safe cleanup
/// of a legacy `%APPDATA%\GlassShell` directory alongside portable `Data/`.
pub fn show_legacy_migration_sheet(legacy_bytes: u64, lang: UiLang, theme: &ThemeConfig) -> bool {
    let size_label = if legacy_bytes >= 1_048_576 {
        format!("{:.1} MB", legacy_bytes as f64 / 1_048_576.0)
    } else {
        format!("{:.1} KB", (legacy_bytes as f64 / 1024.0).max(0.1))
    };
    run_sheet(
        theme,
        lang,
        SheetKind::LegacyMigration,
        lang.t("sheet.legacy_title").to_string(),
        lang.t("sheet.legacy_sub").to_string(),
        vec![
            lang.t("sheet.legacy_bullet_copy").to_string(),
            lang.t("sheet.legacy_bullet_verify").to_string(),
        ],
        Some(format!(r"%APPDATA%\GlassShell · {size_label}")),
        lang.t("sheet.legacy_keep_btn").to_string(),
        lang.t("sheet.legacy_migrate_btn").to_string(),
        false,
        BackupCategory::All,
        true,
    )
    .is_some()
}
