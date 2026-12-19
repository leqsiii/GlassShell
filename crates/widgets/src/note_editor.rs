use glass_core::{Spring, ThemeConfig, UiLang};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, contrasting_text_on, dpi_from_wm_dpichanged,
    draw_liquid_glass_card, draw_specular_rim, force_foreground_window, is_windows_11_or_newer,
    monitor_from_cursor, monitor_from_point, ActiveModalGuard, DesignTokens, FontWeight,
    GfxSurface, GlassBackdropWindow, PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_A,
    VK_BACK, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_RETURN, VK_TAB, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetWindowRect,
    LoadCursorW, PeekMessageW, PostQuitMessage, RegisterClassExW, SetCursor, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, WaitMessage, HMENU, HTCLIENT, HWND_TOPMOST,
    IDC_ARROW, IDC_SIZEALL, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_SHOW, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_SETCURSOR,
    WM_WINDOWPOSCHANGED, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

const EDITOR_W: f32 = 396.0;
const EDITOR_H: f32 = 304.0;
const MAX_TITLE_CHARS: usize = 64;
const MAX_BODY_CHARS: usize = 1200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteHit {
    CloseBtn,
    TitleBox,
    BodyBox,
    CancelBtn,
    SaveBtn,
}

enum NoteBackdrop {
    Win11(RoundedBlurBackdrop),
    Win10(GlassBackdropWindow),
    None,
}

struct NoteEditorState {
    hwnd: HWND,
    surface: GfxSurface,
    backdrop: NoteBackdrop,
    tokens: DesignTokens,
    lang: UiLang,
    dpi: f32,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    title: String,
    body: String,
    focus_body: bool,
    select_all: bool,
    suppress_next_enter: bool,
    hovered: Option<NoteHit>,
    pressed: Option<NoteHit>,
    tracking_mouse: bool,
    dragging: bool,
    drag_start_cursor: POINT,
    drag_start_win: POINT,
    open_spring: Spring,
    press_spring: Spring,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    saved: bool,
    closed: bool,
    destroyed: bool,
}

thread_local! {
    static NOTE_EDITOR: RefCell<Option<NoteEditorState>> = const { RefCell::new(None) };
    static NOTE_EDITOR_REG: RefCell<bool> = const { RefCell::new(false) };
}
static NOTE_EDITOR_OPEN: AtomicBool = AtomicBool::new(false);

fn close_btn_rect() -> D2D_RECT_F {
    D2D_RECT_F {
        left: EDITOR_W - 42.0,
        top: 14.0,
        right: EDITOR_W - 16.0,
        bottom: 40.0,
    }
}

fn title_rect() -> D2D_RECT_F {
    D2D_RECT_F {
        left: 18.0,
        top: 50.0,
        right: EDITOR_W - 18.0,
        bottom: 84.0,
    }
}

fn body_rect() -> D2D_RECT_F {
    D2D_RECT_F {
        left: 18.0,
        top: 94.0,
        right: EDITOR_W - 18.0,
        bottom: EDITOR_H - 58.0,
    }
}

fn cancel_rect() -> D2D_RECT_F {
    D2D_RECT_F {
        left: EDITOR_W - 186.0,
        top: EDITOR_H - 44.0,
        right: EDITOR_W - 106.0,
        bottom: EDITOR_H - 14.0,
    }
}

fn save_rect() -> D2D_RECT_F {
    D2D_RECT_F {
        left: EDITOR_W - 98.0,
        top: EDITOR_H - 44.0,
        right: EDITOR_W - 18.0,
        bottom: EDITOR_H - 14.0,
    }
}

fn contains(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn scale_rect(r: D2D_RECT_F, factor: f32) -> D2D_RECT_F {
    let cx = (r.left + r.right) * 0.5;
    let cy = (r.top + r.bottom) * 0.5;
    let hw = (r.right - r.left) * 0.5 * factor;
    let hh = (r.bottom - r.top) * 0.5 * factor;
    D2D_RECT_F {
        left: cx - hw,
        top: cy - hh,
        right: cx + hw,
        bottom: cy + hh,
    }
}

/// Safely reads UTF-16 text from the Windows clipboard, bounded by `GlobalSize` and `max_chars`.
fn read_clipboard_text_bounded(max_chars: usize) -> Option<String> {
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        struct ClipGuard;
        impl Drop for ClipGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseClipboard();
                }
            }
        }
        let _cg = ClipGuard;

        let handle = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
        let hmem = HGLOBAL(handle.0);
        let byte_len = GlobalSize(hmem);
        if byte_len < 2 {
            return None;
        }
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            return None;
        }
        // SAFETY: `GlobalLock` succeeded and returned a valid memory block of at least `byte_len` bytes.
        let max_u16 = (byte_len / 2).min(max_chars.saturating_mul(2).saturating_add(16));
        let slice = std::slice::from_raw_parts(ptr as *const u16, max_u16);
        let nul_pos = slice.iter().position(|&u| u == 0).unwrap_or(slice.len());
        let text = String::from_utf16_lossy(&slice[..nul_pos]);
        let _ = GlobalUnlock(hmem);
        Some(text)
    }
}

