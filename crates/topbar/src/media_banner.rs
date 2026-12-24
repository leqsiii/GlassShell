use glass_core::{concentric_radius, Spring, SpringConfig, SurfaceRole, ThemeConfig, R_COMPACT};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, contrast_ratio, draw_specular_rim,
    draw_synchronized_soundwave, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, draw_vec_music_note, monitor_from_cursor, os_backdrop_tier,
    relative_luminance, DesignTokens, FontWeight, FrameClock, GfxSurface, GlassBackdropWindow,
    IconBitmap, OsBackdropTier, PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign,
    REDUCED_MOTION_FADE_MS, VIZ_FALLBACK_END, VIZ_FALLBACK_START,
};
use glass_win_shell::{
    control_media_session_async, focus_media_source_window, query_primary_media_with_artwork,
    sample_viz_bars, MediaControlCmd, MediaThumbnail, MediaTrackInfo,
};
use std::cell::{Cell, RefCell};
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
    font_cache: RefCell<
        Option<(
            u64,
            u16,
            windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
            windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
        )>,
    >,
    art_clip_cache: RefCell<
        Option<(
            u64,
            i32,
            i32,
            i32,
            windows::Win32::Graphics::Direct2D::ID2D1RoundedRectangleGeometry,
        )>,
    >,
    dpi: f32,
    width: f32,
    height: f32,
    x_px: i32,
    target_y_px: i32,
    last_win_y_px: i32,
    last_alpha_q: i32,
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
    /// Visualizer snapshot on screen, 0 for none.
    drawn_snapshot: u64,
    timer_interval_ms: Option<u32>,
    shown_at: Instant,
    dismiss_at: Instant,
    frame_clock: FrameClock,
}

thread_local! {
    static BANNER_REG: Cell<bool> = const { Cell::new(false) };
    static BANNER: RefCell<Option<MediaBanner>> = const { RefCell::new(None) };
}

