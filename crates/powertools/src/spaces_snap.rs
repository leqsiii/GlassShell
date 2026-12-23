//! Native Windows window-drag snapping overlay driven by `EVENT_SYSTEM_MOVESIZESTART` /
//! `EVENT_SYSTEM_MOVESIZEEND` with zero DLL injection and strictly 0% idle CPU.
//! While dragging an external window, holding `Shift` or moving the cursor into the top strip of
//! the monitor work area displays the active `SpacesStore` grid zones and snaps the window on drop
//! via `HI-2` `place_visible_window_verified` on a background thread.

use crate::window_tools::is_shell_system_class;
use glass_core::{SpaceZoneRect, SpacesStore, ThemeConfig, UiLang};
use glass_gfx::{
    color_with_alpha, draw_glass_surface, monitor_from_cursor, DesignTokens, FontWeight,
    GfxSurface, GlassSurfaceLevel, TextAlign,
};
use glass_win_shell::{
    is_hwnd_eligible_for_placement, place_visible_window_verified, trigger_haptic, HapticCue,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetSystemMetrics,
    GetWindowThreadProcessId, IsWindow, KillTimer, RegisterClassExW, SetTimer, SetWindowPos,
    ShowWindow, HMENU, HWND_TOPMOST, SM_SWAPBUTTON, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const TIMER_SNAP_POLL_ID: usize = 9410;
const SNAP_POLL_MS: u32 = 16;
const TOP_EDGE_STRIP_DIP: f32 = 28.0;
const SNAP_ZONE_GAP_PX: i32 = 6;

static SNAP_GEN: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct SnapConfigCache {
    enabled: bool,
    template_name: String,
    zones: Vec<SpaceZoneRect>,
    theme: ThemeConfig,
    rtl: bool,
}

struct ActiveDragOverlay {
    hwnd: HWND,
    dragged_hwnd: HWND,
    surface: Option<GfxSurface>,
    f_badge: Option<IDWriteTextFormat>,
    tokens: DesignTokens,
    template_name: String,
    zones: Vec<SpaceZoneRect>,
    rtl: bool,
    edge_triggered: bool,
    canceled: bool,
    visible: bool,
    last_work: RECT,
    last_dpi: f32,
    hovered_zone: Option<usize>,
}

thread_local! {
    static SNAP_CFG: RefCell<SnapConfigCache> = RefCell::new(SnapConfigCache::default());
    static SNAP_ACTIVE: RefCell<Option<ActiveDragOverlay>> = const { RefCell::new(None) };
    static SNAP_REG: RefCell<bool> = const { RefCell::new(false) };
}

/// Returns the index of the zone containing `cursor = (x, y)` inside `work = (l, t, r, b)`.
pub fn find_hovered_zone(
    zones: &[SpaceZoneRect],
    work: (i32, i32, i32, i32),
    cursor: (i32, i32),
) -> Option<usize> {
    let (wl, wt, wr, wb) = work;
    let ww = (wr - wl).max(1) as f32;
    let wh = (wb - wt).max(1) as f32;
    if cursor.0 < wl || cursor.0 > wr || cursor.1 < wt || cursor.1 > wb {
        return None;
    }
    let nx = (cursor.0 - wl) as f32 / ww;
    let ny = (cursor.1 - wt) as f32 / wh;
    zones.iter().enumerate().rev().find_map(|(i, z)| {
        if z.contains_norm(nx, ny) {
            Some(i)
        } else {
            None
        }
    })
}

/// Decides whether the click-through snap overlay should be visible for the current drag frame.
/// Returns `(show_overlay, next_edge_triggered)`.
pub fn should_activate_snap_overlay(
    shift_held: bool,
    cursor_y: i32,
    work_top: i32,
    edge_strip_px: i32,
    already_edge_triggered: bool,
) -> (bool, bool) {
    let in_top_strip = cursor_y <= work_top + edge_strip_px.max(8);
    let next_edge = already_edge_triggered || in_top_strip;
    (shift_held || next_edge, next_edge)
}

impl ActiveDragOverlay {
    fn ensure_surface_for_monitor(&mut self, work: RECT, dpi: f32) -> bool {
        let w = (work.right - work.left).max(100);
        let h = (work.bottom - work.top).max(100);
        let changed = self.last_work.left != work.left
            || self.last_work.top != work.top
            || self.last_work.right != work.right
            || self.last_work.bottom != work.bottom
            || (self.last_dpi - dpi).abs() > 0.5;
        if self.surface.is_some() && !changed {
            return true;
        }
        // SAFETY: Valid owned overlay HWND; replaces swapchain surface cleanly on monitor change.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                work.left,
                work.top,
                w,
                h,
                SWP_NOACTIVATE,
            );
        }
        self.surface = None;
        self.f_badge = None;
        let Ok(surface) = GfxSurface::new(self.hwnd, w as u32, h as u32, dpi) else {
            return false;
        };
        let ts = self.tokens.text_scale.clamp(0.85, 1.3);
        self.f_badge = surface
            .create_font_ex(
                glass_core::T_BODY * ts,
                FontWeight::SemiBold,
                TextAlign::Center,
                self.rtl,
            )
            .ok();
        self.surface = Some(surface);
        self.last_work = work;
        self.last_dpi = dpi;
        true
    }

    fn render(&self) {
        let Some(ref surface) = self.surface else {
            return;
        };
        let sw_dip = (self.last_work.right - self.last_work.left).max(1) as f32 * 96.0
            / self.last_dpi.max(96.0);
        let sh_dip = (self.last_work.bottom - self.last_work.top).max(1) as f32 * 96.0
            / self.last_dpi.max(96.0);
        let t = &self.tokens;
        let ctx = &surface.d2d_ctx;
        let frame = surface.begin_frame_guard();
        // SAFETY: Valid D2D1 device context between begin_frame_guard and finish_immediate.
        unsafe {
            let rad = t.radii.window.max(10.0);
            for (i, z) in self.zones.iter().enumerate() {
                let is_hov = self.hovered_zone == Some(i);
                let rect = D2D_RECT_F {
                    left: z.x * sw_dip + 6.0,
                    top: z.y * sh_dip + 6.0,
                    right: (z.x + z.w) * sw_dip - 6.0,
                    bottom: (z.y + z.h) * sh_dip - 6.0,
                };
                let fill = if is_hov {
                    if t.effects.high_contrast {
                        color_with_alpha(t.accent_soft, 0.92)
                    } else {
                        color_with_alpha(t.accent, 0.22)
                    }
                } else if t.effects.high_contrast {
                    color_with_alpha(t.bg, 0.72)
                } else if t.dark {
                    D2D1_COLOR_F {
                        r: 0.10,
                        g: 0.10,
                        b: 0.11,
                        a: 0.34,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 0.96,
                        g: 0.96,
                        b: 0.97,
                        a: 0.42,
                    }
                };
                let stroke = if is_hov {
                    color_with_alpha(t.accent, 0.92)
                } else {
                    color_with_alpha(t.rim, 0.72)
                };
                let rr = D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: rad,
                    radiusY: rad,
                };
                if let Ok(fb) = surface.get_or_create_brush(fill) {
                    ctx.FillRoundedRectangle(&rr, &fb);
                }
                if let Ok(sb) = surface.get_or_create_brush(stroke) {
                    ctx.DrawRoundedRectangle(&rr, &sb, if is_hov { 2.0 } else { 1.1 }, None);
                }
                if is_hov && !t.effects.high_contrast {
                    if let Ok(hl) =
                        surface.get_or_create_brush(color_with_alpha(t.specular_top, 0.58))
                    {
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: rect.left + rad,
                                y: rect.top + 1.2,
                            },
                            D2D_POINT_2F {
                                x: rect.right - rad,
                                y: rect.top + 1.2,
                            },
                            &hl,
                            1.1,
                            None,
                        );
                    }
                }
                let s = format!("{}", i + 1);
                surface.draw_tabular_line(
                    &s,
                    30.0 * t.text_scale.clamp(0.85, 1.3),
                    FontWeight::Bold,
                    TextAlign::Center,
                    false,
                    rect,
                    if is_hov { t.text } else { t.text_secondary },
                );
            }

            if !self.template_name.is_empty() {
                if let Some(ref f_badge) = self.f_badge {
                    let bw = (surface.measure_text_width(&self.template_name, f_badge) + 32.0)
                        .clamp(110.0, 280.0);
                    let bh = 30.0;
                    let br = D2D_RECT_F {
                        left: (sw_dip - bw) * 0.5,
                        top: 16.0,
                        right: (sw_dip + bw) * 0.5,
                        bottom: 16.0 + bh,
                    };
                    draw_glass_surface(surface, br, bh * 0.5, GlassSurfaceLevel::Floating, t, 1.0);
                    let nw: Vec<u16> = self.template_name.encode_utf16().collect();
                    if let Ok(tb) = surface.get_or_create_brush(t.text) {
                        ctx.DrawText(
                            &nw,
                            f_badge,
                            &br,
                            &tb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
            }
        }
        let _ = frame.finish_immediate(surface);
    }
}