impl NoteEditorState {
    fn hit_test(&self, x: f32, y: f32) -> Option<NoteHit> {
        if contains(close_btn_rect(), x, y) {
            return Some(NoteHit::CloseBtn);
        }
        if contains(title_rect(), x, y) {
            return Some(NoteHit::TitleBox);
        }
        if contains(body_rect(), x, y) {
            return Some(NoteHit::BodyBox);
        }
        if contains(cancel_rect(), x, y) {
            return Some(NoteHit::CancelBtn);
        }
        if contains(save_rect(), x, y) {
            return Some(NoteHit::SaveBtn);
        }
        None
    }

    fn kick_anim(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
            self.animating = true;
        }
    }

    fn request_close(&mut self, save: bool) {
        if self.closing {
            return;
        }
        self.saved = save;
        self.closing = true;
        if !self.tokens.motion.enabled {
            self.closed = true;
            self.animating = false;
            return;
        }
        self.open_spring.config = self.tokens.motion.close_spring;
        self.open_spring.set_target(0.0);
        self.kick_anim();
    }

    fn sync_backdrop(&mut self, show: bool) {
        let rad_px = (self.tokens.radius_window * self.dpi / 96.0).round();
        match &mut self.backdrop {
            NoteBackdrop::Win11(bd) => {
                if show && self.tokens.effects.blur_enabled {
                    bd.update_pill(0.0, 0.0, self.w_px as f32, self.h_px as f32, rad_px);
                } else {
                    bd.set_visible(false);
                }
            }
            NoteBackdrop::Win10(bd) => {
                if show && self.tokens.effects.blur_enabled {
                    bd.sync_pair_rounded(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.x_px,
                        self.y_px,
                        self.w_px,
                        self.h_px,
                        rad_px as i32,
                        SWP_NOACTIVATE,
                        true,
                    );
                } else {
                    bd.hide();
                }
            }
            NoteBackdrop::None => {}
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.05);
        self.last_frame = now;
        let m = self.tokens.motion;
        let a1 = m.step_spring(&mut self.open_spring, dt);
        let a2 = m.step_spring(&mut self.press_spring, dt);
        if self.closing && self.open_spring.value <= 0.04 {
            self.closed = true;
            self.animating = false;
            self.sync_backdrop(false);
            return;
        }
        self.animating = a1 || a2 || self.closing;
        self.render();
    }

    fn render(&mut self) {
        let t = &self.tokens;
        let rtl = self.lang.is_rtl();
        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        let press_scale = self.press_spring.value.clamp(0.94, 1.0);

        let frame = self.surface.begin_frame_guard();
        let draw_res = (|| -> Option<()> {
            unsafe {
                let ctx = &self.surface.d2d_ctx;
                let scale = 0.95 + 0.05 * open_t;
                let lift_y = (1.0 - open_t) * 8.0;
                let cx = EDITOR_W * 0.5;
                let cy = EDITOR_H * 0.5;
                let root_mat = Matrix3x2 {
                    M11: scale,
                    M12: 0.0,
                    M21: 0.0,
                    M22: scale,
                    M31: cx * (1.0 - scale),
                    M32: cy * (1.0 - scale) + lift_y,
                };
                ctx.SetTransform(&root_mat);

                let full = D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: EDITOR_W - 0.5,
                    bottom: EDITOR_H - 0.5,
                };
                draw_liquid_glass_card(
                    &self.surface,
                    full,
                    t.radius_window,
                    t,
                    self.dragging,
                    false,
                    open_t,
                );

                // Adaptive frost scrim for crisp readability over vivid wallpapers
                let scrim_col = if t.dark {
                    D2D1_COLOR_F {
                        r: 0.07,
                        g: 0.08,
                        b: 0.12,
                        a: 0.46 * open_t,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 0.97,
                        g: 0.98,
                        b: 1.0,
                        a: 0.52 * open_t,
                    }
                };
                if let Ok(scrim_b) = self.surface.get_or_create_brush(scrim_col) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: full,
                            radiusX: t.radius_window,
                            radiusY: t.radius_window,
                        },
                        &scrim_b,
                    );
                }
                draw_specular_rim(&self.surface, full, t.radius_window, t, 0.85 * open_t);

                // Top-center drag pill
                if let Ok(gb) = self.surface.get_or_create_brush(color_with_alpha(
                    t.text_secondary,
                    if self.dragging { 0.72 } else { 0.38 } * open_t,
                )) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: EDITOR_W * 0.5 - 18.0,
                                top: 6.0,
                                right: EDITOR_W * 0.5 + 18.0,
                                bottom: 9.5,
                            },
                            radiusX: 1.75,
                            radiusY: 1.75,
                        },
                        &gb,
                    );
                }

                let f_title = self
                    .surface
                    .create_font_ex(14.5, FontWeight::SemiBold, TextAlign::Leading, rtl)
                    .ok()?;
                let f_body = self
                    .surface
                    .create_font_ex(13.0, FontWeight::Regular, TextAlign::Leading, rtl)
                    .ok()?;
                let f_btn = self
                    .surface
                    .create_font_ex(12.5, FontWeight::SemiBold, TextAlign::Center, rtl)
                    .ok()?;

                let tb = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.text, open_t))
                    .ok()?;
                let sb = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.text_secondary, open_t))
                    .ok()?;
                let ab = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.accent, open_t))
                    .ok()?;
                let ib = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.surface_idle, open_t))
                    .ok()?;

                let hdr: Vec<u16> = self
                    .lang
                    .t("widgets.notes_edit_title")
                    .encode_utf16()
                    .collect();
                ctx.DrawText(
                    &hdr,
                    &f_title,
                    &D2D_RECT_F {
                        left: 18.0,
                        top: 16.0,
                        right: EDITOR_W - 50.0,
                        bottom: 42.0,
                    },
                    &tb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                // Circular close button
                let cl_r = if self.pressed == Some(NoteHit::CloseBtn) {
                    scale_rect(close_btn_rect(), press_scale)
                } else {
                    close_btn_rect()
                };
                let cl_hov = self.hovered == Some(NoteHit::CloseBtn);
                if let Ok(cb) = self.surface.get_or_create_brush(if cl_hov {
                    color_with_alpha(t.surface_hover, 0.96 * open_t)
                } else {
                    color_with_alpha(t.pill_glass_bg, 0.72 * open_t)
                }) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: cl_r,
                            radiusX: 13.0,
                            radiusY: 13.0,
                        },
                        &cb,
                    );
                }
                let xw: Vec<u16> = "×".encode_utf16().collect();
                ctx.DrawText(
                    &xw,
                    &f_btn,
                    &cl_r,
                    if cl_hov { &tb } else { &sb },
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                // Title input box
                let tr = title_rect();
                let tr_rr = D2D1_ROUNDED_RECT {
                    rect: tr,
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                ctx.FillRoundedRectangle(&tr_rr, &ib);
                if !self.focus_body && self.select_all && !self.title.is_empty() {
                    if let Ok(sel_b) = self
                        .surface
                        .get_or_create_brush(color_with_alpha(t.accent, 0.24 * open_t))
                    {
                        ctx.FillRoundedRectangle(&tr_rr, &sel_b);
                    }
                }
                if !self.focus_body {
                    ctx.DrawRoundedRectangle(&tr_rr, &ab, 1.5, None);
                }
                let title_empty = self.title.is_empty();
                let title_disp = if title_empty && self.focus_body {
                    self.lang.t("widgets.kind_notes").to_string()
                } else if !self.focus_body {
                    if title_empty {
                        "|".to_string()
                    } else {
                        format!("{}|", self.title)
                    }
                } else {
                    self.title.clone()
                };
                let tw: Vec<u16> = title_disp.encode_utf16().collect();
                ctx.DrawText(
                    &tw,
                    &f_title,
                    &D2D_RECT_F {
                        left: tr.left + 10.0,
                        top: tr.top + 5.0,
                        right: tr.right - 10.0,
                        bottom: tr.bottom - 4.0,
                    },
                    if title_empty && self.focus_body {
                        &sb
                    } else {
                        &tb
                    },
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                // Body input box
                let br = body_rect();
                let br_rr = D2D1_ROUNDED_RECT {
                    rect: br,
                    radiusX: t.radii.card,
                    radiusY: t.radii.card,
                };
                ctx.FillRoundedRectangle(&br_rr, &ib);
                if self.focus_body && self.select_all && !self.body.is_empty() {
                    if let Ok(sel_b) = self
                        .surface
                        .get_or_create_brush(color_with_alpha(t.accent, 0.22 * open_t))
                    {
                        ctx.FillRoundedRectangle(&br_rr, &sel_b);
                    }
                }
                if self.focus_body {
                    ctx.DrawRoundedRectangle(&br_rr, &ab, 1.5, None);
                }
                let body_empty = self.body.is_empty();
                let body_disp = if body_empty && !self.focus_body {
                    self.lang.t("widgets.notes_placeholder").to_string()
                } else if self.focus_body {
                    if body_empty {
                        "|".to_string()
                    } else {
                        format!("{}|", self.body)
                    }
                } else {
                    self.body.clone()
                };
                let base_brush: ID2D1Brush = if body_empty && !self.focus_body {
                    sb.clone().into()
                } else {
                    tb.clone().into()
                };
                self.surface.draw_text_wrapped_ellipsis(
                    &body_disp,
                    &f_body,
                    D2D_RECT_F {
                        left: br.left + 10.0,
                        top: br.top + 8.0,
                        right: br.right - 10.0,
                        bottom: br.bottom - 8.0,
                    },
                    &base_brush,
                );

                // Cancel button
                let cr = if self.pressed == Some(NoteHit::CancelBtn) {
                    scale_rect(cancel_rect(), press_scale)
                } else {
                    cancel_rect()
                };
                let cr_rr = D2D1_ROUNDED_RECT {
                    rect: cr,
                    radiusX: t.radii.control,
                    radiusY: t.radii.control,
                };
                if let Ok(cb) =
                    self.surface
                        .get_or_create_brush(if self.hovered == Some(NoteHit::CancelBtn) {
                            color_with_alpha(t.surface_hover, open_t)
                        } else {
                            color_with_alpha(t.pill_glass_bg, open_t)
                        })
                {
                    ctx.FillRoundedRectangle(&cr_rr, &cb);
                }
                draw_specular_rim(&self.surface, cr, t.radii.control, t, 0.75 * open_t);
                let cw: Vec<u16> = self.lang.t("common.cancel").encode_utf16().collect();
                ctx.DrawText(
                    &cw,
                    &f_btn,
                    &cr,
                    &sb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                // Save button
                let sr = if self.pressed == Some(NoteHit::SaveBtn) {
                    scale_rect(save_rect(), press_scale)
                } else {
                    save_rect()
                };
                let sr_rr = D2D1_ROUNDED_RECT {
                    rect: sr,
                    radiusX: t.radii.control,
                    radiusY: t.radii.control,
                };
                let save_col = if self.hovered == Some(NoteHit::SaveBtn) {
                    color_with_alpha(t.accent, open_t)
                } else {
                    color_with_alpha(t.accent, 0.90 * open_t)
                };
                if let Ok(sb_acc) = self.surface.get_or_create_brush(save_col) {
                    ctx.FillRoundedRectangle(&sr_rr, &sb_acc);
                }
                if let Ok(on_acc) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(contrasting_text_on(t.accent), open_t))
                {
                    let sw: Vec<u16> = self.lang.t("common.save").encode_utf16().collect();
                    ctx.DrawText(
                        &sw,
                        &f_btn,
                        &sr,
                        &on_acc,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                ctx.SetTransform(&Matrix3x2::identity());
            }
            Some(())
        })();
        let _ = draw_res;
        if let Err(e) = frame.finish_immediate(&self.surface) {
            let _ = self.surface.recover_after_error(self.hwnd, e.code().0);
        }
    }
}

