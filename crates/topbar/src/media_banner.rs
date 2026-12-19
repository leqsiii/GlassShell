use glass_core::{Spring, SpringConfig, ThemeConfig};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, contrast_ratio, draw_specular_rim,
    draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play, draw_vec_media_prev,
    draw_vec_music_note, is_windows_11_or_newer, monitor_from_cursor, relative_luminance,
    DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, IconBitmap, PopupAlignX,
    PopupAlignY, RoundedBlurBackdrop, TextAlign,
};
use glass_win_shell::{
    control_media_session_async, focus_media_source_window, query_primary_media_with_artwork,
    MediaControlCmd, MediaThumbnail, MediaTrackInfo,
};
use std::cell::RefCell;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, LoadCursorW, PostMessageW,
    RegisterClassExW, SetTimer, SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW,
    MA_NOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const BANNER_W_DIP: f32 = 304.0;
const BANNER_H_DIP: f32 = 56.0;
const BANNER_HOLD_MS: u64 = 3800;
const BANNER_LEAVE_GRACE_MS: u64 = 1400;
const TIMER_BANNER_ANIM_ID: usize = 91;
const WM_APP_BANNER_ART_READY: u32 = WM_APP + 91;

static PENDING_BANNER_ART: Mutex<Option<(String, MediaThumbnail)>> = Mutex::new(None);

struct MediaBanner {
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: Option<GfxSurface>,
    dpi: f32,
    width: f32,
    height: f32,
    x_px: i32,
    target_y_px: i32,
    last_win_y_px: i32,
    w_px: i32,
    h_px: i32,
    tokens: DesignTokens,
    visible: bool,
    hiding: bool,
    hovered: bool,
    tracking_mouse: bool,
    hovered_btn: Option<u8>,
    pressed_btn: Option<u8>,
    track: MediaTrackInfo,
    artwork: Option<IconBitmap>,
    art_accent: Option<D2D1_COLOR_F>,
    anim: Spring,
    eq_phase: f32,
    timer_interval_ms: Option<u32>,
    shown_at: Instant,
    dismiss_at: Instant,
    last_frame: Instant,
}

thread_local! {
    static BANNER_REG: RefCell<bool> = const { RefCell::new(false) };
    static BANNER: RefCell<Option<MediaBanner>> = const { RefCell::new(None) };
}

fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let v = max;
    let s = if max <= 1e-5 { 0.0 } else { delta / max };
    let h = if delta <= 1e-5 {
        0.0
    } else if (max - r).abs() <= 1e-5 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= 1e-5 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    (h, s, v)
}

