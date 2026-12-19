use glass_core::{DockConfig, ThemeConfig};
use glass_gfx::{
    apply_backdrop_ex, apply_rounded_window_region, clamp_popup_rect_in_work_area,
    color_with_alpha, compute_backdrop_inset_for_os, dpi_from_wm_dpichanged, draw_specular_rim,
    is_windows_11_or_newer, monitor_from_point, BackdropStyle, DesignTokens, FontWeight,
    GfxSurface, PopupAlignX, PopupAlignY, TextAlign,
};
use glass_win_shell::{
    activate_or_toggle_window, close_window, media_next, media_play_pause, media_prev, WindowInfo,
};
use std::cell::RefCell;
use std::path::Path;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, KillTimer, LoadCursorW,
    RegisterClassExW, SetCursor, SetTimer, SetWindowPos, ShowWindow, HMENU, HTCLIENT, HWND_TOPMOST,
    IDC_ARROW, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_CAPTURECHANGED, WM_DPICHANGED,
    WM_LBUTTONDOWN, WM_NCHITTEST, WM_SETCURSOR, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const TIMER_LEAVE_CHECK: usize = 77;

/// Smart media detector: returns `true` ONLY for dedicated media players or browser windows
/// whose title clearly belongs to a media streaming / playback site (YouTube, Twitch, Spotify, etc.).
pub fn is_media_window(exe_path: &str, title: &str) -> bool {
    let stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    const DEDICATED_PLAYERS: &[&str] = &[
        "spotify",
        "vlc",
        "mpc-hc64",
        "mpc-hc",
        "mpc-be64",
        "mpc-be",
        "potplayermini64",
        "potplayermini",
        "foobar2000",
        "musicbee",
        "aimp",
        "itunes",
        "applemusic",
        "yandexmusic",
        "qqmusic",
        "cloudmusic",
        "wmplayer",
        "mpv",
        "winamp",
        "cider",
        "tidal",
    ];
    if DEDICATED_PLAYERS.iter().any(|&p| stem == p) {
        return true;
    }

    const BROWSERS: &[&str] = &[
        "chrome",
        "msedge",
        "firefox",
        "brave",
        "opera",
        "vivaldi",
        "zen",
        "arc",
        "waterfox",
        "librewolf",
        "thorium",
        "yandex",
    ];
    if BROWSERS.iter().any(|&b| stem == b) {
        let tl = title.to_lowercase();
        const MEDIA_KEYWORDS: &[&str] = &[
            "youtube",
            "twitch",
            "spotify",
            "soundcloud",
            "netflix",
            "vimeo",
            "kick",
            "deezer",
            "apple music",
            "yandex music",
            "яндекс музыка",
            "plex",
            "jellyfin",
            "crunchyroll",
            "rutube",
            "vk video",
            "вк видео",
            "кинопоиск",
            "▶",
            "♫",
            "♪",
        ];
        return MEDIA_KEYWORDS.iter().any(|kw| tl.contains(kw));
    }

    false
}

#[derive(Debug, Clone, Copy)]
pub struct StripLayout {
    pub visible_count: usize,
    pub card_w: f32,
    pub card_h: f32,
    pub gap: f32,
    pub pad_x: f32,
    pub pad_y: f32,
    pub nav_w: f32,
    pub has_scroll: bool,
    pub total_w: f32,
    pub total_h: f32,
}