unsafe fn primary_mouse_down() -> bool {
    let vk = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
        VK_RBUTTON
    } else {
        VK_LBUTTON
    };
    (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0
}

unsafe extern "system" fn snap_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if msg == WM_TIMER && wparam.0 == TIMER_SNAP_POLL_ID {
            on_snap_poll_tick();
            return LRESULT(0);
        }
        if msg == glass_gfx::WM_APP_GFX_DEVICE_LOST {
            SNAP_ACTIVE.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let Some(ref mut surface) = st.surface {
                            if surface.recover_from_device_loss(hwnd, "spaces") {
                                st.render();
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

unsafe fn on_snap_poll_tick() {
    let mut should_finish = false;
    let mut finish_target_hwnd = 0isize;
    SNAP_ACTIVE.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            let Some(ov) = g.as_mut() else {
                return;
            };
            if !IsWindow(ov.dragged_hwnd).as_bool() || !primary_mouse_down() {
                finish_target_hwnd = ov.dragged_hwnd.0 as isize;
                should_finish = true;
                return;
            }
            if (GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000) != 0 {
                ov.canceled = true;
                ov.hovered_zone = None;
                if ov.visible {
                    let _ = ShowWindow(ov.hwnd, SW_HIDE);
                    ov.visible = false;
                }
                return;
            }
            if ov.canceled {
                return;
            }
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_err() {
                return;
            }
            let mon = monitor_from_cursor();
            let wa = mon.work_rect;
            let dpi = mon.dpi.max(96.0);
            let strip_px = (TOP_EDGE_STRIP_DIP * dpi / 96.0).round() as i32;
            let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            let (show, next_edge) =
                should_activate_snap_overlay(shift, pt.y, wa.top, strip_px, ov.edge_triggered);
            ov.edge_triggered = next_edge;

            if !show {
                ov.hovered_zone = None;
                if ov.visible {
                    let _ = ShowWindow(ov.hwnd, SW_HIDE);
                    ov.visible = false;
                }
                return;
            }

            let mon_changed = ov.last_work.left != wa.left
                || ov.last_work.top != wa.top
                || ov.last_work.right != wa.right
                || ov.last_work.bottom != wa.bottom
                || (ov.last_dpi - dpi).abs() > 0.5;
            if !ov.ensure_surface_for_monitor(wa, dpi) {
                return;
            }
            let hov = find_hovered_zone(
                &ov.zones,
                (wa.left, wa.top, wa.right, wa.bottom),
                (pt.x, pt.y),
            );
            let dirty = !ov.visible || mon_changed || hov != ov.hovered_zone;
            ov.hovered_zone = hov;
            if dirty {
                ov.render();
                if !ov.visible {
                    let _ = SetWindowPos(
                        ov.hwnd,
                        HWND_TOPMOST,
                        wa.left,
                        wa.top,
                        (wa.right - wa.left).max(100),
                        (wa.bottom - wa.top).max(100),
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    ov.visible = true;
                }
            }
        }
    });
    if should_finish {
        spaces_snap_on_drag_end(finish_target_hwnd);
    }
}

/// Refreshes the cached active grid template, enablement flag, and theme tokens used during drags.
pub fn sync_spaces_snap_config(store: &SpacesStore, theme: &ThemeConfig, lang: UiLang) {
    SNAP_CFG.with(|c| {
        if let Ok(mut cfg) = c.try_borrow_mut() {
            cfg.enabled = store.drag_snap_enabled;
            cfg.theme = theme.clone();
            cfg.rtl = lang.is_rtl();
            if let Some(tpl) = store.active_snap_template() {
                cfg.template_name = tpl.name.clone();
                cfg.zones = tpl.zones.clone();
            } else {
                cfg.template_name.clear();
                cfg.zones.clear();
            }
        }
    });
}

/// Starts tracking an external window drag (`EVENT_SYSTEM_MOVESIZESTART`).
pub fn spaces_snap_on_drag_start(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let snapshot = SNAP_CFG.with(|c| {
        c.try_borrow().ok().and_then(|cfg| {
            if !cfg.enabled || cfg.zones.is_empty() {
                None
            } else {
                Some((
                    cfg.template_name.clone(),
                    cfg.zones.clone(),
                    cfg.theme.clone(),
                    cfg.rtl,
                ))
            }
        })
    });
    let Some((template_name, zones, theme, rtl)) = snapshot else {
        return;
    };

    // SAFETY: Read-only Win32 validation of the dragged external HWND on the UI thread.
    let dragged = HWND(hwnd_raw as *mut _);
    unsafe {
        if !IsWindow(dragged).as_bool()
            || is_shell_system_class(dragged)
            || !is_hwnd_eligible_for_placement(dragged, true)
        {
            return;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(dragged, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return;
        }
    }

    destroy_spaces_snap();

    // SAFETY: Creates a click-through, initially hidden topmost overlay HWND and starts a 16ms
    // drag-only timer (strictly destroyed on MOVESIZEEND or released mouse button).
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        SNAP_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(snap_wnd_proc),
                    hInstance: hinstance.into(),
                    lpszClassName: w!("GlassShellSpacesSnapOverlay"),
                    ..Default::default()
                };
                let _ = RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let Ok(ov_hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST
                | WS_EX_NOACTIVATE
                | WS_EX_TRANSPARENT,
            w!("GlassShellSpacesSnapOverlay"),
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return;
        };
        let _ = SetTimer(ov_hwnd, TIMER_SNAP_POLL_ID, SNAP_POLL_MS, None);
        let ov = ActiveDragOverlay {
            hwnd: ov_hwnd,
            dragged_hwnd: dragged,
            surface: None,
            f_badge: None,
            tokens: DesignTokens::from_theme(&theme),
            template_name,
            zones,
            rtl,
            edge_triggered: false,
            canceled: false,
            visible: false,
            last_work: RECT::default(),
            last_dpi: 96.0,
            hovered_zone: None,
        };
        let installed = SNAP_ACTIVE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(ov);
                true
            } else {
                false
            }
        });
        if !installed {
            let _ = KillTimer(ov_hwnd, TIMER_SNAP_POLL_ID);
            let _ = DestroyWindow(ov_hwnd);
        }
    }
}