fn hsv_to_rgb(h_deg: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let h = h_deg.rem_euclid(360.0);
    let c = v * s;
    let x = c * (1.0 - (((h / 60.0).rem_euclid(2.0)) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (
        (r1 + m).clamp(0.0, 1.0),
        (g1 + m).clamp(0.0, 1.0),
        (b1 + m).clamp(0.0, 1.0),
    )
}

/// Clean-room dominant saturated cover accent extractor over a premultiplied BGRA thumbnail.
/// Downsamples to a 16x16 grid, filters HSV (`S >= 0.25`, `V in [0.2, 0.9]`), and returns the
/// weighted average RGB of the dominant hue bucket (or `None` for grayscale/empty images).
pub(crate) fn extract_cover_accent_bgra(
    width: u32,
    height: u32,
    bgra: &[u8],
) -> Option<D2D1_COLOR_F> {
    if width == 0 || height == 0 {
        return None;
    }
    let w = width as usize;
    let h = height as usize;
    let expected = w.checked_mul(h)?.checked_mul(4)?;
    if bgra.len() < expected {
        return None;
    }

    const GRID: usize = 16;
    const BINS: usize = 12;
    let mut bin_w = [0.0_f32; BINS];
    let mut bin_r = [0.0_f32; BINS];
    let mut bin_g = [0.0_f32; BINS];
    let mut bin_b = [0.0_f32; BINS];

    for gy in 0..GRID {
        let y0 = (gy * h) / GRID;
        let y1 = (((gy + 1) * h) / GRID).max(y0 + 1).min(h);
        for gx in 0..GRID {
            let x0 = (gx * w) / GRID;
            let x1 = (((gx + 1) * w) / GRID).max(x0 + 1).min(w);

            let mut acc_r = 0.0_f32;
            let mut acc_g = 0.0_f32;
            let mut acc_b = 0.0_f32;
            let mut count = 0u32;

            for y in y0..y1 {
                let row_off = y * w * 4;
                for x in x0..x1 {
                    let i = row_off + x * 4;
                    let a = bgra[i + 3];
                    if a < 128 {
                        continue;
                    }
                    let af = a as f32;
                    let b = (bgra[i] as f32 / af).clamp(0.0, 1.0);
                    let g = (bgra[i + 1] as f32 / af).clamp(0.0, 1.0);
                    let r = (bgra[i + 2] as f32 / af).clamp(0.0, 1.0);
                    acc_r += r;
                    acc_g += g;
                    acc_b += b;
                    count += 1;
                }
            }
            if count == 0 {
                continue;
            }
            let r = acc_r / count as f32;
            let g = acc_g / count as f32;
            let b = acc_b / count as f32;
            let (hue, sat, val) = rgb_to_hsv(r, g, b);
            if sat < 0.25 || !(0.2..=0.9).contains(&val) {
                continue;
            }
            let bin = ((hue / 30.0) as usize).min(BINS - 1);
            let weight = sat * (1.0 - (val - 0.55).abs()).max(0.2);
            bin_w[bin] += weight;
            bin_r[bin] += r * weight;
            bin_g[bin] += g * weight;
            bin_b[bin] += b * weight;
        }
    }

    let (best_bin, &best_w) = bin_w.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    if best_w <= 1e-4 {
        return None;
    }
    Some(D2D1_COLOR_F {
        r: (bin_r[best_bin] / best_w).clamp(0.0, 1.0),
        g: (bin_g[best_bin] / best_w).clamp(0.0, 1.0),
        b: (bin_b[best_bin] / best_w).clamp(0.0, 1.0),
        a: 1.0,
    })
}

/// Normalizes a raw cover color into a restrained glass accent that preserves WCAG AA contrast
/// against `bg`. Returns `None` in High Contrast mode so OS system colors stay authoritative.
pub(crate) fn restrained_cover_accent(
    raw: D2D1_COLOR_F,
    bg: D2D1_COLOR_F,
    high_contrast: bool,
) -> Option<D2D1_COLOR_F> {
    if high_contrast {
        return None;
    }
    let (h, s, v) = rgb_to_hsv(raw.r, raw.g, raw.b);
    let sat = s.clamp(0.25, 0.68);
    let bg_dark = relative_luminance(bg) < 0.5;
    let mut val = if bg_dark {
        v.clamp(0.62, 0.88)
    } else {
        v.clamp(0.24, 0.56)
    };
    let mut out = D2D1_COLOR_F {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    for _ in 0..16 {
        let (r, g, b) = hsv_to_rgb(h, sat, val);
        out = D2D1_COLOR_F { r, g, b, a: 1.0 };
        if contrast_ratio(out, bg) >= 4.5 {
            break;
        }
        val = if bg_dark {
            (val + 0.04).min(0.98)
        } else {
            (val - 0.04).max(0.08)
        };
    }
    Some(out)
}

/// Pure timer scheduler for the Media Banner:
/// - Hidden -> `None` (kill timer, 0 wakeups)
/// - Open/close spring animating -> `Some(16)` (smooth 60Hz slide)
/// - Visible, settled, playing, motion enabled -> `Some(33)` (30fps equalizer)
/// - Paused + hovered -> `None` (0 wakeups)
/// - Paused + not hovered -> single one-shot dismiss timer `Some(rem_ms)`
pub(crate) fn compute_banner_timer_ms(
    visible: bool,
    hiding: bool,
    anim_settled: bool,
    is_playing: bool,
    motion_enabled: bool,
    hovered: bool,
    rem_ms: u32,
) -> Option<u32> {
    if !visible {
        return None;
    }
    if hiding || !anim_settled {
        return Some(16);
    }
    if is_playing && motion_enabled {
        return Some(33);
    }
    if hovered {
        return None;
    }
    Some(rem_ms.clamp(50, 10_000))
}

fn banner_button_at(w: f32, x: f32, y: f32) -> Option<u8> {
    if (y - 27.0).abs() > 16.5 {
        return None;
    }
    if (x - (w - 76.0)).abs() <= 12.0 {
        Some(1)
    } else if (x - (w - 48.0)).abs() <= 13.5 {
        Some(2)
    } else if (x - (w - 20.0)).abs() <= 12.0 {
        Some(3)
    } else {
        None
    }
}

impl MediaBanner {
    fn sync_positions(&mut self) {
        let t = self.anim.value.clamp(0.0, 1.0);
        let y_off = ((1.0 - t) * -22.0 * self.dpi / 96.0).round() as i32;
        let y_px = self.target_y_px + y_off;
        if y_px == self.last_win_y_px && self.visible {
            return;
        }
        self.last_win_y_px = y_px;
        let radius_dip = self.tokens.radii.popover;
        let r_px = (radius_dip * self.dpi / 96.0).round() as i32;
        if let Some(ref mut cb) = self.comp_blur {
            if self.tokens.effects.blur_enabled {
                cb.update_pill(0.0, 0.0, self.w_px as f32, self.h_px as f32, r_px as f32);
            } else {
                cb.set_visible(false);
            }
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.x_px,
                    y_px,
                    self.w_px,
                    self.h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        } else if let Some(ref bd) = self.backdrop {
            bd.sync_pair_rounded(
                self.hwnd,
                HWND_TOPMOST,
                self.x_px,
                y_px,
                self.w_px,
                self.h_px,
                r_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                true,
            );
        } else {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.x_px,
                    y_px,
                    self.w_px,
                    self.h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        if self.visible && !self.hiding {
            glass_powertools::report_banner_obstacle(
                glass_powertools::BannerObstacleSource::MediaBanner,
                Some(windows::Win32::Foundation::RECT {
                    left: self.x_px,
                    top: self.target_y_px,
                    right: self.x_px + self.w_px,
                    bottom: self.target_y_px + self.h_px,
                }),
            );
        }
    }

    fn sync_timer(&mut self) {
        let rem_ms = self
            .dismiss_at
            .saturating_duration_since(Instant::now())
            .as_millis()
            .clamp(50, 10_000) as u32;
        let desired = compute_banner_timer_ms(
            self.visible,
            self.hiding,
            self.anim.is_settled(),
            self.track.is_playing,
            self.tokens.motion.enabled,
            self.hovered,
            rem_ms,
        );
        match desired {
            None => {
                if self.timer_interval_ms.take().is_some() {
                    unsafe {
                        let _ = KillTimer(self.hwnd, TIMER_BANNER_ANIM_ID);
                    }
                }
            }
            Some(ms) => {
                let is_oneshot_dismiss = ms >= 50;
                if is_oneshot_dismiss || self.timer_interval_ms != Some(ms) {
                    unsafe {
                        let _ = SetTimer(self.hwnd, TIMER_BANNER_ANIM_ID, ms, None);
                    }
                    self.timer_interval_ms = Some(ms);
                }
            }
        }
    }

    fn hide_immediately(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_BANNER_ANIM_ID);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.timer_interval_ms = None;
        self.last_win_y_px = i32::MIN;
        if let Some(ref mut cb) = self.comp_blur {
            cb.set_visible(false);
        }
        if let Some(ref bd) = self.backdrop {
            bd.hide();
        }
        self.visible = false;
        self.hiding = false;
        self.hovered = false;
        self.tracking_mouse = false;
        self.hovered_btn = None;
        self.pressed_btn = None;
        self.artwork = None;
        self.art_accent = None;
        self.surface = None;
        if let Ok(mut pending) = PENDING_BANNER_ART.lock() {
            *pending = None;
        }
        glass_powertools::report_banner_obstacle(
            glass_powertools::BannerObstacleSource::MediaBanner,
            None,
        );
        glass_gfx::trim_gpu_memory();
    }

    fn begin_hide(&mut self) {
        if !self.visible || self.hiding {
            return;
        }
        glass_powertools::report_banner_obstacle(
            glass_powertools::BannerObstacleSource::MediaBanner,
            None,
        );
        if !self.tokens.motion.enabled {
            self.hide_immediately();
            return;
        }
        self.hiding = true;
        self.anim.config = self.tokens.motion.close_spring;
        self.anim.target = 0.0;
        self.last_frame = Instant::now();
        self.sync_timer();
    }

    fn step_frame(&mut self) {
        if !self.visible {
            return;
        }
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.03);
        self.last_frame = now;

        if !self.hiding && !self.hovered && now >= self.dismiss_at {
            self.begin_hide();
            if !self.visible {
                return;
            }
        }

        let was_settled = self.anim.is_settled();
        let anim_still = self.tokens.motion.step_spring(&mut self.anim, dt);
        let playing_anim = self.track.is_playing && self.tokens.motion.enabled;
        if playing_anim {
            self.eq_phase = (self.eq_phase + dt * 8.5) % std::f32::consts::TAU;
        }

        if self.hiding && self.anim.value <= 0.02 {
            self.hide_immediately();
            return;
        }

        self.sync_timer();
        if anim_still || !was_settled || playing_anim || self.hiding {
            self.sync_positions();
            self.render();
        }
    }

    fn render(&self) {
        let a = self.anim.value.clamp(0.0, 1.0);
        if a <= 0.01 {
            return;
        }
        let Some(ref surface) = self.surface else {
            return;
        };

        let frame = surface.begin_frame_guard();
        struct TransformReset<'a>(
            &'a windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
            bool,
        );
        impl Drop for TransformReset<'_> {
            fn drop(&mut self) {
                if self.1 {
                    // SAFETY: `self.0` is the active D2D device context inside `begin_frame_guard`.
                    unsafe {
                        self.0
                            .SetTransform(&windows::Foundation::Numerics::Matrix3x2::identity());
                    }
                }
            }
        }
        unsafe {
            let ctx = &surface.d2d_ctx;
            let t = &self.tokens;
            let dark = t.dark;
            let blur_active = t.effects.blur_enabled && !t.effects.reduced_effects;
            let radius = t.radii.popover;

            let bounds = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: self.width,
                bottom: self.height,
            };
            let _opacity_layer = surface.push_opacity_layer(a, bounds);
            let scale_anim = if t.motion.enabled && (1.0 - a).abs() > 0.002 {
                0.96 + 0.04 * a
            } else {
                1.0
            };
            let need_xf = (scale_anim - 1.0).abs() > 0.0005;
            let _xf_reset = TransformReset(ctx, need_xf);
            if need_xf {
                let cx = self.width * 0.5;
                let cy = self.height * 0.5;
                let s_xf = windows::Foundation::Numerics::Matrix3x2 {
                    M11: scale_anim,
                    M12: 0.0,
                    M21: 0.0,
                    M22: scale_anim,
                    M31: 0.0,
                    M32: 0.0,
                };
                let xf = windows::Foundation::Numerics::Matrix3x2::translation(-cx, -cy)
                    * s_xf
                    * windows::Foundation::Numerics::Matrix3x2::translation(cx, cy);
                ctx.SetTransform(&xf);
            }

            // Unified VisionOS Liquid Glass surface from DesignTokens (respects glass_opacity,
            // High Contrast, Reduced Transparency, and blur-off solid fallback).
            let (top_c, bot_c) = (t.surface_elevated, t.surface_glass);
            let text_c = color_with_alpha(t.text, 0.98);
            let sub_c = color_with_alpha(t.muted, 0.92);
            let hover_c = color_with_alpha(t.surface_hover, if dark { 1.35 } else { 1.25 });
            let pressed_c = t.control_pressed;
            let bar_track_c = if dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.14,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.11,
                }
            };
            let cover_accent = self
                .art_accent
                .and_then(|c| restrained_cover_accent(c, bot_c, t.effects.high_contrast));
            let bar_fill_c = if let Some(cov) = cover_accent {
                color_with_alpha(cov, 0.90)
            } else {
                color_with_alpha(t.accent, 0.88)
            };

            let mut hash: u32 = 2166136261;
            for b in self
                .track
                .title
                .as_bytes()
                .iter()
                .chain(self.track.artist.as_bytes())
            {
                hash = hash.wrapping_mul(16777619) ^ (*b as u32);
            }
            const PALETTES: [([f32; 3], [f32; 3]); 6] = [
                ([0.96, 0.28, 0.48], [0.46, 0.22, 0.94]),
                ([0.08, 0.52, 1.00], [0.16, 0.84, 0.72]),
                ([1.00, 0.54, 0.16], [0.92, 0.20, 0.36]),
                ([0.38, 0.32, 0.96], [0.84, 0.26, 0.78]),
                ([0.14, 0.76, 0.54], [0.06, 0.44, 0.78]),
                ([0.88, 0.32, 0.24], [0.42, 0.18, 0.56]),
            ];
            let (c1, c2) = if let Some(cov) = cover_accent {
                (
                    [cov.r, cov.g, cov.b],
                    [cov.r * 0.65, cov.g * 0.65, cov.b * 0.65],
                )
            } else {
                PALETTES[(hash as usize) % PALETTES.len()]
            };

            let Ok(bg_b) = surface.get_or_create_vertical_gradient(top_c, bot_c, 0.0, self.height)
            else {
                return;
            };
            let Ok(text_b) = surface.get_or_create_brush(text_c) else {
                return;
            };
            let Ok(sub_b) = surface.get_or_create_brush(sub_c) else {
                return;
            };
            let Ok(hover_b) = surface.get_or_create_brush(hover_c) else {
                return;
            };
            let Ok(pressed_b) = surface.get_or_create_brush(pressed_c) else {
                return;
            };
            let Ok(bar_track_b) = surface.get_or_create_brush(bar_track_c) else {
                return;
            };
            let Ok(bar_fill_b) = surface.get_or_create_brush(bar_fill_c) else {
                return;
            };
            let Ok(white_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.96,
            }) else {
                return;
            };

            let outer_rect = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: self.width - 0.5,
                bottom: self.height - 0.5,
            };
            let outer = D2D1_ROUNDED_RECT {
                rect: outer_rect,
                radiusX: radius,
                radiusY: radius,
            };
            ctx.FillRoundedRectangle(&outer, &bg_b);

            // Subtle cached vertical ambient tint wash (disabled in High Contrast)
            if !t.effects.high_contrast {
                let tint_top = D2D1_COLOR_F {
                    r: c1[0],
                    g: c1[1],
                    b: c1[2],
                    a: if dark {
                        if cover_accent.is_some() {
                            0.11
                        } else {
                            0.09
                        }
                    } else if cover_accent.is_some() {
                        0.06
                    } else {
                        0.05
                    },
                };
                let tint_bot = D2D1_COLOR_F {
                    r: c2[0],
                    g: c2[1],
                    b: c2[2],
                    a: 0.0,
                };
                if let Ok(tint_b) =
                    surface.get_or_create_vertical_gradient(tint_top, tint_bot, 0.0, self.height)
                {
                    ctx.FillRoundedRectangle(&outer, &tint_b);
                }
            }

            // Unified VisionOS top-edge Fresnel glass sheen + specular rim
            if blur_active && !t.effects.high_contrast {
                let sheen_bot = (self.height * 0.36).clamp(12.0, 26.0);
                if let Ok(sb) = surface.get_or_create_vertical_gradient(
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: if dark { 0.075 } else { 0.17 },
                    },
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.0,
                    },
                    0.5,
                    sheen_bot,
                ) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: 1.0,
                                top: 0.8,
                                right: (self.width - 1.0).max(1.0),
                                bottom: sheen_bot,
                            },
                            radiusX: (radius - 1.0).max(0.0),
                            radiusY: (radius - 1.0).max(0.0),
                        },
                        &sb,
                    );
                }
            }
            draw_specular_rim(surface, outer_rect, radius, &self.tokens, 0.92);
            if let Some(cov) = cover_accent {
                if let Ok(rim_b) = surface.get_or_create_brush(color_with_alpha(cov, 0.24)) {
                    ctx.DrawRoundedRectangle(&outer, &rim_b, 1.0, None);
                }
            }

            // Left 40x40 rounded-square artwork with subtle rim
            let art_r = D2D_RECT_F {
                left: 8.0,
                top: 8.0,
                right: 48.0,
                bottom: 48.0,
            };
            let art_rad = 10.0_f32;
            let art_rr = D2D1_ROUNDED_RECT {
                rect: art_r,
                radiusX: art_rad,
                radiusY: art_rad,
            };
            if let Some(ref bmp) = self.artwork {
                if let Ok(clip_geom) = surface.d2d_factory.CreateRoundedRectangleGeometry(&art_rr) {
                    let mut layer_params = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: art_r,
                        geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    ctx.PushLayer(&layer_params, None);
                    let bw = bmp.width as f32;
                    let bh = bmp.height as f32;
                    let side = bw.min(bh);
                    let sx = (bw - side) * 0.5;
                    let sy = (bh - side) * 0.5;
                    let src = D2D_RECT_F {
                        left: sx,
                        top: sy,
                        right: sx + side,
                        bottom: sy + side,
                    };
                    ctx.DrawBitmap(
                        &bmp.bitmap,
                        Some(&art_r),
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        Some(&src),
                        None,
                    );
                    ctx.PopLayer();
                    std::mem::ManuallyDrop::drop(&mut layer_params.geometricMask);
                }
            } else {
                let art_top = D2D1_COLOR_F {
                    r: c1[0],
                    g: c1[1],
                    b: c1[2],
                    a: 0.92,
                };
                let art_bot = D2D1_COLOR_F {
                    r: c2[0],
                    g: c2[1],
                    b: c2[2],
                    a: 0.92,
                };
                if let Ok(gb) = surface.get_or_create_vertical_gradient(
                    art_top,
                    art_bot,
                    art_r.top,
                    art_r.bottom,
                ) {
                    ctx.FillRoundedRectangle(&art_rr, &gb);
                }
                let _ = draw_vec_music_note(
                    surface,
                    (art_r.left + art_r.right) * 0.5,
                    (art_r.top + art_r.bottom) * 0.5,
                    17.0,
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.96,
                    },
                );
            }
            draw_specular_rim(surface, art_r, art_rad, &self.tokens, 0.62);

            // Compact 3-bar equalizer pill badge when playing
            if self.track.is_playing {
                let bg_eq = D2D_RECT_F {
                    left: art_r.right - 15.0,
                    top: art_r.bottom - 12.0,
                    right: art_r.right - 2.0,
                    bottom: art_r.bottom - 2.0,
                };
                if let Ok(dark_badge) = surface.get_or_create_brush(D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.52,
                }) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: bg_eq,
                            radiusX: 4.0,
                            radiusY: 4.0,
                        },
                        &dark_badge,
                    );
                }
                let (levels, real_cap) = glass_win_shell::audio_viz_levels();
                for (i, &lvl) in levels.iter().enumerate().take(3) {
                    let wave = if real_cap {
                        (lvl.clamp(0.0, 1.0) * 5.2 + 1.6).clamp(1.6, 6.8)
                    } else {
                        ((self.eq_phase + i as f32 * 1.35).sin() * 0.5 + 0.5) * 4.2 + 2.2
                    };
                    let bx = bg_eq.left + 2.4 + i as f32 * 3.1;
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: bx,
                                top: bg_eq.bottom - 1.8 - wave,
                                right: bx + 1.6,
                                bottom: bg_eq.bottom - 1.8,
                            },
                            radiusX: 0.8,
                            radiusY: 0.8,
                        },
                        &white_b,
                    );
                }
            }

            // Minimalist 2-line text block (Title + Artist • App)
            let text_left = 58.0_f32;
            let text_right = self.width - 92.0;
            let txt_scale = self.tokens.text_scale.clamp(0.85, 1.25);
            if let (Ok(font_title), Ok(font_sub)) = (
                surface.create_font_ex(
                    12.5 * txt_scale,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    false,
                ),
                surface.create_font_ex(
                    10.8 * txt_scale,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    false,
                ),
            ) {
                let tw: Vec<u16> = self.track.title.encode_utf16().collect();
                ctx.DrawText(
                    &tw,
                    &font_title,
                    &D2D_RECT_F {
                        left: text_left,
                        top: 9.0,
                        right: text_right,
                        bottom: 27.0,
                    },
                    &text_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );

                let app_lbl = self.track.pretty_source_app();
                let artist_txt = if !self.track.artist.is_empty() {
                    self.track.artist.as_str()
                } else if !self.track.album.is_empty() {
                    self.track.album.as_str()
                } else {
                    ""
                };
                let sub_line = if artist_txt.is_empty() {
                    app_lbl
                } else {
                    format!("{artist_txt} • {app_lbl}")
                };
                let sw: Vec<u16> = sub_line.encode_utf16().collect();
                ctx.DrawText(
                    &sw,
                    &font_sub,
                    &D2D_RECT_F {
                        left: text_left,
                        top: 26.5,
                        right: text_right,
                        bottom: 43.0,
                    },
                    &sub_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // Unified circular Liquid Glass transport controls (cached vector glyphs)
            let cy = 27.0_f32;
            let btns = [
                (1u8, self.width - 76.0, 11.5_f32),
                (2u8, self.width - 48.0, 13.0_f32),
                (3u8, self.width - 20.0, 11.5_f32),
            ];
            for (id, bx, rad) in btns {
                let is_pressed = self.pressed_btn == Some(id);
                let is_hovered = self.hovered_btn == Some(id);
                if is_pressed || is_hovered || id == 2 {
                    let pill_r = if is_pressed { rad - 0.8 } else { rad };
                    let fill_b = if is_pressed {
                        &pressed_b
                    } else if is_hovered {
                        &hover_b
                    } else if let Ok(sub_pill_b) =
                        surface.get_or_create_brush(color_with_alpha(t.surface_hover, 0.55))
                    {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: bx, y: cy },
                                radiusX: pill_r,
                                radiusY: pill_r,
                            },
                            &sub_pill_b,
                        );
                        draw_specular_rim(
                            surface,
                            D2D_RECT_F {
                                left: bx - pill_r,
                                top: cy - pill_r,
                                right: bx + pill_r,
                                bottom: cy + pill_r,
                            },
                            pill_r,
                            t,
                            0.42,
                        );
                        continue;
                    } else {
                        &hover_b
                    };
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: bx, y: cy },
                            radiusX: pill_r,
                            radiusY: pill_r,
                        },
                        fill_b,
                    );
                    draw_specular_rim(
                        surface,
                        D2D_RECT_F {
                            left: bx - pill_r,
                            top: cy - pill_r,
                            right: bx + pill_r,
                            bottom: cy + pill_r,
                        },
                        pill_r,
                        t,
                        0.60,
                    );
                }
            }
            let _ = draw_vec_media_prev(surface, self.width - 76.0, cy, 12.5, text_c);
            if self.track.is_playing {
                let _ = draw_vec_media_pause(surface, self.width - 48.0, cy, 14.0, text_c);
            } else {
                let _ = draw_vec_media_play(surface, self.width - 47.4, cy, 14.0, text_c);
            }
            let _ = draw_vec_media_next(surface, self.width - 20.0, cy, 12.5, text_c);

            // Sleek inset progress pill cleanly separated from bottom glass rim
            let now = Instant::now();
            let total = (self.dismiss_at.saturating_duration_since(self.shown_at))
                .as_secs_f32()
                .max(0.5);
            let rem = if self.hovered {
                1.0
            } else {
                (self.dismiss_at.saturating_duration_since(now).as_secs_f32() / total)
                    .clamp(0.0, 1.0)
            };
            if rem > 0.01 && !self.hiding {
                let bar_l = text_left;
                let bar_r = self.width - 14.0;
                let bar_top = self.height - 6.5;
                let bar_bot = self.height - 4.3;
                let bar_rad = (bar_bot - bar_top) * 0.5;
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: bar_l,
                            top: bar_top,
                            right: bar_r,
                            bottom: bar_bot,
                        },
                        radiusX: bar_rad,
                        radiusY: bar_rad,
                    },
                    &bar_track_b,
                );
                let fill_r = (bar_l + (bar_r - bar_l) * rem).max(bar_l + 3.0);
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: bar_l,
                            top: bar_top,
                            right: fill_r,
                            bottom: bar_bot,
                        },
                        radiusX: bar_rad,
                        radiusY: bar_rad,
                    },
                    &bar_fill_b,
                );
            }
            drop(_opacity_layer);
        }
        let _ = frame.finish_immediate(surface);
    }
}