unsafe extern "system" fn note_editor_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        note_editor_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn note_editor_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let dragging = NOTE_EDITOR.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| s.dragging))
                        .unwrap_or(false)
                });
                let cursor_id = if dragging { IDC_SIZEALL } else { IDC_ARROW };
                let _ = SetCursor(LoadCursorW(None, cursor_id).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                NOTE_EDITOR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.dpi = new_dpi;
                            st.x_px = r.left;
                            st.y_px = r.top;
                            st.w_px = (EDITOR_W * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (EDITOR_H * new_dpi / 96.0).round().max(1.0) as i32;
                            let _ = SetWindowPos(
                                hwnd,
                                HWND_TOPMOST,
                                st.x_px,
                                st.y_px,
                                st.w_px,
                                st.h_px,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                            let _ = st.surface.resize(st.w_px as u32, st.h_px as u32, new_dpi);
                            st.sync_backdrop(true);
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGED => {
            NOTE_EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let mut rc = RECT::default();
                        if GetWindowRect(hwnd, &mut rc).is_ok() {
                            st.x_px = rc.left;
                            st.y_px = rc.top;
                            if let NoteBackdrop::Win10(ref bd) = st.backdrop {
                                if st.tokens.effects.blur_enabled && !st.closing {
                                    bd.move_behind(
                                        hwnd,
                                        rc.left,
                                        rc.top,
                                        rc.right - rc.left,
                                        rc.bottom - rc.top,
                                    );
                                }
                            }
                        }
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CAPTURECHANGED => {
            NOTE_EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.dragging {
                            st.dragging = false;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut move_pos: Option<(i32, i32)> = None;
            NOTE_EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.dragging {
                            let mut cur = POINT::default();
                            if GetCursorPos(&mut cur).is_ok() {
                                let nx = st.drag_start_win.x + (cur.x - st.drag_start_cursor.x);
                                let ny = st.drag_start_win.y + (cur.y - st.drag_start_cursor.y);
                                if nx != st.x_px || ny != st.y_px {
                                    st.x_px = nx;
                                    st.y_px = ny;
                                    move_pos = Some((nx, ny));
                                }
                            }
                            return;
                        }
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
                        let next = st.hit_test(x, y);
                        if next != st.hovered {
                            st.hovered = next;
                            st.render();
                        }
                    }
                }
            });
            if let Some((nx, ny)) = move_pos {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    nx,
                    ny,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            NOTE_EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.tracking_mouse = false;
                        if st.hovered.is_some() || st.pressed.is_some() {
                            st.hovered = None;
                            st.pressed = None;
                            st.press_spring.set_target(1.0);
                            st.kick_anim();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut start_drag = false;
            NOTE_EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        if let Some(hit) = st.hit_test(x, y) {
                            st.pressed = Some(hit);
                            if matches!(
                                hit,
                                NoteHit::CloseBtn | NoteHit::CancelBtn | NoteHit::SaveBtn
                            ) && st.tokens.motion.enabled
                            {
                                st.press_spring.set_target(0.95);
                                st.kick_anim();
                            }
                            st.render();
                        } else {
                            let mut cur = POINT::default();
                            let _ = GetCursorPos(&mut cur);
                            st.dragging = true;
                            st.drag_start_cursor = cur;
                            st.drag_start_win = POINT {
                                x: st.x_px,
                                y: st.y_px,
                            };
                            start_drag = true;
                            st.render();
                        }
                    }
                }
            });
            if start_drag {
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut was_dragging = false;
            NOTE_EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.dragging {
                            st.dragging = false;
                            was_dragging = true;
                            let center = POINT {
                                x: st.x_px + st.w_px / 2,
                                y: st.y_px + st.h_px / 2,
                            };
                            let mon = monitor_from_point(center);
                            let min_x = mon.work_rect.left - st.w_px + 80;
                            let max_x = (mon.work_rect.right - 80).max(min_x);
                            let cx = st.x_px.clamp(min_x, max_x);
                            let min_y = mon.work_rect.top;
                            let max_y = (mon.work_rect.bottom - 56).max(min_y);
                            let cy = st.y_px.clamp(min_y, max_y);
                            if cx != st.x_px || cy != st.y_px {
                                st.x_px = cx;
                                st.y_px = cy;
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND_TOPMOST,
                                    cx,
                                    cy,
                                    0,
                                    0,
                                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            }
                            st.render();
                            return;
                        }
                        let pressed = st.pressed.take();
                        st.press_spring.set_target(1.0);
                        st.kick_anim();
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        if let Some(hit) = st.hit_test(x, y).filter(|&h| pressed == Some(h)) {
                            match hit {
                                NoteHit::TitleBox => {
                                    st.focus_body = false;
                                    st.select_all = false;
                                    st.render();
                                }
                                NoteHit::BodyBox => {
                                    st.focus_body = true;
                                    st.select_all = false;
                                    st.render();
                                }
                                NoteHit::CloseBtn | NoteHit::CancelBtn => {
                                    st.request_close(false);
                                }
                                NoteHit::SaveBtn => {
                                    st.request_close(true);
                                }
                            }
                        } else {
                            st.render();
                        }
                    }
                }
            });
            if was_dragging {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            NOTE_EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            st.request_close(false);
                        } else if vk == VK_TAB.0 {
                            st.focus_body = !st.focus_body;
                            st.select_all = false;
                            st.render();
                        } else if ctrl && vk == VK_A.0 {
                            st.select_all = true;
                            st.render();
                        } else if ctrl && vk == VK_V.0 {
                            let limit = if st.focus_body {
                                MAX_BODY_CHARS
                            } else {
                                MAX_TITLE_CHARS
                            };
                            if let Some(raw) = read_clipboard_text_bounded(limit) {
                                if st.select_all {
                                    if st.focus_body {
                                        st.body.clear();
                                    } else {
                                        st.title.clear();
                                    }
                                    st.select_all = false;
                                }
                                let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
                                if st.focus_body {
                                    let mut cur_len = st.body.chars().count();
                                    for ch in normalized.chars() {
                                        if cur_len >= MAX_BODY_CHARS {
                                            break;
                                        }
                                        if ch == '\n' || !ch.is_control() {
                                            st.body.push(ch);
                                            cur_len += 1;
                                        }
                                    }
                                } else {
                                    let mut cur_len = st.title.chars().count();
                                    for ch in normalized.chars() {
                                        if cur_len >= MAX_TITLE_CHARS {
                                            break;
                                        }
                                        if ch == '\n' {
                                            st.title.push(' ');
                                            cur_len += 1;
                                        } else if !ch.is_control() {
                                            st.title.push(ch);
                                            cur_len += 1;
                                        }
                                    }
                                }
                                st.render();
                            }
                        } else if vk == VK_RETURN.0 && (ctrl || !st.focus_body) {
                            if ctrl {
                                st.suppress_next_enter = true;
                                st.request_close(true);
                            } else {
                                // Prevent the translated `WM_CHAR('\r')` from injecting a stray
                                // leading newline into the body field right after switching focus.
                                st.suppress_next_enter = true;
                                st.focus_body = true;
                                st.select_all = false;
                                st.render();
                            }
                        } else if vk == VK_DELETE.0 {
                            if st.select_all {
                                if st.focus_body {
                                    st.body.clear();
                                } else {
                                    st.title.clear();
                                }
                                st.select_all = false;
                                st.render();
                            }
                        } else if vk == VK_BACK.0 {
                            if st.select_all {
                                if st.focus_body {
                                    st.body.clear();
                                } else {
                                    st.title.clear();
                                }
                                st.select_all = false;
                            } else if st.focus_body {
                                st.body.pop();
                            } else {
                                st.title.pop();
                            }
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CHAR => {
            let code = wparam.0 as u32;
            if let Some(ch) = char::from_u32(code) {
                if ch == '\r' || (!ch.is_control() && ch != '\t') {
                    NOTE_EDITOR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                if ch == '\r' {
                                    if st.suppress_next_enter {
                                        st.suppress_next_enter = false;
                                    } else if st.focus_body {
                                        if st.select_all {
                                            st.body.clear();
                                            st.select_all = false;
                                        }
                                        if st.body.chars().count() < MAX_BODY_CHARS {
                                            st.body.push('\n');
                                            st.render();
                                        }
                                    }
                                } else if st.focus_body {
                                    if st.select_all {
                                        st.body.clear();
                                        st.select_all = false;
                                    }
                                    if st.body.chars().count() < MAX_BODY_CHARS {
                                        st.body.push(ch);
                                        st.render();
                                    }
                                } else {
                                    if st.select_all {
                                        st.title.clear();
                                        st.select_all = false;
                                    }
                                    if st.title.chars().count() < MAX_TITLE_CHARS {
                                        st.title.push(ch);
                                        st.render();
                                    }
                                }
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            NOTE_EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.closed = true;
                        if msg == WM_DESTROY {
                            st.destroyed = true;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Opens a draggable, spring-animated native Liquid Glass Note Editor modal and returns
/// `Some((title, body))` when saved.
pub fn show_note_editor(
    initial_title: &str,
    initial_body: &str,
    lang: UiLang,
    theme: &ThemeConfig,
) -> Option<(String, String)> {
    if NOTE_EDITOR_OPEN.swap(true, Ordering::SeqCst) {
        return None;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            let taken = NOTE_EDITOR.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()));
            if let Some(st) = taken {
                let hwnd = st.hwnd;
                drop(st);
                unsafe {
                    if windows::Win32::UI::WindowsAndMessaging::IsWindow(hwnd).as_bool() {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
            NOTE_EDITOR_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        NOTE_EDITOR_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(note_editor_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellWidgetNoteEditor"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let w_px = (EDITOR_W * dpi / 96.0).round() as i32;
        let h_px = (EDITOR_H * dpi / 96.0).round() as i32;
        let cx = (mon.work_rect.left + mon.work_rect.right) / 2;
        let cy = (mon.work_rect.top + mon.work_rect.bottom) / 2;
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            cx,
            cy,
            w_px,
            h_px,
            mon.work_rect,
            16,
            PopupAlignX::CenterInWorkArea,
            PopupAlignY::CenterInWorkArea,
        );

        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellWidgetNoteEditor"),
            w!("Edit Note"),
            WS_POPUP,
            x_px,
            y_px,
            w_px,
            h_px,
            HWND::default(),
            HMENU::default(),
            hinst,
            None,
        )
        .ok()?;

        let tokens = DesignTokens::from_theme(theme);
        let backdrop = if tokens.effects.blur_enabled {
            if is_windows_11_or_newer() {
                match RoundedBlurBackdrop::new(hwnd, tokens.effects.blur_sigma) {
                    Ok(bd) => NoteBackdrop::Win11(bd),
                    Err(_) => GlassBackdropWindow::new_with_blur(tokens.dark, true)
                        .map(NoteBackdrop::Win10)
                        .unwrap_or(NoteBackdrop::None),
                }
            } else {
                GlassBackdropWindow::new_with_blur(tokens.dark, true)
                    .map(NoteBackdrop::Win10)
                    .unwrap_or(NoteBackdrop::None)
            }
        } else {
            NoteBackdrop::None
        };
        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
            drop(backdrop);
            let _ = DestroyWindow(hwnd);
            return None;
        };

        let motion_on = tokens.motion.enabled;
        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if motion_on {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let press_spring = Spring::new(1.0, tokens.motion.snappy_spring);

        let mut st = NoteEditorState {
            hwnd,
            surface,
            backdrop,
            tokens,
            lang,
            dpi,
            x_px,
            y_px,
            w_px,
            h_px,
            title: initial_title.to_string(),
            body: initial_body.to_string(),
            focus_body: true,
            select_all: false,
            suppress_next_enter: false,
            hovered: None,
            pressed: None,
            tracking_mouse: false,
            dragging: false,
            drag_start_cursor: POINT::default(),
            drag_start_win: POINT::default(),
            open_spring,
            press_spring,
            closing: false,
            animating: motion_on,
            last_frame: Instant::now(),
            saved: false,
            closed: false,
            destroyed: false,
        };
        st.sync_backdrop(true);
        st.render();
        NOTE_EDITOR.with(|c| *c.borrow_mut() = Some(st));
        let _modal = ActiveModalGuard::register_transient(hwnd);
        let _ = SetWindowTextW(hwnd, w!("GlassShell Note Editor"));
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

        let mut msg = MSG::default();
        let mut quit_received = false;
        loop {
            let (closed, animating) = NOTE_EDITOR.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| (s.closed, s.animating)))
                    .unwrap_or((true, false))
            });
            if closed {
                break;
            }
            if animating {
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        quit_received = true;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if quit_received {
                    break;
                }
                let still = NOTE_EDITOR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return st.animating && !st.closed;
                        }
                    }
                    false
                });
                if still {
                    glass_gfx::wait_for_vblank_or_fallback();
                }
            } else {
                let _ = WaitMessage();
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        quit_received = true;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if quit_received {
                    break;
                }
            }
        }

        let (res, already_destroyed) = NOTE_EDITOR.with(|c| {
            c.borrow_mut()
                .take()
                .map(|s| (s.saved.then_some((s.title, s.body)), s.destroyed))
                .unwrap_or((None, false))
        });
        drop(_modal);
        if !already_destroyed {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();
        res
    }
}