/// Computes an adaptive, never-overflowing strip layout that scales gracefully for 1..20+ windows.
pub fn compute_strip_layout(
    window_count: usize,
    screen_w_dip: f32,
    base_card_w: f32,
    compact: bool,
    max_visible: usize,
) -> StripLayout {
    let count = window_count.max(1);
    let max_vis = if compact {
        (max_visible + 2).clamp(3, 10)
    } else {
        max_visible.clamp(2, 8)
    };
    let visible_count = count.min(max_vis);
    let has_scroll = count > visible_count;

    let gap = if compact { 7.0 } else { 9.0 };
    let pad_x = if compact { 6.0 } else { 7.0 };
    let pad_y = if compact { 6.0 } else { 7.0 };
    let nav_w = if has_scroll { 26.0 } else { 0.0 };
    let hdr_h = if compact { 23.0 } else { 27.0 };

    let desired_card_w = if compact {
        (base_card_w * 0.76).clamp(124.0, 220.0)
    } else {
        base_card_w.clamp(140.0, 320.0)
    };

    let max_strip_w = (screen_w_dip * 0.90).max(260.0);
    let overhead = pad_x * 2.0 + nav_w * 2.0 + gap * (visible_count.saturating_sub(1) as f32);
    let max_card_for_screen = ((max_strip_w - overhead) / visible_count as f32).max(118.0);

    let card_w = desired_card_w.min(max_card_for_screen);
    let aspect = if compact { 16.0 / 9.8 } else { 16.0 / 9.4 };
    let card_h = (card_w / aspect + hdr_h).clamp(96.0, 236.0);

    let total_w = overhead + card_w * visible_count as f32;
    let footer_badge_h = if has_scroll { 18.0 } else { 0.0 };
    let total_h = pad_y * 2.0 + card_h + footer_badge_h;

    StripLayout {
        visible_count,
        card_w,
        card_h,
        gap,
        pad_x,
        pad_y,
        nav_w,
        has_scroll,
        total_w,
        total_h,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    None,
    Card(usize),
    CloseBtn(usize),
    MediaPrev(usize),
    MediaPlay(usize),
    MediaNext(usize),
    ScrollLeft,
    ScrollRight,
}

struct CachedPreviewFonts {
    gfx_gen: u64,
    scale_q: u16,
    compact: bool,
    title_font: IDWriteTextFormat,
    nav_font: IDWriteTextFormat,
    badge_font: IDWriteTextFormat,
}

struct PreviewStripState {
    thumb_hwnd: HWND,
    overlay_hwnd: HWND,
    surface: Option<GfxSurface>,
    cached_fonts: RefCell<Option<CachedPreviewFonts>>,
    dpi: f32,
    theme: ThemeConfig,
    effective_blur: bool,
    media_controls_enabled: bool,
    card_size_cfg: f32,
    compact_mode: bool,
    max_visible_cfg: usize,
    hide_delay_ms: u32,
    windows: Vec<WindowInfo>,
    thumbs: Vec<isize>,
    thumb_rects_dip: Vec<Option<D2D_RECT_F>>,
    scroll_offset: usize,
    layout: StripLayout,
    win_rect_px: (i32, i32, i32, i32),
    anchor_x_px: i32,
    anchor_bottom_px: i32,
    hover: HoverTarget,
    pressed: HoverTarget,
    tracking_mouse: bool,
    visible: bool,
    group_key: String,
}

thread_local! {
    static STRIP: RefCell<Option<PreviewStripState>> = const { RefCell::new(None) };
    static STRIP_REG: RefCell<bool> = const { RefCell::new(false) };
}

fn dip_to_px(dip: f32, dpi: f32) -> i32 {
    (dip * dpi / 96.0).round() as i32
}

fn px_to_dip(px: i32, dpi: f32) -> f32 {
    px as f32 * 96.0 / dpi
}

fn rect_contains(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

impl PreviewStripState {
    fn header_height(&self) -> f32 {
        if self.compact_mode {
            23.0
        } else {
            27.0
        }
    }

    fn card_rect(&self, slot: usize) -> D2D_RECT_F {
        let l = self.layout;
        let left = l.pad_x + l.nav_w + slot as f32 * (l.card_w + l.gap);
        D2D_RECT_F {
            left,
            top: l.pad_y,
            right: left + l.card_w,
            bottom: l.pad_y + l.card_h,
        }
    }

    fn close_btn_rect(&self, slot: usize) -> D2D_RECT_F {
        let c = self.card_rect(slot);
        let hdr_h = self.header_height();
        let sz = 18.0;
        let top = c.top + (hdr_h - sz) * 0.5;
        D2D_RECT_F {
            left: c.right - sz - 6.0,
            top,
            right: c.right - 6.0,
            bottom: top + sz,
        }
    }

    fn media_pill_rects(&self, slot: usize) -> (D2D_RECT_F, D2D_RECT_F, D2D_RECT_F, D2D_RECT_F) {
        let c = self.card_rect(slot);
        let pill_w = (c.right - c.left - 34.0).clamp(84.0, 114.0);
        let pill_h = 30.0;
        let cx = (c.left + c.right) * 0.5;
        let bottom = c.bottom - 10.0;
        let pill = D2D_RECT_F {
            left: cx - pill_w * 0.5,
            top: bottom - pill_h,
            right: cx + pill_w * 0.5,
            bottom,
        };
        let third = pill_w / 3.0;
        let prev = D2D_RECT_F {
            left: pill.left,
            top: pill.top,
            right: pill.left + third,
            bottom: pill.bottom,
        };
        let play = D2D_RECT_F {
            left: pill.left + third,
            top: pill.top,
            right: pill.left + third * 2.0,
            bottom: pill.bottom,
        };
        let next = D2D_RECT_F {
            left: pill.left + third * 2.0,
            top: pill.top,
            right: pill.right,
            bottom: pill.bottom,
        };
        (pill, prev, play, next)
    }

    fn scroll_left_rect(&self) -> D2D_RECT_F {
        let l = self.layout;
        D2D_RECT_F {
            left: l.pad_x * 0.5,
            top: l.pad_y,
            right: l.pad_x + l.nav_w - 4.0,
            bottom: l.pad_y + l.card_h,
        }
    }

    fn scroll_right_rect(&self) -> D2D_RECT_F {
        let l = self.layout;
        D2D_RECT_F {
            left: l.total_w - l.pad_x - l.nav_w + 4.0,
            top: l.pad_y,
            right: l.total_w - l.pad_x * 0.5,
            bottom: l.pad_y + l.card_h,
        }
    }

    fn visible_slice(&self) -> &[WindowInfo] {
        let end = (self.scroll_offset + self.layout.visible_count).min(self.windows.len());
        let start = self.scroll_offset.min(end);
        &self.windows[start..end]
    }

    fn card_radius(&self) -> f32 {
        let s = self.theme.effective_radius_scale();
        let base = if self.compact_mode { 10.0 } else { 11.0 };
        (base * s).clamp(4.0, 18.0)
    }

    fn tray_radius(&self) -> f32 {
        let s = self.theme.effective_radius_scale();
        (self.card_radius() + self.layout.pad_x).max(16.0 * s)
    }

    fn unregister_all_thumbs(&mut self) {
        self.thumb_rects_dip.clear();
        unsafe {
            for h in self.thumbs.drain(..) {
                if h != 0 {
                    let _ = DwmUnregisterThumbnail(h);
                }
            }
        }
    }

    fn rebuild_geometry_and_thumbs(&mut self) {
        self.unregister_all_thumbs();

        if self.windows.is_empty() {
            self.hide();
            return;
        }

        // Resolve live monitor & DPI from anchor point (supports multi-monitor & negative coords)
        let mon = monitor_from_point(POINT {
            x: self.anchor_x_px,
            y: self.anchor_bottom_px,
        });
        self.dpi = mon.dpi;
        let screen_w_dip = px_to_dip(mon.work_width(), self.dpi);

        self.layout = compute_strip_layout(
            self.windows.len(),
            screen_w_dip,
            self.card_size_cfg,
            self.compact_mode,
            self.max_visible_cfg,
        );

        let max_offset = self.windows.len().saturating_sub(self.layout.visible_count);
        self.scroll_offset = self.scroll_offset.min(max_offset);

        let raw_w_px = dip_to_px(self.layout.total_w, self.dpi).max(120);
        let raw_h_px = dip_to_px(self.layout.total_h, self.dpi).max(80);
        let margin_px = dip_to_px(10.0, self.dpi);
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            self.anchor_x_px,
            self.anchor_bottom_px,
            raw_w_px,
            raw_h_px,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::AboveAnchor,
        );
        self.win_rect_px = (x_px, y_px, w_px, h_px);

        // Ensure surface exists and resize before showing/resizing HWNDs so old pixels never flash
        if self.surface.is_none() {
            let Ok(surface) =
                GfxSurface::new(self.overlay_hwnd, w_px as u32, h_px as u32, self.dpi)
            else {
                self.hide();
                return;
            };
            self.surface = Some(surface);
        }
        if let Some(ref mut surface) = self.surface {
            let _ = surface.resize(w_px as u32, h_px as u32, self.dpi);
        }
        self.visible = true;

        let tray_rad = self.tray_radius();
        let rad_px = dip_to_px(tray_rad, self.dpi);
        let is_win11 = is_windows_11_or_newer();
        let (raw_inset_x, raw_inset_y, needs_win10_rgn) =
            compute_backdrop_inset_for_os(rad_px, self.dpi, is_win11);
        let max_inset_x = dip_to_px(self.layout.pad_x - 1.0, self.dpi).max(0);
        let max_inset_y = dip_to_px(self.layout.pad_y - 1.0, self.dpi).max(0);
        let bd_inset_x = raw_inset_x.min(max_inset_x);
        let bd_inset_y = raw_inset_y.min(max_inset_y);
        let thumb_x_px = x_px + bd_inset_x;
        let thumb_y_px = y_px + bd_inset_y;
        let thumb_w_px = (w_px - bd_inset_x * 2).max(16);
        let thumb_h_px = (h_px - bd_inset_y * 2).max(16);

        apply_backdrop_ex(
            self.thumb_hwnd,
            if self.effective_blur {
                BackdropStyle::BlurBehind
            } else {
                BackdropStyle::None
            },
            self.theme.dark_mode,
            true,
        );

        unsafe {
            // Place DirectComposition overlay directly on top of the frosted DWM Thumbnail host window
            let _ = SetWindowPos(
                self.overlay_hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = SetWindowPos(
                self.thumb_hwnd,
                self.overlay_hwnd,
                thumb_x_px,
                thumb_y_px,
                thumb_w_px,
                thumb_h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        if needs_win10_rgn {
            apply_rounded_window_region(self.thumb_hwnd, thumb_w_px, thumb_h_px, rad_px);
        }

        // Register one live hardware DWM Thumbnail per visible card, fitted cleanly below the frosted header bar.
        // Record each fitted rect in overlay DIP coordinates BEFORE painting overlay so rounded masks align 1:1.
        let hdr_h = self.header_height();
        let slice_len = self.visible_slice().len();
        self.thumb_rects_dip.reserve(slice_len);
        for slot in 0..slice_len {
            let win = &self.windows[self.scroll_offset + slot];
            let win_hwnd = win.hwnd;
            let opacity = if win.is_minimized { 215 } else { 255 };
            let cr = self.card_rect(slot);
            let box_l = dip_to_px(cr.left + 1.0, self.dpi);
            let box_t = dip_to_px(cr.top + hdr_h, self.dpi);
            let box_r = dip_to_px(cr.right - 1.0, self.dpi);
            let box_b = dip_to_px(cr.bottom - 1.0, self.dpi);
            unsafe {
                if let Ok(thumb) = DwmRegisterThumbnail(self.thumb_hwnd, HWND(win_hwnd as *mut _)) {
                    let dst_overlay = Self::fit_thumb_rect(thumb, box_l, box_t, box_r, box_b);
                    let dst_thumb = RECT {
                        left: (dst_overlay.left - bd_inset_x).max(0),
                        top: (dst_overlay.top - bd_inset_y).max(0),
                        right: (dst_overlay.right - bd_inset_x).max(1),
                        bottom: (dst_overlay.bottom - bd_inset_y).max(1),
                    };
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                        rcDestination: dst_thumb,
                        opacity,
                        fVisible: true.into(),
                        ..Default::default()
                    };
                    let _ = DwmUpdateThumbnailProperties(thumb, &props);
                    self.thumbs.push(thumb);
                    self.thumb_rects_dip.push(Some(D2D_RECT_F {
                        left: px_to_dip(dst_overlay.left, self.dpi),
                        top: px_to_dip(dst_overlay.top, self.dpi),
                        right: px_to_dip(dst_overlay.right, self.dpi),
                        bottom: px_to_dip(dst_overlay.bottom, self.dpi),
                    }));
                } else {
                    self.thumbs.push(0);
                    self.thumb_rects_dip.push(None);
                }
            }
        }
        self.render_overlay();
    }

    unsafe fn fit_thumb_rect(thumb: isize, box_l: i32, box_t: i32, box_r: i32, box_b: i32) -> RECT {
        let box_w = (box_r - box_l).max(1);
        let box_h = (box_b - box_t).max(1);
        if let Ok(SIZE { cx, cy }) = DwmQueryThumbnailSourceSize(thumb) {
            if cx > 0 && cy > 0 {
                let scale = (box_w as f32 / cx as f32).min(box_h as f32 / cy as f32);
                let fit_w = ((cx as f32 * scale).round() as i32).clamp(1, box_w);
                let fit_h = ((cy as f32 * scale).round() as i32).clamp(1, box_h);
                let l = box_l + (box_w - fit_w) / 2;
                let t = box_t + (box_h - fit_h) / 2;
                return RECT {
                    left: l,
                    top: t,
                    right: l + fit_w,
                    bottom: t + fit_h,
                };
            }
        }
        RECT {
            left: box_l,
            top: box_t,
            right: box_r,
            bottom: box_b,
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> HoverTarget {
        if self.layout.has_scroll {
            if self.scroll_offset > 0 && rect_contains(self.scroll_left_rect(), x, y) {
                return HoverTarget::ScrollLeft;
            }
            if self.scroll_offset + self.layout.visible_count < self.windows.len()
                && rect_contains(self.scroll_right_rect(), x, y)
            {
                return HoverTarget::ScrollRight;
            }
        }

        let slice = self.visible_slice();
        for (slot, win) in slice.iter().enumerate() {
            let cr = self.card_rect(slot);
            if rect_contains(cr, x, y) {
                if rect_contains(self.close_btn_rect(slot), x, y) {
                    return HoverTarget::CloseBtn(slot);
                }
                if self.media_controls_enabled && is_media_window(&win.exe_path, &win.title) {
                    let (pill, prev, play, next) = self.media_pill_rects(slot);
                    if rect_contains(pill, x, y) {
                        if rect_contains(prev, x, y) {
                            return HoverTarget::MediaPrev(slot);
                        }
                        if rect_contains(play, x, y) {
                            return HoverTarget::MediaPlay(slot);
                        }
                        if rect_contains(next, x, y) {
                            return HoverTarget::MediaNext(slot);
                        }
                    }
                }
                return HoverTarget::Card(slot);
            }
        }

        HoverTarget::None
    }

    fn render_overlay(&self) {
        if !self.visible {
            return;
        }
        let Some(ref surface) = self.surface else {
            return;
        };
        let ctx = &surface.d2d_ctx;
        let tokens = DesignTokens::from_theme_with_system(
            &self.theme,
            &glass_core::AnimationConfig::default(),
            self.theme.dark_mode,
            false,
            !self.effective_blur,
        );
        let frame = surface.begin_frame_guard();

        let tray_rad = self.tray_radius();
        let card_rad = self.card_radius();

        unsafe {
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let tray_rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: self.layout.total_w,
                bottom: self.layout.total_h,
            };
            let tray_top_c = color_with_alpha(
                tokens.surface_elevated,
                if self.effective_blur {
                    if tokens.dark {
                        0.48
                    } else {
                        0.58
                    }
                } else if tokens.dark {
                    0.90
                } else {
                    0.94
                },
            );
            let tray_bot_c = color_with_alpha(
                tokens.surface_glass,
                if self.effective_blur {
                    if tokens.dark {
                        0.40
                    } else {
                        0.50
                    }
                } else if tokens.dark {
                    0.86
                } else {
                    0.90
                },
            );
            let tray_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: self.layout.total_w - 0.5,
                    bottom: self.layout.total_h - 0.5,
                },
                radiusX: tray_rad,
                radiusY: tray_rad,
            };
            if let Ok(tray_gb) = surface.get_or_create_vertical_gradient(
                tray_top_c,
                tray_bot_c,
                0.0,
                self.layout.total_h,
            ) {
                ctx.FillRoundedRectangle(&tray_rr, &tray_gb);
            } else if let Ok(tb) = surface.get_or_create_brush(tray_bot_c) {
                ctx.FillRoundedRectangle(&tray_rr, &tb);
            }

            let Ok(rim_idle) = surface.get_or_create_brush(tokens.border) else {
                return;
            };
            let Ok(rim_active) = surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.94))
            else {
                return;
            };
            let Ok(rim_hover) = surface.get_or_create_brush(color_with_alpha(tokens.text, 0.46))
            else {
                return;
            };
            let Ok(sep_b) = surface.get_or_create_brush(tokens.separator) else {
                return;
            };
            let Ok(shadow_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: if tokens.dark { 0.24 } else { 0.10 },
            }) else {
                return;
            };
            let Ok(well_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: if tokens.dark { 0.05 } else { 0.90 },
                g: if tokens.dark { 0.06 } else { 0.92 },
                b: if tokens.dark { 0.09 } else { 0.95 },
                a: if tokens.dark { 0.72 } else { 0.68 },
            }) else {
                return;
            };
            // Opaque spandrel mask matching the frosted card bezel so square 90-degree
            // DWM thumbnail corners never poke past the rounded preview outline.
            let Ok(corner_mask_b) =
                surface.get_or_create_brush(color_with_alpha(tokens.surface_glass, 0.985))
            else {
                return;
            };
            let Ok(clear_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }) else {
                return;
            };
            let Ok(text_b) = surface.get_or_create_brush(tokens.text) else {
                return;
            };
            let Ok(text_sec_b) = surface.get_or_create_brush(tokens.text_secondary) else {
                return;
            };
            let Ok(muted_b) = surface.get_or_create_brush(tokens.muted) else {
                return;
            };
            let Ok(accent_b) = surface.get_or_create_brush(tokens.accent) else {
                return;
            };
            let Ok(accent_halo_b) =
                surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.24))
            else {
                return;
            };
            let Ok(white_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.98,
                g: 0.98,
                b: 1.0,
                a: 0.98,
            }) else {
                return;
            };
            let Ok(close_bg) = surface.get_or_create_brush(tokens.pill_glass_bg) else {
                return;
            };
            let Ok(close_red) = surface.get_or_create_brush(tokens.danger) else {
                return;
            };
            let Ok(pill_bg) =
                surface.get_or_create_brush(color_with_alpha(tokens.popover_bg, 0.86))
            else {
                return;
            };
            let Ok(pill_hi) = surface.get_or_create_brush(tokens.surface_hover) else {
                return;
            };
            let Ok(pill_press) = surface.get_or_create_brush(tokens.control_pressed) else {
                return;
            };
            let Ok(nav_bg) = surface.get_or_create_brush(tokens.pill_glass_bg) else {
                return;
            };

            let scale = tokens.text_scale.clamp(0.85, 1.25);
            let scale_q = (scale * 100.0).round() as u16;
            let gfx_gen = surface.generation();
            let (title_font, nav_font, badge_font) = {
                let Ok(mut slot) = self.cached_fonts.try_borrow_mut() else {
                    return;
                };
                let need = slot
                    .as_ref()
                    .map(|f| {
                        f.gfx_gen != gfx_gen
                            || f.scale_q != scale_q
                            || f.compact != self.compact_mode
                    })
                    .unwrap_or(true);
                if need {
                    let title_size = (if self.compact_mode { 11.0 } else { 11.8 }) * scale;
                    let (Ok(tf), Ok(nf), Ok(bf)) = (
                        surface.create_font_ex(
                            title_size,
                            FontWeight::Medium,
                            TextAlign::Leading,
                            false,
                        ),
                        surface.create_font_ex(
                            13.5 * scale,
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            false,
                        ),
                        surface.create_font_ex(
                            10.8 * scale,
                            FontWeight::Medium,
                            TextAlign::Center,
                            false,
                        ),
                    ) else {
                        return;
                    };
                    *slot = Some(CachedPreviewFonts {
                        gfx_gen,
                        scale_q,
                        compact: self.compact_mode,
                        title_font: tf,
                        nav_font: nf,
                        badge_font: bf,
                    });
                }
                let Some(ref cf) = *slot else {
                    return;
                };
                (
                    cf.title_font.clone(),
                    cf.nav_font.clone(),
                    cf.badge_font.clone(),
                )
            };

            let hdr_h = self.header_height();
            let hdr_top_c =
                color_with_alpha(tokens.card_top, if tokens.dark { 0.90 } else { 0.94 });
            let hdr_bot_c = color_with_alpha(
                tokens.surface_elevated,
                if tokens.dark { 0.86 } else { 0.90 },
            );

            let slice = self.visible_slice();
            for (slot, win) in slice.iter().enumerate() {
                let cr = self.card_rect(slot);
                let is_card_hovered = matches!(
                    self.hover,
                    HoverTarget::Card(s)
                        | HoverTarget::CloseBtn(s)
                        | HoverTarget::MediaPrev(s)
                        | HoverTarget::MediaPlay(s)
                        | HoverTarget::MediaNext(s)
                        if s == slot
                );
                let is_card_pressed = self.pressed == HoverTarget::Card(slot)
                    && self.hover == HoverTarget::Card(slot);
                let rr = D2D1_ROUNDED_RECT {
                    rect: cr,
                    radiusX: card_rad,
                    radiusY: card_rad,
                };
                let inner_vp_rad = (card_rad - 1.0).clamp(2.0, card_rad);

                // Soft card elevation shadow
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cr.left + 0.5,
                            top: cr.top + 1.8,
                            right: cr.right - 0.5,
                            bottom: cr.bottom + 2.2,
                        },
                        radiusX: card_rad,
                        radiusY: card_rad,
                    },
                    &shadow_b,
                );

                // Subtle viewport well behind letterboxed thumbnails
                ctx.FillRoundedRectangle(&rr, &well_b);

                // Mask sharp 90-degree corners of the live DWM thumbnail behind overlay_hwnd,
                // then punch a crisp transparent rounded cutout so the thumbnail shows with zero veil
                // and exact concentric rounded corners matching the card outline.
                if let Some(Some(td)) = self.thumb_rects_dip.get(slot).copied() {
                    let vp_clip = D2D_RECT_F {
                        left: cr.left + 0.8,
                        top: cr.top + hdr_h,
                        right: cr.right - 0.8,
                        bottom: cr.bottom - 0.8,
                    };
                    ctx.PushAxisAlignedClip(&vp_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    // Cover the thumbnail bounding box with opaque bezel color to hide square corners
                    ctx.FillRectangle(&td, &corner_mask_b);

                    let tw = (td.right - td.left).max(1.0);
                    let th = (td.bottom - td.top).max(1.0);
                    let t_rad = inner_vp_rad.min(tw * 0.25).min(th * 0.25);
                    let flush_top = td.top <= cr.top + hdr_h + 1.5;
                    let cutout_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: td.left.max(vp_clip.left),
                            top: if flush_top {
                                vp_clip.top - t_rad
                            } else {
                                td.top.max(vp_clip.top)
                            },
                            right: td.right.min(vp_clip.right),
                            bottom: td.bottom.min(vp_clip.bottom),
                        },
                        radiusX: t_rad,
                        radiusY: t_rad,
                    };
                    ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                    ctx.FillRoundedRectangle(&cutout_rr, &clear_b);
                    ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
                    ctx.PopAxisAlignedClip();
                }

                // Clean frosted liquid-glass header bar clipped to the top rounded corners of the card
                ctx.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: cr.left,
                        top: cr.top,
                        right: cr.right,
                        bottom: cr.top + hdr_h,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
                if let Ok(hdr_gb) = surface.get_or_create_vertical_gradient(
                    hdr_top_c,
                    hdr_bot_c,
                    cr.top,
                    cr.top + hdr_h,
                ) {
                    ctx.FillRoundedRectangle(&rr, &hdr_gb);
                } else {
                    ctx.FillRoundedRectangle(&rr, &nav_bg);
                }
                if is_card_pressed {
                    ctx.FillRoundedRectangle(&rr, &pill_press);
                }
                ctx.PopAxisAlignedClip();
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: cr.left + 1.0,
                        y: cr.top + hdr_h,
                    },
                    D2D_POINT_2F {
                        x: cr.right - 1.0,
                        y: cr.top + hdr_h,
                    },
                    &sep_b,
                    1.0,
                    None,
                );

                // Active / background status dot + crisp single-line window title in header
                let hdr_cy = cr.top + hdr_h * 0.5;
                let dot_x = cr.left + 11.0;
                if win.is_active {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: dot_x,
                                y: hdr_cy,
                            },
                            radiusX: 4.4,
                            radiusY: 4.4,
                        },
                        &accent_halo_b,
                    );
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: dot_x,
                                y: hdr_cy,
                            },
                            radiusX: 2.6,
                            radiusY: 2.6,
                        },
                        &accent_b,
                    );
                } else {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: dot_x,
                                y: hdr_cy,
                            },
                            radiusX: 2.2,
                            radiusY: 2.2,
                        },
                        &muted_b,
                    );
                }

                let title_right = if is_card_hovered {
                    cr.right - 28.0
                } else {
                    cr.right - 9.0
                };
                let title_rect = D2D_RECT_F {
                    left: cr.left + 20.0,
                    top: cr.top,
                    right: title_right.max(cr.left + 24.0),
                    bottom: cr.top + hdr_h,
                };
                let short: String = if win.title.chars().count() > 44 {
                    let mut s: String = win.title.chars().take(43).collect();
                    s.push('…');
                    s
                } else {
                    win.title.clone()
                };
                let tw: Vec<u16> = short.encode_utf16().collect();
                ctx.DrawText(
                    &tw,
                    &title_font,
                    &title_rect,
                    if win.is_active || is_card_hovered {
                        &text_b
                    } else {
                        &text_sec_b
                    },
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );

                // Close (×) button integrated cleanly on the right side of the glass header
                if is_card_hovered {
                    let cb = self.close_btn_rect(slot);
                    let cx = (cb.left + cb.right) * 0.5;
                    let cy = (cb.top + cb.bottom) * 0.5;
                    let is_close_hi = matches!(self.hover, HoverTarget::CloseBtn(s) if s == slot);
                    let is_close_press = self.pressed == HoverTarget::CloseBtn(slot) && is_close_hi;
                    let rad_c = if is_close_press { 8.2 } else { 9.0 };
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: rad_c,
                            radiusY: rad_c,
                        },
                        if is_close_hi { &close_red } else { &close_bg },
                    );
                    if !is_close_hi {
                        ctx.DrawEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: rad_c,
                                radiusY: rad_c,
                            },
                            &rim_idle,
                            0.8,
                            None,
                        );
                    }
                    let x_brush = if is_close_hi { &white_b } else { &text_b };
                    let d = 3.1;
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx - d,
                            y: cy - d,
                        },
                        D2D_POINT_2F {
                            x: cx + d,
                            y: cy + d,
                        },
                        x_brush,
                        1.4,
                        None,
                    );
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx + d,
                            y: cy - d,
                        },
                        D2D_POINT_2F {
                            x: cx - d,
                            y: cy + d,
                        },
                        x_brush,
                        1.4,
                        None,
                    );
                }

                // 1.0 DIP vertical-gradient specular rim + active/hover ring hugging the exact card shape
                let border_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cr.left + 0.65,
                        top: cr.top + 0.65,
                        right: cr.right - 0.65,
                        bottom: cr.bottom - 0.65,
                    },
                    radiusX: (card_rad - 0.4).max(4.0),
                    radiusY: (card_rad - 0.4).max(4.0),
                };
                draw_specular_rim(surface, cr, card_rad, &tokens, 1.0);
                if win.is_active {
                    ctx.DrawRoundedRectangle(&border_rr, &rim_active, 1.4, None);
                } else if is_card_hovered {
                    ctx.DrawRoundedRectangle(&border_rr, &rim_hover, 1.15, None);
                }

                let show_media =
                    self.media_controls_enabled && is_media_window(&win.exe_path, &win.title);
                if show_media {
                    // Floating frosted glass media playback pill (<<  ▶  >>) over bottom of viewport
                    let (pill, prev_r, play_r, next_r) = self.media_pill_rects(slot);
                    let pill_rad = (pill.bottom - pill.top) * 0.5;
                    let prr = D2D1_ROUNDED_RECT {
                        rect: pill,
                        radiusX: pill_rad,
                        radiusY: pill_rad,
                    };
                    ctx.FillRoundedRectangle(&prr, &pill_bg);
                    draw_specular_rim(surface, pill, pill_rad, &tokens, 0.95);

                    let (hi_rect, hi_pressed) = match self.hover {
                        HoverTarget::MediaPrev(s) if s == slot => {
                            (Some(prev_r), self.pressed == HoverTarget::MediaPrev(slot))
                        }
                        HoverTarget::MediaPlay(s) if s == slot => {
                            (Some(play_r), self.pressed == HoverTarget::MediaPlay(slot))
                        }
                        HoverTarget::MediaNext(s) if s == slot => {
                            (Some(next_r), self.pressed == HoverTarget::MediaNext(slot))
                        }
                        _ => (None, false),
                    };
                    if let Some(hr) = hi_rect {
                        let in_pad = if hi_pressed { 3.0 } else { 2.0 };
                        let hi_rad = tokens.radii.inner(tokens.radii.card, in_pad);
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: hr.left + in_pad,
                                    top: hr.top + in_pad,
                                    right: hr.right - in_pad,
                                    bottom: hr.bottom - in_pad,
                                },
                                radiusX: hi_rad,
                                radiusY: hi_rad,
                            },
                            if hi_pressed { &pill_press } else { &pill_hi },
                        );
                    }

                    // Cached unit-triangle geometry (zero per-frame CreatePathGeometry allocations)
                    const KEY_PREVIEW_TRI: u64 = 0xD0C4_7201;
                    if let Ok(tri_geom) =
                        surface.get_or_create_path_geometry(KEY_PREVIEW_TRI, |s| {
                            s.BeginFigure(
                                D2D_POINT_2F { x: -0.45, y: -0.55 },
                                D2D1_FIGURE_BEGIN_FILLED,
                            );
                            s.AddLine(D2D_POINT_2F { x: 0.55, y: 0.0 });
                            s.AddLine(D2D_POINT_2F { x: -0.45, y: 0.55 });
                            s.EndFigure(D2D1_FIGURE_END_CLOSED);
                            Ok(())
                        })
                    {
                        let glyph_b = if tokens.dark { &white_b } else { &text_b };
                        let draw_tri = |cx: f32, cy: f32, size: f32, right_dir: bool| {
                            let sx = if right_dir { size } else { -size };
                            let xf = Matrix3x2 {
                                M11: sx,
                                M12: 0.0,
                                M21: 0.0,
                                M22: size,
                                M31: cx,
                                M32: cy,
                            };
                            ctx.SetTransform(&xf);
                            ctx.FillGeometry(&tri_geom, glyph_b, None);
                            ctx.SetTransform(&Matrix3x2::identity());
                        };

                        let cy = (pill.top + pill.bottom) * 0.5;
                        let pcx = (prev_r.left + prev_r.right) * 0.5;
                        draw_tri(pcx - 3.5, cy, 8.5, false);
                        draw_tri(pcx + 3.5, cy, 8.5, false);

                        let mcx = (play_r.left + play_r.right) * 0.5;
                        draw_tri(mcx + 1.0, cy, 12.0, true);

                        let ncx = (next_r.left + next_r.right) * 0.5;
                        draw_tri(ncx - 3.5, cy, 8.5, true);
                        draw_tri(ncx + 3.5, cy, 8.5, true);
                    }
                }
            }

            // Left / Right pagination arrows + count badge when many windows are open
            if self.layout.has_scroll {
                if self.scroll_offset > 0 {
                    let lr = self.scroll_left_rect();
                    let lrr = D2D1_ROUNDED_RECT {
                        rect: lr,
                        radiusX: tokens.radii.sm,
                        radiusY: tokens.radii.sm,
                    };
                    let hov = matches!(self.hover, HoverTarget::ScrollLeft);
                    let pr = self.pressed == HoverTarget::ScrollLeft && hov;
                    ctx.FillRoundedRectangle(
                        &lrr,
                        if pr {
                            &pill_press
                        } else if hov {
                            &pill_hi
                        } else {
                            &nav_bg
                        },
                    );
                    draw_specular_rim(surface, lr, tokens.radii.sm, &tokens, 0.85);
                    let lw: Vec<u16> = "‹".encode_utf16().collect();
                    ctx.DrawText(
                        &lw,
                        &nav_font,
                        &lr,
                        &text_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                if self.scroll_offset + self.layout.visible_count < self.windows.len() {
                    let rr_nav = self.scroll_right_rect();
                    let rrr = D2D1_ROUNDED_RECT {
                        rect: rr_nav,
                        radiusX: tokens.radii.sm,
                        radiusY: tokens.radii.sm,
                    };
                    let hov = matches!(self.hover, HoverTarget::ScrollRight);
                    let pr = self.pressed == HoverTarget::ScrollRight && hov;
                    ctx.FillRoundedRectangle(
                        &rrr,
                        if pr {
                            &pill_press
                        } else if hov {
                            &pill_hi
                        } else {
                            &nav_bg
                        },
                    );
                    draw_specular_rim(surface, rr_nav, tokens.radii.sm, &tokens, 0.85);
                    let rw: Vec<u16> = "›".encode_utf16().collect();
                    ctx.DrawText(
                        &rw,
                        &nav_font,
                        &rr_nav,
                        &text_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                let start_num = self.scroll_offset + 1;
                let end_num = (self.scroll_offset + slice.len()).min(self.windows.len());
                let badge = format!("{}–{} / {}", start_num, end_num, self.windows.len());
                let bw: Vec<u16> = badge.encode_utf16().collect();
                let badge_rect = D2D_RECT_F {
                    left: 0.0,
                    top: self.layout.pad_y + self.layout.card_h + 2.0,
                    right: self.layout.total_w,
                    bottom: self.layout.total_h - 2.0,
                };
                ctx.DrawText(
                    &bw,
                    &badge_font,
                    &badge_rect,
                    &text_sec_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // Outer 1.0 DIP vertical-gradient specular rim around the frosted preview shelf
            draw_specular_rim(surface, tray_rect, tray_rad, &tokens, 1.0);
        }

        let _ = frame.finish_immediate(surface);
    }

    fn is_cursor_inside_strip(&self) -> bool {
        if !self.visible {
            return false;
        }
        let mut pt = POINT::default();
        unsafe {
            if GetCursorPos(&mut pt).is_err() {
                return false;
            }
        }
        let (x, y, w, h) = self.win_rect_px;
        let pad_xy = dip_to_px(8.0, self.dpi);
        let bridge_down = dip_to_px(28.0, self.dpi);
        // Include a DPI-scaled downward hover-bridge toward the dock icons so moving up never flickers
        pt.x >= x - pad_xy
            && pt.x <= x + w + pad_xy
            && pt.y >= y - pad_xy
            && pt.y <= y + h + bridge_down
    }

    fn hide(&mut self) {
        self.unregister_all_thumbs();
        self.windows.clear();
        self.group_key.clear();
        self.hover = HoverTarget::None;
        self.pressed = HoverTarget::None;
        self.tracking_mouse = false;
        if self.visible {
            apply_backdrop_ex(
                self.thumb_hwnd,
                BackdropStyle::None,
                self.theme.dark_mode,
                false,
            );
            unsafe {
                let _ = KillTimer(self.overlay_hwnd, TIMER_LEAVE_CHECK);
                let _ = ShowWindow(self.overlay_hwnd, SW_HIDE);
                let _ = ShowWindow(self.thumb_hwnd, SW_HIDE);
                let _ = SetWindowPos(self.thumb_hwnd, HWND::default(), 0, 0, 1, 1, SWP_NOACTIVATE);
            }
            self.visible = false;
        }
        self.cached_fonts.get_mut().take();
        if self.surface.is_some() {
            self.surface = None;
            glass_gfx::trim_gpu_memory();
        }
    }
}

unsafe extern "system" fn thumb_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        overlay_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn overlay_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let _ = SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            STRIP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let xd = px_to_dip(x_px, st.dpi);
                        let yd = px_to_dip(y_px, st.dpi);
                        let hit = st.hit_test(xd, yd);
                        st.pressed = hit;
                        st.hover = hit;
                        if hit != HoverTarget::None {
                            let _ = SetCapture(hwnd);
                        }
                        st.render_overlay();
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            STRIP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.pressed != HoverTarget::None {
                            st.pressed = HoverTarget::None;
                            st.render_overlay();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            STRIP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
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
                        let _ = KillTimer(hwnd, TIMER_LEAVE_CHECK);
                        let xd = px_to_dip(x_px, st.dpi);
                        let yd = px_to_dip(y_px, st.dpi);
                        let next = st.hit_test(xd, yd);
                        if next != st.hover {
                            st.hover = next;
                            st.render_overlay();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, _)) = dpi_from_wm_dpichanged(wparam, lparam) {
                STRIP.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dpi = new_dpi;
                            if st.visible {
                                st.rebuild_geometry_and_thumbs();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            STRIP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        st.hover = HoverTarget::None;
                        st.pressed = HoverTarget::None;
                        st.render_overlay();
                        let _ = SetTimer(
                            hwnd,
                            TIMER_LEAVE_CHECK,
                            st.hide_delay_ms.clamp(60, 800),
                            None,
                        );
                    }
                }
            });
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_TIMER => {
            if wparam.0 == TIMER_LEAVE_CHECK {
                let _ = KillTimer(hwnd, TIMER_LEAVE_CHECK);
                STRIP.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.is_cursor_inside_strip() {
                                st.hide();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            STRIP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.layout.has_scroll {
                            let max_off = st.windows.len().saturating_sub(st.layout.visible_count);
                            let next_off = if delta > 0 {
                                st.scroll_offset.saturating_sub(1)
                            } else {
                                (st.scroll_offset + 1).min(max_off)
                            };
                            if next_off != st.scroll_offset {
                                st.scroll_offset = next_off;
                                st.rebuild_geometry_and_thumbs();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            STRIP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let prev_pressed = st.pressed;
                        st.pressed = HoverTarget::None;
                        if prev_pressed != HoverTarget::None {
                            let _ = ReleaseCapture();
                        }
                        let xd = px_to_dip(x_px, st.dpi);
                        let yd = px_to_dip(y_px, st.dpi);
                        let hit = st.hit_test(xd, yd);
                        st.hover = hit;
                        if prev_pressed != HoverTarget::None && hit != prev_pressed {
                            st.render_overlay();
                            return;
                        }
                        match hit {
                            HoverTarget::Card(slot) => {
                                if let Some(w) = st.windows.get(st.scroll_offset + slot) {
                                    let target_hwnd = w.hwnd;
                                    st.hide();
                                    activate_or_toggle_window(target_hwnd);
                                }
                            }
                            HoverTarget::CloseBtn(slot) => {
                                let idx = st.scroll_offset + slot;
                                if idx < st.windows.len() {
                                    let target_hwnd = st.windows[idx].hwnd;
                                    close_window(target_hwnd);
                                    st.windows.remove(idx);
                                    st.rebuild_geometry_and_thumbs();
                                }
                            }
                            HoverTarget::MediaPrev(_) => {
                                media_prev();
                                st.render_overlay();
                            }
                            HoverTarget::MediaPlay(_) => {
                                media_play_pause();
                                st.render_overlay();
                            }
                            HoverTarget::MediaNext(_) => {
                                media_next();
                                st.render_overlay();
                            }
                            HoverTarget::ScrollLeft => {
                                st.scroll_offset = st.scroll_offset.saturating_sub(1);
                                st.rebuild_geometry_and_thumbs();
                            }
                            HoverTarget::ScrollRight => {
                                let max_off =
                                    st.windows.len().saturating_sub(st.layout.visible_count);
                                st.scroll_offset = (st.scroll_offset + 1).min(max_off);
                                st.rebuild_geometry_and_thumbs();
                            }
                            HoverTarget::None => {
                                if prev_pressed != HoverTarget::None {
                                    st.render_overlay();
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
}

/// Interactive multi-window live DWM Thumbnail preview strip managed by the Dock.
pub struct DwmPreviewPopup {
    thumb_hwnd: HWND,
    overlay_hwnd: HWND,
}

impl DwmPreviewPopup {
    pub fn new(cfg: &DockConfig, dark_mode: bool) -> Option<Self> {
        let theme = ThemeConfig {
            dark_mode,
            ..ThemeConfig::default()
        };
        Self::new_themed(cfg, &theme)
    }

    pub fn new_themed(cfg: &DockConfig, theme: &ThemeConfig) -> Option<Self> {
        let dark_mode = theme.dark_mode;
        unsafe {
            let hinstance = GetModuleHandleW(None).ok()?;
            STRIP_REG.with(|reg| {
                if !*reg.borrow() {
                    let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
                    let wc1 = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(thumb_host_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: arrow,
                        lpszClassName: w!("GlassShellDwmPreviewHost"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc1);

                    let wc2 = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(overlay_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: arrow,
                        lpszClassName: w!("GlassShellDwmPreviewOverlay"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc2);
                    *reg.borrow_mut() = true;
                }
            });

            struct HwndGuard(HWND);
            impl HwndGuard {
                fn take(mut self) -> HWND {
                    let h = self.0;
                    self.0 = HWND::default();
                    h
                }
            }
            impl Drop for HwndGuard {
                fn drop(&mut self) {
                    if !self.0 .0.is_null() {
                        unsafe {
                            let _ = DestroyWindow(self.0);
                        }
                    }
                }
            }

            let thumb_guard = HwndGuard(
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                    w!("GlassShellDwmPreviewHost"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    240,
                    140,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                )
                .ok()?,
            );

            let overlay_guard = HwndGuard(
                CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                    w!("GlassShellDwmPreviewOverlay"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    240,
                    140,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                )
                .ok()?,
            );

            let thumb_hwnd = thumb_guard.take();
            let overlay_hwnd = overlay_guard.take();

            apply_backdrop_ex(thumb_hwnd, BackdropStyle::None, dark_mode, false);
            let dpi = (GetDpiForWindow(overlay_hwnd) as f32).max(96.0);

            let layout = compute_strip_layout(
                1,
                1920.0,
                cfg.preview_card_size,
                cfg.preview_compact_mode,
                cfg.preview_max_visible,
            );

            STRIP.with(|c| {
                *c.borrow_mut() = Some(PreviewStripState {
                    thumb_hwnd,
                    overlay_hwnd,
                    surface: None,
                    cached_fonts: RefCell::new(None),
                    dpi,
                    theme: theme.clone(),
                    effective_blur: theme.blur_enabled,
                    media_controls_enabled: cfg.preview_media_controls,
                    card_size_cfg: cfg.preview_card_size,
                    compact_mode: cfg.preview_compact_mode,
                    max_visible_cfg: cfg.preview_max_visible,
                    hide_delay_ms: cfg.preview_hide_delay_ms,
                    windows: Vec::new(),
                    thumbs: Vec::new(),
                    thumb_rects_dip: Vec::new(),
                    scroll_offset: 0,
                    layout,
                    win_rect_px: (0, 0, 0, 0),
                    anchor_x_px: 0,
                    anchor_bottom_px: 0,
                    hover: HoverTarget::None,
                    pressed: HoverTarget::None,
                    tracking_mouse: false,
                    visible: false,
                    group_key: String::new(),
                });
            });

            Some(Self {
                thumb_hwnd,
                overlay_hwnd,
            })
        }
    }

    pub fn update_settings(&self, cfg: &DockConfig, dark_mode: bool) {
        let theme = ThemeConfig {
            dark_mode,
            ..ThemeConfig::default()
        };
        self.update_settings_themed(cfg, &theme);
    }

    pub fn update_settings_themed(&self, cfg: &DockConfig, theme: &ThemeConfig) {
        self.update_settings_themed_ex(cfg, theme, theme.blur_enabled);
    }

    pub fn update_settings_themed_ex(
        &self,
        cfg: &DockConfig,
        theme: &ThemeConfig,
        effective_blur: bool,
    ) {
        apply_backdrop_ex(
            self.thumb_hwnd,
            if effective_blur {
                BackdropStyle::BlurBehind
            } else {
                BackdropStyle::None
            },
            theme.dark_mode,
            true,
        );
        STRIP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.theme = theme.clone();
                    st.effective_blur = effective_blur;
                    st.media_controls_enabled = cfg.preview_media_controls;
                    st.card_size_cfg = cfg.preview_card_size;
                    st.compact_mode = cfg.preview_compact_mode;
                    st.max_visible_cfg = cfg.preview_max_visible;
                    st.hide_delay_ms = cfg.preview_hide_delay_ms;
                    if st.visible {
                        st.rebuild_geometry_and_thumbs();
                    }
                }
            }
        });
    }

    pub fn show_for_windows(
        &self,
        group_key: &str,
        windows: &[WindowInfo],
        anchor_x_px: i32,
        anchor_bottom_px: i32,
    ) {
        if windows.is_empty() {
            self.hide();
            return;
        }

        STRIP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    let same_group = st.visible
                        && st.group_key == group_key
                        && st.windows.len() == windows.len()
                        && st
                            .windows
                            .iter()
                            .zip(windows.iter())
                            .all(|(a, b)| a.hwnd == b.hwnd);
                    if same_group {
                        unsafe {
                            let _ = KillTimer(st.overlay_hwnd, TIMER_LEAVE_CHECK);
                        }
                        let meta_changed = st.windows.iter().zip(windows.iter()).any(|(a, b)| {
                            a.title != b.title
                                || a.is_active != b.is_active
                                || a.is_minimized != b.is_minimized
                        });
                        if meta_changed {
                            st.windows = windows.to_vec();
                            st.render_overlay();
                        }
                        return;
                    }

                    st.group_key = group_key.to_string();
                    st.windows = windows.to_vec();
                    st.scroll_offset = 0;
                    st.anchor_x_px = anchor_x_px;
                    st.anchor_bottom_px = anchor_bottom_px;
                    st.hover = HoverTarget::None;
                    st.pressed = HoverTarget::None;
                    st.rebuild_geometry_and_thumbs();
                }
            }
        });
    }

    pub fn is_visible(&self) -> bool {
        STRIP.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|s| s.visible))
                .unwrap_or(false)
        })
    }

    pub fn current_group_key(&self) -> Option<String> {
        STRIP.with(|c| {
            c.try_borrow().ok().and_then(|g| {
                g.as_ref()
                    .filter(|s| s.visible)
                    .map(|s| s.group_key.clone())
            })
        })
    }

    pub fn is_cursor_over_preview(&self) -> bool {
        STRIP.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|s| s.is_cursor_inside_strip()))
                .unwrap_or(false)
        })
    }

    pub fn schedule_hide_if_left(&self) {
        STRIP.with(|c| {
            if let Ok(guard) = c.try_borrow() {
                if let Some(st) = guard.as_ref() {
                    if st.visible {
                        unsafe {
                            let _ = SetTimer(
                                st.overlay_hwnd,
                                TIMER_LEAVE_CHECK,
                                st.hide_delay_ms.clamp(60, 800),
                                None,
                            );
                        }
                    }
                }
            }
        });
    }

    pub fn hide(&self) {
        STRIP.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.hide();
                }
            }
        });
    }
}