/// Finishes tracking a drag (`EVENT_SYSTEM_MOVESIZEEND`), releases overlay VRAM, and snaps the
/// dropped window off the UI thread if a drop zone was highlighted.
pub fn spaces_snap_on_drag_end(hwnd_raw: isize) {
    let taken = SNAP_ACTIVE.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()));
    let pending: Option<(isize, (i32, i32, i32, i32))> = taken.and_then(|ov| {
        let target_hwnd = ov.dragged_hwnd.0 as isize;
        let result = if !ov.canceled && ov.visible && (hwnd_raw == 0 || hwnd_raw == target_hwnd) {
            ov.hovered_zone.and_then(|zi| {
                let z = ov.zones.get(zi)?;
                let work = (
                    ov.last_work.left,
                    ov.last_work.top,
                    ov.last_work.right,
                    ov.last_work.bottom,
                );
                Some((target_hwnd, z.to_work_area_rect(work, SNAP_ZONE_GAP_PX)))
            })
        } else {
            None
        };
        // SAFETY: `SNAP_ACTIVE` borrow is already dropped before `KillTimer` / `DestroyWindow`.
        // Drop `GfxSurface` strictly before destroying the underlying HWND.
        let hwnd = ov.hwnd;
        unsafe {
            let _ = KillTimer(hwnd, TIMER_SNAP_POLL_ID);
        }
        drop(ov);
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();
        result
    });

    if let Some((target_hwnd, rect)) = pending {
        trigger_haptic(HapticCue::Snap);
        let my_gen = SNAP_GEN.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = std::thread::Builder::new()
            .name("glass-spaces-snap".into())
            .spawn(move || {
                let _ = place_visible_window_verified(target_hwnd, rect, || {
                    SNAP_GEN.load(Ordering::Acquire) != my_gen
                });
            });
    }
}