unsafe extern "system" fn banner_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        banner_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn banner_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER => {
            if wparam.0 == TIMER_BANNER_ANIM_ID {
                BANNER.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(b) = guard.as_mut() {
                            b.step_frame();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_BANNER_ART_READY => {
            if let Some((title, (aw, ah, pixels))) =
                PENDING_BANNER_ART.lock().ok().and_then(|mut g| g.take())
            {
                BANNER.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(b) = guard.as_mut() {
                            if b.visible && b.track.title == title {
                                b.art_accent = extract_cover_accent_bgra(aw, ah, &pixels);
                                b.artwork = b
                                    .surface
                                    .as_ref()
                                    .and_then(|s| s.create_icon_bitmap(aw, ah, &pixels).ok());
                                b.render();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            BANNER.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(b) = guard.as_mut() {
                        if !b.tracking_mouse {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            b.tracking_mouse = true;
                        }
                        b.hovered = true;
                        if b.hiding {
                            b.hiding = false;
                            b.anim.config = b.tokens.motion.open_spring;
                            b.anim.target = 1.0;
                        }
                        b.sync_timer();
                        let x = x_px as f32 * 96.0 / b.dpi;
                        let y = y_px as f32 * 96.0 / b.dpi;
                        let next_btn = banner_button_at(b.width, x, y);
                        if next_btn != b.hovered_btn {
                            b.hovered_btn = next_btn;
                            b.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            BANNER.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(b) = guard.as_mut() {
                        b.tracking_mouse = false;
                        b.hovered = false;
                        b.hovered_btn = None;
                        b.pressed_btn = None;
                        let now = Instant::now();
                        b.dismiss_at = now + Duration::from_millis(BANNER_LEAVE_GRACE_MS);
                        b.sync_timer();
                        b.render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            BANNER.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(b) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / b.dpi;
                        let y = y_px as f32 * 96.0 / b.dpi;
                        let next_press = banner_button_at(b.width, x, y);
                        if next_press != b.pressed_btn {
                            b.pressed_btn = next_press;
                            b.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            BANNER.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(b) = guard.as_mut() {
                        b.pressed_btn = None;
                        let x = x_px as f32 * 96.0 / b.dpi;
                        let y = y_px as f32 * 96.0 / b.dpi;
                        match banner_button_at(b.width, x, y) {
                            Some(1) => {
                                control_media_session_async(
                                    &b.track.source_app,
                                    MediaControlCmd::Previous,
                                );
                                let now = Instant::now();
                                b.shown_at = now;
                                b.dismiss_at = now + Duration::from_millis(BANNER_HOLD_MS);
                                b.render();
                            }
                            Some(2) => {
                                control_media_session_async(
                                    &b.track.source_app,
                                    MediaControlCmd::TogglePlayPause,
                                );
                                b.track.is_playing = !b.track.is_playing;
                                let now = Instant::now();
                                b.shown_at = now;
                                b.dismiss_at = now + Duration::from_millis(BANNER_HOLD_MS);
                                b.sync_timer();
                                b.render();
                            }
                            Some(3) => {
                                control_media_session_async(
                                    &b.track.source_app,
                                    MediaControlCmd::Next,
                                );
                                let now = Instant::now();
                                b.shown_at = now;
                                b.dismiss_at = now + Duration::from_millis(BANNER_HOLD_MS);
                                b.render();
                            }
                            _ => {
                                let src = b.track.source_app.clone();
                                let title = b.track.title.clone();
                                b.begin_hide();
                                let _ = focus_media_source_window(&src, &title);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn ensure_banner_window(dark_mode: bool) -> bool {
    BANNER.with(|cell| {
        if cell.borrow().is_some() {
            return true;
        }
        unsafe {
            let Ok(hinstance) = GetModuleHandleW(None) else {
                return false;
            };
            BANNER_REG.with(|reg| {
                if !*reg.borrow() {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(banner_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellMediaBanner"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc);
                    *reg.borrow_mut() = true;
                }
            });

            let Ok(hwnd) = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("GlassShellMediaBanner"),
                w!(""),
                WS_POPUP,
                0,
                0,
                BANNER_W_DIP as i32,
                BANNER_H_DIP as i32,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return false;
            };
            let dpi = monitor_from_cursor().dpi;
            let w_px = (BANNER_W_DIP * dpi / 96.0).round() as i32;
            let h_px = (BANNER_H_DIP * dpi / 96.0).round() as i32;
            let tokens = DesignTokens::from_theme(&ThemeConfig {
                dark_mode,
                ..ThemeConfig::default()
            });
            let (comp_blur, backdrop) = if is_windows_11_or_newer() {
                match RoundedBlurBackdrop::new(hwnd, 26.0) {
                    Ok(cb) => (Some(cb), None),
                    Err(_) => (
                        None,
                        GlassBackdropWindow::new_with_blur(dark_mode, tokens.effects.blur_enabled),
                    ),
                }
            } else {
                (
                    None,
                    GlassBackdropWindow::new_with_blur(dark_mode, tokens.effects.blur_enabled),
                )
            };
            let now = Instant::now();
            *cell.borrow_mut() = Some(MediaBanner {
                hwnd,
                comp_blur,
                backdrop,
                surface: None,
                dpi,
                width: BANNER_W_DIP,
                height: BANNER_H_DIP,
                x_px: 0,
                target_y_px: 36,
                last_win_y_px: i32::MIN,
                w_px,
                h_px,
                tokens,
                visible: false,
                hiding: false,
                hovered: false,
                tracking_mouse: false,
                hovered_btn: None,
                pressed_btn: None,
                track: MediaTrackInfo::default(),
                artwork: None,
                art_accent: None,
                anim: Spring::new(0.0, SpringConfig::NORMALIZED_SMOOTH),
                eq_phase: 0.0,
                timer_interval_ms: None,
                shown_at: now,
                dismiss_at: now,
                last_frame: now,
            });
            true
        }
    })
}

/// Shows the animated top-center track-change mini-player without stealing focus.
pub fn show_media_banner(track: MediaTrackInfo, top_y_px: i32, dark_mode: bool) {
    let theme = ThemeConfig {
        dark_mode,
        ..ThemeConfig::default()
    };
    show_media_banner_themed(track, top_y_px, &theme);
}

/// Theme-aware variant of `show_media_banner` applying the full `ThemeConfig` accent & scale.
pub fn show_media_banner_themed(track: MediaTrackInfo, top_y_px: i32, theme: &ThemeConfig) {
    let dark_mode = theme.dark_mode;
    if !track.has_track() || !ensure_banner_window(dark_mode) {
        return;
    }

    let track_title = track.title.clone();
    let notify_hwnd_val = BANNER.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return 0isize;
        };
        let Some(b) = guard.as_mut() else {
            return 0isize;
        };
        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let w_px = (BANNER_W_DIP * dpi / 96.0).round() as i32;
        let h_px = (BANNER_H_DIP * dpi / 96.0).round() as i32;
        let margin_px = (8.0 * dpi / 96.0).round() as i32;
        let center_x = mon.work_rect.left + (mon.work_rect.right - mon.work_rect.left) / 2;
        let desired_y = if top_y_px >= mon.rect.top && top_y_px <= mon.rect.bottom {
            top_y_px
        } else {
            mon.work_rect.top + (6.0 * dpi / 96.0).round() as i32
        };
        let (x_px, y_px, _, _) = clamp_popup_rect_in_work_area(
            center_x,
            desired_y,
            w_px,
            h_px,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );

        b.dpi = dpi;
        b.w_px = w_px;
        b.h_px = h_px;
        b.x_px = x_px;
        b.target_y_px = y_px;
        b.tokens = DesignTokens::from_theme(theme);
        if b.comp_blur.is_none() {
            if b.backdrop
                .as_ref()
                .map(|bd| bd.is_blur_enabled() != b.tokens.effects.blur_enabled)
                .unwrap_or(true)
            {
                b.backdrop =
                    GlassBackdropWindow::new_with_blur(dark_mode, b.tokens.effects.blur_enabled);
            } else if let Some(ref bd) = b.backdrop {
                bd.set_dark_mode(dark_mode);
            }
        }
        if b.surface.is_none() {
            let Ok(s) = GfxSurface::new(b.hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
                return 0isize;
            };
            b.surface = Some(s);
        }
        if let Some(ref mut surface) = b.surface {
            let _ = surface.resize(w_px.max(1) as u32, h_px.max(1) as u32, dpi);
        }

        b.track = track;
        b.artwork = None;
        b.art_accent = None;
        b.hiding = false;
        b.last_win_y_px = i32::MIN;
        if !b.visible {
            b.anim = Spring::new(0.0, b.tokens.motion.open_spring);
            if b.tokens.motion.enabled {
                b.anim.target = 1.0;
            } else {
                b.anim.snap(1.0);
            }
        } else {
            b.anim.config = b.tokens.motion.open_spring;
            if b.tokens.motion.enabled {
                b.anim.target = 1.0;
            } else {
                b.anim.snap(1.0);
            }
        }
        b.visible = true;
        let now = Instant::now();
        b.shown_at = now;
        b.dismiss_at = now + Duration::from_millis(BANNER_HOLD_MS);
        b.last_frame = now;

        b.sync_positions();
        b.render();
        b.sync_timer();
        b.hwnd.0 as isize
    });

    if notify_hwnd_val != 0 {
        std::thread::spawn(move || {
            if let Some(item) = query_primary_media_with_artwork() {
                if item.info.title == track_title {
                    if let Some(thumb) = item.thumbnail {
                        if let Ok(mut g) = PENDING_BANNER_ART.lock() {
                            *g = Some((track_title, thumb));
                        }
                        unsafe {
                            let _ = PostMessageW(
                                HWND(notify_hwnd_val as *mut _),
                                WM_APP_BANNER_ART_READY,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            }
        });
    }
}

/// Keeps playback icon state synced if the banner is already visible for the same track,
/// and stops the equalizer timer immediately when playback pauses or stops.
pub fn update_media_banner_state(track: &MediaTrackInfo) {
    BANNER.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(b) = guard.as_mut() {
                if !b.visible {
                    return;
                }
                if !track.has_track() && b.track.is_playing {
                    b.track.is_playing = false;
                    b.sync_timer();
                    b.render();
                } else if b.track.title == track.title && b.track.is_playing != track.is_playing {
                    b.track.is_playing = track.is_playing;
                    b.sync_timer();
                    b.render();
                }
            }
        }
    });
}

/// Immediately hides the top-center track banner (e.g. when opening the full Media flyout).
pub fn hide_media_banner() {
    BANNER.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(b) = guard.as_mut() {
                b.hide_immediately();
            }
        }
    });
}

/// Destroys the banner window cleanly on shutdown.
pub fn destroy_media_banner() {
    BANNER.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(mut b) = guard.take() {
                b.hide_immediately();
                b.comp_blur = None;
                b.backdrop = None;
                unsafe {
                    if !b.hwnd.0.is_null() {
                        let _ = DestroyWindow(b.hwnd);
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_timer_disarms_when_hidden_or_paused_hovered() {
        assert_eq!(
            compute_banner_timer_ms(false, false, true, true, true, false, 2000),
            None
        );
        assert_eq!(
            compute_banner_timer_ms(true, false, false, false, true, false, 2000),
            Some(16)
        );
        assert_eq!(
            compute_banner_timer_ms(true, true, true, false, true, false, 2000),
            Some(16)
        );
        assert_eq!(
            compute_banner_timer_ms(true, false, true, true, true, false, 2000),
            Some(33)
        );
        assert_eq!(
            compute_banner_timer_ms(true, false, true, false, true, true, 2000),
            None
        );
        assert_eq!(
            compute_banner_timer_ms(true, false, true, false, true, false, 1800),
            Some(1800)
        );
    }

    #[test]
    fn extract_cover_accent_handles_dominant_hues_grayscale_and_invalid_buffers() {
        assert!(extract_cover_accent_bgra(0, 16, &[]).is_none());
        assert!(extract_cover_accent_bgra(4, 4, &[0u8; 8]).is_none());

        // Solid grayscale image -> None (keep default system accent)
        let gray = [128u8, 128, 128, 255].repeat(16 * 16);
        assert!(extract_cover_accent_bgra(16, 16, &gray).is_none());

        // Transparent image -> None
        let trans = [255u8, 0, 0, 0].repeat(16 * 16);
        assert!(extract_cover_accent_bgra(16, 16, &trans).is_none());

        // Predominantly cobalt blue with small warm highlight -> blue hue dominates
        let mut blue_cover = [210u8, 95, 30, 255].repeat(16 * 16); // BGRA
        for y in 0..3 {
            for x in 0..3 {
                let i = (y * 16 + x) * 4;
                blue_cover[i] = 40;
                blue_cover[i + 1] = 80;
                blue_cover[i + 2] = 220;
                blue_cover[i + 3] = 255;
            }
        }
        let col = extract_cover_accent_bgra(16, 16, &blue_cover).expect("blue accent");
        assert!(col.b > col.r && col.b > col.g);

        // Non-square 32x16 emerald green cover
        let green = [90u8, 190, 40, 255].repeat(32 * 16); // BGRA
        let gc = extract_cover_accent_bgra(32, 16, &green).expect("green accent");
        assert!(gc.g > gc.r && gc.g > gc.b);

        // Extreme V=1.0 pixel falls outside V in [0.2, 0.9] and is ignored
        let max_v = [0u8, 0, 255, 255].repeat(4);
        assert!(extract_cover_accent_bgra(2, 2, &max_v).is_none());

        // Tiny 2x2 saturated crimson cover (V ~ 0.88, S ~ 0.91) is restrained and disabled in High Contrast
        let neon = [20u8, 20, 225, 255].repeat(4);
        let raw = extract_cover_accent_bgra(2, 2, &neon).expect("red accent");
        let dark_bg = D2D1_COLOR_F {
            r: 0.08,
            g: 0.09,
            b: 0.11,
            a: 1.0,
        };
        assert!(restrained_cover_accent(raw, dark_bg, true).is_none());
        let restrained = restrained_cover_accent(raw, dark_bg, false).expect("restrained");
        let (_, sat, _) = rgb_to_hsv(restrained.r, restrained.g, restrained.b);
        assert!(sat <= 0.69);
        assert!(contrast_ratio(restrained, dark_bg) >= 4.5);
        let on_ink = glass_gfx::contrasting_text_on(restrained);
        assert!(contrast_ratio(restrained, on_ink) >= 4.5);
    }
}