impl Drop for DwmPreviewPopup {
    fn drop(&mut self) {
        self.hide();
        STRIP.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = None;
            }
        });
        unsafe {
            if !self.overlay_hwnd.0.is_null() {
                let _ = DestroyWindow(self.overlay_hwnd);
            }
            if !self.thumb_hwnd.0.is_null() {
                let _ = DestroyWindow(self.thumb_hwnd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_detection_only_triggers_on_media_windows() {
        // Dedicated players -> true
        assert!(is_media_window(
            r"C:\Users\User\AppData\Roaming\Spotify\Spotify.exe",
            "Spotify Free"
        ));
        assert!(is_media_window(
            r"C:\Program Files\VideoLAN\VLC\vlc.exe",
            "movie.mkv - VLC"
        ));

        // Browser media tab -> true
        assert!(is_media_window(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "VLOG #1 - YouTube - Google Chrome"
        ));
        assert!(is_media_window(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "BaysbaN - Twitch - Google Chrome"
        ));
        // Capitalized Cyrillic media titles must match case-insensitively
        assert!(is_media_window(
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            "Моя волна — Яндекс Музыка"
        ));
        assert!(is_media_window(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "Кинопоиск HD — Фильмы"
        ));

        // Regular browser tabs from user screenshot -> false!
        assert!(!is_media_window(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "laughing - Player Profile - FACEIT.com"
        ));
        assert!(!is_media_window(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "reverse engineering - Reddit Search!"
        ));
        assert!(!is_media_window(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "reverse engineering antigravity - Пошук Google"
        ));

        // Non-media apps -> false
        assert!(!is_media_window(
            r"C:\Windows\System32\notepad.exe",
            "notes.txt - Notepad"
        ));
    }

    #[test]
    fn strip_layout_adapts_cleanly_for_many_windows_and_compact_mode() {
        let normal_4 = compute_strip_layout(4, 1920.0, 230.0, false, 5);
        assert_eq!(normal_4.visible_count, 4);
        assert!(!normal_4.has_scroll);
        assert!(normal_4.total_w <= 1920.0 * 0.90 + 1.0);

        // 12 windows -> paginates cleanly with scroll controls and stays within screen width
        let many_12 = compute_strip_layout(12, 1920.0, 230.0, false, 5);
        assert_eq!(many_12.visible_count, 5);
        assert!(many_12.has_scroll);
        assert!(many_12.total_w <= 1920.0 * 0.90 + 1.0);

        // Compact mode fits more windows in smaller cards
        let compact_12 = compute_strip_layout(12, 1920.0, 230.0, true, 5);
        assert_eq!(compact_12.visible_count, 7);
        assert!(compact_12.card_w < many_12.card_w);
        assert!(compact_12.total_w <= 1920.0 * 0.90 + 1.0);
    }
}