/// Destroys any active drag-snap overlay and timer cleanly on shutdown.
pub fn destroy_spaces_snap() {
    let taken = SNAP_ACTIVE.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(ov) = taken {
        // SAFETY: Destroys timer and owned HWND after dropping D2D/DComp surface.
        unsafe {
            let _ = KillTimer(ov.hwnd, TIMER_SNAP_POLL_ID);
            let hwnd = ov.hwnd;
            drop(ov);
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_hovered_zone_handles_negative_secondary_monitor() {
        let zones = vec![
            SpaceZoneRect {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
            SpaceZoneRect {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
        ];
        let work = (-1920, 32, 0, 1080);
        assert_eq!(find_hovered_zone(&zones, work, (-1500, 300)), Some(0));
        assert_eq!(find_hovered_zone(&zones, work, (-200, 300)), Some(1));
        assert_eq!(find_hovered_zone(&zones, work, (100, 300)), None);
    }

    #[test]
    fn snap_overlay_activates_on_shift_or_latches_from_top_edge() {
        assert_eq!(
            should_activate_snap_overlay(false, 400, 32, 28, false),
            (false, false)
        );
        assert_eq!(
            should_activate_snap_overlay(true, 400, 32, 28, false),
            (true, false)
        );
        assert_eq!(
            should_activate_snap_overlay(false, 40, 32, 28, false),
            (true, true)
        );
        assert_eq!(
            should_activate_snap_overlay(false, 500, 32, 28, true),
            (true, true)
        );
    }
}