static BANNER_VIZ_ENABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Pure suppression predicate (`DESIGN.md` §8 rule 9): suppresses duplicate track-change
/// banners when fullscreen-hidden OR when Glass Island is enabled and actively showing media.
pub fn should_suppress_media_banner(
    island_enabled: bool,
    island_show_media: bool,
    fullscreen_hidden: bool,
) -> bool {
    fullscreen_hidden || (island_enabled && island_show_media)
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

/// Pure one-shot dismiss deadline timer scheduler for the Media Banner (animation frames run
/// on the unified display-synced VBlank frame clock with ZERO 16 ms / 33 ms `SetTimer` loops):
/// - Hidden -> `None` (kill timer, 0 wakeups)
/// - Hiding or actively hovered -> `None` (no dismiss timer needed)
/// - Visible and not hovered -> single one-shot dismiss timer `Some(rem_ms)`
pub(crate) fn compute_banner_timer_ms(
    visible: bool,
    hiding: bool,
    _anim_settled: bool,
    _is_playing: bool,
    _motion_enabled: bool,
    hovered: bool,
    rem_ms: u32,
) -> Option<u32> {
    if !visible || hiding || hovered {
        return None;
    }
    Some(rem_ms.clamp(50, 10_000))
}

/// High-contrast frosted surface + ink calculation for `MediaBanner`.
/// Enforces a legibility floor (`>= 0.78` Dark `#1A1A1C`, `>= 0.86` Light `#F5F6F8`) so track
/// titles stay crisp even over bright vibrant pink browser tabs (`#F4A7C3` / `#F878A8`) and mid-fade.
pub(crate) fn media_banner_surface_and_ink(
    tokens: &DesignTokens,
) -> (D2D1_COLOR_F, D2D1_COLOR_F, D2D1_COLOR_F) {
    let bg = if tokens.effects.high_contrast {
        tokens.bg_primary
    } else if !tokens.effects.blur_enabled || tokens.effects.reduced_effects {
        color_with_alpha(tokens.popover_bg, 0.97)
    } else {
        tokens.popover_glass()
    };
    let fg = if tokens.effects.high_contrast {
        color_with_alpha(tokens.text, 1.0)
    } else {
        glass_gfx::contrasting_text_on(D2D1_COLOR_F {
            r: bg.r,
            g: bg.g,
            b: bg.b,
            a: 1.0,
        })
    };
    let sub = if tokens.effects.high_contrast {
        color_with_alpha(tokens.muted, 0.95)
    } else {
        color_with_alpha(fg, 0.78)
    };
    (bg, fg, sub)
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

#[derive(Debug, Clone, Copy)]
pub(crate) struct MediaBannerGeometry {
    pub outer_radius: f32,
    pub art_inset: f32,
    pub art_radius: f32,
    pub progress_left: f32,
    pub progress_right: f32,
    pub progress_top: f32,
    pub progress_bottom: f32,
}

/// Computes mathematically concentric corner radii and corner-safe progress bar bounds
/// for the floating Media Track Banner across all `CornerPreset` scales.
pub(crate) fn compute_media_banner_geometry(
    width: f32,
    height: f32,
    radii_scale: f32,
) -> MediaBannerGeometry {
    let max_outer = ((height - 4.0) * 0.5).clamp(8.0, 20.0);
    let outer_radius = (R_COMPACT * radii_scale).clamp(6.0, max_outer);
    let art_inset = 8.0_f32;
    let art_radius = concentric_radius(outer_radius, art_inset).clamp(4.0, 12.0);
    let progress_left = 58.0_f32;
    // Keep right end strictly before the bottom-right corner arc begins to curve upward.
    let progress_right = (width - outer_radius.max(16.0) - 2.0).max(progress_left + 24.0);
    let progress_top = height - 7.0;
    let progress_bottom = height - 5.0;
    MediaBannerGeometry {
        outer_radius,
        art_inset,
        art_radius,
        progress_left,
        progress_right,
        progress_top,
        progress_bottom,
    }
}

impl MediaBanner {
    fn sync_positions(&mut self) {
        let t = self.anim.value.clamp(0.0, 1.0);
        let y_off = ((1.0 - t) * -22.0 * self.dpi / 96.0).round() as i32;
        let y_px = self.target_y_px + y_off;
        let alpha = t.clamp(0.0, 1.0);
        let alpha_q = (alpha * 100.0).round() as i32;
        if y_px == self.last_win_y_px && alpha_q == self.last_alpha_q && self.visible {
            return;
        }
        self.last_win_y_px = y_px;
        self.last_alpha_q = alpha_q;
        let geom = compute_media_banner_geometry(self.width, self.height, self.tokens.radii.scale);
        let radius_dip = geom.outer_radius;
        let r_px = (radius_dip * self.dpi / 96.0).round() as i32;
        if let Some(ref mut cb) = self.comp_blur {
            if self.tokens.effects.blur_enabled && alpha > 0.02 {
                cb.set_dark(self.tokens.dark);
                cb.update_pill_opacity(
                    0.0,
                    0.0,
                    self.w_px as f32,
                    self.h_px as f32,
                    r_px as f32,
                    alpha,
                );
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
            if alpha <= 0.35 || !self.tokens.effects.blur_enabled {
                bd.hide();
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
            } else {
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
            }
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
        let viz_on = BANNER_VIZ_ENABLED.load(std::sync::atomic::Ordering::Relaxed);
        let want_capture = self.visible
            && !self.hiding
            && self.track.is_playing
            && self.tokens.motion.enabled
            && viz_on;
        glass_win_shell::audio_viz_set_client(glass_win_shell::VIZ_CLIENT_BANNER, want_capture);

        let wants_clock = self.visible
            && (self.hiding
                || !self.anim.is_settled()
                || (!self.tokens.motion.enabled
                    && (self.anim.target - self.anim.value).abs() > 0.005)
                || (self.track.is_playing && viz_on && self.tokens.motion.enabled));
        if wants_clock {
            self.frame_clock.arm(Instant::now());
            glass_powertools::wake_overlay_frame_clock();
        } else {
            self.frame_clock.disarm();
        }

        let rem_ms = self
            .dismiss_at
            .saturating_duration_since(Instant::now())
            .as_millis()
            .clamp(50, 10_000) as u32;
        let desired = compute_banner_timer_ms(
            self.visible,
            self.hiding,
            self.anim.is_settled(),
            self.track.is_playing && viz_on,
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
                unsafe {
                    let _ = SetTimer(self.hwnd, TIMER_BANNER_ANIM_ID, ms, None);
                }
                self.timer_interval_ms = Some(ms);
            }
        }
    }

    fn hide_immediately(&mut self) {
        glass_win_shell::audio_viz_set_client(glass_win_shell::VIZ_CLIENT_BANNER, false);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_BANNER_ANIM_ID);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.timer_interval_ms = None;
        self.last_win_y_px = i32::MIN;
        self.last_alpha_q = -1;
        if let Some(ref mut cb) = self.comp_blur {
            cb.set_visible(false);
        }
        if let Some(ref bd) = self.backdrop {
            bd.hide();
        }
        self.visible = false;
        self.hiding = false;
        self.frame_clock.disarm();
        self.hovered = false;
        self.tracking_mouse = false;
        self.hovered_btn = None;
        self.pressed_btn = None;
        self.artwork = None;
        self.art_accent = None;
        if let Ok(mut fc) = self.font_cache.try_borrow_mut() {
            fc.take();
        }
        if let Ok(mut ac) = self.art_clip_cache.try_borrow_mut() {
            ac.take();
        }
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
        self.hiding = true;
        self.anim.config = self.tokens.motion.popover_preset(false);
        self.anim.target = 0.0;
        self.frame_clock.arm(Instant::now());
        glass_powertools::wake_overlay_frame_clock();
        self.sync_timer();
    }

    fn step_frame(&mut self) -> bool {
        if !self.visible {
            self.frame_clock.disarm();
            return false;
        }
        let now = Instant::now();
        let Some(dt) = self.frame_clock.tick(now) else {
            if self.frame_clock.take_watchdog_tripped() {
                let target = if self.anim.target.is_finite() {
                    self.anim.target.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                self.anim.snap(target);
                if self.hiding || target <= 0.02 {
                    self.hide_immediately();
                } else {
                    self.sync_positions();
                    self.render();
                }
            }
            return false;
        };

        if !self.hiding && !self.hovered && now >= self.dismiss_at {
            self.begin_hide();
            if !self.visible {
                return false;
            }
        }

        let was_settled = self.anim.is_settled();
        let anim_still = if self.tokens.motion.enabled {
            self.tokens.motion.step_spring(&mut self.anim, dt)
        } else {
            let step_a = (dt * 1000.0) / REDUCED_MOTION_FADE_MS.max(1.0);
            let diff = self.anim.target - self.anim.value;
            if diff.abs() <= step_a {
                self.anim.snap(self.anim.target);
                false
            } else {
                self.anim.value = (self.anim.value + diff.signum() * step_a).clamp(0.0, 1.0);
                self.anim.velocity = 0.0;
                true
            }
        };
        let viz_on = BANNER_VIZ_ENABLED.load(std::sync::atomic::Ordering::Relaxed);
        let playing_anim = self.track.is_playing && viz_on && self.tokens.motion.enabled;

        if self.hiding && self.anim.value <= 0.02 {
            self.hide_immediately();
            return false;
        }

        self.sync_timer();
        // The visualizer has 60 new frames per second, the display may ask for 360.
        let snapshot = if playing_anim {
            let _ = glass_win_shell::audio_viz_frame();
            glass_win_shell::audio_viz_snapshot_id()
        } else {
            0
        };
        let viz_changed = snapshot != self.drawn_snapshot;
        self.drawn_snapshot = snapshot;
        if anim_still || !was_settled || viz_changed || self.hiding {
            self.sync_positions();
            self.render();
        }
        self.frame_clock.is_armed()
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
            let geom = compute_media_banner_geometry(self.width, self.height, t.radii.scale);
            let radius = geom.outer_radius;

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

            // High-contrast neutral Liquid Glass floor so track titles remain crisp even over
            // vibrant pink browser tabs (`#F4A7C3` / `#F878A8`) and mid-fade.
            let (bot_c, text_c, sub_c) = media_banner_surface_and_ink(t);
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

            let Ok(bg_b) = surface.get_or_create_brush(bot_c) else {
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
            let Ok(_unused_white_b) = surface.get_or_create_brush(D2D1_COLOR_F {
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
            // Single-layer neutral Liquid Glass shell (`R_COMPACT = 18 DIP`, concentric with 40x40 artwork).
            draw_specular_rim(surface, outer_rect, radius, &self.tokens, 0.88);

            // Left 40x40 concentric rounded-square artwork (`R_inner = R_outer - 8 DIP`)
            let art_r = D2D_RECT_F {
                left: geom.art_inset,
                top: geom.art_inset,
                right: geom.art_inset + 40.0,
                bottom: geom.art_inset + 40.0,
            };
            let art_rad = geom.art_radius;
            let art_rr = D2D1_ROUNDED_RECT {
                rect: art_r,
                radiusX: art_rad,
                radiusY: art_rad,
            };
            if let Some(ref bmp) = self.artwork {
                let clip_key = (
                    surface.generation(),
                    (art_r.right - art_r.left).round() as i32,
                    (art_r.bottom - art_r.top).round() as i32,
                    (art_rad * 2.0).round() as i32,
                );
                let cached_clip = self.art_clip_cache.try_borrow().ok().and_then(|g| {
                    g.as_ref()
                        .filter(|e| (e.0, e.1, e.2, e.3) == clip_key)
                        .map(|e| e.4.clone())
                });
                let clip_opt = cached_clip.or_else(|| {
                    let g = surface
                        .d2d_factory
                        .CreateRoundedRectangleGeometry(&art_rr)
                        .ok()?;
                    if let Ok(mut slot) = self.art_clip_cache.try_borrow_mut() {
                        *slot = Some((clip_key.0, clip_key.1, clip_key.2, clip_key.3, g.clone()));
                    }
                    Some(g)
                });
                if let Some(clip_geom) = clip_opt {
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

            // 5-bar micro-visualizer aligned inline right of the text block (collapses to 5 calm 3 DIP dots when paused).
            let viz_on = BANNER_VIZ_ENABLED.load(std::sync::atomic::Ordering::Relaxed);
            if viz_on {
                let vf = glass_win_shell::audio_viz_frame();
                let bars5 = if self.track.is_playing {
                    sample_viz_bars::<5>(&vf)
                } else {
                    [0.0; 5]
                };
                let (vs, ve) = if let Some(cov) = cover_accent {
                    let ve = D2D1_COLOR_F {
                        r: (cov.r * 0.45 + VIZ_FALLBACK_END.r * 0.55).clamp(0.0, 1.0),
                        g: (cov.g * 0.45 + VIZ_FALLBACK_END.g * 0.55).clamp(0.0, 1.0),
                        b: (cov.b * 0.45 + VIZ_FALLBACK_END.b * 0.55).clamp(0.0, 1.0),
                        a: 1.0,
                    };
                    (cov, ve)
                } else {
                    (VIZ_FALLBACK_START, VIZ_FALLBACK_END)
                };
                draw_synchronized_soundwave(
                    surface,
                    D2D_RECT_F {
                        left: self.width - 118.0,
                        top: 20.0,
                        right: self.width - 94.0,
                        bottom: 34.0,
                    },
                    &bars5,
                    1.0,
                    self.track.is_playing,
                    vs,
                    ve,
                    text_c,
                    1.0,
                );
            }

            // Minimalist 2-line text block (Title + Artist • App)
            let text_left = 58.0_f32;
            let text_right = if viz_on {
                self.width - 124.0
            } else {
                self.width - 92.0
            };
            let txt_scale = self.tokens.text_scale.clamp(0.85, 1.25);
            let ts_q = (txt_scale * 100.0).round() as u16;
            let gfx_gen = surface.generation();
            let fonts_opt = {
                if let Ok(mut fc) = self.font_cache.try_borrow_mut() {
                    let stale = fc
                        .as_ref()
                        .map(|(g, q, _, _)| *g != gfx_gen || *q != ts_q)
                        .unwrap_or(true);
                    if stale {
                        if let (Ok(ft), Ok(fs)) = (
                            surface.create_font_ex(
                                glass_core::T_BODY * txt_scale,
                                FontWeight::SemiBold,
                                TextAlign::Leading,
                                false,
                            ),
                            surface.create_font_ex(
                                glass_core::T_CAPTION * txt_scale,
                                FontWeight::Regular,
                                TextAlign::Leading,
                                false,
                            ),
                        ) {
                            *fc = Some((gfx_gen, ts_q, ft, fs));
                        }
                    }
                    fc.as_ref().map(|(_, _, ft, fs)| (ft.clone(), fs.clone()))
                } else {
                    None
                }
            };
            if let Some((font_title, font_sub)) = fonts_opt {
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

            // Unified circular Liquid Glass transport controls (soft hover fill without harsh outline rings)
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
                    let pill_r = if is_pressed { rad - 0.9 } else { rad };
                    if is_pressed {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: bx, y: cy },
                                radiusX: pill_r,
                                radiusY: pill_r,
                            },
                            &pressed_b,
                        );
                    } else if is_hovered {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: bx, y: cy },
                                radiusX: pill_r,
                                radiusY: pill_r,
                            },
                            &hover_b,
                        );
                    } else if let Ok(sub_pill_b) =
                        surface.get_or_create_brush(color_with_alpha(t.surface_hover, 0.48))
                    {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: bx, y: cy },
                                radiusX: pill_r,
                                radiusY: pill_r,
                            },
                            &sub_pill_b,
                        );
                    }
                    if id == 2 {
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
                            if is_hovered || is_pressed { 0.30 } else { 0.22 },
                        );
                    }
                }
            }
            let prev_fg = if self.hovered_btn == Some(1) || self.pressed_btn == Some(1) {
                text_c
            } else {
                color_with_alpha(text_c, 0.84)
            };
            let next_fg = if self.hovered_btn == Some(3) || self.pressed_btn == Some(3) {
                text_c
            } else {
                color_with_alpha(text_c, 0.84)
            };
            let _ = draw_vec_media_prev(surface, self.width - 76.0, cy, 12.2, prev_fg);
            if self.track.is_playing {
                let _ = draw_vec_media_pause(surface, self.width - 48.0, cy, 13.6, text_c);
            } else {
                let _ = draw_vec_media_play(surface, self.width - 47.4, cy, 13.6, text_c);
            }
            let _ = draw_vec_media_next(surface, self.width - 20.0, cy, 12.2, next_fg);

            // Sleek inset progress pill cleanly separated from bottom-right rounded corner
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
                let bar_l = geom.progress_left;
                let bar_r = geom.progress_right;
                let bar_top = geom.progress_top;
                let bar_bot = geom.progress_bottom;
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
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            BANNER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let Some(ref mut surface) = st.surface {
                            if surface.recover_from_device_loss(hwnd, "media_banner") {
                                st.artwork = None;
                                st.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER => {
            if wparam.0 == TIMER_BANNER_ANIM_ID {
                let _ = KillTimer(hwnd, TIMER_BANNER_ANIM_ID);
                BANNER.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(b) = guard.as_mut() {
                            b.timer_interval_ms = None;
                            if b.visible
                                && !b.hiding
                                && !b.hovered
                                && Instant::now() >= b.dismiss_at
                            {
                                b.begin_hide();
                            } else {
                                b.sync_timer();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_BANNER_ART_READY => {
            if let Some((key, (aw, ah, pixels))) =
                PENDING_BANNER_ART.lock().ok().and_then(|mut g| g.take())
            {
                BANNER.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(b) = guard.as_mut() {
                            let cur_key = format!(
                                "{}|{}|{}",
                                b.track.source_app, b.track.title, b.track.artist
                            );
                            if b.visible && cur_key == key {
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
                            b.anim.config = b.tokens.motion.popover_preset(true);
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
                            Some(1) if b.track.prev_enabled => {
                                control_media_session_async(
                                    &b.track.source_app,
                                    MediaControlCmd::Previous,
                                );
                                let now = Instant::now();
                                b.shown_at = now;
                                b.dismiss_at = now + Duration::from_millis(BANNER_HOLD_MS);
                                b.render();
                            }
                            Some(2) if b.track.play_pause_enabled => {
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
                            Some(3) if b.track.next_enabled => {
                                control_media_session_async(
                                    &b.track.source_app,
                                    MediaControlCmd::Next,
                                );
                                let now = Instant::now();
                                b.shown_at = now;
                                b.dismiss_at = now + Duration::from_millis(BANNER_HOLD_MS);
                                b.render();
                            }
                            Some(1..=3) => {}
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
        if cell.try_borrow().map(|g| g.is_some()).unwrap_or(false) {
            return true;
        }
        unsafe {
            let Ok(hinstance) = GetModuleHandleW(None) else {
                return false;
            };
            BANNER_REG.with(|reg| {
                if !reg.get() {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(banner_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellMediaBanner"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc);
                    reg.set(true);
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
            let (comp_blur, backdrop) = match os_backdrop_tier() {
                OsBackdropTier::Win11RoundedBlur => {
                    match RoundedBlurBackdrop::new(hwnd, SurfaceRole::FloatingPopover.blur_dip()) {
                        Ok(cb) => (Some(cb), None),
                        Err(_) => (
                            None,
                            GlassBackdropWindow::new_with_blur(
                                dark_mode,
                                tokens.effects.blur_enabled,
                            ),
                        ),
                    }
                }
                OsBackdropTier::Win10ClippedGlass => (
                    None,
                    GlassBackdropWindow::new_with_blur(dark_mode, tokens.effects.blur_enabled),
                ),
                OsBackdropTier::BasicFallback => (None, None),
            };
            let now = Instant::now();
            if let Ok(mut slot) = cell.try_borrow_mut() {
                *slot = Some(MediaBanner {
                    hwnd,
                    comp_blur,
                    backdrop,
                    surface: None,
                    font_cache: RefCell::new(None),
                    art_clip_cache: RefCell::new(None),
                    dpi,
                    width: BANNER_W_DIP,
                    height: BANNER_H_DIP,
                    x_px: 0,
                    target_y_px: 36,
                    last_win_y_px: i32::MIN,
                    last_alpha_q: -1,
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
                    drawn_snapshot: 0,
                    timer_interval_ms: None,
                    shown_at: now,
                    dismiss_at: now,
                    frame_clock: FrameClock::new(),
                });
                true
            } else {
                let _ = DestroyWindow(hwnd);
                false
            }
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
    let (notify_hwnd_val, expected_source, expected_artist) = BANNER.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return (0isize, String::new(), String::new());
        };
        let Some(b) = guard.as_mut() else {
            return (0isize, String::new(), String::new());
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
        let held = b.tokens.backdrop;
        // A banner already on screen would only read itself.
        b.tokens = if b.visible {
            DesignTokens::over_backdrop(theme, held)
        } else {
            DesignTokens::sampled(theme, x_px, y_px, w_px, h_px)
        };
        let dark_mode = b.tokens.dark;
        if b.comp_blur.is_none() && os_backdrop_tier() != OsBackdropTier::BasicFallback {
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
                return (0isize, String::new(), String::new());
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
        b.last_alpha_q = -1;
        if !b.visible {
            b.anim = Spring::new(0.0, b.tokens.motion.popover_preset(true));
            b.anim.target = 1.0;
        } else {
            b.anim.config = b.tokens.motion.popover_preset(true);
            b.anim.target = 1.0;
        }
        b.visible = true;
        let now = Instant::now();
        b.shown_at = now;
        b.dismiss_at = now + Duration::from_millis(BANNER_HOLD_MS);
        b.frame_clock.arm(now);
        glass_powertools::wake_overlay_frame_clock();

        // Render & Present Frame 0 BEFORE showing the HWND/backdrop.
        b.render();
        b.sync_positions();
        b.sync_timer();
        (
            b.hwnd.0 as isize,
            b.track.source_app.clone(),
            b.track.artist.clone(),
        )
    });

    if notify_hwnd_val != 0 {
        std::thread::spawn(move || {
            if let Some(item) = query_primary_media_with_artwork() {
                if item.info.source_app == expected_source && item.info.title == track_title {
                    if let Some(thumb) = item.thumbnail {
                        let key = format!("{expected_source}|{track_title}|{expected_artist}");
                        if let Ok(mut g) = PENDING_BANNER_ART.lock() {
                            *g = Some((key, thumb));
                        }
                        unsafe {
                            let target = HWND(notify_hwnd_val as *mut _);
                            if windows::Win32::UI::WindowsAndMessaging::IsWindow(target).as_bool() {
                                let _ = PostMessageW(
                                    target,
                                    WM_APP_BANNER_ART_READY,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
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

/// Enables or disables the live audio visualizer inside the track-change Media Banner.
/// When disabled, the banner uses zero periodic timer ticks after its open spring settles
/// and releases `VIZ_CLIENT_BANNER` immediately.
pub fn set_media_banner_visualizer_enabled(enabled: bool) {
    let prev = BANNER_VIZ_ENABLED.swap(enabled, std::sync::atomic::Ordering::AcqRel);
    if !enabled {
        glass_win_shell::audio_viz_set_client(glass_win_shell::VIZ_CLIENT_BANNER, false);
    }
    if prev != enabled {
        BANNER.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(b) = guard.as_mut() {
                    if b.visible {
                        b.sync_timer();
                        b.render();
                    }
                }
            }
        });
    }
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

/// Returns `true` ONLY while the media banner has an active transition or live visualizer.
pub fn is_media_banner_animating_global() -> bool {
    BANNER.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|b| b.visible && b.frame_clock.is_armed()))
            .unwrap_or(false)
    })
}

/// Steps the media banner by one display-synced frame, disarming cleanly once settled.
pub fn step_media_banner_frame_global() -> bool {
    BANNER.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(b) = guard.as_mut() else {
            return false;
        };
        b.step_frame()
    })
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
        // Animations run on the display-synced FrameClock; timer is strictly a one-shot dismiss deadline.
        assert_eq!(
            compute_banner_timer_ms(true, false, false, false, true, false, 2000),
            Some(2000)
        );
        assert_eq!(
            compute_banner_timer_ms(true, true, true, false, true, false, 2000),
            None
        );
        assert_eq!(
            compute_banner_timer_ms(true, false, true, true, true, false, 2000),
            Some(2000)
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

    #[test]
    fn media_banner_suppressed_when_island_actively_shows_media_or_fullscreen() {
        assert!(should_suppress_media_banner(true, true, false));
        assert!(should_suppress_media_banner(false, false, true));
        assert!(should_suppress_media_banner(true, true, true));
        assert!(!should_suppress_media_banner(true, false, false));
        assert!(!should_suppress_media_banner(false, true, false));
        assert!(!should_suppress_media_banner(false, false, false));
    }

    #[test]
    fn media_banner_maintains_wcag_contrast_over_vibrant_pink_and_dark_chrome() {
        let composite = |fg: D2D1_COLOR_F, bg: D2D1_COLOR_F| D2D1_COLOR_F {
            r: fg.r * fg.a + bg.r * (1.0 - fg.a),
            g: fg.g * fg.a + bg.g * (1.0 - fg.a),
            b: fg.b * fg.a + bg.b * (1.0 - fg.a),
            a: 1.0,
        };
        let backgrounds = [
            D2D1_COLOR_F {
                r: 0xF4 as f32 / 255.0,
                g: 0xA7 as f32 / 255.0,
                b: 0xC3 as f32 / 255.0,
                a: 1.0,
            },
            D2D1_COLOR_F {
                r: 0xF8 as f32 / 255.0,
                g: 0x78 as f32 / 255.0,
                b: 0xA8 as f32 / 255.0,
                a: 1.0,
            },
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
            D2D1_COLOR_F {
                r: 0.04,
                g: 0.043,
                b: 0.055,
                a: 1.0,
            },
        ];
        for dark in [true, false] {
            let mut theme = ThemeConfig {
                dark_mode: dark,
                glass_opacity: 0.15, // Clear preset worst case
                ..ThemeConfig::default()
            };
            theme.glass_preset = glass_core::GlassPreset::Clear;
            for back in backgrounds {
                let luma = glass_core::wcag_relative_luminance([back.r, back.g, back.b, 1.0]);
                // As the banner does before showing: appearance follows the backdrop.
                let tokens = DesignTokens::over_backdrop(
                    &theme,
                    Some(glass_core::BackdropLuma {
                        dark: luma,
                        bright: luma,
                    }),
                );
                let (bg, fg, _sub) = media_banner_surface_and_ink(&tokens);
                let comp = composite(bg, back);
                let cr = contrast_ratio(fg, comp);
                assert!(
                    cr >= 4.5,
                    "dark={dark} contrast {cr:.2} < 4.5 over ({:.2},{:.2},{:.2})",
                    back.r,
                    back.g,
                    back.b
                );
            }
        }
    }

    #[test]
    fn media_banner_geometry_keeps_artwork_concentric_and_progress_clear_of_corners() {
        for scale in [0.55_f32, 0.80, 1.00, 1.15] {
            let g = compute_media_banner_geometry(BANNER_W_DIP, BANNER_H_DIP, scale);
            let expected_inner = concentric_radius(g.outer_radius, g.art_inset).min(12.0);
            assert!(
                (g.art_radius - expected_inner).abs() < 0.01,
                "scale={scale}: art_radius={} must match concentric {}",
                g.art_radius,
                expected_inner
            );
            // Right edge of progress bar must finish before the bottom-right corner curve begins.
            assert!(
                g.progress_right <= BANNER_W_DIP - g.outer_radius,
                "scale={scale}: progress_right={} collides with corner arc starting at {}",
                g.progress_right,
                BANNER_W_DIP - g.outer_radius
            );
            assert!(g.progress_bottom <= BANNER_H_DIP - 4.5);
        }
    }
}
